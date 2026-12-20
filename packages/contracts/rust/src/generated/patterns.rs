// Written by packages/contracts/scripts/rust.ts from packages/contracts/api.schema.json. Don't edit it: run the script.
//! The patterns a payload's text is checked against, each as JavaScript says it and as Rust's regex reads it alike.

use crate::validate::{Pattern, compile};

pub(crate) static PATTERN_0: Pattern = Pattern::new("^wrk_[a-f0-9]{32}$", || compile("^wrk_[a-f0-9]{32}$"));
pub(crate) static PATTERN_1: Pattern = Pattern::new("^pvs_[a-f0-9]{32}$", || compile("^pvs_[a-f0-9]{32}$"));
pub(crate) static PATTERN_2: Pattern = Pattern::new("^proj_[a-f0-9]{32}$", || compile("^proj_[a-f0-9]{32}$"));
pub(crate) static PATTERN_3: Pattern = Pattern::new("^task_[a-f0-9]{32}$", || compile("^task_[a-f0-9]{32}$"));
pub(crate) static PATTERN_4: Pattern = Pattern::new("^ws_[a-f0-9]{32}$", || compile("^ws_[a-f0-9]{32}$"));
pub(crate) static PATTERN_5: Pattern = Pattern::new("^snap_[a-f0-9]{32}$", || compile("^snap_[a-f0-9]{32}$"));

/// Every pattern, for the test that compiles each.
pub static PATTERNS: [&Pattern; 6] = [&PATTERN_0, &PATTERN_1, &PATTERN_2, &PATTERN_3, &PATTERN_4, &PATTERN_5];
