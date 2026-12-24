//! CEF's first-use download against a server of the test's own: progress told, a download cut short resumed with a
//! range, an archive that isn't the one pinned thrown away, and what is unpacked kept for the next launch.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use althar_web::install::{Installer, Pin, State, Why};
use sha2::{Digest, Sha256};

/// A CEF archive in miniature: what is under `Release` and `Resources`, and a header that must be left out.
fn archive() -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (path, body) in [
        ("cef_binary_x/Release/libcef.so", &b"the library"[..]),
        ("cef_binary_x/Resources/locales/en-US.pak", &b"words"[..]),
        ("cef_binary_x/include/cef_app.h", &b"header"[..]),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_size(body.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, path, body).unwrap();
    }
    let tar = tar.into_inner().unwrap();
    let mut out = Vec::new();
    let mut encoder = bzip2::read::BzEncoder::new(&tar[..], bzip2::Compression::best());
    encoder.read_to_end(&mut out).unwrap();
    // Long enough that a cut part way is part way.
    out
}

/// Serves `body` at any path, honouring a range; the first `cut` answers stop after half the body.
fn serve(
    body: Vec<u8>,
    cut: usize,
) -> (String, Arc<AtomicUsize>, Arc<std::sync::Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let served = Arc::new(AtomicUsize::new(0));
    let ranges = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (count, seen) = (served.clone(), ranges.clone());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut from = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(range) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                    seen.lock().unwrap().push(range.trim().to_owned());
                    from = range.trim().trim_end_matches('-').parse().unwrap();
                }
            }
            let n = count.fetch_add(1, Ordering::SeqCst);
            let rest = &body[from.min(body.len())..];
            let status = if from > 0 {
                "206 Partial Content"
            } else {
                "200 OK"
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                rest.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let send = if n < cut {
                &rest[..rest.len() / 2]
            } else {
                rest
            };
            let _ = stream.write_all(send);
            let _ = stream.flush();
        }
    });
    (address, served, ranges)
}

fn installer(data: &Path, cdn: String, body: &[u8], sha256: Option<&str>) -> Installer {
    let sha = sha256.map(str::to_owned).unwrap_or_else(|| {
        Sha256::digest(body)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    });
    Installer {
        data: data.to_owned(),
        pin: Pin {
            platform: "linux64",
            size: body.len() as u64,
            sha256: Box::leak(sha.into_boxed_str()),
        },
        cdn,
        agent: ureq::Agent::new_with_defaults(),
    }
}

#[test]
fn a_download_cut_short_is_resumed_and_what_is_unpacked_is_kept() {
    let body = archive();
    let (cdn, served, ranges) = serve(body.clone(), 1);
    let data = tempfile::tempdir().unwrap();
    let installer = installer(data.path(), cdn, &body, None);
    let mut states = Vec::new();
    let first = installer.install(&mut |state| states.push(state));
    assert!(matches!(first, Err(Why::Network(_))), "{first:?}");
    assert!(matches!(
        states.last(),
        Some(State::Failed(Why::Network(_)))
    ));
    assert!(
        states
            .iter()
            .any(|state| matches!(state, State::Downloading { got, .. } if *got > 0))
    );

    let mut states = Vec::new();
    let dir = installer.install(&mut |state| states.push(state)).unwrap();
    assert_eq!(
        ranges.lock().unwrap().as_slice(),
        [format!("{}-", body.len() / 2)],
        "the second asks for the rest"
    );
    let resumed = states.iter().find_map(|state| match state {
        State::Downloading { got, .. } => Some(*got),
        _ => None,
    });
    assert_eq!(
        resumed,
        Some(body.len() as u64 / 2),
        "starts where it stopped"
    );
    assert!(
        states.contains(&State::Checking)
            && (states.iter()).any(|state| matches!(state, State::Unpacking { .. }))
    );
    assert_eq!(states.last(), Some(&State::Ready { dir: dir.clone() }));
    assert_eq!(
        std::fs::read(dir.join("libcef.so")).unwrap(),
        b"the library"
    );
    assert_eq!(
        std::fs::read(dir.join("locales/en-US.pak")).unwrap(),
        b"words"
    );
    assert!(!dir.join("cef_app.h").exists() && !dir.join("include").exists());

    // Kept: the next launch fetches nothing.
    let before = served.load(Ordering::SeqCst);
    assert_eq!(installer.install(&mut |_| ()).unwrap(), dir);
    assert_eq!(served.load(Ordering::SeqCst), before);
    assert_eq!(installer.installed(), Some(dir));
}

#[test]
fn an_archive_that_is_not_the_one_pinned_is_thrown_away() {
    let body = archive();
    let (cdn, served, _) = serve(body.clone(), 0);
    let data = tempfile::tempdir().unwrap();
    let wrong = "0".repeat(64);
    let installer = installer(data.path(), cdn, &body, Some(&wrong));
    let mut states = Vec::new();
    assert_eq!(
        installer.install(&mut |state| states.push(state)),
        Err(Why::Checksum)
    );
    assert_eq!(states.last(), Some(&State::Failed(Why::Checksum)));
    assert_eq!(installer.installed(), None);
    // It was tried again once by itself, whole, with nothing kept to resume from; the next try does the same.
    assert_eq!(served.load(Ordering::SeqCst), 2);
    assert_eq!(installer.install(&mut |_| ()), Err(Why::Checksum));
    assert_eq!(served.load(Ordering::SeqCst), 4);
}

#[test]
fn a_server_that_cannot_be_reached_is_said() {
    let data = tempfile::tempdir().unwrap();
    let installer = installer(data.path(), "http://127.0.0.1:9".into(), b"x", None);
    assert!(matches!(
        installer.install(&mut |_| ()),
        Err(Why::Network(_))
    ));
}

/// A file opened while the first still fetches it waits for that one, told as it is told: they never write over each other.
#[test]
fn several_that_ask_at_once_fetch_it_once_and_each_hears_how_it_goes() {
    let body = archive();
    let (cdn, served, _) = serve(body.clone(), 0);
    let data = tempfile::tempdir().unwrap();
    let together = Arc::new(std::sync::Barrier::new(4));
    let asking: Vec<_> = (0..4)
        .map(|_| {
            let installer = installer(data.path(), cdn.clone(), &body, None);
            let together = together.clone();
            thread::spawn(move || {
                let mut last = State::Absent;
                together.wait();
                let done = installer.install(&mut |state| last = state);
                (done, last)
            })
        })
        .collect();
    for one in asking {
        let (done, last) = one.join().unwrap();
        let dir = done.expect("it is there");
        assert_eq!(last, State::Ready { dir });
    }
    assert_eq!(served.load(Ordering::SeqCst), 1);
}

/// Another Althar on the same folder has it: this one says how far that download has come, and starts none of its own
/// until the other lets go.
#[test]
fn waits_for_another_althar_that_is_fetching_it() {
    let body = archive();
    let (cdn, served, _) = serve(body.clone(), 0);
    let data = tempfile::tempdir().unwrap();
    let here = installer(data.path(), cdn, &body, None);
    let part = part_of(&here);
    std::fs::create_dir_all(part.parent().unwrap()).unwrap();
    std::fs::write(&part, &body[..body.len() / 2]).unwrap();
    let other = std::fs::File::create(part.with_extension("lock")).unwrap();
    other.lock().unwrap();
    let (tells, hears) = std::sync::mpsc::channel();
    let asking = thread::spawn(move || {
        here.install(&mut |state| {
            let _ = tells.send(state);
        })
    });
    let (got, total) = (body.len() as u64 / 2, body.len() as u64);
    assert_eq!(hears.recv().unwrap(), State::Downloading { got, total });
    assert_eq!(served.load(Ordering::SeqCst), 0);
    // It quit part way: what it left is carried on from.
    other.unlock().unwrap();
    assert!(asking.join().unwrap().is_ok());
    assert_eq!(served.load(Ordering::SeqCst), 1);
}

/// What a quit left spoiled is thrown away once it fails its checksum, and the whole fetched again.
#[test]
fn a_part_left_spoiled_is_fetched_again_by_itself() {
    let body = archive();
    let (cdn, served, _) = serve(body.clone(), 0);
    let data = tempfile::tempdir().unwrap();
    let installer = installer(data.path(), cdn, &body, None);
    let part = part_of(&installer);
    std::fs::create_dir_all(part.parent().unwrap()).unwrap();
    std::fs::write(&part, vec![0; body.len() / 2]).unwrap();
    assert!(installer.install(&mut |_| ()).is_ok());
    assert_eq!(served.load(Ordering::SeqCst), 2);
    assert!(!part.exists());
}

/// Where its archive is while it is fetched.
fn part_of(installer: &Installer) -> std::path::PathBuf {
    let name = installer.dir().file_name().unwrap().to_owned();
    (installer.dir()).with_file_name(format!("{}.tar.bz2.part", name.to_string_lossy()))
}

#[test]
fn an_earlier_versions_engine_goes_once_this_ones_is_there() {
    let body = archive();
    let (cdn, _, _) = serve(body.clone(), 0);
    let data = tempfile::tempdir().unwrap();
    let installer = installer(data.path(), cdn, &body, None);
    let web = data.path().join("web");
    let (old, cache) = (web.join("cef-1.2.3-linux64"), web.join("cache"));
    std::fs::create_dir_all(old.join("locales")).unwrap();
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(web.join("cef-1.2.3-linux64.tar.bz2.part"), "half").unwrap();
    // Not before this one's is there: it may be what a download that failed leaves to be tried again.
    installer.sweep();
    assert!(old.is_dir());
    let dir = installer.install(&mut |_| ()).unwrap();
    installer.sweep();
    assert!(dir.is_dir() && cache.is_dir());
    assert!(!old.exists() && !web.join("cef-1.2.3-linux64.tar.bz2.part").exists());
}
