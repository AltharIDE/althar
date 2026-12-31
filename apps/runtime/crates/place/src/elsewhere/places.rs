//! Where each other tool keeps its work on this computer, as its own code says (packages/runtime/src/workspace/elsewhere/
//! places.ts; docs/decisions/folders-and-runs.md, "Bringing in other tools' work"), read with the variables each honours.
//! Nothing here reads a file: it only says where to look.
//!
//! - Conductor: `~/conductor/workspaces/<repository>/<city>`, and `<repository>/.conductor/<city>` for repositories added
//!   before 0.25.
//! - Orca: `~/orca/workspaces[/<repository>]/<name>` (`settings.workspaceDir`, `repos[].worktreeBasePath` move it); its state
//!   in its app data's `profiles/<profile>/profile-state.db`.
//! - T3 Code: `$T3CODE_HOME` or `~/.t3`, worktrees in `worktrees/<repository>/…` (`userdata/settings.json`'s
//!   `worktreesDirectory` moves them).
//! - Paradev (Superset before it): `$SUPERSET_HOME_DIR`, `~/.paradev` or `~/.superset`, worktrees in
//!   `worktrees/<project>/<branch>`.
//! - Cursor: `~/.cursor/worktrees`.
//! - Codex: `$CODEX_HOME` or `~/.codex`, its sessions in `sessions/` and its worktrees in `worktrees/<id>/<repository>`.
//! - Claude Code: `$CLAUDE_CONFIG_DIR` or `~/.claude`, its sessions in `projects/<folder>/<session>.jsonl`, and `claude -w`'s
//!   worktrees in `<repository>/.claude/worktrees/<name>`.

use std::path::{Path, PathBuf};

use althar_agents::system::{System, Variables};
use althar_domain::OtherTool;
use althar_kit::files::real_path;
use althar_kit::js::trim;

/// Where the tools keep their work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    pub home: PathBuf,
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub t3: PathBuf,
    /// Paradev's homes, the newer first: Superset's name stays as a link to it, or alone on an older install.
    pub paradev: Vec<PathBuf>,
    /// Orca's app data folders, by system, the usual first.
    pub orca: Vec<PathBuf>,
    pub conductor: PathBuf,
    pub cursor: PathBuf,
}

/// The path as the file system has it; itself where it isn't there.
pub(super) fn real(path: &Path) -> PathBuf {
    real_path(path).unwrap_or_else(|_| path.to_owned())
}

impl Places {
    /// Where the tools keep their work for a person whose home is `home`, with the variables they read from `env`.
    pub fn of(home: &Path, env: &Variables, system: System) -> Self {
        let set = |name: &str| {
            let value = env.get(name).filter(|value| !trim(value).is_empty());
            value.map(PathBuf::from)
        };
        let app_data = match system {
            System::MacOs => home.join("Library").join("Application Support"),
            System::Windows => {
                set("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"))
            }
            System::Linux => set("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
        };
        let mut paradev: Vec<PathBuf> = set("SUPERSET_HOME_DIR").into_iter().collect();
        paradev.extend([home.join(".paradev"), home.join(".superset")]);
        Self {
            home: home.to_owned(),
            claude: set("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude")),
            codex: set("CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
            t3: set("T3CODE_HOME").unwrap_or_else(|| home.join(".t3")),
            paradev,
            orca: vec![app_data.join("orca"), app_data.join("Orca")],
            conductor: home.join("conductor"),
            cursor: home.join(".cursor"),
        }
    }

    /// Every folder as the file system has it, as git names worktrees: a home reached through a link (macOS's /var is
    /// /private/var) is the same home.
    pub(super) fn real(&self) -> Self {
        let all = |paths: &[PathBuf]| paths.iter().map(|path| real(path)).collect();
        Self {
            home: real(&self.home),
            claude: real(&self.claude),
            codex: real(&self.codex),
            t3: real(&self.t3),
            paradev: all(&self.paradev),
            orca: all(&self.orca),
            conductor: real(&self.conductor),
            cursor: real(&self.cursor),
        }
    }
}

/// A path with its separators as `/`: on Windows git says `D:/a` where a joined path says `D:\a`, and both are the same folder.
pub fn slashed(path: &str) -> String {
    path.replace('\\', "/")
}

/// Whether `path` is `root` or inside it, whichever separators either is written with.
pub fn within(path: &str, root: &str) -> bool {
    let (at, under) = (slashed(path), slashed(root));
    let under = under.as_str();
    at == under
        || at
            .strip_prefix(under)
            .is_some_and(|rest| under.ends_with('/') || rest.starts_with('/'))
}

fn is_within(path: &str, root: &Path) -> bool {
    within(path, &root.to_string_lossy())
}

/// The roots a tool keeps worktrees under, beyond its defaults: what its own settings say ([`super::stores`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roots {
    pub orca: Vec<String>,
    pub t3: Vec<String>,
    pub paradev: Vec<String>,
}

impl Roots {
    pub(super) fn real(&self) -> Self {
        let all = |paths: &[String]| {
            let real = |path: &String| real(Path::new(path)).to_string_lossy().into_owned();
            paths.iter().map(real).collect()
        };
        Self {
            orca: all(&self.orca),
            t3: all(&self.t3),
            paradev: all(&self.paradev),
        }
    }
}

/// A worktree, as which tool made it is read.
#[derive(Clone, Copy, Debug)]
pub struct Made<'a> {
    pub path: &'a str,
    pub repository: &'a Path,
    /// The git folder of the worktree's own has Codex's mark (`codex-thread.json`).
    pub codex_marked: bool,
}

/// Which tool made a worktree, by where it is, where no tool's own records name it. One no tool claims is the person's own,
/// made by hand or by a tool Althar doesn't know.
pub fn made_by(made: Made<'_>, places: &Places, roots: &Roots) -> OtherTool {
    let Made {
        path, repository, ..
    } = made;
    let inside = |root: PathBuf| is_within(path, &root);
    let among = |roots: &[String]| roots.iter().any(|root| within(path, root));
    let of_paradev = |home: &PathBuf| inside(home.join("worktrees"));
    if inside(places.conductor.join("workspaces")) || inside(repository.join(".conductor")) {
        OtherTool::Conductor
    } else if inside(places.home.join("orca").join("workspaces")) || among(&roots.orca) {
        OtherTool::Orca
    } else if inside(places.t3.join("worktrees")) || among(&roots.t3) {
        OtherTool::TThreeCode
    } else if places.paradev.iter().any(of_paradev) || among(&roots.paradev) {
        OtherTool::Paradev
    } else if inside(places.cursor.join("worktrees")) {
        OtherTool::Cursor
    } else if made.codex_marked || inside(places.codex.join("worktrees")) {
        OtherTool::Codex
    } else if inside(repository.join(".claude").join("worktrees")) {
        OtherTool::ClaudeCode
    } else {
        OtherTool::Hand
    }
}

/// What each tool is called, as the person knows it.
pub fn tool_name(tool: OtherTool) -> &'static str {
    match tool {
        OtherTool::Conductor => "Conductor",
        OtherTool::Orca => "Orca",
        OtherTool::TThreeCode => "T3 Code",
        OtherTool::Paradev => "Paradev",
        OtherTool::Cursor => "Cursor",
        OtherTool::Codex => "Codex",
        OtherTool::ClaudeCode => "Claude Code",
        OtherTool::Hand => "By hand",
    }
}
