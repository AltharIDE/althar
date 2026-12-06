//! The rules as WebAssembly, for the homes' TypeScript (`packages/access/src/rules/rules.ts`). Three calls and no
//! imports: the caller asks for room, writes a JSON request there, and calls; the answer waits in a buffer this module
//! keeps until the next call. WebAssembly here runs on one thread, so the engine and the buffer are the module's own.

use std::alloc::{Layout, alloc, dealloc};
use std::cell::RefCell;

use crate::ops::Engine;

thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::new(Engine::default());
    static ANSWER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Room for a request of `len` bytes, which `access_call` frees.
#[unsafe(no_mangle)]
pub extern "C" fn access_alloc(len: usize) -> *mut u8 {
    match Layout::array::<u8>(len.max(1)) {
        // SAFETY: the layout has a size of at least one byte.
        Ok(layout) => unsafe { alloc(layout) },
        Err(_) => std::ptr::null_mut(),
    }
}

/// Answers the request at `ptr`, `len` bytes from `access_alloc`, and frees it. 0: the answer is the result, as JSON.
/// 1: the answer is what was wrong with the request, as text.
///
/// # Safety
///
/// `ptr` came from `access_alloc(len)`, holds `len` bytes written by the caller, and isn't used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn access_call(ptr: *mut u8, len: usize) -> u32 {
    // SAFETY: the caller keeps the contract above.
    let request = unsafe { std::slice::from_raw_parts(ptr, len) };
    let result = ENGINE.with_borrow_mut(|engine| engine.call(request));
    // SAFETY: allocated by access_alloc with this same layout, which it accepted.
    unsafe {
        dealloc(
            ptr,
            Layout::array::<u8>(len.max(1)).unwrap_or(Layout::new::<u8>()),
        )
    };
    let (status, answer) = match result {
        Ok(value) => (0, serde_json::to_vec(&value).unwrap_or_default()),
        Err(error) => (1, error.into_bytes()),
    };
    ANSWER.with_borrow_mut(|buffer| *buffer = answer);
    status
}

/// Where the last answer is.
#[unsafe(no_mangle)]
pub extern "C" fn access_answer_ptr() -> *const u8 {
    ANSWER.with_borrow(|buffer| buffer.as_ptr())
}

/// How long the last answer is.
#[unsafe(no_mangle)]
pub extern "C" fn access_answer_len() -> usize {
    ANSWER.with_borrow(Vec::len)
}
