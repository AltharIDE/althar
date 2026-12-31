//! Time as the person's computer has it (packages/runtime/src/kit/time): an automation's slots, by the computer's zone of
//! the moment, and the local date, time and zone a session is told.

mod local_time;
mod slots;

pub use local_time::{
    TIME_AGAIN_AFTER, TimeTold, local_time_words, time_again, time_again_line, time_line,
};
pub use slots::{
    MOST_LATE, MOST_STAGGER, Minute, NotASlot, Slot, TimeOfDay, TimedSchedule, Zone, comes_at,
    instant_of, last_come, local_of, local_zone, next_to_come, slot_after, slot_at_or_before,
    stagger_of, window_of,
};

/// A duration in words: 6 hours, 90 minutes (`spanOf`, packages/runtime/src/sessions/stalls/stallWatch.ts).
pub fn span_of(ms: i64) -> String {
    let minutes = (ms.saturating_add(30_000).div_euclid(60_000)).max(1);
    if minutes >= 120 && minutes % 60 == 0 {
        return format!("{} hours", minutes / 60);
    }
    if minutes == 1 {
        "a minute".to_owned()
    } else {
        format!("{minutes} minutes")
    }
}
