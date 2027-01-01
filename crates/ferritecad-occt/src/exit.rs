// SPDX-License-Identifier: MIT
//! Immediate process termination that bypasses C/C++ `atexit` handlers and static
//! destructors while native Open CASCADE worker threads are still running.
//!
//! Calling `std::process::exit` runs C++ static destructors (including OCCT
//! global allocators and runtime tables) concurrently with live OCCT threads,
//! which is undefined behaviour and can crash on shutdown. This FFI boundary
//! invokes POSIX `_exit` on Unix and `TerminateProcess` on Windows instead.
#![allow(
    unsafe_code,
    reason = "OS FFI for immediate termination without running C++ static destructors"
)]

#[cfg(unix)]
unsafe extern "C" {
    fn _exit(status: std::ffi::c_int) -> !;
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn TerminateProcess(process: *mut std::ffi::c_void, exit_code: u32) -> i32;
}

/// Terminate this process immediately with `code`, without running C/C++
/// `atexit` handlers, static destructors, or Rust `Drop` implementations.
///
/// Flush logs, persist user state, retire recovery records and clean up owned
/// temporary directories before calling this.
pub fn exit_immediately(code: u8) -> ! {
    #[cfg(unix)]
    {
        // SAFETY: POSIX `_exit` terminates the calling process immediately with
        // no preconditions on thread state or heap state.
        unsafe { _exit(std::ffi::c_int::from(code)) }
    }
    #[cfg(windows)]
    {
        // SAFETY: `GetCurrentProcess` returns the pseudo-handle for this process;
        // `TerminateProcess` exits immediately with `code` without running CRT
        // `atexit` handlers or `DLL_PROCESS_DETACH`.
        unsafe {
            let _ = TerminateProcess(GetCurrentProcess(), u32::from(code));
        }
        std::process::exit(i32::from(code))
    }
    #[cfg(not(any(unix, windows)))]
    {
        std::process::exit(i32::from(code))
    }
}
