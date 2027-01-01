//! What Run safely can't install (packages/runtime/src/workspace/launches/lockOutside.ts): a lockfile's entries that come from a
//! git host or a tarball rather than a registry. Installed with install scripts off from the registries its base branch
//! names, those are left out, or fail the install: the thread names each that isn't there, so the person knows what Trust
//! fully would add.

use std::path::Path;

use althar_kit::js::patterns;
use serde_json::Value;

patterns! {
    GIT = new(r"^(git\+|git:|github:|gitlab:|bitbucket:|https?:\/\/(github\.com|gitlab\.com|bitbucket\.org|codeload\.github\.com)\/)");
    // A tarball a registry serves sits under its package's `/-/`; one elsewhere is from outside it.
    TARBALL = new(r"^https?:\/\/.+\.(tgz|tar\.gz)(#.*)?$");
    BUNS = by_lines(r#"^\s*"[^"]+":\s*\["((?:@[^"@/]+\/)?[^"@]+)@([^"]+)""#);
    BUN = new(r#"^\s*"[^"]+":\s*\["((?:@[^"@/]+\/)?[^"@]+)@([^"]+)""#);
    YARN = new(r#"^"?((?:@[^"@/]+\/)?[^"@,]+)@"#);
    RESOLVED = by_lines(r#"^\s+resolved:?\s+"?([^"\s]+)"?"#);
    IN_HEADER = new(r#"@((?:git\+|github:)[^",\s]*[^",\s:])"#);
    PNPM = new(r"^\s{2}'?\/?((?:@[^@/']+\/)?[^@/'(:]+)@");
    PNPM_TARBALL = new(r"tarball:\s*'?([^,'}\s]+)");
    PNPM_REPO = new(r"repo:\s*'?([^,'}\s]+)");
}

/// One of a lockfile's entries from outside a registry: the package, and where it says it comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideEntry {
    pub name: String,
    pub from: String,
}

/// Whether a resolution names a git host or a tarball off a registry.
pub fn outside_registry(from: &str) -> bool {
    GIT.test(from) || (TARBALL.test(from) && !from.contains("/-/"))
}

fn entry(name: &str, from: &str) -> Option<OutsideEntry> {
    outside_registry(from).then(|| OutsideEntry {
        name: name.to_owned(),
        from: from.to_owned(),
    })
}

/// package-lock.json: each package's `resolved`.
fn from_npm(text: &str) -> Vec<OutsideEntry> {
    let lock: Value = serde_json::from_str(text).unwrap_or_default();
    let packages = lock.get("packages").and_then(Value::as_object);
    let all = packages.into_iter().flatten().filter_map(|(key, package)| {
        let said = |name: &str| package.get(name).and_then(Value::as_str);
        let own = || {
            key.rsplit_once("node_modules/")
                .map_or(&**key, |(_, name)| name)
        };
        let resolved = said("resolved").filter(|_| !key.is_empty())?;
        entry(said("name").unwrap_or_else(own), resolved)
    });
    all.collect()
}

/// bun.lock: `"name": ["name@where", …]`.
fn from_bun(text: &str) -> Vec<OutsideEntry> {
    let all = BUNS.all(text).into_iter().filter_map(|line| {
        let [_, name, from] = BUN.exec::<3>(line)?;
        entry(name?, from?)
    });
    all.collect()
}

/// A lockfile's blocks, each from a line that `starts` one to the next that does.
fn blocks(text: &str, starts: impl Fn(&str) -> bool) -> Vec<String> {
    let mut blocks: Vec<String> = Vec::new();
    for line in text.split('\n') {
        match blocks.last_mut() {
            Some(block) if !starts(line) => {
                block.push('\n');
                block.push_str(line);
            }
            _ => blocks.push(line.to_owned()),
        }
    }
    blocks
}

fn is_word(line: &str) -> bool {
    line.starts_with(|first: char| !first.is_whitespace())
}

/// yarn.lock: an entry's header names it, its `resolved` line where it comes from.
fn from_yarn(text: &str) -> Vec<OutsideEntry> {
    let all = blocks(text, is_word).into_iter().filter_map(|block| {
        let header = block.split('\n').next().unwrap_or_default();
        let [_, name] = YARN.exec::<2>(header)?;
        // Where no resolved line says it, the header's own source: a git URL keeps its scheme's colon, the header's last colon
        // goes.
        let said = RESOLVED.exec::<2>(&block).and_then(|[_, from]| from);
        let from = said.or_else(|| IN_HEADER.exec::<2>(header).and_then(|[_, from]| from));
        entry(name?, from?)
    });
    all.collect()
}

/// pnpm-lock.yaml: a package's resolution, a tarball or a git repository.
fn from_pnpm(text: &str) -> Vec<OutsideEntry> {
    let starts = |line: &str| line.strip_prefix("  ").is_some_and(is_word);
    let all = blocks(text, starts).into_iter().filter_map(|block| {
        let [_, name] = PNPM.exec::<2>(&block)?;
        let tarball = PNPM_TARBALL.exec::<2>(&block).and_then(|[_, from]| from);
        let repo = || PNPM_REPO.exec::<2>(&block).and_then(|[_, from]| from);
        let from = tarball.map(str::to_owned);
        let from = from.or_else(|| repo().map(|repo| format!("git+{repo}")));
        entry(name?, &from?)
    });
    all.collect()
}

/// A lockfile's entries from outside a registry, by its file's name, each package once; none for one it doesn't know.
pub fn outside_entries(lockfile: &str, text: &str) -> Vec<OutsideEntry> {
    let all = match lockfile {
        "package-lock.json" => from_npm(text),
        "bun.lock" => from_bun(text),
        "yarn.lock" => from_yarn(text),
        "pnpm-lock.yaml" => from_pnpm(text),
        _ => Vec::new(),
    };
    let mut each: Vec<OutsideEntry> = Vec::new();
    for one in all {
        match each.iter_mut().find(|had| had.name == one.name) {
            Some(had) => *had = one,
            None => each.push(one),
        }
    }
    each
}

/// Whether a package is in the copy's node_modules: at its own name, or among pnpm's.
fn is_installed(copy: &Path, name: &str) -> bool {
    let modules = copy.join("node_modules");
    if modules.join(name).join("package.json").exists() {
        return true;
    }
    let prefix = format!("{}@", name.replacen('/', "+", 1));
    let store = std::fs::read_dir(modules.join(".pnpm"));
    (store.into_iter().flatten().flatten())
        .any(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
}

/// Of the copy's lockfile's entries from outside a registry, those Run safely didn't install. It waits on the disk.
pub fn not_installed(copy: &Path, lockfile: &str) -> Vec<OutsideEntry> {
    let text = std::fs::read_to_string(copy.join(lockfile)).unwrap_or_default();
    let mut all = outside_entries(lockfile, &text);
    all.retain(|one| !is_installed(copy, &one.name));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(lockfile: &str, text: &str) -> Vec<String> {
        let all = outside_entries(lockfile, text).into_iter();
        all.map(|one| one.name).collect()
    }

    #[test]
    fn a_git_host_or_a_tarball_is_known_from_what_a_registry_serves() {
        for from in [
            "git+ssh://git@github.com/acme/left-pad.git#abc",
            "github:acme/left-pad#abc",
            "https://codeload.github.com/acme/left-pad/tar.gz/abc",
            "https://files.example.com/left-pad-1.0.0.tgz",
        ] {
            assert!(outside_registry(from), "{from}");
        }
        for from in [
            "https://registry.npmjs.org/left-pad/-/left-pad-1.3.0.tgz",
            "https://npm.acme.internal/left-pad/-/left-pad-1.3.0.tgz",
        ] {
            assert!(!outside_registry(from), "{from}");
        }
    }

    #[test]
    fn they_are_read_from_each_lockfile() {
        let npm = serde_json::json!({ "lockfileVersion": 3, "packages": {
            "": { "name": "meridian" },
            "node_modules/@acme/ui": { "resolved": "https://files.example.com/ui-1.0.0.tgz" },
            "node_modules/left-pad": { "resolved": "git+ssh://git@github.com/acme/left-pad.git#abc" },
            "node_modules/react": { "resolved": "https://registry.npmjs.org/react/-/react-19.0.0.tgz" },
            "node_modules/odd": null,
        } });
        assert_eq!(
            names("package-lock.json", &npm.to_string()),
            ["@acme/ui", "left-pad"]
        );
        let bun = r#"{
  "packages": {
    "left-pad": ["left-pad@github:acme/left-pad#abc", {}, "acme-left-pad-abc"],
    "@acme/ui": ["@acme/ui@https://files.example.com/ui-1.0.0.tgz", {}],
    "react": ["react@19.0.0", "", {}, "sha512-x"],
  }
}"#;
        let entry = |name: &str, from: &str| OutsideEntry {
            name: name.to_owned(),
            from: from.to_owned(),
        };
        assert_eq!(
            outside_entries("bun.lock", bun),
            [
                entry("left-pad", "github:acme/left-pad#abc"),
                entry("@acme/ui", "https://files.example.com/ui-1.0.0.tgz")
            ]
        );
        let yarn = r#""left-pad@git+https://github.com/acme/left-pad.git":
  version "1.0.0"
  resolved "git+https://github.com/acme/left-pad.git#abc"

"right-pad@git+https://github.com/acme/right-pad.git":
  version "1.0.0"

react@^19.0.0:
  version "19.0.0"
  resolved "https://registry.yarnpkg.com/react/-/react-19.0.0.tgz#sha""#;
        assert_eq!(
            outside_entries("yarn.lock", yarn),
            [
                entry("left-pad", "git+https://github.com/acme/left-pad.git#abc"),
                entry("right-pad", "git+https://github.com/acme/right-pad.git")
            ]
        );
        let pnpm = "packages:

  '@acme/ui@https://files.example.com/ui-1.0.0.tgz':
    resolution: {tarball: https://files.example.com/ui-1.0.0.tgz}

  left-pad@https://codeload.github.com/acme/left-pad/tar.gz/abc:
    resolution: {tarball: https://codeload.github.com/acme/left-pad/tar.gz/abc}

  right-pad@1.0.0:
    resolution: {commit: abc, repo: https://github.com/acme/right-pad.git, type: git}

  react@19.0.0:
    resolution: {integrity: sha512-x}";
        assert_eq!(
            names("pnpm-lock.yaml", pnpm),
            ["@acme/ui", "left-pad", "right-pad"]
        );
        assert!(names("Cargo.lock", "anything").is_empty());
        assert!(names("package-lock.json", "not a lockfile").is_empty());
    }

    #[test]
    fn those_not_installed_are_named() {
        let copy = tempfile::tempdir().unwrap();
        let lock = r#"{
    "left-pad": ["left-pad@github:acme/left-pad#abc", {}],
    "@acme/ui": ["@acme/ui@github:acme/ui#abc", {}],
    "right-pad": ["right-pad@github:acme/right-pad#abc", {}],
"#;
        std::fs::write(copy.path().join("bun.lock"), lock).unwrap();
        let modules = copy.path().join("node_modules");
        std::fs::create_dir_all(modules.join("left-pad")).unwrap();
        std::fs::write(modules.join("left-pad/package.json"), "{}").unwrap();
        std::fs::create_dir_all(modules.join(".pnpm/@acme+ui@1.0.0")).unwrap();
        let missing = not_installed(copy.path(), "bun.lock");
        let missing: Vec<&str> = missing.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(missing, ["right-pad"]);
        assert!(not_installed(copy.path(), "yarn.lock").is_empty());
    }
}
