//! What is changed most often, one press each, as round switches (`features/settings/QuickCards.tsx`): keeping this
//! computer awake while work runs, notifications, their sound, and how hard it works in the bar. A card's circle turns it
//! on or off; its name opens the section it is in. The sound comes back as it was: turning Sound off keeps the one there
//! was, to put back.

use althar_words::words;
use serde_json::Value;

use crate::host::Platform;
use crate::shared::window::preferences::{Preferences, PreferencesModel};

/// The sound a notification plays, by its value: the system's own.
pub const SYSTEM_SOUND: &str = "default";

/// One of the cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Awake,
    Notify,
    Sound,
    Load,
}

/// A card, as the preferences stand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub quick: Quick,
    pub key: &'static str,
    pub title: &'static str,
    pub line: String,
    pub on: bool,
    pub section: &'static str,
}

/// The sound turning Sound on puts back: the one there was before it was silenced; before any, Glass where this Mac has
/// it, else its first, and off a Mac the system's own.
pub fn sound_to_put_back(last: Option<&str>, sounds: &[String], platform: Platform) -> String {
    if let Some(last) = last {
        return last.to_owned();
    }
    if platform != Platform::Mac {
        return SYSTEM_SOUND.to_owned();
    }
    sounds
        .iter()
        .find(|sound| *sound == "Glass")
        .or(sounds.first())
        .cloned()
        .unwrap_or_else(|| SYSTEM_SOUND.to_owned())
}

/// The cards, as the preferences stand.
pub fn cards_of(now: &Preferences) -> [Card; 4] {
    let t = &words().app.settings.setting;
    let says = |on: bool, line: &str| if on { line } else { t.off }.to_owned();
    [
        Card {
            quick: Quick::Awake,
            key: "awake",
            title: t.awake,
            line: says(now.keep_awake, t.awake_on),
            on: now.keep_awake,
            section: "this-mac",
        },
        Card {
            quick: Quick::Notify,
            key: "notify",
            title: t.notify,
            line: says(now.notifying(), t.notify_on),
            on: now.notifying(),
            section: "notifications",
        },
        Card {
            quick: Quick::Sound,
            key: "sound",
            title: t.sound,
            line: match now.sound.as_deref() {
                None => t.silent.to_owned(),
                Some(SYSTEM_SOUND) => t.system_sound.to_owned(),
                Some(sound) => sound.to_owned(),
            },
            on: now.sound.is_some(),
            section: "notifications",
        },
        Card {
            quick: Quick::Load,
            key: "load",
            title: t.load,
            line: says(now.show_load, t.load_on),
            on: now.show_load,
            section: "this-mac",
        },
    ]
}

/// Turns a card on or off.
pub fn turn(
    model: &PreferencesModel,
    quick: Quick,
    on: bool,
    sounds: &[String],
    platform: Platform,
) {
    match quick {
        Quick::Awake => model.set("keepAwake", on),
        Quick::Load => model.set("showLoad", on),
        // The round switch turns every kind of notification on or off together.
        Quick::Notify => {
            for key in ["notifyCalls", "notifyReady", "notifyStopped"] {
                model.set(key, on);
            }
        }
        Quick::Sound => {
            let now = model.now();
            if on {
                let sound = sound_to_put_back(now.last_sound.as_deref(), sounds, platform);
                model.set("sound", sound);
            } else if let Some(sound) = now.sound {
                model.set("lastSound", sound);
                model.set("sound", Value::Null);
            }
        }
    }
}
