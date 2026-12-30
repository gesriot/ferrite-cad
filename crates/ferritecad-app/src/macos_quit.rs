// SPDX-License-Identifier: MIT
//! Route AppKit termination (Cmd+Q, Quit menu and Dock Quit) through the same
//! document guard as closing the window. Winit 0.30 owns the app delegate but
//! implements only the did-launch/will-terminate notifications: the latter is
//! too late to keep an unsaved document open.
//!
//! Add the optional Quit and Open methods of NSApplicationDelegate without replacing
//! the delegate or any winit method. Decline AppKit's immediate termination and
//! queue a normal event instead. The event loop then owns Save/Discard/Cancel
//! and its ordinary exit/worker cleanup. No document or UI borrow crosses the
//! Objective-C callback, including when AppKit is running a modal dialog.

// A single small, macOS-only runtime boundary. No Objective-C object is retained,
// released, subclassed or otherwise modified; only previously absent methods are
// registered. The SDK declares NSApplicationTerminateReply as NSUInteger (usize).
#![allow(unsafe_code)]

use std::ffi::{OsStr, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::OnceLock;

use ferritecad_types::{CadError, Result};
use winit::event_loop::EventLoopProxy;

use crate::AppEvent;

static EVENTS: OnceLock<EventLoopProxy<AppEvent>> = OnceLock::new();

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    fn CFURLGetFileSystemRepresentation(
        url: *const c_void,
        resolve: u8,
        buffer: *mut u8,
        size: isize,
    ) -> u8;
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn object_getClass(object: *mut c_void) -> *mut c_void;
    fn class_getInstanceMethod(class: *mut c_void, selector: *mut c_void) -> *mut c_void;
    fn class_addMethod(
        class: *mut c_void,
        selector: *mut c_void,
        implementation: *const c_void,
        encoding: *const c_char,
    ) -> bool;
    // This declaration is used only for the two no-argument, object-returning
    // selectors below; objc_msgSend's ABI is specialised to the sent method.
    #[link_name = "objc_msgSend"]
    fn send_object(receiver: *mut c_void, selector: *mut c_void) -> *mut c_void;
}

/// Called on the main thread immediately after winit constructs its event loop
/// and installs its application delegate, before any window is opened.
pub(crate) fn install(events: EventLoopProxy<AppEvent>) -> Result<()> {
    let failure = || CadError::rendering("could not install the macOS Open and Quit handlers");
    // SAFETY: The event-loop constructor guarantees the main thread and a live
    // AppKit application. The selectors are standard object-returning methods;
    // every returned pointer is checked before use. The registered implementation
    // and type encodings match the two NSApplicationDelegate declarations.
    unsafe {
        let app_class = objc_getClass(c"NSApplication".as_ptr());
        if app_class.is_null() {
            return Err(failure());
        }
        let app = send_object(app_class, sel_registerName(c"sharedApplication".as_ptr()));
        if app.is_null() {
            return Err(failure());
        }
        let delegate = send_object(app, sel_registerName(c"delegate".as_ptr()));
        if delegate.is_null() {
            return Err(failure());
        }
        let class = object_getClass(delegate);
        let selector = sel_registerName(c"applicationShouldTerminate:".as_ptr());
        let open = sel_registerName(c"application:openURLs:".as_ptr());
        if class.is_null()
            || !class_getInstanceMethod(class, selector).is_null()
            || !class_getInstanceMethod(class, open).is_null()
        {
            // Never overwrite a policy introduced by a future winit version.
            return Err(failure());
        }
        EVENTS.set(events).map_err(|_| failure())?;
        if !class_addMethod(
            class,
            selector,
            should_terminate as *const c_void,
            c"Q@:@".as_ptr(),
        ) || !class_addMethod(class, open, open_urls as *const c_void, c"v@:@@".as_ptr())
        {
            return Err(failure());
        }
    }
    Ok(())
}

unsafe extern "C" fn open_urls(
    _delegate: *mut c_void,
    _selector: *mut c_void,
    _application: *mut c_void,
    urls: *const c_void,
) {
    let Some(events) = EVENTS.get() else { return };
    let mut paths = Vec::new();
    // SAFETY: AppKit lends an NSArray<NSURL *> for this call. Both types are
    // toll-free bridged. Index only within its count and copy the native bytes
    // into Rust storage before returning, including at a cold launch.
    unsafe {
        for index in 0..CFArrayGetCount(urls) {
            let url = CFArrayGetValueAtIndex(urls, index);
            let mut buffer = [0u8; 4096];
            if CFURLGetFileSystemRepresentation(url, 1, buffer.as_mut_ptr(), buffer.len() as isize)
                != 0
                && let Some(end) = buffer.iter().position(|byte| *byte == 0)
            {
                paths.push(PathBuf::from(OsStr::from_bytes(&buffer[..end])));
            }
        }
    }
    let _ = events.send_event(AppEvent::OpenFiles(paths));
}

unsafe extern "C" fn should_terminate(
    _delegate: *mut c_void,
    _selector: *mut c_void,
    _application: *mut c_void,
) -> usize {
    if let Some(events) = EVENTS.get() {
        let _ = events.send_event(AppEvent::QuitRequested);
    }
    // NSTerminateCancel. An unavailable event loop is never permission to drop
    // unsaved data; a live loop makes the guarded decision through its own exit.
    0
}

/// Native diagnostics for the offscreen Metal test on its libtest thread.
#[cfg(all(test, fcad_memory_stress, not(debug_assertions)))]
pub(crate) mod measurement {
    use std::ffi::{c_int, c_void};
    use std::ptr::NonNull;

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    unsafe extern "C" {
        static mach_task_self_: u32;
        fn task_info(task: u32, flavor: c_int, out: *mut c_int, words: *mut u32) -> c_int;
        fn malloc_zone_statistics(zone: *mut c_void, stats: *mut MallocStatistics);
    }

    // <mach/task_info.h>, the complete TASK_VM_INFO revision 3 prefix. Size/peak
    // pairs and footprint/compressed pairs are consecutive 64-bit SDK fields.
    #[repr(C)]
    #[derive(Default)]
    struct TaskVmInfo {
        virtual_size: u64,
        region_count: c_int,
        page_size: c_int,
        resident: [u64; 2],
        device: [u64; 2],
        internal: [u64; 2],
        external: [u64; 2],
        reusable: [u64; 2],
        purgeable_volatile: [u64; 3],
        compressed: [u64; 3],
        phys_footprint: u64,
        address_range: [u64; 2],
        ledger_footprint_peak: i64,
        ledger_purgeable_nonvolatile: [i64; 2],
        ledger_purgeable_volatile: [i64; 2],
        ledger_network: [i64; 4],
        ledger_media: [i64; 4],
        ledger_graphics_footprint: [i64; 2],
        ledger_graphics_nofootprint: [i64; 2],
        ledger_neural: [i64; 4],
    }

    // <malloc/malloc.h>, malloc_statistics_t on Apple Silicon.
    #[repr(C)]
    #[derive(Default)]
    pub(crate) struct MallocStatistics {
        pub(crate) blocks_in_use: u32,
        pub(crate) size_in_use: usize,
        max_size_in_use: usize,
        pub(crate) size_allocated: usize,
    }

    pub(crate) struct ProcessMemory {
        pub(crate) footprint: u64,
        pub(crate) graphics: i64,
        pub(crate) internal: u64,
        pub(crate) compressed: u64,
        pub(crate) reusable: u64,
        pub(crate) purgeable_nonvolatile: i64,
        pub(crate) malloc: MallocStatistics,
    }

    pub(crate) fn process_memory() -> ProcessMemory {
        const TASK_VM_INFO: c_int = 22;
        const WORDS: u32 = (size_of::<TaskVmInfo>() / size_of::<c_int>()) as u32;
        let mut words = WORDS;
        let mut vm = TaskVmInfo::default();
        let mut malloc = MallocStatistics::default();
        // SAFETY: the self port is valid for this process. The buffer has room for
        // exactly the requested revision in Mach words. A null zone sums all zones.
        unsafe {
            let rc = task_info(
                mach_task_self_,
                TASK_VM_INFO,
                (&raw mut vm).cast(),
                &mut words,
            );
            assert_eq!(rc, 0, "task_info(TASK_VM_INFO) returned {rc}");
            assert_eq!(words, WORDS, "missing graphics ledgers in TASK_VM_INFO");
            malloc_zone_statistics(std::ptr::null_mut(), &mut malloc);
        }
        ProcessMemory {
            footprint: vm.phys_footprint,
            graphics: vm.ledger_graphics_footprint.iter().sum(),
            internal: vm.internal[0],
            compressed: vm.compressed[0],
            reusable: vm.reusable[0],
            purgeable_nonvolatile: vm.ledger_purgeable_nonvolatile.iter().sum(),
            malloc,
        }
    }

    pub(crate) fn pooled<T>(iteration: impl FnOnce() -> T) -> T {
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
}

/// Read the live AppKit preference on the window thread at the start of a turn.
pub(crate) fn reduce_motion() -> bool {
    // SAFETY: sharedWorkspace returns an unowned NSWorkspace. The second
    // selector has no arguments and returns Objective-C BOOL.
    unsafe {
        let class = objc_getClass(c"NSWorkspace".as_ptr());
        let workspace = send_object(class, sel_registerName(c"sharedWorkspace".as_ptr()));
        let getter: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i8 =
            std::mem::transmute(send_object as *const ());
        getter(
            workspace,
            sel_registerName(c"accessibilityDisplayShouldReduceMotion".as_ptr()),
        ) != 0
    }
}
