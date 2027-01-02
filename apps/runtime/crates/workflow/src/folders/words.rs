//! How long a finished task's folder waits, and what its thread says as it goes (`waitDays`, `goneWords`, `sizeWords`,
//! packages/runtime/src/workflow/tasks/folderCleanup.ts).

use althar_kit::js::to_tenth;
use althar_wire::generated::{FolderKind, FolderWait};

/// Why a folder went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Its wait was up.
    Wait,
    /// The disk ran low.
    Low,
    /// The person cleaned up.
    Clean,
    /// The person removed it by hand.
    Hand,
}

impl Why {
    /// Its word, as the record has it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wait => "wait",
            Self::Low => "low",
            Self::Clean => "clean",
            Self::Hand => "hand",
        }
    }
}

/// How long a folder waits, in days, for a task that ended so; none for ever. Smart's go as they finish, however they did,
/// since each comes back by itself when it is needed.
pub fn wait_days(wait: FolderWait, kind: FolderKind) -> Option<i64> {
    match (wait, kind) {
        (FolderWait::Smart, _) => Some(0),
        (FolderWait::Day, _) => Some(1),
        (FolderWait::Week, _) => Some(7),
        (FolderWait::Month, _) => Some(30),
        (FolderWait::Never, _) => None,
    }
}

const MB: f64 = 1024.0 * 1024.0;
const GB: f64 = 1024.0 * MB;

/// A size for the thread: 2.3 GB, 14 GB, 640 MB, under 1 MB.
pub fn size_words(bytes: u64) -> String {
    let size = bytes as f64;
    if size < MB {
        return if bytes == 0 { "0 MB" } else { "under 1 MB" }.to_owned();
    }
    let gb = size / GB;
    if gb < 1.0 {
        // `Math.round`: a half goes up.
        return format!("{} MB", (size / MB + 0.5).floor());
    }
    if gb < 10.0 {
        return format!("{} GB", to_tenth(gb));
    }
    format!("{} GB", (gb + 0.5).floor())
}

fn days_words(days: i64) -> String {
    match days {
        1 => "a day".to_owned(),
        7 => "a week".to_owned(),
        30 => "a month".to_owned(),
        days if days % 7 == 0 => format!("{} weeks", days / 7),
        days => format!("{days} days"),
    }
}

/// What the thread says as a task's folder goes, as a line across it.
pub fn gone_words(why: Why, days: Option<i64>, bytes: Option<u64>) -> String {
    let size = bytes
        .filter(|bytes| *bytes > 0)
        .map_or_else(String::new, |bytes| format!(" · {}", size_words(bytes)));
    match (why, days) {
        (Why::Wait, None | Some(0)) => format!("Folder removed as the task finished{size}"),
        (Why::Wait, Some(days)) => {
            let after = days_words(days);
            format!("Folder removed {after} after the task finished{size}")
        }
        (Why::Low, _) => format!("Folder removed when this computer ran low on space{size}"),
        (Why::Clean, _) => format!("Folder removed when you cleaned up{size}"),
        (Why::Hand, _) => format!("You removed its folder{size}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long_it_waited_by_how_the_task_ended_and_the_choice() {
        for kind in FolderKind::ALL {
            assert_eq!(wait_days(FolderWait::Smart, *kind), Some(0));
        }
        assert_eq!(wait_days(FolderWait::Month, FolderKind::Review), Some(30));
        assert_eq!(wait_days(FolderWait::Never, FolderKind::Merged), None);
        let gb = |many: f64| Some((many * GB) as u64);
        let said = [
            (Why::Wait, 0, None, "Folder removed as the task finished"),
            (
                Why::Wait,
                14,
                gb(2.3),
                "Folder removed 2 weeks after the task finished · 2.3 GB",
            ),
            (
                Why::Wait,
                1,
                Some(0),
                "Folder removed a day after the task finished",
            ),
            (
                Why::Wait,
                30,
                gb(14.0),
                "Folder removed a month after the task finished · 14 GB",
            ),
            (
                Why::Wait,
                3,
                Some(640 * 1024 * 1024),
                "Folder removed 3 days after the task finished · 640 MB",
            ),
            (
                Why::Low,
                7,
                None,
                "Folder removed when this computer ran low on space",
            ),
            (
                Why::Hand,
                7,
                Some(300 * 1024),
                "You removed its folder · under 1 MB",
            ),
        ];
        for (why, days, bytes, words) in said {
            assert_eq!(gone_words(why, Some(days), bytes), words);
        }
        assert_eq!(size_words(10 * 1024 * 1024 * 1024), "10 GB");
        assert_eq!(size_words(9 * 256 * 1024 * 1024), "2.3 GB");
        assert_eq!(size_words(0), "0 MB");
    }
}
