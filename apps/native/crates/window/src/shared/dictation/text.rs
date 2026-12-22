//! What dictation says of sizes, times and lengths (`text.ts`).

use althar_words::words;

/// Bytes, as the tray says them: megabytes, or gigabytes from a thousand of them.
pub fn bytes(n: u64) -> String {
    let said = &words().app.conversation.dictation_text;
    let mb = n as f64 / 1_000_000.;
    if mb >= 1000. {
        said.gigabytes(mb / 1000.)
    } else {
        said.megabytes(mb.round().max(1.))
    }
}

/// How long is left, as the tray says it, from what is left and how fast it comes.
pub fn time_left(left: f64, per_second: f64) -> Option<String> {
    if per_second.is_nan() || per_second <= 0. {
        return None;
    }
    let said = &words().app.conversation.dictation_text;
    let seconds = (left / per_second).ceil();
    Some(if seconds < 60. {
        said.about_seconds(seconds.max(1.))
    } else {
        said.about_minutes((seconds / 60.).ceil())
    })
}

/// A recording's length, as the composer's clock shows it: 0:12.
pub fn length_of(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
