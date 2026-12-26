//! The entries the finder ranks, as the catalog is read again (`features/finder/ranked.rs`): ranked again only where they
//! say something new.

use std::sync::Arc;

use althar_window::features::finder::model::{Entry, Go, IconName, Kind};
use althar_window::features::finder::ranked::Given;

fn entry(id: &str, title: &str) -> Entry {
    let go = Go::Task {
        slug: id.to_owned(),
        at: None,
    };
    Entry::new(id, Kind::Task, title, IconName::Work, go)
}

fn catalog() -> Vec<Entry> {
    vec![
        Entry {
            facts: Some(vec!["#845".to_owned()]),
            ..entry("a", "Retry checkout deliveries")
        },
        entry("b", "Compact the database"),
        entry("c", "Rate-limit refunds"),
    ]
}

/// Whether the entries given as `next` after the catalog's are ranked again.
fn ranks_again(next: Vec<Entry>) -> bool {
    let mut given = Given::default();
    given.read_again(catalog());
    let first = given.clone();
    given.read_again(next.clone());
    assert_eq!(*given.entries, next);
    // What stays is the same list, not one alike: matching keeps what it made of it.
    let stays = Arc::ptr_eq(&given.entries, &first.entries);
    assert_eq!(stays, given.version == first.version);
    !stays
}

#[test]
fn a_catalog_read_again_unchanged_is_not_ranked_again() {
    assert!(!ranks_again(catalog()));
}

#[test]
fn an_entry_that_changed_is_ranked_again() {
    let mut changed = catalog();
    changed[2].title = "Rate-limit the database".to_owned();
    assert!(ranks_again(changed));
    let mut changed = catalog();
    changed[0].facts = None;
    assert!(ranks_again(changed));
}

#[test]
fn entries_that_come_go_or_move_are_ranked_again() {
    let [a, b, c]: [Entry; 3] = catalog().try_into().expect("three");
    let d = entry("d", "Database backups");
    assert!(ranks_again(vec![c.clone(), a.clone(), b.clone()]));
    assert!(ranks_again(vec![a.clone(), b.clone()]));
    assert!(ranks_again(vec![a, b, c, d]));
    assert!(ranks_again(Vec::new()));
}
