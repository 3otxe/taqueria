//! Memory as Activity Monitor counts it: the app and the processes behind its hidden pages.

use super::ffi;

pub fn total() -> u64 {
    unsafe { ffi::taq_memory() }
}

/// The app alone, without the pages.
pub fn own() -> u64 {
    unsafe { ffi::taq_footprint() }
}

/// Give freed memory back to macOS. Drop caches first.
pub fn trim_self() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

/// WebKit trims its own processes.
pub fn trim_all() {
    trim_self();
}
