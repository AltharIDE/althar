//! What changes from one version of a skill to another, as its review card shows it.

use std::collections::BTreeMap;

use althar_kit::js::by_units;
use serde::Serialize;

use crate::skill::{Files, text_of};

/// More lines than this on either side aren't compared.
const COMPARED: usize = 4000;

/// How many lines are kept around a change.
const AROUND: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Same,
    Added,
    Removed,
}

/// One line of a file's change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiffLine {
    pub kind: Kind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    Added,
    Removed,
    Changed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileChange {
    pub path: String,
    pub change: Change,
    /// The lines that changed, with a few around them, for a text file; none for a binary one or one too long to compare.
    pub lines: Vec<DiffLine>,
}

fn lines_of(text: &str) -> Vec<&str> {
    match text {
        "" => Vec::new(),
        text => text.split('\n').collect(),
    }
}

/// The lines of `after` against `before`: a longest-common-subsequence diff, trimmed to the changes and a few lines around
/// each.
pub fn diff_lines(before: &str, after: &str) -> Vec<DiffLine> {
    let (a, b) = (lines_of(before), lines_of(after));
    if a.len() > COMPARED || b.len() > COMPARED {
        return Vec::new();
    }
    // The longest common run of a[i..] and b[j..] at each i and j, kept flat; past either end it is 0.
    let width = b.len() + 1;
    let mut lengths = vec![0_u16; (a.len() + 1) * width];
    let at = |lengths: &[u16], i: usize, j: usize| {
        let there = lengths.get(i * width + j).copied();
        there.filter(|_| j < width).unwrap_or(0)
    };
    for (i, old) in a.iter().enumerate().rev() {
        for (j, new) in b.iter().enumerate().rev() {
            let length = match old == new {
                true => at(&lengths, i + 1, j + 1) + 1,
                false => at(&lengths, i + 1, j).max(at(&lengths, i, j + 1)),
            };
            if let Some(one) = lengths.get_mut(i * width + j) {
                *one = length;
            }
        }
    }
    let mut all = Vec::new();
    let mut push = |kind, text: &str| {
        let text = text.to_owned();
        all.push(DiffLine { kind, text });
    };
    let (mut i, mut j) = (0, 0);
    loop {
        match (a.get(i), b.get(j)) {
            (Some(old), Some(new)) if old == new => {
                push(Kind::Same, old);
                i += 1;
                j += 1;
            }
            (Some(old), new)
                if new.is_none() || at(&lengths, i + 1, j) >= at(&lengths, i, j + 1) =>
            {
                push(Kind::Removed, old);
                i += 1;
            }
            (_, Some(new)) => {
                push(Kind::Added, new);
                j += 1;
            }
            (_, None) => break,
        }
    }
    let changed: Vec<bool> = all.iter().map(|line| line.kind != Kind::Same).collect();
    let near = |at: usize| {
        let around = changed.iter().skip(at.saturating_sub(AROUND));
        let within = at.min(AROUND) + AROUND + 1;
        around.take(within).any(|changed| *changed)
    };
    let kept = all.into_iter().enumerate().filter(|(at, _)| near(*at));
    kept.map(|(_, line)| line).collect()
}

/// What changes from one version's files to another's, file by file.
pub fn changes_between(before: &Files, after: &Files) -> Vec<FileChange> {
    let (was, now): (BTreeMap<_, _>, BTreeMap<_, _>) = (
        before.hashes().into_iter().collect(),
        after.hashes().into_iter().collect(),
    );
    let mut paths: Vec<&str> = was.keys().chain(now.keys()).copied().collect();
    paths.sort_by(|a, b| by_units(a, b));
    paths.dedup();
    let changed = paths
        .into_iter()
        .filter(|path| was.get(path) != now.get(path));
    let change = |path: &str| {
        let said = |files: &Files| text_of(files.get(path).unwrap_or_default()).map(str::to_owned);
        let lines = said(before).zip(said(after));
        FileChange {
            path: path.to_owned(),
            change: match (was.contains_key(path), now.contains_key(path)) {
                (false, _) => Change::Added,
                (true, false) => Change::Removed,
                (true, true) => Change::Changed,
            },
            lines: lines.map_or_else(Vec::new, |(old, new)| diff_lines(&old, &new)),
        }
    };
    changed.map(change).collect()
}
