//! The program each adapter that ships with Althar drives: where it is, why it can't run, and whether a copy of the
//! person's own will do instead.
//!
//! An adapter starts the agent's own program from a package for this platform and processor, an optional dependency of the
//! agent's SDK. A package manager can leave that package out, and Node then finds any other copy of it further up, of
//! another version, which the newer SDK can't drive. So before each start the program is looked for as its SDK would find
//! it, and checked against the SDK's own version: two small files read, no process and no network, afresh each time.

use std::path::{Path, PathBuf};

use super::packages::{manifest, package_from, real, said};
use crate::json;
use crate::system::{Computer, System};

const CLAUDE_ADAPTER: &str = "@agentclientprotocol/claude-agent-acp";
const CLAUDE_SDK: &str = "@anthropic-ai/claude-agent-sdk";
const CODEX_ADAPTER: &str = "@agentclientprotocol/codex-acp";

/// The package of the adapter that ships with Althar for an agent that doesn't speak ACP itself.
pub(crate) fn adapter_of(agent_id: &str) -> Option<&'static str> {
    match agent_id {
        "claude-code" => Some(CLAUDE_ADAPTER),
        "codex" => Some(CODEX_ADAPTER),
        _ => None,
    }
}
const CODEX: &str = "@openai/codex";

/// A program an adapter brings.
struct Brought {
    /// The agent's name, as the person reads it.
    name: &'static str,
    /// The adapter, by its package.
    adapter: &'static str,
    /// The package the adapter depends on that brings the program, and names the version it needs.
    sdk: &'static str,
    /// The packages for this platform it looks in, in order.
    platforms: Vec<String>,
    /// The program, from its platform package's folder.
    program: PathBuf,
}

/// Claude Code's, as claude-agent-acp finds it: on Linux the build for its C library first, then the other.
fn claude(computer: &Computer) -> Brought {
    let base = format!("{CLAUDE_SDK}-{}-{}", computer.system.name(), computer.arch);
    let musl = format!("{base}-musl");
    let windows = computer.system == System::Windows;
    Brought {
        name: "Claude Code",
        adapter: CLAUDE_ADAPTER,
        sdk: CLAUDE_SDK,
        platforms: match (computer.system, computer.musl) {
            (System::Linux, true) => vec![musl, base],
            (System::Linux, false) => vec![base, musl],
            _ => vec![base],
        },
        program: PathBuf::from(if windows { "claude.exe" } else { "claude" }),
    }
}

/// Codex's, as codex-acp finds it: none on a platform Codex has no build for.
fn codex(computer: &Computer) -> Option<Brought> {
    // Its Rust target, as `@openai/codex`'s `bin/codex.js` names them.
    let target = match (computer.system, computer.arch.as_str()) {
        (System::MacOs, "arm64") => "aarch64-apple-darwin",
        (System::MacOs, "x64") => "x86_64-apple-darwin",
        (System::Linux, "arm64") => "aarch64-unknown-linux-musl",
        (System::Linux, "x64") => "x86_64-unknown-linux-musl",
        (System::Windows, "arm64") => "aarch64-pc-windows-msvc",
        (System::Windows, "x64") => "x86_64-pc-windows-msvc",
        _ => return None,
    };
    let windows = computer.system == System::Windows;
    let file = if windows { "codex.exe" } else { "codex" };
    Some(Brought {
        name: "Codex",
        adapter: CODEX_ADAPTER,
        sdk: CODEX,
        platforms: vec![format!(
            "{CODEX}-{}-{}",
            computer.system.name(),
            computer.arch
        )],
        program: ["vendor", target, "bin", file].iter().collect(),
    })
}

/// A release's own number, past a platform's suffix: Codex's `0.171.0-darwin-arm64` is 0.171.0.
fn release_of(version: &str) -> String {
    match parts_of(version) {
        Some([major, minor, patch]) => format!("{major}.{minor}.{patch}"),
        None => version.to_owned(),
    }
}

/// A release's parts as numbers: `2.1.331` is 2, 1 and 331; none where it isn't one.
fn parts_of(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.splitn(3, '.').map(|part| {
        let digits = part
            .find(|c: char| !c.is_ascii_digit())
            .map_or(part, |end| part.get(..end).unwrap_or_default());
        (digits, digits.len() == part.len())
    });
    let mut whole = || {
        let (digits, whole) = parts.next()?;
        whole.then(|| digits.parse().ok()).flatten()
    };
    let (major, minor) = (whole()?, whole()?);
    let (patch, _) = parts.next()?;
    Some([major, minor, patch.parse().ok()?])
}

impl Brought {
    /// The SDK's folder, as the adapter finds it from Althar's own packages.
    fn sdk_from(&self, from: &Path) -> Option<PathBuf> {
        package_from(&package_from(from, self.adapter)?, self.sdk)
    }

    /// Why it can't run beside its adapter, in a sentence that says what failed: nothing where it can, or where the
    /// adapter or its SDK isn't there, which the adapter says in its own words as it starts.
    fn problem(&self, from: &Path) -> Option<String> {
        let sdk = self.sdk_from(from)?;
        let sdk_manifest = manifest(&sdk)?;
        let needs = release_of(said(&sdk_manifest, "version")?);
        for platform in &self.platforms {
            let Some(folder) = package_from(&sdk, platform) else {
                continue;
            };
            if !folder.join(&self.program).exists() {
                continue;
            }
            let there = manifest(&folder);
            let has = there.as_ref().and_then(|there| said(there, "version"));
            return match has.map(release_of) {
                Some(has) if has != needs => Some(format!(
                    "{}'s own program is version {has}, and its adapter needs {needs}.",
                    self.name
                )),
                _ => None,
            };
        }
        Some(format!(
            "{}'s own program for this computer ({} {needs}) is missing.",
            self.name,
            self.platforms
                .first()
                .map(String::as_str)
                .unwrap_or_default()
        ))
    }

    /// Where it is, whether or not the file is there: none where no package for this platform is.
    fn path(&self, from: &Path) -> Option<PathBuf> {
        let sdk = self.sdk_from(from)?;
        self.platforms
            .iter()
            .find_map(|platform| package_from(&sdk, platform))
            .map(|folder| folder.join(&self.program))
    }
}

/// Why Claude Code's own program can't run beside its adapter.
pub(crate) fn claude_problem(computer: &Computer, from: &Path) -> Option<String> {
    claude(computer).problem(from)
}

/// Why Codex's own program can't run beside its adapter.
pub(crate) fn codex_problem(computer: &Computer, from: &Path) -> Option<String> {
    codex(computer)?.problem(from)
}

/// Claude Code's own program as the Agent SDK ships it, where the person never installed Claude Code.
pub(crate) fn bundled_claude(computer: &Computer, from: &Path) -> Option<PathBuf> {
    claude(computer).path(from)
}

/// Codex's own program as its adapter's `@openai/codex` ships it.
pub(crate) fn bundled_codex(computer: &Computer, from: &Path) -> Option<PathBuf> {
    codex(computer)?.path(from)
}

/// The version of an install of an agent, read from where it is installed, without running it: the package.json of the
/// npm package it is (one of `packages`, its platform builds included), or the folder of its version that its own
/// installer or Homebrew keeps it in. None where neither says.
fn installed_version(path: &Path, packages: &[&str], folders: &[&str]) -> Option<String> {
    let at = real(path)?;
    let text = at.to_string_lossy();
    let segments: Vec<&str> = text.split(['/', '\\']).collect();
    for (index, segment) in segments.iter().enumerate().skip(1) {
        if parts_of(segment).is_none() {
            continue;
        }
        let before = segments.get(index - 1).copied().unwrap_or_default();
        let two_before = index
            .checked_sub(2)
            .and_then(|at| segments.get(at))
            .copied()
            .unwrap_or_default();
        let versions = before == "versions" && folders.contains(&two_before);
        let brewed = matches!(two_before, "Cellar" | "Caskroom") && folders.contains(&before);
        if versions || brewed {
            return Some((*segment).to_owned());
        }
    }
    // The npm package it is part of, a few folders up.
    for folder in at.ancestors().skip(1).take(6) {
        let Some(there) = manifest(folder) else {
            continue;
        };
        let its = said(&there, "name").is_some_and(|its| {
            packages.iter().any(|name| {
                its.strip_prefix(name)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
            })
        });
        if its {
            return said(&there, "version").map(str::to_owned);
        }
    }
    None
}

/// Whether `theirs` is `needs` or a later release of the same major.
fn holds_major(theirs: [u64; 3], needs: [u64; 3]) -> bool {
    theirs[0] == needs[0] && theirs >= needs
}

/// Whether a Claude Code of the person's own, at this path, is one its adapter can drive: the release its SDK names
/// (`claudeCodeVersion`) or a newer one of the same major.
pub(crate) fn claude_fits(computer: &Computer, from: &Path, path: &Path) -> bool {
    let fits = || {
        let sdk = manifest(&claude(computer).sdk_from(from)?)?;
        let needs = parts_of(said(&sdk, "claudeCodeVersion")?)?;
        let theirs = installed_version(
            path,
            &["@anthropic-ai/claude-code"],
            &["claude", "claude-code"],
        )?;
        Some(holds_major(parts_of(&theirs)?, needs))
    };
    fits().unwrap_or(false)
}

/// Whether a Codex of the person's own, at this path, is one its adapter can drive: within the range it depends on, read
/// as npm reads a caret range.
pub(crate) fn codex_fits(from: &Path, path: &Path) -> bool {
    let fits = || {
        let adapter = manifest(&package_from(from, CODEX_ADAPTER)?)?;
        let range = json::fields(adapter.get("dependencies"))?.get(CODEX)?;
        let range = range
            .as_str()
            .map(|text| text.trim_start_matches(['^', '~', '=', 'v']))?;
        let needs = parts_of(range)?;
        let theirs = parts_of(&installed_version(path, &[CODEX], &["codex"])?)?;
        // A caret range below 1.0 holds its minor; from 1.0, its major.
        Some(holds_major(theirs, needs) && (needs[0] > 0 || theirs[1] == needs[1]))
    };
    fits().unwrap_or(false)
}
