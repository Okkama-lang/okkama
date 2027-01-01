//! `runtime/tls_transport`: a rustls client, and a server (#209), over a TCP stream taken from
//! `runtime/network`, driven by the core's Tokio readiness like the stream
//! itself. This is the only TLS provider (runtime-core's twin went in #1016): the
//! engine checks handshake signatures but not the peer chain, which
//! `authorize` verifies explicitly (`runtime/x509.verify_chain`) before any
//! application I/O; ciphertext is fed one record at a time, and one read
//! returns what the records that have arrived hold, up to its limit.
//!
//! All state lives on the VM thread. Received ciphertext and plaintext go to
//! the shared buffers in the same poll that reads them, and outgoing records
//! wait in the engine in wire order, so a cancelled operation loses no bytes. A read that
//! completed but is cancelled before its result reaches the program puts
//! its plaintext back (`Received`).
use crate::host::native_network::{Busy, Transport, host, interrupted_by};
use crate::host::*;
use okkama_runtime_abi::{Native, NativeFailure};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{ClientConnection, Connection, DigitallySignedStruct, ServerConnection, SignatureScheme};
use std::cell::{Cell, RefCell};
use std::io::{BufRead, Read};
use std::rc::Rc;
use std::sync::Arc;

const CHUNK: usize = 65536;

pub(crate) fn handles(native: Native) -> bool {
    matches!(native.module(), "runtime/tls_transport" | "runtime/tls_settings")
}

fn fail(n: Native, code: &str, message: &str) -> NativeFailure {
    NativeFailure {
        domain: "core.tls_transport".into(),
        code: code.into(),
        operation: n.symbol().into(),
        message: message.into(),
    }
}

fn unavailable(n: Native) -> ProviderError {
    fail(n, "unsupported", "required TLS engine policy unavailable").into()
}

/// What the connections of one policy share (`runtime/tls_settings`). A client keeps the sessions of its servers
/// here, by name or address, and a server the keys of its tickets; `authorize` checks the certificate that a resumed
/// session had as it does a new one.
#[derive(Clone, Debug)]
pub(crate) enum Settings {
    Identity(Arc<rustls::sign::CertifiedKey>),
    Client(Arc<rustls::ClientConfig>),
    Server(Arc<rustls::ServerConfig>),
}

/// Peer verification is deferred to `authorize`.
#[derive(Debug)]
struct Deferred(Arc<rustls::crypto::CryptoProvider>);

impl ServerCertVerifier for Deferred {
    fn verify_server_cert(
        &self,
        _end: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// The default SunJSSE suite order (of those rustls has).
fn provider() -> rustls::crypto::CryptoProvider {
    use rustls::crypto::ring::cipher_suite::*;
    let mut provider = rustls::crypto::ring::default_provider();
    provider.cipher_suites = vec![
        TLS13_AES_256_GCM_SHA384,
        TLS13_AES_128_GCM_SHA256,
        TLS13_CHACHA20_POLY1305_SHA256,
        TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,
        TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
        TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
        TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,
        TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256,
        TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
    ];
    provider
}

impl From<NativeFailure> for ProviderError {
    fn from(failure: NativeFailure) -> Self {
        Self::Native(failure)
    }
}

/// One pending operation of a kind (the stream's own guard), refused with
/// this provider's failure domain.
fn busy(flag: &Rc<Cell<bool>>, n: Native, message: &str) -> Result<Busy, NativeFailure> {
    Busy::claim(flag).ok_or_else(|| fail(n, "busy", message))
}

/// Why a TLS operation stopped.
#[derive(Debug)]
enum Stop {
    /// This program closed the connection.
    Closed,
    /// The network failed under the records.
    Socket(std::io::Error),
    /// The peer does not speak TLS as agreed, or said why it stops.
    Protocol(String),
    /// The peer's stream ended without `close_notify`.
    Truncated,
}

impl Stop {
    /// The failure of `n`: a failure of the network is the one a plain socket would give.
    fn failure(self, state: &Tls, n: Native, what: &str) -> NativeFailure {
        match self {
            _ if state.closed() => fail(n, "already_closed", "TLS connection is closed"),
            Self::Closed => fail(n, "already_closed", "TLS connection is closed"),
            Self::Socket(error) => host(n, what, error),
            Self::Protocol(reason) => fail(n, "invalid_data", &format!("{what}: {reason}")),
            Self::Truncated => fail(n, "truncated", &format!("{what}: the other side broke off")),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Tls {
    connection: RefCell<Connection>,
    /// A server asks for no client certificate: its peer is settled by the handshake.
    server: bool,
    socket: RefCell<Option<Rc<Transport>>>,
    /// Ciphertext received but not yet fed to the engine.
    incoming: RefCell<Incoming>,
    /// Plaintext taken from the engine without a pending `read`; the engine may hold more after it.
    plain: RefCell<Vec<u8>>,
    /// Why the records after the plaintext that was read last are refused: the next read fails with it.
    refused: RefCell<Option<Stop>>,
    /// Fires on `close`: pending operations fail.
    changed: tokio::sync::watch::Sender<()>,
    negotiated: Cell<bool>,
    authorized: Cell<bool>,
    closing: Cell<bool>,
    eof: Cell<bool>,
    handshaking: Rc<Cell<bool>>,
    reading: Rc<Cell<bool>>,
    writing: Rc<Cell<bool>>,
    shutting: Rc<Cell<bool>>,
    peer: RefCell<Vec<Vec<u8>>>,
}

impl Tls {
    /// A state over `socket`, before the handshake.
    fn new(connection: Connection, socket: Rc<Transport>) -> Self {
        Self {
            server: matches!(connection, Connection::Server(_)),
            connection: RefCell::new(connection),
            socket: RefCell::new(Some(socket)),
            incoming: RefCell::default(),
            plain: RefCell::default(),
            refused: RefCell::default(),
            changed: tokio::sync::watch::channel(()).0,
            negotiated: Cell::new(false),
            authorized: Cell::new(false),
            closing: Cell::new(false),
            eof: Cell::new(false),
            handshaking: Rc::default(),
            reading: Rc::default(),
            writing: Rc::default(),
            shutting: Rc::default(),
            peer: RefCell::default(),
        }
    }

    fn closed(&self) -> bool {
        self.socket.borrow().is_none()
    }

    /// Close the state and wake every pending operation: they fail with
    /// `already_closed` instead of waiting for the peer (#1011).
    fn abort(&self) {
        self.socket.borrow_mut().take();
        self.changed.send_replace(());
    }

    fn socket(&self) -> Result<Rc<Transport>, Stop> {
        self.socket.borrow().clone().ok_or(Stop::Closed)
    }

    /// Put the engine's pending records on the wire.
    async fn flush(&self) -> Result<(), Stop> {
        while self.connection.borrow().wants_write() {
            let socket = self.socket()?;
            let written = self.connection.borrow_mut().write_tls(&mut Wire(&socket));
            match written {
                Ok(0) => return Err(Stop::Socket(std::io::ErrorKind::BrokenPipe.into())),
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => socket.writable().await.map_err(Stop::Socket)?,
                Err(e) => return Err(Stop::Socket(e)),
            }
        }
        Ok(())
    }

    /// Feed the engine one record of those that have arrived; `None` when there is no whole one.
    fn feed_arrived(&self) -> Option<Result<(), Stop>> {
        let mut incoming = self.incoming.borrow_mut();
        let mut connection = self.connection.borrow_mut();
        let mut record = incoming.record()?;
        while !record.is_empty() {
            if let Err(e) = connection.read_tls(&mut record) {
                return Some(Err(Stop::Protocol(e.to_string())));
            }
        }
        Some(connection.process_new_packets().map(|_| ()).map_err(|refusal| Stop::Protocol(refusal.to_string())))
    }

    /// Feed the engine one record; false at the end of the stream.
    async fn feed_record(&self) -> Result<bool, Stop> {
        loop {
            if let Some(fed) = self.feed_arrived() {
                if fed.is_err() {
                    // Send the alert the engine queued, then fail.
                    let _ = self.flush().await;
                }
                return fed.map(|()| true);
            }
            let socket = self.socket()?;
            let taken = socket.try_read(self.incoming.borrow_mut().space());
            match taken {
                Ok(0) => {
                    let mut connection = self.connection.borrow_mut();
                    let _ = connection.read_tls(&mut &[][..]);
                    let _ = connection.process_new_packets();
                    return Ok(false);
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => socket.readable().await.map_err(Stop::Socket)?,
                Err(e) => return Err(Stop::Socket(e)),
            }
        }
    }

    async fn negotiate(&self) -> Result<(), Stop> {
        loop {
            self.flush().await?;
            if !self.connection.borrow().is_handshaking() {
                break;
            }
            if !self.feed_record().await? {
                return Err(Stop::Truncated);
            }
        }
        self.flush().await?;
        let mut early = Vec::new();
        let _ = self.connection.borrow_mut().reader().read_to_end(&mut early);
        self.plain.borrow_mut().extend(early);
        Ok(())
    }

    /// Plaintext that a read took but could not deliver goes back in front.
    fn return_plain(&self, bytes: Vec<u8>) {
        let mut plain = self.plain.borrow_mut();
        let rest = std::mem::take(&mut *plain);
        plain.extend(bytes);
        plain.extend(rest);
    }

    /// Plaintext that is here already, at most `limit` bytes of it.
    fn take_plain(&self, limit: usize) -> Option<Vec<u8>> {
        let mut plain = self.plain.borrow_mut();
        if !plain.is_empty() {
            let count = plain.len().min(limit);
            return Some(plain.drain(..count).collect());
        }
        let mut taken = Vec::new();
        self.take_decrypted(&mut taken, limit);
        (!taken.is_empty()).then_some(taken)
    }

    /// Move plaintext from the engine to `taken`, until that holds `limit` bytes.
    fn take_decrypted(&self, taken: &mut Vec<u8>, limit: usize) {
        let mut connection = self.connection.borrow_mut();
        let mut reader = connection.reader();
        while taken.len() < limit {
            let count = match reader.fill_buf() {
                Ok([]) | Err(_) => return,
                Ok(chunk) => {
                    let count = chunk.len().min(limit - taken.len());
                    taken.extend_from_slice(&chunk[..count]);
                    count
                }
            };
            reader.consume(count);
        }
    }

    /// The next plaintext; empty after the peer's `close_notify`.
    async fn receive(&self, limit: usize) -> Result<Vec<u8>, Stop> {
        let mut ended = false;
        loop {
            if let Some(mut ready) = self.take_plain(limit) {
                // The records that came with it need no other read of the program. Nothing waits here: a cancelled
                // wait would lose the plaintext, so an answer or an alert to the peer goes with the next operation.
                while ready.len() < limit {
                    match self.feed_arrived() {
                        None => break,
                        Some(Ok(())) => self.take_decrypted(&mut ready, limit),
                        Some(Err(stop)) => {
                            self.refused.replace(Some(stop));
                            break;
                        }
                    }
                }
                return Ok(ready);
            }
            if self.eof.get() {
                return Ok(Vec::new());
            }
            if self.refused.borrow().is_some() {
                let _ = self.flush().await;
                return Err(self.refused.take().unwrap_or(Stop::Closed));
            }
            let end = self.connection.borrow_mut().reader().fill_buf().map(<[u8]>::len);
            match end {
                Ok(_) => {
                    self.eof.set(true);
                    return Ok(Vec::new());
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock && !ended => {}
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Err(Stop::Truncated),
                Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Err(Stop::Truncated),
                Err(e) => return Err(Stop::Protocol(e.to_string())),
            }
            ended = !self.feed_record().await?;
            self.flush().await?;
        }
    }

    async fn send(&self, payload: &[u8]) -> Result<(), Stop> {
        let mut offset = 0;
        while offset < payload.len() {
            // The engine takes as much as its buffer holds, some records at a time.
            let written = std::io::Write::write(&mut self.connection.borrow_mut().writer(), &payload[offset..])
                .map_err(|e| Stop::Protocol(e.to_string()))?;
            if written == 0 {
                return Err(Stop::Socket(std::io::ErrorKind::BrokenPipe.into()));
            }
            offset += written;
            self.flush().await?;
        }
        Ok(())
    }

    /// Two-way shutdown: send `close_notify`, then wait for the peer's.
    async fn shutdown(&self) -> Result<(), Stop> {
        self.connection.borrow_mut().send_close_notify();
        self.flush().await?;
        let mut sink = vec![0u8; CHUNK];
        while !self.eof.get() {
            {
                let mut connection = self.connection.borrow_mut();
                match connection.reader().read(&mut sink) {
                    Ok(0) => break,
                    Ok(_) => continue,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(_) => break,
                }
            }
            if !self.feed_record().await? {
                break;
            }
        }
        Ok(())
    }
}

/// Ciphertext that has arrived: the bytes from `start` on are not fed yet.
#[derive(Debug, Default)]
struct Incoming {
    bytes: Vec<u8>,
    start: usize,
}

impl Incoming {
    /// The next whole record, which counts as fed.
    fn record(&mut self) -> Option<&[u8]> {
        let rest = &self.bytes[self.start..];
        let header = rest.first_chunk::<5>()?;
        // What is not TLS (#1024) is fed whole: the engine refuses the header at once with an alert, instead of this read
        // waiting for a body the header only seems to announce ("GET /" reads as a record of 8239 bytes).
        let size = if plausible_header(header) { 5 + usize::from(u16::from_be_bytes([header[3], header[4]])) } else { rest.len() };
        let record = rest.get(..size)?;
        self.start += size;
        Some(record)
    }

    /// Where the next bytes go: after those that are not fed yet.
    fn space(&mut self) -> &mut Vec<u8> {
        self.bytes.drain(..self.start);
        self.start = 0;
        self.bytes.reserve(CHUNK);
        &mut self.bytes
    }
}

/// The socket as the engine writes to it: several records with one call.
struct Wire<'a>(&'a Transport);

impl std::io::Write for Wire<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.try_write(bytes)
    }

    fn write_vectored(&mut self, parts: &[std::io::IoSlice<'_>]) -> std::io::Result<usize> {
        self.0.try_write_vectored(parts)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The plaintext of one read. A cancellation after the read completed and
/// before the program got its result drops the result unpublished: the bytes
/// then go back to the front of the plaintext buffer for the next read.
struct Received {
    bytes: Option<Vec<u8>>,
    state: Rc<Tls>,
}

impl Output for Received {
    fn publish(mut self: Box<Self>, heap: &mut Heap) -> Result<Slot, crate::natives::Refusal> {
        heap.native_byte_array(self.bytes.take().unwrap_or_default()).map_err(Into::into)
    }
}

impl Drop for Received {
    fn drop(&mut self) {
        if let Some(bytes) = self.bytes.take() {
            self.state.return_plain(bytes);
        }
    }
}

/// Fails the operation `n` when the state is closed under it.
async fn interruptible<T>(
    n: Native,
    changed: tokio::sync::watch::Receiver<()>,
    body: impl std::future::Future<Output = Result<T, NativeFailure>>,
) -> Result<T, NativeFailure> {
    interrupted_by(changed, || fail(n, "already_closed", "TLS owner is closed"), body).await
}

/// Whether a record header could start a TLS record (RFC 8446 §5.1, RFC 5246
/// §6.2.1): a content type from change_cipher_spec (20) to heartbeat (24), a
/// major version of 3 and at most 2^14 + 2048 bytes of body.
fn plausible_header(header: &[u8]) -> bool {
    let size = usize::from(u16::from_be_bytes([header[3], header[4]]));
    (20..=24).contains(&header[0]) && header[1] == 3 && size <= (1 << 14) + 2048
}

/// Closes the state when an operation ends otherwise than `complete`.
struct Abort {
    state: Rc<Tls>,
    complete: bool,
}

impl Drop for Abort {
    fn drop(&mut self) {
        if !self.complete {
            self.state.abort();
        }
    }
}

/// The name or the address of the server. Only a name is sent to it; sessions are kept under either.
fn server_name(server: &str) -> Option<ServerName<'static>> {
    match server.parse::<std::net::IpAddr>() {
        Ok(address) => Some(ServerName::IpAddress(address.into())),
        Err(_) => ServerName::try_from(server.to_string()).ok(),
    }
}

/// OpenSSL suite names: TLS 1.3 as IANA, TLS 1.2 as `ECDHE-RSA-AES128-GCM-SHA256`.
fn openssl_cipher(iana: &str) -> String {
    let Some(rest) = iana.strip_prefix("TLS_") else {
        return iana.to_string();
    };
    let Some((exchange, rest)) = rest.split_once('_') else {
        return iana.to_string();
    };
    let Some((auth, rest)) = rest.split_once("_WITH_") else {
        return iana.to_string();
    };
    if !matches!(exchange, "ECDHE" | "DHE") || !matches!(auth, "RSA" | "ECDSA") {
        return iana.to_string();
    }
    match rest {
        "CHACHA20_POLY1305_SHA256" | "CHACHA20_POLY1305_SHA384" => format!("{exchange}-{auth}-CHACHA20-POLY1305"),
        _ => {
            for bits in ["128", "256"] {
                for hash in ["SHA256", "SHA384"] {
                    if rest == format!("AES_{bits}_GCM_{hash}") {
                        return format!("{exchange}-{auth}-AES{bits}-GCM-{hash}");
                    }
                }
            }
            iana.to_string()
        }
    }
}

impl Heap {
    pub(crate) fn native_tls(&mut self, n: Native, a: &[Slot]) -> Result<Outcome, Error> {
        let result = if n == Native::TlsTransportAuthorize { self.tls_authorize(n, a) } else { self.tls_execute(n, a).map(Outcome::Value) };
        match result {
            Ok(outcome) => Ok(outcome),
            Err(ProviderError::Engine(e)) => Err(e),
            Err(ProviderError::Native(e)) => {
                let payload = self.native_failure_new(e)?;
                let failure = self.failure_new(FailureKind::Native(payload))?;
                if n.signature().is_async {
                    self.future_with_state(State::Ready(Err(failure))).map(Outcome::Value)
                } else {
                    Ok(Outcome::Failure(failure))
                }
            }
        }
    }

    fn tls_state(&self, slot: Slot) -> Result<Rc<Tls>, Error> {
        if slot.kind() != HANDLE {
            return Err(Error("expected a TlsState".into()));
        }
        match self.handles.get(slot.bits)? {
            Handle::Tls(state) => Ok(state.clone()),
            _ => Err(Error("expected a TlsState".into())),
        }
    }

    /// The state of an operation that needs it open.
    fn tls_open(&self, n: Native, slot: Slot) -> Result<Rc<Tls>, ProviderError> {
        let state = self.tls_state(slot)?;
        if state.closed() {
            return Err(fail(n, "already_closed", "TLS owner is closed").into());
        }
        Ok(state)
    }

    /// The state of an operation that needs a verified peer.
    fn tls_verified(&self, n: Native, slot: Slot) -> Result<Rc<Tls>, ProviderError> {
        let state = self.tls_open(n, slot)?;
        if !state.authorized.get() {
            return Err(fail(n, "permission_denied", "TLS peer is not verified").into());
        }
        Ok(state)
    }

    fn tls_execute(&mut self, n: Native, a: &[Slot]) -> Result<Slot, ProviderError> {
        use Native::*;
        match n {
            TlsSettingsIdentity | TlsSettingsClientSettings | TlsSettingsServerSettings => self.tls_settings(n, a),
            TlsTransportClient => self.tls_client(n, a),
            TlsTransportServer => self.tls_server(n, a),
            TlsTransportClose => {
                let state = self.tls_state(a[0])?;
                state.abort();
                Ok(Slot::boolean(true))
            }
            TlsTransportClosed => Ok(Slot::boolean(self.tls_state(a[0])?.closed())),
            TlsTransportHandshake => {
                let state = self.tls_open(n, a[0])?;
                if state.negotiated.get() {
                    return Ok(self.future_with_state(State::Ready(Ok(Slot::boolean(true))))?);
                }
                let busy = busy(&state.handshaking, n, "TLS handshake already pending")?;
                let changed = state.changed.subscribe();
                Ok(self.native_io(async move {
                    let _busy = busy;
                    let mut guard = Abort { state: state.clone(), complete: false };
                    let result = interruptible(n, changed, async {
                        state.negotiate().await.map_err(|stop| stop.failure(&state, n, "TLS handshake failed"))
                    })
                    .await;
                    if result.is_ok() {
                        state.negotiated.set(true);
                        if state.server {
                            state.authorized.set(true);
                        }
                        guard.complete = true;
                    }
                    result.map(|()| true)
                })?)
            }
            TlsTransportRead => {
                let limit = self.integer(a[1])?;
                let positive = match &limit {
                    Integer::Small(v) => *v > 0,
                    Integer::Big(v) => v.sign() == num_bigint::Sign::Plus,
                };
                if !positive {
                    return Err(fail(n, "invalid_input", "TLS read limit must be positive").into());
                }
                let state = self.tls_verified(n, a[0])?;
                if state.closing.get() {
                    return Err(fail(n, "already_closed", "TLS owner is shutting down").into());
                }
                let limit = match limit {
                    Integer::Small(v) => (v as usize).min(CHUNK),
                    Integer::Big(_) => CHUNK,
                };
                let busy = busy(&state.reading, n, "TLS operation already pending")?;
                if let Some(ready) = state.take_plain(limit) {
                    let ready = self.native_byte_array(ready)?;
                    return Ok(self.future_with_state(State::Ready(Ok(ready)))?);
                }
                let changed = state.changed.subscribe();
                let keeper = state.clone();
                Ok(self.native_io(async move {
                    let _busy = busy;
                    interruptible(n, changed, async {
                        // A failed read closes the state; a cancelled one does not.
                        state.receive(limit).await.map(|bytes| Received { bytes: Some(bytes), state: keeper }).map_err(|stop| {
                            let failure = stop.failure(&state, n, "Cannot read TLS connection");
                            state.abort();
                            failure
                        })
                    })
                    .await
                })?)
            }
            TlsTransportWrite => {
                let state = self.tls_verified(n, a[0])?;
                if state.closing.get() {
                    return Err(fail(n, "already_closed", "TLS owner is shutting down").into());
                }
                let busy = busy(&state.writing, n, "TLS operation already pending")?;
                let payload = self.byte_slice(a[1])?.into_owned();
                let changed = state.changed.subscribe();
                Ok(self.native_io(async move {
                    let _busy = busy;
                    // An unfinished write closes the state.
                    let mut guard = Abort { state: state.clone(), complete: false };
                    let result = interruptible(n, changed, async {
                        state.send(&payload).await.map_err(|stop| stop.failure(&state, n, "Cannot write TLS connection"))
                    })
                    .await;
                    guard.complete = result.is_ok();
                    result.map(|()| true)
                })?)
            }
            TlsTransportShutdown => {
                let state = self.tls_state(a[0])?;
                if state.reading.get() || state.writing.get() {
                    return Err(fail(n, "busy", "TLS shutdown requires drained operations").into());
                }
                let state = self.tls_verified(n, a[0])?;
                let busy = busy(&state.shutting, n, "TLS operation already pending")?;
                state.closing.set(true);
                let changed = state.changed.subscribe();
                Ok(self.native_io(async move {
                    let _busy = busy;
                    // The state closes when the shutdown ends, however it ends.
                    let _guard = Abort { state: state.clone(), complete: false };
                    interruptible(n, changed, async {
                        state.shutdown().await.map_err(|stop| stop.failure(&state, n, "Cannot finish TLS connection"))
                    })
                    .await
                    .map(|()| true)
                })?)
            }
            TlsTransportPeer => {
                let state = self.tls_verified(n, a[0])?;
                let peer = state.peer.borrow().clone();
                let items = peer.into_iter().map(|der| self.native_byte_array(der)).collect::<Result<Vec<_>, _>>()?;
                Ok(self.allocate_array(items)?)
            }
            TlsTransportVersion => {
                let state = self.tls_verified(n, a[0])?;
                let version = match state.connection.borrow().protocol_version() {
                    Some(rustls::ProtocolVersion::TLSv1_3) => "TLSv1_3",
                    Some(rustls::ProtocolVersion::TLSv1_2) => "TLSv1_2",
                    _ => "NONE",
                };
                Ok(self.allocate_text(version.into())?)
            }
            TlsTransportResumed => {
                let state = self.tls_verified(n, a[0])?;
                let kind = state.connection.borrow().handshake_kind();
                Ok(Slot::boolean(kind == Some(rustls::HandshakeKind::Resumed)))
            }
            TlsTransportCipher => {
                let state = self.tls_verified(n, a[0])?;
                let suite = state
                    .connection
                    .borrow()
                    .negotiated_cipher_suite()
                    .and_then(|suite| suite.suite().as_str())
                    .unwrap_or("SSL_NULL_WITH_NULL_NULL")
                    .replacen("TLS13_", "TLS_", 1);
                Ok(self.allocate_text(openssl_cipher(&suite))?)
            }
            TlsTransportProtocol => {
                let state = self.tls_verified(n, a[0])?;
                let selected = state
                    .connection
                    .borrow()
                    .alpn_protocol()
                    .map(|bytes| bytes.iter().map(|&b| char::from(b)).collect::<String>())
                    .unwrap_or_default();
                Ok(self.allocate_text(selected)?)
            }
            _ => Err(Error("unsupported TLS provider".into()).into()),
        }
    }

    /// The settings of `runtime/tls_settings`.
    fn tls_settings(&mut self, n: Native, a: &[Slot]) -> Result<Slot, ProviderError> {
        let made = match n {
            Native::TlsSettingsIdentity => {
                let mut chain: Vec<CertificateDer<'static>> = Vec::new();
                for source in self.elements(a[0])? {
                    chain.push(CertificateDer::from(self.byte_slice(source)?.into_owned()));
                }
                let key = self.byte_slice(a[1])?.into_owned();
                if chain.is_empty() || chain.len() > 16 || key.is_empty() {
                    return Err(fail(n, "invalid_input", "one to sixteen certificates and a key are needed").into());
                }
                let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key));
                let pair = rustls::sign::CertifiedKey::from_der(chain, key, &provider()).map_err(|error| {
                    use rustls::{Error::InconsistentKeys, InconsistentKeys::KeyMismatch};
                    let message = match error {
                        InconsistentKeys(KeyMismatch) => "the key is not that of the first certificate".to_string(),
                        error => error.to_string(),
                    };
                    fail(n, "invalid_input", &message)
                })?;
                Settings::Identity(Arc::new(pair))
            }
            Native::TlsSettingsClientSettings => {
                let versions = self.tls_versions(n, a[0])?;
                let protocols = self.tls_protocols(n, a[1])?;
                let provider = Arc::new(provider());
                let mut config = rustls::ClientConfig::builder_with_provider(provider.clone())
                    .with_protocol_versions(versions)
                    .map_err(|_| unavailable(n))?
                    .dangerous()
                    .with_custom_certificate_verifier(Arc::new(Deferred(provider)))
                    .with_no_client_auth();
                config.alpn_protocols = protocols;
                Settings::Client(Arc::new(config))
            }
            Native::TlsSettingsServerSettings => {
                let versions = self.tls_versions(n, a[0])?;
                let Settings::Identity(identity) = self.tls_settings_of(a[1])? else {
                    return Err(Error("expected a TlsKey".into()).into());
                };
                let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(provider()))
                    .with_protocol_versions(versions)
                    .map_err(|_| unavailable(n))?
                    .with_no_client_auth()
                    .with_cert_resolver(Arc::new(rustls::sign::SingleCertAndKey::from(identity)));
                // Tickets keep the sessions with the clients, so that their number costs no memory here. The keys are
                // those of this process and change every six hours.
                config.ticketer = rustls::crypto::ring::Ticketer::new().map_err(|_| unavailable(n))?;
                Settings::Server(Arc::new(config))
            }
            _ => return Err(Error("unsupported TLS provider".into()).into()),
        };
        Ok(Slot { tag: HANDLE, bits: self.handles.allocate(Handle::TlsSettings(made))? })
    }

    fn tls_settings_of(&self, slot: Slot) -> Result<Settings, Error> {
        if slot.kind() != HANDLE {
            return Err(Error("expected TLS settings".into()));
        }
        match self.handles.get(slot.bits)? {
            Handle::TlsSettings(settings) => Ok(settings.clone()),
            _ => Err(Error("expected TLS settings".into())),
        }
    }

    /// The versions of a mask: 1 is TLS 1.2, 2 is TLS 1.3.
    fn tls_versions(&self, n: Native, mask: Slot) -> Result<&'static [&'static rustls::SupportedProtocolVersion], ProviderError> {
        static OLD: &[&rustls::SupportedProtocolVersion] = &[&rustls::version::TLS12];
        static NEW: &[&rustls::SupportedProtocolVersion] = &[&rustls::version::TLS13];
        static BOTH: &[&rustls::SupportedProtocolVersion] = &[&rustls::version::TLS13, &rustls::version::TLS12];
        match self.integer(mask)? {
            Integer::Small(1) => Ok(OLD),
            Integer::Small(2) => Ok(NEW),
            Integer::Small(3) => Ok(BOTH),
            _ => Err(fail(n, "invalid_input", "invalid TLS version selection").into()),
        }
    }

    /// The names of protocols for ALPN, as bytes.
    fn tls_protocols(&mut self, n: Native, protocols: Slot) -> Result<Vec<Vec<u8>>, ProviderError> {
        let mut names: Vec<Vec<u8>> = Vec::new();
        for protocol in self.elements(protocols)? {
            let name = self.text(protocol)?.chars().map(|c| u8::try_from(u32::from(c)).ok()).collect::<Option<Vec<u8>>>();
            match name {
                Some(name) if (1..=255).contains(&name.len()) && !names.contains(&name) && names.len() < 16 => names.push(name),
                _ => return Err(fail(n, "invalid_input", "invalid TLS protocols").into()),
            }
        }
        Ok(names)
    }

    fn tls_client(&mut self, n: Native, a: &[Slot]) -> Result<Slot, ProviderError> {
        let socket = self.network_stream(a[0])?.take_for_tls(n)?;
        // Every refusal below closes the taken socket (it is dropped).
        let Settings::Client(config) = self.tls_settings_of(a[1])? else {
            return Err(Error("expected TlsClientSettings".into()).into());
        };
        let name = server_name(self.text(a[2])?).ok_or_else(|| unavailable(n))?;
        let connection = ClientConnection::new(config, name).map_err(|_| unavailable(n))?;
        let state = Tls::new(Connection::Client(connection), socket);
        Ok(Slot { tag: HANDLE, bits: self.handles.allocate(Handle::Tls(Rc::new(state)))? })
    }

    /// A TLS server over an accepted stream (#209); no client certificate is asked for.
    fn tls_server(&mut self, n: Native, a: &[Slot]) -> Result<Slot, ProviderError> {
        let socket = self.network_stream(a[0])?.take_for_tls(n)?;
        let Settings::Server(mut config) = self.tls_settings_of(a[1])? else {
            return Err(Error("expected TlsServerSettings".into()).into());
        };
        let protocols = self.tls_protocols(n, a[2])?;
        if config.alpn_protocols != protocols {
            // A copy shares the identity and the keys of the tickets.
            Arc::make_mut(&mut config).alpn_protocols = protocols;
        }
        let connection = ServerConnection::new(config).map_err(|_| unavailable(n))?;
        let state = Tls::new(Connection::Server(connection), socket);
        Ok(Slot { tag: HANDLE, bits: self.handles.allocate(Handle::Tls(Rc::new(state)))? })
    }

    /// Check the peer chain with `runtime/x509.verify_chain` (server purpose);
    /// a refused peer closes the state.
    fn tls_authorize(&mut self, n: Native, a: &[Slot]) -> Result<Outcome, ProviderError> {
        let state = self.tls_open(n, a[0])?;
        let result = self.tls_authorize_with(n, &state, a);
        if !matches!(result, Ok(Outcome::Value(_))) {
            state.abort();
        }
        result
    }

    fn tls_authorize_with(&mut self, n: Native, state: &Tls, a: &[Slot]) -> Result<Outcome, ProviderError> {
        let roots = self.elements(a[1])?;
        if roots.len() > 1024 {
            return Err(fail(n, "resource_exhausted", "TLS root count limit").into());
        }
        let mut total = 0usize;
        for &root in &roots {
            let size = self.byte_slice(root)?.len();
            total += size;
            if size > 1_048_576 || total > 16_777_216 {
                return Err(fail(n, "resource_exhausted", "TLS root byte limit").into());
            }
        }
        if !state.negotiated.get() {
            return Err(fail(n, "invalid_input", "TLS peer is not negotiated").into());
        }
        let sources: Vec<Vec<u8>> = state
            .connection
            .borrow()
            .peer_certificates()
            .map(|certificates| certificates.iter().map(|c| c.to_vec()).collect())
            .unwrap_or_default();
        if sources.is_empty() {
            return Err(fail(n, "invalid_data", "TLS peer certificate is absent").into());
        }
        if sources.len() > 32 {
            return Err(fail(n, "resource_exhausted", "TLS peer certificate count limit").into());
        }
        let mut sum = 0usize;
        for der in &sources {
            sum += der.len();
            if der.len() > 1_048_576 || sum > 8_388_608 {
                return Err(fail(n, "resource_exhausted", "TLS peer certificate byte limit").into());
            }
        }
        let chain = sources.iter().map(|der| self.native_byte_array(der.clone())).collect::<Result<Vec<_>, _>>()?;
        let chain = self.allocate_array(chain)?;
        let purpose = self.allocate_text("1.3.6.1.5.5.7.3.1".into())?;
        let verified = self.native_origin(Native::X509VerifyChain, &[chain, a[1], a[2], a[3], a[4], purpose])?;
        if let Outcome::Value(_) = verified {
            *state.peer.borrow_mut() = sources;
            state.authorized.set(true);
            return Ok(Outcome::Value(Slot::boolean(true)));
        }
        Ok(verified)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::time::Duration;

    /// A client state over a connected localhost stream whose peer never
    /// answers, so every read waits.
    async fn silent_client() -> (Rc<Tls>, tokio::net::TcpStream) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (client, accepted) = tokio::join!(tokio::net::TcpStream::connect(address), listener.accept());
        let provider = Arc::new(provider());
        let config = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Deferred(provider)))
            .with_no_client_auth();
        let name = server_name("localhost").unwrap();
        let connection = ClientConnection::new(Arc::new(config), name).unwrap();
        let socket = Rc::new(Transport::from(client.unwrap()));
        (Rc::new(Tls::new(Connection::Client(connection), socket)), accepted.unwrap().0)
    }

    /// A server certificate resolver with nothing to offer: these tests end
    /// before a ClientHello is read.
    #[derive(Debug)]
    struct NoCertificate;

    impl rustls::server::ResolvesServerCert for NoCertificate {
        fn resolve(&self, _hello: rustls::server::ClientHello<'_>) -> Option<Arc<rustls::sign::CertifiedKey>> {
            None
        }
    }

    /// A server state over a connected localhost stream, and the client's end.
    async fn server_side() -> (Rc<Tls>, tokio::net::TcpStream) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (client, accepted) = tokio::join!(tokio::net::TcpStream::connect(address), listener.accept());
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(provider()))
            .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(NoCertificate));
        let connection = ServerConnection::new(Arc::new(config)).unwrap();
        let socket = Rc::new(Transport::from(accepted.unwrap().0));
        (Rc::new(Tls::new(Connection::Server(connection), socket)), client.unwrap())
    }

    /// `peer` sends `bytes`; the handshake over `state` must fail within a
    /// second, and the peer then reads a TLS alert record (#1024).
    async fn refused_at_once(state: Rc<Tls>, mut peer: tokio::net::TcpStream, bytes: &[u8]) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        peer.write_all(bytes).await.unwrap();
        let ended = tokio::time::timeout(Duration::from_secs(1), state.negotiate()).await;
        assert!(matches!(ended, Ok(Err(Stop::Protocol(_)))), "the handshake must be refused at once");
        drop(state);
        // What the peer got, record by record (a client's ClientHello comes
        // first): one of them must be an alert (21).
        let mut received = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(1), peer.read_to_end(&mut received)).await;
        let mut types = Vec::new();
        let mut rest = received.as_slice();
        while rest.len() >= 5 {
            types.push(rest[0]);
            let size = 5 + usize::from(u16::from_be_bytes([rest[3], rest[4]]));
            rest = &rest[size.min(rest.len())..];
        }
        assert!(types.contains(&21), "the peer must get an alert, got records {types:?}");
    }

    /// #1024: plain HTTP to a TLS server is not a record header: the server
    /// refuses it with an alert at once, not after waiting for 8239 bytes.
    #[test]
    fn a_server_refuses_plain_http_at_once() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (state, peer) = server_side().await;
            refused_at_once(state, peer, b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        });
    }

    /// #1024: a client whose server answers in plain HTTP refuses at once.
    #[test]
    fn a_client_refuses_a_plain_http_answer_at_once() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (state, peer) = silent_client().await;
            refused_at_once(state, peer, b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n").await;
        });
    }

    /// The header check's bounds (#1024).
    #[test]
    fn a_record_header_is_checked_by_type_version_and_size() {
        let header = |kind: u8, major: u8, size: u16| {
            let [high, low] = size.to_be_bytes();
            plausible_header(&[kind, major, 3, high, low])
        };
        for kind in 20..=24 {
            assert!(header(kind, 3, 512), "content type {kind}");
        }
        assert!(!header(19, 3, 512) && !header(25, 3, 512) && !header(b'G', 3, 512));
        assert!(!header(22, 2, 512) && !header(22, 4, 512));
        assert!(header(22, 3, 18432) && !header(22, 3, 18433));
    }

    /// The check does not refuse a real record that has not arrived whole: a
    /// ClientHello's header and its first bytes keep the handshake waiting.
    #[test]
    fn a_partial_client_hello_keeps_the_handshake_waiting() {
        use tokio::io::AsyncWriteExt;
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (state, mut peer) = server_side().await;
            peer.write_all(&[0x16, 0x03, 0x01, 0x02, 0x00, 0x01, 0x00, 0x01, 0xfc]).await.unwrap();
            let waited = tokio::time::timeout(Duration::from_millis(300), state.negotiate()).await;
            assert!(waited.is_err(), "a partial record must keep the handshake waiting");
        });
    }

    /// Two states that have shaken hands over localhost, with the certificate of `std/net/tls.ok`.
    async fn pair() -> (Rc<Tls>, Rc<Tls>) {
        use rustls::pki_types::pem::PemObject;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (client, accepted) = tokio::join!(tokio::net::TcpStream::connect(address), listener.accept());
        let provider = Arc::new(provider());
        let source = include_str!("../../../../../std/net/tls.ok");
        let pem = |name: &str| {
            let text = source.split_once(&format!("hidden const {name} = \"")).unwrap().1.split_once('"').unwrap().0;
            text.replace("\\n", "\n")
        };
        let chain = vec![CertificateDer::from_pem_slice(pem("TLS_TEST_CERTIFICATE").as_bytes()).unwrap()];
        let key = PrivateKeyDer::from_pem_slice(pem("TLS_TEST_KEY").as_bytes()).unwrap();
        let server = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions().unwrap().with_no_client_auth()
            .with_single_cert(chain, key).unwrap();
        let config = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions().unwrap().dangerous()
            .with_custom_certificate_verifier(Arc::new(Deferred(provider))).with_no_client_auth();
        let client_engine = ClientConnection::new(Arc::new(config), server_name("localhost").unwrap()).unwrap();
        let server_engine = ServerConnection::new(Arc::new(server)).unwrap();
        let client = Rc::new(Tls::new(Connection::Client(client_engine), Rc::new(Transport::from(client.unwrap()))));
        let server = Rc::new(Tls::new(Connection::Server(server_engine), Rc::new(Transport::from(accepted.unwrap().0))));
        let (one, other) = tokio::join!(client.negotiate(), server.negotiate());
        one.unwrap();
        other.unwrap();
        (client, server)
    }

    /// A read takes the records that have arrived, up to its limit, and what it leaves is read next, in order.
    #[test]
    fn a_read_takes_the_records_that_have_arrived() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (client, server) = pair().await;
            for part in ["one ", "two ", "three"] {
                client.send(part.as_bytes()).await.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(server.receive(6).await.unwrap(), b"one tw");
            assert_eq!(server.receive(1).await.unwrap(), b"o");
            // What a cancelled read had taken goes before the rest.
            server.return_plain(b"two".to_vec());
            assert_eq!(server.receive(2).await.unwrap(), b"tw");
            assert_eq!(server.receive(1).await.unwrap(), b"o");
            assert_eq!(server.receive(100).await.unwrap(), b" three");
            let large: Vec<u8> = (0..1_000_000u32).map(|at| at.to_le_bytes()[0]).collect();
            let (sent, got) = tokio::join!(client.send(&large), async {
                let mut got = Vec::new();
                while got.len() < large.len() {
                    got.extend(server.receive(CHUNK).await.unwrap());
                }
                got
            });
            sent.unwrap();
            assert!(got == large);
        });
    }

    /// What came before a record that is refused is read first, and the refusal is not forgotten; the same with an end.
    #[test]
    fn plaintext_before_a_refused_record_is_delivered() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (client, server) = pair().await;
            client.send(b"good").await.unwrap();
            client.socket().unwrap().try_write(&[23, 3, 3, 0, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20]).unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(server.receive(100).await.unwrap(), b"good");
            assert!(matches!(server.receive(100).await, Err(Stop::Protocol(_))));

            let (client, server) = pair().await;
            client.send(b"last").await.unwrap();
            client.connection.borrow_mut().send_close_notify();
            client.flush().await.unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(server.receive(100).await.unwrap(), b"last");
            assert_eq!(server.receive(100).await.unwrap(), b"");

            let (client, server) = pair().await;
            client.send(b"half").await.unwrap();
            // A socket closed with the server's tickets unread would be a reset and not an end.
            assert!(tokio::time::timeout(Duration::from_millis(50), client.receive(1)).await.is_err());
            client.abort();
            drop(client);
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(server.receive(100).await.unwrap(), b"half");
            assert!(matches!(server.receive(100).await, Err(Stop::Truncated)));
        });
    }

    /// #1011: a close from another operation (the `Abort` guard of a failed
    /// write, a refused `authorize`) wakes a pending read at once, and the
    /// failure names the read, not `close`.
    #[test]
    fn abort_wakes_a_pending_operation_of_another_kind() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (state, _peer) = silent_client().await;
            let reader = state.clone();
            let n = Native::TlsTransportRead;
            let mut pending = Box::pin(interruptible(n, state.changed.subscribe(), async move {
                reader.receive(16).await.map_err(|stop| stop.failure(&reader, n, "Cannot read TLS connection"))
            }));
            let waker = std::task::Waker::noop();
            assert!(pending.as_mut().poll(&mut std::task::Context::from_waker(waker)).is_pending());
            state.abort();
            assert!(state.closed());
            let ended = tokio::time::timeout(Duration::from_secs(1), pending).await;
            let failure = ended.expect("the pending read must wake on abort").unwrap_err();
            assert_eq!(failure.code, "already_closed");
            assert_eq!(failure.operation, n.symbol());
        });
    }
}
