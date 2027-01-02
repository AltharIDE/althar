//! What a repository's package.json files say: its package manager, its workspaces, and the scripts worth running by hand,
//! each with the command that runs it (packages/runtime/src/kit/machine/runCommand.ts, as far as `reach` needs it).

use crate::js::{self, pattern::patterns};
use crate::json::{Json, Object};
use crate::paths::Paths;
use crate::system::Disk;

patterns! {
    /// A workspaces pattern for the folders in one, `apps/*` or `apps/**`, and that folder.
    WILD = new(r"^(.*?)/\*\*?$");
}

/// The package managers, by the lockfile that names each.
const MANAGERS: [(&str, &str, &str); 5] = [
    ("bun.lock", "bun", "bun install --frozen-lockfile"),
    ("bun.lockb", "bun", "bun install --frozen-lockfile"),
    ("pnpm-lock.yaml", "pnpm", "pnpm install --frozen-lockfile"),
    ("yarn.lock", "yarn", "yarn install --frozen-lockfile"),
    ("package-lock.json", "npm", "npm ci"),
];

/// The lockfile whose install starts over whatever is installed, as `npm ci` does.
const STARTS_OVER: &str = "package-lock.json";

/// Where the install a repository's lockfile names keeps its packages, each from the repository's root, with `/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// The lockfile: `bun.lock`, or `web/pnpm-lock.yaml` in a folder of a larger repository.
    pub lockfile: String,
    /// The `node_modules` beside it, then each of its workspaces'.
    pub folders: Vec<String>,
}

/// Scripts only an install, a publish or a version bump runs: never something to run by hand.
const LIFECYCLE: [&str; 11] = [
    "preinstall",
    "install",
    "postinstall",
    "prepare",
    "prepublish",
    "prepublishOnly",
    "prepack",
    "postpack",
    "preversion",
    "version",
    "postversion",
];

/// A repository on the disk: the folder a project works in, and its root, where that is above it.
#[derive(Clone, Copy)]
pub(super) struct Repository<'a> {
    pub folder: &'a str,
    pub root: &'a str,
    pub paths: &'a Paths,
    pub disk: &'a dyn Disk,
}

/// A script a package.json says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    /// The package it is in, by its name, else by its folder: `althar`, `@althar/ui`.
    pub package: String,
    /// Its name there: `dev`.
    pub name: String,
    /// What the script itself says.
    pub body: String,
    /// What runs it from the repository's root: `bun run dev`, `bun --filter @althar/ui storybook`.
    pub command: String,
}

/// The workspaces a package.json names: npm's, Yarn's and Bun's list, or Yarn's `{ packages }`.
fn patterns_of(manifest: &Object) -> &[Json] {
    let named = manifest.get("workspaces");
    named
        .and_then(Json::array)
        .or_else(|| named?.field("packages")?.array())
        .unwrap_or(&[])
}

impl Repository<'_> {
    /// Whether a file is in the folder or at the root.
    pub fn has(&self, file: &str) -> bool {
        [self.folder, self.root]
            .iter()
            .any(|at| self.disk.exists(&self.paths.join(&[at, file])))
    }

    /// The package manager its lockfile names, or none.
    pub fn manager(&self) -> Option<&'static str> {
        Some(self.managed()?.0)
    }

    /// The package manager its lockfile names, and what installs its packages without changing it.
    fn managed(&self) -> Option<(&'static str, &'static str)> {
        let found = MANAGERS.iter().find(|(lockfile, ..)| self.has(lockfile));
        found.map(|(_, name, install)| (*name, *install))
    }

    /// What installs its packages, where its package.json has any: its own, or its workspaces' at the root of a monorepo,
    /// which pnpm names in a file of its own (`installFor`).
    pub fn install(&self) -> Option<&'static str> {
        let manifest = self.manifest_in(self.folder)?;
        let own = ["dependencies", "devDependencies", "optionalDependencies"]
            .into_iter()
            .filter_map(|field| manifest.get(field)?.object())
            .any(|named| !named.keys().is_empty());
        let pnpm = || {
            let at = self.paths.join(&[self.folder, "pnpm-workspace.yaml"]);
            self.disk.exists(&at)
        };
        (own || !patterns_of(&manifest).is_empty() || pnpm()).then(|| {
            self.managed()
                .map_or("npm install --no-package-lock", |(_, install)| install)
        })
    }

    /// Where the install its lockfile names keeps its packages, for a task's worktree to start from the person's checkout's:
    /// the `node_modules` beside the lockfile, and beside each workspace its package.json names. pnpm's workspaces, which a
    /// file of its own names, hold only links into the root's, which its install makes again at once. Only those inside the
    /// repository: a workspace named outside it, as `../other` can be, is left out. None where there is no lockfile, or its
    /// install starts over whatever is installed.
    pub fn installed(&self) -> Option<Installed> {
        let (lockfile, ..) = MANAGERS.iter().find(|(lockfile, ..)| self.has(lockfile))?;
        if *lockfile == STARTS_OVER {
            return None;
        }
        let own = self.paths.join(&[self.folder, lockfile]);
        let home = Repository {
            folder: if self.disk.exists(&own) {
                self.folder
            } else {
                self.root
            },
            ..*self
        };
        let manifest = home.manifest_in(home.folder);
        let named = manifest.as_ref().map_or(&[][..], patterns_of);
        let workspaces = named
            .iter()
            .filter_map(Json::text)
            .flat_map(|pattern| home.workspace_folders(pattern));
        let from_root = |path: &str| {
            let path = self.paths.relative(self.root, path);
            let inside = !self.paths.is_absolute(&path);
            let path = path.replace(self.paths.separator(), "/");
            (inside && !path.split('/').any(|part| part == "..")).then_some(path)
        };
        let lockfile = from_root(&self.paths.join(&[home.folder, lockfile]))?;
        let folders = js::once(std::iter::once(home.folder.to_owned()).chain(workspaces));
        let folders = folders
            .iter()
            .filter_map(|folder| from_root(&self.paths.join(&[folder, "node_modules"])));
        Some(Installed {
            lockfile,
            folders: folders.collect(),
        })
    }

    /// The package.json in a folder; none where it has none, or one that doesn't read.
    pub fn manifest_in(&self, folder: &str) -> Option<Object> {
        let text = self
            .disk
            .read(&self.paths.join(&[folder, "package.json"]))?;
        match serde_json::from_str(&text).ok()? {
            Json::Object(manifest) => Some(manifest),
            _ => None,
        }
    }

    /// The folders a workspaces pattern names: for `apps/*`, each folder in apps with a package.json; for `apps/web`, that
    /// one.
    fn workspace_folders(&self, pattern: &str) -> Vec<String> {
        if pattern.starts_with('!') {
            return Vec::new();
        }
        let is_package = |folder: &str| {
            let manifest = self.paths.join(&[folder, "package.json"]);
            self.disk.exists(&manifest)
        };
        let Some([_, wild]) = WILD.exec::<2>(pattern.trim_end_matches('/')) else {
            let folder = self.paths.join(&[self.folder, pattern]);
            // The TypeScript looks for its package.json by the pattern as it is written.
            let there = self
                .disk
                .exists(&self.paths.join(&[self.folder, pattern, "package.json"]));
            return if there { vec![folder] } else { Vec::new() };
        };
        let parent = self.paths.join(&[self.folder, wild.unwrap_or("")]);
        let mut folders: Vec<String> = self
            .disk
            .folders(&parent)
            .iter()
            .map(|name| self.paths.join(&[&parent, name]))
            .filter(|child| is_package(child))
            .collect();
        // As JavaScript sorts text, by its UTF-16 units.
        folders.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        folders
    }

    /// Each workspace's folder and package.json, where it has one that reads.
    fn workspaces(&self, manifest: &Object) -> Vec<(String, Object)> {
        let folders = patterns_of(manifest)
            .iter()
            .filter_map(Json::text)
            .flat_map(|pattern| self.workspace_folders(pattern));
        js::once(folders)
            .into_iter()
            .filter_map(|folder| {
                let inner = self.manifest_in(&folder)?;
                Some((folder, inner))
            })
            .collect()
    }

    /// Every package its package.json and its workspaces' depend on.
    pub fn packages(&self) -> Vec<String> {
        let Some(manifest) = self.manifest_in(self.folder) else {
            return Vec::new();
        };
        let workspaces = self.workspaces(&manifest);
        let manifests = std::iter::once(&manifest).chain(workspaces.iter().map(|(_, inner)| inner));
        let named = manifests.flat_map(|manifest| {
            ["dependencies", "devDependencies", "optionalDependencies"]
                .into_iter()
                .filter_map(|field| manifest.get(field)?.object())
                .flat_map(Object::keys)
                .map(str::to_owned)
        });
        js::once(named)
    }

    /// The scripts of its package.json, then of each of its workspaces.
    pub fn scripts(&self) -> Vec<Script> {
        let Some(manifest) = self.manifest_in(self.folder) else {
            return Vec::new();
        };
        let manager = self.manager().unwrap_or("npm");
        let own = manifest.get("name").and_then(Json::text);
        let own = own
            .unwrap_or_else(|| self.paths.basename(self.folder))
            .to_owned();
        let mut scripts: Vec<Script> = scripts_of(&manifest)
            .into_iter()
            .map(|(name, body)| Script {
                package: own.clone(),
                name: name.to_owned(),
                body: body.to_owned(),
                command: format!("{manager} run {name}"),
            })
            .collect();
        for (folder, inner) in self.workspaces(&manifest) {
            // With `/`, as a package manager's filter and the person write it, on Windows too.
            let path = self.paths.relative(self.folder, &folder);
            let path = path.replace(self.paths.separator(), "/");
            let named = inner.get("name").and_then(Json::text);
            // A workspace with no name is named by its folder, which Yarn can't run it by.
            if named.is_none() && manager == "yarn" {
                continue;
            }
            let workspace = named.map_or_else(|| format!("./{path}"), str::to_owned);
            for (name, body) in scripts_of(&inner) {
                scripts.push(Script {
                    package: named.unwrap_or(&path).to_owned(),
                    name: name.to_owned(),
                    body: body.to_owned(),
                    command: in_workspace(manager, &workspace, name),
                });
            }
        }
        scripts
    }
}

/// How a workspace's script runs from the repository's root, by the package manager's own words for it.
fn in_workspace(manager: &str, workspace: &str, script: &str) -> String {
    match manager {
        "bun" | "pnpm" => format!("{manager} --filter {workspace} {script}"),
        "yarn" => format!("yarn workspace {workspace} {script}"),
        _ => format!("npm run {script} --workspace {workspace}"),
    }
}

/// A package.json's scripts worth running by hand, as name and body.
fn scripts_of(manifest: &Object) -> Vec<(&str, &str)> {
    let scripts = manifest.get("scripts").and_then(Json::object);
    scripts.map_or_else(Vec::new, |scripts| {
        scripts
            .entries()
            .into_iter()
            .filter(|(name, _)| !LIFECYCLE.contains(name))
            .filter_map(|(name, body)| Some((name, body.text()?)))
            .collect()
    })
}
