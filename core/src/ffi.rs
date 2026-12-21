//! Thin, safe wrapper around the C++ filter engine (`native/hezfilter`).
//!
//! The C++ side is immutable after `hez_filter_compile`, and only performs
//! lookups on a hash set, so sharing the pointer between threads is sound.

use std::ffi::{c_char, CStr};

#[repr(C)]
pub struct HezFilterList {
    _private: [u8; 0],
}

extern "C" {
    fn hez_filter_compile(text: *const c_char, len: usize) -> *mut HezFilterList;
    fn hez_filter_is_blocked(list: *const HezFilterList, url: *const c_char, len: usize) -> i32;
    fn hez_filter_host_count(list: *const HezFilterList) -> usize;
    fn hez_filter_hosts_json(list: *const HezFilterList) -> *mut c_char;
    fn hez_filter_webkit_rules_json(list: *const HezFilterList) -> *mut c_char;
    fn hez_filter_free(list: *mut HezFilterList);
    fn hez_filter_string_free(s: *mut c_char);
}

pub struct RuleEngine {
    ptr: *mut HezFilterList,
}

// Safety: see module docs — the compiled list is never mutated.
unsafe impl Send for RuleEngine {}
unsafe impl Sync for RuleEngine {}

impl RuleEngine {
    pub fn compile(text: &str) -> Self {
        let ptr = unsafe { hez_filter_compile(text.as_ptr() as *const c_char, text.len()) };
        Self { ptr }
    }

    pub fn is_blocked(&self, url: &str) -> bool {
        if self.ptr.is_null() {
            return false;
        }
        unsafe { hez_filter_is_blocked(self.ptr, url.as_ptr() as *const c_char, url.len()) != 0 }
    }

    pub fn host_count(&self) -> usize {
        if self.ptr.is_null() {
            0
        } else {
            unsafe { hez_filter_host_count(self.ptr) }
        }
    }

    pub fn hosts_json(&self) -> String {
        take_string(unsafe { hez_filter_hosts_json(self.ptr) })
    }

    pub fn webkit_rules_json(&self) -> String {
        take_string(unsafe { hez_filter_webkit_rules_json(self.ptr) })
    }
}

impl Drop for RuleEngine {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { hez_filter_free(self.ptr) }
        }
    }
}

fn take_string(ptr: *mut c_char) -> String {
    if ptr.is_null() {
        return "[]".to_string();
    }
    let text = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { hez_filter_string_free(ptr) };
    text
}
