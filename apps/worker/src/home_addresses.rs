//! Where a worker its home set up reaches its home: the addresses its enrollment names after its home's ID, its own and
//! the name the home's certificate carries (main.rs `serve`). Read again each time it tries them, so those written since,
//! by its setup's `reach` or as its home's heartbeats said them, are tried without its service starting again, which would
//! stop the runs it keeps going.

use std::{
    fs, io,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use crate::diagnostic::read_credentials;

/// How many it keeps, at most: as many as its setup writes.
const MAX: usize = 16;
/// Its enrollment's lines before its addresses: its home's ID, its own, and the name the home's certificate carries.
const NAMED: usize = 3;

/// An address as its enrollment keeps it (`host:port`), as its setup checks one.
fn address(line: &str) -> bool {
    !line.is_empty()
        && line.len() <= 270
        && line
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".:[]_-".contains(&byte))
}

/// Its enrollment's lines, those before its addresses and its addresses; none where it can't be read.
fn read(path: &Path) -> Option<(Vec<String>, Vec<String>)> {
    let text = String::from_utf8(read_credentials(path, true).ok()?).ok()?;
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let named: Vec<String> = lines.by_ref().take(NAMED).map(str::to_owned).collect();
    if named.len() < NAMED {
        return None;
    }
    let addresses = lines
        .filter(|line| address(line))
        .take(MAX)
        .map(str::to_owned)
        .collect();
    Some((named, addresses))
}

/// Its home's addresses, as its enrollment names them now. All its streams share them.
#[derive(Clone)]
pub struct HomeAddresses(Arc<Mutex<Known>>);

struct Known {
    path: PathBuf,
    /// Those it read last: what it tries where its enrollment can't be read again, or names none.
    addresses: Vec<String>,
}

impl HomeAddresses {
    /// Its enrollment at `path`; none where it names no address it can use.
    pub fn open(path: PathBuf) -> Option<Self> {
        let (_, addresses) = read(&path)?;
        (!addresses.is_empty()).then(|| Self(Arc::new(Mutex::new(Known { path, addresses }))))
    }

    /// Its addresses now, best first, as `https://host:port`: as its enrollment names them, read again.
    pub fn now(&self) -> Vec<String> {
        let mut known = self.0.lock().expect("home addresses");
        if let Some((_, addresses)) = read(&known.path)
            && !addresses.is_empty()
        {
            known.addresses = addresses;
        }
        known
            .addresses
            .iter()
            .map(|address| format!("https://{address}"))
            .collect()
    }

    /// What a heartbeat's reply said first, then those it has, each once, up to 16: written to its enrollment where that
    /// changes them, as its setup's `reach` writes them. One that says none (an older home's) leaves them as they are; one
    /// no longer the home's falls off the end as the home takes new ones.
    pub(crate) fn hear(&self, said: &[String]) {
        let heard: Vec<&String> = said.iter().filter(|one| address(one)).collect();
        if heard.is_empty() {
            return;
        }
        let mut known = self.0.lock().expect("home addresses");
        let Some((named, had)) = read(&known.path) else {
            return;
        };
        let mut addresses: Vec<String> = Vec::new();
        for one in heard.into_iter().chain(had.iter()) {
            if addresses.len() < MAX && !addresses.contains(one) {
                addresses.push(one.clone());
            }
        }
        if addresses == had {
            return;
        }
        match write(&known.path, &named, &addresses) {
            Ok(()) => known.addresses = addresses,
            Err(error) => eprintln!("Couldn't keep the addresses its home has now: {error}"),
        }
    }
}

/// Its enrollment written again, private, beside it then over it: its service never reads half of it.
fn write(path: &Path, named: &[String], addresses: &[String]) -> io::Result<()> {
    let next = path.with_extension("next");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&next)?;
    for line in named.iter().chain(addresses) {
        writeln!(file, "{line}")?;
    }
    file.sync_all()?;
    fs::rename(&next, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enrollment(dir: &Path, addresses: &[&str]) -> PathBuf {
        let path = dir.join("enrollment");
        let text = ["home_1", "wrk_1", "home.althar.invalid"]
            .iter()
            .chain(addresses)
            .map(|line| format!("{line}\n"))
            .collect::<String>();
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .unwrap();
        path
    }

    #[test]
    fn tries_what_its_enrollment_names_now_and_keeps_what_its_home_says_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = enrollment(
            dir.path(),
            &["192.168.1.2:6770", "[2a02:6b6f:e3b5::1]:6770", "not/one"],
        );
        let addresses = HomeAddresses::open(path.clone()).unwrap();
        assert_eq!(
            addresses.now(),
            [
                "https://192.168.1.2:6770",
                "https://[2a02:6b6f:e3b5::1]:6770"
            ]
        );
        // Its setup's `reach` wrote another since: tried at once, with no restart.
        enrollment(dir.path(), &["studio.local:6770"]);
        assert_eq!(addresses.now(), ["https://studio.local:6770"]);
        // Its home says where it is now: first, those it had after, its first three lines as they were.
        addresses.hear(&[
            "[2a02:6b6f:e3be::1]:6770".into(),
            "bad address!".into(),
            "studio.local:6770".into(),
        ]);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "home_1\nwrk_1\nhome.althar.invalid\n[2a02:6b6f:e3be::1]:6770\nstudio.local:6770\n"
        );
        // The same again, or none, writes nothing.
        let written = fs::metadata(&path).unwrap().modified().unwrap();
        addresses.hear(&["[2a02:6b6f:e3be::1]:6770".into()]);
        addresses.hear(&[]);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), written);
        // Unreadable, it tries those it read last.
        fs::remove_file(&path).unwrap();
        assert_eq!(
            addresses.now(),
            [
                "https://[2a02:6b6f:e3be::1]:6770",
                "https://studio.local:6770"
            ]
        );
    }

    #[test]
    fn keeps_sixteen_at_most_and_opens_only_an_enrollment_with_one() {
        let dir = tempfile::tempdir().unwrap();
        assert!(HomeAddresses::open(enrollment(dir.path(), &[])).is_none());
        let path = enrollment(dir.path(), &["a.example:1"]);
        let addresses = HomeAddresses::open(path).unwrap();
        let said: Vec<String> = (0..20).map(|n| format!("10.0.0.{n}:6770")).collect();
        addresses.hear(&said);
        let now = addresses.now();
        assert_eq!(now.len(), 16);
        assert_eq!(now[0], "https://10.0.0.0:6770");
        assert!(!now.contains(&"https://a.example:1".to_owned()));
    }
}
