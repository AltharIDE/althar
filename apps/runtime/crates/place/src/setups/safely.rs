//! A pull request's packages installed as Run safely does (`installSafely`, packages/runtime/src/workflow/reviews/reviews.ts):
//! from its lockfile, with install scripts off, in place of any registry settings it changed the base branch's own, so the
//! install reaches only the registries its base names, and runs nothing the pull request wrote.

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use althar_agents::processes::remove_fully;
use althar_git::Git;
use althar_kit::js::patterns;
use althar_rt_store::{ActError, ReadError};

use super::Setups;
use super::lines::Line;
use super::lock_outside::{OutsideEntry, not_installed};
use crate::projects::on_disk;

patterns! {
    // What a yarn's settings run: a release of yarn's own, and its plugins.
    RUN_BY_YARN = new(r#"^\s*(?:-\s+)?"?(?:yarnPath|yarn-path|path)"?:?\s+['"]?([^'"\s]+)"#);
}

/// Each package manager's lockfile, and its install from it with no install scripts. pnpm's leaves out what the repository has
/// it run as it resolves (`.pnpmfile.cjs`), which `--ignore-scripts` doesn't.
const SAFE_INSTALLS: [(&str, &str); 5] = [
    ("bun.lock", "bun install --frozen-lockfile --ignore-scripts"),
    (
        "bun.lockb",
        "bun install --frozen-lockfile --ignore-scripts",
    ),
    (
        "pnpm-lock.yaml",
        "pnpm install --frozen-lockfile --ignore-scripts --ignore-pnpmfile",
    ),
    (
        "yarn.lock",
        "yarn install --frozen-lockfile --ignore-scripts",
    ),
    (
        "package-lock.json",
        "npm ci --ignore-scripts --no-audit --no-fund",
    ),
];

/// Where a package manager is told which registries to reach.
const REGISTRY_FILES: [&str; 4] = [".npmrc", ".yarnrc", ".yarnrc.yml", "bunfig.toml"];

/// Where a repository keeps the yarn it runs, and that yarn's plugins: code its settings name, which an install runs.
const YARNS_OWN: [&str; 2] = [".yarn/releases", ".yarn/plugins"];

/// What a package manager's launcher would read from the copy, which could have it run something of the pull request's.
const LAUNCHED_WITH: [(&str, &str); 1] = [("COREPACK_ENV_FILE", "0")];

/// How long an install may take, and how many of its last lines are said.
const WITHIN: Duration = Duration::from_secs(10 * 60);
const SAID: usize = 12;

/// How an install went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    /// What ran; none where the copy has no lockfile Althar knows.
    pub command: Option<&'static str>,
    pub ok: bool,
    /// The end of what it printed.
    pub printed: String,
    /// What its lockfile takes from outside its registries, and isn't there.
    pub missing: Vec<OutsideEntry>,
}

/// Where a link leads, as its words say, for one that leads nowhere yet.
fn led(from: &Path, to: &Path) -> PathBuf {
    let mut whole = PathBuf::new();
    for part in from.join(to).components() {
        match part {
            Component::ParentDir => {
                whole.pop();
            }
            Component::CurDir => {}
            part => whole.push(part),
        }
    }
    whole
}

/// Takes away each link in the copy that leads out of it: what an install writes there would land on the person's own files.
fn unlink_outside(copy: &Path) -> std::io::Result<()> {
    let root = copy.canonicalize()?;
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder)? {
            let entry = entry?;
            let (kind, path) = (entry.file_type()?, entry.path());
            if kind.is_symlink() {
                let leads = path.canonicalize().or_else(|_| {
                    let to = std::fs::read_link(&path)?;
                    Ok::<_, std::io::Error>(led(&folder, &to))
                })?;
                if !leads.starts_with(&root) {
                    remove_fully(&path).map_err(|failed| std::io::Error::other(failed.reason))?;
                }
            } else if kind.is_dir() && path != root.join(".git") {
                folders.push(path);
            }
        }
    }
    Ok(())
}

/// What the settings put back have yarn run, by its path in the copy: none that leads out of it.
fn run_by_yarn(copy: &Path) -> Vec<String> {
    let settings = [".yarnrc", ".yarnrc.yml"];
    let texts = settings.map(|file| std::fs::read_to_string(copy.join(file)).unwrap_or_default());
    let named = texts.iter().flat_map(|text| text.lines());
    let named = named.filter_map(|line| RUN_BY_YARN.exec::<2>(line).and_then(|[_, path]| path));
    let within = |path: &&str| {
        let mut parts = Path::new(path).components();
        parts.all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
    };
    named.filter(within).map(str::to_owned).collect()
}

fn unreadable(error: impl std::fmt::Display) -> ActError {
    ActError::Read(ReadError::unreadable("the pull request's copy", error))
}

/// Puts back a path of the copy as its base has it: gone where the base has none.
async fn put_back(git: &Git, copy: &Path, base: &str, path: &str) -> Result<(), ActError> {
    let there = copy.join(path);
    let removed = on_disk(move || remove_fully(&there)).await?;
    removed.map_err(|failed| unreadable(failed.reason))?;
    let based = format!("{base}:{path}");
    if !git.outcome(copy, ["cat-file", "-e", &based]).await.is_ok() {
        return Ok(());
    }
    let (source, named) = (format!("--source={base}"), format!(":(top,literal){path}"));
    let restores = ["restore", &source, "--worktree", "--", &named];
    let restored = git.git(copy, restores).await;
    restored
        .map(drop)
        .map_err(|failed| ActError::Read(failed.into()))
}

impl Setups {
    /// Installs the packages of a pull request's copy, a project's folder (`of`), whose change starts at `base`. Refused, with
    /// nothing installed, where what the base says of its registries can't be put back; none as Althar stops.
    pub async fn install_safely(
        &self,
        git: &Git,
        (project_id, copy): (&str, &Path),
        base: &str,
    ) -> Result<Option<Installed>, ActError> {
        let of = copy.to_owned();
        let unlinked = on_disk(move || unlink_outside(&of)).await?;
        unlinked.map_err(unreadable)?;
        for path in REGISTRY_FILES.into_iter().chain(YARNS_OWN) {
            put_back(git, copy, base, path).await?;
        }
        let of = copy.to_owned();
        let (named, found) = on_disk(move || {
            let has = |(lockfile, _): &(&str, &str)| of.join(lockfile).exists();
            (run_by_yarn(&of), SAFE_INSTALLS.into_iter().find(has))
        })
        .await?;
        for path in named {
            put_back(git, copy, base, &path).await?;
        }
        let Some((lockfile, install)) = found else {
            return Ok(Some(Installed {
                ok: true,
                ..Installed::default()
            }));
        };
        let line = Line {
            project_id,
            folder: copy,
            line: install,
            within: WITHIN,
            task_folder: None,
            env: &LAUNCHED_WITH,
        };
        let Some(ran) = self.0.run_line(line, &self.0.scope).await? else {
            return Ok(None);
        };
        let printed: Vec<&str> = ran.printed.split('\n').collect();
        let of = copy.to_owned();
        Ok(Some(Installed {
            command: Some(install),
            ok: ran.code == Some(0),
            printed: printed[printed.len().saturating_sub(SAID)..].join("\n"),
            missing: on_disk(move || not_installed(&of, lockfile)).await?,
        }))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn links_that_lead_out_of_the_copy_go_and_nothing_they_lead_to() {
        let made = tempfile::tempdir().unwrap();
        let (copy, theirs) = (made.path().join("copy"), made.path().join("theirs"));
        fs::create_dir_all(copy.join("packages/a")).unwrap();
        fs::create_dir(&theirs).unwrap();
        fs::write(theirs.join("kept"), "kept").unwrap();
        symlink(&theirs, copy.join("node_modules")).unwrap();
        symlink("../../../theirs/new", copy.join("packages/a/.npmrc")).unwrap();
        symlink("packages/a", copy.join("inside")).unwrap();
        symlink("dist/later", copy.join("packages/a/later")).unwrap();
        unlink_outside(&copy).unwrap();
        assert!(copy.join("node_modules").symlink_metadata().is_err());
        assert!(copy.join("packages/a/.npmrc").symlink_metadata().is_err());
        assert!(copy.join("inside").symlink_metadata().is_ok());
        assert!(copy.join("packages/a/later").symlink_metadata().is_ok());
        assert_eq!(fs::read_to_string(theirs.join("kept")).unwrap(), "kept");
    }

    #[test]
    fn what_yarn_runs_is_read_from_its_settings() {
        let copy = tempfile::tempdir().unwrap();
        let modern = "plugins:\n  - path: tools/plugin.cjs\n    spec: \"./x\"\n\nyarnPath: tools/yarn.cjs\nother: 1\n";
        fs::write(copy.path().join(".yarnrc.yml"), modern).unwrap();
        fs::write(copy.path().join(".yarnrc"), "yarn-path \"../out.js\"\n").unwrap();
        assert_eq!(
            run_by_yarn(copy.path()),
            ["tools/plugin.cjs", "tools/yarn.cjs"]
        );
    }
}
