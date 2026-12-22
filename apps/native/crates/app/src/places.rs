//! Where Althar keeps what it keeps, found as Electron's main finds it (`places/locations.ts`, `windowFolder.ts`, and
//! the runtime's `kit/files/locations.ts`), so both apps open the same profile: the profile, where new tasks' folders
//! go and the folder the person chose instead, the window's own folder, the logs, and V8's compiled code.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// Where each place is.
#[derive(Clone, Debug, PartialEq)]
pub struct Places {
    pub home: PathBuf,
    pub profile: PathBuf,
    pub worktrees: PathBuf,
    /// Where the environment says they go (`ALTHAR_WORKTREES`), where it does.
    pub told_worktrees: Option<PathBuf>,
    /// The folder the person chose in Settings for new tasks' folders, where they chose one.
    pub chosen_worktrees: Option<PathBuf>,
    /// The window's own folder: what it remembers, beside the profile's.
    pub window: PathBuf,
    pub logs: PathBuf,
    pub compile_cache: PathBuf,
}

/// What a place is found from: the environment, the home folder, and whether a path exists.
pub struct Finding<'a> {
    pub env: &'a dyn Fn(&str) -> Option<String>,
    pub home: &'a Path,
    pub mac: bool,
    pub windows: bool,
    pub exists: &'a dyn Fn(&Path) -> bool,
    /// The profile's `desktop.json`, read.
    pub read: &'a dyn Fn(&Path) -> Option<String>,
}

impl Places {
    /// The places of this run of the app.
    pub fn here() -> Places {
        // The home folder as Node's `homedir()` finds it for the runtime: `HOME` on Unix, `USERPROFILE` on Windows.
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        Places::find(&Finding {
            env: &|name| std::env::var(name).ok(),
            home: &home,
            mac: cfg!(target_os = "macos"),
            windows: cfg!(windows),
            exists: &|path| path.exists(),
            read: &|path| std::fs::read_to_string(path).ok(),
        })
    }

    pub fn find(finding: &Finding<'_>) -> Places {
        // What the environment says, where it says anything.
        let given = |name: &str| (finding.env)(name).filter(|value| !value.is_empty());
        // Althar's folder, or the one Charrette left where only that one is there.
        let either = |path: PathBuf, former: PathBuf| {
            if !(finding.exists)(&path) && (finding.exists)(&former) {
                former
            } else {
                path
            }
        };
        let own_profile = given("ALTHAR_PROFILE");
        let profile = match &own_profile {
            Some(told) => PathBuf::from(told),
            None if finding.mac => {
                let data = finding.home.join("Library/Application Support");
                either(data.join("Althar"), data.join("Charrette"))
            }
            None => {
                let data = given("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| finding.home.join(".local/share"));
                either(data.join("althar"), data.join("charrette"))
            }
        };
        let told_worktrees = given("ALTHAR_WORKTREES");
        // A Flatpak's home is a fresh empty one each run: its tasks' folders are kept beside its profile, where they
        // last, whatever the environment or Settings name (`locations.ts`, `taskFoldersAtStart`).
        let sandboxed = (finding.env)("FLATPAK_ID").is_some();
        let worktrees = if sandboxed {
            profile.join("worktrees")
        } else {
            told_worktrees
                .clone()
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    either(finding.home.join("Althar"), finding.home.join("Charrette"))
                })
        };
        // The folder chosen in Settings counts only where the environment names none, outside a Flatpak.
        let told = told_worktrees.clone().map(PathBuf::from);
        let chosen_worktrees = match told_worktrees {
            _ if sandboxed => None,
            Some(_) => None,
            None => (finding.read)(&profile.join("desktop.json")).and_then(|kept| chosen(&kept)),
        };
        // The app's data folder, as Electron names it (`appData`), where no profile is given.
        let app_data = || {
            if finding.mac {
                finding.home.join("Library/Application Support")
            } else if finding.windows {
                given("APPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| finding.home.join("AppData").join("Roaming"))
            } else {
                given("XDG_CONFIG_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| finding.home.join(".config"))
            }
        };
        let window = match &own_profile {
            Some(profile) => Path::new(profile).join("window"),
            None => app_data().join("@althar").join("desktop"),
        };
        let logs = match &own_profile {
            Some(profile) => Path::new(profile).join("logs"),
            // Electron's own logs' folder (`app.getPath('logs')`): the person's Library's on a Mac, by the app's name,
            // and the window folder's elsewhere.
            None if finding.mac => finding.home.join("Library/Logs/Althar"),
            None => window.join("logs"),
        };
        Places {
            compile_cache: window.join("compile-cache"),
            home: finding.home.to_owned(),
            profile,
            worktrees,
            told_worktrees: told,
            chosen_worktrees,
            window,
            logs,
        }
    }
}

/// The folder kept under `taskFolders` in the profile's `desktop.json`, where it is absolute.
fn chosen(kept: &str) -> Option<PathBuf> {
    let kept: Value = serde_json::from_str(kept).ok()?;
    let chosen = kept.get("taskFolders")?.as_str()?;
    Path::new(chosen)
        .is_absolute()
        .then(|| PathBuf::from(chosen))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn places(env: &[(&str, &str)], existing: &[&str], kept: Option<&str>) -> Places {
        let env: HashMap<String, String> = env
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        let existing: Vec<PathBuf> = existing.iter().map(PathBuf::from).collect();
        Places::find(&Finding {
            env: &|name| env.get(name).cloned(),
            home: Path::new("/home/someone"),
            mac: false,
            windows: false,
            exists: &|path| existing.iter().any(|one| one == path),
            read: &|_| kept.map(str::to_owned),
        })
    }

    #[test]
    fn finds_a_profile_it_is_given_and_keeps_the_window_and_logs_in_it() {
        let places = places(&[("ALTHAR_PROFILE", "/tmp/p")], &[], None);
        assert_eq!(places.profile, PathBuf::from("/tmp/p"));
        assert_eq!(places.window, PathBuf::from("/tmp/p/window"));
        assert_eq!(places.logs, PathBuf::from("/tmp/p/logs"));
        assert_eq!(
            places.compile_cache,
            PathBuf::from("/tmp/p/window/compile-cache")
        );
        assert_eq!(places.worktrees, PathBuf::from("/home/someone/Althar"));
    }

    #[test]
    fn finds_the_platforms_profile_and_charrettes_where_only_that_is_there() {
        let fresh = places(&[], &[], None);
        assert_eq!(
            fresh.profile,
            PathBuf::from("/home/someone/.local/share/althar")
        );
        assert_eq!(
            fresh.window,
            PathBuf::from("/home/someone/.config/@althar/desktop")
        );
        let former = places(
            &[("XDG_DATA_HOME", "/data")],
            &["/data/charrette", "/home/someone/Charrette"],
            None,
        );
        assert_eq!(former.profile, PathBuf::from("/data/charrette"));
        assert_eq!(former.worktrees, PathBuf::from("/home/someone/Charrette"));
    }

    #[test]
    fn keeps_the_window_and_logs_where_electron_does_on_each_system() {
        let on = |mac: bool, windows: bool, app_data: Option<&str>| {
            Places::find(&Finding {
                env: &|name| (name == "APPDATA").then(|| app_data.map(str::to_owned))?,
                home: Path::new("/home/someone"),
                mac,
                windows,
                exists: &|_| false,
                read: &|_| None,
            })
        };
        let windows = on(false, true, Some("/home/someone/roaming"));
        assert_eq!(
            windows.window,
            PathBuf::from("/home/someone/roaming/@althar/desktop")
        );
        assert_eq!(windows.logs, windows.window.join("logs"));
        // The profile is the runtime's to name (`locations.ts`), which has one rule off a Mac.
        assert_eq!(
            windows.profile,
            PathBuf::from("/home/someone/.local/share/althar")
        );
        assert_eq!(
            on(false, true, None).window,
            PathBuf::from("/home/someone/AppData/Roaming/@althar/desktop")
        );
        let mac = on(true, false, None);
        assert_eq!(
            mac.window,
            PathBuf::from("/home/someone/Library/Application Support/@althar/desktop")
        );
        assert_eq!(mac.logs, PathBuf::from("/home/someone/Library/Logs/Althar"));
    }

    #[test]
    fn an_empty_variable_says_nothing() {
        let places = places(
            &[("ALTHAR_PROFILE", ""), ("ALTHAR_WORKTREES", "")],
            &[],
            None,
        );
        assert_eq!(
            places.profile,
            PathBuf::from("/home/someone/.local/share/althar")
        );
        assert_eq!(places.worktrees, PathBuf::from("/home/someone/Althar"));
    }

    #[test]
    fn reads_the_folder_the_person_chose_unless_the_environment_names_one() {
        // Whole, as the system has a path: Windows' begins with its drive.
        let elsewhere = if cfg!(windows) {
            "D:/elsewhere"
        } else {
            "/elsewhere"
        };
        let kept = format!(r#"{{"taskFolders":"{elsewhere}"}}"#);
        let kept = Some(kept.as_str());
        assert_eq!(
            places(&[], &[], kept).chosen_worktrees,
            Some(PathBuf::from(elsewhere))
        );
        assert_eq!(
            places(&[("ALTHAR_WORKTREES", "/w")], &[], kept).chosen_worktrees,
            None
        );
        assert_eq!(
            places(&[], &[], Some(r#"{"taskFolders":"relative"}"#)).chosen_worktrees,
            None
        );
        assert_eq!(places(&[], &[], Some("not json")).chosen_worktrees, None);
    }

    #[test]
    fn a_flatpak_keeps_its_tasks_folders_beside_its_profile_whatever_is_chosen() {
        let kept = Some(r#"{"taskFolders":"/elsewhere"}"#);
        let flatpak = places(
            &[
                ("FLATPAK_ID", "dev.althar.Althar"),
                ("ALTHAR_PROFILE", "/p"),
                ("ALTHAR_WORKTREES", "/w"),
            ],
            &[],
            kept,
        );
        assert_eq!(flatpak.worktrees, PathBuf::from("/p/worktrees"));
        assert_eq!(flatpak.chosen_worktrees, None);
        let sandboxed = places(&[("FLATPAK_ID", "dev.althar.Althar")], &[], kept);
        assert_eq!(
            sandboxed.worktrees,
            PathBuf::from("/home/someone/.local/share/althar/worktrees")
        );
        assert_eq!(sandboxed.chosen_worktrees, None);
    }
}
