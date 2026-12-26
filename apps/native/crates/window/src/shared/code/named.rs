//! The names in a thread that open code, one after another: where the one open is among them, and which comes next.

/// A name in the thread: the item it is said in, and the code it names, by the kit's key for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub said_in: String,
    pub key: String,
}

/// Where the open name is among the thread's: the one it was opened from while that is there, else the first naming the
/// same.
pub fn place_among(names: &[Named], said_in: Option<&str>, key: &str) -> Option<usize> {
    let same = |named: &&Named| named.key == key;
    (said_in.and_then(|said| {
        names
            .iter()
            .position(|one| one.said_in == said && one.key == key)
    }))
    .or_else(|| names.iter().position(|one| same(&one)))
}

/// The next name, or the last, that names other code than the one open; with none open, the first or the last.
pub fn step_among(
    names: &[Named],
    open: Option<(Option<&str>, &str)>,
    forward: bool,
) -> Option<usize> {
    let at = open.and_then(|(said, key)| place_among(names, said, key));
    let other = |at: &usize| open.is_none_or(|(_, key)| names[*at].key != key);
    match forward {
        true => (at.map_or(0, |at| at + 1)..names.len()).find(other),
        false => (0..at.unwrap_or(names.len())).rev().find(other),
    }
}

#[cfg(test)]
mod tests {
    use super::{Named, place_among, step_among};

    fn thread() -> Vec<Named> {
        [
            ("a", "one"),
            ("a", "two"),
            ("b", "one"),
            ("c", "one"),
            ("c", "three"),
        ]
        .map(|(said, key)| Named {
            said_in: said.to_owned(),
            key: key.into(),
        })
        .into()
    }

    /// The name pressed is where the panel is, not the first of those naming the same file.
    #[test]
    fn the_one_open_is_where_it_was_pressed() {
        let names = thread();
        assert_eq!(place_among(&names, Some("c"), "one"), Some(3));
        assert_eq!(place_among(&names, None, "one"), Some(0));
        // Pressed in an item that has gone, or opened from elsewhere: the first naming the same.
        assert_eq!(place_among(&names, Some("gone"), "three"), Some(4));
        assert_eq!(place_among(&names, None, "elsewhere"), None);
    }

    /// Names of the file already open are passed over; with none open, it starts at an end.
    #[test]
    fn steps_to_the_next_name_of_other_code() {
        let names = thread();
        assert_eq!(step_among(&names, None, true), Some(0));
        assert_eq!(step_among(&names, None, false), Some(4));
        assert_eq!(step_among(&names, Some((Some("a"), "two")), true), Some(2));
        assert_eq!(step_among(&names, Some((Some("b"), "one")), true), Some(4));
        assert_eq!(step_among(&names, Some((Some("b"), "one")), false), Some(1));
        assert_eq!(step_among(&names, Some((Some("c"), "three")), true), None);
        assert_eq!(step_among(&names, Some((Some("a"), "one")), false), None);
    }
}
