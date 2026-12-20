//! Althar's feature flags (apps/desktop/src/main/preferences/featureFlags.ts, heldFeatureFlags.ts): work already on main
//! that isn't released yet, each off until it is, this computer's alone. A packaged app has them all off, always: it
//! reads nothing and offers no way to turn one on. A build from source keeps them in desktop.json, under
//! `featureFlags`, so they last across restarts.
//!
//! - `accounts`: the person's Althar account, in Althar Cloud.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;
use serde_json::{Value, json};

use super::file;

pub const FEATURE_FLAGS_KEY: &str = "featureFlags";

/// The flags, each on only where it is kept as `true`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FeatureFlags {
    pub accounts: bool,
}

/// Every flag Althar has, by name.
pub const FEATURE_FLAGS: [&str; 1] = ["accounts"];

/// The flags as kept: anything but `true`, or nothing, is off.
pub fn flags_in(kept: &Value) -> FeatureFlags {
    FeatureFlags {
        accounts: kept.get("accounts") == Some(&Value::Bool(true)),
    }
}

/// What a window reads as it loads: the flags, and whether it is a build from source, which may change them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct FeaturesHanded {
    pub flags: FeatureFlags,
    pub dev: bool,
}

/// The flags as this launch holds them.
pub struct HeldFlags {
    dev: bool,
    profile: Box<dyn Fn() -> PathBuf + Send + Sync>,
    flags: Mutex<FeatureFlags>,
}

/// Why a flag wasn't changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlagRefused {
    /// No such flag, or a value that isn't on or off.
    NoSuchFlag(String),
    /// A packaged app changes none.
    Packaged,
    NotKept(String),
}

impl HeldFlags {
    /// Read at once in a build from source (`dev`); all off, and nothing read, in a packaged app.
    pub fn read(dev: bool, profile: impl Fn() -> PathBuf + Send + Sync + 'static) -> HeldFlags {
        let flags = if dev {
            flags_in(&file::read(&profile()).value(FEATURE_FLAGS_KEY))
        } else {
            FeatureFlags::default()
        };
        HeldFlags {
            dev,
            profile: Box::new(profile),
            flags: Mutex::new(flags),
        }
    }

    pub fn now(&self) -> FeatureFlags {
        *self.flags.lock().unwrap_or_else(|held| held.into_inner())
    }

    pub fn handed(&self) -> FeaturesHanded {
        FeaturesHanded {
            flags: self.now(),
            dev: self.dev,
        }
    }

    /// Changes one, kept for the next launch beside the other preferences, then the flags as they stand, for the app
    /// to act on in the runtime and every window.
    pub fn set(&self, flag: &str, on: &Value) -> Result<FeatureFlags, FlagRefused> {
        if !self.dev {
            return Err(FlagRefused::Packaged);
        }
        let (true, Some(on)) = (FEATURE_FLAGS.contains(&flag), on.as_bool()) else {
            return Err(FlagRefused::NoSuchFlag(flag.to_owned()));
        };
        let mut flags = self.flags.lock().unwrap_or_else(|held| held.into_inner());
        let next = FeatureFlags { accounts: on };
        file::write_value(&(self.profile)(), FEATURE_FLAGS_KEY, &json!(next))
            .map_err(|error| FlagRefused::NotKept(error.to_string()))?;
        *flags = next;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept_on() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("desktop.json"),
            r#"{"appearance":"dark","featureFlags":{"accounts":true}}"#,
        )
        .unwrap();
        let profile = dir.path().to_owned();
        (dir, profile)
    }

    #[test]
    fn are_all_off_in_a_packaged_app_whatever_the_profile_keeps_with_no_way_to_turn_one_on() {
        let (_dir, profile) = kept_on();
        let flags = HeldFlags::read(false, move || profile.clone());
        assert_eq!(flags.now(), FeatureFlags { accounts: false });
        assert_eq!(
            flags.set("accounts", &json!(true)),
            Err(FlagRefused::Packaged)
        );
        assert_eq!(
            flags.handed(),
            FeaturesHanded {
                flags: FeatureFlags::default(),
                dev: false
            }
        );
    }

    #[test]
    fn keep_a_change_for_the_next_launch_beside_the_other_preferences() {
        let (_dir, profile) = kept_on();
        let at = profile.clone();
        let flags = HeldFlags::read(true, move || at.clone());
        assert!(flags.now().accounts);
        assert_eq!(
            flags.set("accounts", &json!(false)),
            Ok(FeatureFlags { accounts: false })
        );
        assert_eq!(
            serde_json::from_str::<Value>(
                &std::fs::read_to_string(profile.join("desktop.json")).unwrap()
            )
            .unwrap(),
            json!({ "appearance": "dark", "featureFlags": { "accounts": false } })
        );
        let at = profile.clone();
        assert!(!HeldFlags::read(true, move || at.clone()).now().accounts);
        assert!(matches!(
            flags.set("cloudHomes", &json!(true)),
            Err(FlagRefused::NoSuchFlag(_))
        ));
        assert!(matches!(
            flags.set("accounts", &json!("yes")),
            Err(FlagRefused::NoSuchFlag(_))
        ));
        let fresh = tempfile::tempdir().unwrap();
        let at = fresh.path().to_owned();
        assert_eq!(
            HeldFlags::read(true, move || at.clone()).now(),
            FeatureFlags::default()
        );
    }
}
