//! How often each thread's tool calls moved in this launch (packages/runtime/src/store/tools/toolMoves.ts): one started,
//! or one's status changed, however long ago it started. The files a lead changed are read from git again only as its calls
//! move: a call's progress alone changes nothing on disk, and a count of the latest few calls would miss an older one that
//! ends after newer ones did, and the files its edit left would stay unread.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

static MOVES: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Mutex::default);

/// Says a thread's tool call started, or its status changed, once that is kept.
pub fn tool_call_moved(thread_id: &str) {
    let mut moves = MOVES.lock().unwrap_or_else(PoisonError::into_inner);
    *moves.entry(thread_id.to_owned()).or_default() += 1;
}

/// How often the thread's tool calls moved in this launch.
pub fn tool_call_moves(thread_id: &str) -> u64 {
    let moves = MOVES.lock().unwrap_or_else(PoisonError::into_inner);
    moves.get(thread_id).copied().unwrap_or_default()
}
