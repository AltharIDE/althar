//! The tools a project's files say it needs, with why (packages/runtime/src/workspace/launches/toolNeeds.ts), as a repository is
//! read: its package manager as `package.json`'s `packageManager` or its lockfile names it, and Node for any but Bun; Node's version
//! as `.nvmrc`, `.node-version` or `engines.node` pin it, Bun's as `.bun-version` does; uv where `uv.lock` or `pyproject.toml` say
//! so, else Python; cargo, Go and Bundler by their files. For a worker, those it lacks: the ones it installs itself, without root,
//! before a task's setup, and the rest for its lead.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use althar_kit::js::pattern::Pattern;
use althar_kit::js::trim;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_rt_workers::runs::said::{Readiness, Tool};
use althar_wire::generated::ToolNeed;
use rusqlite::Connection;
use serde_json::Value;

/// The tools a worker installs itself.
const INSTALLED_BY_WORKER: [&str; 4] = ["bun", "node", "pnpm", "uv"];
/// The longest of a project's files read whole: of a longer one, a lockfile's, whether it is there is what counts.
const MOST_READ: u64 = 262_144;

/// A tool a project's files name, and the file that says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    pub name: String,
    pub why: String,
    pub version: Option<String>,
}

/// A version as a project pins it: `v24.11.0` 24.11.0, `lts/*` lts, `^22.18.0 || >=24` 22; none where it pins none.
pub fn pinned_version(text: Option<&str>) -> Option<String> {
    static LTS: LazyLock<Pattern> = LazyLock::new(|| Pattern::any_case(r"^lts(\/|$)"));
    static EXACT: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"^v?(\d+(?:\.\d+){0,2})$"));
    static FIRST: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"(\d+)"));
    let value = trim(text?);
    if LTS.test(value) {
        return Some("lts".to_owned());
    }
    let found = EXACT.exec::<2>(value).or_else(|| FIRST.exec(value))?;
    found[1].map(str::to_owned)
}

/// The package manager `packageManager` names, with its version as written.
fn declared(named: &str) -> Option<(&str, &str)> {
    static NAMED: LazyLock<Pattern> =
        LazyLock::new(|| Pattern::new(r"^(bun|pnpm|yarn|npm)@([^+\s]+)"));
    match NAMED.exec::<3>(named)? {
        [_, Some(name), Some(version)] => Some((name, version)),
        _ => None,
    }
}

/// What a project's own files say it needs, each once, with the file that says so; `read` gives a file's text, by its path from the
/// project's folder.
pub fn project_needs(read: impl Fn(&str) -> Option<String>) -> Vec<Need> {
    static UV: LazyLock<Pattern> = LazyLock::new(|| Pattern::by_lines(r"^\s*\[tool\.uv\b"));
    let mut needs: Vec<Need> = Vec::new();
    let mut add = |name: &str, why: &str, version: Option<String>| {
        if needs.iter().all(|need| need.name != name) {
            needs.push(Need {
                name: name.to_owned(),
                why: why.to_owned(),
                version,
            });
        }
    };
    let has = |path: &str| read(path).is_some();
    let package = read("package.json");
    let manifest: Value = (package.as_deref())
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default();
    let engine = |name: &str| manifest.get("engines")?.get(name)?.as_str();
    let named = manifest.get("packageManager").and_then(Value::as_str);
    let manager = match named.and_then(declared) {
        Some((name, version)) => Some((name, "package.json", pinned_version(Some(version)))),
        None => {
            let lockfiles = [
                ("bun", "bun.lock"),
                ("bun", "bun.lockb"),
                ("pnpm", "pnpm-lock.yaml"),
                ("yarn", "yarn.lock"),
            ];
            let locked = lockfiles.into_iter().find(|(_, file)| has(file));
            let npm = || {
                package.as_ref()?;
                let is_locked = has("package-lock.json");
                Some((
                    "npm",
                    if is_locked {
                        "package-lock.json"
                    } else {
                        "package.json"
                    },
                ))
            };
            locked.or_else(npm).map(|(name, why)| (name, why, None))
        }
    };
    if let Some((name, why, version)) = &manager {
        let pinned = || match *name {
            "bun" => pinned_version(read(".bun-version").as_deref()),
            name => pinned_version(engine(name)),
        };
        add(name, why, version.clone().or_else(pinned));
    }
    // Bun runs a project's scripts itself; every other manager runs on Node. A pinned Node counts either way.
    let (nvmrc, node_version) = (read(".nvmrc"), read(".node-version"));
    let why = match (&nvmrc, &node_version) {
        (Some(_), _) => ".nvmrc",
        (None, Some(_)) => ".node-version",
        (None, None) => "package.json",
    };
    let pinned = nvmrc.as_deref().or(node_version.as_deref());
    let runs_on_node = manager.is_some_and(|(name, ..)| name != "bun");
    if runs_on_node || pinned.is_some() {
        add(
            "node",
            why,
            pinned_version(pinned.or_else(|| engine("node"))),
        );
    }
    let pyproject = read("pyproject.toml");
    let python = pyproject.as_ref().map(|_| "pyproject.toml");
    if has("uv.lock") {
        add("uv", "uv.lock", None);
    } else if pyproject.as_deref().is_some_and(|text| UV.test(text)) {
        add("uv", "pyproject.toml", None);
    } else if let Some(why) =
        python.or_else(|| has("requirements.txt").then_some("requirements.txt"))
    {
        add("python3", why, None);
    }
    for (file, name) in [
        ("Cargo.toml", "cargo"),
        ("go.mod", "go"),
        ("Gemfile", "bundle"),
    ] {
        if has(file) {
            add(name, file, None);
        }
    }
    needs
}

/// A project's needs, from a checkout on this computer: its files at their top, or in its folder within. It reads the disk.
pub fn needs_in(folder: &Path) -> Vec<Need> {
    project_needs(|path| {
        let file = folder.join(path);
        let stat = std::fs::metadata(&file)
            .ok()
            .filter(std::fs::Metadata::is_file)?;
        if stat.len() > MOST_READ {
            return Some(String::new());
        }
        let bytes = std::fs::read(&file).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    })
}

/// Whether two pins of a tool can be one install: the same, one within the other (`24`, `24.11.0`), or either `lts`.
fn agree(one: &str, other: &str) -> bool {
    let within = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|rest| rest.starts_with('.'));
    one == other || one == "lts" || other == "lts" || within(one, other) || within(other, one)
}

/// What a task's repositories need together, each read in its folder, as its setup runs there: each tool once, at the closest pin any
/// of them gives. A run on a worker has one of each tool on its PATH, so two repositories pinning versions that can't be one install
/// are a conflict, said with both names and pins, and the run doesn't go there.
pub fn needs_across(read: &[(String, Vec<Need>)]) -> Result<Vec<Need>, String> {
    // Each with the repository that pins it.
    let mut all: Vec<(Need, &str)> = Vec::new();
    for (name, needs) in read {
        for need in needs {
            let Some(known) = all.iter_mut().find(|(one, _)| one.name == need.name) else {
                all.push((need.clone(), name));
                continue;
            };
            let Some(version) = &need.version else {
                continue;
            };
            if let Some(pinned) = &known.0.version
                && !agree(pinned, version)
            {
                let tool = match need.name.as_str() {
                    "bun" => "Bun",
                    "node" => "Node",
                    "python3" => "Python",
                    other => other,
                };
                return Err(format!(
                    "{} pins {tool} {pinned} ({}) and {name} pins {tool} {version} ({}): a worker runs a task with one of each. Run it on the workspace, or pin the same version in both.",
                    known.1, known.0.why, need.why
                ));
            }
            // The closer pin stands: 24.11.0 over 24, either over none.
            if (known.0.version.as_ref()).is_none_or(|pinned| version.len() > pinned.len()) {
                *known = (need.clone(), name);
            }
        }
    }
    Ok(all.into_iter().map(|(need, _)| need).collect())
}

/// What several folders' files need together, without a conflict's words: for the lists. It reads the disk.
pub fn needs_in_all(folders: &[PathBuf]) -> Vec<Need> {
    let read = folders
        .iter()
        .map(|folder| (folder.display().to_string(), needs_in(folder)));
    let read: Vec<(String, Vec<Need>)> = read.collect();
    needs_across(&read).unwrap_or_else(|_| {
        // Conflicting pins: each tool once, as the first folder that names it says; the run itself refuses with both.
        let mut all: Vec<Need> = Vec::new();
        for need in read.into_iter().flat_map(|(_, needs)| needs) {
            if all.iter().all(|one| one.name != need.name) {
                all.push(need);
            }
        }
        all
    })
}

/// Whether a version a worker has is the one asked: the same, or of the same major or minor.
fn meets(asked: Option<&str>, tool: &Tool) -> bool {
    asked.is_none_or(|asked| {
        let rest = tool.version.strip_prefix(asked);
        asked == "lts" || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    })
}

/// What a worker lacks of a project's needs, as its own check found its tools: npm comes with a Node it installs. None where it
/// hasn't checked, as nothing is known.
pub fn needs_on(needs: &[Need], readiness: Option<&Readiness>) -> Option<Vec<ToolNeed>> {
    let tools = &readiness?.tools;
    let has = |need: &&Need| {
        let mut tools = tools.iter();
        tools.any(|tool| tool.name == need.name && meets(need.version.as_deref(), tool))
    };
    let lacking: Vec<&Need> = needs.iter().filter(|need| !has(need)).collect();
    let installs_node = lacking.iter().any(|need| need.name == "node");
    let node = needs.iter().find(|need| need.name == "node");
    let of = lacking.into_iter().filter_map(|need| {
        let (name, version) = match need.name.as_str() {
            // npm comes with Node's own build: the worker's own Node, which runs Althar, has none.
            "npm" if installs_node => return None,
            "npm" => ("node", node.and_then(|node| node.version.clone())),
            name => (name, need.version.clone()),
        };
        Some(ToolNeed {
            installs: INSTALLED_BY_WORKER.contains(&name),
            name: name.to_owned(),
            version,
            why: need.why.clone(),
            extra: Default::default(),
        })
    });
    Some(of.collect())
}

/// What a run asks its worker to install before its setup: each it lacks that it installs itself, at the version asked.
pub fn tools_to_install(lacking: &[ToolNeed]) -> Vec<Tool> {
    let installs = lacking.iter().filter(|need| need.installs);
    let of = installs.map(|need| Tool {
        name: need.name.clone(),
        version: need.version.clone().unwrap_or_else(|| {
            let any = if need.name == "node" { "lts" } else { "latest" };
            any.to_owned()
        }),
    });
    of.collect()
}

/// Where each of a project's repositories runs its setup on this computer: its checkout, or its folder within.
pub fn checkouts(
    connection: &Connection,
    device_id: &str,
    project_id: &str,
) -> Result<Vec<PathBuf>, ReadError> {
    let found = rows(
        connection,
        "SELECT l.path, b.folder FROM repository_bindings b
      JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
      WHERE b.project_id = ?2 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid",
        [device_id, project_id],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
    )?;
    let of = found.into_iter().map(|(path, folder)| {
        let path = PathBuf::from(path);
        folder.map_or_else(|| path.clone(), |folder| path.join(folder))
    });
    Ok(of.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(files: &[(&str, &str)]) -> Vec<String> {
        let needs = project_needs(|path| {
            let mut files = files.iter();
            files
                .find(|(name, _)| *name == path)
                .map(|(_, text)| (*text).to_owned())
        });
        let said = |need: Need| {
            let version = need.version.map(|version| format!("@{version}"));
            format!(
                "{}{} ({})",
                need.name,
                version.unwrap_or_default(),
                need.why
            )
        };
        needs.into_iter().map(said).collect()
    }

    fn need(name: &str, why: &str, version: Option<&str>) -> Need {
        Need {
            name: name.to_owned(),
            why: why.to_owned(),
            version: version.map(str::to_owned),
        }
    }

    // As packages/runtime/tests/workspace/launches/toolNeeds.test.ts has them.
    #[test]
    fn a_projects_files_say_what_it_needs() {
        let bun = [
            (
                "package.json",
                r#"{"engines":{"node":"^24.11.0 || >=26.0.0"}}"#,
            ),
            ("bun.lock", ""),
            (".bun-version", "1.3.5\n"),
            (".node-version", "24"),
        ];
        assert_eq!(
            read(&bun),
            ["bun@1.3.5 (bun.lock)", "node@24 (.node-version)"]
        );
        let pnpm = [
            (
                "package.json",
                r#"{"packageManager":"pnpm@9.15.0+sha512.abc"}"#,
            ),
            ("pnpm-lock.yaml", ""),
        ];
        assert_eq!(
            read(&pnpm),
            ["pnpm@9.15.0 (package.json)", "node (package.json)"]
        );
        let yarn = [
            ("package.json", "{}"),
            ("yarn.lock", ""),
            (".nvmrc", "lts/*"),
        ];
        assert_eq!(read(&yarn), ["yarn (yarn.lock)", "node@lts (.nvmrc)"]);
        let npm = [("package.json", "{}"), ("package-lock.json", "")];
        assert_eq!(
            read(&npm),
            ["npm (package-lock.json)", "node (package.json)"]
        );
        assert_eq!(
            read(&[("package.json", "1")]),
            ["npm (package.json)", "node (package.json)"]
        );
        assert_eq!(
            read(&[("package.json", "{}"), ("bun.lockb", "")]),
            ["bun (bun.lockb)"]
        );
        let pinned = [
            ("package.json", r#"{"engines":{"node":">=22","pnpm":"10"}}"#),
            ("pnpm-lock.yaml", ""),
        ];
        assert_eq!(
            read(&pinned),
            ["pnpm@10 (pnpm-lock.yaml)", "node@22 (package.json)"]
        );
        let uv = [(
            "pyproject.toml",
            "[project]\nname = \"x\"\n\n[tool.uv]\ndev = []\n",
        )];
        assert_eq!(read(&uv), ["uv (pyproject.toml)"]);
        assert_eq!(
            read(&[("uv.lock", ""), ("pyproject.toml", "")]),
            ["uv (uv.lock)"]
        );
        assert_eq!(
            read(&[("pyproject.toml", "[project]\n")]),
            ["python3 (pyproject.toml)"]
        );
        assert_eq!(
            read(&[("requirements.txt", "")]),
            ["python3 (requirements.txt)"]
        );
        let others = [("Cargo.toml", ""), ("go.mod", ""), ("Gemfile", "")];
        assert_eq!(
            read(&others),
            ["cargo (Cargo.toml)", "go (go.mod)", "bundle (Gemfile)"]
        );
        assert!(read(&[]).is_empty());
        let versions = [
            ("v24.11.0", Some("24.11.0")),
            ("lts/iron", Some("lts")),
            (">=20.19 <22", Some("20")),
            ("  ", None),
        ];
        for (text, version) in versions {
            assert_eq!(pinned_version(Some(text)).as_deref(), version, "{text}");
        }
    }

    #[test]
    fn a_worker_installs_what_it_lacks_and_can_and_npm_comes_with_node() {
        let readiness = |tools: &[(&str, &str)]| Readiness {
            sandbox: None,
            tools: (tools.iter())
                .map(|(name, version)| Tool {
                    name: (*name).to_owned(),
                    version: (*version).to_owned(),
                })
                .collect(),
            models: Vec::new(),
            agents: Vec::new(),
        };
        let lacks = |needs: &[Need], tools: &[(&str, &str)]| {
            let lacking = needs_on(needs, Some(&readiness(tools))).unwrap();
            let installs = tools_to_install(&lacking).into_iter();
            let said = lacking
                .iter()
                .map(|need| (need.name.clone(), need.why.clone(), need.installs));
            (
                said.collect::<Vec<_>>(),
                installs
                    .map(|tool| format!("{}@{}", tool.name, tool.version))
                    .collect::<Vec<_>>(),
            )
        };
        let needs = [
            need("bun", "bun.lock", Some("1.3.5")),
            need("node", ".node-version", Some("24")),
            need("cargo", "Cargo.toml", None),
        ];
        let (said, installs) = lacks(&needs, &[("node", "24.11.1"), ("bun", "1.2.0")]);
        let one = |name: &str, why: &str, installs| (name.to_owned(), why.to_owned(), installs);
        assert_eq!(
            said,
            [
                one("bun", "bun.lock", true),
                one("cargo", "Cargo.toml", false)
            ]
        );
        assert_eq!(installs, ["bun@1.3.5"]);
        let npm = [
            need("npm", "package-lock.json", None),
            need("node", "package.json", None),
        ];
        let (said, installs) = lacks(&npm, &[("node", "24.11.1")]);
        assert_eq!(said, [one("node", "package-lock.json", true)]);
        assert_eq!(installs, ["node@lts"]);
        let npm = [
            need("npm", "package-lock.json", None),
            need("node", ".nvmrc", Some("22")),
        ];
        for tools in [&[("node", "24.11.1")][..], &[]] {
            let (said, installs) = lacks(&npm, tools);
            assert_eq!(said, [one("node", ".nvmrc", true)]);
            assert_eq!(installs, ["node@22"]);
        }
        assert!(needs_on(&needs, None).is_none());
    }

    #[test]
    fn repositories_are_worked_on_with_one_of_each_tool_or_not_at_all() {
        let of = |name: &str, needs: &[Need]| (name.to_owned(), needs.to_vec());
        let api = of("api", &[need("node", ".nvmrc", Some("24"))]);
        let web = of(
            "web",
            &[
                need("node", "package.json", Some("24.11.0")),
                need("bun", "bun.lock", None),
            ],
        );
        let all = needs_across(&[api, web.clone()]).unwrap();
        assert_eq!(all, web.1);
        let old = of("old", &[need("bun", ".bun-version", Some("1.2.0"))]);
        let new = of("new", &[need("bun", "bun.lock", Some("1.3.5"))]);
        assert_eq!(
            needs_across(&[old, new]).unwrap_err(),
            "old pins Bun 1.2.0 (.bun-version) and new pins Bun 1.3.5 (bun.lock): a worker runs a task with one of each. Run it on the workspace, or pin the same version in both."
        );
    }
}
