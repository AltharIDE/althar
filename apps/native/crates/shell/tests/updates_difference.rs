//! An update brought down by its difference (updates/difference.rs), from a server of the test's own: what is fetched, and
//! each way it can go wrong, which brings the whole file down instead.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use althar_shell::updates::install::Installs;
use althar_shell::updates::updater::{Came, Source, Updater};
use althar_shell::updates::{Update, Updating};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use flate2::Compression;
use flate2::write::{DeflateEncoder, GzEncoder};
use serde_json::json;

/// How the server answers a range.
#[derive(Clone, Copy, PartialEq)]
enum Gives {
    Ranges,
    /// The whole file, as one that knows no ranges does.
    Whole,
    /// Another range than was asked for.
    Another,
    /// Half of it, and then the connection is gone.
    Half,
}

struct Server {
    folder: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// Serves the files, each asked for by a name that sends on to where it is, as GitHub's do.
    fn new(files: Vec<(String, Vec<u8>)>, gives: Gives) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let (files, log) = (Arc::new(files), asked.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (files, log) = (files.clone(), log.clone());
                std::thread::spawn(move || while answered(&stream, &files, gives, &log) {});
            }
        });
        Server {
            folder: format!("http://127.0.0.1:{port}/v0.4.0/"),
            asked,
        }
    }

    fn asked(&self, end: &str) -> usize {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|one| one.ends_with(end)).count()
    }
}

/// Answers one request; whether the connection goes on.
fn answered(
    mut stream: &TcpStream,
    files: &[(String, Vec<u8>)],
    gives: Gives,
    log: &Mutex<Vec<String>>,
) -> bool {
    let mut reader = BufReader::new(stream);
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return false;
        }
        if line == "\r\n" {
            break;
        }
        lines.push(line.trim().to_owned());
    }
    let path = lines[0].split(' ').nth(1).unwrap().to_owned();
    let mut say = |head: String, body: &[u8]| {
        let head = format!("HTTP/1.1 {head}\r\n\r\n");
        stream.write_all(head.as_bytes()).is_ok() && stream.write_all(body).is_ok()
    };
    if let Some(name) = path.strip_prefix("/v") {
        // Each release's own folder, whose version its files' names say too.
        let to = name.split_once('/').unwrap().1;
        let head = format!("302 Found\r\nLocation: /store/{to}\r\nContent-Length: 0");
        return say(head, b"");
    }
    let name = path.strip_prefix("/store/").unwrap();
    let range = (lines.iter()).find_map(|line| {
        line.to_ascii_lowercase()
            .strip_prefix("range: bytes=")
            .map(str::to_owned)
    });
    log.lock().unwrap().push(match &range {
        Some(range) => format!("{range} {name}"),
        None => format!("whole {name}"),
    });
    let Some((_, body)) = files.iter().find(|(one, _)| one == name) else {
        return say("404 Not Found\r\nContent-Length: 0".into(), b"");
    };
    let Some(range) = range.filter(|_| gives != Gives::Whole) else {
        return say(format!("200 OK\r\nContent-Length: {}", body.len()), body);
    };
    let (from, to) = range.split_once('-').unwrap();
    let (from, to): (usize, usize) = (from.parse().unwrap(), to.parse().unwrap());
    let part = &body[from..=to];
    let said = from + usize::from(gives == Gives::Another);
    let head = format!(
        "206 Partial Content\r\nContent-Range: bytes {said}-{to}/{}\r\nContent-Length: {}",
        body.len(),
        part.len()
    );
    if gives == Gives::Half {
        say(head, &part[..part.len() / 2]);
        let _ = stream.shutdown(std::net::Shutdown::Both);
        return false;
    }
    say(head, part)
}

/// Bytes no two of which are alike in a row, the same for the same number.
fn block(number: u8, size: usize) -> Vec<u8> {
    let mut state = u32::from(number) + 1;
    (0..size)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        })
        .collect()
}

fn digest(bytes: &[u8]) -> String {
    STANDARD.encode(ring::digest::digest(&ring::digest::SHA512, bytes).as_ref())
}

/// A file of blocks, and its map as electron-builder writes one.
fn made(blocks: &[Vec<u8>]) -> (Vec<u8>, String) {
    let map = json!({ "version": "2", "files": [{
        "name": "file",
        "offset": 0,
        "checksums": blocks.iter().map(|block| digest(block)).collect::<Vec<_>>(),
        "sizes": blocks.iter().map(Vec::len).collect::<Vec<_>>(),
    }] });
    (blocks.concat(), map.to_string())
}

fn gzip(map: &str) -> Vec<u8> {
    let mut packed = GzEncoder::new(Vec::new(), Compression::default());
    packed.write_all(map.as_bytes()).unwrap();
    packed.finish().unwrap()
}

/// An AppImage: its bytes, its map deflated, and how long that is.
fn appimage(blocks: &[Vec<u8>]) -> (Vec<u8>, usize) {
    let (mut file, map) = made(blocks);
    let mut packed = DeflateEncoder::new(Vec::new(), Compression::default());
    packed.write_all(map.as_bytes()).unwrap();
    let packed = packed.finish().unwrap();
    file.extend(&packed);
    file.extend((packed.len() as u32).to_be_bytes());
    (file, packed.len())
}

fn feed(version: &str, name: &str, file: &[u8], more: &str) -> Vec<u8> {
    format!(
        "version: {version}\nfiles:\n  - url: {name}\n    sha512: {}\n    size: {}\n{more}",
        digest(file),
        file.len()
    )
    .into_bytes()
}

const LARGE: usize = 200_000;

fn before() -> Vec<Vec<u8>> {
    vec![block(1, LARGE), block(2, 40_000), block(3, LARGE)]
}

/// The next version: one block of it changed, and one more at its end.
fn after() -> Vec<Vec<u8>> {
    vec![
        block(1, LARGE),
        block(9, 41_000),
        block(3, LARGE),
        block(8, 5_000),
    ]
}
const CHANGED: u64 = 46_000;

/// Checks once, from version 0.3.0: what was found, and how it came down.
fn check(server: &Server, version: &str, cache: &Path, installs: Installs) -> (Update, Vec<Came>) {
    let came: Arc<Mutex<Vec<Came>>> = Arc::default();
    let hears = came.clone();
    let source = Source::Feed(server.folder.clone());
    let updater = Updater::new(source, version, "x64", cache.into(), installs)
        .telling(move |one| hears.lock().unwrap().push(one.clone()));
    let update = Updating::new(Arc::new(updater), |_| {}).check();
    let came = came.lock().unwrap().clone();
    (update, came)
}

fn ready(version: &str) -> Update {
    Update::Ready {
        version: version.into(),
    }
}

/// A folder with the installer of 0.3.0 Windows left in the updater's cache.
fn windows(blocks: &[Vec<u8>]) -> (tempfile::TempDir, PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let cache = home.path().join("cache");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("installer.exe"), blocks.concat()).unwrap();
    (home, cache)
}

/// The release of 0.4.0 for Windows, its map and the one of 0.3.0's as given.
fn release(old_map: Vec<u8>, new_map: Vec<u8>) -> Vec<(String, Vec<u8>)> {
    let file = after().concat();
    let name = "Althar-0.4.0-x64-setup.exe";
    vec![
        ("latest.yml".into(), feed("0.4.0", name, &file, "")),
        (name.into(), file),
        (format!("{name}.blockmap"), new_map),
        ("Althar-0.3.0-x64-setup.exe.blockmap".into(), old_map),
    ]
}

#[test]
fn an_appimage_fetches_only_what_the_one_that_runs_lacks() {
    let home = tempfile::tempdir().unwrap();
    let running = home.path().join("Althar.AppImage");
    fs::write(&running, appimage(&before()).0).unwrap();
    let (file, long) = appimage(&after());
    let name = "Althar-0.4.0.AppImage";
    // The feed may say how long the map is, or leave it to the file.
    for (more, last) in [
        (format!("    blockMapSize: {long}\n"), 0),
        (String::new(), 4),
    ] {
        let server = Server::new(
            vec![
                ("latest-linux.yml".into(), feed("0.4.0", name, &file, &more)),
                (name.into(), file.clone()),
            ],
            Gives::Ranges,
        );
        let cache = home.path().join(format!("cache{last}"));
        let installs = Installs::AppImage {
            running: running.clone(),
        };
        let (update, came) = check(&server, "0.3.0", &cache, installs);
        assert_eq!(update, ready("0.4.0"));
        assert_eq!(
            came,
            [Came {
                fetched: CHANGED + long as u64 + 4 + last,
                whole: None
            }]
        );
        assert_eq!(fs::read(cache.join("pending").join(name)).unwrap(), file);
        assert_eq!(server.asked(&format!("whole {name}")), 0);
    }
    // The one that runs is as it was, until it is replaced.
    assert_eq!(fs::read(&running).unwrap(), appimage(&before()).0);
}

#[test]
fn an_installer_is_told_from_the_last_ones_and_its_map_is_kept_for_the_next() {
    let (_home, cache) = windows(&before());
    let (_, old) = made(&before());
    let (file, new) = made(&after());
    let server = Server::new(release(gzip(&old), gzip(&new)), Gives::Ranges);
    let (update, came) = check(&server, "0.3.0", &cache, Installs::Setup);
    assert_eq!(update, ready("0.4.0"));
    let difference = Came {
        fetched: CHANGED,
        whole: None,
    };
    assert_eq!(came, std::slice::from_ref(&difference));
    let name = "Althar-0.4.0-x64-setup.exe";
    assert_eq!(fs::read(cache.join("pending").join(name)).unwrap(), file);
    assert_eq!(
        fs::read(cache.join("current.blockmap")).unwrap(),
        gzip(&new)
    );

    // Installed, the installer leaves itself there; back to 0.3.0's bytes, the next is told by the map kept.
    fs::write(cache.join("installer.exe"), &file).unwrap();
    let next = before().concat();
    let name = "Althar-0.5.0-x64-setup.exe";
    let server = Server::new(
        vec![
            ("latest.yml".into(), feed("0.5.0", name, &next, "")),
            (name.into(), next.clone()),
            (format!("{name}.blockmap"), gzip(&old)),
        ],
        Gives::Ranges,
    );
    let (update, came) = check(&server, "0.4.0", &cache, Installs::Setup);
    assert_eq!(update, ready("0.5.0"));
    assert_eq!((came[0].fetched, &came[0].whole), (40_000, &None));
    assert_eq!(fs::read(cache.join("pending").join(name)).unwrap(), next);
    assert_eq!(server.asked("0.4.0-x64-setup.exe.blockmap"), 0);
}

#[test]
fn a_macs_zip_is_kept_and_the_next_is_told_from_it() {
    let home = tempfile::tempdir().unwrap();
    let cache = home.path().join("cache");
    let app = home.path().join("Applications/Althar.app");
    fs::create_dir_all(&app).unwrap();
    let release = |version: &str, blocks: &[Vec<u8>]| {
        let (file, map) = made(blocks);
        let name = format!("Althar-{version}-x64-mac.zip");
        vec![
            ("latest-mac.yml".to_owned(), feed(version, &name, &file, "")),
            (format!("{name}.blockmap"), gzip(&map)),
            (name, file),
        ]
    };
    let mut take = |files, version: &str| {
        let server = Server::new(files, Gives::Ranges);
        let installs = Installs::App {
            running: app.clone(),
        };
        // No app is in these, so none is ever ready: the bytes are what is looked at.
        let (update, came) = check(&server, version, &cache, installs);
        assert!(matches!(update, Update::Failed { .. }), "{update:?}");
        came[0].clone()
    };
    // The first update has nothing to be told from.
    let first = take(release("0.3.5", &before()), "0.3.0");
    assert_eq!(first.fetched, before().concat().len() as u64);
    assert!(first.whole.is_some());
    assert_eq!(
        fs::read(cache.join("update.zip")).unwrap(),
        before().concat()
    );
    // The next is told from it, by the map its own release has.
    let mut files = release("0.4.0", &after());
    files.extend(release("0.3.5", &before()).drain(1..2));
    let next = take(files, "0.3.5");
    assert_eq!((next.fetched, next.whole), (CHANGED, None));
    assert_eq!(
        fs::read(cache.join("update.zip")).unwrap(),
        after().concat()
    );
}

/// What comes of an update where something is wrong: the whole of it, right, and why.
fn whole_after(server: &Server, cache: &Path) -> String {
    let (update, came) = check(server, "0.3.0", cache, Installs::Setup);
    assert_eq!(update, ready("0.4.0"));
    let file = after().concat();
    let name = "Althar-0.4.0-x64-setup.exe";
    assert_eq!(fs::read(cache.join("pending").join(name)).unwrap(), file);
    assert_eq!(came[0].fetched, file.len() as u64);
    assert_eq!(server.asked(&format!("whole {name}")), 1);
    assert!(!cache.join("current.blockmap").exists());
    came[0].whole.clone().unwrap()
}

#[test]
fn a_server_that_gives_no_ranges_or_others_or_goes_away_gives_the_whole() {
    let maps = || (gzip(&made(&before()).1), gzip(&made(&after()).1));
    for (gives, why) in [
        (Gives::Whole, "gave no range (200 OK, none)"),
        (Gives::Another, "gave no range (206 Partial Content"),
        (Gives::Half, ""),
    ] {
        let (_home, cache) = windows(&before());
        let (old, new) = maps();
        let said = whole_after(&Server::new(release(old, new), gives), &cache);
        assert!(said.contains(why), "{said}");
    }
}

#[test]
fn a_map_that_is_wrong_gives_the_whole() {
    let old = made(&before()).1;
    let new = made(&after()).1;
    // Says a block changed is one that is here.
    let changed = digest(&block(9, 41_000));
    let here = new.replace(&changed, &digest(&block(3, LARGE)));
    let mut lies = before();
    lies[1] = block(9, 41_000);
    let (mistaken, _) = made(&lies);
    for (old, new, installer, why) in [
        (b"not a map".to_vec(), gzip(&new), before().concat(), ""),
        (gzip(&old), b"not a map".to_vec(), before().concat(), ""),
        (gzip(&old), gzip("{}"), before().concat(), "isn't one"),
        // The update's map is of another file.
        (
            gzip(&old),
            gzip(&old),
            before().concat(),
            "the update isn't what its map says",
        ),
        // The installer here isn't the one the map is of: by its length, and by its bytes alone.
        (
            gzip(&old),
            gzip(&new),
            mistaken,
            "the file here isn't what its map says",
        ),
        (
            gzip(&old),
            gzip(&new),
            vec![7; before().concat().len()],
            "isn't the update",
        ),
        // A digest of another length is another block: fetched, not mistaken for the one here.
        (gzip(&old), gzip("[]"), before().concat(), ""),
    ] {
        let (_home, cache) = windows(&[installer]);
        let server = Server::new(release(old, new), Gives::Ranges);
        let said = whole_after(&server, &cache);
        assert!(said.contains(why), "{said}, not {why}");
    }
    // One digest said twice, for blocks of two lengths, misleads nothing.
    let (_home, cache) = windows(&before());
    let server = Server::new(release(gzip(&old), gzip(&here)), Gives::Ranges);
    let (update, came) = check(&server, "0.3.0", &cache, Installs::Setup);
    assert_eq!((update, came[0].fetched), (ready("0.4.0"), CHANGED));
}

#[test]
fn nothing_here_to_tell_it_from_gives_the_whole() {
    let home = tempfile::tempdir().unwrap();
    let maps = release(gzip(&made(&before()).1), gzip(&made(&after()).1));
    let server = Server::new(maps, Gives::Ranges);
    let said = whole_after(&server, &home.path().join("cache"));
    assert!(said.contains("nothing to tell it from"), "{said}");
    // All of it new: asked for in one, not in pieces.
    let (_other, cache) = windows(&[block(5, 1000)]);
    let maps = release(gzip(&made(&[block(5, 1000)]).1), gzip(&made(&after()).1));
    let said = whole_after(&Server::new(maps, Gives::Ranges), &cache);
    assert!(said.contains("nothing of it is here"), "{said}");
}
