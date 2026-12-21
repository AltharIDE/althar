//! What the window reads as it opens (`data/open.ts`).

use std::collections::{BTreeMap, HashSet};

use althar_window::data::open::{AfterOpen, Opened, ReadAhead, read_ahead};
use althar_window::navigation::tabs::{Kept, TabPlace};

fn kept() -> Kept {
    Kept {
        open: vec!["p1".into(), "p2".into(), "gone".into()],
        places: BTreeMap::from([(
            "p1".to_owned(),
            TabPlace::Thread {
                thread_id: "th1".into(),
            },
        )]),
        ..Default::default()
    }
}

#[test]
fn reads_the_place_each_open_tab_was_left_on_for_the_projects_the_workspace_lists() {
    let known: HashSet<String> = ["p1", "p2"].iter().map(|id| (*id).to_owned()).collect();
    assert_eq!(
        read_ahead(Some(&kept()), &known),
        [
            ReadAhead::Thread("th1".into()),
            ReadAhead::Project("p2".into())
        ]
    );
    assert!(read_ahead(None, &known).is_empty());
}

#[test]
fn follows_opening_once_and_reads_models_ahead_only_for_a_workspace_with_projects() {
    let opened = Opened::new(&["p1".into(), "p2".into()], Some(&kept()));
    assert!(opened.has_projects());
    assert_eq!(
        opened.after_open(),
        Some(AfterOpen {
            status: true,
            models: true,
            places: vec![
                ReadAhead::Thread("th1".into()),
                ReadAhead::Project("p2".into())
            ],
        })
    );
    assert_eq!(opened.after_open(), None);
    let empty = Opened::new(&[], None);
    assert!(!empty.after_open().expect("once").models);
}
