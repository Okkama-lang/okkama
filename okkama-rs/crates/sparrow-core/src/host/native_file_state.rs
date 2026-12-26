//! Lazy files keep Rust buffers and OS resources outside the VM object graph.
use crate::host::{
    Error,
    handle::Handle,
    ProviderError,
    native_file::RawFile,
    native_fs::{fail, host},
    *,
};
use num_traits::ToPrimitive;
use okkama_runtime_abi::Native;
use okkama_runtime_core::codec;
use std::{
    cell::{Cell, RefCell},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
};
/// Writes are handed to the host in pieces of this many bytes, or by a flush, a sync, a read, a seek, a released lock or
/// the close.
const WRITE_BUFFER: usize = 1 << 16;
#[derive(Debug)]
pub(crate) struct FileState {
    pub(crate) path: PathBuf,
    /// A temporary file's path as the program spelled it.
    pub(crate) shown: String,
    pub(crate) temporary: bool,
    pub(crate) delete_on_close: Option<PathBuf>,
    flags: i64,
    encoding: String,
    channel: Option<RawFile>,
    /// Bytes read and not given out yet, from `start` on.
    buffer: Vec<u8>,
    start: usize,
    eof: bool,
    /// Bytes written and not handed to the host yet (#1725). Never together with read bytes: either side settles the
    /// other first.
    written: Vec<u8>,
    pub(crate) closed: bool,
    lock: Option<Rc<FileLock>>,
}
#[derive(Debug)]
pub(crate) struct FileLock {
    owner: Weak<RefCell<FileState>>,
    closed: Cell<bool>,
}
impl FileState {
    fn cleanup(&mut self, n: Native) -> Result<(), ProviderError> {
        if let Some(path) = &self.delete_on_close {
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(host(n, e)),
            }
            self.delete_on_close = None;
        }
        Ok(())
    }
    /// Hands the written bytes to the host. They are gone from the buffer whatever happens, so one failure is told
    /// once and not again by the close.
    pub(crate) fn settle(&mut self, n: Native) -> Result<(), ProviderError> {
        if self.written.is_empty() {
            return Ok(());
        }
        let bytes = std::mem::take(&mut self.written);
        let append = self.flags & 16 != 0;
        let Some(channel) = self.channel.as_mut() else {
            return Err(fail(n, "already_closed", "File is closed"));
        };
        let file = channel.open(n)?;
        if append {
            file.seek(SeekFrom::End(0)).map_err(|e| host(n, e))?;
        }
        // A short write goes on with the rest, so the caller sees either every byte written or the host's own
        // failure (#122).
        crate::host::native_fs::write_all_or_fault(file, &bytes).map_err(|e| host(n, e))
    }
    /// Puts `bytes` after what was written; a large piece goes to the host at once.
    fn put(&mut self, n: Native, bytes: &[u8]) -> Result<(), ProviderError> {
        self.written.extend_from_slice(bytes);
        if self.written.len() >= WRITE_BUFFER { self.settle(n) } else { Ok(()) }
    }
    pub(crate) fn temporary(path: PathBuf, shown: String, channel: RawFile) -> Self {
        Self {
            delete_on_close: Some(path.clone()),
            path,
            shown,
            temporary: true,
            flags: 3,
            encoding: "UTF-8".into(),
            channel: Some(channel),
            buffer: vec![],
            start: 0,
            eof: false,
            written: vec![],
            closed: false,
            lock: None,
        }
    }
    pub(crate) fn seal(&mut self, n: Native) -> Result<(), ProviderError> {
        self.settle(n)?;
        if let Some(mut channel) = self.channel.take() {
            channel.close(n)?;
        }
        if let Some(lock) = self.lock.take() {
            lock.closed.set(true);
        }
        self.closed = true;
        Ok(())
    }
    fn opened(&mut self, n: Native, cwd: &Path) -> Result<&mut RawFile, ProviderError> {
        if self.closed {
            return Err(fail(n, "already_closed", "File is closed"));
        }
        if self.channel.is_none() {
            self.channel = Some(RawFile::create(
                n,
                &cwd.join(&self.path),
                self.flags,
                0o666,
            )?);
        }
        Ok(self.channel.as_mut().expect("opened"))
    }
    fn prepare(
        &mut self,
        n: Native,
        cwd: &Path,
        write: bool,
    ) -> Result<(), ProviderError> {
        if self.closed {
            return Err(fail(n, "already_closed", "File is closed"));
        }
        if self.flags & if write { 2 } else { 1 } == 0 {
            return Err(fail(
                n,
                "invalid_input",
                "File mode does not permit operation",
            ));
        }
        self.opened(n, cwd)?;
        if !write {
            self.settle(n)?;
        }
        if write && self.buffer.len() > self.start {
            let back = (self.buffer.len() - self.start) as i64;
            self.opened(n, cwd)?
                .open(n)?
                .seek(SeekFrom::Current(-back))
                .map_err(|e| host(n, e))?;
            self.buffer.clear();
            self.start = 0;
            self.eof = false;
        }
        Ok(())
    }
    fn fill(&mut self, n: Native, cwd: &Path) -> Result<(), ProviderError> {
        if self.start != 0 {
            self.buffer.drain(..self.start);
            self.start = 0;
        }
        let mut bytes = [0; 8192];
        let size = self
            .opened(n, cwd)?
            .open(n)?
            .read(&mut bytes)
            .map_err(|e| host(n, e))?;
        if size == 0 {
            self.eof = true;
        } else {
            self.buffer.extend_from_slice(&bytes[..size]);
        }
        Ok(())
    }
    /// Makes what was written durable: `sync_all`, which is fsync and
    /// F_FULLFSYNC on macOS (#122). A file never written is opened first, as
    /// a flush opens it.
    pub(crate) fn sync(&mut self, n: Native, cwd: &Path) -> Result<(), ProviderError> {
        if self.closed {
            return Err(fail(n, "already_closed", "File is closed"));
        }
        if self.flags & 2 == 0 {
            return Err(fail(n, "invalid_input", "File is not writable"));
        }
        self.opened(n, cwd)?;
        self.settle(n)?;
        let file = self.opened(n, cwd)?.open(n)?;
        crate::host::native_fs::injected_fault("file_sync").and_then(|()| file.sync_all()).map_err(|e| host(n, e))
    }
    /// Closes the file whatever the last write does; its failure is the answer. The bytes of a temporary file that goes
    /// with the close are not written.
    pub(crate) fn close(&mut self, n: Native) -> Result<(), ProviderError> {
        let settled = if self.delete_on_close.is_some() {
            self.written.clear();
            Ok(())
        } else {
            self.settle(n)
        };
        if let Some(mut channel) = self.channel.take() {
            channel.close(n)?;
        }
        if let Some(lock) = self.lock.take() {
            lock.closed.set(true);
        }
        self.buffer.clear();
        self.start = 0;
        self.closed = true;
        self.cleanup(n)?;
        settled
    }
}
impl Drop for FileState {
    fn drop(&mut self) {
        let _ = self.close(Native::FsFileStateClose);
    }
}
fn encoding(s: &str) -> Option<(usize, bool)> {
    Some(match s {
        "UTF-8" => (1, false),
        "UTF-16LE" => (2, false),
        "UTF-16BE" => (2, true),
        "UTF-32LE" => (4, false),
        "UTF-32BE" => (4, true),
        "US-ASCII" | "ISO-8859-1" => (0, false),
        _ => return None,
    })
}
fn decode(n: Native, bytes: &[u8], name: &str) -> Result<String, ProviderError> {
    match encoding(name).expect("validated encoding") {
        (0, _) if name == "US-ASCII" && !bytes.is_ascii() => Err(fail(n, "invalid_data", "Invalid ASCII text")),
        (0, _) => Ok(codec::latin1_text(bytes)),
        (width, big) => {
            codec::utf_text(bytes, width, big).ok_or_else(|| fail(n, "invalid_data", "Invalid encoded text"))
        }
    }
}
fn encode(n: Native, text: &str, name: &str) -> Result<Vec<u8>, ProviderError> {
    match encoding(name).expect("validated encoding") {
        (0, _) => codec::narrow_bytes(text, if name == "US-ASCII" { 0x7f } else { 0xff })
            .ok_or_else(|| fail(n, "invalid_data", "Text cannot be encoded")),
        (width, big) => Ok(codec::utf_bytes(text, width, big)),
    }
}
/// An LF in the encoding.
fn line_end(name: &str) -> &'static [u8] {
    match name {
        "UTF-16LE" => b"\n\0",
        "UTF-16BE" => b"\0\n",
        "UTF-32LE" => b"\n\0\0\0",
        "UTF-32BE" => b"\0\0\0\n",
        _ => b"\n",
    }
}
pub(crate) fn handles(n: Native) -> bool {
    use Native::*;
    matches!(
        n,
        FsFileStateOpen
            | FsFileStateReadText
            | FsFileStateReadLine
            | FsFileStateReadLines
            | FsFileStateRead
            | FsFileStateWrite
            | FsFileStateWriteText
            | FsFileStateFlush
            | FsFileStateSync
            | FsFileStateClose
            | FsFileStateClosed
            | FsFileStatePosition
            | FsFileStateSeek
            | FsFileStateTruncate
            | FsFileStateLock
            | FsFileStateLocked
            | FsFileStateRewriteText
            | FsFileLockClosed
            | FsFileLockClose
    )
}
impl Heap {
    pub(crate) fn file_state(&self, v: Slot) -> Result<Rc<RefCell<FileState>>, Error> {
        if v.kind() != HANDLE {
            return Err(Error("expected FileState".into()));
        }
        match self.handles.get(v.bits)? {
            Handle::FileState(s) => Ok(s.clone()),
            _ => Err(Error("expected FileState".into())),
        }
    }
    pub(crate) fn file_state_execute(
        &mut self,
        n: Native,
        a: &[Slot],
    ) -> Result<Slot, ProviderError> {
        use Native::*;
        let yes = Slot::boolean(true);
        if n == FsFileStateOpen {
            let bytes = self.native_bytes(a[0])?;
            if bytes.is_empty() || bytes.contains(&0) {
                return Err(fail(n, "invalid_input", "Invalid file path"));
            }
            let flags = match self.int64(a[1])? {
                Some(0) => 1,
                Some(1) => 2 | 4 | 8,
                Some(2) => 2 | 4 | 16,
                Some(3) => 1 | 2,
                Some(4) => 1 | 2 | 4 | 16,
                _ => return Err(fail(n, "invalid_input", "Invalid file mode")),
            };
            let name = self.text(a[2])?.to_owned();
            if encoding(&name).is_none() {
                return Err(fail(n, "unsupported", "Unsupported encoding"));
            }
            let mut state = FileState {
                shown: String::new(),
                temporary: false,
                delete_on_close: None,
                path: PathBuf::from(String::from_utf8_lossy(&bytes).as_ref()),
                flags,
                encoding: name,
                channel: None,
                buffer: vec![],
                start: 0,
                eof: false,
                written: vec![],
                closed: false,
                lock: None,
            };
            state.opened(n, &self.working_directory()?)?;
            return Ok(Slot {
                tag: HANDLE,
                bits: self
                    .handles
                    .allocate(Handle::FileState(Rc::new(RefCell::new(state))))?,
            });
        }
        if matches!(n, FsFileLockClosed | FsFileLockClose) {
            if a[0].kind() != HANDLE {
                return Err(Error("expected FileLockState".into()).into());
            }
            let Handle::FileLock(lock) = self.handles.get(a[0].bits)? else {
                return Err(Error("expected FileLockState".into()).into());
            };
            let lock = lock.clone();
            if n == FsFileLockClosed {
                return Ok(Slot::boolean(lock.closed.get()));
            }
            if lock.closed.get() {
                return Ok(yes);
            }
            if let Some(owner) = lock.owner.upgrade() {
                let mut state = owner.borrow_mut();
                // Whoever takes the lock next sees what was written under this one.
                state.settle(n)?;
                #[cfg(unix)]
                if let Some(channel) = &mut state.channel
                    && let Some(oslock) = channel.lock.take() {
                        oslock
                            .release(channel.file.as_ref().expect("open"))
                            .map_err(|e| host(n, e))?;
                    }
                state.lock = None;
            }
            lock.closed.set(true);
            return Ok(yes);
        }
        let shared = self.file_state(a[0])?;
        let mut state = shared.borrow_mut();
        if n == FsFileStateClosed {
            return Ok(Slot::boolean(state.closed));
        }
        if n == FsFileStateClose {
            state.close(n)?;
            return Ok(yes);
        }
        if state.closed {
            return Err(fail(n, "already_closed", "File is closed"));
        }
        // Only a file not opened yet asks where the program is.
        let cwd = if state.channel.is_none() { self.working_directory()? } else { PathBuf::new() };
        match n {
            FsFileStateRead => {
                let limit = self.bigint(a[1])?.into_owned();
                if limit < 0.into() {
                    return Err(fail(n, "invalid_input", "Read limit must not be negative"));
                }
                state.prepare(n, &cwd, false)?;
                // 0 is everything that is left.
                if limit == 0.into() {
                    let mut bytes = state.buffer[state.start..].to_vec();
                    state.start = state.buffer.len();
                    state
                        .opened(n, &cwd)?
                        .open(n)?
                        .read_to_end(&mut bytes)
                        .map_err(|e| host(n, e))?;
                    return Ok(self.native_byte_array(bytes)?);
                }
                let limit = limit.to_i64().unwrap_or(i64::MAX).min(1 << 26) as usize;
                // What a line read left over goes first.
                if state.start < state.buffer.len() {
                    let end = state.buffer.len().min(state.start.saturating_add(limit));
                    let bytes = state.buffer[state.start..end].to_vec();
                    state.start = end;
                    return Ok(self.native_byte_array(bytes)?);
                }
                let mut bytes = vec![0; limit];
                let size = state
                    .opened(n, &cwd)?
                    .open(n)?
                    .read(&mut bytes)
                    .map_err(|e| host(n, e))?;
                bytes.truncate(size);
                Ok(self.native_byte_array(bytes)?)
            }
            FsFileStateReadText | FsFileStateReadLine => {
                state.prepare(n, &cwd, false)?;
                let needle = line_end(&state.encoding);
                let unit = needle.len();
                // Pending bytes already searched for the line end; a fill keeps
                // the pending bytes where they are (it drains only before them).
                let mut searched = 0;
                loop {
                    if n == FsFileStateReadLine {
                        let pending = &state.buffer[state.start..];
                        if let Some(offset) = first_unit(pending, &mut searched, needle) {
                            let text = decode(n, &pending[..offset], &state.encoding);
                            state.start += offset + unit;
                            let text = text?;
                            return Ok(self.allocate_text(
                                text.strip_suffix('\r').unwrap_or(&text).to_owned(),
                            )?);
                        }
                    }
                    if state.eof {
                        if n == FsFileStateReadLine && state.start == state.buffer.len() {
                            return Err(fail(n, "end_of_input", "End of input"));
                        }
                        let text = decode(n, &state.buffer[state.start..], &state.encoding);
                        state.buffer.clear();
                        state.start = 0;
                        return Ok(self.allocate_text(text?)?);
                    }
                    state.fill(n, &cwd)?;
                }
            }
            FsFileStateReadLines => {
                state.prepare(n, &cwd, false)?;
                let target = self.int64(a[1])?.map_or(1 << 26, |v| v.clamp(1, 1 << 26)) as usize;
                let needle = line_end(&state.encoding);
                while state.buffer.len() - state.start < target && !state.eof {
                    state.fill(n, &cwd)?;
                }
                // The batch ends after its last whole line; a longer line is read whole.
                let mut searched = 0;
                let mut end = last_unit_end(&state.buffer[state.start..], &mut searched, needle);
                while end.is_none() && !state.eof {
                    state.fill(n, &cwd)?;
                    end = last_unit_end(&state.buffer[state.start..], &mut searched, needle);
                }
                let end = end.unwrap_or(state.buffer.len() - state.start);
                if end == 0 {
                    return Ok(self.allocate_array(Vec::new())?);
                }
                let text = decode(n, &state.buffer[state.start..state.start + end], &state.encoding);
                state.start += end;
                let text = text?;
                let body = text.strip_suffix('\n').unwrap_or(&text);
                let slots = body
                    .split('\n')
                    .map(|line| self.allocate_text(line.strip_suffix('\r').unwrap_or(line).to_owned()))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(self.allocate_array(slots)?)
            }
            FsFileStateWrite | FsFileStateWriteText => {
                let textual = n == FsFileStateWriteText;
                state.prepare(n, &cwd, true)?;
                let bytes = if textual {
                    let mut text = String::new();
                    for v in self.elements(a[1])? {
                        text.push_str(self.text(v)?);
                    }
                    if a[2].bits != 0 {
                        text.push('\n');
                    }
                    encode(n, &text, &state.encoding)?
                } else {
                    self.native_bytes(a[1])?
                };
                if bytes.is_empty() {
                    return Ok(Slot::small(0));
                }
                state.put(n, &bytes)?;
                Ok(Slot::small(bytes.len() as i64))
            }
            FsFileStateRewriteText => {
                state.prepare(n, &cwd, true)?;
                let mut text = String::new();
                for v in self.elements(a[1])? {
                    text.push_str(self.text(v)?);
                }
                let bytes = encode(n, &text, &state.encoding)?;
                state.buffer.clear();
                state.start = 0;
                state.eof = false;
                state.written.clear();
                let file = state.opened(n, &cwd)?.open(n)?;
                file.set_len(0).map_err(|e| host(n, e))?;
                file.seek(SeekFrom::Start(0)).map_err(|e| host(n, e))?;
                file.write_all(&bytes).map_err(|e| host(n, e))?;
                Ok(Slot::small(bytes.len() as i64))
            }
            FsFileStateLocked => {
                let mode = self
                    .int64(a[1])?
                    .filter(|v| (0..=1).contains(v))
                    .ok_or_else(|| fail(n, "invalid_input", "Invalid lock mode"))?;
                let channel = state.opened(n, &cwd)?;
                #[cfg(unix)]
                {
                    let file = channel.file.as_ref().expect("open");
                    Ok(Slot::boolean(crate::host::file_lock::Lock::held(n, file, mode == 0)?))
                }
                #[cfg(not(unix))]
                {
                    let _ = (channel, mode);
                    Err(fail(n, "unsupported", "Record locks unavailable"))
                }
            }
            // sync is the durable one: fsync, F_FULLFSYNC on macOS (#122).
            FsFileStateFlush => {
                if state.flags & 2 == 0 {
                    return Err(fail(n, "invalid_input", "File is not writable"));
                }
                state.opened(n, &cwd)?;
                state.settle(n)?;
                Ok(yes)
            }
            FsFileStateSync => {
                state.sync(n, &cwd)?;
                Ok(yes)
            }
            FsFileStatePosition | FsFileStateSeek | FsFileStateTruncate => {
                if n == FsFileStateTruncate && state.flags & 2 == 0 {
                    return Err(fail(n, "invalid_input", "File is not writable"));
                }
                state.opened(n, &cwd)?;
                state.settle(n)?;
                // The position of the program is behind the host's by what was read ahead.
                let ahead = (state.buffer.len() - state.start) as u64;
                if n == FsFileStateTruncate {
                    let size = self.bigint(a[1])?.into_owned();
                    if size.sign() == num_bigint::Sign::Minus {
                        return Err(fail(n, "invalid_input", "Negative truncate size"));
                    }
                    // What was read ahead may be cut off: the host's position goes back to the program's.
                    if ahead > 0 {
                        let file = state.opened(n, &cwd)?.open(n)?;
                        file.seek(SeekFrom::Current(-(ahead as i64))).map_err(|e| host(n, e))?;
                        state.buffer.clear();
                        state.start = 0;
                        state.eof = false;
                    }
                    state
                        .opened(n, &cwd)?
                        .open(n)?
                        .set_len(size.to_i64().unwrap_or(i64::MAX) as u64)
                        .map_err(|e| host(n, e))?;
                    return Ok(yes);
                }
                if n == FsFileStatePosition {
                    let position = state.opened(n, &cwd)?.open(n)?.stream_position().map_err(|e| host(n, e))?;
                    return Ok(Slot::small(position.saturating_sub(ahead) as i64));
                }
                let offset = self.bigint(a[1])?.into_owned();
                let origin = self
                    .int64(a[2])?
                    .filter(|v| (0..=2).contains(v))
                    .ok_or_else(|| fail(n, "invalid_input", "Invalid seek origin"))?;
                let file = state.opened(n, &cwd)?.open(n)?;
                let base = match origin {
                    0 => 0,
                    1 => file.stream_position().map_err(|e| host(n, e))?.saturating_sub(ahead),
                    _ => file.metadata().map_err(|e| host(n, e))?.len(),
                };
                let target = (num_bigint::BigInt::from(base) + offset)
                    .to_i64()
                    .filter(|v| *v >= 0)
                    .ok_or_else(|| fail(n, "invalid_input", "Invalid seek target"))?;
                file.seek(SeekFrom::Start(target as u64))
                    .map_err(|e| host(n, e))?;
                state.buffer.clear();
                state.start = 0;
                state.eof = false;
                Ok(Slot::small(target))
            }
            FsFileStateLock => {
                if state.lock.as_ref().is_some_and(|l| !l.closed.get()) {
                    return Err(fail(n, "invalid_input", "File already has a live lock"));
                }
                let mode = self
                    .int64(a[1])?
                    .filter(|v| (0..=1).contains(v))
                    .ok_or_else(|| fail(n, "invalid_input", "Invalid lock mode"))?;
                let wait = self
                    .int64(a[2])?
                    .filter(|v| (0..=1).contains(v))
                    .ok_or_else(|| fail(n, "invalid_input", "Invalid lock waiting mode"))?;
                if state.flags & if mode == 0 { 1 } else { 2 } == 0 {
                    return Err(fail(n, "invalid_input", "File mode does not permit lock"));
                }
                let channel = state.opened(n, &cwd)?;
                #[cfg(unix)]
                {
                    channel.lock = Some(
                        crate::host::file_lock::Lock::acquire(
                            n,
                            channel.file.as_ref().expect("open"),
                            mode == 0,
                            wait == 0,
                        )
                        .map_err(|e| match e {
                            ProviderError::Native(e) if e.code == "invalid_input" => {
                                fail(n, "would_block", "File lock unavailable")
                            }
                            e => e,
                        })?
                        .ok_or_else(|| fail(n, "would_block", "File lock unavailable"))?,
                    );
                }
                #[cfg(not(unix))]
                {
                    let _ = (channel, mode, wait);
                    return Err(fail(n, "unsupported", "Record locks unavailable"));
                }
                let lock = Rc::new(FileLock {
                    owner: Rc::downgrade(&shared),
                    closed: Cell::new(false),
                });
                state.lock = Some(lock.clone());
                Ok(Slot {
                    tag: HANDLE,
                    bits: self.handles.allocate(Handle::FileLock(lock))?,
                })
            }
            _ => Err(Error("unsupported file state native".into()).into()),
        }
    }
}

/// The offset of the first `needle` in `pending` at or after `*searched`, a
/// multiple of the needle's length (the encoding's code unit). Without one,
/// `*searched` moves past the whole units searched, so the search after the
/// next fill looks only at the new bytes: a long line cost O(L²) when every
/// fill searched from the start again (#1013).
fn first_unit(pending: &[u8], searched: &mut usize, needle: &[u8]) -> Option<usize> {
    let unit = needle.len();
    let from = *searched;
    let found = if unit == 1 {
        memchr::memchr(needle[0], &pending[from..]).map(|i| from + i)
    } else {
        pending[from..].chunks_exact(unit).position(|v| v == needle).map(|i| from + i * unit)
    };
    if found.is_none() {
        *searched = pending.len() - pending.len() % unit;
    }
    found
}

/// The end of the last `needle` in `pending`, searching only at or after
/// `*searched` (the bytes before it hold none); like [`first_unit`], it moves
/// `*searched` when there is none.
fn last_unit_end(pending: &[u8], searched: &mut usize, needle: &[u8]) -> Option<usize> {
    let unit = needle.len();
    let from = *searched;
    let found = if unit == 1 {
        memchr::memrchr(needle[0], &pending[from..]).map(|i| from + i + 1)
    } else {
        pending[from..].chunks_exact(unit).rposition(|v| v == needle).map(|i| from + (i + 1) * unit)
    };
    if found.is_none() {
        *searched = pending.len() - pending.len() % unit;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{first_unit, last_unit_end};

    /// #1013: after a fill, the search for the line end resumes where the
    /// last one stopped. A needle planted in the searched bytes afterwards is
    /// not seen, which shows the old bytes are not searched again.
    #[test]
    fn a_line_search_resumes_after_the_searched_bytes() {
        let mut pending = b"abcdefg".to_vec();
        let mut searched = 0;
        assert_eq!(first_unit(&pending, &mut searched, b"\n"), None);
        assert_eq!(searched, 7);
        pending[2] = b'\n';
        pending.extend_from_slice(b"hi\njk");
        assert_eq!(first_unit(&pending, &mut searched, b"\n"), Some(9));
        // Two-byte units stay aligned: the odd tail waits for its pair.
        let mut wide = b"a\0b\0c".to_vec();
        let mut searched = 0;
        assert_eq!(first_unit(&wide, &mut searched, b"\n\0"), None);
        assert_eq!(searched, 4);
        wide.extend_from_slice(b"\0\n\0");
        assert_eq!(first_unit(&wide, &mut searched, b"\n\0"), Some(6));
    }

    /// The batch search finds the last line end; after a fill it looks only
    /// at the new bytes.
    #[test]
    fn a_batch_search_finds_the_last_line_end_in_new_bytes() {
        let mut searched = 0;
        assert_eq!(last_unit_end(b"a\nb\nc", &mut searched, b"\n"), Some(4));
        let mut searched = 0;
        let mut pending = b"abc".to_vec();
        assert_eq!(last_unit_end(&pending, &mut searched, b"\n"), None);
        // A needle planted in the searched bytes is not seen.
        pending[1] = b'\n';
        pending.extend_from_slice(b"de");
        assert_eq!(last_unit_end(&pending, &mut searched, b"\n"), None);
        assert_eq!(searched, 5);
        pending.extend_from_slice(b"\nf");
        assert_eq!(last_unit_end(&pending, &mut searched, b"\n"), Some(6));
    }
}
