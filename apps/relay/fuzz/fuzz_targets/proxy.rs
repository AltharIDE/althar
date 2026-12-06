//! The PROXY protocol v2 reader over any bytes: it never panics, and reads no more than the header announces.
#![no_main]

use althar_relay::proxy::{MAX_BLOCK, block_length, parse};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((fixed, block)) = data.split_first_chunk::<16>() else {
        return;
    };
    if let Ok(length) = block_length(fixed) {
        assert!(length <= MAX_BLOCK);
        if block.len() >= length {
            let _ = parse(fixed, &block[..length]);
        }
    }
    let _ = parse(fixed, block);
});
