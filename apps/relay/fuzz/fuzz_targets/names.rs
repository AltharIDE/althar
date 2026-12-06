//! Server names over any bytes: parsing never panics, and a name that parses is written back the same, in lower case
//! without a trailing dot.
#![no_main]

use althar_relay::names::{Name, Names};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(names) = Names::new("althar-relay.net") else {
        return;
    };
    let Some(name) = names.parse(data) else {
        return;
    };
    let written = match &name {
        Name::Link { region } => names.link(region),
        Name::Home { home, door, region } => names.home(home, *door, region),
    };
    let mut expected = data.to_ascii_lowercase();
    if expected.last() == Some(&b'.') {
        expected.pop();
    }
    assert_eq!(written.as_bytes(), expected.as_slice());
});
