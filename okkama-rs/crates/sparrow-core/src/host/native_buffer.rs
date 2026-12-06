//! Mutable byte storage lives entirely in Rust. Front reads do not shift the
//! unread suffix; snapshots are immutable Okkama arrays.
use crate::host::*;
use okkama_runtime_abi::{Native, NativeFailure};
use std::collections::VecDeque;
#[derive(Debug)]
pub(crate) struct Buffer {
    bytes: VecDeque<u8>,
    closed: bool,
}
pub(crate) fn handles(native: Native) -> bool {
    use Native::*;
    matches!(
        native,
        BufferStateCreate
            | BufferStateRead
            | BufferStateAppend
            | BufferStateBytes
            | BufferStateSize
            | BufferStateClosed
            | BufferStateClose
            | TextBufferCreate
            | TextBufferAppend
            | TextBufferText
    )
}
impl Heap {
    fn buffer_failure(
        &mut self,
        native: Native,
        code: &str,
        message: &str,
    ) -> Result<Outcome, Error> {
        let payload = self.native_failure_new(NativeFailure {
            domain: "core.buffer".into(),
            code: code.into(),
            operation: native.symbol().into(),
            message: message.into(),
        })?;
        self.failure_new(crate::host::FailureKind::Native(payload))
            .map(Outcome::Failure)
    }
    pub(crate) fn native_buffer(
        &mut self,
        native: Native,
        args: &[Slot],
    ) -> Result<Outcome, Error> {
        use Native::*;
        // Text built piece by piece (#139): appending does not copy the text so far.
        match native {
            TextBufferCreate => {
                return Ok(Outcome::Value(Slot { tag: HANDLE, bits: self.handles.allocate(Handle::TextBuffer(String::new()))? }));
            }
            TextBufferAppend => {
                let added = self.text(args[1])?.to_owned();
                let Handle::TextBuffer(text) = self.handles.get_mut(args[0].bits)? else {
                    return Err(Error("expected native TextBufferState handle".into()));
                };
                text.push_str(&added);
                return Ok(Outcome::Value(Slot::boolean(true)));
            }
            TextBufferText => {
                let Handle::TextBuffer(text) = self.handles.get(args[0].bits)? else {
                    return Err(Error("expected native TextBufferState handle".into()));
                };
                let text = text.clone();
                return Ok(Outcome::Value(self.allocate_text(text)?));
            }
            _ => {}
        }
        if native == BufferStateCreate {
            let bytes = self.native_bytes(args[0])?.into();
            return Ok(Outcome::Value(Slot {
                tag: HANDLE,
                bits: self.handles.allocate(Handle::Buffer(Buffer {
                    bytes,
                    closed: false,
                }))?,
            }));
        }
        if args[0].kind() != HANDLE {
            return Err(Error("expected native BufferState handle".into()));
        }
        // Preserve provider ordering: append validates its bytes before checking
        // closed state; read checks closed state before its positive limit.
        let append = if native == BufferStateAppend {
            Some(self.native_bytes(args[1])?)
        } else {
            None
        };
        let Handle::Buffer(buffer) = self.handles.get(args[0].bits)? else {
            return Err(Error("expected native BufferState handle".into()));
        };
        if buffer.closed && !matches!(native, BufferStateClosed | BufferStateClose) {
            return self.buffer_failure(native, "already_closed", "Byte buffer is already closed");
        }
        let count = if native == BufferStateRead {
            match self.integer(args[1])? {
                Integer::Small(n) if n > 0 => (n as usize).min(buffer.bytes.len()),
                Integer::Big(n) if n.sign() == num_bigint::Sign::Plus => buffer.bytes.len(),
                _ => {
                    return self.buffer_failure(
                        native,
                        "invalid_input",
                        "Buffer read limit must be positive",
                    );
                }
            }
        } else {
            0
        };
        let Handle::Buffer(buffer) = self.handles.get_mut(args[0].bits)? else {
            unreachable!()
        };
        match native {
            BufferStateRead => {
                let bytes = front(&mut buffer.bytes, count);
                self.native_byte_array(bytes).map(Outcome::Value)
            }
            BufferStateAppend => {
                let added = append.expect("validated append");
                let size = added.len();
                buffer.bytes.extend(added);
                Ok(Outcome::Value(Slot::small(size as i64)))
            }
            BufferStateBytes => {
                let bytes = contents(&buffer.bytes);
                self.native_byte_array(bytes).map(Outcome::Value)
            }
            BufferStateSize => Ok(Outcome::Value(Slot::small(buffer.bytes.len() as i64))),
            BufferStateClosed => Ok(Outcome::Value(Slot::boolean(buffer.closed))),
            BufferStateClose => {
                let changed = !buffer.closed;
                buffer.closed = true;
                buffer.bytes = VecDeque::new();
                Ok(Outcome::Value(Slot::boolean(changed)))
            }
            _ => Err(Error("invalid buffer provider".into())),
        }
    }
}

/// Every byte of `bytes`, in order: the deque's two slices copied whole
/// (#1305: collecting its iterator went byte by byte, a quarter of an HTTP/2
/// upload's time in its body and frame buffers).
fn contents(bytes: &VecDeque<u8>) -> Vec<u8> {
    let (first, second) = bytes.as_slices();
    let mut copied = Vec::with_capacity(first.len() + second.len());
    copied.extend_from_slice(first);
    copied.extend_from_slice(second);
    copied
}

/// The first `count` bytes of `bytes` (at most its length), removed from it,
/// copied slice by slice as [`contents`] does.
fn front(bytes: &mut VecDeque<u8>, count: usize) -> Vec<u8> {
    let count = count.min(bytes.len());
    let (first, second) = bytes.as_slices();
    let mut taken = Vec::with_capacity(count);
    let head = count.min(first.len());
    taken.extend_from_slice(&first[..head]);
    taken.extend_from_slice(&second[..count - head]);
    bytes.drain(..count);
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A deque whose bytes wrap around the end of its storage when `wrapped`.
    fn deque(size: usize, wrapped: bool) -> VecDeque<u8> {
        let mut bytes = VecDeque::with_capacity(size + 1);
        if wrapped {
            // The head moved past the middle of the storage, so the bytes that
            // follow run past its end (the capacity is never exceeded). One
            // filler byte stays while they are added: an emptied deque starts
            // again at the front of its storage.
            let gap = bytes.capacity() - size / 2;
            bytes.extend((0..gap).map(|i| 200u8.wrapping_add(i as u8)));
            bytes.drain(..gap - 1);
            bytes.extend((0..size).map(|i| i as u8));
            bytes.pop_front();
        } else {
            bytes.extend((0..size).map(|i| i as u8));
        }
        bytes
    }

    /// #1305: a snapshot and a front read copy slices, and give what the byte
    /// by byte iterator gave, for deques split across their storage or not,
    /// at every read size, the rest left in order.
    #[test]
    fn buffer_reads_copy_slices_in_order() {
        for size in [0usize, 1, 7, 64, 1000] {
            for wrapped in [false, true] {
                let bytes = deque(size, wrapped);
                if wrapped && size > 1 {
                    assert!(!bytes.as_slices().1.is_empty(), "{size}: the deque should wrap");
                }
                let expected: Vec<u8> = bytes.iter().copied().collect();
                assert_eq!(contents(&bytes), expected, "{size} {wrapped}");
                for count in [0usize, 1, size / 3, size / 2 + 1, size, size + 5] {
                    // A clone would be contiguous: each read gets a deque of the same shape.
                    let mut taken = deque(size, wrapped);
                    let front_bytes = front(&mut taken, count);
                    let kept = count.min(size);
                    assert_eq!(front_bytes, expected[..kept], "{size} {wrapped} {count}");
                    assert_eq!(taken.iter().copied().collect::<Vec<u8>>(), expected[kept..], "{size} {wrapped} {count}");
                }
            }
        }
    }
}
