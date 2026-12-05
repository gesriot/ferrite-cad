// SPDX-License-Identifier: MIT
//! Darwin measurement and one autorelease pool per simulated event-loop iteration.
#![allow(unsafe_code)]

use std::ffi::{c_int, c_void};
use std::ptr::NonNull;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

unsafe extern "C" {
    fn proc_pid_rusage(pid: c_int, flavor: c_int, output: *mut Usage) -> c_int;
}

// Darwin sys/resource.h, rusage_info_v0. All fields after the UUID are uint64_t.
#[derive(Default)]
#[repr(C)]
struct Usage {
    uuid: [u8; 16],
    times_and_events: [u64; 5],
    wired: u64,
    resident: u64,
    footprint: u64,
    start: u64,
    exit: u64,
}

pub(super) fn footprint() -> u64 {
    let mut usage = Usage::default();
    // SAFETY: flavor 0 writes exactly the v0 structure to this aligned pointer.
    let rc = unsafe { proc_pid_rusage(std::process::id() as c_int, 0, &mut usage) };
    assert_eq!(
        rc,
        0,
        "proc_pid_rusage: {}",
        std::io::Error::last_os_error()
    );
    usage.footprint
}

pub(super) fn pooled<T>(iteration: impl FnOnce() -> T) -> T {
    struct Pool(NonNull<c_void>);
    impl Drop for Pool {
        fn drop(&mut self) {
            // SAFETY: this is the innermost pool pushed by this thread.
            unsafe { objc_autoreleasePoolPop(self.0.as_ptr()) }
        }
    }
    // SAFETY: the guard pops this token on the creating thread, also during unwind.
    let _pool =
        Pool(NonNull::new(unsafe { objc_autoreleasePoolPush() }).expect("autorelease pool"));
    iteration()
}
