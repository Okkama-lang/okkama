//! #1404: native process counters for devtrace. No read or registration when the gate is off.
#![allow(unsafe_code)]

pub fn enable() {
    static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("jit");
    if GATE.on() {
        okkama_devtrace::instructions::set_reader(retired);
    }
}

fn retired() -> Option<u64> {
    #[cfg(all(target_os = "macos", any(feature = "jit", feature = "host")))]
    {
        let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
        // SAFETY: RUSAGE_INFO_V4 writes exactly rusage_info_v4 to this aligned storage.
        let result = unsafe {
            libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, usage.as_mut_ptr().cast())
        };
        if result == 0 {
            // SAFETY: the call succeeded, so every field is initialized.
            let count = unsafe { usage.assume_init() }.ri_instructions;
            return (count != 0).then_some(count);
        }
    }
    None
}

#[cfg(all(test, target_os = "macos", any(feature = "jit", feature = "host")))]
mod tests {
    #[test]
    fn process_counter_is_monotonic_when_available() {
        if let (Some(a), Some(b)) = (super::retired(), super::retired()) {
            assert!(a > 0 && b >= a);
        }
    }
}
