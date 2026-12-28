//! The one place that opens an agent's credential store (ADR-062, the usage read). It is private to `usage`, and only
//! `reader` uses it. It reads one named file inside one account's home, or, on a Mac, the one keychain item Claude Code
//! keeps for that home, and takes the strings it is asked for out of it by their paths, without ever building the other
//! values: it scans the text a chunk at a time, skips what is not on a path (a refresh token, another provider's entry),
//! stops at the string, and drops the rest. It never writes, and it refuses a link or a file that resolves outside the
//! home.

use std::fs::{File, OpenOptions};
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use althar_kit::machine::spawner::{Command, Spawner};
use futures_util::future::BoxFuture;
use unicode_normalization::UnicodeNormalization as _;

use super::pairs::{PathStep, TokenLocation};
use super::string_finder::{Fed, StringFinder, extract_string};
use crate::processes::sha256;
use crate::secret::Secret;

/// The string at a place in an account's home: none where the file or the field is not there, is not a string, or is not
/// inside the home. It holds its thread while it reads.
pub(super) fn read_token_field(home: &Path, location: &TokenLocation) -> Option<Secret> {
    let file = inside(&location.file)?;
    let root = std::fs::canonicalize(home).ok()?;
    let path = root.join(file);
    // The file must really be inside the home, and not a link to somewhere else (another account's, say).
    let real = std::fs::canonicalize(&path).ok()?;
    if real == root || !real.starts_with(&root) {
        return None;
    }
    let mut file = opened(&path)?;
    let mut finder = StringFinder::new(&location.path);
    let mut chunk = [0; 4096];
    let mut left = Vec::new();
    // One chunk at a time, stopped at the string: the rest of the file is never read.
    loop {
        let count = file.read(&mut chunk).ok()?;
        if count == 0 {
            return None;
        }
        left.extend_from_slice(chunk.get(..count)?);
        let text = whole_characters(&mut left);
        if let Fed::Done(value) = finder.feed(&text) {
            return value;
        }
    }
}

/// A file named from inside the home, tidied: none for a path from outside it.
fn inside(file: &str) -> Option<PathBuf> {
    let mut tidy = PathBuf::new();
    for part in Path::new(file).components() {
        match part {
            Component::CurDir => {}
            Component::Normal(part) => tidy.push(part),
            Component::ParentDir if tidy.pop() => {}
            _ => return None,
        }
    }
    Some(tidy)
}

/// A regular file, opened to read and never through a link.
fn opened(path: &Path) -> Option<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;

        // A pipe left there is opened without waiting for what would write to it, and turned away below.
        let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
        options.custom_flags(flags.bits().cast_signed());
    }
    let file = options.open(path).ok()?;
    file.metadata().ok()?.is_file().then_some(file)
}

/// The text in bytes read so far, but for a last character cut in half, which stays for the next.
fn whole_characters(bytes: &mut Vec<u8>) -> String {
    let cut = match std::str::from_utf8(bytes) {
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        _ => bytes.len(),
    };
    let rest = bytes.split_off(cut);
    let text = String::from_utf8_lossy(bytes).into_owned();
    *bytes = rest;
    text
}

const CLAUDE_KEYCHAIN: &str = "Claude Code-credentials";

/// The keychain items Claude Code may keep a home's sign-in in, most likely first. Its usual folder's is the plain item; a
/// folder named by CLAUDE_CONFIG_DIR has the item named for the first 8 hex of the sha256 of that name, as written: so
/// the name as given first, then the folder's real path.
pub(super) fn claude_keychain_items(config_dir: Option<&str>, real: Option<&str>) -> Vec<String> {
    let Some(config_dir) = config_dir else {
        return vec![CLAUDE_KEYCHAIN.to_owned()];
    };
    let named = |dir: &str| {
        let mut digest = sha256(&dir.nfc().collect::<String>());
        digest.truncate(8);
        format!("{CLAUDE_KEYCHAIN}-{digest}")
    };
    let mut items = vec![named(config_dir)];
    items.extend(real.map(named).filter(|real| *real != items[0]));
    items
}

/// How a keychain item's secret is read: a JSON text, none where there is none.
pub(super) type KeychainRead =
    Arc<dyn Fn(String) -> BoxFuture<'static, Option<Secret>> + Send + Sync>;

/// The system's own `security`, which prints it; none where this isn't a Mac.
pub(super) fn security(spawner: Arc<dyn Spawner>) -> KeychainRead {
    const PRINTS_WITHIN: Duration = Duration::from_secs(3);
    Arc::new(move |service| {
        let spawner = Arc::clone(&spawner);
        Box::pin(async move {
            if !cfg!(target_os = "macos") {
                return None;
            }
            // Only the item's secret, printed; nothing is changed, and an item that isn't there is an error, taken as none.
            let command = Command::new("/usr/bin/security")
                .args(["find-generic-password", "-s", &service, "-w"])
                .with_env_of_this_process();
            let started = spawner.start(command);
            let stopper = started.stopper();
            let Ok(ended) = tokio::time::timeout(PRINTS_WITHIN, started.ended()).await else {
                stopper.stop();
                return None;
            };
            let printed = ended.error.is_none() && ended.code == Some(0) && !ended.over;
            let said = !althar_kit::js::trim(&ended.stdout).is_empty();
            (printed && said).then(|| Secret::new(ended.stdout))
        })
    })
}

/// The string at a path in Claude Code's keychain item for a home: none where none of its items is there, or has no such
/// string. The item's text is only scanned for the string and dropped.
pub(super) async fn read_claude_keychain_field(
    config_dir: Option<&str>,
    path: &[PathStep],
    read: &KeychainRead,
) -> Option<Secret> {
    let real = match config_dir {
        Some(dir) => tokio::fs::canonicalize(dir).await.ok(),
        None => None,
    };
    let real = real.as_deref().map(Path::to_string_lossy);
    for service in claude_keychain_items(config_dir, real.as_deref()) {
        let Some(text) = read(service).await else {
            continue;
        };
        if let Some(found) = extract_string(text.told(), path) {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(file: &str) -> Option<Secret> {
        let home = tempfile::tempdir().expect("a folder");
        std::fs::write(home.path().join("auth.json"), file).expect("a file");
        read_token_field(home.path(), &location("auth.json"))
    }

    fn location(file: &str) -> TokenLocation {
        let path = ["tokens", "access_token"].map(|key| PathStep::Key(key.to_owned()));
        TokenLocation {
            file: file.to_owned(),
            path: path.to_vec(),
        }
    }

    const FILE: &str =
        r#"{"tokens":{"refresh_token":"other","access_token":"made-up-for-a-test"}}"#;

    #[test]
    fn a_token_is_read_across_chunks_and_letters_cut_in_half() {
        for before in [4080, 4081, 4082, 4083, 9000] {
            let file = FILE.replace("other", &"é".repeat(before / 2));
            assert!(found(&file).is_some(), "{before}");
        }
        assert_eq!(found("{\"tokens\":{}}"), None);
        assert_eq!(found(""), None);
    }

    #[test]
    fn a_name_from_outside_the_home_is_no_file_of_it() {
        for outside in ["../auth.json", "/etc/passwd", "a/../../auth.json", ""] {
            let home = tempfile::tempdir().expect("a folder");
            assert_eq!(read_token_field(home.path(), &location(outside)), None);
        }
        assert_eq!(inside("a/./../b/c"), Some(PathBuf::from("b/c")));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_home_and_what_is_no_file_are_never_read() {
        use std::os::unix::fs::symlink;

        let home = tempfile::tempdir().expect("a folder");
        let other = tempfile::tempdir().expect("another");
        let own = home.path();
        std::fs::write(other.path().join("auth.json"), FILE).expect("a file");
        symlink(other.path().join("auth.json"), own.join("out.json")).expect("a link");
        symlink(other.path(), own.join("folder")).expect("a link");
        std::fs::write(own.join("real.json"), FILE).expect("a file");
        symlink(own.join("real.json"), own.join("in.json")).expect("a link");
        std::fs::create_dir(own.join("dir.json")).expect("a folder");
        let pipe = std::process::Command::new("mkfifo")
            .arg(own.join("pipe.json"))
            .status();
        assert!(pipe.expect("mkfifo").success());
        for refused in [
            "out.json",
            "folder/auth.json",
            "in.json",
            "dir.json",
            "pipe.json",
        ] {
            assert_eq!(read_token_field(own, &location(refused)), None, "{refused}");
        }
        // A home itself reached through a link is its own.
        symlink(own, other.path().join("home")).expect("a link");
        let through = read_token_field(&other.path().join("home"), &location("real.json"));
        assert_eq!(through, Some(Secret::new("made-up-for-a-test")));
    }

    #[test]
    fn a_folder_has_a_keychain_item_of_its_own() {
        assert_eq!(claude_keychain_items(None, None), [CLAUDE_KEYCHAIN]);
        // node -e "crypto.createHash('sha256').update('/Users/a/.claude-work').digest('hex').slice(0, 8)"
        let items =
            claude_keychain_items(Some("/Users/a/.claude-work"), Some("/Users/a/.claude-work"));
        assert_eq!(items, ["Claude Code-credentials-c7ed87c8"]);
        // A letter and its accent written apart are the same name.
        let named = |dir| claude_keychain_items(Some(dir), Some("/real"));
        assert_eq!(named("/a/e\u{301}"), named("/a/\u{e9}"));
        assert_eq!(named("/a").len(), 2);
    }
}
