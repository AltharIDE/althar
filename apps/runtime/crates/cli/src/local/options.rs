//! What a task of the command line's own is given (apps/cli/src/local/options.ts): which folder to open, the task to start,
//! the agent to start it on, and where the profile and the tasks' folders live.

use std::path::{Path, PathBuf};

use althar_kit::files::usable_root;
use althar_kit::js;
use serde_json::Value;

pub const USAGE: &str =
    "Usage: althar <folder> --task \"<title>\" [--agent claude-code|codex|opencode] [--model <id>]
                 [--profile <dir>] [--worktrees <dir>]

Opens <folder> as a project, starts the task in a worktree of its own, and
starts its agent. Then type to talk to the agent; /help lists the commands.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub folder: String,
    pub task: String,
    pub agent: String,
    pub model: Option<String>,
    pub profile: String,
    /// Where new tasks' folders go, where the person says: else where they go for the profile ([`Places::worktrees`]).
    pub worktrees: Option<String>,
}

/// Reads the arguments, or says what is wrong with them.
pub fn parse(args: &[String], profile: impl FnOnce() -> String) -> Result<Options, String> {
    let (mut given, mut folders) = (Vec::<(&str, &str)>::new(), Vec::new());
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let Some(name) = arg.strip_prefix("--") else {
            folders.push(arg);
            continue;
        };
        match args.next().filter(|value| !value.starts_with("--")) {
            Some(value) => given.push((name, value)),
            None => return Err(format!("{arg} needs a value.")),
        }
    }
    const KNOWN: [&str; 5] = ["task", "agent", "model", "profile", "worktrees"];
    if let Some((name, _)) = given.iter().find(|(name, _)| !KNOWN.contains(name)) {
        return Err(format!("There is no --{name} option."));
    }
    // Said twice, the last counts.
    let said = |name: &str| {
        let of = given.iter().rev().find(|(given, _)| *given == name);
        of.map(|(_, value)| (*value).to_owned())
    };
    let folder = match folders.as_slice() {
        [] => return Err("Name the folder to open.".to_owned()),
        [folder] => (*folder).to_owned(),
        [_, more @ ..] => {
            let more = more.join(", ");
            return Err(format!("One folder at a time; also got {more}."));
        }
    };
    let task = said("task").unwrap_or_default();
    let task = js::trim(&task);
    if task.is_empty() {
        return Err("Give the task a title with --task.".to_owned());
    }
    Ok(Options {
        folder,
        task: task.to_owned(),
        agent: said("agent").unwrap_or_else(|| "claude-code".to_owned()),
        model: said("model"),
        profile: said("profile").unwrap_or_else(profile),
        worktrees: said("worktrees"),
    })
}

/// Where Althar keeps a person's profile and their tasks' folders, unless told otherwise
/// (packages/runtime/src/kit/files/locations.ts). Until October 2026 Althar was called Charrette: where its folders are on
/// this machine and Althar's aren't, they are used as they are.
pub struct Places<V> {
    pub home: PathBuf,
    pub is_mac: bool,
    /// What the environment says.
    pub variable: V,
}

/// Althar's folder, or the one Charrette left where only that one is there.
fn either(path: PathBuf, former: PathBuf) -> PathBuf {
    match !path.exists() && former.exists() {
        true => former,
        false => path,
    }
}

impl Places<fn(&str) -> Option<String>> {
    /// This computer's.
    pub fn here() -> Self {
        Self {
            home: std::env::home_dir().unwrap_or_default(),
            is_mac: cfg!(target_os = "macos"),
            variable: crate::here::variable,
        }
    }
}

impl<V: Fn(&str) -> Option<String>> Places<V> {
    fn given(&self, name: &str) -> Option<PathBuf> {
        let said = (self.variable)(name).filter(|said| !said.is_empty());
        said.map(PathBuf::from)
    }

    /// Where the profile is on this platform.
    pub fn profile(&self) -> PathBuf {
        if let Some(told) = self.given("ALTHAR_PROFILE") {
            return told;
        }
        if self.is_mac {
            let data = self.home.join("Library").join("Application Support");
            return either(data.join("Althar"), data.join("Charrette"));
        }
        let data = self.given("XDG_DATA_HOME");
        let data = data.unwrap_or_else(|| self.home.join(".local").join("share"));
        either(data.join("althar"), data.join("charrette"))
    }

    /// Where new tasks' folders go for a profile, as the app has it: where the environment says, else the folder the person
    /// chose in the app's Settings where it can be used now, else the platform's.
    pub fn worktrees(&self, profile: &Path) -> PathBuf {
        let told = self.given("ALTHAR_WORKTREES");
        let chosen = || chosen(profile).filter(|folder| usable_root(folder));
        told.or_else(chosen)
            .unwrap_or_else(|| either(self.home.join("Althar"), self.home.join("Charrette")))
    }
}

/// The folder the person chose for new tasks' folders, as the app keeps it beside the profile's store.
fn chosen(profile: &Path) -> Option<PathBuf> {
    let kept = std::fs::read(profile.join("desktop.json")).ok()?;
    let kept: Value = serde_json::from_slice(&kept).ok()?;
    let folder = PathBuf::from(kept.get("taskFolders")?.as_str()?);
    folder.is_absolute().then_some(folder)
}

#[cfg(test)]
mod tests {
    use althar_kit::files::{TASK_FOLDERS_MARK, real_path};

    use super::*;

    fn read(args: &[&str]) -> Result<Options, String> {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        parse(&args, || "/p".to_owned())
    }

    #[test]
    fn a_task_is_its_folder_its_title_and_what_it_runs_on() {
        let given = read(&[
            "--task",
            " Say hello ",
            "/code",
            "--model",
            "a",
            "--model",
            "b",
        ]);
        assert_eq!(
            given,
            Ok(Options {
                folder: "/code".into(),
                task: "Say hello".into(),
                agent: "claude-code".into(),
                model: Some("b".into()),
                profile: "/p".into(),
                worktrees: None,
            })
        );
        let given = read(&[
            "/code",
            "--task",
            "x",
            "--profile",
            "/q",
            "--worktrees",
            "/w",
        ])
        .unwrap();
        assert_eq!(
            (given.profile, given.worktrees),
            ("/q".into(), Some("/w".into()))
        );
    }

    #[test]
    fn a_profile_and_its_tasks_folders_are_where_the_app_has_them() {
        let home = tempfile::tempdir().unwrap();
        let home = real_path(home.path()).unwrap();
        let places = |is_mac, said: &'static [(&str, &str)]| Places {
            home: home.clone(),
            is_mac,
            variable: move |name: &str| {
                let of = said.iter().find(|(known, _)| *known == name);
                of.map(|(_, value)| (*value).to_owned())
            },
        };
        let data = home.join(".local").join("share");
        assert_eq!(places(false, &[]).profile(), data.join("althar"));
        std::fs::create_dir_all(data.join("charrette")).unwrap();
        assert_eq!(places(false, &[]).profile(), data.join("charrette"));
        std::fs::create_dir_all(data.join("althar")).unwrap();
        assert_eq!(
            places(false, &[("ALTHAR_PROFILE", "")]).profile(),
            data.join("althar")
        );
        assert_eq!(
            places(false, &[("XDG_DATA_HOME", "/d")]).profile(),
            Path::new("/d").join("althar")
        );
        assert_eq!(
            places(true, &[("ALTHAR_PROFILE", "/p")]).profile(),
            Path::new("/p")
        );
        let library = home.join("Library").join("Application Support");
        assert_eq!(places(true, &[]).profile(), library.join("Althar"));

        let (profile, folder) = (data.join("althar"), home.join("Tasks"));
        let worktrees = |said| places(false, said).worktrees(&profile);
        assert_eq!(worktrees(&[]), home.join("Althar"));
        let kept = serde_json::json!({ "taskFolders": folder });
        std::fs::write(profile.join("desktop.json"), kept.to_string()).unwrap();
        // Chosen, and not there now, as on a drive not connected.
        assert_eq!(worktrees(&[]), home.join("Althar"));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join(TASK_FOLDERS_MARK), "").unwrap();
        assert_eq!(worktrees(&[]), folder);
        assert_eq!(worktrees(&[("ALTHAR_WORKTREES", "/w")]), Path::new("/w"));
    }
}
