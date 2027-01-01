//! The tools a worker installs for a project itself (apps/host/src/worker/workerTools.ts), as its agent unit runs it before the
//! project's setup (apps/worker/src/agent_setup.rs): Bun, Node, pnpm and uv, from their makers' own releases, each checked
//! against the digest its maker publishes beside it, into the worker's own folder (`tools/<name>/<version>`), without root. One
//! installed already is used as it is. It says each tool's folder of programs as `path\t<folder>`, which the run puts first on
//! its PATH, and a line of what it did.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use althar_agents::system::Computer;
use althar_record::json::sha256_hex_of;
use althar_rt_place::agents::installs::downloads::Downloads;
use althar_web::Web;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use regex::Regex;
use ring::digest::{SHA256, SHA512, digest};
use serde_json::Value;

use super::{Failed, Out, sh_quoted};
use crate::config::private::on_disk;
use crate::updates::archive::opened;

const MOST_DOWNLOAD: usize = 256 * 1024 * 1024;
const MOST_INDEX: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Bun,
    Node,
    Pnpm,
    Uv,
}

impl Tool {
    fn of(id: &str) -> Option<Self> {
        let all = [Self::Bun, Self::Node, Self::Pnpm, Self::Uv];
        all.into_iter().find(|tool| tool.id() == id)
    }

    fn id(self) -> &'static str {
        match self {
            Self::Bun => "bun",
            Self::Node => "node",
            Self::Pnpm => "pnpm",
            Self::Uv => "uv",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Bun => "Bun",
            Self::Node => "Node",
            Self::Pnpm => "pnpm",
            Self::Uv => "uv",
        }
    }
}

/// What an address answered.
pub struct Got {
    pub status: u16,
    pub length: Option<u64>,
    /// No more of it than was asked for, and one byte.
    pub body: Vec<u8>,
}

/// Asks the tools' makers for public files: the network, or a test's. What failed is said in words.
pub trait Gets: Send + Sync {
    fn get<'a>(
        &'a self,
        url: &'a str,
        accept: Option<&'static str>,
        most: usize,
    ) -> BoxFuture<'a, Result<Got, String>>;
    /// Where an address sends on to.
    fn sent_on<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<Option<String>, String>>;
}

/// As `fetch` says any of it.
const NO_REPLY: &str = "fetch failed";

impl Gets for Web {
    fn get<'a>(
        &'a self,
        url: &'a str,
        accept: Option<&'static str>,
        most: usize,
    ) -> BoxFuture<'a, Result<Got, String>> {
        Box::pin(async move {
            let headers = accept.map(|accept| ("accept", accept));
            let answer = Downloads::get(self, url, headers.as_slice()).await;
            let mut answer = answer.map_err(|_| NO_REPLY)?;
            let mut body = Vec::new();
            while body.len() <= most
                && let Some(piece) = answer.body.next().await
            {
                body.extend(piece.map_err(|_| NO_REPLY)?);
            }
            Ok(Got {
                status: answer.status,
                length: answer.length,
                body,
            })
        })
    }

    fn sent_on<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<Option<String>, String>> {
        Box::pin(async move {
            let url = reqwest::Url::parse(url).map_err(|_| NO_REPLY)?;
            let request = reqwest::Request::new(reqwest::Method::GET, url);
            let answer = self.send(request).await.map_err(|_| NO_REPLY)?;
            let to = answer.headers().get(reqwest::header::LOCATION);
            Ok(to.and_then(|to| to.to_str().ok()).map(str::to_owned))
        })
    }
}

enum Digest {
    /// In hexadecimal.
    Sha256(String),
    /// As npm writes one: its kind, and it in base64.
    Integrity(String),
}

impl Digest {
    fn is_of(&self, bytes: &[u8]) -> bool {
        match self {
            Self::Sha256(expected) => sha256_hex_of(bytes) == *expected,
            Self::Integrity(integrity) => {
                let (kind, expected) = integrity.split_once('-').unwrap_or_default();
                let kind = match kind {
                    "sha512" => &SHA512,
                    "sha256" => &SHA256,
                    _ => return false,
                };
                let expected = expected.split('-').next().unwrap_or_default();
                STANDARD.encode(digest(kind, bytes)) == expected
            }
        }
    }
}

struct Found {
    version: String,
    url: String,
    digest: Digest,
}

fn failed(message: impl Into<String>) -> Failed {
    Failed::new("ToolFailed", message)
}

/// Whether a version is what was asked: the same, or of the same major (`24`) or minor (`1.3`).
pub fn satisfies(asked: &str, version: &str) -> bool {
    let wanted = asked.strip_prefix('v').unwrap_or(asked);
    let rest = version.strip_prefix(wanted);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// The digits something starts with.
fn number(part: &str) -> Option<u64> {
    let digits = part
        .find(|char: char| !char.is_ascii_digit())
        .unwrap_or(part.len());
    part[..digits].parse().ok()
}

fn newest_first(versions: &mut [String]) {
    let parts = |version: &str| -> Vec<Option<u64>> {
        version.split(['.', '-']).map(number).collect::<Vec<_>>()
    };
    versions.sort_by(|a, b| {
        let (a, b) = (parts(a), parts(b));
        let at = |parts: &[Option<u64>], at: usize| parts.get(at).copied().unwrap_or(Some(0));
        (0..a.len().max(b.len()))
            .filter_map(|n| Some(at(&b, n)?.cmp(&at(&a, n)?)))
            .find(|order| order.is_ne())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_stable(version: &str) -> bool {
    version.split('.').count() == 3 && version.split('.').all(is_digits)
}

fn is_sum(text: &str) -> bool {
    althar_rt_reach::encoded::is_hex(text, 64)
}

fn newest(versions: impl Iterator<Item = String>) -> Option<String> {
    let mut versions: Vec<String> = versions.collect();
    newest_first(&mut versions);
    versions.into_iter().next()
}

async fn read(
    gets: &dyn Gets,
    url: &str,
    accept: Option<&'static str>,
    most: usize,
) -> Result<Vec<u8>, Failed> {
    let got = gets.get(url, accept, most).await.map_err(failed)?;
    let host = url.split('/').nth(2).unwrap_or_default();
    if !(200..300).contains(&got.status) {
        return Err(failed(format!("{host} answered with HTTP {}.", got.status)));
    }
    if got.length.is_some_and(|length| length > most as u64) || got.body.len() > most {
        return Err(failed(format!("{host} sent more than a tool takes.")));
    }
    Ok(got.body)
}

async fn json(gets: &dyn Gets, url: &str, accept: Option<&'static str>) -> Result<Value, Failed> {
    let read = read(gets, url, accept, MOST_INDEX).await?;
    serde_json::from_slice(&read).map_err(|error| failed(error.to_string()))
}

/// An npm package's version for what was asked, with its tarball and integrity, from the registry itself.
async fn from_npm(gets: &dyn Gets, name: &str, asked: &str) -> Result<Found, Failed> {
    let url = format!("https://registry.npmjs.org/{name}");
    let document = json(gets, &url, Some("application/vnd.npm.install-v1+json")).await?;
    let found = || {
        let versions = document["versions"].as_object()?;
        let version = match asked {
            "latest" => document["dist-tags"]["latest"].as_str()?.to_owned(),
            _ => newest(
                (versions.keys())
                    .filter(|one| is_stable(one) && satisfies(asked, one))
                    .cloned(),
            )?,
        };
        let dist = &versions.get(&version)?["dist"];
        let url = dist["tarball"].as_str()?;
        let integrity = dist["integrity"].as_str()?.to_owned();
        url.starts_with("https://").then(|| Found {
            url: url.to_owned(),
            version,
            digest: Digest::Integrity(integrity),
        })
    };
    found().ok_or_else(|| failed(format!("No {asked} of {name} on npm.")))
}

/// Node's own release for what was asked (`24`, `22.11.0`, `lts`, `latest`), checked by its SHASUMS256.
async fn from_node(gets: &dyn Gets, asked: &str, arch: &str) -> Result<Found, Failed> {
    let index = json(gets, "https://nodejs.org/dist/index.json", None).await?;
    let releases = index.as_array().map(Vec::as_slice).unwrap_or_default();
    let version = |release: &Value| {
        let version = release["version"].as_str()?;
        Some(version.strip_prefix('v').unwrap_or(version).to_owned())
    };
    let version = match asked {
        "latest" => releases.first().and_then(version),
        "lts" => {
            let mut lasting = releases.iter().filter(|one| one["lts"] != false);
            lasting.next().and_then(version)
        }
        _ => {
            let all = releases.iter().filter_map(version);
            newest(all.filter(|version| satisfies(asked, version)))
        }
    };
    let version = version.ok_or_else(|| failed(format!("Node has no release {asked}.")))?;
    let file = format!("node-v{version}-linux-{arch}.tar.gz");
    let folder = format!("https://nodejs.org/dist/v{version}");
    let sums = read(gets, &format!("{folder}/SHASUMS256.txt"), None, 1024 * 1024).await?;
    let sums = String::from_utf8_lossy(&sums);
    let sum = sums.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        let sum = words.next()?;
        (words.next() == Some(&file)).then(|| sum.to_owned())
    });
    let no_build = || failed(format!("Node {version} has no build for this computer."));
    Ok(Found {
        url: format!("{folder}/{file}"),
        digest: Digest::Sha256(sum.filter(|sum| is_sum(sum)).ok_or_else(no_build)?),
        version,
    })
}

/// uv's own release for what was asked (a version, or `latest`), checked by the sha256 it publishes beside it.
async fn from_uv(gets: &dyn Gets, asked: &str, target: &str) -> Result<Found, Failed> {
    const RELEASES: &str = "https://github.com/astral-sh/uv/releases";
    let version = if asked == "latest" {
        let to = gets.sent_on(&format!("{RELEASES}/latest")).await;
        let to = to.map_err(failed)?.unwrap_or_default();
        let tag = to.rsplit_once("/tag/").map(|(_, tag)| tag.to_owned());
        let is_tag = |tag: &String| {
            tag.starts_with(|first: char| first.is_ascii_digit())
                && (tag.chars())
                    .all(|char| char.is_ascii_alphanumeric() || matches!(char, '.' | '+' | '-'))
        };
        let unsaid = || failed("GitHub didn’t say which uv is the latest.");
        tag.filter(is_tag).ok_or_else(unsaid)?
    } else if is_stable(asked) {
        asked.to_owned()
    } else {
        let url = "https://api.github.com/repos/astral-sh/uv/releases?per_page=100";
        let releases = json(gets, url, None).await?;
        let releases = releases.as_array().map(Vec::as_slice).unwrap_or_default();
        let tags = releases
            .iter()
            .filter_map(|release| release["tag_name"].as_str());
        let fits = tags.filter(|tag| is_stable(tag) && satisfies(asked, tag));
        let found = newest(fits.map(str::to_owned));
        found.ok_or_else(|| failed(format!("uv has no release {asked}.")))?
    };
    let url = format!("{RELEASES}/download/{version}/uv-{target}.tar.gz");
    let sum = read(gets, &format!("{url}.sha256"), None, 4096).await?;
    let sum = String::from_utf8_lossy(&sum);
    let sum = sum.split_whitespace().next().unwrap_or_default();
    if !is_sum(sum) {
        let words = format!("uv {version} has no build for this computer.");
        return Err(failed(words));
    }
    Ok(Found {
        url,
        digest: Digest::Sha256(sum.to_owned()),
        version,
    })
}

/// What this computer is, as each maker names its builds.
#[derive(Clone, Copy, Debug)]
pub struct Platform {
    pub is_arm: bool,
    pub musl: bool,
    /// An x64 processor without AVX2 takes Bun's baseline build.
    pub avx2: bool,
}

impl Platform {
    pub fn of(computer: &Computer) -> Self {
        let cpu = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        Self {
            is_arm: computer.arch == "arm64",
            musl: computer.musl,
            avx2: cpu.split_whitespace().any(|flag| flag == "avx2"),
        }
    }
}

async fn find(
    gets: &dyn Gets,
    tool: Tool,
    asked: &str,
    platform: Platform,
) -> Result<Found, Failed> {
    match tool {
        Tool::Bun => {
            let arch = match (platform.is_arm, platform.avx2) {
                (true, _) => "aarch64",
                (false, true) => "x64",
                (false, false) => "x64-baseline",
            };
            let musl = if platform.musl { "-musl" } else { "" };
            from_npm(gets, &format!("@oven/bun-linux-{arch}{musl}"), asked).await
        }
        Tool::Pnpm => from_npm(gets, "pnpm", asked).await,
        Tool::Node if platform.musl => {
            let words = "Node publishes no build for this system’s C library.";
            Err(failed(words))
        }
        Tool::Node => {
            let arch = if platform.is_arm { "arm64" } else { "x64" };
            from_node(gets, asked, arch).await
        }
        Tool::Uv => {
            let arch = if platform.is_arm { "aarch64" } else { "x86_64" };
            let libc = if platform.musl { "musl" } else { "gnu" };
            from_uv(gets, asked, &format!("{arch}-unknown-linux-{libc}")).await
        }
    }
}

/// Where an entry goes under the folder it is unpacked into, its first `strip` parts left out; none for one that would go out
/// of it, or is left with no name.
fn place_of(path: &Path, strip: usize) -> Option<PathBuf> {
    let mut parts = Vec::new();
    for part in path.components() {
        match part {
            Component::Normal(part) => parts.push(part),
            Component::CurDir | Component::RootDir => {}
            Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    let kept = parts.get(strip..).filter(|kept| !kept.is_empty())?;
    Some(kept.iter().collect())
}

/// Whether a link at `place` leads to somewhere in the folder it is unpacked into.
fn stays_in(place: &Path, to: &Path) -> bool {
    let mut depth = place.components().count() - 1;
    to.components().all(|part| match part {
        Component::Normal(_) => {
            depth += 1;
            true
        }
        Component::CurDir => true,
        Component::ParentDir if depth > 0 => {
            depth -= 1;
            true
        }
        _ => false,
    })
}

/// Unpacks a download, its digest checked, into `folder`; `only` the one entry where it names one.
fn untar(archive: &[u8], folder: &Path, strip: usize, only: Option<&str>) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let folder = fs::canonicalize(folder)?;
    let mut file = tempfile()?;
    io::Write::write_all(&mut file, archive)?;
    io::Seek::rewind(&mut file)?;
    for entry in opened(file)?.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        if only.is_some_and(|only| path != Path::new(only)) {
            continue;
        }
        let kind = entry.header().entry_type();
        let Some(place) = place_of(&path, strip) else {
            continue;
        };
        let leads = entry.link_name()?.map(std::borrow::Cow::into_owned);
        let taken = kind.is_file()
            || kind.is_dir()
            || (kind.is_symlink() && leads.is_some_and(|to| stays_in(&place, &to)));
        if !taken {
            continue;
        }
        let to = folder.join(&place);
        if kind.is_dir() {
            fs::create_dir_all(&to)?;
            continue;
        }
        let parent = to.parent().unwrap_or(&folder);
        fs::create_dir_all(parent)?;
        // Never through a link that came before it out of the folder.
        if !fs::canonicalize(parent)?.starts_with(&folder) {
            return Err(io::Error::other("an entry leads out of its folder"));
        }
        entry.unpack(&to)?;
    }
    Ok(())
}

/// A file with no name, gone as it is let go of.
fn tempfile() -> io::Result<fs::File> {
    let folder = althar_kit::files::private_temp("althar-tool-")?;
    fs::File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(folder.path().join("download"))
}

#[cfg(unix)]
fn made_program(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn made_program(_: &Path) -> io::Result<()> {
    Ok(())
}

/// Unpacks a tool where its programs go: into `<version>/bin`, the folder a run's PATH takes. `last` is where `folder` goes
/// once it is whole.
fn lay_out(tool: Tool, archive: &[u8], folder: &Path, last: &Path) -> io::Result<()> {
    let bin = folder.join("bin");
    match tool {
        Tool::Bun => {
            untar(archive, &bin, 2, Some("package/bin/bun"))?;
            made_program(&bin.join("bun"))?;
            // `bunx` is Bun by another name.
            #[cfg(unix)]
            std::os::unix::fs::symlink("bun", bin.join("bunx"))?;
        }
        Tool::Node => untar(archive, folder, 1, None)?,
        Tool::Uv => untar(archive, &bin, 1, None)?,
        Tool::Pnpm => {
            untar(archive, folder, 0, None)?;
            // It runs on Node: each of its programs, as the package names them, by the Node on the run's PATH.
            let manifest = fs::read(folder.join("package").join("package.json"))?;
            let manifest: Value = serde_json::from_slice(&manifest)?;
            fs::create_dir_all(&bin)?;
            let is_name = |name: &str| {
                name.starts_with(|first: char| first.is_ascii_lowercase())
                    && (name.bytes()).all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
            };
            for (program, file) in manifest["bin"].as_object().into_iter().flatten() {
                let file = file.as_str().unwrap_or("..");
                if !is_name(program) || file.contains("..") {
                    continue;
                }
                let runs = last
                    .join("package")
                    .join(file.strip_prefix("./").unwrap_or(file));
                let runs = sh_quoted(&runs.to_string_lossy());
                let script = format!("#!/bin/sh\nexec node {runs} \"$@\"\n");
                fs::write(bin.join(program), script)?;
                made_program(&bin.join(program))?;
            }
        }
    }
    Ok(())
}

/// What is installed of a tool, newest first.
fn installed(tools: &Path) -> Vec<String> {
    let all = fs::read_dir(tools).into_iter().flatten().flatten();
    let names = all.filter_map(|entry| entry.file_name().into_string().ok());
    let mut names: Vec<String> = names.filter(|name| !name.starts_with('.')).collect();
    names.sort();
    newest_first(&mut names);
    names
}

/// A tool's folder of programs, installed where it isn't yet; `out` hears what was done.
pub async fn install_tool(
    root: &Path,
    tool: Tool,
    asked: &str,
    platform: Platform,
    gets: &dyn Gets,
    out: &Out,
) -> Result<PathBuf, Failed> {
    let tools = root.join(tool.id());
    fs::create_dir_all(&tools)?;
    // One installed already that is what was asked: no network needed.
    let newest = matches!(asked, "latest" | "lts");
    let mut have = installed(&tools).into_iter();
    if let Some(have) = have.find(|one| !newest && satisfies(asked, one)) {
        return Ok(tools.join(have).join("bin"));
    }
    let found = find(gets, tool, asked, platform).await?;
    let last = tools.join(&found.version);
    let bin = last.join("bin");
    if last.exists() {
        return Ok(bin);
    }
    let bytes = read(gets, &found.url, None, MOST_DOWNLOAD).await?;
    let (name, version) = (tool.name(), found.version);
    if !found.digest.is_of(&bytes) {
        let words = format!("The download of {name} {version} didn’t match its digest.");
        return Err(failed(words));
    }
    let scratch = tools.join(format!(".{version}-{}", std::process::id()));
    on_disk(move || -> io::Result<()> {
        let _ = fs::remove_dir_all(&scratch);
        let made = fs::create_dir(&scratch)
            .and_then(|()| lay_out(tool, &bytes, &scratch, &last))
            .and_then(|()| match fs::rename(&scratch, &last) {
                // Another run installed the same at once: that one stands.
                Err(_) if last.exists() => Ok(()),
                renamed => renamed,
            });
        let _ = fs::remove_dir_all(&scratch);
        made
    })
    .await?;
    out.say(&format!("Installed {name} {version}.\n"));
    Ok(bin)
}

/// A tool for a program an MCP server starts, whatever its version: the newest installed already, with no network, else its
/// maker's newest release (Node's newest LTS). Its folder of programs.
pub async fn any_tool(
    root: &Path,
    tool: Tool,
    platform: Platform,
    gets: &dyn Gets,
) -> Result<PathBuf, Failed> {
    let tools = root.join(tool.id());
    if let Some(have) = installed(&tools).first() {
        return Ok(tools.join(have).join("bin"));
    }
    let asked = if tool == Tool::Node { "lts" } else { "latest" };
    install_tool(root, tool, asked, platform, gets, &Out::nowhere()).await
}

/// `worker tools <name@version>…`: each installed, in order; the first that can't be stops it, with why.
pub async fn install_tools(
    root: &Path,
    specs: &[String],
    platform: Platform,
    gets: &dyn Gets,
    out: &Out,
) -> Result<(), Failed> {
    let is_version = Regex::new(r"^[A-Za-z0-9][A-Za-z0-9.+-]{0,31}$");
    let is_version = is_version.map_err(|error| failed(error.to_string()))?;
    for spec in specs {
        let (id, version) = spec.rsplit_once('@').unwrap_or_default();
        let tool = Tool::of(id).filter(|_| is_version.is_match(version));
        let none = || failed(format!("{spec} isn’t a tool a worker installs."));
        let tool = tool.ok_or_else(none)?;
        let installed = install_tool(root, tool, version, platform, gets, out).await;
        let bin = installed.map_err(|error| {
            let (name, why) = (tool.name(), error.message);
            failed(format!("Couldn’t install {name} {version}: {why}"))
        })?;
        out.say(&format!("path\t{}\n", bin.display()));
    }
    Ok(())
}
