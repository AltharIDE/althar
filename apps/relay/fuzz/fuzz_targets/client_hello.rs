//! The ClientHello reader over any bytes, fed as a connection feeds it (no more than the next record wants): it
//! never panics, never holds more than its bound, and anything it accepts has a server name.
#![no_main]

use althar_relay::client_hello::{HelloReader, MAX_MESSAGE, MAX_RECORDS, parse};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = parse(data);
    let mut reader = HelloReader::new();
    let mut rest = data;
    while !rest.is_empty() {
        let take = reader.wants().min(rest.len());
        match reader.push(&rest[..take]) {
            Ok(None) => rest = &rest[take..],
            Ok(Some(hello)) => {
                assert!(!hello.server_name.is_empty());
                break;
            }
            Err(_) => break,
        }
    }
    // Whole records only, each at most 2^14 bytes, and the message within its bound.
    assert!(reader.into_raw().len() <= MAX_MESSAGE + MAX_RECORDS * 5 + (1 << 14));
});
