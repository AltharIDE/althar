//! The update feed, as electron-builder writes it and electron-updater reads it: `althar-linux.yml` (and
//! `althar-linux-arm64.yml`), `althar-mac.yml` or `althar.yml` (Windows') on the repository's latest GitHub Release, naming the version and its files, each with its
//! SHA-512 (base64) and size. electron-builder writes a plain YAML: scalars, a list of maps under `files`. Only that is
//! read here.

use serde::Serialize;

/// One file of a release, as the feed names it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FeedFile {
    pub url: String,
    pub sha512: String,
    pub size: Option<u64>,
    /// How long the map at an AppImage's end is (difference.rs).
    pub block_map_size: Option<u64>,
}

/// What the feed says of the newest release.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Feed {
    pub version: String,
    pub files: Vec<FeedFile>,
    /// The older form's single file, which electron-updater falls back on where `files` is empty.
    pub path: Option<String>,
    pub sha512: Option<String>,
    pub release_date: Option<String>,
    /// What it needs of a computer: on a Mac the oldest kernel, on Linux the oldest C library.
    pub minimum_system_version: Option<String>,
    pub minimum_glibc: Option<String>,
}

/// A scalar as YAML writes one: bare, or in quotes.
fn scalar(raw: &str) -> String {
    let raw = raw.trim();
    if raw.len() >= 2
        && ((raw.starts_with('\'') && raw.ends_with('\''))
            || (raw.starts_with('"') && raw.ends_with('"')))
    {
        let inner = &raw[1..raw.len() - 1];
        if raw.starts_with('\'') {
            inner.replace("''", "'")
        } else {
            inner.replace("\\\"", "\"").replace("\\\\", "\\")
        }
    } else {
        raw.to_owned()
    }
}

/// Reads the feed; an error says what it lacks.
pub fn parse(text: &str) -> Result<Feed, String> {
    let mut feed = Feed::default();
    let mut in_files = false;
    for line in text.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t');
        if !indented {
            in_files = false;
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            match key.trim() {
                "version" => feed.version = scalar(value),
                "path" => feed.path = Some(scalar(value)),
                "sha512" => feed.sha512 = Some(scalar(value)),
                "releaseDate" => feed.release_date = Some(scalar(value)),
                "minimumSystemVersion" => feed.minimum_system_version = Some(scalar(value)),
                "minimumGlibc" => feed.minimum_glibc = Some(scalar(value)),
                "files" => in_files = true,
                _ => {}
            }
            continue;
        }
        if !in_files {
            continue;
        }
        let item = line.trim_start();
        let item = match item.strip_prefix("- ") {
            Some(first) => {
                feed.files.push(FeedFile::default());
                first
            }
            None => item,
        };
        let (Some(file), Some((key, value))) = (feed.files.last_mut(), item.split_once(':')) else {
            continue;
        };
        match key.trim() {
            "url" => file.url = scalar(value),
            "sha512" => file.sha512 = scalar(value),
            "size" => file.size = scalar(value).parse().ok(),
            "blockMapSize" => file.block_map_size = scalar(value).parse().ok(),
            _ => {}
        }
    }
    if feed.version.is_empty() {
        return Err("The update feed names no version".to_owned());
    }
    if feed.files.is_empty()
        && let (Some(path), Some(sha512)) = (&feed.path, &feed.sha512)
    {
        feed.files.push(FeedFile {
            url: path.clone(),
            sha512: sha512.clone(),
            size: None,
            block_map_size: None,
        });
    }
    Ok(feed)
}

/// What a version may need of this computer: its kernel's release, and its C library's where it is glibc.
#[derive(Clone, Debug, Default)]
pub struct Has {
    pub kernel: Option<String>,
    pub glibc: Option<String>,
}

impl Has {
    pub fn here() -> Has {
        Has {
            #[cfg(target_os = "macos")]
            kernel: {
                // SAFETY: uname(2) fills what it is given with strings that end.
                unsafe {
                    let mut said = std::mem::zeroed::<libc::utsname>();
                    (libc::uname(&mut said) == 0).then(|| {
                        std::ffi::CStr::from_ptr(said.release.as_ptr())
                            .to_string_lossy()
                            .into_owned()
                    })
                }
            },
            #[cfg(not(target_os = "macos"))]
            kernel: None,
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            // SAFETY: a string of the library's own, which ends and stays.
            glibc: Some(
                unsafe { std::ffi::CStr::from_ptr(libc::gnu_get_libc_version()) }
                    .to_string_lossy()
                    .into_owned(),
            ),
            #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
            glibc: None,
        }
    }
}

/// Whether `has` is `needs` or newer, part by part. One that doesn't read as a version is new enough: nothing is held
/// back on a guess.
fn is_at_least(has: &str, needs: &str) -> bool {
    let parts = |said: &str| -> Option<Vec<u64>> {
        said.split('.').map(|part| part.parse().ok()).collect()
    };
    let (Some(ours), Some(theirs)) = (parts(has), parts(needs)) else {
        return true;
    };
    (0..theirs.len())
        .map(|at| ours.get(at).copied().unwrap_or(0).cmp(&theirs[at]))
        .find(|by| by.is_ne())
        .is_none_or(|by| by.is_gt())
}

/// Whether this computer can run the version the feed has (apps/desktop's runsHere.ts): one that needs a newer system is as
/// if there were none, since put in place it could neither start nor bring the old one back.
pub fn runs_here(feed: &Feed, has: &Has) -> bool {
    let meets = |has: &Option<String>, needs: &Option<String>| match (has, needs) {
        (Some(has), Some(needs)) => is_at_least(has, needs),
        _ => true,
    };
    meets(&has.kernel, &feed.minimum_system_version) && meets(&has.glibc, &feed.minimum_glibc)
}

/// The feed's file name, as electron-updater names it: one for a Mac's two processors and one for Windows, and on Linux
/// one for each processor, with no suffix for x64.
pub fn channel_file(platform: &str, arch: &str) -> String {
    match (platform, arch) {
        ("darwin", _) => "althar-mac.yml".to_owned(),
        ("win32", _) => "althar.yml".to_owned(),
        (_, "x64") => "althar-linux.yml".to_owned(),
        (_, other) => format!("althar-linux-{other}.yml"),
    }
}

/// A feed for testing (`ALTHAR_UPDATE_FEED`), at an address on this computer alone; none for none, or for any other.
pub fn test_feed(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    let rest = value.strip_prefix("http://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if authority.starts_with('[') {
        authority.split_inclusive(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    if !["127.0.0.1", "localhost", "[::1]"].contains(&host) || authority.contains('@') {
        return None;
    }
    // As `URL` says it: a bare host gains its path.
    Some(if rest.contains('/') {
        value.to_owned()
    } else {
        format!("{value}/")
    })
}

/// `name` against the feed's folder `base`, as electron-updater's `newUrlFromBase` resolves a file the feed names: a
/// full URL as it is, else beside the feed.
pub fn resolve(base: &str, name: &str) -> String {
    if name.starts_with("https://") || name.starts_with("http://") {
        return name.to_owned();
    }
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        name.trim_start_matches('/')
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATEST: &str = "version: 0.4.0
files:
  - url: Althar-0.4.0-x86_64.AppImage
    sha512: 0RBUIEnQ1d8cQ8gl6WJZ2v4DyEGJz8iLsMgJ3fNG1Go7Z9cuX3S9HrrSzfOh7ABmWBYcUM9I4TV3lZ8Yty1n9w==
    size: 182337418
    blockMapSize: 191002
  - url: althar_0.4.0_amd64.deb
    sha512: 'c2hh'
    size: 123
path: Althar-0.4.0-x86_64.AppImage
sha512: 0RBUIEnQ1d8cQ8gl6WJZ2v4DyEGJz8iLsMgJ3fNG1Go7Z9cuX3S9HrrSzfOh7ABmWBYcUM9I4TV3lZ8Yty1n9w==
releaseDate: '2026-12-01T10:00:00.000Z'
";

    #[test]
    fn reads_the_feed_electron_builder_writes() {
        let feed = parse(LATEST).unwrap();
        assert_eq!(feed.version, "0.4.0");
        assert_eq!(feed.files.len(), 2);
        assert_eq!(feed.files[0].url, "Althar-0.4.0-x86_64.AppImage");
        assert_eq!(feed.files[0].size, Some(182_337_418));
        assert_eq!(feed.files[1].sha512, "c2hh");
        assert_eq!(
            feed.release_date.as_deref(),
            Some("2026-12-01T10:00:00.000Z")
        );
        assert!(parse("files:\n  - url: a\n").is_err());
        // The older form names one file alone.
        let old = parse("version: '0.3.0'\npath: a.AppImage\nsha512: abc\n").unwrap();
        assert_eq!(
            old.files,
            vec![FeedFile {
                url: "a.AppImage".into(),
                sha512: "abc".into(),
                size: None,
                block_map_size: None,
            }]
        );
    }

    #[test]
    fn takes_a_test_feed_only_on_this_computer() {
        assert_eq!(
            test_feed(Some("http://127.0.0.1:4100/feed/")).as_deref(),
            Some("http://127.0.0.1:4100/feed/")
        );
        assert_eq!(
            test_feed(Some("http://localhost:4100")).as_deref(),
            Some("http://localhost:4100/")
        );
        assert_eq!(
            test_feed(Some("http://[::1]:4100/")).as_deref(),
            Some("http://[::1]:4100/")
        );
        assert_eq!(test_feed(Some("https://127.0.0.1/")), None);
        assert_eq!(test_feed(Some("http://example.com/")), None);
        assert_eq!(test_feed(Some("http://user@127.0.0.1/")), None);
        assert_eq!(test_feed(Some("")), None);
        assert_eq!(test_feed(None), None);
    }

    #[test]
    fn names_the_feed_by_architecture_and_finds_its_files_beside_it() {
        assert_eq!(channel_file("linux", "x64"), "althar-linux.yml");
        assert_eq!(channel_file("linux", "arm64"), "althar-linux-arm64.yml");
        assert_eq!(channel_file("darwin", "arm64"), "althar-mac.yml");
        assert_eq!(channel_file("win32", "x64"), "althar.yml");
        assert_eq!(
            resolve("http://127.0.0.1:4100/feed/", "a.AppImage"),
            "http://127.0.0.1:4100/feed/a.AppImage"
        );
        assert_eq!(
            resolve(
                "https://github.com/AltharIDE/althar/releases/download/v0.4.0/",
                "Althar-0.4.0-x86_64.AppImage"
            ),
            "https://github.com/AltharIDE/althar/releases/download/v0.4.0/Althar-0.4.0-x86_64.AppImage"
        );
        assert_eq!(
            resolve("http://127.0.0.1/feed/", "https://cdn.example/a"),
            "https://cdn.example/a"
        );
    }

    #[test]
    fn a_version_this_computer_cant_run_is_as_if_there_were_none() {
        let said = "version: 2.0.0\npath: a\nsha512: b\nminimumGlibc: '2.36'\nminimumSystemVersion: 22.6.0\n";
        let feed = parse(said).unwrap();
        let runs = |kernel: Option<&str>, glibc: Option<&str>| {
            let has = Has {
                kernel: kernel.map(str::to_owned),
                glibc: glibc.map(str::to_owned),
            };
            runs_here(&feed, &has)
        };
        assert!(runs(None, Some("2.36")) && runs(None, Some("2.39")) && runs(None, Some("3")));
        assert!(!runs(None, Some("2.4")) && !runs(None, Some("2.35")));
        assert!(runs(Some("22.6.0"), None) && runs(Some("23.0"), None));
        assert!(!runs(Some("22.5.9"), None));
        // Not known, or not read as a version, holds nothing back.
        assert!(runs(None, None) && runs(None, Some("musl")));
    }
}
