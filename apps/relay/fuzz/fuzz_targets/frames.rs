//! A home's hello and control messages, and passes, over any bytes: reading never panics.
#![no_main]

use althar_relay::{
    frames::{Hello, HomeMessage},
    pass::SignedPass,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(hello) = Hello::from_payload(data) {
        let _ = SignedPass::from_json(hello.pass.get());
    }
    let _ = HomeMessage::from_payload(data);
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = SignedPass::from_json(text);
    }
});
