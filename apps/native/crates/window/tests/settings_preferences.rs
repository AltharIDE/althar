//! The app's own preferences, as every screen shows and changes them (`usePreferences.ts`), and the quick settings' cards
//! (`QuickCards.tsx`).

mod support;

use std::rc::Rc;

use althar_window::features::settings::cards::{Quick, cards_of, sound_to_put_back, turn};
use althar_window::host::{FakeHost, Platform};
use althar_window::shared::window::preferences::{PreferenceStore, PreferencesModel};
use serde_json::json;

use support::opened;

#[test]
fn a_change_shows_at_once_on_every_screen_and_goes_back_where_it_isnt_kept() {
    let opened = opened();
    let host = FakeHost::default();
    let store = PreferenceStore::new(Rc::new(host.clone()));
    let (page, quick) = (
        PreferencesModel::new(&store, &opened.scope),
        PreferencesModel::new(&store, &opened.scope),
    );
    page.set("appearance", "dark");
    assert_eq!(quick.now().appearance, "dark", "at once, on both");
    opened.runtime.run();
    assert_eq!(host.preferences.borrow().appearance, "dark");

    host.keeps_nothing.set(true);
    page.set("appearance", "light");
    assert_eq!(page.now().appearance, "light");
    opened.runtime.run();
    assert_eq!(quick.now().appearance, "dark", "as it was kept");
    assert!(
        page.failed() && !quick.failed(),
        "said where it was made alone"
    );
    host.keeps_nothing.set(false);
    page.set("keepAwake", false);
    assert!(!page.failed());
}

/// Two windows of the app: what is changed in one shows in the other at once, and the old choice pressed there is a change.
#[test]
fn a_change_made_in_one_window_shows_in_every_other() {
    let opened = opened();
    let host = FakeHost::default();
    let app = gpui_kit::TestAppContext::single();
    let window = || {
        let hosted: althar_window::host::Hosted = Rc::new(host.clone());
        app.update(|cx| althar_window::views::preferences(&hosted, cx))
    };
    let (one, other) = (window(), window());
    let (told, count) = althar_window::model::Scope::counted(opened.scope.runtime().clone());
    let (here, there) = (
        PreferencesModel::new(&one, &opened.scope),
        PreferencesModel::new(&other, &told),
    );
    here.set("appearance", "dark");
    assert_eq!(there.now().appearance, "dark");
    assert!(count.get() > 0, "and it is drawn again");
    opened.runtime.run();
    there.set("appearance", "light");
    opened.runtime.run();
    assert_eq!(here.now().appearance, "light");
    assert_eq!(host.preferences.borrow().appearance, "light");
    // The last window gone, the next opens on what the app kept.
    drop((one, other, here, there));
    host.preferences.borrow_mut().appearance = "system".into();
    assert_eq!(window().now().appearance, "system");
}

#[test]
fn only_the_latest_changes_answer_shows() {
    let opened = opened();
    let store = PreferenceStore::new(Rc::new(FakeHost::default()));
    let model = PreferencesModel::new(&store, &opened.scope);
    for on in [false, true, false] {
        model.set("showLoad", on);
    }
    opened.runtime.run();
    assert!(!model.now().show_load);
}

#[test]
fn a_card_turns_its_setting_over_and_sound_puts_back_the_one_there_was() {
    let opened = opened();
    let store = PreferenceStore::new(Rc::new(FakeHost::default()));
    let model = PreferencesModel::new(&store, &opened.scope);
    let sounds = ["Basso".to_owned(), "Glass".to_owned()];
    let flip = |quick, on| {
        turn(&model, quick, on, &sounds, Platform::Mac);
        opened.runtime.run();
    };
    flip(Quick::Notify, false);
    let now = model.now();
    assert!(!now.notify_calls && !now.notify_ready && !now.notify_stopped);
    assert_eq!(cards_of(&now)[1].line, "Off");

    model.set("sound", "Basso");
    flip(Quick::Sound, false);
    assert_eq!(model.now().sound, None);
    assert_eq!(cards_of(&model.now())[2].line, "Silent");
    flip(Quick::Sound, true);
    assert_eq!(model.now().sound.as_deref(), Some("Basso"));

    assert_eq!(sound_to_put_back(None, &sounds, Platform::Mac), "Glass");
    assert_eq!(sound_to_put_back(None, &sounds, Platform::Linux), "default");
}

/// What a value newer than this window can't read leaves alone.
#[test]
fn a_value_a_key_cant_hold_changes_nothing() {
    let now = FakeHost::default().preferences.borrow().clone();
    assert_eq!(now.with("showLoad", &json!("often")), now);
}
