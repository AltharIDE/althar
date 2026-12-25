//! What a press in Settings, or on where a clone goes, asks of this computer: the app's icon, the folder its data is in
//! shown, and the person's own place for a clone.

mod support;

use std::rc::Rc;

use althar_window::features::settings::app_icon::AppIconModel;
use althar_window::features::settings::storage::StorageModel;
use althar_window::host::{ClonePlace, FakeHost, StoragePlace};
use althar_window::shared::repositories::folders::Folders;
use futures_lite::future::block_on;

use support::opened;

#[test]
fn an_icon_shows_from_its_press_and_goes_back_with_a_line_where_it_wasnt_kept() {
    for kept in [true, false] {
        let on = opened();
        let host = FakeHost {
            app_icon: Some("cobalt".into()),
            icon_kept: kept,
            ..FakeHost::default()
        };
        let model = AppIconModel::new(Rc::new(host), &on.scope).unwrap();
        let told = on.told.get();
        model.choose("ink");
        assert!(on.told.get() > told && !model.failed());
        on.runtime.run();
        assert_eq!(model.failed(), !kept);
    }
}

#[test]
fn says_beside_a_folder_why_it_couldnt_be_shown() {
    for why in [Some("No file manager answered."), None] {
        let on = opened();
        let host = FakeHost {
            storage_unshown: why.map(str::to_owned),
            ..FakeHost::default()
        };
        let model = StorageModel::new(on.workspace.clone(), Rc::new(host), &on.scope);
        model.show(StoragePlace::Logs);
        on.runtime.run();
        for (place, _, _, problem) in model.places() {
            let said = why.filter(|_| place == StoragePlace::Logs);
            assert_eq!(problem.as_deref(), said);
        }
    }
}

#[test]
fn a_clone_goes_where_the_person_picks_on_this_computer() {
    let on = opened();
    let place = ClonePlace {
        grant: "g1".into(),
        place: "~/Code".into(),
    };
    let host = FakeHost {
        other_place: Some(place.clone()),
        ..FakeHost::default()
    };
    let folders = Folders::of(&on.workspace, Rc::new(host));
    assert_eq!(block_on(folders.pick_clone_place()), Some(place));
}
