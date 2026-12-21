//! `setup/PairPhone` (stub while PhoneList is compared).

/// The time left as a clock: 4:59.
pub fn minutes_left(ms: f64) -> String {
    let seconds = (ms / 1000.).ceil().max(0.) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
