//! Which of the board's lanes the person collapsed, and which they opened from a rail, kept by this window across
//! launches, for every project alike: collapsing is about the room on the screen and the person's habit, not about a
//! project, so switching tabs doesn't bring a lane back. The board on its own and the board beside the conversation
//! keep theirs apart: the narrow one is where lanes collapse. Lanes that don't fit collapse by themselves (the kit's
//! board); these are only what the person chose.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::Saved;

/// Where the board is: on its own, or beside the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardPlace {
    Alone,
    Beside,
}

/// The board's lanes, as data names them (the kit's `BoardLane`).
pub const LANES: [&str; 4] = ["next", "running", "you", "settled"];

/// The lanes the person collapsed and those they opened from a rail, by name (the kit's `BoardFolds`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardFolds {
    pub collapsed: Vec<String>,
    pub opened: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
struct Kept {
    alone: BoardFolds,
    beside: BoardFolds,
}

const STORED: &str = "althar.lanes";

/// The lanes a stored list names, and nothing else it holds.
fn lanes_of(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|lanes| {
            lanes
                .iter()
                .filter_map(Value::as_str)
                .filter(|lane| LANES.contains(lane))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn folds_of(value: Option<&Value>) -> BoardFolds {
    let Some(value) = value.filter(|value| value.is_object()) else {
        return BoardFolds::default();
    };
    BoardFolds {
        collapsed: lanes_of(value.get("collapsed")),
        opened: lanes_of(value.get("opened")),
    }
}

/// What is kept; nothing where it doesn't read.
fn read(saved: &Saved) -> Kept {
    match saved.get_json::<Value>(STORED) {
        Some(parsed) if parsed.is_object() => Kept {
            alone: folds_of(parsed.get("alone")),
            beside: folds_of(parsed.get("beside")),
        },
        _ => Kept::default(),
    }
}

/// The lanes the person collapsed and opened on the board where it is.
pub fn folds(saved: &Saved, place: BoardPlace) -> BoardFolds {
    let kept = read(saved);
    match place {
        BoardPlace::Alone => kept.alone,
        BoardPlace::Beside => kept.beside,
    }
}

/// Keeps what they choose next, on the board where it is.
pub fn keep_folds(saved: &Saved, place: BoardPlace, folds: BoardFolds) {
    let mut kept = read(saved);
    match place {
        BoardPlace::Alone => kept.alone = folds,
        BoardPlace::Beside => kept.beside = folds,
    }
    saved.set_json(STORED, &kept);
}
