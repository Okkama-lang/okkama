// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1321: an extension crate of its own (its own process, so its own attach state), playing both hosts: first an
//! older host that never calls `okkama_extension_attach`, then a newer one that does. The natives report what
//! `okkama_ext::extras` answers inside a call.
use okkama_ext::{extension, native};
use okkama_ext_abi::{okk_call, okk_extras, okk_slot, OKK_EXTRAS_REVISION, OKK_INT, OKK_OK};
use std::{ffi::CStr, ptr};

/// -1 when the host offers no extras: the ABI-1 path.
#[native] fn revision() -> i64 { okkama_ext::extras::revision().map_or(-1, i64::from) }
#[native] fn size() -> i64 { okkama_ext::extras::size().map_or(-1, |size| size as i64) }

extension!("extras/native", [revision, size], states: []);

/// Integer results never touch the host table, so a call without one is enough here.
fn call(name: &str) -> i64 {
    let export = __OKK_EXPORTS.iter()
        .find(|e| unsafe { CStr::from_ptr(e.symbol) }.to_str().unwrap() == format!("extras/native@0::{name}/0"))
        .unwrap();
    let mut call = okk_call { host: ptr::null() };
    let mut slot = okk_slot::default();
    assert_eq!(unsafe { export.sync.unwrap()(&mut call, ptr::null(), &mut slot) }, OKK_OK, "{name}");
    assert_eq!(slot.kind, OKK_INT, "{name}");
    slot.bits as i64
}

/// A table whose entries are all null (each revision's entries are optional): all zeroes is a valid `okk_extras`.
const NO_ENTRIES: okk_extras = unsafe { std::mem::zeroed() };

/// One test, in order: the attach state is the process's.
#[test]
fn extras_follow_the_host_that_loaded_the_extension() {
    // An older host: attach is never called. The extension runs on its ABI-1 path.
    assert_eq!((okkama_ext::extras::revision(), okkama_ext::extras::size()), (None, None));
    assert_eq!((call("revision"), call("size")), (-1, -1));

    // A table without its whole header is ignored: the extension stays on ABI 1 and accepts the host all the same.
    static SHORT: okk_extras = okk_extras { size: 4, revision: 0, ..NO_ENTRIES };
    for table in [ptr::null(), &SHORT as *const _] {
        assert_eq!(unsafe { okkama_extension_attach(table) }, OKK_OK);
        assert_eq!((call("revision"), call("size")), (-1, -1));
    }

    // A newer host: its table is seen in every call.
    static HOST: okk_extras = okk_extras { size: size_of::<okk_extras>() as u32, revision: OKK_EXTRAS_REVISION, ..NO_ENTRIES };
    assert_eq!(unsafe { okkama_extension_attach(&HOST) }, OKK_OK);
    assert_eq!((call("revision"), call("size")), (i64::from(OKK_EXTRAS_REVISION), size_of::<okk_extras>() as i64));
    // From another thread too (a blocking job's execute runs on the host's pool).
    assert_eq!(std::thread::spawn(okkama_ext::extras::revision).join().unwrap(), Some(OKK_EXTRAS_REVISION));

    // The host attaches once; a second table does not replace the first.
    static LATER: okk_extras = okk_extras { size: 8, revision: 7, ..NO_ENTRIES };
    assert_eq!(unsafe { okkama_extension_attach(&LATER) }, OKK_OK);
    assert_eq!(call("revision"), i64::from(OKK_EXTRAS_REVISION));
}
