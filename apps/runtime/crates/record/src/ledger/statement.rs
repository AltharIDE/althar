//! SQL a module may write by hand, checked as it compiles: a table whose rows move along a lifecycle, or keep what was
//! last seen of a link, is made and moved by its own module alone ([`crate::states`]), so a statement that makes a row
//! of one, or sets the column its module keeps, doesn't build.

/// The tables whose rows are made and moved by their own module, each with the columns only it writes.
const KEPT: [(&str, &[&str]); 8] = [
    ("tasks", &["state"]),
    ("task_plans", &["state"]),
    ("runs", &["state"]),
    ("node_attempts", &["state"]),
    ("attention_requests", &["state"]),
    ("review_drafts", &["state"]),
    ("issue_drafts", &["state"]),
    ("external_links", &["state", "snapshot"]),
];

/// A statement that writes, which no lifecycle's module owns: made by [`crate::sql`].
#[derive(Clone, Copy, Debug)]
pub struct Statement(&'static str);

impl Statement {
    /// The statement, where it may be written by hand. In a constant, one that may not be doesn't compile.
    pub const fn checked(text: &'static str) -> Self {
        assert!(
            may_write(text.as_bytes()),
            "this row's state is its own module's to write (althar_record::states)"
        );
        Self(text)
    }

    /// Its text.
    pub const fn text(self) -> &'static str {
        self.0
    }
}

/// A statement to run by hand ([`Writing::run`](crate::ledger::Writing::run)): refused as it compiles where it makes a
/// row of a table with a lifecycle, or sets its state.
#[macro_export]
macro_rules! sql {
    ($text:expr) => {
        const { $crate::ledger::Statement::checked($text) }
    };
}

/// A column of a table to change ([`Set`](crate::ledger::Set)), by its name; whether it is its module's alone is checked
/// against the table it is set in.
pub(crate) const fn kept_by_its_module(table: &str, column: &str) -> bool {
    let mut at = 0;
    while at < KEPT.len() {
        if same(KEPT[at].0.as_bytes(), table.as_bytes()) {
            let mut own = 0;
            while own < KEPT[at].1.len() {
                if same(KEPT[at].1[own].as_bytes(), column.as_bytes()) {
                    return true;
                }
                own += 1;
            }
        }
        at += 1;
    }
    false
}

const fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    while at < a.len() {
        if !a[at].eq_ignore_ascii_case(&b[at]) {
            return false;
        }
        at += 1;
    }
    true
}

const fn in_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Reads the statement word by word: after `INSERT INTO` or `REPLACE INTO`, or `UPDATE`, a kept table is found; one made
/// is refused, and one updated is where its own column is set, a word followed by `=`, before the `WHERE` of the update.
const fn may_write(text: &[u8]) -> bool {
    let (mut at, mut depth) = (0, 0);
    // The kept table being updated, by its place in `KEPT`, and the depth its update stands at.
    let mut updating: Option<(usize, i32)> = None;
    let (mut after_into, mut after_update, mut making) = (false, false, false);
    while at < text.len() {
        let byte = text[at];
        if byte == b'(' {
            depth += 1;
        } else if byte == b')' {
            depth -= 1;
        }
        if !in_word(byte) {
            at += 1;
            continue;
        }
        let from = at;
        while at < text.len() && in_word(text[at]) {
            at += 1;
        }
        let word = part(text, from, at);
        if let Some((table, stood)) = updating {
            if depth == stood && same(word, b"WHERE") {
                updating = None;
            } else if depth == stood && is_set(text, at) && owns(table, word) {
                return false;
            }
        }
        if after_into && place_of(word).is_some() {
            return false;
        }
        if after_update && let Some(table) = place_of(word) {
            updating = Some((table, depth));
        }
        after_into = making && same(word, b"INTO");
        after_update = same(word, b"UPDATE");
        making = same(word, b"INSERT")
            || same(word, b"REPLACE")
            || (making && (same(word, b"OR") || same(word, b"IGNORE") || same(word, b"REPLACE")));
    }
    true
}

const fn part(text: &[u8], from: usize, to: usize) -> &[u8] {
    text.split_at(to).0.split_at(from).1
}

/// Whether what follows a word is `=`: the column is being set, or compared, which a `SET` list doesn't do.
const fn is_set(text: &[u8], mut at: usize) -> bool {
    while at < text.len() && text[at].is_ascii_whitespace() {
        at += 1;
    }
    at < text.len() && text[at] == b'='
}

const fn place_of(word: &[u8]) -> Option<usize> {
    let mut at = 0;
    while at < KEPT.len() {
        if same(KEPT[at].0.as_bytes(), word) {
            return Some(at);
        }
        at += 1;
    }
    None
}

const fn owns(table: usize, word: &[u8]) -> bool {
    let columns = KEPT[table].1;
    let mut at = 0;
    while at < columns.len() {
        if same(columns[at].as_bytes(), word) {
            return true;
        }
        at += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn may(text: &str) -> bool {
        may_write(text.as_bytes())
    }

    #[test]
    fn refuses_a_state_written_by_hand() {
        assert!(!may("UPDATE tasks SET state = 'done' WHERE id = ?1"));
        assert!(!may("update tasks set title = ?1, State='done'"));
        assert!(!may("INSERT INTO runs (id, state) VALUES (?1, 'running')"));
        assert!(!may("INSERT OR IGNORE INTO tasks (id) VALUES (?1)"));
        assert!(!may("UPDATE external_links SET snapshot = ?1"));
    }

    #[test]
    fn takes_what_no_lifecycle_owns() {
        assert!(may("UPDATE tasks SET title = ?1 WHERE state = 'open'"));
        assert!(may(
            "UPDATE tasks SET opened_at = (SELECT max(x) FROM y WHERE state = 'a')"
        ));
        assert!(may("UPDATE folders SET state = 'removed' WHERE id = ?1"));
        assert!(may("INSERT INTO pins (task_id) SELECT id FROM tasks"));
        assert!(may("DELETE FROM tasks_seen WHERE task_id = ?1"));
    }
}
