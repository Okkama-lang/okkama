// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1300: large `@byte` values without a copy on the VM thread, over the extras' revision 2.
//!
//! [`HeldBytes`] is an argument the host keeps readable for the whole call (a retained view), so a blocking function
//! reads it in `execute` instead of the shim copying it in `prepare`. [`HostBytes`] is a result written into a block
//! the host allocates and later adopts as the `@byte`, so `complete` copies nothing. Both are for large values: a
//! small one, a host without the entries (Okkama before 0.7.10, or `OKKAMA_EXT_BYTES_VIEW=0`) and checked mode take
//! the copy path, with the same behaviour. `&[u8]` and `Vec<u8>` keep copying as before.
use crate::extras::{get, Entry};
use okkama_ext_abi::{okk_call, okk_extras, okk_slot};
use std::{ffi::c_void, mem::MaybeUninit, ops::{Deref, DerefMut}, sync::Arc};

pub(crate) struct BytesRetain;
pub(crate) struct BytesRelease;
pub(crate) struct BytesAlloc;
pub(crate) struct BytesFinish;
pub(crate) struct BytesDiscard;
unsafe impl Entry for BytesRetain {
    const OFFSET: usize = std::mem::offset_of!(okk_extras, bytes_retain);
    type Fn = unsafe extern "C" fn(*mut okk_call, okk_slot, *mut *const u8, *mut usize, *mut *mut c_void) -> u32;
}
unsafe impl Entry for BytesRelease {
    const OFFSET: usize = std::mem::offset_of!(okk_extras, bytes_release);
    type Fn = unsafe extern "C" fn(*mut c_void);
}
unsafe impl Entry for BytesAlloc {
    const OFFSET: usize = std::mem::offset_of!(okk_extras, bytes_alloc);
    type Fn = unsafe extern "C" fn(usize, *mut *mut u8, *mut *mut c_void) -> u32;
}
unsafe impl Entry for BytesFinish {
    const OFFSET: usize = std::mem::offset_of!(okk_extras, bytes_finish);
    type Fn = unsafe extern "C" fn(*mut okk_call, *mut c_void, usize, *mut okk_slot) -> u32;
}
unsafe impl Entry for BytesDiscard {
    const OFFSET: usize = std::mem::offset_of!(okk_extras, bytes_discard);
    type Fn = unsafe extern "C" fn(*mut c_void);
}

/// A `@byte` argument usable for the whole call, in a blocking function's `execute` too (#1300). On a host that
/// offers the retained view a large value is not copied: the host keeps the Okkama value alive and readable until
/// the last clone of this handle drops. Otherwise (a small value, an older host, checked mode) it holds a copy, made
/// as `Vec<u8>` is. Either way it reads as `&[u8]`. Cheap to clone (shared).
///
/// A held view keeps the whole Okkama value alive as long as a job holds it: drop it when done with the bytes.
#[derive(Clone)]
pub struct HeldBytes { held: Arc<Held> }
enum Held {
    Viewed { data: *const u8, len: usize, pin: *mut c_void, release: unsafe extern "C" fn(*mut c_void) },
    Copied(Vec<u8>),
}
// The host's view is immutable and may be read and released from any thread (okkama_ext.h).
unsafe impl Send for Held {}
unsafe impl Sync for Held {}
impl Drop for Held {
    fn drop(&mut self) {
        if let Held::Viewed { pin, release, .. } = *self { unsafe { release(pin) }; }
    }
}
impl HeldBytes {
    /// Whether the host keeps the bytes for this handle (no copy was made), rather than a copy.
    pub fn is_view(&self) -> bool { matches!(*self.held, Held::Viewed { .. }) }
    /// The host's retained view of `slot`, if it offers one for it; `Ok(None)` when the caller should copy.
    pub(crate) fn retain(call: *mut okk_call, slot: okk_slot) -> Result<Option<Self>, u32> {
        let (Some(retain), Some(release)) = (get::<BytesRetain>(), get::<BytesRelease>()) else { return Ok(None) };
        let (mut data, mut len, mut pin) = (std::ptr::null(), 0, std::ptr::null_mut());
        match unsafe { retain(call, slot, &mut data, &mut len, &mut pin) } {
            okkama_ext_abi::OKK_OK => Ok(Some(Self { held: Arc::new(Held::Viewed { data, len, pin, release }) })),
            okkama_ext_abi::OKK_UNSUPPORTED => Ok(None),
            status => Err(status),
        }
    }
    pub(crate) fn copied(bytes: Vec<u8>) -> Self { Self { held: Arc::new(Held::Copied(bytes)) } }
}
impl Deref for HeldBytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match &*self.held {
            Held::Viewed { len: 0, .. } => &[],
            // SAFETY: the host keeps `len` bytes at `data` until the pin is released, which `Held`'s drop does.
            Held::Viewed { data, len, .. } => unsafe { std::slice::from_raw_parts(*data, *len) },
            Held::Copied(bytes) => bytes,
        }
    }
}
impl AsRef<[u8]> for HeldBytes { fn as_ref(&self) -> &[u8] { self } }
impl std::fmt::Debug for HeldBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeldBytes").field("len", &self.len()).field("view", &self.is_view()).finish()
    }
}

/// A `@byte` result written in place, in a blocking function's `execute` too (#1300): a buffer of fixed capacity.
/// On a host that offers it, a large buffer is a block the host allocates and later adopts as the Okkama value
/// without a copy; otherwise (a small capacity, an older host) it is a `Vec<u8>`, copied when returned as
/// `Vec<u8>` is. It never grows past its capacity: writing more panics (`io::Write` reports `WriteZero`).
pub struct HostBytes { kind: Kind, len: usize, capacity: usize }
enum Kind {
    Block { data: *mut u8, block: *mut c_void, discard: unsafe extern "C" fn(*mut c_void) },
    Vec(Vec<u8>),
    Taken,
}
// The block is the extension's alone until it is finished, and may be written and discarded on any thread.
unsafe impl Send for HostBytes {}
unsafe impl Sync for HostBytes {}
impl Drop for HostBytes {
    fn drop(&mut self) {
        if let Kind::Block { block, discard, .. } = self.kind { unsafe { discard(block) }; }
    }
}
impl HostBytes {
    /// An empty buffer for up to `capacity` bytes. A host block when the host offers one for this size.
    ///
    /// # Panics
    /// When the buffer cannot be had (see [`try_with_capacity`](Self::try_with_capacity)), naming the size. In a
    /// `#[native]` function the panic fails the call (`OKK_PANIC`), not the process.
    pub fn with_capacity(capacity: usize) -> Self {
        Self::try_with_capacity(capacity).unwrap_or_else(|error| panic!("{error}"))
    }
    /// An empty buffer for up to `capacity` bytes, or why there is none: more than an `@byte` holds (4 GiB), or no
    /// memory (the host's block or the vector). A host block when the host offers one for this size; a vector only
    /// when it does not (a small size, an older host). Nothing is allocated twice for one request: a host that
    /// cannot allocate the block is not asked again through a vector.
    pub fn try_with_capacity(capacity: usize) -> Result<Self, HostBytesError> {
        if capacity > u32::MAX as usize { return Err(HostBytesError { capacity }); }
        if let (Some(alloc), Some(_), Some(discard)) = (get::<BytesAlloc>(), get::<BytesFinish>(), get::<BytesDiscard>()) {
            let (mut data, mut block) = (std::ptr::null_mut(), std::ptr::null_mut());
            match unsafe { alloc(capacity, &mut data, &mut block) } {
                okkama_ext_abi::OKK_OK => return Ok(Self { kind: Kind::Block { data, block, discard }, len: 0, capacity }),
                okkama_ext_abi::OKK_UNSUPPORTED => {}
                _ => return Err(HostBytesError { capacity }),
            }
        }
        let mut vec = Vec::new();
        vec.try_reserve_exact(capacity).map_err(|_| HostBytesError { capacity })?;
        Ok(Self { kind: Kind::Vec(vec), len: 0, capacity })
    }
    /// `len` zero bytes, ready to be written through `&mut [u8]`.
    pub fn zeroed(len: usize) -> Self {
        let mut buffer = Self::with_capacity(len);
        buffer.resize(len, 0);
        buffer
    }
    /// Whether the host adopts this buffer without a copy.
    pub fn is_host_block(&self) -> bool { matches!(self.kind, Kind::Block { .. }) }
    pub fn capacity(&self) -> usize { self.capacity }
    pub fn len(&self) -> usize { self.len }
    pub fn is_empty(&self) -> bool { self.len == 0 }
    fn base(&mut self) -> *mut u8 {
        match &mut self.kind {
            Kind::Block { data, .. } => *data,
            Kind::Vec(vec) => vec.as_mut_ptr(),
            Kind::Taken => unreachable!("a returned HostBytes"),
        }
    }
    /// The room after the written bytes, up to the capacity; write it, then [`set_len`](Self::set_len).
    pub fn spare_capacity_mut(&mut self) -> &mut [MaybeUninit<u8>] {
        let (len, capacity) = (self.len, self.capacity);
        // SAFETY: the buffer has `capacity` bytes; those past `len` are handed out as uninitialised.
        unsafe { std::slice::from_raw_parts_mut(self.base().add(len).cast(), capacity - len) }
    }
    /// # Safety
    /// The first `len` (at most the capacity) bytes are written.
    pub unsafe fn set_len(&mut self, len: usize) {
        assert!(len <= self.capacity, "HostBytes: length past its capacity");
        if let Kind::Vec(vec) = &mut self.kind { unsafe { vec.set_len(len) }; }
        self.len = len;
    }
    /// Appends `bytes`. Panics past the capacity.
    pub fn extend_from_slice(&mut self, bytes: &[u8]) {
        assert!(bytes.len() <= self.capacity - self.len, "HostBytes: {} bytes past its capacity of {}", bytes.len(), self.capacity);
        let len = self.len;
        // SAFETY: room checked; the source cannot alias the buffer's spare room.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.base().add(len), bytes.len());
            self.set_len(len + bytes.len());
        }
    }
    pub fn push(&mut self, byte: u8) { self.extend_from_slice(&[byte]); }
    /// Sets the length, filling new bytes with `value`. Panics past the capacity.
    pub fn resize(&mut self, len: usize, value: u8) {
        assert!(len <= self.capacity, "HostBytes: {len} bytes past its capacity of {}", self.capacity);
        let old = self.len;
        // SAFETY: within the capacity; the new bytes are written first.
        unsafe {
            if len > old { std::ptr::write_bytes(self.base().add(old), value, len - old); }
            self.set_len(len);
        }
    }
    pub fn truncate(&mut self, len: usize) { if len < self.len { unsafe { self.set_len(len) } } }
    pub fn clear(&mut self) { self.truncate(0); }

    /// For the shim: the block to finish and its length, or the vector to copy. Consumes the buffer's storage.
    pub(crate) fn take(mut self) -> Result<(*mut c_void, usize), Vec<u8>> {
        match std::mem::replace(&mut self.kind, Kind::Taken) {
            Kind::Block { block, .. } => Ok((block, self.len)),
            Kind::Vec(vec) => Err(vec),
            Kind::Taken => unreachable!("taken once"),
        }
    }
}
impl From<Vec<u8>> for HostBytes {
    /// A vector as it is: copied when returned, as `Vec<u8>` is.
    fn from(vec: Vec<u8>) -> Self { let len = vec.len(); Self { capacity: vec.capacity(), kind: Kind::Vec(vec), len } }
}
impl Deref for HostBytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match &self.kind {
            _ if self.len == 0 => &[],
            // SAFETY: the first `len` bytes are written.
            Kind::Block { data, .. } => unsafe { std::slice::from_raw_parts(*data, self.len) },
            Kind::Vec(vec) => vec,
            Kind::Taken => &[],
        }
    }
}
impl DerefMut for HostBytes {
    fn deref_mut(&mut self) -> &mut [u8] {
        let len = self.len;
        if len == 0 { return &mut []; }
        // SAFETY: the first `len` bytes are written and the buffer is borrowed mutably.
        unsafe { std::slice::from_raw_parts_mut(self.base(), len) }
    }
}
impl std::io::Write for HostBytes {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let room = (self.capacity - self.len).min(bytes.len());
        if room == 0 && !bytes.is_empty() { return Err(std::io::ErrorKind::WriteZero.into()); }
        self.extend_from_slice(&bytes[..room]);
        Ok(room)
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}
impl std::fmt::Debug for HostBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostBytes").field("len", &self.len).field("capacity", &self.capacity)
            .field("host_block", &self.is_host_block()).finish()
    }
}

/// [`HostBytes::try_with_capacity`] could not provide the buffer: more than an `@byte` holds (4 GiB), or no memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostBytesError { capacity: usize }
impl HostBytesError {
    /// The capacity asked for.
    pub fn capacity(&self) -> usize { self.capacity }
}
impl std::fmt::Display for HostBytesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HostBytes: cannot allocate {} bytes (more than an @byte holds, or no memory)", self.capacity)
    }
}
impl std::error::Error for HostBytesError {}
