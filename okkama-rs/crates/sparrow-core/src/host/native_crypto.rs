//! Thin RustCrypto adapter; cryptographic state stays in Rust, independently
//! of either interpreter. Digest updates preserve immutable snapshot semantics.
use crate::host::*;
use okkama_runtime_abi::{Native, NativeFailure};
pub(crate) fn handles(native: Native) -> bool {
    matches!(
        native,
        Native::HostCrypto
            | Native::DigestDigestOf
            | Native::DigestDigestOfText
            | Native::DigestDigestAfter
            | Native::DigestDigestAfterText
            | Native::DigestDigestValue
            | Native::DigestDigestHex
            | Native::PasswordHash
            | Native::PasswordMatches
    )
}
/// A digest of what it has been fed (`runtime/digest`, #1720); `length` is that of an extendable output.
#[derive(Clone, Debug)]
pub(crate) struct Digest {
    hasher: okkama_native::Hasher,
    length: usize,
}

fn length(heap: &Heap, value: Slot) -> Result<usize, okkama_native::Error> {
    heap.integer(value)
        .ok()
        .and_then(|n| n.to_i64())
        .filter(|n| (0..=i32::MAX as i64).contains(n))
        .map(|n| n as usize)
        .ok_or(okkama_native::Error::Invalid(
            "Digest length is out of range".into(),
        ))
}
/// The failure of an operation as the program sees it.
fn refusal(native: Native, error: &okkama_native::Error) -> NativeFailure {
    let code = match error {
        okkama_native::Error::Invalid(_) => "invalid_input",
        okkama_native::Error::Authentication(_) => "permission_denied",
        okkama_native::Error::Unsupported(_) => "unsupported",
        okkama_native::Error::Failed(_) => "unexpected",
    };
    NativeFailure {
        domain: "core.crypto".into(),
        code: code.into(),
        operation: native.symbol().into(),
        message: error.message().into(),
    }
}

/// An operation on a password, off the thread of the program (#1889): Argon2 is slow and takes memory on purpose,
/// so no more of them run at once than the host has processors. The arguments are zeroed when it ends.
async fn password_operation(
    native: Native,
    operation: &'static str,
    arguments: Vec<zeroize::Zeroizing<Vec<u8>>>,
) -> Result<Vec<u8>, NativeFailure> {
    let work = move || {
        let slices = arguments.iter().map(|part| part.as_slice()).collect::<Vec<_>>();
        okkama_native::call(operation, &slices)
    };
    #[cfg(feature = "host")]
    let result = {
        static SLOTS: std::sync::OnceLock<std::sync::Arc<tokio::sync::Semaphore>> = std::sync::OnceLock::new();
        let slots = SLOTS.get_or_init(|| {
            let processors = std::thread::available_parallelism().map_or(1, |count| count.get());
            std::sync::Arc::new(tokio::sync::Semaphore::new(processors))
        });
        super::blocking::run(slots.clone(), work)
            .await
            .unwrap_or_else(|| Err(okkama_native::Error::Failed("the thread for Argon2 failed".into())))
    };
    #[cfg(not(feature = "host"))]
    let result = work();
    result.map_err(|error| refusal(native, &error))
}

impl Heap {
    fn digest(&self, value: Slot) -> Result<&Digest, Error> {
        if value.kind() != HANDLE {
            return Err(Error("expected native DigestState handle".into()));
        }
        match self.handles.get(value.bits)? {
            Handle::Digest(state) => Ok(state),
            _ => Err(Error("expected native DigestState handle".into())),
        }
    }
    fn digest_new(&mut self, state: Digest) -> Result<Outcome, Error> {
        Ok(Outcome::Value(Slot {
            tag: HANDLE,
            bits: self.handles.allocate(Handle::Digest(Box::new(state)))?,
        }))
    }
    fn crypto_failure(
        &mut self,
        native: Native,
        error: okkama_native::Error,
    ) -> Result<Outcome, Error> {
        let payload = self.native_failure_new(refusal(native, &error))?;
        self.failure_new(crate::host::FailureKind::Native(payload))
            .map(Outcome::Failure)
    }
    pub(crate) fn native_crypto(
        &mut self,
        native: Native,
        args: &[Slot],
    ) -> Result<Outcome, Error> {
        match native {
            Native::HostCrypto => {
                // The arguments may be keys and passwords: their copies are
                // zeroed once the operation has them (#1015).
                let parts = self
                    .elements(args[1])?
                    .iter()
                    .map(|part| self.native_bytes(*part).map(zeroize::Zeroizing::new))
                    .collect::<Result<Vec<_>, _>>()?;
                let slices = parts.iter().map(|part| part.as_slice()).collect::<Vec<_>>();
                let result = okkama_native::call(self.text(args[0])?, &slices);
                drop(slices);
                drop(parts);
                match result {
                    Ok(bytes) => self.native_byte_array(bytes).map(Outcome::Value),
                    Err(error) => self.crypto_failure(native, error),
                }
            }
            Native::PasswordHash => {
                let secret = |bytes: Vec<u8>| zeroize::Zeroizing::new(bytes);
                let mut arguments = vec![secret(self.native_bytes(args[0])?), secret(self.native_bytes(args[1])?)];
                for cost in &args[2..5] {
                    arguments.push(secret(self.bigint(*cost)?.to_string().into_bytes()));
                }
                self.native_io(async move {
                    let text = password_operation(native, "argon2-phc", arguments).await?;
                    Ok(String::from_utf8_lossy(&text).into_owned())
                }).map(Outcome::Value)
            }
            Native::PasswordMatches => {
                let arguments = vec![
                    zeroize::Zeroizing::new(self.text(args[0])?.as_bytes().to_vec()),
                    zeroize::Zeroizing::new(self.native_bytes(args[1])?),
                ];
                self.native_io(async move {
                    Ok(password_operation(native, "argon2-verify", arguments).await? == [1])
                }).map(Outcome::Value)
            }
            Native::DigestDigestOf | Native::DigestDigestOfText => {
                let made = length(self, args[2]).and_then(|length| {
                    let key = self.byte_slice(args[1]).map_err(|error| okkama_native::Error::Failed(error.0))?;
                    Ok((okkama_native::Hasher::new(self.text(args[0]).unwrap_or(""), &key, length)?, length))
                });
                match made {
                    Ok((mut hasher, length)) => {
                        if native == Native::DigestDigestOf {
                            hasher.update(&self.byte_slice(args[3])?);
                        } else {
                            hasher.update(self.text(args[3])?.as_bytes());
                        }
                        self.digest_new(Digest { hasher, length })
                    }
                    Err(error) => self.crypto_failure(native, error),
                }
            }
            Native::DigestDigestAfter | Native::DigestDigestAfterText => {
                let mut next = self.digest(args[0])?.clone();
                if native == Native::DigestDigestAfter {
                    next.hasher.update(&self.byte_slice(args[1])?);
                } else {
                    next.hasher.update(self.text(args[1])?.as_bytes());
                }
                self.digest_new(next)
            }
            Native::DigestDigestValue | Native::DigestDigestHex => {
                let state = self.digest(args[0])?;
                match state.hasher.finish(state.length) {
                    Ok(bytes) if native == Native::DigestDigestValue => self.native_byte_array(bytes).map(Outcome::Value),
                    Ok(bytes) => {
                        let mut hex = String::with_capacity(bytes.len() * 2);
                        for byte in bytes {
                            hex.extend([byte >> 4, byte & 15].map(|digit| char::from(b"0123456789abcdef"[usize::from(digit)])));
                        }
                        Ok(Outcome::Value(Slot { bits: self.core_mut().allocate_text(&hex), tag: STR }))
                    }
                    Err(error) => self.crypto_failure(native, error),
                }
            }
            _ => Err(Error("invalid crypto provider".into())),
        }
    }
}


#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use std::{future::Future, task::{Context, Poll, Waker}};

    fn arguments(parts: &[&[u8]]) -> Vec<zeroize::Zeroizing<Vec<u8>>> {
        parts.iter().map(|part| zeroize::Zeroizing::new(part.to_vec())).collect()
    }

    /// #1889: the thread of the program goes on while Argon2 computes. A future that hashed in place would be ready
    /// when it is polled first.
    #[test]
    fn a_password_is_hashed_off_the_thread_of_the_program() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let parts = arguments(&[b"correct horse", b"saltsaltsaltsalt", b"8192", b"2", b"1"]);
            let mut hashing = Box::pin(password_operation(Native::PasswordHash, "argon2-phc", parts));
            assert!(matches!(hashing.as_mut().poll(&mut Context::from_waker(Waker::noop())), Poll::Pending));
            let stored = hashing.await.unwrap();
            assert!(stored.starts_with(b"$argon2id$v=19$m=8192,t=2,p=1$"));
            for (attempt, expected) in [(&b"correct horse"[..], 1), (b"wrong horse", 0)] {
                let parts = arguments(&[&stored, attempt]);
                assert_eq!(password_operation(Native::PasswordMatches, "argon2-verify", parts).await.unwrap(), [expected]);
            }
            let refused = password_operation(Native::PasswordMatches, "argon2-verify", arguments(&[b"$argon2id$x", b"a"])).await;
            assert_eq!(refused.unwrap_err().code, "invalid_input");
        });
    }
}
