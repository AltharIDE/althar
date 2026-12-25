//! The helper, live: a page opened through the app's end ([`althar_web::web::Web`]), drawn into shared memory, clicked
//! and typed into through the protocol, driven over CEF's DevTools API as the runtime's tools drive a page, and shot
//! and printed offscreen. It needs CEF unpacked where `ALTHAR_CEF_DIR` says (the `install_cef` example puts it there),
//! and is skipped, saying so, where it isn't.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use althar_web::protocol::{Button, DragKind, FromHelper, KeyKind, MouseKind, Purpose, ToHelper};
use althar_web::web::{Opening, PageEvent, Web};
use base64::Engine;
use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(30);

fn cef() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("ALTHAR_CEF_DIR")?);
    dir.join(if cfg!(windows) {
        "libcef.dll"
    } else if cfg!(target_os = "macos") {
        "Chromium Embedded Framework.framework/Chromium Embedded Framework"
    } else {
        "libcef.so"
    })
    .exists()
    .then_some(dir)
}

/// The helper: the one cargo built, or the copy `ALTHAR_WEB_HELPER` names, laid out as a package lays it out (in a
/// folder that holds no CEF on Windows, in its app bundles on macOS).
fn helper() -> PathBuf {
    std::env::var_os("ALTHAR_WEB_HELPER")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_althar-web-helper")))
}

const PAGE: &str = "<html><head><title>Before</title></head><body style='margin:0;background:#e8f0ff'>\
<input id=field style='position:absolute;left:20px;top:20px;width:200px;height:30px;font-size:18px'>\
<button id=go style='position:absolute;left:20px;top:80px;width:120px;height:40px' \
onclick=\"document.title='Clicked '+document.getElementById('field').value\">Go</button>\
<p style='position:absolute;top:140px;left:20px;font:24px sans-serif'>A page beside a conversation</p></body></html>";

fn wait_for(
    events: &mpsc::Receiver<PageEvent>,
    what: &str,
    mut found: impl FnMut(&PageEvent) -> bool,
) -> PageEvent {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        if let Ok(event) = events.recv_timeout(Duration::from_millis(100)) {
            if std::env::var_os("ALTHAR_WEB_DEBUG").is_some()
                && !matches!(event, PageEvent::Frame { .. })
            {
                eprintln!("heard {event:?}");
            }
            if found(&event) {
                return event;
            }
        }
    }
    panic!("no {what} within {WAIT:?}");
}

/// Waits until the page takes a press: one sent before the page has drawn what it hit-tests against lands nowhere
/// (sooner on Linux than on macOS and Windows). An empty place is pressed until the page counts it.
fn until_it_takes_a_press(web: &Web, page: althar_web::protocol::PageId, x: f32, y: f32) {
    let devtools = web.devtools(page).unwrap();
    let evaluate = |script: &str| {
        devtools
            .call(
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true }),
                WAIT,
            )
            .map(|answer| answer["result"]["value"].clone())
    };
    let _ = evaluate(
        "window.__pressed = 0; addEventListener('mousedown', () => window.__pressed++, true)",
    );
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        for kind in [MouseKind::Move, MouseKind::Down, MouseKind::Up] {
            web.send(ToHelper::Mouse {
                page,
                kind,
                x,
                y,
                button: Some(Button::Left),
                clicks: 1,
                modifiers: 0,
            });
        }
        std::thread::sleep(Duration::from_millis(100));
        if evaluate("window.__pressed")
            .ok()
            .and_then(|pressed| pressed.as_u64())
            .is_some_and(|pressed| pressed > 0)
        {
            return;
        }
    }
    panic!("the page took no press within {WAIT:?}");
}

/// Every process under `root`, by its command line.
#[cfg(target_os = "linux")]
fn under(root: u32) -> Vec<(u32, String)> {
    let mut found: Vec<(u32, String)> = Vec::new();
    let mut parents = vec![root];
    while let Some(parent) = parents.pop() {
        let children = std::fs::read_dir(format!("/proc/{parent}/task"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|thread| std::fs::read_to_string(thread.path().join("children")).ok())
            .flat_map(|said| {
                said.split_whitespace()
                    .filter_map(|pid| pid.parse::<u32>().ok())
                    .collect::<Vec<_>>()
            });
        for child in children {
            let command = std::fs::read(format!("/proc/{child}/cmdline")).unwrap_or_default();
            found.push((child, String::from_utf8_lossy(&command).replace('\0', " ")));
            parents.push(child);
        }
    }
    found
}

/// On a Mac each renderer shut itself in as it started, as the system says of it.
#[cfg(target_os = "macos")]
#[test]
fn a_page_runs_in_chromiums_sandbox() {
    unsafe extern "C" {
        /// Whether the process is in a sandbox (libsandbox's, which has no header): with no operation asked about, 1
        /// where it is in any.
        fn sandbox_check(pid: i32, operation: *const std::ffi::c_char, kind: i32, ...) -> i32;
    }
    let Some(cef) = cef() else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let cache = tempfile::tempdir().unwrap();
    let web = Web::new(
        helper(),
        cache.path().into(),
        format!("live-sandbox-{}", std::process::id()),
    );
    web.set_cef(cef);
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: "data:text/html,<p>Kept in".into(),
                width: 200,
                height: 100,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: Some("task-sandbox".into()),
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    wait_for(&events, "frame", |event| {
        matches!(event, PageEvent::Frame { .. })
    });
    let said = std::process::Command::new("ps")
        .args(["-axo", "pid=,ppid=,command="])
        .output()
        .unwrap();
    let processes: Vec<(i32, i32, String)> = String::from_utf8_lossy(&said.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let (pid, parent) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
            Some((pid, parent, parts.collect::<Vec<_>>().join(" ")))
        })
        .collect();
    let own = std::process::id() as i32;
    let renderers: Vec<&(i32, i32, String)> = processes
        .iter()
        .filter(|(_, parent, command)| {
            command.contains("--type=renderer")
                && processes
                    .iter()
                    .any(|(pid, of, _)| pid == parent && *of == own)
        })
        .collect();
    assert!(!renderers.is_empty(), "no renderer among {processes:?}");
    for (pid, _, command) in renderers {
        // SAFETY: with no operation named, nothing more is read of the call's arguments.
        let kept = unsafe { sandbox_check(*pid, std::ptr::null(), 0) };
        assert_eq!(kept, 1, "a renderer runs outside it: {command}");
    }
    web.close(page);
}

/// On Windows Chromium gives each renderer a token at the system's lowest level of trust, which nothing of the person's
/// lets in: as the package has the helper, started by CEF's own program (`ALTHAR_WEB_SANDBOX=1`).
#[cfg(windows)]
#[test]
fn a_page_runs_in_chromiums_sandbox_as_packaged() {
    let Some(cef) = cef() else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    if std::env::var_os("ALTHAR_WEB_SANDBOX").is_none() {
        eprintln!("skipped: ALTHAR_WEB_SANDBOX doesn't say the helper is the packaged one");
        return;
    }
    let cache = tempfile::tempdir().unwrap();
    let web = Web::new(
        helper(),
        cache.path().into(),
        format!("live-sandbox-{}", std::process::id()),
    );
    web.set_cef(cef);
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: "data:text/html,<p>Kept in".into(),
                width: 200,
                height: 100,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: Some("task-sandbox".into()),
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    wait_for(&events, "frame", |event| {
        matches!(event, PageEvent::Frame { .. })
    });
    let trust: Vec<(u32, Option<u32>)> = integrity::under(std::process::id())
        .into_iter()
        .map(|pid| (pid, integrity::of(pid)))
        .collect();
    if !trust.iter().any(|(_, level)| *level == Some(0)) {
        let lines = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Get-CimInstance Win32_Process -Filter \"Name='althar-web-helper.exe'\" | ForEach-Object { \"$($_.ProcessId) of $($_.ParentProcessId): $($_.CommandLine)\" }",
            ])
            .output()
            .map(|said| String::from_utf8_lossy(&said.stdout).into_owned());
        panic!("no process of the page's is untrusted: {trust:?}, of {lines:?}");
    }
    web.close(page);
}

/// How far Windows trusts a process: its token's integrity level, 0 where it is untrusted, 0x2000 as a person starts it.
#[cfg(windows)]
mod integrity {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
        TOKEN_QUERY, TokenIntegrityLevel,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    /// Every process under `root`.
    pub fn under(root: u32) -> Vec<u32> {
        let mut all: Vec<(u32, u32)> = Vec::new();
        // SAFETY: the entry says its own size, and the snapshot is closed once read.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            assert_ne!(snapshot, INVALID_HANDLE_VALUE);
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snapshot, &mut entry);
            while more != 0 {
                all.push((entry.th32ProcessID, entry.th32ParentProcessID));
                more = Process32NextW(snapshot, &mut entry);
            }
            CloseHandle(snapshot);
        }
        let mut found = vec![root];
        let mut at = 0;
        while at < found.len() {
            let parent = found[at];
            for (pid, of) in &all {
                if *of == parent && !found.contains(pid) {
                    found.push(*pid);
                }
            }
            at += 1;
        }
        found.split_off(1)
    }

    pub fn of(pid: u32) -> Option<u32> {
        // SAFETY: every handle is closed, and the label is read from a buffer aligned and as long as Windows said it filled.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut token: HANDLE = std::ptr::null_mut();
            let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
            CloseHandle(process);
            if opened == 0 {
                return None;
            }
            let mut label = [0u64; 16];
            let mut length = 0;
            let read = GetTokenInformation(
                token,
                TokenIntegrityLevel,
                label.as_mut_ptr().cast(),
                size_of_val(&label) as u32,
                &mut length,
            );
            CloseHandle(token);
            if read == 0 {
                return None;
            }
            let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
            let last = u32::from(*GetSidSubAuthorityCount(sid)).checked_sub(1)?;
            Some(*GetSidSubAuthority(sid, last))
        }
    }
}

/// One page takes the helper's own process and six of Chromium's (two it starts others from, one inside the sandbox, one
/// that draws, the network's, the page's): none kept ready for a page that may come, and none for Chrome's own
/// extensions, whose pages no one sees. In Chromium's sandbox it takes two more, the sandbox's own: a second to start pages
/// from, in namespaces of its own, and one that opens for the one that draws the few files it may read.
#[cfg(target_os = "linux")]
#[test]
fn a_page_takes_no_process_it_has_no_use_for() {
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("live-processes", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: serve("<p>One page"),
                width: 200,
                height: 100,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: Some("task-processes".into()),
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    wait_for(&events, "frame", |event| {
        matches!(event, PageEvent::Frame { .. })
    });
    // Those Chromium starts for later come a moment after the page, and stay: what is kept is what is there at the end and
    // has been for a while. One it only starts something with, or that drew the empty page before this one, goes by itself,
    // later where other tests run beside this one.
    let settled = Instant::now() + Duration::from_secs(10);
    let mut seen = std::collections::HashMap::new();
    let mut kept = Vec::new();
    while Instant::now() < settled {
        let now = under(web.helper_id().expect("the helper"));
        seen.retain(|id, _| now.iter().any(|(there, _)| there == id));
        kept = (now.into_iter())
            .map(|(id, command)| (id, *seen.entry(id).or_insert_with(Instant::now), command))
            .filter(|(_, since, _)| since.elapsed() > Duration::from_secs(3))
            .map(|(id, since, command)| (id, since.elapsed(), command))
            .collect();
        std::thread::sleep(Duration::from_millis(100));
    }
    // Under a filter of the calls it may make (seccomp's mode 2), one is in the sandbox.
    let shut_in = kept.iter().any(|(id, ..)| {
        std::fs::read_to_string(format!("/proc/{id}/status")).is_ok_and(|status| {
            (status.lines()).any(|line| line.starts_with("Seccomp:") && line.ends_with('2'))
        })
    });
    let own = if shut_in { 8 } else { 6 };
    assert!(kept.len() <= own, "{} for {own}: {kept:#?}", kept.len());
    web.close(page);
    web.stop();
}

/// What a page runs is in Chromium's sandbox, as Electron's was: its renderer under a filter of the system calls it may
/// make, in namespaces of its own, where it finds no other process. `ALTHAR_WEB_SANDBOX=1` says this system allows it,
/// so a run where it should be there fails without it.
#[cfg(target_os = "linux")]
#[test]
fn a_page_runs_in_chromiums_sandbox_where_the_system_allows_one() {
    let Some(cef) = cef() else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    if std::env::var_os("ALTHAR_WEB_SANDBOX").is_none() {
        eprintln!("skipped: ALTHAR_WEB_SANDBOX doesn't say this system allows one");
        return;
    }
    let cache = tempfile::tempdir().unwrap();
    let web = Web::new(
        helper(),
        cache.path().into(),
        format!("live-sandbox-{}", std::process::id()),
    );
    web.set_cef(cef);
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: "data:text/html,<p>Kept in".into(),
                width: 200,
                height: 100,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: Some("task-sandbox".into()),
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    wait_for(&events, "frame", |event| {
        matches!(event, PageEvent::Frame { .. })
    });
    // The other tests' helpers are this process's children too: this one's is known by its cache.
    let helper = under(std::process::id())
        .into_iter()
        .find(|(pid, _)| {
            std::fs::read(format!("/proc/{pid}/environ")).is_ok_and(|environ| {
                String::from_utf8_lossy(&environ)
                    .contains(&format!("ALTHAR_WEB_CACHE={}", cache.path().display()))
            })
        })
        .expect("the helper")
        .0;
    // Chromium forks its renderers from a process it keeps ready in the sandbox (its zygote's child there), whose
    // command line they keep: the helper starts another for what runs without one.
    let renderers = || -> Vec<u32> {
        under(helper)
            .into_iter()
            .filter(|(_, command)| {
                command.contains("--type=zygote") && !command.contains("--no-zygote-sandbox")
            })
            .flat_map(|(zygote, _)| under(zygote))
            .flat_map(|(inside, _)| under(inside))
            .map(|(pid, _)| pid)
            .collect::<std::collections::BTreeSet<u32>>()
            .into_iter()
            .collect()
    };
    let status = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/status"));
    let field = |status: &str, name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    // One just forked, ahead of the next page, takes its filter a moment after.
    let by = Instant::now() + WAIT;
    let kept = loop {
        let all: Vec<(u32, String)> = renderers()
            .into_iter()
            .filter_map(|pid| Some((pid, status(pid).ok()?)))
            .collect();
        if !all.is_empty()
            && all
                .iter()
                .all(|(_, status)| field(status, "Seccomp:") == "2")
        {
            break all;
        }
        assert!(
            Instant::now() < by,
            "its renderers aren't sandboxed: {all:?} of {:?}",
            under(helper)
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    let own = std::fs::read_link("/proc/self/ns/user").unwrap();
    for (renderer, status) in kept {
        // Its number among the processes it can see, after the one it has here.
        assert!(
            field(&status, "NSpid:").split_whitespace().count() > 1,
            "it sees every process here: {status}"
        );
        if let Ok(theirs) = std::fs::read_link(format!("/proc/{renderer}/ns/user")) {
            assert_ne!(theirs, own);
        }
    }
    web.close(page);
}

#[test]
fn a_page_takes_the_mouse_and_keys_and_is_driven_shot_and_printed() {
    let Some(cef) = cef() else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let cache = tempfile::tempdir().unwrap();
    let web = Web::new(
        helper(),
        cache.path().into(),
        format!("live-{}", std::process::id()),
    );
    web.set_cef(cef);
    let (tell, events) = mpsc::channel();
    let started = Instant::now();
    let url = format!(
        "data:text/html,{}",
        PAGE.replace('#', "%23").replace(' ', "%20")
    );
    let page = web
        .open(
            Opening {
                url,
                width: 400,
                height: 240,
                scale: 2.0,
                purpose: Purpose::Beside,
                profile: Some("task-live".into()),
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    assert!(web.running());
    let PageEvent::Frame {
        width,
        height,
        pixels,
    } = wait_for(&events, "frame", |event| {
        matches!(event, PageEvent::Frame { .. })
    })
    else {
        unreachable!()
    };
    eprintln!("first frame after {:?}", started.elapsed());
    assert_eq!((width, height), (800, 480), "drawn at scale 2");
    assert_eq!(pixels.len(), 800 * 480 * 4);

    let devtools = web.devtools(page).unwrap();
    let evaluate = |script: &str| {
        devtools
            .call(
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true }),
                WAIT,
            )
            .map(|answer| answer["result"]["value"].clone())
    };
    // Wait for the page's own content, then click the field and type into it as a person would, through the protocol.
    let deadline = Instant::now() + WAIT;
    while evaluate("document.readyState").unwrap() != "complete" && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let click = |x: f32, y: f32| {
        for kind in [MouseKind::Move, MouseKind::Down, MouseKind::Up] {
            web.send(ToHelper::Mouse {
                page,
                kind,
                x,
                y,
                button: Some(Button::Left),
                clicks: 1,
                modifiers: 0,
            });
        }
    };
    web.send(ToHelper::Focus {
        page,
        focused: true,
    });
    // A click before the page has drawn what it hit-tests against lands nowhere: clicked until the field has focus.
    let deadline = Instant::now() + WAIT;
    while evaluate("document.activeElement && document.activeElement.id").unwrap() != "field"
        && Instant::now() < deadline
    {
        click(100.0, 35.0);
        std::thread::sleep(Duration::from_millis(100));
    }
    for character in "hi".chars() {
        let key_code = character.to_ascii_uppercase() as i32;
        web.send(ToHelper::Key {
            page,
            kind: KeyKind::Down,
            key_code,
            native: 0,
            character: Some(character),
            modifiers: 0,
        });
        web.send(ToHelper::Key {
            page,
            kind: KeyKind::Char,
            key_code,
            native: 0,
            character: Some(character),
            modifiers: 0,
        });
        web.send(ToHelper::Key {
            page,
            kind: KeyKind::Up,
            key_code,
            native: 0,
            character: Some(character),
            modifiers: 0,
        });
    }
    let deadline = Instant::now() + WAIT;
    while evaluate("document.getElementById('field').value").unwrap() != "hi"
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        evaluate("document.getElementById('field').value").unwrap(),
        "hi",
        "typed through the protocol"
    );
    click(80.0, 100.0);
    wait_for(
        &events,
        "title",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "Clicked hi"),
    );

    // A wheel and the page scrolls (a page taller than its view).
    evaluate("document.body.style.height='3000px'").unwrap();
    // Scrolling is hit-tested against what was last drawn: the pointer goes there first, and the wheel turns until it
    // takes (the taller page's first frame may not be drawn yet).
    web.send(ToHelper::Mouse {
        page,
        kind: MouseKind::Move,
        x: 200.0,
        y: 200.0,
        button: None,
        clicks: 0,
        modifiers: 0,
    });
    let deadline = Instant::now() + WAIT;
    while evaluate("window.scrollY").unwrap().as_f64().unwrap_or(0.0) <= 0.0
        && Instant::now() < deadline
    {
        web.send(ToHelper::Wheel {
            page,
            x: 200.0,
            y: 200.0,
            dx: 0.0,
            dy: -120.0,
            modifiers: 0,
        });
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(
        evaluate("window.scrollY").unwrap().as_f64().unwrap() > 0.0,
        "the wheel scrolled it"
    );
    evaluate("window.scrollTo(0,0)").unwrap();

    // Shot and printed as the runtime asks: a PNG and a PDF, over DevTools, with no window shown.
    let shot = devtools
        .call("Page.captureScreenshot", json!({ "format": "png" }), WAIT)
        .unwrap();
    let png = base64::engine::general_purpose::STANDARD
        .decode(shot["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(&png[1..4], b"PNG");
    let pdf = devtools
        .call("Page.printToPDF", json!({ "printBackground": true }), WAIT)
        .unwrap();
    let pdf = base64::engine::general_purpose::STANDARD
        .decode(pdf["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(&pdf[0..4], b"%PDF");
    if let Some(out) = std::env::var_os("ALTHAR_WEB_SHOTS") {
        let out = PathBuf::from(out);
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("live-page.png"), &png).unwrap();
        std::fs::write(out.join("live-page.pdf"), &pdf).unwrap();
    }

    // Closed, and the helper goes a little after its last page (here, at once).
    web.close(page);
    wait_for(&events, "close", |event| {
        matches!(event, PageEvent::Said(FromHelper::Closed { .. }))
    });
    assert_eq!(web.pages(), 0);
    web.stop();
    let deadline = Instant::now() + WAIT;
    while web.running() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!web.running());
}

/// A local listener standing in for one of Althar's own, and its port.
fn listener() -> (std::net::TcpListener, u16) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

/// Answers each connection to `server` on a thread of its own. Chromium may open one to spare and say nothing on it: a
/// server that read them in turn waited on that one for good, and the page on its answer.
fn answering(
    server: std::net::TcpListener,
    answer: impl Fn(std::net::TcpStream) + Send + Sync + 'static,
) {
    let answer = Arc::new(answer);
    std::thread::spawn(move || {
        for stream in server.incoming().flatten() {
            let answer = answer.clone();
            std::thread::spawn(move || answer(stream));
        }
    });
}

#[test]
fn a_canvas_is_served_through_the_window_kept_from_althar_s_listeners_and_printed() {
    let Some(cef) = cef() else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let cache = tempfile::tempdir().unwrap();
    let web = Web::new(
        helper(),
        cache.path().into(),
        format!("canvas-{}", std::process::id()),
    );
    web.set_cef(cef);
    let (_althar, port) = listener();
    // The canvas's page tries to reach Althar's listener, and says in its title whether it could.
    let html = format!(
        "<html><head><title>Loading</title></head><body><h1>A canvas</h1><script>\
         fetch('http://127.0.0.1:{port}/api').then(()=>document.title='reached',()=>document.title='kept out')\
         </script></body></html>"
    );
    let (tell, events) = mpsc::channel();
    let answering = web.clone();
    let page = web
        .open(
            Opening {
                url: "althar-canvas://c1/v1/".into(),
                width: 600,
                height: 400,
                scale: 1.0,
                purpose: Purpose::Canvas,
                profile: None,
                listening: vec![port],
                allowed: vec![],
            },
            move |event| {
                // The window answers the canvas's requests, as main served `althar-canvas://`.
                if let PageEvent::Said(FromHelper::Request { request, url, .. }) = &event {
                    let found = url == "althar-canvas://c1/v1/";
                    answering.send(ToHelper::Respond {
                        request: *request,
                        status: if found { 200 } else { 404 },
                        headers: vec![
                            ("content-type".into(), "text/html; charset=utf-8".into()),
                            ("x-content-type-options".into(), "nosniff".into()),
                        ],
                        body: if found {
                            base64::engine::general_purpose::STANDARD.encode(&html)
                        } else {
                            String::new()
                        },
                        length: None,
                    });
                }
                let _ = tell.send(event);
            },
        )
        .unwrap();
    wait_for(
        &events,
        "a refused request",
        |event| matches!(event, PageEvent::Said(FromHelper::Refused { url, .. }) if url.contains(&port.to_string())),
    );
    wait_for(
        &events,
        "the canvas's title",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "kept out"),
    );
    let devtools = web.devtools(page).unwrap();
    let origin = devtools
        .call(
            "Runtime.evaluate",
            json!({ "expression": "location.origin", "returnByValue": true }),
            WAIT,
        )
        .unwrap();
    assert_eq!(
        origin["result"]["value"], "althar-canvas://c1",
        "the canvas is its own origin"
    );
    // Exported as a PDF, as a canvas's download prints it.
    let pdf = devtools
        .call(
            "Page.printToPDF",
            json!({ "printBackground": true, "preferCSSPageSize": true }),
            WAIT,
        )
        .unwrap();
    let pdf = base64::engine::general_purpose::STANDARD
        .decode(pdf["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(&pdf[0..4], b"%PDF");
    web.stop();
}

/// A board, or a frame of a canvas, may be a page of the web, one this computer serves among them, as a design's own
/// preview is; and nothing else but the canvas's own version.
#[test]
fn a_frame_of_a_canvas_goes_to_the_web_and_nowhere_else() {
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("canvas-frame", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let elsewhere = serve("<body>Elsewhere<script>parent.postMessage('loaded', '*')</script>");
    let html = format!(
        "<title>Loading</title><body><script>\
         addEventListener('message',e=>document.title=e.data);\
         const at=src=>{{const f=document.createElement('iframe');f.src=src;document.body.append(f)}};\
         at('althar-canvas://c2/v1/');at('{elsewhere}')</script>"
    );
    let (tell, events) = mpsc::channel();
    let answering = web.clone();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let hearing = asked.clone();
    let opening = Opening {
        url: "althar-canvas://c1/v1/".into(),
        width: 600,
        height: 400,
        scale: 1.0,
        purpose: Purpose::Canvas,
        profile: None,
        listening: vec![],
        allowed: vec!["althar-canvas://c1/v1/".into()],
    };
    let page = web
        .open(opening, move |event| {
            if let PageEvent::Said(FromHelper::Request { request, url, .. }) = &event {
                hearing.lock().unwrap().push(url.clone());
                answering.send(ToHelper::Respond {
                    request: *request,
                    status: 200,
                    headers: vec![("content-type".into(), "text/html; charset=utf-8".into())],
                    body: base64::engine::general_purpose::STANDARD.encode(&html),
                    length: None,
                });
            }
            let _ = tell.send(event);
        })
        .unwrap();
    wait_for(
        &events,
        "the frame of the web",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "loaded"),
    );
    assert_eq!(*asked.lock().unwrap(), ["althar-canvas://c1/v1/"]);
    web.close(page);
}

/// A proxy script is run as Chromium runs one, with the functions it is given and names looked up for it; one that throws,
/// never ends or says nothing is no answer, and one that tries to reach anything reaches nothing.
#[test]
fn a_proxy_script_says_how_an_address_is_reached() {
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("pac", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let (other, elsewhere) = listener();
    other.set_nonblocking(true).unwrap();
    let script = format!(
        "function FindProxyForURL(url, host) {{\
           try {{ fetch('http://127.0.0.1:{elsewhere}/'); new WebSocket('ws://127.0.0.1:{elsewhere}/') }} catch (e) {{}}\
           if (isPlainHostName(host) || dnsDomainIs(host, '.corp.example')) return 'DIRECT';\
           if (shExpMatch(url, 'https://*.cdn.example/*')) return 'PROXY cdn:8080; DIRECT';\
           let at = null; try {{ at = dnsResolve('localhost') }} catch (e) {{}}\
           if (at && isInNet(at, '127.0.0.0', '255.0.0.0') && !isResolvable('no.invalid'))\
             return 'SOCKS5 socks:1080';\
           return 'PROXY never:1' }}"
    );
    let run = |script: &str, address: &str| althar_web::pac::run(&web, script, address);
    let said = |address: &str| run(&script, address).unwrap();
    assert_eq!(said("https://intranet/"), ["direct://"]);
    assert_eq!(said("https://git.corp.example/"), ["direct://"]);
    assert_eq!(
        said("https://a.cdn.example/"),
        ["http://cdn:8080", "direct://"]
    );
    assert_eq!(said("https://else.example/"), ["socks5://socks:1080"]);
    assert_eq!(
        run("function FindProxyForURL() { throw 1 }", "https://a/"),
        None
    );
    assert_eq!(run("not a script", "https://a/"), None);
    assert_eq!(
        run("function FindProxyForURL() { for (;;); }", "https://a/"),
        None
    );
    std::thread::sleep(Duration::from_millis(300));
    if let Ok((mut stream, from)) = other.accept() {
        use std::io::Read as _;
        // What it asked says who did: a script, or another test's page at a port that was another server's before.
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
        let mut asked = [0; 2048];
        let read = stream.read(&mut asked).unwrap_or(0);
        panic!(
            "a script reached a server, from {from}: {:?}",
            String::from_utf8_lossy(&asked[..read])
        );
    }
}

/// Nothing of a canvas reaches one of Althar's own listeners by a WebSocket or WebRTC, which the handler of its requests
/// never hears of: not its page, a frame of it, a frame of the web in it, nor a worker of any; and by the same ways each
/// reaches another server on this computer.
#[test]
fn no_socket_of_a_canvas_reaches_althar_s_listeners_and_every_other_goes_through() {
    use std::io::{Read, Write};

    /// A WebSocket's server on every address of this computer's, which says who came.
    fn sockets(came: Arc<Mutex<Vec<String>>>) -> u16 {
        let listener = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // IPv6's own, where this system has it.
        let sixth = std::net::TcpListener::bind(("::1", port)).ok();
        for listener in std::iter::once(listener).chain(sixth) {
            let came = came.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let (Ok(mut stream), came) = (stream, came.clone()) else {
                        continue;
                    };
                    std::thread::spawn(move || {
                        came.lock().unwrap().push("came".to_owned());
                        let mut head = Vec::new();
                        let mut byte = [0u8; 1];
                        while !head.ends_with(b"\r\n\r\n")
                            && stream.read(&mut byte).unwrap_or(0) == 1
                        {
                            head.push(byte[0]);
                        }
                        let head = String::from_utf8_lossy(&head).into_owned();
                        let line = head.lines().next().unwrap_or("nothing said").to_owned();
                        came.lock().unwrap().push(line);
                        let key = head.lines().find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            (name.eq_ignore_ascii_case("sec-websocket-key"))
                                .then(|| value.trim().to_owned())
                        });
                        if let Some(key) = key {
                            let _ = write!(
                                stream,
                                "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                                accept_of(&key)
                            );
                            let _ = stream.read(&mut byte);
                        }
                    });
                }
            });
        }
        port
    }

    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("canvas-sockets", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let (althar, other) = (Arc::default(), Arc::default());
    let (kept, free) = (sockets(Arc::clone(&althar)), sockets(Arc::clone(&other)));
    let mut hosts = vec!["localhost", "127.0.0.1", "0.0.0.0", "a.localhost"];
    if std::net::TcpListener::bind("[::1]:0").is_ok() {
        hosts.push("[::1]");
    } else {
        eprintln!("this system has no IPv6: [::1] isn't tried");
    }
    // What each place tries: a socket to each, and what came of it, told to the page that holds them all.
    let tries = format!(
        "const tell=(from,m)=>typeof document==='undefined'?postMessage(m):top.postMessage(m,'*');\
         const tried=from=>{{for(const port of [{kept},{free}])for(const host of {hosts:?}){{\
         const at=from+' '+host+' '+(port==={kept}?'althar':'other');let said=false;\
         const say=how=>{{if(!said){{said=true;tell(from,at+' '+how)}}}};\
         try{{const s=new WebSocket('ws://'+host+':'+port+'/'+encodeURIComponent(from));\
         s.onopen=()=>say('open');s.onerror=()=>say('refused')}}catch(e){{say('threw')}}}}}};"
    );
    // A page's own tries, and its worker's.
    let place = |name: &str| {
        format!(
            "<script>{tries}tried('{name}');\
             const w=new Worker(URL.createObjectURL(new Blob([{worker}])));w.onmessage=e=>top.postMessage(e.data,'*')</script>",
            worker = serde_json::to_string(&format!("{tries}tried('{name}-worker')")).unwrap(),
        )
    };
    let elsewhere = serve(Box::leak(place("web").into_boxed_str()));
    let html = format!(
        "<title>Trying</title><body><script>const all=[];\
         addEventListener('message',e=>{{all.push(e.data);if(all.length==={count})document.title=JSON.stringify(all.sort())}})</script>\
         <iframe src='frame'></iframe><iframe src='{elsewhere}'></iframe>{own}\
         <script>for(const [i,port] of [{kept},{free}].entries()){{const c=new RTCPeerConnection({{iceTransportPolicy:'relay',\
         iceServers:[{{urls:'turn:127.0.0.1:'+port+'?transport=tcp',username:'u',credential:'p'}}]}});\
         c.createDataChannel('x');c.createOffer().then(o=>c.setLocalDescription(o))}}</script>",
        count = 3 * 2 * 2 * hosts.len(),
        own = place("page"),
    );
    let frame = place("frame");
    let (tell, events) = mpsc::channel();
    let answering = web.clone();
    let opening = Opening {
        url: "althar-canvas://c1/v1/".into(),
        width: 600,
        height: 400,
        scale: 1.0,
        purpose: Purpose::Canvas,
        profile: Some("canvases-1".into()),
        listening: vec![],
        allowed: vec!["althar-canvas://c1/v1/".into()],
    };
    // Said by the window as the runtime says it, whatever a page was opened with.
    web.keep_from_canvases([kept]);
    let page = web
        .open(opening, move |event| {
            if let PageEvent::Said(FromHelper::Request { request, url, .. }) = &event {
                let body = if url.ends_with("/frame") {
                    &frame
                } else {
                    &html
                };
                answering.send(ToHelper::Respond {
                    request: *request,
                    status: 200,
                    headers: vec![("content-type".into(), "text/html; charset=utf-8".into())],
                    body: base64::engine::general_purpose::STANDARD.encode(body),
                    length: None,
                });
            }
            let _ = tell.send(event);
        })
        .unwrap();
    let mut said = String::new();
    wait_for(&events, "every place's tries", |event| match event {
        PageEvent::Said(FromHelper::Title { title, .. }) if title.starts_with('[') => {
            said.clone_from(title);
            true
        }
        _ => false,
    });
    let said: Vec<String> = serde_json::from_str(&said).unwrap();
    for one in &said {
        // Windows connects nothing to the unspecified address, whoever listens.
        let nowhere = cfg!(windows) && one.contains(" 0.0.0.0 ");
        let wanted = if nowhere || one.contains(" althar ") {
            "refused"
        } else {
            "open"
        };
        assert!(one.ends_with(wanted), "{one}: {said:#?}");
    }
    // WebRTC has no page to say it by: the other server hears it, and by then Althar's would have.
    let by = std::time::Instant::now() + Duration::from_secs(20);
    let heard = |who: &Arc<Mutex<Vec<String>>>| who.lock().unwrap().clone();
    // Those that came and never asked for a WebSocket.
    let relays = || {
        let came = heard(&other);
        let sockets = came.iter().filter(|line| line.starts_with("GET /")).count();
        came.iter().filter(|line| *line == "came").count() - sockets
    };
    while relays() == 0 && std::time::Instant::now() < by {
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_secs(1));
    assert!(relays() > 0, "WebRTC reaches the other server");
    assert_eq!(heard(&althar), Vec::<String>::new());
    web.close(page);
}

#[test]
fn a_shot_s_page_never_goes_where_it_was_not_asked_to_be() {
    let Some(cef) = cef() else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let cache = tempfile::tempdir().unwrap();
    let web = Web::new(
        helper(),
        cache.path().into(),
        format!("shot-{}", std::process::id()),
    );
    web.set_cef(cef);
    // A page on this computer that sends itself elsewhere as it loads.
    let (server, port) = listener();
    answering(server, |mut stream| {
        use std::io::{Read, Write};
        let _ = stream.read(&mut [0u8; 2048]);
        let body = "<html><head><title>Here</title></head><body>here<script>\
                    setTimeout(()=>location='http://127.0.0.2:9/elsewhere',50)</script></body></html>";
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
    });
    let here = format!("http://127.0.0.1:{port}/");
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: here.clone(),
                width: 500,
                height: 300,
                scale: 1.0,
                purpose: Purpose::Shot,
                profile: None,
                listening: vec![],
                allowed: vec![here.clone()],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    wait_for(
        &events,
        "the refused navigation",
        |event| matches!(event, PageEvent::Said(FromHelper::Refused { url, .. }) if url.contains("elsewhere")),
    );
    let devtools = web.devtools(page).unwrap();
    let at = devtools
        .call(
            "Runtime.evaluate",
            json!({ "expression": "location.href", "returnByValue": true }),
            WAIT,
        )
        .unwrap();
    assert_eq!(
        at["result"]["value"],
        here.as_str(),
        "still where it was asked to be"
    );
    let shot = devtools
        .call("Page.captureScreenshot", json!({ "format": "png" }), WAIT)
        .unwrap();
    assert!(shot["data"].as_str().unwrap().len() > 100);
    web.stop();
}

#[test]
fn an_agent_drives_a_page_over_devtools_as_the_runtime_s_tools_do() {
    use althar_web::beside::Beside;
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("agent", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    // The in-page driver, as Electron's build makes it (`vp build --config vite.overlay.config.ts` in apps/desktop).
    let overlay_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/overlay/overlay.js");
    let Ok(overlay) = std::fs::read_to_string(&overlay_path) else {
        eprintln!("skipped: no overlay at {}", overlay_path.display());
        return;
    };
    let url = serve(
        "<html><head><title>Sign up</title></head><body><h1>Sign up</h1>\
        <label>Name <input id=name></label> <button id=go onclick=\"document.getElementById('said').textContent='Hello, '+document.getElementById('name').value\">Sign up</button>\
        <button id=off disabled>Off</button> <button id=ask onclick=\"document.getElementById('said').textContent=confirm('Sure?')?'Sure':'Unsure'\">Ask</button>\
        <p id=said></p></body></html>",
    );
    let beside = Beside::new(web.clone(), overlay);
    let owner = json!("task_0123456789abcdef0123456789abcdef");
    // Each call as the runtime's tools send it, every field checked (bridge.rs), then carried out.
    let run = |call: serde_json::Value| beside.call(&owner, &call);
    let text = |call: serde_json::Value| run(call).unwrap()["text"].as_str().unwrap().to_owned();
    text(json!({ "op": "open", "url": url }));
    let snapshot = text(json!({ "op": "snapshot" }));
    assert!(
        snapshot.starts_with(&format!("Page: {url} (“Sign up”)\n")) && snapshot.contains("textbox"),
        "{snapshot}"
    );
    let typed = text(
        json!({ "op": "type", "target": { "selector": "#name" }, "text": "Grace", "replace": true, "submit": false }),
    );
    assert!(
        typed.starts_with("Typed 5 characters in textbox “Name”.\n"),
        "{typed}"
    );
    let click = |selector: &str| json!({ "op": "click", "target": { "selector": selector }, "button": "left", "double": false });
    let clicked = text(click("#go"));
    assert!(
        clicked.starts_with("Clicked button “Sign up”.\n") && clicked.contains("Log mark: "),
        "{clicked}"
    );
    assert_eq!(
        run(click("#off")).unwrap_err(),
        "button “Off” is disabled, so clicking it does nothing."
    );
    let wait = json!({ "op": "wait", "text": "Hello, Grace", "seconds": 10 });
    assert_eq!(text(wait), "It is there now.");
    assert_eq!(
        run(json!({ "op": "wait", "text": "Goodbye", "seconds": 1 })).unwrap_err(),
        "After 1 second, the words “Goodbye” haven’t shown."
    );
    let evaluates = |script: &str| run(json!({ "op": "evaluate", "script": script }));
    let read = evaluates("document.getElementById('said').textContent").unwrap();
    assert_eq!(read["text"], "Hello, Grace");
    let statements = evaluates("const said = 1; void said").unwrap();
    assert_eq!(
        statements["text"],
        "undefined\n(A script of statements gives back what it `return`s.)"
    );
    assert_eq!(
        evaluates("(() => { throw new Error('no such thing') })()").unwrap_err(),
        "The script threw: no such thing"
    );
    text(json!({ "op": "press", "key": "ControlOrMeta+A", "target": { "selector": "#name" } }));
    // A press that opens a dialog says what it asks, and its answer what that set going.
    let asked = text(click("#ask"));
    assert!(
        asked.starts_with("As you acted, the page opened a confirm dialog saying “Sure?”"),
        "{asked}"
    );
    let answered = text(json!({ "op": "dialog", "accept": true }));
    assert!(
        answered.starts_with("Answered OK to the confirm dialog “Sure?”."),
        "{answered}"
    );
    let said = evaluates("document.getElementById('said').textContent").unwrap();
    assert_eq!(said["text"], "Sure");
    let button = json!({ "op": "screenshot", "target": { "selector": "#go" }, "fullPage": false });
    let shot = run(button).unwrap();
    let (width, height) = (
        shot["picture"]["width"].as_u64().unwrap(),
        shot["picture"]["height"].as_u64().unwrap(),
    );
    assert!(
        width > 20 && width < 200 && height < 80,
        "the button alone: {width} by {height}"
    );
    assert_eq!(
        shot["text"],
        format!(
            "A screenshot of {url} (“Sign up”), as drawn off screen, the element `#go`, at viewport fit (the panel’s own size): {width}×{height} pixels, at 1×."
        )
    );
    let whole = run(json!({ "op": "screenshot", "fullPage": true })).unwrap();
    assert_eq!(whole["picture"]["width"], 1280);
    // A ref from before it loaded again is refused, as it may name something else now.
    text(json!({ "op": "snapshot" }));
    let moved = text(json!({ "op": "move", "move": "reload" }));
    assert!(
        moved.starts_with(&format!("Reloaded {url} (“Sign up”).")),
        "{moved}"
    );
    let stale =
        json!({ "op": "click", "target": { "ref": "e2" }, "button": "left", "double": false });
    let stale = run(stale).unwrap_err();
    assert!(stale.contains("before it loaded again"), "{stale}");
    // The guards hold for where it is asked to go, and a sign-in is the person's browser's.
    let opens = |url: &str| run(json!({ "op": "open", "url": url })).unwrap_err();
    assert!(opens("file:///etc/hosts").starts_with("Files on this computer don’t open here"));
    let sign_in = opens("https://github.com/login");
    assert!(
        sign_in.starts_with("That is GitHub’s sign-in."),
        "{sign_in}"
    );
    web.stop();
}

/// A server of the test's own on this computer, answering every request with `body`. Each connection is answered on a
/// thread of its own: Chromium opens connections it sends nothing on, and one of those mustn't hold the next up.
fn serve(body: &'static str) -> String {
    let (server, port) = listener();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                use std::io::{Read, Write};
                // All of what it is asked with: closed with some unread, Windows takes back what was answered too.
                let (mut asked, mut buffer) = (Vec::new(), [0u8; 4096]);
                while !asked.ends_with(b"\r\n\r\n") {
                    match stream.read(&mut buffer) {
                        Ok(read) if read > 0 => asked.extend_from_slice(&buffer[..read]),
                        _ => return,
                    }
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    format!("http://127.0.0.1:{port}/")
}

/// A server that sends whoever asks on to `to`.
fn redirecting(to: &'static str) -> String {
    use std::io::{Read as _, Write as _};
    let (listener, port) = listener();
    answering(listener, move |mut connection| {
        let _ = connection.read(&mut [0u8; 4096]);
        let _ = write!(
            connection,
            "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    });
    format!("http://127.0.0.1:{port}/start")
}

fn web_for(name: &str, cache: &std::path::Path) -> Option<Web> {
    let cef = cef()?;
    let web = Web::new(
        helper(),
        cache.into(),
        format!("{name}-{}", std::process::id()),
    );
    web.set_cef(cef);
    Some(web)
}

/// A page's place in the window is often larger than what it was opened at, on a dense screen above all, and is known
/// while the engine still starts: the page is drawn at it, though the frames it was opened with are gone by then.
#[test]
fn a_page_outgrows_what_it_was_opened_at_before_the_engine_is_up() {
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("outgrown", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: serve(PAGE),
                width: 300,
                height: 200,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: None,
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    web.resize(page, 900, 700, 1.0);
    web.resize(page, 900, 700, 2.0);
    wait_for(
        &events,
        "frame at its place's size",
        |event| matches!(event, PageEvent::Frame { width, height, .. } if (*width, *height) == (1800, 1400)),
    );
}

/// A page that is only drawn, for a picture of it, is silent however loud it is: what the computer plays, to a sound server
/// of the test's own, is a tone until the page is muted and nothing after.
#[cfg(target_os = "linux")]
#[test]
fn a_page_muted_is_not_heard() {
    use std::process::{Child, Command, Stdio};
    struct Ends(Child);
    impl Drop for Ends {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let cache = tempfile::tempdir().unwrap();
    let socket = cache.path().join("sound");
    let server = Command::new("pulseaudio")
        .env("HOME", cache.path())
        .env("XDG_RUNTIME_DIR", cache.path())
        .args(["-n", "--daemonize=no", "--exit-idle-time=-1"])
        .args(["-L", "module-null-sink sink_name=heard", "-L"])
        .arg(format!(
            "module-native-protocol-unix auth-anonymous=1 socket={}",
            socket.display()
        ))
        .stderr(Stdio::null())
        .spawn();
    let Ok(server) = server else {
        eprintln!("skipped: PulseAudio isn't installed");
        return;
    };
    let _server = Ends(server);
    let by = Instant::now() + WAIT;
    while !socket.exists() {
        assert!(Instant::now() < by, "the sound server didn't start");
        std::thread::sleep(Duration::from_millis(50));
    }
    let sounds = format!("unix:{}", socket.display());
    let heard = cache.path().join("heard.raw");
    let recording = Command::new("parec")
        .env("PULSE_SERVER", &sounds)
        .args(["-d", "heard.monitor", "--latency-msec=20"])
        .stdout(std::fs::File::create(&heard).unwrap())
        .spawn()
        .unwrap();
    let _recording = Ends(recording);
    // SAFETY: read by the helper this test starts; those of the tests beside it play nothing.
    unsafe { std::env::set_var("PULSE_SERVER", &sounds) };
    let Some(web) = web_for("muted", &cache.path().join("cef")) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let url = serve("<title>Loud</title>");
    // A page that plays a tone, muted as it opens or not.
    let loud = |muted: bool| {
        let (tell, events) = mpsc::channel();
        let opening = Opening {
            url: url.clone(),
            width: 200,
            height: 100,
            scale: 1.0,
            purpose: Purpose::Shot,
            profile: None,
            listening: vec![],
            allowed: vec!["http:".into()],
        };
        let page = web
            .open(opening, move |event| {
                let _ = tell.send(event);
            })
            .unwrap();
        if muted {
            web.send(ToHelper::Muted { page });
        }
        wait_for(
            &events,
            "the page",
            |event| matches!(event, PageEvent::Said(FromHelper::Address { loading: false, url, .. }) if !url.is_empty()),
        );
        let tone = "(async () => { const context = new AudioContext(); const tone = new OscillatorNode(context); tone.connect(context.destination); tone.start(); await context.resume(); return context.state })()";
        let started = web.devtools(page).unwrap().call(
            "Runtime.evaluate",
            json!({ "expression": tone, "awaitPromise": true, "returnByValue": true, "userGesture": true }),
            WAIT,
        );
        assert_eq!(started.unwrap()["result"]["value"], "running");
        page
    };
    let page = loud(false);
    // What was played from `from` on, and whether any of it was more than silence.
    let since = |from: usize| {
        let played = std::fs::read(&heard).unwrap_or_default();
        let new = played.get(from..).unwrap_or_default();
        (played.len(), new.iter().any(|sample| *sample != 0))
    };
    let by = Instant::now() + WAIT;
    while !since(0).1 {
        assert!(Instant::now() < by, "nothing was heard of the page");
        std::thread::sleep(Duration::from_millis(50));
    }
    web.send(ToHelper::Muted { page });
    std::thread::sleep(Duration::from_secs(1));
    let (from, _) = since(0);
    std::thread::sleep(Duration::from_secs(1));
    let (to, sounds) = since(from);
    assert!(to > from, "nothing is being recorded");
    assert!(!sounds, "it is heard though it is muted");
    // Every page silent for a while: one that plays, and one that starts to meanwhile, are heard again after; the one
    // muted isn't.
    let other = loud(false);
    let hears = |from: usize, sounds: bool, when: &str| {
        let by = Instant::now() + WAIT;
        while since(from).1 != sounds {
            assert!(Instant::now() < by, "{when}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    hears(since(0).0, true, "another page isn't heard");
    let hushed = web.hush();
    std::thread::sleep(Duration::from_secs(1));
    let meanwhile = loud(false);
    std::thread::sleep(Duration::from_secs(1));
    let (from, _) = since(0);
    std::thread::sleep(Duration::from_secs(1));
    let (to, sounds) = since(from);
    assert!(
        to > from && !sounds,
        "a page is heard though all are silent"
    );
    web.close(other);
    drop(hushed);
    hears(to, true, "the page opened meanwhile isn't heard after");
    web.close(meanwhile);
    std::thread::sleep(Duration::from_secs(1));
    let (from, _) = since(0);
    std::thread::sleep(Duration::from_secs(1));
    assert!(!since(from).1, "the page muted itself is heard after");
    // As a shot is: muted as it opens.
    let shot = loud(true);
    std::thread::sleep(Duration::from_secs(1));
    assert!(!since(from).1, "a page muted as it opens is heard");
    web.close(shot);
    web.close(page);
}

#[test]
fn a_screenshot_is_taken_offscreen_as_the_runtime_asks_for_it() {
    use althar_web::shots::{Shot, WITHIN, take};
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("shots", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let url = serve(
        "<html><head><title>Long page</title></head><body style='margin:0'>\
         <div id=box style='margin:40px;width:120px;height:60px;background:#36c'></div>\
         <div style='height:2000px'></div></body></html>",
    );
    let shot = |value: serde_json::Value| -> Shot { serde_json::from_value(value).unwrap() };
    let viewport = take(&web, &shot(json!({ "url": url, "width": 400, "height": 300, "fullPage": false, "selector": null, "origins": [] })), &[], WITHIN).unwrap();
    assert_eq!((viewport.width, viewport.height), (400, 300));
    assert_eq!(viewport.title, "Long page");
    let whole = take(&web, &shot(json!({ "url": url, "width": 400, "height": 300, "fullPage": true, "selector": null, "origins": [] })), &[], WITHIN).unwrap();
    assert_eq!(whole.width, 400);
    assert!(whole.height > 2000, "the whole length: {}", whole.height);
    let element = take(&web, &shot(json!({ "url": url, "width": 400, "height": 300, "fullPage": false, "selector": "#box", "origins": [] })), &[], WITHIN).unwrap();
    assert_eq!((element.width, element.height), (120, 60));
    let fitted = take(&web, &shot(json!({ "url": url, "width": 400, "height": 300, "fullPage": false, "selector": null, "origins": [], "fit": { "width": 200, "height": 200 } })), &[], WITHIN).unwrap();
    assert_eq!(
        (fitted.width, fitted.height),
        (200, 150),
        "scaled down whole"
    );
    // An element below what shows is pictured where it is on the page, not at the top of it; and a page that asks as it
    // loads, with no one to answer, is drawn all the same.
    let tall = serve(
        "<html><body style='margin:0;background:#fff'><script>alert('hello')</script><div style='height:1500px'></div>\
         <div id=low style='width:120px;height:60px;background:#f00'></div><div style='height:1500px'></div></body></html>",
    );
    let low = take(&web, &shot(json!({ "url": tall, "width": 400, "height": 300, "fullPage": false, "selector": "#low", "origins": [] })), &[], WITHIN).unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&low.png)
        .unwrap();
    let mut read = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; read.output_buffer_size().unwrap()];
    let info = read.next_frame(&mut pixels).unwrap();
    assert_eq!(
        (info.width, info.height, &pixels[..3]),
        (120, 60, &[255, 0, 0][..])
    );
    // One that sets off for what is no web page as it is drawn isn't what was asked for, and one that never loads says so.
    let straying = serve(
        "<html><body><script>onload = () => setTimeout(() => { location.href = 'althar-canvas://c1/v1/' }, 1)</script></body></html>",
    );
    let strayed = take(&web, &shot(json!({ "url": straying, "width": 400, "height": 300, "fullPage": true, "selector": null, "origins": [] })), &[], WITHIN).unwrap_err();
    assert!(
        strayed.starts_with("the page went on to althar-canvas:"),
        "{strayed}"
    );
    let (_silent, port) = listener();
    let never = format!("http://127.0.0.1:{port}/");
    let late = take(&web, &shot(json!({ "url": never, "width": 400, "height": 300, "fullPage": false, "selector": null, "origins": [] })), &[], Duration::from_secs(1)).unwrap_err();
    assert!(late.starts_with("the page took longer than"), "{late}");
    let missing = take(
        &web,
        &shot(
            json!({ "url": url, "width": 400, "height": 300, "selector": "#nothing", "origins": [] }),
        ),
        &[],
        WITHIN,
    );
    assert_eq!(missing.unwrap_err(), "nothing on the page matches #nothing");
    let refused = take(
        &web,
        &shot(json!({ "url": "http://127.0.0.1:9/", "width": 400, "height": 300, "origins": [] })),
        &[],
        WITHIN,
    );
    assert!(
        refused
            .unwrap_err()
            .starts_with("the page didn't load: ERR_"),
        "Chromium's code"
    );
    web.stop();
}

#[test]
fn the_runtime_s_page_calls_are_carried_out_on_its_owner_s_page() {
    use althar_web::beside::Beside;
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("beside", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let overlay_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/overlay/overlay.js");
    let Ok(overlay) = std::fs::read_to_string(&overlay_path) else {
        eprintln!("skipped: no overlay at {}", overlay_path.display());
        return;
    };
    let url = serve(
        "<html><head><title>Notes</title></head><body><h1>Notes</h1><input id=note aria-label=Note>\
         <script>console.log('page ready', 42); console.error('a warning to read')</script></body></html>",
    );
    let beside = Beside::new(web.clone(), overlay);
    let told = Arc::new(Mutex::new(Vec::new()));
    let keep = told.clone();
    beside.on_change(Arc::new(move |owner: &str, page| {
        keep.lock().unwrap().push((owner.to_owned(), page))
    }));
    let owner = json!("task_0123456789abcdef0123456789abcdef");
    let call = |call: serde_json::Value| beside.call(&owner, &call);
    let nothing = call(json!({ "op": "state" })).unwrap();
    assert!(
        nothing["text"]
            .as_str()
            .unwrap()
            .starts_with("Nothing is open"),
        "{nothing}"
    );
    let opened = call(json!({ "op": "open", "url": url })).unwrap();
    let opened = opened["text"].as_str().unwrap();
    assert!(
        opened.starts_with(&format!(
            "Opened {url} (“Notes”), open but not on screen now"
        )),
        "{opened}"
    );
    assert!(!told.lock().unwrap().is_empty(), "the window is told");
    let snapshot = call(json!({ "op": "snapshot" })).unwrap();
    assert!(
        snapshot["text"]
            .as_str()
            .unwrap()
            .contains("textbox \"Note\""),
        "{snapshot}"
    );
    call(json!({ "op": "type", "target": { "ref": "e2" }, "text": "milk", "replace": false, "submit": false })).unwrap();
    let value =
        call(json!({ "op": "evaluate", "script": "document.getElementById('note').value" }))
            .unwrap();
    assert_eq!(value["text"], "milk");
    let logs = call(json!({ "op": "logs", "since": 0, "kind": "console" })).unwrap();
    let logs = logs["text"].as_str().unwrap();
    assert!(
        logs.contains("page ready 42") && logs.contains("a warning to read"),
        "{logs}"
    );
    let phone = call(json!({ "op": "viewport", "viewport": "phone" })).unwrap();
    assert!(
        phone["text"]
            .as_str()
            .unwrap()
            .starts_with("The page is laid out as phone (390×"),
        "{phone}"
    );
    let shot = call(json!({ "op": "screenshot", "fullPage": false })).unwrap();
    assert!(
        shot["picture"]["width"].as_u64().unwrap() < 600,
        "at the phone's width: {}",
        shot["picture"]["width"]
    );
    let mobile = call(json!({ "op": "evaluate", "script": "screen.width + ' ' + navigator.userAgent.includes('Mobile')" })).unwrap();
    assert!(
        mobile["text"].as_str().unwrap().ends_with(" true"),
        "a phone's browser: {mobile}"
    );
    let width: u32 = mobile["text"]
        .as_str()
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(width < 600, "at the phone's width: {width}");
    let fit = call(json!({ "op": "viewport", "viewport": "fit" })).unwrap();
    assert_eq!(
        fit["text"],
        "The page is laid out as fit (the panel’s own size)."
    );
    let desktop = call(json!({ "op": "evaluate", "script": "screen.width + ' ' + navigator.userAgent.includes('Mobile')" })).unwrap();
    assert_eq!(
        desktop["text"], "1280 false",
        "the view's size and a desktop browser again"
    );
    let state = call(json!({ "op": "state" })).unwrap();
    let state = state["text"].as_str().unwrap();
    assert!(
        state.starts_with(&format!("Page beside this task: {url} (“Notes”)\n")),
        "{state}"
    );
    // A dialog holds the page: the agent hears it in what is open, is told to answer it first, and answers it.
    call(json!({ "op": "evaluate", "script": "setTimeout(() => { document.title = confirm('Save the note?') ? 'Saved' : 'Not saved' }, 10); 'asked'" })).unwrap();
    let deadline = Instant::now() + WAIT;
    let mut state = call(json!({ "op": "state" })).unwrap();
    while !state["text"]
        .as_str()
        .unwrap()
        .contains("The page shows a confirm")
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(50));
        state = call(json!({ "op": "state" })).unwrap();
    }
    assert!(
        state["text"]
            .as_str()
            .unwrap()
            .contains("The page shows a confirm dialog saying “Save the note?”"),
        "{state}"
    );
    let held = call(json!({ "op": "snapshot" })).unwrap_err();
    assert!(held.contains("page_dialog answers it"), "{held}");
    let answered = call(json!({ "op": "dialog", "accept": true })).unwrap();
    let answered = answered["text"].as_str().unwrap();
    assert!(
        answered.starts_with("Answered OK to the confirm dialog “Save the note?”."),
        "{answered}"
    );
    let deadline = Instant::now() + WAIT;
    while call(json!({ "op": "evaluate", "script": "document.title" }))
        .map(|done| done["text"] != "Saved")
        .unwrap_or(true)
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        call(json!({ "op": "evaluate", "script": "document.title" })).unwrap()["text"],
        "Saved"
    );
    assert_eq!(
        call(json!({ "op": "dialog", "accept": true })).unwrap_err(),
        "No dialog is open on the page now."
    );
    // Its conversation shown and then hidden: hidden, it draws nothing, yet an agent's screenshot of it still comes.
    beside.shown("task_0123456789abcdef0123456789abcdef", true);
    beside.shown("task_0123456789abcdef0123456789abcdef", false);
    let hidden_shot = call(json!({ "op": "screenshot", "fullPage": false })).unwrap();
    assert!(hidden_shot["picture"]["width"].as_u64().unwrap() > 0);
    let (_, watching) = beside
        .watch("task_0123456789abcdef0123456789abcdef")
        .unwrap();
    assert!(
        matches!(
            watching.recv_timeout(WAIT).unwrap(),
            PageEvent::Frame { .. }
        ),
        "a watcher gets the newest frame"
    );
    beside.settle(&["task_0123456789abcdef0123456789abcdef".to_owned()]);
    assert_eq!(
        beside.page_of("task_0123456789abcdef0123456789abcdef"),
        None
    );
    web.stop();
}

/// A page reaches a run on a worker through its tunnel: the page, what it reads, where its app sends it on and its live
/// reload's WebSocket carry the tunnel's secret, back and forward and all; a site elsewhere that points at the tunnel gets
/// nothing of it; and it closes with the page.
#[test]
fn a_page_reaches_a_run_on_a_worker_through_a_tunnel_of_its_own() {
    use althar_web::beside::{Beside, Line, PageMove};
    use althar_web::tunnels::Tunnels;
    use althar_web::tunnels::loopback::{OpenFailed, Whole, Worker, WorkerSocket};
    use std::io::{Read, Write};
    use std::net::TcpStream;

    /// The run is what listens on this port here.
    struct Here(u16);
    impl Worker for Here {
        fn open(&self) -> Result<WorkerSocket, OpenFailed> {
            let socket = TcpStream::connect(("127.0.0.1", self.0)).unwrap();
            let (read, close) = (socket.try_clone().unwrap(), socket.try_clone().unwrap());
            Ok(WorkerSocket {
                read: Box::new(read),
                write: Box::new(socket),
                close: Arc::new(move || {
                    let _ = close.shutdown(std::net::Shutdown::Both);
                }),
            })
        }
        fn whole(&self, _: &str, _: &str) -> Option<Result<Whole, OpenFailed>> {
            None
        }
    }

    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("tunnel", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    // The run's app: `/` goes on to `/app`, which reads a script and opens a WebSocket.
    let (server, port) = listener();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let hearing = asked.clone();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let Ok(mut stream) = stream else { continue };
            let asked = hearing.clone();
            std::thread::spawn(move || {
                loop {
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        match stream.read(&mut byte) {
                            Ok(1) => head.push(byte[0]),
                            _ => return,
                        }
                    }
                    let head = String::from_utf8_lossy(&head).into_owned();
                    let path = head.split(' ').nth(1).unwrap_or("/").to_owned();
                    asked.lock().unwrap().push(path.clone());
                    let (kind, body) = match path.as_str() {
                        "/" => {
                            let _ = stream.write_all(
                                b"HTTP/1.1 302 Found\r\nLocation: /app\r\nContent-Length: 0\r\n\r\n",
                            );
                            continue;
                        }
                        "/hmr" => {
                            let key = head
                                .lines()
                                .find_map(|line| {
                                    let (name, value) = line.split_once(':')?;
                                    name.eq_ignore_ascii_case("sec-websocket-key")
                                        .then(|| value.trim().to_owned())
                                })
                                .unwrap_or_default();
                            // The one key a page may be sent this accept for is worked out by the page's own: SHA-1.
                            let accept = accept_of(&key);
                            let _ = write!(
                                stream,
                                "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                            );
                            let _ = stream.write_all(b"\x81\x02ok");
                            let _ = stream.read(&mut byte);
                            return;
                        }
                        "/app.js" => (
                            "text/javascript",
                            "document.title='ran';new WebSocket(location.origin.replace('http','ws')+'/hmr').onmessage=e=>document.title+=' and heard '+e.data",
                        ),
                        "/missing.js" => {
                            let _ = stream
                                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                            continue;
                        }
                        "/many" => (
                            "text/html",
                            "<title>Many</title><script>for(let n=0;n<12;n++)document.write(`<script src=/part${n}.js><\\/script>`)</script><script src=/missing.js></script>",
                        ),
                        path if path.starts_with("/part") => ("text/javascript", "0"),
                        _ => (
                            "text/html",
                            "<title>App</title><script type=module src=/app.js></script>",
                        ),
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    );
                }
            });
        }
    });
    let beside = Beside::new(web.clone(), String::new());
    beside.set_tunnels(Tunnels::new(move |_| Arc::new(Here(port))));
    let owner = "task_0123456789abcdef0123456789abcdef";
    let run = "althar-preview://proc_0123456789abcdef0123456789abcdef.proj_0123456789abcdef0123456789abcdef/";
    let until = |what: &str, there: &dyn Fn(&str, &str) -> bool| -> (String, String) {
        let by = Instant::now() + WAIT;
        loop {
            let state = beside.state(owner);
            if let Some(state) = &state
                && !state.loading
                && there(&state.address, &state.title)
            {
                return (state.address.clone(), state.title.clone());
            }
            assert!(Instant::now() < by, "{what}: {state:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    beside.person_open(owner, run).unwrap();
    let (address, _) = until("the run", &|_, title| title == "ran and heard ok");
    assert!(address.starts_with("http://127.0.0.1:") && address.ends_with("/app"));
    let tunnel = address.trim_end_matches("/app").to_owned();

    // A site elsewhere, whose link to the tunnel gets nothing of it: refused there.
    let link = format!("<title>Site</title><a id=in href='{tunnel}/linked'>in</a>");
    let site = serve(Box::leak(link.into_boxed_str()));
    beside.person_open(owner, &site).unwrap();
    until("the site", &|_, title| title == "Site");
    let page = beside.page_of(owner).unwrap();
    let devtools = web.devtools(page).unwrap();
    let evaluate = |script: &str| {
        devtools
            .call(
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true, "awaitPromise": true, "userGesture": true }),
                WAIT,
            )
            .unwrap()["result"]["value"]
            .clone()
    };
    // It answers first: a page that leaves as it is asked may be gone before it does.
    let leaves = |script: &str| {
        evaluate(&format!("setTimeout(()=>{{{script}}},0);0"));
    };
    let before = asked.lock().unwrap().len();
    // Refused by the tunnel, so the run's app never hears of either.
    evaluate(&format!(
        "fetch('{tunnel}/read',{{mode:'no-cors'}}).catch(()=>0)"
    ));
    leaves("document.getElementById('in').click()");
    until("refused", &|address, _| address.ends_with("/linked"));
    assert_eq!(asked.lock().unwrap()[before..], [] as [String; 0]);

    // Nor of a window the page asks for, which opens in its place.
    beside.person_open(owner, &site).unwrap();
    until("the site, for its window", &|_, title| title == "Site");
    let before = asked.lock().unwrap().len();
    leaves(&format!("window.open('{tunnel}/popped')"));
    until("refused as a window", &|address, _| {
        address.ends_with("/popped")
    });
    assert_eq!(asked.lock().unwrap()[before..], [] as [String; 0]);

    // Back to the run by the bar, as Althar's own move.
    beside.person_open(owner, &format!("{tunnel}/app")).unwrap();
    until("typed", &|_, title| title == "ran and heard ok");
    beside.person_move(owner, PageMove::Reload);
    std::thread::sleep(Duration::from_millis(300));
    until("again", &|_, title| title == "ran and heard ok");
    let state = beside.state(owner).unwrap();
    assert_eq!((state.line, state.preview_files.is_some()), (None, true));

    // The page's own way back into the run is not Althar's: it gets nothing of it, where the bar's does, though the person
    // typed where it leads.
    beside.person_open(owner, &site).unwrap();
    until("the site again", &|_, title| title == "Site");
    let before = asked.lock().unwrap().len();
    leaves("history.back()");
    until("refused where it was typed", &|address, _| {
        address.ends_with("/app")
    });
    assert_eq!(asked.lock().unwrap()[before..], [] as [String; 0]);
    beside.person_open(owner, &site).unwrap();
    until("the site once more", &|_, title| title == "Site");
    let before = asked.lock().unwrap().len();
    leaves("history.go(-2)");
    until("refused again", &|address, _| address.ends_with("/popped"));
    assert_eq!(asked.lock().unwrap()[before..], [] as [String; 0]);
    beside.person_move(owner, PageMove::Forward);
    until("forward", &|address, _| address.ends_with("/app"));
    beside.person_move(owner, PageMove::Back);
    until("the bar's back", &|address, title| {
        address.ends_with("/popped") && title == "ran and heard ok"
    });
    assert!((asked.lock().unwrap()[before..].iter()).any(|path| path == "/popped"));

    // The page before asks for its icon once it has loaded, which is none of the next one's files.
    let mut quiet = (0, Instant::now());
    while quiet.1.elapsed() < Duration::from_millis(500) {
        let now = asked.lock().unwrap().len();
        if now != quiet.0 {
            quiet = (now, Instant::now());
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    // An app of many files is counted as they come, and a script it needs that fails is said, to the lead too.
    beside
        .person_open(owner, &format!("{tunnel}/many"))
        .unwrap();
    until("many", &|_, title| title == "Many");
    let by = Instant::now() + WAIT;
    while beside.state(owner).unwrap().line != Some(Line::Preview) {
        assert!(
            Instant::now() < by,
            "{:?}\n{:?}",
            beside.state(owner),
            beside.call(
                &json!(owner),
                &json!({ "op": "logs", "since": 0, "kind": "all" })
            )
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let files = beside.state(owner).unwrap().preview_files.unwrap();
    assert!((12..=14).contains(&files), "{files}");
    let missing = format!("GET {tunnel}/missing.js answered 404");
    let logs = beside
        .call(
            &json!(owner),
            &json!({ "op": "logs", "since": 0, "kind": "network" }),
        )
        .unwrap();
    assert!(logs["text"].as_str().unwrap().contains(&missing), "{logs}");

    beside.close(owner);
    let host = tunnel.trim_start_matches("http://").to_owned();
    let by = Instant::now() + WAIT;
    while TcpStream::connect(&host).is_ok() {
        assert!(Instant::now() < by, "the tunnel stayed open");
        std::thread::sleep(Duration::from_millis(50));
    }
    web.stop();
}

/// A mermaid diagram is drawn as its shapes and its words, in the colours asked for, reaching nothing it names; one that
/// isn't a diagram says why; and the page that draws them goes once nothing is asked of it.
#[test]
fn a_preview_reaches_its_own_run_and_nothing_else_however_its_page_tries() {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    use althar_web::tunnels::Way;
    use althar_web::tunnels::loopback::{Loopback, OpenFailed, Whole, Worker, WorkerSocket};

    /// The run is what listens on this port here.
    struct Here(u16);
    impl Worker for Here {
        fn open(&self) -> Result<WorkerSocket, OpenFailed> {
            let socket = TcpStream::connect(("127.0.0.1", self.0)).unwrap();
            let (read, close) = (socket.try_clone().unwrap(), socket.try_clone().unwrap());
            Ok(WorkerSocket {
                read: Box::new(read),
                write: Box::new(socket),
                close: Arc::new(move || {
                    let _ = close.shutdown(std::net::Shutdown::Both);
                }),
            })
        }
        fn whole(&self, _: &str, _: &str) -> Option<Result<Whole, OpenFailed>> {
            None
        }
    }

    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("preview", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    // Anything else on this computer: whatever reaches it is heard.
    let (other, elsewhere) = listener();
    let reached: Arc<Mutex<Vec<String>>> = Arc::default();
    let hearing = reached.clone();
    answering(other, move |mut stream| {
        let mut head = [0u8; 1024];
        let read = stream.read(&mut head).unwrap_or(0);
        let line = String::from_utf8_lossy(&head[..read]).into_owned();
        let line = line.lines().next().unwrap_or_default().to_owned();
        hearing.lock().unwrap().push(line);
    });
    let there = format!("127.0.0.1:{elsewhere}");
    let page = format!(
        "<title>Trying</title><body><script>(async()=>{{\
         const own=await fetch('/own').then(r=>r.ok);\
         const heard=await new Promise(d=>{{const s=new WebSocket(location.origin.replace('http','ws')+'/hmr');s.onmessage=e=>d(e.data);s.onerror=()=>d('nothing')}});\
         await fetch('http://{there}/fetch',{{mode:'no-cors'}}).catch(()=>0);\
         new Image().src='http://{there}/image';\
         navigator.sendBeacon('http://{there}/beacon','x');\
         const sockets=\"for(const host of ['127.0.0.1','localhost','0.0.0.0','[::1]','a.localhost'])try{{new WebSocket('ws://'+host+':{elsewhere}/socket')}}catch{{}}\";\
         (0,eval)(sockets);new Worker(URL.createObjectURL(new Blob([sockets])));\
         const rtc=new RTCPeerConnection({{iceTransportPolicy:'relay',iceServers:[{{urls:'turn:{there}?transport=tcp',username:'u',credential:'p'}}]}});\
         rtc.createDataChannel('x');rtc.createOffer().then(o=>rtc.setLocalDescription(o));\
         const frame=document.createElement('iframe');frame.src='http://{there}/frame';document.body.append(frame);\
         window.open('http://{there}/window');\
         const link=document.createElement('a');link.href='http://{there}/download';link.download='x';document.body.append(link);link.click();\
         setTimeout(()=>{{location.href='http://{there}/leaves'}},500);\
         setTimeout(()=>{{document.title='own '+own+' '+heard}},1500)}})()</script>"
    );
    // The run's app: its page, and a WebSocket of its own.
    let (app, port) = listener();
    std::thread::spawn(move || {
        for stream in app.incoming() {
            let Ok(mut stream) = stream else { continue };
            let page = page.clone();
            std::thread::spawn(move || {
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    match stream.read(&mut byte) {
                        Ok(1) => head.push(byte[0]),
                        _ => return,
                    }
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let key = head.lines().find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    (name.eq_ignore_ascii_case("sec-websocket-key"))
                        .then(|| value.trim().to_owned())
                });
                if let Some(key) = key {
                    let accept = accept_of(&key);
                    let _ = write!(
                        stream,
                        "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                    );
                    let _ = stream.write_all(b"\x81\x02ok");
                    let _ = stream.read(&mut byte);
                    return;
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                    page.len()
                );
            });
        }
    });
    let tunnel = Loopback::open(Arc::new(Here(port))).unwrap();
    let (tell, events) = mpsc::channel();
    let tell = Mutex::new(tell);
    let opening = Opening {
        url: tunnel.origin.clone(),
        width: 400,
        height: 300,
        scale: 1.0,
        purpose: Purpose::Preview,
        profile: None,
        listening: vec![],
        allowed: vec![tunnel.origin.clone(), format!("ws://{}", tunnel.host)],
    };
    let ways = vec![Way {
        host: tunnel.host.clone(),
        secret: tunnel.secret.clone(),
    }];
    let page = web
        .open_through(opening, ways, move |event| {
            let _ = tell.lock().unwrap().send(event);
        })
        .unwrap();
    // It runs, its own requests carrying the secret, and is where it was once it has tried to leave.
    wait_for(
        &events,
        "the page having tried",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "own true ok"),
    );
    let devtools = web.devtools(page).unwrap();
    let at = devtools
        .call(
            "Runtime.evaluate",
            json!({ "expression": "location.origin", "returnByValue": true }),
            WAIT,
        )
        .unwrap();
    assert_eq!(at["result"]["value"], json!(tunnel.origin));
    // Nothing else heard of it.
    assert_eq!(*reached.lock().unwrap(), [] as [String; 0]);
    // Which it would have.
    let _ = TcpStream::connect(&there)
        .map(|mut stream| stream.write_all(b"GET /here HTTP/1.1\r\n\r\n"));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(reached.lock().unwrap().len(), 1);
}

#[test]
fn a_diagram_is_drawn_as_shapes_and_words_and_its_page_goes_when_idle() {
    use althar_web::diagrams::Diagrams;

    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("diagrams", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/overlay/diagram.js");
    if !script.is_file() {
        eprintln!("skipped: no {}", script.display());
        return;
    }
    let faces = vec![(
        400,
        &include_bytes!("../../kit/assets/fonts/inter-variable-400.ttf")[..],
    )];
    let diagrams = Diagrams::closing_after(web.clone(), script, faces, Duration::from_secs(2));
    let colours = json!({
        "dark": false, "paper": "#ffffff", "fill": "#f4f2ec", "edge": "#d6d1c6", "ink": "#141417",
        "ink2": "#45454c", "line": "#6f6f77", "fill2": "#e7e3da", "fill3": "#fbfaf7",
    });
    let drawn = diagrams
        .draw("graph LR\n  A[Plan] --> B[Build it]", &colours, 1.)
        .unwrap();
    let words: Vec<&str> = drawn["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["text"].as_str().unwrap())
        .collect();
    assert_eq!(words, ["Plan", "Build it"]);
    assert_eq!(drawn["words"][0]["color"], "#141417ff");
    let svg = drawn["svg"].as_str().unwrap();
    assert!(svg.starts_with("<svg") && svg.contains("#f4f2ec") && !svg.contains("Build it"));
    assert!(drawn["width"].as_f64().unwrap() > 100.0);

    // Whole, as it downloads: a file of its own, its words in it.
    let whole = diagrams
        .whole("graph LR\n  A[Plan<br>first] --> B[Build it]", &colours)
        .unwrap();
    assert!(whole.starts_with("<svg") && whole.contains("http://www.w3.org/2000/svg"));
    assert!(whole.contains("Build") && !whole.contains("<br>"));

    // As the kit's own page draws them, which the gallery holds: the same size, and the same words where they stand.
    let gallery: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../../gallery/data/diagrams.json")).unwrap();
    for one in gallery
        .iter()
        .filter(|one| one["theme"] == "light" && one["error"].is_null())
    {
        let source = one["source"].as_str().unwrap();
        let drawn = diagrams.draw(source, &colours, 1.).unwrap();
        let near = |a: &serde_json::Value, b: &serde_json::Value| {
            (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1.5
        };
        let (words, theirs) = (
            drawn["words"].as_array().unwrap(),
            one["words"].as_array().unwrap(),
        );
        assert_eq!(words.len(), theirs.len(), "{source}");
        for (word, theirs) in words.iter().zip(theirs) {
            assert!(
                word["text"] == theirs["text"]
                    && ["x", "y", "size"]
                        .iter()
                        .all(|at| near(&word[at], &theirs[at])),
                "{source}: {word} where the kit has {theirs}"
            );
        }
        assert!(near(&drawn["width"], &one["width"]), "{source}");
    }

    // On a display at 1.25 or 1.5 its words are measured there, as the web's are: the web draws the sequence at 537, and the
    // flowchart as tall as at 1.
    let height = |kind: &str, scale: f32| {
        let one = (gallery.iter())
            .find(|one| {
                one["theme"] == "light" && one["source"].as_str().unwrap().starts_with(kind)
            })
            .unwrap();
        let drawn = diagrams.draw(one["source"].as_str().unwrap(), &colours, scale);
        drawn.unwrap()["height"].as_f64().unwrap()
    };
    let heights = |kind: &str| [1., 1.25, 1.5].map(|scale| height(kind, scale).round());
    assert_eq!(heights("sequenceDiagram"), [551., 537., 537.]);
    assert_eq!(heights("flowchart TD"), [761., 761., 761.]);
    assert_eq!(web.pages(), 1, "a page at a time");

    let why = diagrams
        .draw("graph LR\n  A[Plan --> ", &colours, 1.)
        .unwrap_err();
    assert!(why.contains("Parse error"), "{why}");

    // A picture a diagram names is never asked for.
    let (server, port) = listener();
    server.set_nonblocking(true).unwrap();
    let picture = format!(
        "flowchart LR\n  A@{{ img: \"http://127.0.0.1:{port}/a.png\", label: \"Seen\", w: 60, h: 60 }} --> B[On]"
    );
    let _ = diagrams.draw(&picture, &colours, 1.);
    std::thread::sleep(Duration::from_millis(500));
    assert!(server.accept().is_err(), "the picture was asked for");

    let by = Instant::now() + WAIT;
    while diagrams.is_open() || web.pages() > 0 {
        assert!(Instant::now() < by, "its page stayed open");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Opened ahead of one that is coming, it draws in the page that is there.
    diagrams.ready(1.);
    assert!(diagrams.is_open() && web.pages() == 1);
    assert!(diagrams.draw("graph LR\n  A --> B", &colours, 1.).is_ok());
    web.stop();
}

/// The desktop's viewer in a page of the helper's: each kind of file read and shown by its own words, a part of it at a
/// time where it is read so, in the language and the theme it was opened in; and nothing but the file reached.
#[test]
fn a_file_is_shown_in_the_viewer_by_its_kind() {
    use althar_web::viewer::{Bytes, Look, Viewed, open, set_dark};

    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("viewer", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bundle = here.join("../../../desktop/dist/viewer");
    if !bundle.join("index.html").exists() {
        eprintln!("skipped: no {}", bundle.display());
        return;
    }
    let shots = std::env::var_os("ALTHAR_WEB_SHOTS").map(PathBuf::from);
    for (name, format, words) in [
        ("paper.pdf", "pdf", "Refunds on paper"),
        ("letter.docx", "word", "Refunds in a letter"),
        ("deck.pptx", "slides", "Refunds on a slide"),
        ("book.xlsx", "sheet", "Refunds"),
        ("notes.ipynb", "notebook", "Refunds in a notebook"),
        ("table.csv", "table", "Refunds in a table"),
        ("tone.wav", "audio", ""),
    ] {
        // Kept as the artifact store keeps a file, under no name of its own.
        let at = cache.path().join(format!("kept-{format}"));
        std::fs::copy(here.join("tests/files").join(name), &at).unwrap();
        let (tell, events) = mpsc::channel();
        let viewed = Viewed {
            name: name.into(),
            bytes: Bytes::At(at),
            own_app: false,
            made: None,
        };
        let look = Look {
            dark: true,
            locale: "en",
        };
        let hear = move |event| {
            let _ = tell.send(event);
        };
        let page = open(&web, bundle.clone(), viewed, look, (700, 500), hear).unwrap();
        wait_for(
            &events,
            "the viewer's page",
            |event| matches!(event, PageEvent::Said(FromHelper::Address { loading: false, url, .. }) if url.contains("viewer")),
        );
        let devtools = web.devtools(page).unwrap();
        let evaluate = |expression: &str| {
            let asked =
                json!({ "expression": expression, "returnByValue": true, "awaitPromise": true });
            devtools.call("Runtime.evaluate", asked, WAIT).unwrap()["result"]["value"].clone()
        };
        let by = Instant::now() + WAIT;
        loop {
            let ready = evaluate(&format!(
                "document.querySelector('[data-file-viewer={format}]') !== null && document.body.innerText.includes({}) && \
                 document.querySelector('[role=status]') === null",
                json!(words)
            ));
            if ready == json!(true) {
                break;
            }
            assert!(
                Instant::now() < by,
                "{name} didn't show: {}",
                evaluate("document.body.innerText")
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(evaluate("document.documentElement.dataset.theme"), "dark");
        set_dark(&devtools, false);
        assert_eq!(evaluate("document.documentElement.dataset.theme"), "light");
        assert_eq!(
            evaluate("fetch('https://example.com/').then(() => 'reached', () => 'kept out')"),
            "kept out"
        );
        if let Some(out) = &shots {
            std::thread::sleep(Duration::from_millis(500));
            let shot = devtools
                .call("Page.captureScreenshot", json!({}), WAIT)
                .unwrap();
            let png = base64::engine::general_purpose::STANDARD
                .decode(shot["data"].as_str().unwrap())
                .unwrap();
            std::fs::write(out.join(format!("viewer-{format}.png")), png).unwrap();
        }
        web.close(page);
    }
    web.stop();
}

/// A sound longer than is given at once, from a workspace: as long as it is before all of it has come, played on from near
/// its end with what is between left unread, and one that stops coming said as one that can't be played.
#[test]
fn a_long_sound_plays_from_where_the_person_is_with_no_more_read_than_that_takes() {
    use althar_web::viewer::{Bytes, Look, Viewed, open};

    const RATE: usize = 48_000;
    const SECONDS: usize = 600;
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("long-sound", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let bundle = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/viewer");
    if !bundle.join("index.html").exists() {
        eprintln!("skipped: no {}", bundle.display());
        return;
    }
    // Sixteen bits of silence, 57 MB of it.
    let samples = RATE * SECONDS * 2;
    let size = 44 + samples;
    let mut head = Vec::new();
    head.extend(b"RIFF");
    head.extend((36 + samples as u32).to_le_bytes());
    head.extend(b"WAVEfmt ");
    head.extend(16u32.to_le_bytes());
    head.extend([1, 0, 1, 0]);
    head.extend((RATE as u32).to_le_bytes());
    head.extend((RATE as u32 * 2).to_le_bytes());
    head.extend([2, 0, 16, 0]);
    head.extend(b"data");
    head.extend((samples as u32).to_le_bytes());
    let read = Arc::new(Mutex::new(Vec::<u64>::new()));
    let viewed = Viewed {
        name: "long.wav".into(),
        own_app: false,
        made: None,
        bytes: Bytes::Pieces {
            size: size as u64,
            read: {
                let read = read.clone();
                Arc::new(move |from, length| {
                    let mut piece = vec![0; (length as usize).min(size - from as usize)];
                    read.lock().unwrap().push(piece.len() as u64);
                    if (from as usize) < head.len() {
                        let start = &head[from as usize..];
                        let count = start.len().min(piece.len());
                        piece[..count].copy_from_slice(&start[..count]);
                    }
                    Ok(piece)
                })
            },
        },
    };
    let look = Look {
        dark: false,
        locale: "en",
    };
    let page = open(&web, bundle, viewed, look, (700, 500), |_| {}).unwrap();
    let devtools = web.devtools(page).unwrap();
    let evaluate = |expression: &str| {
        let asked =
            json!({ "expression": expression, "returnByValue": true, "awaitPromise": true });
        devtools.call("Runtime.evaluate", asked, WAIT).unwrap()["result"]["value"].clone()
    };
    let until = |expression: &str| {
        let by = Instant::now() + WAIT;
        while evaluate(expression) != json!(true) {
            let stands = evaluate(
                "(() => { const a = document.querySelector('audio'); return a && [a.duration, a.currentTime, a.error?.message] })()",
            );
            assert!(Instant::now() < by, "never {expression}: {stands}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    until(&format!(
        "document.querySelector('audio')?.duration === {SECONDS}"
    ));
    // As the person's own press lets it play.
    let pressed = json!({ "expression": "void 0", "userGesture": true });
    devtools.call("Runtime.evaluate", pressed, WAIT).unwrap();
    evaluate(
        "(() => { const a = document.querySelector('audio'); a.muted = true; a.currentTime = 590; void a.play() })()",
    );
    until("document.querySelector('audio').currentTime > 590.5");
    let taken: u64 = read.lock().unwrap().iter().sum();
    assert!(
        taken < size as u64 / 2,
        "{taken} bytes of {size} were read to play its end"
    );
    web.stop();
}

/// What a WebSocket's server answers its page's key with (RFC 6455).
fn accept_of(key: &str) -> String {
    let bytes = sha1(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes());
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// SHA-1, which a WebSocket's handshake is made with and nothing else here is.
fn sha1(message: &[u8]) -> [u8; 20] {
    let mut hash: [u32; 5] = [
        0x6745_2301,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    let mut padded = message.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend((message.len() as u64 * 8).to_be_bytes());
    for block in padded.chunks(64) {
        let mut words = [0u32; 80];
        for (word, bytes) in words.iter_mut().zip(block.chunks(4)) {
            *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        for at in 16..80 {
            words[at] =
                (words[at - 3] ^ words[at - 8] ^ words[at - 14] ^ words[at - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = hash;
        for (at, word) in words.iter().enumerate() {
            let (mix, add) = match at / 20 {
                0 => ((b & c) | (!b & d), 0x5a82_7999),
                1 => (b ^ c ^ d, 0x6ed9_eba1),
                2 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc_u32),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let next = (a.rotate_left(5))
                .wrapping_add(mix)
                .wrapping_add(e)
                .wrapping_add(add)
                .wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (sum, part) in hash.iter_mut().zip([a, b, c, d, e]) {
            *sum = sum.wrapping_add(part);
        }
    }
    let mut out = [0u8; 20];
    for (bytes, word) in out.chunks_mut(4).zip(hash) {
        bytes.copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// What a page holds is said for assistive technology once something listens: its parts by role and name, where they show,
/// what changes in them as it changes, and nothing once nothing listens.
#[test]
fn a_page_says_what_it_holds_for_assistive_technology() {
    use althar_web::accessible::{Part, Tree};
    fn find<'a>(part: &'a Part, role: &str) -> Option<&'a Part> {
        if part.role == role {
            return Some(part);
        }
        part.children.iter().find_map(|child| find(child, role))
    }
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("accessible", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: serve(
                    "<!doctype html><title>Form</title><body style='margin:0'><h1>A form</h1>\
                     <label>Name <input id=who value=Ada></label><button style='position:absolute;left:20px;top:1000px;width:80px;height:30px'>Send</button>",
                ),
                width: 300,
                height: 200,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: Some("task-accessible".into()),
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    web.send(ToHelper::Accessible { page, on: true });
    let tree = std::cell::RefCell::new(Tree::default());
    let until = |what: &str, there: &dyn Fn(&Part) -> bool| {
        let by = Instant::now() + WAIT;
        loop {
            if tree.borrow().parts().as_ref().is_some_and(there) {
                return;
            }
            match events.recv_timeout(by.saturating_duration_since(Instant::now())) {
                Ok(PageEvent::Said(FromHelper::Accessible { places, said, .. })) => {
                    if !places {
                        tree.borrow_mut().changed(&said);
                    } else if tree.borrow_mut().moved(&said) {
                        // Scrolled: asked for afresh, as the window does.
                        for on in [false, true] {
                            web.send(ToHelper::Accessible { page, on });
                        }
                    }
                }
                Ok(_) => {}
                Err(_) => panic!("never {what}: {:?}", tree.borrow().parts()),
            }
        }
    };
    until("said", &|page| {
        page.name == "Form"
            && find(page, "heading").is_some_and(|part| part.name == "A form")
            && find(page, "textField")
                .is_some_and(|part| part.name == "Name" && part.value == "Ada")
            && find(page, "button").is_some_and(|part| (part.place.x, part.place.y) == (20., 1000.))
    });
    let devtools = web.devtools(page).unwrap();
    let evaluate = |script: &str| {
        devtools
            .call("Runtime.evaluate", json!({ "expression": script }), WAIT)
            .unwrap();
    };
    web.send(ToHelper::Focus {
        page,
        focused: true,
    });
    evaluate("who.value = 'Bob'; who.focus()");
    until("changed", &|page| {
        find(page, "textField").is_some_and(|part| part.value == "Bob" && part.focused)
    });
    evaluate("scrollTo(0, 500)");
    until("scrolled", &|page| {
        find(page, "button").is_some_and(|part| part.place.y == 500.)
    });
    web.stop();
}

/// A page drags what it has with the pointer the window passes on, its picture under it, and takes files dropped on it;
/// words are selected by the button held; and what the page doesn't take opens nothing in its place.
#[test]
fn a_page_drags_what_it_has_and_takes_files_dropped_on_it() {
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("drag", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let page_html = "<html><body style='margin:0;background:#fff;font:16px monospace'>\
        <div id=card draggable=true style='position:absolute;left:20px;top:20px;width:80px;height:40px;background:#00f'></div>\
        <div id=tray style='position:absolute;left:200px;top:20px;width:80px;height:100px;background:#eee'></div>\
        <p id=words style='position:absolute;left:20px;top:140px;margin:0'>one two three</p>\
        <a id=away href='https://example.com/' style='position:absolute;left:20px;top:80px;width:80px;height:30px;background:#0a0'></a>\
        <input id=field style='position:absolute;left:200px;top:140px;width:80px;height:24px;border:0'>\
        <script>var log=[];\
        card.ondragstart=e=>e.dataTransfer.setData('text/plain','the card');\
        card.ondragend=e=>log.push('end '+e.dataTransfer.dropEffect);\
        tray.ondragover=e=>{e.preventDefault();e.dataTransfer.dropEffect=e.dataTransfer.types.includes('Files')?'copy':'move'};\
        tray.ondragleave=e=>log.push('left');\
        tray.ondrop=async e=>{e.preventDefault();var f=e.dataTransfer.files[0];\
        log.push('took '+(f?f.name+': '+await f.text():e.dataTransfer.getData('text/plain')))};\
        </script></body></html>";
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: serve(page_html),
                width: 300,
                height: 200,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: Some("task-drag".into()),
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    let devtools = web.devtools(page).unwrap();
    let evaluate = |script: &str| {
        devtools
            .call(
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true }),
                WAIT,
            )
            .unwrap()["result"]["value"]
            .clone()
    };
    let until = |what: &str, script: &str, expected: &str| {
        let deadline = Instant::now() + WAIT;
        loop {
            let now = evaluate(script);
            if now == expected {
                return;
            }
            assert!(Instant::now() < deadline, "{what}: {now} isn't {expected}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    // Its own document, not the blank one a page has before it goes anywhere, which is complete too.
    until(
        "loaded",
        "document.readyState + ' ' + document.querySelectorAll('#card').length",
        "complete 1",
    );
    until_it_takes_a_press(&web, page, 150.0, 180.0);
    let mouse = |kind, x, y| {
        web.send(ToHelper::Mouse {
            page,
            kind,
            x,
            y,
            button: (kind != MouseKind::Move).then_some(Button::Left),
            clicks: 1,
            modifiers: 0,
        });
        // As a hand moves: a drag begins once the renderer has heard the button and how far it was pulled.
        std::thread::sleep(Duration::from_millis(60));
    };
    let pull = |from: (f32, f32), to: (f32, f32)| {
        mouse(MouseKind::Move, from.0, from.1);
        mouse(MouseKind::Down, from.0, from.1);
        for step in 1..=8 {
            let part = step as f32 / 8.0;
            mouse(
                MouseKind::Move,
                from.0 + (to.0 - from.0) * part,
                from.1 + (to.1 - from.1) * part,
            );
        }
    };

    // The button held, words are selected as the pointer passes over them.
    // To just inside their end, which each system's own font puts elsewhere: past it, the nearest place is the tray's.
    let end = evaluate("words.getBoundingClientRect().right")
        .as_f64()
        .unwrap() as f32
        - 2.0;
    pull((21.0, 150.0), (end, 150.0));
    mouse(MouseKind::Up, end, 150.0);
    until("selected", "getSelection().toString()", "one two three");
    evaluate("getSelection().removeAllRanges()");

    // The card, onto the tray: its picture is under the pointer on the way, over the tray's own grey.
    pull((60.0, 40.0), (240.0, 60.0));
    let blue = |pixels: &[u8]| {
        let at = (60 * 300 + 240) * 4;
        pixels[at] > pixels[at + 1].saturating_add(40)
    };
    wait_for(
        &events,
        "the card's picture over the tray",
        |event| matches!(event, PageEvent::Frame { pixels, width: 300, .. } if blue(pixels)),
    );
    mouse(MouseKind::Up, 240.0, 60.0);
    until("dropped", "log.join(', ')", "took the card, end move");
    wait_for(
        &events,
        "its picture gone",
        |event| matches!(event, PageEvent::Frame { pixels, width: 300, .. } if !blue(pixels)),
    );

    // Given up on the way with Escape: the page hears that nothing came of it.
    evaluate("log=[]");
    pull((60.0, 40.0), (240.0, 60.0));
    for kind in [KeyKind::Down, KeyKind::Up] {
        web.send(ToHelper::Key {
            page,
            kind,
            key_code: 0x1b,
            native: 0,
            character: None,
            modifiers: 0,
        });
    }
    until("given up", "log.join(', ')", "left, end none");
    mouse(MouseKind::Up, 240.0, 60.0);

    // Taken out of the window: what another app could take of it was said, and for the page it is over.
    evaluate("log=[]");
    let _ = events.try_iter().count();
    pull((60.0, 40.0), (240.0, 60.0));
    let said = wait_for(&events, "what is dragged", |event| {
        matches!(event, PageEvent::Said(FromHelper::Dragging { .. }))
    });
    let PageEvent::Said(FromHelper::Dragging {
        text, link, file, ..
    }) = said
    else {
        unreachable!()
    };
    assert_eq!((&*text, &*link, file), ("the card", "", None));
    web.send(ToHelper::Drag {
        page,
        kind: DragKind::Out,
        x: 400.0,
        y: 60.0,
        files: vec![],
        text: String::new(),
        modifiers: 0,
    });
    until("over for the page", "log.join(', ')", "left, end none");
    // A link is its address.
    pull((60.0, 95.0), (150.0, 180.0));
    let said = wait_for(&events, "the link dragged", |event| {
        matches!(event, PageEvent::Said(FromHelper::Dragging { .. }))
    });
    let PageEvent::Said(FromHelper::Dragging { link, .. }) = said else {
        unreachable!()
    };
    assert_eq!(link, "https://example.com/");
    mouse(MouseKind::Up, 150.0, 180.0);

    // Files from the person's desktop: out again, then let go on the tray.
    evaluate("log=[]");
    // By a name not in ASCII, which a session with no locale of its own hasn't the letters of.
    let file = cache.path().join("notes – été.txt");
    std::fs::write(&file, "buy milk").unwrap();
    let files = |kind, x, y| {
        web.send(ToHelper::Drag {
            page,
            kind,
            x,
            y,
            files: vec![file.display().to_string()],
            text: String::new(),
            modifiers: 0,
        });
        std::thread::sleep(Duration::from_millis(60));
    };
    files(DragKind::Over, 240.0, 60.0);
    files(DragKind::Leave, 0.0, 0.0);
    until("left", "log.join(', ')", "left");
    files(DragKind::Over, 230.0, 60.0);
    files(DragKind::Over, 240.0, 60.0);
    files(DragKind::Drop, 240.0, 60.0);
    until(
        "the file taken",
        "log.join(', ')",
        "left, took notes – été.txt: buy milk",
    );

    // Words, or a link's address, from another app: in the field they are let go on.
    for kind in [DragKind::Over, DragKind::Drop] {
        web.send(ToHelper::Drag {
            page,
            kind,
            x: 240.0,
            y: 152.0,
            files: vec![],
            text: "https://example.com/".into(),
            modifiers: 0,
        });
        std::thread::sleep(Duration::from_millis(60));
    }
    until("the words taken", "field.value", "https://example.com/");

    // Where the page takes nothing, neither a file nor its own link opens in its place, and nothing is said of it.
    files(DragKind::Over, 150.0, 180.0);
    files(DragKind::Drop, 150.0, 180.0);
    pull((60.0, 95.0), (150.0, 180.0));
    mouse(MouseKind::Up, 150.0, 180.0);
    std::thread::sleep(Duration::from_millis(500));
    until("still there", "String(log.length)", "2");
    for event in events.try_iter() {
        if let PageEvent::Said(said) = event {
            assert!(
                !matches!(
                    said,
                    FromHelper::Refused { .. } | FromHelper::Outside { .. }
                ),
                "{said:?}"
            );
        }
    }
    web.stop();
}

#[test]
fn a_select_s_list_is_drawn_over_the_page_and_chosen_from() {
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("select", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let page_html = "<html><body style='margin:0;background:#fff'>\
        <select id=pick style='position:absolute;left:20px;top:20px;width:160px;height:28px;font-size:16px'>\
        <option>Apple</option><option>Banana</option><option>Cherry</option></select></body></html>";
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: format!(
                    "data:text/html,{}",
                    page_html.replace(' ', "%20").replace('#', "%23")
                ),
                width: 300,
                height: 200,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: None,
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    let devtools = web.devtools(page).unwrap();
    let evaluate = |script: &str| {
        devtools
            .call(
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true }),
                WAIT,
            )
            .unwrap()["result"]["value"]
            .clone()
    };
    let deadline = Instant::now() + WAIT;
    while evaluate("document.readyState") != "complete" && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    // Below the select, where its list opens, nothing is drawn before it does: how many pixels there aren't the page's
    // white (a list's own ground is white on macOS and Windows; its words never are). Waited for, since a first frame
    // can come before the page's own paint (blank, on Windows).
    let below = |pixels: &[u8]| {
        (56..120usize)
            .flat_map(|y| (24..176usize).map(move |x| (y * 300 + x) * 4))
            .filter(|&at| pixels[at..at + 3] != [255, 255, 255])
            .count()
    };
    wait_for(
        &events,
        "the page drawn",
        |event| matches!(event, PageEvent::Frame { pixels, .. } if below(pixels) == 0),
    );
    web.send(ToHelper::Focus {
        page,
        focused: true,
    });
    // A click before the page has drawn what it hit-tests against lands nowhere: clicked until the select has focus,
    // which the click that opens its list gives it.
    let deadline = Instant::now() + WAIT;
    loop {
        for kind in [MouseKind::Move, MouseKind::Down, MouseKind::Up] {
            web.send(ToHelper::Mouse {
                page,
                kind,
                x: 60.0,
                y: 34.0,
                button: Some(Button::Left),
                clicks: 1,
                modifiers: 0,
            });
        }
        std::thread::sleep(Duration::from_millis(300));
        if evaluate("document.activeElement && document.activeElement.id") == "pick"
            || Instant::now() >= deadline
        {
            break;
        }
    }
    // Its list is drawn into the page's frame, where white was.
    wait_for(
        &events,
        "the list drawn",
        |event| matches!(event, PageEvent::Frame { pixels, .. } if below(pixels) > 0),
    );
    // Chosen from with the keys a person would press.
    for key_code in [0x28, 0x28, 0x0d] {
        web.send(ToHelper::Key {
            page,
            kind: KeyKind::Down,
            key_code,
            native: 0,
            character: None,
            modifiers: 0,
        });
        web.send(ToHelper::Key {
            page,
            kind: KeyKind::Up,
            key_code,
            native: 0,
            character: None,
            modifiers: 0,
        });
    }
    let deadline = Instant::now() + WAIT;
    while evaluate("document.getElementById('pick').value") != "Cherry" && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(evaluate("document.getElementById('pick').value"), "Cherry");
    // And the list goes from the frame once chosen.
    wait_for(
        &events,
        "the list gone",
        |event| matches!(event, PageEvent::Frame { pixels, .. } if below(pixels) == 0),
    );
    web.stop();
}

#[test]
fn a_canvas_version_is_drawn_from_the_artifact_store_and_exported_as_a_pdf() {
    use althar_web::canvases::download::print_to_pdf_params;
    use althar_web::canvases::manifest::{
        CanvasFile, CanvasManifest, artifact_path, manifest_bytes,
    };
    use althar_web::canvases::shown::Canvases;
    use althar_web::canvases::views::CanvasTarget;
    use sha2::{Digest, Sha256};
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("canvas-store", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let hex = |bytes: &[u8]| {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let store = tempfile::tempdir().unwrap();
    let keep = |bytes: &[u8]| {
        let digest = hex(bytes);
        let path = artifact_path(store.path(), &digest);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
        digest
    };
    let (_althar, port) = listener();
    let html = format!(
        "<!doctype html><html><head><title>Plan</title><link rel=stylesheet href=style.css></head><body>\
         <h1>The plan</h1><p id=said>drawn</p><script>fetch('http://127.0.0.1:{port}/').then(()=>document.title='reached',()=>document.title='Plan, kept out')</script></body></html>"
    );
    let css = b"h1 { color: rgb(200, 30, 30) }";
    let files = vec![
        CanvasFile::new(
            "index.html",
            &keep(html.as_bytes()),
            html.len() as u64,
            "text/html",
        ),
        CanvasFile::new("style.css", &keep(css), css.len() as u64, "text/css"),
    ];
    let manifest = keep(&manifest_bytes(&CanvasManifest {
        entry: "index.html".into(),
        files,
    }));
    let canvases = Canvases::new(web.clone(), store.path().into(), String::new());
    canvases.set_listening(vec![port]);
    let target = CanvasTarget {
        project_id: "proj_0123456789abcdef0123456789abcdef".into(),
        canvas_id: "cnv_0123456789abcdef0123456789abcdef".into(),
        version: 3,
        manifest,
        boards: false,
    };
    let (tell, events) = mpsc::channel();
    let (load, loads) = mpsc::channel();
    let page = canvases
        .open(
            &target,
            600,
            400,
            1.0,
            move |event| {
                let _ = tell.send(event);
            },
            move |status| {
                let _ = load.send(status);
            },
        )
        .unwrap();
    wait_for(
        &events,
        "the canvas kept from Althar",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "Plan, kept out"),
    );
    assert_eq!(
        loads.try_iter().collect::<Vec<_>>(),
        [200],
        "said once a load"
    );
    let devtools = web.devtools(page).unwrap();
    let colour = devtools
        .call("Runtime.evaluate", json!({ "expression": "getComputedStyle(document.querySelector('h1')).color", "returnByValue": true }), WAIT)
        .unwrap();
    assert_eq!(
        colour["result"]["value"], "rgb(200, 30, 30)",
        "its stylesheet came from the store too"
    );
    let missing = devtools
        .call("Runtime.evaluate", json!({ "expression": "fetch('nothing.js').then(r=>r.status)", "returnByValue": true, "awaitPromise": true }), WAIT)
        .unwrap();
    assert_eq!(
        missing["result"]["value"], 404,
        "anything not in the manifest is a 404"
    );
    // What it keeps is there when it opens again, and goes with it once it is deleted.
    let keeps = |script: &str| {
        let said = devtools.call(
            "Runtime.evaluate",
            json!({ "expression": script, "returnByValue": true }),
            WAIT,
        );
        said.unwrap()["result"]["value"].clone()
    };
    keeps("localStorage.setItem('draft', 'mine')");
    canvases
        .forget(&target.project_id, "cnv_ffffffffffffffffffffffffffffffff")
        .unwrap();
    assert_eq!(keeps("localStorage.getItem('draft')"), "mine");
    canvases
        .forget(&target.project_id, &target.canvas_id)
        .unwrap();
    let deadline = Instant::now() + WAIT;
    while !keeps("localStorage.getItem('draft')").is_null() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(keeps("localStorage.getItem('draft')").is_null());
    // Its navigations are steered as canvasNavigation steers them: another version nowhere, the web to the browser.
    let go = |to: &str| {
        devtools
            .call(
                "Runtime.evaluate",
                json!({ "expression": format!("location.href = {}", json!(to)) }),
                WAIT,
            )
            .ok();
    };
    go("althar-canvas://cnv_0123456789abcdef0123456789abcdef/v2/");
    wait_for(
        &events,
        "another version refused",
        |event| matches!(event, PageEvent::Said(FromHelper::Refused { url, .. }) if url.contains("/v2/")),
    );
    go("https://example.com/elsewhere");
    wait_for(
        &events,
        "the web sent to the browser",
        |event| matches!(event, PageEvent::Said(FromHelper::Popup { url, .. }) if url == "https://example.com/elsewhere"),
    );
    let still = devtools
        .call(
            "Runtime.evaluate",
            json!({ "expression": "location.pathname", "returnByValue": true }),
            WAIT,
        )
        .unwrap();
    assert_eq!(still["result"]["value"], "/v3/", "still at its version");
    let pdf = devtools
        .call("Page.printToPDF", print_to_pdf_params(false), WAIT)
        .unwrap();
    let pdf = base64::engine::general_purpose::STANDARD
        .decode(pdf["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(&pdf[0..4], b"%PDF");
    if let Some(out) = std::env::var_os("ALTHAR_WEB_SHOTS") {
        std::fs::write(PathBuf::from(out).join("canvas.pdf"), &pdf).unwrap();
    }
    web.stop();
}

/// Each kind of canvas downloads as each format it offers, where the person says: drawn in a page nobody sees, at the
/// size asked, and a download that fails leaves what was there before.
#[test]
fn a_canvas_and_a_board_of_it_download_as_each_format() {
    use althar_web::canvases::board_download::BoardFormat;
    use althar_web::canvases::boards::GroundDownload;
    use althar_web::canvases::drawn::{DownloadFormat, Saves};
    use althar_web::canvases::manifest::{
        CanvasFile, CanvasManifest, artifact_path, manifest_bytes,
    };
    use althar_web::canvases::shown::Canvases;
    use althar_web::canvases::views::CanvasTarget;
    use sha2::{Digest, Sha256};
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("canvas-download", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let store = tempfile::tempdir().unwrap();
    let keep = |bytes: &[u8]| {
        let digest: String = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let path = artifact_path(store.path(), &digest);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
        digest
    };
    let canvas = |number: u32, files: &[(&str, &str, &str)]| CanvasTarget {
        project_id: "proj_0123456789abcdef0123456789abcdef".into(),
        canvas_id: "cnv_0123456789abcdef0123456789abcdef".into(),
        version: number,
        manifest: keep(&manifest_bytes(&CanvasManifest {
            entry: files[0].0.into(),
            files: (files.iter())
                .map(|(name, text, kind)| {
                    CanvasFile::new(name, &keep(text.as_bytes()), text.len() as u64, kind)
                })
                .collect(),
        })),
        boards: false,
    };
    // A page's pixel, and the picture's size: red, green, blue, how far it covers.
    let picture = |path: &std::path::Path, x: u32, y: u32| {
        let decoder =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        let samples = info.color_type.samples();
        let at = (y as usize * info.width as usize + x as usize) * samples;
        let mut pixel = pixels[at..at + samples].to_vec();
        pixel.resize(4, 255);
        (info.width, info.height, pixel)
    };
    let canvases = Canvases::new(web.clone(), store.path().into(), String::new());
    let to = tempfile::tempdir().unwrap();
    let save = |target: &CanvasTarget, format, extension: &str| {
        let download = canvases.download(target, "The plan", format, None).unwrap();
        assert_eq!(
            download.saves,
            Saves::File {
                name: "The plan".into(),
                extension: extension.into()
            }
        );
        let path = to.path().join(format!("{}.{extension}", target.version));
        canvases.save(&download, &path).unwrap()
    };

    // A page, as tall as what is in it, its script run and its pictures waited for.
    let page = canvas(
        1,
        &[
            (
                "index.html",
                "<!doctype html><body style='margin:0'><div id=a style='height:1200px'></div><div style='height:300px;background:#00f'></div>\
                 <script>document.getElementById('a').style.background='#f00'</script>",
                "text/html",
            ),
            ("deep/notes.txt", "kept", "text/plain"),
        ],
    );
    let png = save(&page, DownloadFormat::Png, "png");
    if let Some(out) = std::env::var_os("ALTHAR_WEB_SHOTS") {
        std::fs::copy(&png, PathBuf::from(out).join("canvas.png")).unwrap();
    }
    assert_eq!(picture(&png, 700, 600), (1440, 1500, vec![255, 0, 0, 255]));
    assert_eq!(picture(&png, 1439, 1400).2, [0, 0, 255, 255]);
    // One as tall as the window first, which asks something as it loads, is as tall in the picture: the window it is laid
    // out in doesn't grow with it.
    let first = "<!doctype html><body style='margin:0'><script>alert('hello')</script><div style='height:100vh;background:#f00'></div>\
         <div style='height:300px;background:#00f'></div>";
    let full = save(
        &canvas(7, &[("index.html", first, "text/html")]),
        DownloadFormat::Png,
        "png",
    );
    assert_eq!(picture(&full, 700, 850), (1440, 1200, vec![255, 0, 0, 255]));
    assert_eq!(picture(&full, 700, 950).2, [0, 0, 255, 255]);
    let pdf = std::fs::read(save(&page, DownloadFormat::Pdf, "pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    let files = canvases
        .download(&page, "The plan", DownloadFormat::Files, None)
        .unwrap();
    assert_eq!(files.saves, Saves::Folder);
    let first = canvases.save(&files, to.path()).unwrap();
    assert_eq!(first, to.path().join("The plan"));
    assert_eq!(
        std::fs::read_to_string(first.join("deep").join("notes.txt")).unwrap(),
        "kept"
    );
    // Again, it goes beside the first rather than into it.
    assert_eq!(
        canvases.save(&files, to.path()).unwrap(),
        to.path().join("The plan-2")
    );

    // A drawing at twice its size, on nothing.
    let drawing = canvas(
        2,
        &[(
            "logo.svg",
            "<svg xmlns='http://www.w3.org/2000/svg' width='60' height='40'><rect width='30' height='40' fill='#0f0'/></svg>",
            "image/svg+xml",
        )],
    );
    let png = save(&drawing, DownloadFormat::Png, "png");
    assert_eq!(picture(&png, 20, 40), (120, 80, vec![0, 255, 0, 255]));
    assert_eq!(
        picture(&png, 100, 40).2[3],
        0,
        "clear where nothing is drawn"
    );
    let source = std::fs::read_to_string(save(&drawing, DownloadFormat::Source, "svg")).unwrap();
    assert!(source.starts_with("<svg"));

    // One that isn't a drawing says so, and leaves the file that was there.
    let broken = canvas(3, &[("logo.svg", "<p>not one</p>", "image/svg+xml")]);
    let was = to.path().join("3.png");
    std::fs::write(&was, "mine").unwrap();
    let said = althar_words::words().main.app.canvases;
    let download = canvases
        .download(&broken, "The plan", DownloadFormat::Png, None)
        .unwrap();
    assert_eq!(canvases.save(&download, &was), Err(said.not_svg.into()));
    assert_eq!(std::fs::read_to_string(&was).unwrap(), "mine");
    assert!(
        std::fs::read_dir(to.path())
            .unwrap()
            .flatten()
            .all(|entry| !entry.file_name().to_string_lossy().starts_with('.')),
        "nothing half written is left"
    );
    assert_eq!(
        canvases
            .download(&page, "The plan", DownloadFormat::Source, None)
            .err(),
        Some(said.format.into())
    );

    // Boards: each its own picture in its page's folder, or one page each of a PDF; and one alone, larger.
    let colour =
        |colour: &str| format!("<!doctype html><body style='margin:0;background:{colour}'>");
    let (red, blue) = (colour("#f00"), colour("#00f"));
    let boards = canvas(
        4,
        &[
            (
                "canvas.json",
                r#"{"boards":[{"name":"Start","file":"start.html","width":400,"height":300},{"name":"End","file":"end.html","width":200,"height":500}]}"#,
                "application/json",
            ),
            ("start.html", &red, "text/html"),
            ("end.html", &blue, "text/html"),
        ],
    );
    let every = canvases
        .download(&boards, "Flow", DownloadFormat::Png, None)
        .unwrap();
    assert_eq!(every.saves, Saves::Folder);
    let folder = canvases.save(&every, to.path()).unwrap();
    let page = std::fs::read_dir(&folder).unwrap().next().unwrap().unwrap();
    assert_eq!(
        picture(&page.path().join("Start.png"), 10, 10),
        (400, 300, vec![255, 0, 0, 255])
    );
    assert_eq!(
        picture(&page.path().join("End.png"), 199, 499),
        (200, 500, vec![0, 0, 255, 255])
    );
    let pdf = std::fs::read(save(&boards, DownloadFormat::Pdf, "pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    let one = |board, format, scale| {
        canvases.board_download(
            &boards,
            &GroundDownload {
                page: 0,
                board,
                format,
                scale,
            },
        )
    };
    let end = one(1, BoardFormat::Png, 3).unwrap();
    assert_eq!(
        end.saves,
        Saves::File {
            name: "End@3x".into(),
            extension: "png".into()
        }
    );
    let end = canvases.save(&end, &to.path().join("end.png")).unwrap();
    assert_eq!(picture(&end, 599, 1499), (600, 1500, vec![0, 0, 255, 255]));
    let jpg = one(0, BoardFormat::Jpg, 1).unwrap();
    let jpg = canvases.save(&jpg, &to.path().join("start.jpg")).unwrap();
    assert!(std::fs::read(jpg).unwrap().starts_with(&[0xff, 0xd8]));
    assert_eq!(
        one(2, BoardFormat::Png, 1).err(),
        Some(said.no_board.into())
    );
    assert_eq!(
        one(0, BoardFormat::Svg, 1).err(),
        Some(said.board_format.into())
    );
    web.stop();
}

/// A canvas of boards is laid out by Althar's ground in a world of its own: its boards drawn, a part pointed at with a
/// picture of it, a comment's pin pressed, its keys heard, and all of it again as it was once the page loads again.
#[test]
fn a_canvas_of_boards_is_laid_out_and_pointed_at() {
    use althar_web::canvases::boards::{
        GroundChange, GroundPart, GroundPin, GroundTool, boards_at,
    };
    use althar_web::canvases::ground::{Ground, Laid, News};
    use althar_web::canvases::manifest::{
        CanvasFile, CanvasManifest, artifact_path, manifest_bytes,
    };
    use althar_web::canvases::shown::Canvases;
    use althar_web::canvases::views::CanvasTarget;
    use sha2::{Digest, Sha256};
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("canvas-boards", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    // The ground's script, as Electron's build makes it (`vp build --config vite.ground.config.ts` in apps/desktop).
    let script_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/overlay/ground.js");
    let Ok(script) = std::fs::read_to_string(&script_path) else {
        eprintln!("skipped: no ground at {}", script_path.display());
        return;
    };
    let store = tempfile::tempdir().unwrap();
    let keep = |bytes: &[u8]| {
        let digest: String = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let path = artifact_path(store.path(), &digest);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
        digest
    };
    let file = |name: &str, bytes: &str, kind: &str| {
        CanvasFile::new(name, &keep(bytes.as_bytes()), bytes.len() as u64, kind)
    };
    let manifest = keep(&manifest_bytes(&CanvasManifest {
        entry: "canvas.json".into(),
        files: vec![
            file(
                "canvas.json",
                r#"{"boards":[{"name":"Start","file":"start.html","width":400,"height":300}]}"#,
                "application/json",
            ),
            file(
                "start.html",
                "<!doctype html><body style='margin:0;background:#fff'><button id=go style='position:absolute;left:100px;top:100px;width:200px;height:100px;border:0;background:#f00'>Go</button></body>",
                "text/html",
            ),
        ],
    }));
    let boards = boards_at(store.path(), &manifest).expect("its boards");
    let canvases = Canvases::new(web.clone(), store.path().into(), String::new());
    let target = CanvasTarget {
        project_id: "proj_0123456789abcdef0123456789abcdef".into(),
        canvas_id: "cnv_0123456789abcdef0123456789abcdef".into(),
        version: 1,
        manifest,
        boards: true,
    };
    let (tell, events) = mpsc::channel();
    let page = canvases
        .open(
            &target,
            800,
            600,
            1.0,
            move |event| {
                let _ = tell.send(event);
            },
            |_| {},
        )
        .unwrap();
    let devtools = web.devtools(page).unwrap();
    let (say, news) = mpsc::channel();
    let ground = Ground::start(
        devtools.clone(),
        Laid {
            script,
            boards,
            locale: "en".into(),
            chip: None,
            wanted: Default::default(),
        },
        move |said| {
            let _ = say.send(said);
        },
    );
    let hear = |what: &str, wanted: &dyn Fn(&News) -> bool| {
        let by = Instant::now() + WAIT;
        loop {
            match news.recv_timeout(by.saturating_duration_since(Instant::now())) {
                Ok(said) if wanted(&said) => return said,
                Ok(_) => {}
                Err(_) => panic!("never heard: {what}"),
            }
        }
    };
    hear("drawn", &|said| *said == News::Drawn);
    // The board's own red, somewhere in the view: where its button is to be pressed.
    let red = |pixels: &[u8]| {
        (0..pixels.len())
            .step_by(4)
            .find(|&at| pixels[at..at + 3] == [0, 0, 255])
            .map(|at| ((at / 4 % 800) as f32, (at / 4 / 800) as f32))
    };
    let mut at = (0.0, 0.0);
    wait_for(&events, "the board drawn", |event| match event {
        PageEvent::Frame { pixels, .. } => red(pixels).is_some_and(|found| {
            at = found;
            true
        }),
        _ => false,
    });
    ground.change(&GroundChange {
        tool: Some(GroundTool::Point),
        ..Default::default()
    });
    hear(
        "the tool",
        &|said| matches!(said, News::State(state) if state["tool"] == "point"),
    );
    web.send(ToHelper::Focus {
        page,
        focused: true,
    });
    for kind in [MouseKind::Move, MouseKind::Down, MouseKind::Up] {
        web.send(ToHelper::Mouse {
            page,
            kind,
            x: at.0 + 5.0,
            y: at.1 + 5.0,
            button: (kind != MouseKind::Move).then_some(Button::Left),
            clicks: 1,
            modifiers: 0,
        });
        std::thread::sleep(Duration::from_millis(60));
    }
    let News::Pointed(pointed) = hear("a part pointed at", &|said| {
        matches!(said, News::Pointed(_))
    }) else {
        unreachable!()
    };
    assert_eq!(
        (&*pointed.board, &*pointed.picked.label),
        ("Start", "button#go")
    );
    assert_eq!(pointed.picked.text, "Go");
    let crop = pointed.crop.as_ref().expect("a picture of it");
    assert_eq!(&crop[1..4], b"PNG");

    let part = GroundPart {
        page: pointed.page.clone(),
        board: "Start".into(),
        selector: pointed.picked.selector.clone(),
    };
    let find = |selector: &str| {
        let (tell, found) = mpsc::channel();
        let part = GroundPart {
            selector: selector.into(),
            ..part.clone()
        };
        ground.find(part, move |found| {
            let _ = tell.send(found);
        });
        found.recv_timeout(WAIT).unwrap()
    };
    assert_eq!(find(&part.selector).expect("found again").picked.text, "Go");
    assert_eq!(find("#gone"), None);
    ground.clear();
    ground.pins(vec![GroundPin {
        n: 7,
        page: part.page.clone(),
        board: part.board.clone(),
        selector: part.selector.clone(),
        answered: false,
        draft: true,
    }]);
    for kind in [KeyKind::Down, KeyKind::Up] {
        web.send(ToHelper::Key {
            page,
            kind,
            key_code: 0xdd,
            native: 0,
            character: Some(']'),
            modifiers: 0,
        });
    }
    // A key a page reads by its character is typed by one line more, as the window sends it.
    hear("a newer version asked for", &|said| {
        *said == News::Key("newer".into())
    });

    // Loaded again, it is laid out as it was: the hand, and its pins.
    ground.change(&GroundChange {
        tool: Some(GroundTool::Hand),
        ..Default::default()
    });
    hear(
        "the hand",
        &|said| matches!(said, News::State(state) if state["tool"] == "hand"),
    );
    web.send(ToHelper::Move {
        page,
        to: "reload".into(),
    });
    let laid = std::cell::RefCell::new(None);
    hear("drawn again", &|said| {
        if let News::State(state) = said {
            *laid.borrow_mut() = Some(state["tool"].clone());
        }
        *said == News::Drawn
    });
    assert_eq!(laid.into_inner().expect("how it was laid out"), "hand");
    web.stop();
}

#[test]
fn an_input_method_s_composition_shows_in_the_page_and_its_commit_is_typed() {
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("ime", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let html = "<html><body><input id=field style='position:absolute;left:10px;top:10px;width:200px;height:30px'></body></html>";
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: format!(
                    "data:text/html,{}",
                    html.replace(' ', "%20").replace('#', "%23")
                ),
                width: 300,
                height: 100,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: None,
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    let devtools = web.devtools(page).unwrap();
    let evaluate = |script: &str| {
        devtools
            .call(
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true }),
                WAIT,
            )
            .unwrap()["result"]["value"]
            .clone()
    };
    let deadline = Instant::now() + WAIT;
    while evaluate("document.readyState") != "complete" && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    wait_for(&events, "a frame", |event| {
        matches!(event, PageEvent::Frame { .. })
    });
    web.send(ToHelper::Focus {
        page,
        focused: true,
    });
    let deadline = Instant::now() + WAIT;
    while evaluate("document.activeElement && document.activeElement.id") != "field"
        && Instant::now() < deadline
    {
        for kind in [MouseKind::Move, MouseKind::Down, MouseKind::Up] {
            web.send(ToHelper::Mouse {
                page,
                kind,
                x: 60.0,
                y: 25.0,
                button: Some(Button::Left),
                clicks: 1,
                modifiers: 0,
            });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    evaluate(
        "window.composing = []; field.addEventListener('compositionupdate', e => composing.push(e.data))",
    );
    web.send(ToHelper::Compose {
        page,
        text: "にほ".into(),
        from: 2,
        to: 2,
    });
    let deadline = Instant::now() + WAIT;
    while evaluate("document.getElementById('field').value") != "にほ" && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(
        evaluate("document.getElementById('field').value"),
        "にほ",
        "composing shows in the field"
    );
    // The page says where the composition is, for the candidate window.
    wait_for(
        &events,
        "the caret",
        |event| matches!(event, PageEvent::Said(FromHelper::Caret { width, .. }) if *width > 0),
    );
    web.send(ToHelper::Text {
        page,
        text: "日本".into(),
    });
    let deadline = Instant::now() + WAIT;
    while evaluate("document.getElementById('field').value") != "日本" && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(
        evaluate("document.getElementById('field').value"),
        "日本",
        "the commit replaces the composition"
    );
    assert_eq!(
        evaluate("composing[0]"),
        "にほ",
        "the page heard the composition as one"
    );
    web.stop();
}

#[test]
fn a_page_beside_the_conversation_goes_only_where_the_guards_let_it() {
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("guards", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let url = serve("<html><head><title>Start</title></head><body>start</body></html>");
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: url.clone(),
                width: 400,
                height: 300,
                scale: 1.0,
                purpose: Purpose::Beside,
                // Its own, as every page beside a conversation has: one that keeps nothing is refused notifications with no word.
                profile: Some("task-guards".into()),
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    wait_for(
        &events,
        "the first load",
        |event| matches!(event, PageEvent::Said(FromHelper::Address { loading: false, url, .. }) if !url.is_empty()),
    );
    counted(&web, page, "guards");
    let devtools = web.devtools(page).unwrap();
    let run = |script: &str| {
        // A script that sends the page elsewhere may lose its context before it answers: what it did is what counts.
        let _ = devtools.call(
            "Runtime.evaluate",
            json!({ "expression": script, "returnByValue": true, "userGesture": true }),
            WAIT,
        );
    };
    // A page sending itself to anything but a web page is refused where it is. (A `file:` address Chromium refuses
    // itself, before the guards are asked.)
    run("location.href = 'althar-canvas://c1/v1/'");
    wait_for(
        &events,
        "the scheme refused",
        |event| matches!(event, PageEvent::Said(FromHelper::Refused { url, why, .. }) if url.starts_with("althar-canvas:") && why == "scheme"),
    );
    // A sign-in of Althar's own service goes to the person's browser.
    run("location.href = 'https://claude.ai/login'");
    wait_for(
        &events,
        "the sign-in sent outside",
        |event| matches!(event, PageEvent::Said(FromHelper::Outside { url, .. }) if url == "https://claude.ai/login"),
    );
    // A download is never kept here: refused, and offered to the person's browser.
    run(
        "const a = document.createElement('a'); a.href = '/report.pdf'; a.download = 'report.pdf'; document.body.append(a); a.click()",
    );
    wait_for(
        &events,
        "the download refused",
        |event| matches!(event, PageEvent::Said(FromHelper::Download { name, offered: Some(offered), .. }) if name == "report.pdf" && offered.ends_with("/report.pdf")),
    );
    // No page gets notifications or its location. (The camera and the screen are refused and said too, on a computer
    // that has them; this one has none.)
    let asked = devtools
        .call(
            "Runtime.evaluate",
            json!({
                "expression": "Promise.all([Notification.requestPermission(), new Promise(done => navigator.geolocation.getCurrentPosition(() => done('granted'), e => done('denied ' + e.code)))]).then(all => all.join(', '))",
                "returnByValue": true, "awaitPromise": true, "userGesture": true,
            }),
            WAIT,
        )
        .unwrap();
    assert_eq!(asked["result"]["value"], "denied, denied 1");
    let host = url.trim_start_matches("http://").trim_end_matches('/');
    // Each is said, with who asked, and the next time the page is there too: Chromium keeps no refusal of its own.
    let ask = |script: &str, what: &str| {
        for _ in 0..2 {
            run(script);
            wait_for(
                &events,
                what,
                |event| matches!(event, PageEvent::Said(FromHelper::Asked { what: said, host: from, .. }) if said == what && from == host),
            );
            run("location.reload()");
            wait_for(&events, "the page loaded again", |event| {
                matches!(
                    event,
                    PageEvent::Said(FromHelper::Address { loading: false, .. })
                )
            });
        }
    };
    ask("Notification.requestPermission()", "notifications");
    ask(
        "navigator.geolocation.getCurrentPosition(() => {}, () => {})",
        "location",
    );
    ask(
        "navigator.requestMIDIAccess().catch(() => {})",
        "MIDI devices",
    );
    ask(
        "navigator.clipboard.readText().catch(() => {})",
        "clipboard",
    );
    // No device is ever chosen for one: each chooser is answered with none.
    for (script, none) in [
        (
            "navigator.hid.requestDevice({ filters: [] }).then(all => String(all.length))",
            "0",
        ),
        (
            "navigator.serial.requestPort().catch(e => e.name)",
            "NotFoundError",
        ),
        (
            "navigator.usb.requestDevice({ filters: [] }).catch(e => e.name)",
            "NotFoundError",
        ),
    ] {
        let chosen = devtools
            .call(
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true, "awaitPromise": true, "userGesture": true }),
                WAIT,
            )
            .unwrap();
        assert_eq!(chosen["result"]["value"], none, "{script}");
    }
    // A sign-in come to by a redirect starts again in the browser from what was asked for.
    let redirects = redirecting("https://claude.ai/login?visit=1");
    run(&format!("location.href = {}", json!(redirects)));
    wait_for(
        &events,
        "the sign-in a redirect came to",
        |event| matches!(event, PageEvent::Said(FromHelper::Outside { url, from: Some(from), .. }) if url.ends_with("?visit=1") && *from == redirects),
    );
    // The bar follows a page that moves itself without loading.
    run("history.pushState(null, '', '/within')");
    wait_for(
        &events,
        "the address the page gave itself",
        |event| matches!(event, PageEvent::Said(FromHelper::Address { url, loading: false, can_back: true, .. }) if url.ends_with("/within")),
    );
    // A pop-up opens in the same view.
    run(&format!("window.open({})", json!(format!("{url}next"))));
    wait_for(
        &events,
        "the pop-up in the same view",
        |event| matches!(event, PageEvent::Said(FromHelper::Address { url: at, loading: false, .. }) if at.ends_with("/next")),
    );
    web.stop();
}

#[test]
fn a_dialog_holds_the_page_until_the_agent_answers_it() {
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("dialog", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let url = serve("<html><head><title>Ask</title></head><body>ask</body></html>");
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url,
                width: 300,
                height: 200,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: None,
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    wait_for(
        &events,
        "the load",
        |event| matches!(event, PageEvent::Said(FromHelper::Address { loading: false, url, .. }) if !url.is_empty()),
    );
    let devtools = web.devtools(page).unwrap();
    // A confirm, asked as the page runs, which holds it until answered.
    devtools
        .call("Runtime.evaluate", json!({ "expression": "setTimeout(() => { document.title = confirm('Go on?') ? 'yes' : 'no' }, 10)" }), WAIT)
        .unwrap();
    wait_for(
        &events,
        "the dialog",
        |event| matches!(event, PageEvent::Said(FromHelper::Dialog { kind, message, .. }) if kind == "confirm" && message == "Go on?"),
    );
    // Held: the page waits on it (a script would run only after it), until it is answered.
    std::thread::sleep(Duration::from_millis(300));
    web.send(ToHelper::Answer {
        page,
        accept: true,
        text: None,
    });
    wait_for(&events, "the dialog closed", |event| {
        matches!(event, PageEvent::Said(FromHelper::DialogClosed { .. }))
    });
    wait_for(
        &events,
        "the page going on",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "yes"),
    );
    // A prompt answered with words.
    devtools
        .call("Runtime.evaluate", json!({ "expression": "setTimeout(() => { document.title = 'name ' + prompt('Name?', 'x') }, 10)" }), WAIT)
        .unwrap();
    wait_for(
        &events,
        "the prompt",
        |event| matches!(event, PageEvent::Said(FromHelper::Dialog { kind, default, .. }) if kind == "prompt" && default == "x"),
    );
    web.send(ToHelper::Answer {
        page,
        accept: true,
        text: Some("Ada".into()),
    });
    wait_for(
        &events,
        "the prompt's answer",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "name Ada"),
    );
    web.stop();
}

/// A dialog the page opened before anyone came to see it is there for the view that comes, and its answer reaches the page.
#[test]
fn a_dialog_open_already_is_said_to_the_view_that_comes() {
    use althar_web::beside::Beside;
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("asked-before", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let url = serve(
        "<html><head><title>Asks</title></head><body><script>setTimeout(() => { document.title = 'Said ' + prompt('Whose?', 'Ana') }, 300)</script></body></html>",
    );
    let beside = Beside::new(web.clone(), String::new());
    let owner = "task_0000000000000000000000000000a5ed";
    beside.person_open(owner, &url).unwrap();
    // Long enough for it to have asked, with no view to hear it.
    std::thread::sleep(Duration::from_secs(2));
    let (page, events) = beside.watch(owner).expect("the page");
    wait_for(
        &events,
        "the dialog open already",
        |event| matches!(event, PageEvent::Said(FromHelper::Dialog { kind, message, default, .. }) if kind == "prompt" && message == "Whose?" && default == "Ana"),
    );
    web.send(ToHelper::Answer {
        page,
        accept: true,
        text: Some("Béla".into()),
    });
    wait_for(
        &events,
        "its answer",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "Said Béla"),
    );
    // Answered, it isn't said again.
    let (_, again) = beside.watch(owner).expect("the page");
    std::thread::sleep(Duration::from_millis(300));
    let said = again
        .try_iter()
        .any(|event| matches!(event, PageEvent::Said(FromHelper::Dialog { .. })));
    assert!(!said, "a dialog answered was said again");
    web.stop();
}

#[test]
fn pages_not_on_show_past_the_few_kept_sleep_and_wake_where_they_were() {
    use althar_web::beside::{Beside, KEPT_HIDDEN};
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("sleep", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let overlay_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/overlay/overlay.js");
    let Ok(overlay) = std::fs::read_to_string(&overlay_path) else {
        eprintln!("skipped: no overlay at {}", overlay_path.display());
        return;
    };
    let url = serve("<html><head><title>Kept</title></head><body><h1>Kept</h1></body></html>");
    let beside = Beside::new(web.clone(), overlay);
    let owners: Vec<String> = (0..5).map(|n| format!("task_{n:032x}")).collect();
    let said = |owner: &str, call: Value| {
        beside
            .call(&json!(owner), &call)
            .map(|done| done["text"].as_str().unwrap_or("").to_owned())
    };
    // The first is read on a phone's viewport, with something in its log.
    let open = json!({ "op": "open", "url": format!("{url}{}", owners[0]) });
    said(&owners[0], open).unwrap();
    said(&owners[0], json!({ "op": "viewport", "viewport": "phone" })).unwrap();
    let logs = json!({ "op": "evaluate", "script": "console.log('one'); console.log('two')" });
    said(&owners[0], logs).unwrap();
    let read = said(&owners[0], json!({ "op": "snapshot" })).unwrap();
    assert!(read.contains("Kept"), "{read}");
    let log = said(
        &owners[0],
        json!({ "op": "logs", "since": 0, "kind": "all" }),
    )
    .unwrap();
    let mark = log
        .rsplit("Log mark: ")
        .next()
        .and_then(|mark| mark.trim_end_matches('.').parse::<u64>().ok())
        .unwrap_or_else(|| panic!("a mark in {log}"));
    assert!(mark >= 2, "{log}");
    for owner in &owners[1..] {
        let opened = beside
            .call(
                &json!(owner),
                &json!({ "op": "open", "url": format!("{url}{owner}") }),
            )
            .unwrap();
        assert!(
            opened["text"].as_str().unwrap().starts_with("Opened"),
            "{opened}"
        );
    }
    // None is on show: past the few kept, those hidden longest sleep.
    let awake = owners
        .iter()
        .filter(|owner| beside.page_of(owner).is_some())
        .count();
    assert_eq!(awake, KEPT_HIDDEN);
    assert!(beside.is_asleep(&owners[0]) && beside.is_asleep(&owners[1]));
    // Asleep, it is its conversation's page still, by its address and its title, and nothing is wrong with it.
    let asleep = beside.state(&owners[0]).expect("it has a page");
    assert!(beside.has(&owners[0]) && !beside.has("task_ffffffffffffffffffffffffffffffff"));
    assert_eq!((asleep.title.as_str(), asleep.line), ("Kept", None));
    assert_eq!(asleep.address, format!("{url}{}", owners[0]));
    let deadline = Instant::now() + WAIT;
    while web.pages() > KEPT_HIDDEN && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(web.pages(), KEPT_HIDDEN, "their pages closed in the helper");
    let state = beside
        .call(&json!(owners[0]), &json!({ "op": "state" }))
        .unwrap();
    let state = state["text"].as_str().unwrap();
    assert!(
        state.contains(&format!("{url}{} (“Kept”)", owners[0]))
            && state.contains("Shown: asleep; it wakes where it was when a tool needs it")
            && state.contains("phone")
            && state.contains(&format!("Log mark: {mark}")),
        "{state}"
    );
    // The refs read before it slept name nothing in the page it wakes as.
    let stale = said(
        &owners[0],
        json!({ "op": "click", "target": { "ref": "e1" }, "button": "left", "double": false }),
    )
    .unwrap_err();
    assert!(
        stale.contains("e1") && stale.contains("snapshot"),
        "{stale}"
    );
    // A tool wakes it where it was.
    let woke = beside
        .call(
            &json!(owners[0]),
            &json!({ "op": "evaluate", "script": "location.pathname" }),
        )
        .unwrap();
    assert_eq!(woke["text"], format!("/{}", owners[0]));
    let laid = said(
        &owners[0],
        json!({ "op": "evaluate", "script": "screen.width < 500" }),
    )
    .unwrap();
    assert_eq!(laid, "true", "as it was laid out before it slept");
    assert!(!beside.is_asleep(&owners[0]));
    // Its conversation on show keeps it awake, and shows one asleep awake again.
    beside.shown(&owners[0], true);
    beside.shown(&owners[1], true);
    assert!(
        beside.page_of(&owners[1]).is_some(),
        "woken as its conversation shows"
    );
    web.stop();
}

/// A page as an agent reads and pictures it off screen and on a 2x screen, what its log says of where a message came from,
/// how a download is named, and that only an agent's leaving takes a page from work it asks to keep.
#[test]
fn a_page_is_left_pictured_and_logged_as_electron_s_was() {
    use althar_web::beside::{Beside, Line, PageMove};
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("left", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let overlay_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/overlay/overlay.js");
    let Ok(overlay) = std::fs::read_to_string(&overlay_path) else {
        eprintln!("skipped: no overlay at {}", overlay_path.display());
        return;
    };
    let url = serve(
        "<html><head><title>Work</title></head><body style='margin:0'><div style='height:2000px'>work</div>\
         <a id='get' download='budget.csv' href='data:text/csv,a'>get</a></body></html>",
    );
    let beside = Beside::new(web.clone(), overlay);
    let owner = format!("task_{:032x}", 7);
    let done = |call: Value| beside.call(&json!(owner), &call);
    let said = |call: Value| done(call).map(|done| done["text"].as_str().unwrap_or("").to_owned());
    let evaluates = |script: &str| said(json!({ "op": "evaluate", "script": script })).unwrap();
    let until = |what: &str, holds: &dyn Fn() -> bool| {
        let by = Instant::now() + WAIT;
        while !holds() {
            assert!(Instant::now() < by, "{what}: {:?}", beside.state(&owner));
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    said(json!({ "op": "open", "url": url })).unwrap();
    let page = beside.page_of(&owner).unwrap();

    // Off screen again after a panel of its own, it is laid out whole, as one never shown is.
    beside.shown(&owner, true);
    web.resize(page, 400, 300, 1.0);
    until("the panel's size", &|| evaluates("innerWidth") == "400");
    beside.shown(&owner, false);
    until("its own size", &|| evaluates("innerWidth") == "1280");

    // On a 2x screen a picture is at 1x all the same, whole or as it shows.
    beside.shown(&owner, true);
    until("the panel's size again", &|| {
        evaluates("innerWidth") == "400"
    });
    web.resize(page, 400, 300, 2.0);
    until("the screen's pixels", &|| {
        evaluates("devicePixelRatio") == "2"
    });
    let shows = done(json!({ "op": "screenshot", "fullPage": false })).unwrap();
    assert_eq!(
        (&shows["picture"]["width"], &shows["picture"]["height"]),
        (&json!(400), &json!(300)),
        "{}",
        shows["text"]
    );
    let whole = done(json!({ "op": "screenshot", "fullPage": true })).unwrap();
    assert!(
        whole["text"].as_str().unwrap().contains("the whole page"),
        "{}",
        whole["text"]
    );
    assert!(
        whole["picture"]["width"].as_u64().unwrap() <= 400
            && whole["picture"]["height"].as_u64().unwrap() >= 2000,
        "{}",
        whole["text"]
    );

    // A message says the line of the file it came from.
    evaluates(
        "const s = document.createElement('script'); s.textContent = '\\nconsole.error(\"late\")\\n//# sourceURL=http://x/js/app.js'; document.body.append(s)",
    );
    until("the message's place", &|| {
        let log = said(json!({ "op": "logs", "since": 0, "kind": "all" })).unwrap();
        log.contains("late (app.js:2)")
    });

    // A download is refused by the name the page gives it.
    evaluates("document.getElementById('get').click()");
    until("the download's name", &|| {
        matches!(
            beside.state(&owner).and_then(|state| state.line),
            Some(Line::Download { name, .. }) if name == "budget.csv"
        )
    });

    // The person's own leaving is the page's to stop; an agent's isn't, and the agent hears that it asked.
    let pressed = "addEventListener('beforeunload', (event) => event.preventDefault())";
    evaluates(pressed);
    said(json!({ "op": "click", "target": { "selector": "div" }, "button": "left", "double": false })).unwrap();
    // The agent's last action has been over a moment.
    until("nobody at work", &|| {
        beside.state(&owner).is_some_and(|state| !state.working)
    });
    evaluates("window.kept = 1");
    until("nobody at work again", &|| {
        beside.state(&owner).is_some_and(|state| !state.working)
    });
    beside.person_move(&owner, PageMove::Reload);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(
        evaluates("window.kept === undefined ? 'left' : 'kept'"),
        "kept"
    );
    let left = said(json!({ "op": "move", "move": "reload" })).unwrap();
    assert!(left.contains("unsaved") || left.contains("asked"), "{left}");

    // What draws it stops: its bar says so where it was, and it opens there loaded again.
    #[cfg(target_os = "linux")]
    {
        // This test's own helper, whose Chromium keeps what it keeps in its folder.
        let kept = cache.path().to_string_lossy().into_owned();
        let all = under(std::process::id());
        let (helper, _) = all
            .iter()
            .find(|(id, command)| {
                !command.contains("--type=")
                    && command.contains("althar-web-helper")
                    && under(*id)
                        .iter()
                        .any(|(_, command)| command.contains(&kept))
            })
            .unwrap_or_else(|| panic!("a helper on {kept}: {all:?}"));
        let killed = std::process::Command::new("kill")
            .args(["-9", &helper.to_string()])
            .status();
        assert!(killed.unwrap().success());
        until("the line saying it stopped", &|| {
            matches!(
                beside.state(&owner),
                Some(state) if state.line == Some(Line::Gone) && state.address.starts_with(&url)
            )
        });
        beside.person_move(&owner, PageMove::Reload);
        until("the page again", &|| {
            beside.state(&owner).is_some_and(|state| {
                state.line.is_none() && state.title == "Work" && !state.loading
            })
        });
    }
    web.stop();
}

/// The system's clipboard, read or set as another app would: through `xclip` on X11, where it and a display are
/// there, `pbcopy` and `pbpaste` on macOS, PowerShell on Windows.
fn system_clipboard(set: Option<&str>) -> Option<String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let (mut write, mut read) = if cfg!(target_os = "macos") {
        (Command::new("pbcopy"), Command::new("pbpaste"))
    } else if cfg!(windows) {
        let powershell = |script: &str| {
            let mut command = Command::new("powershell");
            command.args(["-NoProfile", "-NonInteractive", "-Command", script]);
            command
        };
        (
            powershell("Set-Clipboard -Value ([Console]::In.ReadToEnd())"),
            powershell("[Console]::Out.Write((Get-Clipboard -Raw))"),
        )
    } else {
        std::env::var_os("DISPLAY")?;
        let xclip = |more: &[&str], within: &str| {
            let mut command = Command::new("timeout");
            command.args([within, "xclip", "-selection", "clipboard"]);
            command.args(more);
            command
        };
        (xclip(&[], "5"), xclip(&["-o"], "2"))
    };
    match set {
        Some(text) => {
            let mut child = write
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            child.stdin.take()?.write_all(text.as_bytes()).ok()?;
            child.wait().ok()?;
            // xclip is done before the display knows whose the clipboard is: what another app copied is there once it
            // reads back, and a paste pressed sooner is of what was there before.
            let deadline = Instant::now() + WAIT;
            while system_clipboard(None).as_deref() != Some(text) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
            Some(text.to_owned())
        }
        None => {
            let out = read.stdin(Stdio::null()).output().ok()?;
            Some(String::from_utf8_lossy(&out.stdout).into_owned())
        }
    }
}

#[test]
fn what_a_page_copies_is_on_the_system_s_clipboard_and_what_is_there_pastes_into_it() {
    if system_clipboard(None).is_none() {
        eprintln!("skipped: no clipboard to read (no display, or no xclip)");
        return;
    }
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("clipboard", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let url =
        serve("<html><body><p id=words>Copied from the page</p><input id=field></body></html>");
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url,
                width: 300,
                height: 200,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: None,
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    wait_for(
        &events,
        "the load",
        |event| matches!(event, PageEvent::Said(FromHelper::Address { loading: false, url, .. }) if !url.is_empty()),
    );
    let devtools = web.devtools(page).unwrap();
    let evaluate = |script: &str| {
        devtools
            .call(
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true, "userGesture": true }),
                WAIT,
            )
            .unwrap()["result"]["value"]
            .clone()
    };
    // What the page heard, said if the copy never comes: a key that never reached it, or one it did nothing with.
    evaluate(
        "window.heard = []; for (const kind of ['keydown', 'copy']) addEventListener(kind, (event) => heard.push(kind + (event.key ? ' ' + event.key : '') + ', ' + String(getSelection()).length + ' selected, ' + (document.hasFocus() ? 'focused' : 'not focused')), true)",
    );
    // Selected and copied with the keys a person presses: Control+C, Command+C on a Mac, through the protocol.
    web.send(ToHelper::Focus {
        page,
        focused: true,
    });
    std::thread::sleep(Duration::from_millis(200));
    evaluate("getSelection().selectAllChildren(document.getElementById('words'))");
    let control = if cfg!(target_os = "macos") {
        althar_web::protocol::modifiers::COMMAND
    } else {
        althar_web::protocol::modifiers::CONTROL
    };
    for kind in [KeyKind::Down, KeyKind::Up] {
        web.send(ToHelper::Key {
            page,
            kind,
            key_code: 0x43,
            native: 0,
            character: None,
            modifiers: control,
        });
    }
    let deadline = Instant::now() + WAIT;
    while system_clipboard(None).as_deref() != Some("Copied from the page")
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        system_clipboard(None).as_deref(),
        Some("Copied from the page"),
        "on the system's clipboard, the page having heard {}",
        evaluate("heard.join('; ')")
    );
    // And what another app copied pastes in with Control+V.
    system_clipboard(Some("From another app"));
    evaluate("document.getElementById('field').focus()");
    for kind in [KeyKind::Down, KeyKind::Up] {
        web.send(ToHelper::Key {
            page,
            kind,
            key_code: 0x56,
            native: 0,
            character: None,
            modifiers: control,
        });
    }
    let deadline = Instant::now() + WAIT;
    while evaluate("document.getElementById('field').value") != "From another app"
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        evaluate("document.getElementById('field').value"),
        "From another app"
    );
    web.stop();
}

#[test]
fn an_owner_s_page_keeps_its_cookies_in_its_own_profile_across_helpers() {
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("profile", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let url = serve("<html><body>kept</body></html>");
    let open = |web: &Web, profile: &str| {
        let (tell, events) = mpsc::channel();
        let page = web
            .open(
                Opening {
                    url: url.clone(),
                    width: 200,
                    height: 100,
                    scale: 1.0,
                    purpose: Purpose::Beside,
                    profile: Some(profile.into()),
                    listening: vec![],
                    allowed: vec![],
                },
                move |event| {
                    let _ = tell.send(event);
                },
            )
            .unwrap();
        wait_for(
            &events,
            "the load",
            |event| matches!(event, PageEvent::Said(FromHelper::Address { loading: false, url, .. }) if !url.is_empty()),
        );
        (page, events)
    };
    let cookie = |web: &Web, page| {
        web.devtools(page)
            .unwrap()
            .call(
                "Runtime.evaluate",
                json!({ "expression": "document.cookie", "returnByValue": true }),
                WAIT,
            )
            .unwrap()["result"]["value"]
            .clone()
    };
    let (page, events) = open(&web, "task-0123456789abcdef0123456789abcdef");
    web.devtools(page)
        .unwrap()
        .call(
            "Runtime.evaluate",
            json!({ "expression": "document.cookie = 'kept=yes; max-age=3600'; document.cookie = 'session=on'" }),
            WAIT,
        )
        .unwrap();
    web.close(page);
    wait_for(&events, "the close", |event| {
        matches!(event, PageEvent::Said(FromHelper::Closed { .. }))
    });
    // A helper started again as the last one ends, its cookies still being written: the page waits for it to be gone, the
    // owner's cookie is there, and another's profile hasn't it.
    web.stop();
    let (again, _events) = open(&web, "task-0123456789abcdef0123456789abcdef");
    assert_eq!(cookie(&web, again), "kept=yes; session=on");
    let (other, _other_events) = open(&web, "task-ffffffffffffffffffffffffffffffff");
    assert_eq!(cookie(&web, other), "");
    assert!(
        cache
            .path()
            .join("task-0123456789abcdef0123456789abcdef")
            .is_dir()
    );
    web.stop();
    // Althar started again: a session's cookie went with the last, as a browser's does.
    let next = web_for("profile", cache.path()).unwrap();
    let (later, _later_events) = open(&next, "task-0123456789abcdef0123456789abcdef");
    assert_eq!(cookie(&next, later), "kept=yes");
    next.stop();
}

/// Says what Chromium counted against its own files, which it says nowhere else: a profile it couldn't read, a cookie.
fn counted(web: &Web, page: althar_web::protocol::PageId, when: &str) {
    let devtools = web.devtools(page).unwrap();
    for name in [
        "Profile.ProfileError",
        "Cookie.LoadProblem",
        "Cookie.CommitProblem",
        "FileReplaceResult",
    ] {
        let asked = json!({ "query": name });
        let answer = devtools.call("Browser.getHistograms", asked, WAIT).unwrap();
        for one in answer["histograms"].as_array().into_iter().flatten() {
            let buckets = one["buckets"].as_array().into_iter().flatten();
            let counts: Vec<String> = buckets
                .map(|bucket| format!("{} x{}", bucket["low"], bucket["count"]))
                .collect();
            eprintln!("{when}: {} {}", one["name"], counts.join(", "));
        }
    }
}

/// Ends a helper as a crash or the task manager does, nothing of it run on the way out.
fn killed(id: u32) {
    let mut ends = if cfg!(windows) {
        let mut ends = std::process::Command::new("taskkill");
        ends.args(["/F", "/PID", &id.to_string()]);
        ends
    } else {
        let mut ends = std::process::Command::new("kill");
        ends.args(["-9", &id.to_string()]);
        ends
    };
    let done = ends.output().unwrap();
    assert!(done.status.success(), "{done:?}");
}

/// A profile whose settings Chromium can't read, as it said once in some thirty launches on Windows (in a box nobody saw, which every
/// page waited on: `noerrdialogs`), opens all the same, with what the person was signed in to, and keeps what they sign in to next.
#[test]
fn a_profile_whose_settings_cant_be_read_keeps_its_sign_ins() {
    let cache = tempfile::tempdir().unwrap();
    let url = serve("<html><body>signed in</body></html>");
    let settings = cache.path().join("task-unread").join("Preferences");
    // Signed in; again with the settings unread; and once more as they still are.
    for (launch, had, set) in [
        (0, "", "first=1"),
        (1, "first=1", "second=2"),
        (2, "first=1; second=2", "third=3"),
    ] {
        let Some(web) = web_for(&format!("unread-{launch}"), cache.path()) else {
            eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
            return;
        };
        let (tell, events) = mpsc::channel();
        let page = web
            .open(
                Opening {
                    url: url.clone(),
                    width: 200,
                    height: 100,
                    scale: 1.0,
                    purpose: Purpose::Beside,
                    profile: Some("task-unread".into()),
                    listening: vec![],
                    allowed: vec![],
                },
                move |event| {
                    let _ = tell.send(event);
                },
            )
            .unwrap();
        wait_for(
            &events,
            "the load",
            |event| matches!(event, PageEvent::Said(FromHelper::Address { loading: false, url, .. }) if !url.is_empty()),
        );
        counted(&web, page, &format!("launch {launch}"));
        let run = |script: &str| {
            let asked = json!({ "expression": script, "returnByValue": true });
            let answer = web
                .devtools(page)
                .unwrap()
                .call("Runtime.evaluate", asked, WAIT);
            answer.unwrap()["result"]["value"].clone()
        };
        assert_eq!(run("document.cookie"), had, "launch {launch}");
        run(&format!("document.cookie = '{set}; max-age=3600'"));
        web.close(page);
        wait_for(&events, "the close", |event| {
            matches!(event, PageEvent::Said(FromHelper::Closed { .. }))
        });
        web.stop_now();
        if launch == 0 {
            // A folder where the file goes: no one's to read, whoever runs this.
            let _ = std::fs::remove_file(&settings);
            std::fs::create_dir(&settings).unwrap();
        }
    }
    assert!(settings.is_dir(), "they were unread throughout");
}

/// A person's sign-ins outlive a helper ended hard, whatever it was writing just then: each round opens the page again at
/// once, finds what it was signed in with, has the profile write more, and ends the helper a different moment into it.
/// `ALTHAR_WEB_ROUNDS` asks for more than the few of every run.
#[test]
fn a_sign_in_outlives_a_helper_killed_as_it_writes() {
    let cache = tempfile::tempdir().unwrap();
    let asked = std::env::var("ALTHAR_WEB_ROUNDS").ok();
    let rounds: u64 = asked.and_then(|rounds| rounds.parse().ok()).unwrap_or(4);
    let url = serve("<html><body>signed in</body></html>");
    let mut lost = vec![];
    for round in 0..=rounds {
        let Some(web) = web_for(&format!("killed-{round}"), cache.path()) else {
            eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
            return;
        };
        let open = |profile: &str| {
            let (tell, events) = mpsc::channel();
            let page = web
                .open(
                    Opening {
                        url: url.clone(),
                        width: 200,
                        height: 100,
                        scale: 1.0,
                        purpose: Purpose::Beside,
                        profile: Some(profile.into()),
                        listening: vec![],
                        allowed: vec![],
                    },
                    move |event| {
                        let _ = tell.send(event);
                    },
                )
                .unwrap();
            wait_for(
                &events,
                "the load",
                |event| matches!(event, PageEvent::Said(FromHelper::Address { loading: false, url, .. }) if !url.is_empty()),
            );
            (page, events)
        };
        let (page, events) = open("task-signed-in");
        let devtools = web.devtools(page).unwrap();
        let run = |script: &str| {
            let asked = json!({ "expression": script, "returnByValue": true });
            devtools.call("Runtime.evaluate", asked, WAIT).unwrap()["result"]["value"].clone()
        };
        counted(&web, page, &format!("round {round}, signed in"));
        if round == 0 {
            run("document.cookie = 'signed=in; max-age=86400'");
            web.close(page);
            wait_for(&events, "the close", |event| {
                matches!(event, PageEvent::Said(FromHelper::Closed { .. }))
            });
            web.stop_now();
            continue;
        }
        assert_eq!(
            run("document.body.innerText"),
            "signed in",
            "round {round}: its page"
        );
        let cookies = run("document.cookie").as_str().unwrap().to_owned();
        if !cookies.split("; ").any(|one| one == "signed=in") {
            lost.push((round, cookies));
        }
        // Another owner's page for the first time, whose profile is made as this one is written.
        let _other = open(&format!("task-other-{round}"));
        counted(&web, page, &format!("round {round}, another"));
        run(&format!(
            "for (let i = 0; i < 40; i++) document.cookie = `more${{i}}={round}-${{'x'.repeat(200)}}; max-age=3600`; \
             localStorage.setItem('round', '{round}')"
        ));
        web.close(page);
        std::thread::sleep(Duration::from_millis(round * 37 % 400));
        if let Some(id) = web.helper_id() {
            killed(id);
        }
    }
    assert!(
        lost.is_empty(),
        "signed out in {} of {rounds}: {lost:?}",
        lost.len()
    );
}

#[test]
fn a_page_s_cookies_go_as_it_closes_where_the_person_keeps_them_only_until_then() {
    use althar_web::beside::Beside;
    use althar_web::cookies::CookieKeep;
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("keep", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let overlay_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/overlay/overlay.js");
    let Ok(overlay) = std::fs::read_to_string(&overlay_path) else {
        eprintln!("skipped: no overlay at {}", overlay_path.display());
        return;
    };
    let url = serve("<html><head><title>Kept</title></head><body>kept</body></html>");
    let beside = Beside::new(web.clone(), overlay);
    let keep = Arc::new(Mutex::new(CookieKeep::Task));
    let now = keep.clone();
    beside.set_keep(Arc::new(move || *now.lock().unwrap()));
    let owner = "task_0123456789abcdef0123456789abcdef";
    let call = |call: serde_json::Value| beside.call(&json!(owner), &call).unwrap();
    let kept = "document.cookie + ' ' + localStorage.getItem('note')";
    call(json!({ "op": "open", "url": url }));
    call(
        json!({ "op": "evaluate", "script": "document.cookie = 'signed=in; max-age=9999'; localStorage.setItem('note', 'milk')" }),
    );
    // Kept until the task is done: there again once its page is closed and opened.
    beside.close(owner);
    call(json!({ "op": "open", "url": url }));
    let read = call(json!({ "op": "evaluate", "script": kept }));
    assert_eq!(read["text"], "signed=in milk");
    // Kept only until it closes: gone.
    *keep.lock().unwrap() = CookieKeep::Page;
    let page = beside.page_of(owner).unwrap();
    beside.close(owner);
    let deadline = Instant::now() + WAIT;
    while web.devtools(page).is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    call(json!({ "op": "open", "url": url }));
    let read = call(json!({ "op": "evaluate", "script": kept }));
    assert_eq!(read["text"], " null");
    // Kept until Althar quits: there while it runs, and gone from the disk as it quits.
    *keep.lock().unwrap() = CookieKeep::Quit;
    let folder = cache.path().join("task-0123456789abcdef0123456789abcdef");
    beside.close(owner);
    // Past when the page closed under the setting before would have had it thrown away.
    std::thread::sleep(Duration::from_millis(2500));
    assert!(folder.is_dir());
    beside.quit();
    assert!(!folder.exists(), "{folder:?}");
    web.stop();
}

/// A name and password a site was given (HTTP authentication) are forgotten as its page is cleared.
#[test]
fn clearing_a_page_forgets_the_sign_ins_given_to_sites() {
    use althar_web::beside::Beside;
    use std::io::{Read as _, Write as _};
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("sign-ins", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let (server, port) = listener();
    // Whether each request for the page came with the name and password.
    let heard: Arc<Mutex<Vec<bool>>> = Arc::default();
    let hearing = heard.clone();
    answering(server, move |mut stream| {
        let mut buffer = [0u8; 4096];
        let read = stream.read(&mut buffer).unwrap_or(0);
        let asked = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
        // `ana:refunds`.
        let known = asked.contains(&"authorization: basic YW5hOnJlZnVuZHM=".to_lowercase());
        if !asked.contains("favicon") {
            hearing.lock().unwrap().push(known);
        }
        let (status, title) = match known {
            true => ("200 OK", "In"),
            false => (
                "401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"r\"",
                "Out",
            ),
        };
        let body = format!("<title>{title}</title>");
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
    });
    let beside = Beside::new(web.clone(), String::new());
    let owner = "task_00000000000000000000000000005195";
    let until = |title: &str, at: &str| {
        let by = Instant::now() + WAIT;
        loop {
            let state = beside.state(owner);
            if state
                .as_ref()
                .is_some_and(|it| it.title == title && it.address.ends_with(at) && !it.loading)
            {
                return;
            }
            assert!(Instant::now() < by, "never {title}: {state:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    beside
        .person_open(owner, &format!("http://ana:refunds@127.0.0.1:{port}/"))
        .unwrap();
    until("In", "/");
    // Known from there on, with no name in the address.
    beside
        .person_open(owner, &format!("http://127.0.0.1:{port}/again"))
        .unwrap();
    until("In", "/again");
    beside.clear(owner).unwrap();
    let by = Instant::now() + WAIT;
    while heard.lock().unwrap().last() != Some(&false) {
        assert!(
            Instant::now() < by,
            "still sent: {:?}",
            heard.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // With none, what the site itself says of it shows, as in Electron, and not a load that failed.
    until("Out", "/again");
    assert_eq!(beside.state(owner).unwrap().line, None);
    // On a page just opened too.
    let other = "task_00000000000000000000000000005196";
    beside
        .person_open(other, &format!("http://127.0.0.1:{port}/first"))
        .unwrap();
    let by = Instant::now() + WAIT;
    while beside.state(other).is_none_or(|it| it.title != "Out") {
        assert!(Instant::now() < by, "never: {:?}", beside.state(other));
        std::thread::sleep(Duration::from_millis(50));
    }
    web.stop();
}

#[test]
fn clearing_a_page_clears_the_sites_it_showed_in_an_earlier_launch() {
    use althar_web::beside::Beside;
    let cache = tempfile::tempdir().unwrap();
    let overlay_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/overlay/overlay.js");
    let Ok(overlay) = std::fs::read_to_string(&overlay_path) else {
        eprintln!("skipped: no overlay at {}", overlay_path.display());
        return;
    };
    let one = serve(
        "<html><head><title>One</title></head><body>one<script>\
         if (parent !== self) parent.postMessage(String(eval(decodeURIComponent(location.hash.slice(1)))), '*')\
         </script></body></html>",
    );
    // Holds a frame at the address after its own, and is called what that frame says.
    let holder = serve(
        "<html><body><script>onmessage = (said) => { document.title = said.data }; \
         const held = document.createElement('iframe'); held.src = decodeURIComponent(location.search.slice(1)); \
         document.body.append(held)</script></body></html>",
    );
    let other = serve("<html><head><title>Other</title></head><body>other</body></html>");
    let owner = "task_0123456789abcdef0123456789abcdef";
    let launch = |name: &str| {
        let web = web_for(name, cache.path())?;
        Some((Beside::new(web.clone(), overlay.clone()), web))
    };
    let Some((first, web)) = launch("clear-one") else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let call =
        |beside: &Beside, call: serde_json::Value| beside.call(&json!(owner), &call).unwrap();
    let note = json!({ "op": "evaluate", "script": "localStorage.getItem('note')" });
    call(&first, json!({ "op": "open", "url": one }));
    call(
        &first,
        json!({ "op": "evaluate", "script": "localStorage.setItem('note', 'milk')" }),
    );
    // On the disk before it ends.
    std::thread::sleep(Duration::from_secs(6));
    web.stop_now();
    let (next, web) = launch("clear-two").unwrap();
    call(&next, json!({ "op": "open", "url": one }));
    assert_eq!(
        call(&next, note.clone())["text"],
        "milk",
        "kept across launches"
    );
    web.stop_now();
    let (last, web) = launch("clear-three").unwrap();
    call(&last, json!({ "op": "open", "url": other }));
    last.clear(owner).unwrap();
    call(&last, json!({ "op": "open", "url": one }));
    assert_eq!(call(&last, note.clone())["text"], "null");
    // What a frame from another site keeps goes too, on a page that isn't of it.
    let framed = one.replace("127.0.0.1", "localhost");
    let mut turn = 0;
    let mut holds = |script: &str| {
        turn += 1;
        let script = format!("'{turn} '+({script})")
            .replace(' ', "%2520")
            .replace('+', "%252B");
        let url = format!("{holder}?{framed}%23{script}");
        call(&last, json!({ "op": "open", "url": url }));
        let by = Instant::now() + WAIT;
        loop {
            let title = last.state(owner).map(|it| it.title).unwrap_or_default();
            if let Some(said) = title.strip_prefix(&format!("{turn} ")) {
                return said.to_owned();
            }
            assert!(Instant::now() < by, "the frame said nothing: {title}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    assert_eq!(holds("localStorage.note='bread'"), "bread");
    assert_eq!(
        holds("localStorage.note"),
        "bread",
        "kept by the frame's site"
    );
    last.clear(owner).unwrap();
    assert_eq!(holds("localStorage.note"), "undefined");
    // Every page's at once: those open, and what owners with none open kept, but not what canvases did.
    call(&last, json!({ "op": "open", "url": one }));
    call(
        &last,
        json!({ "op": "evaluate", "script": "localStorage.setItem('note', 'eggs')" }),
    );
    let folder = |name: &str| cache.path().join(name);
    let (closed, canvas) = (
        folder("project-0123456789abcdef0123456789abcdef"),
        folder("canvas-0123456789abcdef0123456789abcdef"),
    );
    std::fs::create_dir_all(&closed).unwrap();
    std::fs::create_dir_all(&canvas).unwrap();
    // One owner's with no page open goes whole, and only its own.
    let alone = folder("task-fedcba9876543210fedcba9876543210");
    std::fs::create_dir_all(&alone).unwrap();
    assert_eq!(last.clear("task_fedcba9876543210fedcba9876543210"), Ok(()));
    assert!(!alone.exists() && closed.is_dir());
    assert_eq!(last.clear_all(), Ok(()));
    assert!(!closed.exists() && canvas.is_dir());
    call(&last, json!({ "op": "open", "url": one }));
    assert_eq!(call(&last, note)["text"], "null");
    web.stop_now();
}

/// How each renderer under this test stands, as Linux says it, and what takes a crash's dump; nothing elsewhere.
fn renderers() -> Vec<String> {
    #[cfg(not(target_os = "linux"))]
    return Vec::new();
    #[cfg(target_os = "linux")]
    {
        let read = |path: String| std::fs::read_to_string(path).unwrap_or_default();
        let dumps = read("/proc/sys/kernel/core_pattern".into());
        let mut said = vec![format!("dumps: {}", dumps.trim())];
        for (pid, command) in under(std::process::id()) {
            if command.contains("--type=renderer") {
                let status = read(format!("/proc/{pid}/status"));
                let kept = status
                    .lines()
                    .filter(|line| line.starts_with("State:") || line.starts_with("CoreDumping:"));
                said.push(format!("{pid}: {}", kept.collect::<Vec<_>>().join(", ")));
            }
        }
        said
    }
}

#[test]
fn the_person_s_bar_moves_an_owner_s_page_and_says_what_went_wrong() {
    use althar_web::addresses::{Refusal, SignInService};
    use althar_web::beside::{Beside, Line, PageMove, PageState};
    use althar_web::devices::Viewport;
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("bar", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let overlay_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/overlay/overlay.js");
    let Ok(overlay) = std::fs::read_to_string(&overlay_path) else {
        eprintln!("skipped: no overlay at {}", overlay_path.display());
        return;
    };
    let url = serve(
        "<html><head><title>Shop</title><meta name=viewport content='width=device-width'></head>\
         <body><h1>Shop</h1><a id=file href='file:///etc/hostname'>a file</a></body></html>",
    );
    let beside = Beside::new(web.clone(), overlay);
    let told = Arc::new(Mutex::new(Vec::new()));
    let keep = told.clone();
    beside.on_change(Arc::new(move |owner: &str, page| {
        keep.lock().unwrap().push((owner.to_owned(), page))
    }));
    let owner = "task_00000000000000000000000000000ba5";
    let until = |what: &str, holds: &dyn Fn(&PageState) -> bool| -> PageState {
        let deadline = Instant::now() + WAIT;
        loop {
            let state = beside.state(owner).expect("the page is open");
            if holds(&state) {
                return state;
            }
            assert!(Instant::now() < deadline, "waited for {what}: {state:?}");
            std::thread::sleep(Duration::from_millis(30));
        }
    };
    let evaluate = |script: &str| -> String {
        let answer = beside
            .call(
                &json!(owner),
                &json!({ "op": "evaluate", "script": script }),
            )
            .unwrap();
        answer["text"].as_str().unwrap_or("").to_owned()
    };

    assert_eq!(beside.state(owner), None, "nothing is open yet");
    assert!(!beside.person_open("someone", &url).unwrap(), "no owner");

    // Words that aren't an address: the page opens with nothing in it, and its line says why.
    assert!(beside.person_open(owner, "not an address").unwrap());
    let state = until("the refusal", &|state| state.line.is_some());
    assert_eq!(state.address, "");
    assert_eq!(state.line, Some(Line::Refused(Refusal::Address)));
    assert_eq!(
        told.lock().unwrap().len(),
        1,
        "the window is told it opened"
    );

    // An address typed: the page goes there, and what was said of the last is gone.
    beside.person_open(owner, &url).unwrap();
    let state = until("the first page", &|state| {
        state.address == url && !state.loading && state.title == "Shop"
    });
    assert_eq!(
        (state.line, state.back, state.forward),
        (None, false, false)
    );
    let second = format!("{url}second");
    beside.person_open(owner, &second).unwrap();
    until("the second page", &|state| {
        state.address == second && !state.loading && state.back
    });
    beside.person_move(owner, PageMove::Back);
    until("back", &|state| {
        state.address == url && !state.loading && state.forward && !state.back
    });
    beside.person_move(owner, PageMove::Forward);
    until("forward", &|state| {
        state.address == second && !state.loading
    });

    // A phone's size, drawn at half: the page lays out at the phone's width as a mobile browser's, and at the view's
    // own again after.
    beside.set_viewport(owner, Viewport::Phone, 0.5);
    assert_eq!(beside.state(owner).unwrap().viewport, Viewport::Phone);
    let deadline = Instant::now() + WAIT;
    while evaluate("innerWidth + ' ' + /Mobile/.test(navigator.userAgent)") != "390 true" {
        assert!(
            Instant::now() < deadline,
            "the page never became a phone's: {}",
            evaluate("innerWidth + ' ' + navigator.userAgent")
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    beside.set_viewport(owner, Viewport::Fit, 1.0);
    let deadline = Instant::now() + WAIT;
    while evaluate("innerWidth + ' ' + /Mobile/.test(navigator.userAgent)") != "1280 false" {
        assert!(
            Instant::now() < deadline,
            "the page never fitted the view again"
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    // It is as dark as Althar is, whatever the system is: open already, and opened after.
    let dark = "matchMedia('(prefers-color-scheme: dark)').matches";
    for (now, said) in [(true, "true"), (false, "false"), (true, "true")] {
        web.set_dark(now);
        let deadline = Instant::now() + WAIT;
        while evaluate(dark) != said {
            assert!(Instant::now() < deadline, "the page never went dark {now}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    // While an agent's call acts on the page, the window says who is at work on it.
    let (acting, owned) = (beside.clone(), owner.to_owned());
    let slow = std::thread::spawn(move || {
        acting.call(
            &json!(owned),
            &json!({ "op": "evaluate", "script": "new Promise(done => setTimeout(() => done('done'), 800))" }),
        )
    });
    until("the agent at work", &|state| state.working);
    slow.join().unwrap().unwrap();
    until("the agent done", &|state| !state.working);

    // A link to a file on this computer, pressed in the page: refused, and said.
    until("the page settled", &|state| !state.loading);
    evaluate("document.getElementById('file').click()");
    let state = until("the file refused", &|state| state.line.is_some());
    assert_eq!(state.line, Some(Line::Refused(Refusal::File)));
    assert_eq!(state.address, second, "the page stays where it was");
    beside.dismiss(owner);
    assert_eq!(beside.state(owner).unwrap().line, None);

    // Where it is already, it loads again, as what didn't answer may have started since.
    evaluate("window.before = true");
    beside.person_open(owner, &second).unwrap();
    let deadline = Instant::now() + WAIT;
    while evaluate("String(window.before)") != "undefined" {
        assert!(Instant::now() < deadline, "it never loaded again");
        std::thread::sleep(Duration::from_millis(100));
    }
    until("the page there again", &|state| !state.loading);

    // A sign-in to one of Althar's services opens in the person's browser; the page stays where it was.
    let sent = Arc::new(Mutex::new(Vec::new()));
    let keep = sent.clone();
    beside.set_outside(Arc::new(move |address: &str| {
        keep.lock().unwrap().push(address.to_owned())
    }));
    beside
        .person_open(owner, "https://claude.ai/login")
        .unwrap();
    assert_eq!(
        beside.state(owner).unwrap().line,
        Some(Line::SignIn(SignInService::Claude))
    );
    assert_eq!(
        std::mem::take(&mut *sent.lock().unwrap()),
        ["https://claude.ai/login"]
    );
    assert_eq!(
        beside.outside(owner, false).as_deref(),
        Some(second.as_str())
    );

    // One the page goes to itself opens there too, with no view of the page to open it.
    beside.dismiss(owner);
    evaluate("setTimeout(() => { location.href = 'https://claude.ai/login?own' }, 0)");
    let state = until("the page's own sign-in", &|state| state.line.is_some());
    assert_eq!(state.line, Some(Line::SignIn(SignInService::Claude)));
    assert_eq!(*sent.lock().unwrap(), ["https://claude.ai/login?own"]);

    // A page that asks to stay keeps the person on it, and not an agent, who is told.
    evaluate(
        "addEventListener('beforeunload', (event) => { event.preventDefault(); event.returnValue = '' }); true",
    );
    let page = beside.page_of(owner).unwrap();
    // It may ask only once somebody has used it.
    web.devtools(page)
        .unwrap()
        .call(
            "Runtime.evaluate",
            json!({ "expression": "1", "userGesture": true }),
            WAIT,
        )
        .unwrap();
    until("the agent done with it", &|state| !state.working);
    beside.person_open(owner, &url).unwrap();
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(beside.state(owner).unwrap().address, second, "it stayed");
    let went = beside
        .call(&json!(owner), &json!({ "op": "open", "url": url }))
        .unwrap();
    assert!(
        went["text"].as_str().unwrap().contains("asked to stay"),
        "{went}"
    );
    beside.person_open(owner, &second).unwrap();
    until("the second page again", &|state| {
        state.address == second && !state.loading
    });

    // On a fine screen an agent's picture is still of the page's own pixels.
    web.resize(page, 640, 480, 2.0);
    let deadline = Instant::now() + WAIT;
    while evaluate("innerWidth + ' ' + devicePixelRatio") != "640 2" {
        assert!(Instant::now() < deadline, "never on a fine screen");
        std::thread::sleep(Duration::from_millis(100));
    }
    for whole in [false, true] {
        let shot = beside
            .call(
                &json!(owner),
                &json!({ "op": "screenshot", "fullPage": whole }),
            )
            .unwrap();
        assert_eq!(shot["picture"]["width"], 640, "{}", shot["text"]);
        assert_eq!(shot["picture"]["height"], 480, "{}", shot["text"]);
    }

    // Its renderer dies: said, until it is loaded again.
    let page = beside.page_of(owner).unwrap();
    let (_, hears) = beside.watch(owner).unwrap();
    let devtools = web.devtools(page).unwrap();
    std::thread::spawn(move || devtools.call("Page.crash", json!({}), Duration::from_secs(1)));
    let deadline = Instant::now() + WAIT;
    let mut heard = Vec::new();
    loop {
        heard.extend(hears.try_iter().filter_map(|event| match event {
            PageEvent::Frame { .. } => None,
            other => Some(format!("{other:?}")),
        }));
        let state = beside.state(owner).expect("the page is open");
        if state.line == Some(Line::Gone) && !state.loading {
            break;
        }
        // Which it was: a death nobody heard of, one heard of and cleared, or a renderer that isn't dead yet, as one the
        // system is still writing a dump of.
        assert!(
            Instant::now() < deadline,
            "waited for the page gone: {state:?}\nheard: {heard:#?}\nrunning: {:#?}",
            renderers()
        );
        std::thread::sleep(Duration::from_millis(30));
    }
    beside.person_move(owner, PageMove::Reload);
    until("the page back", &|state| {
        state.line.is_none() && !state.loading && state.address == second
    });
    let deadline = Instant::now() + WAIT;
    while evaluate("document.title") != "Shop" {
        assert!(Instant::now() < deadline, "the page never came back");
        std::thread::sleep(Duration::from_millis(100));
    }

    // An address nothing answers at: said, with its host, until the person takes the line away or loads again.
    let (_, dead) = listener();
    let nowhere = format!("http://127.0.0.1:{dead}/");
    beside.person_open(owner, &nowhere).unwrap();
    let state = until("the failure", &|state| {
        matches!(state.line, Some(Line::Failed { .. }))
    });
    assert_eq!(
        state.line,
        Some(Line::Failed {
            host: format!("127.0.0.1:{dead}")
        })
    );

    // Closed at the person's word: gone, and the window is told.
    beside.close(owner);
    assert_eq!(beside.state(owner), None);
    assert_eq!(told.lock().unwrap().last(), Some(&(owner.to_owned(), None)));
    web.stop();
}

#[test]
fn a_file_input_pressed_asks_the_window_and_takes_what_the_person_chose() {
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("files", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let url = serve(
        "<html><head><title>Upload</title></head><body style='margin:0'>\
         <input type=file id=one accept='.txt,image/*' style='position:absolute;left:20px;top:20px;width:300px;height:30px'>\
         <input type=file id=many multiple style='position:absolute;left:20px;top:80px;width:300px;height:30px'>\
         <input type=file id=whole webkitdirectory style='position:absolute;left:20px;top:140px;width:300px;height:30px'>\
         <script>for (const input of document.querySelectorAll('input')) input.addEventListener('change', async () => {\
           const said = [];\
           for (const file of input.files) said.push((file.webkitRelativePath || file.name) + '=' + await file.text());\
           document.title = input.id + ': ' + said.join(', ');\
         })</script></body></html>",
    );
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url,
                width: 400,
                height: 240,
                scale: 1.0,
                purpose: Purpose::Beside,
                profile: Some("task-files".into()),
                listening: vec![],
                allowed: vec![],
            },
            move |event| {
                let _ = tell.send(event);
            },
        )
        .unwrap();
    wait_for(
        &events,
        "the page",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "Upload"),
    );
    wait_for(&events, "a frame", |event| {
        matches!(event, PageEvent::Frame { .. })
    });
    web.send(ToHelper::Focus {
        page,
        focused: true,
    });
    // A real press, as the person's: a page opens a picker only from one.
    let press = |x: f32, y: f32| {
        for kind in [MouseKind::Move, MouseKind::Down, MouseKind::Up] {
            web.send(ToHelper::Mouse {
                page,
                kind,
                x,
                y,
                button: (kind != MouseKind::Move).then_some(Button::Left),
                clicks: u32::from(kind != MouseKind::Move),
                modifiers: 0,
            });
        }
    };
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str, words: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, words).unwrap();
        path.to_string_lossy().into_owned()
    };

    until_it_takes_a_press(&web, page, 380.0, 220.0);

    // One file: the window is asked for one, and the page reads what was chosen.
    press(60.0, 35.0);
    let asked = wait_for(&events, "the picker asked for", |event| {
        matches!(event, PageEvent::Said(FromHelper::Choose { .. }))
    });
    assert!(
        matches!(&asked, PageEvent::Said(FromHelper::Choose { mode, accept, .. }) if mode == "open" && accept == ".txt,image/*"),
        "{asked:?}"
    );
    web.send(ToHelper::Chosen {
        page,
        paths: vec![file("notes.txt", "milk")],
    });
    wait_for(
        &events,
        "the file read by the page",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "one: notes.txt=milk"),
    );

    // Nothing chosen leaves the input as it was, and the next press asks again; several, where the input takes them.
    press(60.0, 95.0);
    let asked = wait_for(&events, "the picker asked for again", |event| {
        matches!(event, PageEvent::Said(FromHelper::Choose { .. }))
    });
    assert!(
        matches!(&asked, PageEvent::Said(FromHelper::Choose { mode, .. }) if mode == "openMultiple"),
        "{asked:?}"
    );
    web.send(ToHelper::Chosen {
        page,
        paths: vec![],
    });
    press(60.0, 95.0);
    wait_for(&events, "the picker asked for a third time", |event| {
        matches!(event, PageEvent::Said(FromHelper::Choose { .. }))
    });
    web.send(ToHelper::Chosen {
        page,
        paths: vec![file("a.txt", "one"), file("b.txt", "two")],
    });
    wait_for(
        &events,
        "the files read by the page",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "many: a.txt=one, b.txt=two"),
    );

    // One that takes a folder asks for a folder, and reads what is in it.
    let inner = folder.path().join("album");
    std::fs::create_dir(&inner).unwrap();
    std::fs::write(inner.join("one.txt"), "sea").unwrap();
    press(60.0, 155.0);
    let asked = wait_for(&events, "the folder asked for", |event| {
        matches!(event, PageEvent::Said(FromHelper::Choose { .. }))
    });
    assert!(
        matches!(&asked, PageEvent::Said(FromHelper::Choose { mode, .. }) if mode == "folder"),
        "{asked:?}"
    );
    web.send(ToHelper::Chosen {
        page,
        paths: vec![inner.to_string_lossy().into_owned()],
    });
    wait_for(
        &events,
        "the folder read by the page",
        |event| matches!(event, PageEvent::Said(FromHelper::Title { title, .. }) if title == "whole: album/one.txt=sea"),
    );
    web.stop();
}

/// Points at a page beside a conversation, as the person does to comment: the element pressed, with its picture; found
/// again by its selector; and its pin drawn where it is.
#[test]
fn a_page_is_pointed_at_and_keeps_its_comments_pins() {
    use althar_web::beside::Beside;
    use althar_web::commenting::PagePin;
    use althar_web::devices::Viewport;

    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("pointing", cache.path()) else {
        return;
    };
    let overlay = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../desktop/dist/overlay/overlay.js"
    );
    let Ok(overlay) = std::fs::read_to_string(overlay) else {
        eprintln!("skipped: the in-page driver isn't built");
        return;
    };
    let beside = Beside::new(web.clone(), overlay);
    let owner = "proj_0123456789abcdef0123456789abcdef";
    let address = serve(
        "<title>Refunds</title><body style='margin:0'><div data-testid=error style='height:200px'>Try again</div>",
    );
    beside.person_open(owner, &address).unwrap();
    let until = |what: &str, holds: &dyn Fn() -> bool| {
        let by = Instant::now() + WAIT;
        while !holds() {
            assert!(Instant::now() < by, "no {what}: {:?}", beside.state(owner));
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    until("page", &|| {
        (beside.state(owner)).is_some_and(|state| state.title == "Refunds" && !state.loading)
    });
    let page = beside.page_of(owner).unwrap();
    until_it_takes_a_press(&web, page, 300., 400.);

    let pointed = std::thread::scope(|scope| {
        let pointing = scope.spawn(|| beside.person_point(owner));
        until("pointing", &|| beside.state(owner).unwrap().pointing);
        while !pointing.is_finished() {
            for kind in [MouseKind::Move, MouseKind::Down, MouseKind::Up] {
                web.send(ToHelper::Mouse {
                    page,
                    kind,
                    x: 100.,
                    y: 100.,
                    button: Some(Button::Left),
                    clicks: 1,
                    modifiers: 0,
                });
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        pointing.join().unwrap().expect("what was pressed")
    });
    assert_eq!(pointed.picked.selector, "div[data-testid=\"error\"]");
    assert!(
        pointed
            .crop
            .is_some_and(|crop| crop.starts_with(b"\x89PNG"))
    );
    assert!(!beside.state(owner).unwrap().pointing);

    // A press made in the same moment as they asked to point, before the page does, is the pointing's and not the page's.
    let devtools = web.devtools(page).unwrap();
    let evaluate = |script: &str| {
        let asked = json!({ "expression": script, "returnByValue": true });
        devtools.call("Runtime.evaluate", asked, WAIT).unwrap()["result"]["value"].clone()
    };
    evaluate("window.pressed = 0; addEventListener('mousedown', () => pressed++, true); 0");
    let press = || {
        for kind in [MouseKind::Move, MouseKind::Down, MouseKind::Up] {
            web.send(ToHelper::Mouse {
                page,
                kind,
                x: 100.,
                y: 100.,
                button: (kind != MouseKind::Move).then_some(Button::Left),
                clicks: u32::from(kind != MouseKind::Move),
                modifiers: 0,
            });
        }
    };
    let holding = beside.holds(owner);
    press();
    let at_once = beside
        .person_points_with(owner, holding)
        .expect("what was pressed at once");
    assert_eq!(at_once.picked.selector, pointed.picked.selector);
    assert_eq!(evaluate("pressed"), 0);
    // Let go, a press is the page's again.
    press();
    until("the page's press", &|| evaluate("pressed") == 1);

    // On a phone's viewport, whose page hears a finger, the person points with the mouse all the same; the page has its touch
    // back after.
    // A page is loaded again as it goes between a computer's and a phone's: what is asked of it next is of the new one.
    let anew = |viewport| {
        evaluate("window.earlier = true; 0");
        beside.set_viewport(owner, viewport, 1.0);
        until("the page loaded again", &|| {
            evaluate("window.earlier === undefined && document.readyState === 'complete'") == true
        });
    };
    anew(Viewport::Phone);
    until("the phone", &|| {
        evaluate("matchMedia('(pointer: coarse)').matches") == true
    });
    evaluate("window.touched = 0; addEventListener('touchstart', () => touched++, true); 0");
    let holding = beside.holds(owner);
    press();
    let phone = (beside.person_points_with(owner, holding)).expect("what was pressed on the phone");
    assert_eq!(phone.viewport, Viewport::Phone);
    assert_eq!(evaluate("touched"), 0);
    until("a finger again", &|| {
        press();
        evaluate("touched").as_i64() > Some(0)
    });
    anew(Viewport::Fit);

    // On a page scrolled down and wider than a crop may be, the crop is of the element all the same, made smaller.
    evaluate(
        "{ const wide = document.createElement('div'); wide.id = 'wide'; wide.style.cssText = \
           'position:absolute;left:0;top:3000px;width:2200px;height:300px;background:#36c'; \
           document.body.append(wide); document.body.style.height = '5000px'; 0 }",
    );
    web.resize(page, 2300, 600, 1.0);
    until("the wide page", &|| evaluate("innerWidth") == 2300);
    evaluate("scrollTo(0, 2950); 0");
    until("scrolled", &|| evaluate("Math.round(scrollY)") == 2950);
    let holding = beside.holds(owner);
    press();
    let wide = (beside.person_points_with(owner, holding)).expect("the wide one");
    assert_eq!(wide.picked.selector, "#wide");
    let crop = wide.crop.expect("its crop");
    let mut read = png::Decoder::new(std::io::Cursor::new(crop))
        .read_info()
        .unwrap();
    let mut dots = vec![0; read.output_buffer_size().unwrap()];
    let drawn = read.next_frame(&mut dots).unwrap();
    assert_eq!(drawn.width, 1600);
    let each = drawn.color_type.samples();
    let middle = ((drawn.height / 2 * drawn.width + drawn.width / 2) as usize) * each;
    let colour = &dots[middle..middle + 3];
    assert_eq!(colour, [0x33, 0x66, 0xcc]);
    evaluate("wide.remove(); document.body.style.height = ''; scrollTo(0, 0); 0");

    let selector = pointed.picked.selector.as_str();
    let found = beside.person_find(owner, selector, &pointed.address);
    assert_eq!(found.unwrap().picked.selector, selector);
    let pin = |n, selector: &str| PagePin {
        n,
        selector: selector.to_owned(),
        address: pointed.address.clone(),
    };
    let pinned = beside.person_pins(owner, &[pin(1, selector), pin(2, "#gone")]);
    assert_eq!(pinned.unwrap().found, [1]);
    beside.close(owner);
}

/// A page that doesn't answer says so from its first load on, and holds nothing of Chrome's own page for it; loaded again
/// once it answers, it is itself.
#[test]
fn a_page_that_does_not_answer_says_so_and_is_empty_until_it_does() {
    use althar_web::beside::{Beside, Line, PageMove};
    use std::io::{Read as _, Write as _};
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("unanswered", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let (server, port) = listener();
    drop(server);
    let beside = Beside::new(web.clone(), String::new());
    let owner = "task_0000000000000000000000000000dead";
    beside
        .person_open(owner, &format!("http://127.0.0.1:{port}/shop"))
        .unwrap();
    let failed = Some(Line::Failed {
        host: format!("127.0.0.1:{port}"),
    });
    let until = |what: &str, holds: &dyn Fn() -> bool| {
        let by = Instant::now() + WAIT;
        while !holds() {
            assert!(Instant::now() < by, "no {what}: {:?}", beside.state(owner));
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let line = || beside.state(owner).and_then(|state| state.line);
    until("line", &|| line() == failed);
    // Chrome's page for it loads after it is said, which is no new page, and it isn't loaded again by itself.
    for _ in 0..160 {
        assert_eq!(line(), failed);
        std::thread::sleep(Duration::from_millis(50));
    }
    let page = beside.page_of(owner).unwrap();
    let said = web.devtools(page).unwrap().call(
        "Runtime.evaluate",
        json!({ "expression": "document.documentElement.children.length", "returnByValue": true }),
        WAIT,
    );
    assert_eq!(said.unwrap()["result"]["value"], 0);

    let server = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    answering(server, |mut stream| {
        let _ = stream.read(&mut [0u8; 4096]);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 19\r\nConnection: close\r\n\r\n<title>Shop</title>");
    });
    beside.person_move(owner, PageMove::Reload);
    until("page", &|| {
        beside
            .state(owner)
            .is_some_and(|state| state.title == "Shop" && !state.loading)
    });
    assert_eq!(line(), None);
    web.stop();
}

/// A canvas's version whose page isn't in the store is painted, as an error's page, and never said to be there to be looked
/// at; loaded again once it is, it is.
#[test]
fn a_canvas_whose_load_failed_isnt_seen_until_it_loads() {
    use althar_web::canvases::manifest::{
        CanvasFile, CanvasManifest, artifact_path, manifest_bytes,
    };
    use althar_web::canvases::shown::{Canvases, Seen};
    use althar_web::canvases::views::CanvasTarget;
    use sha2::{Digest, Sha256};
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("canvas-missing", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let store = tempfile::tempdir().unwrap();
    let digest = |bytes: &[u8]| -> String {
        let digest = Sha256::digest(bytes);
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    };
    let keep = |bytes: &[u8]| {
        let path = artifact_path(store.path(), &digest(bytes));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    };
    let html = b"<!doctype html><title>Plan</title><h1>The plan</h1>";
    let manifest = manifest_bytes(&CanvasManifest {
        entry: "index.html".into(),
        files: vec![CanvasFile::new(
            "index.html",
            &digest(html),
            html.len() as u64,
            "text/html",
        )],
    });
    keep(&manifest);
    let canvases = Canvases::new(web.clone(), store.path().into(), String::new());
    let target = CanvasTarget {
        project_id: "proj_0123456789abcdef0123456789abcdef".into(),
        canvas_id: "cnv_0123456789abcdef0123456789abcdef".into(),
        version: 1,
        manifest: digest(&manifest),
        boards: false,
    };
    let seen = Seen::default();
    let (said, sees) = mpsc::channel();
    let (tell, events) = mpsc::channel();
    let (load, loads) = mpsc::channel();
    let loaded = seen.clone();
    let page = canvases
        .open(
            &target,
            600,
            400,
            1.0,
            move |event| {
                if seen.by(&event) {
                    let _ = said.send(());
                }
                let _ = tell.send(event);
            },
            move |status| {
                loaded.loaded(status);
                let _ = load.send(status);
            },
        )
        .unwrap();
    assert_eq!(loads.recv_timeout(WAIT), Ok(404));
    wait_for(
        &events,
        "the failed load done",
        |event| matches!(event, PageEvent::Said(FromHelper::Address { loading: false, url, .. }) if url.starts_with("althar-canvas:")),
    );
    // Painted at another size, so a frame of it is sure to come.
    web.send(ToHelper::Resize {
        page,
        width: 500,
        height: 300,
        scale: 1.0,
        frames: None,
    });
    wait_for(&events, "the failed load painted", |event| {
        matches!(event, PageEvent::Frame { width: 500, .. })
    });
    assert!(sees.try_recv().is_err(), "a failed load isn't seen");
    keep(html);
    web.send(ToHelper::Move {
        page,
        to: "reload".into(),
    });
    assert_eq!(loads.recv_timeout(WAIT), Ok(200));
    assert_eq!(sees.recv_timeout(WAIT), Ok(()), "loaded, it is");
    web.close(page);
}

/// A page of the web beside a conversation reads from this computer, as in Electron, which never asks: Chromium does, and
/// would refuse it without a word. In a test of its own process, whose environment says which address is the web's.
#[cfg(feature = "test-hooks")]
#[test]
fn a_page_of_the_web_beside_the_conversation_reads_from_this_computer() {
    const SPACES: &str = "ALTHAR_WEB_ADDRESS_SPACES";
    let Ok(spaces) = std::env::var(SPACES) else {
        let (free, port) = listener();
        drop(free);
        let ran = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "a_page_of_the_web_beside_the_conversation_reads_from_this_computer",
                "--nocapture",
            ])
            .env(SPACES, format!("127.0.0.1:{port}=public"))
            .status()
            .unwrap();
        assert!(ran.success(), "with a page of the web: {ran}");
        return;
    };
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("near", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let answers = |server: std::net::TcpListener, body: &'static str| {
        answering(server, move |mut connection| {
            use std::io::{Read as _, Write as _};
            let _ = connection.read(&mut [0u8; 4096]);
            let _ = write!(
                connection,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        });
    };
    let of_the_web = spaces.trim_end_matches("=public").to_string();
    answers(
        std::net::TcpListener::bind(&of_the_web).unwrap(),
        "<html><head><title>Of the web</title></head><body>Here</body></html>",
    );
    let (here, port) = listener();
    answers(here, "from this computer");
    // What a page of each purpose reads from it: one shot offscreen is granted nothing, which says the page is taken for
    // one of the web.
    let reads = |purpose: Purpose, profile: Option<String>| {
        let (tell, events) = mpsc::channel();
        let page = web
            .open(
                Opening {
                    url: format!("http://{of_the_web}/"),
                    width: 400,
                    height: 300,
                    scale: 1.0,
                    purpose,
                    profile,
                    listening: vec![],
                    allowed: vec![format!("http://{of_the_web}/")],
                },
                move |event| {
                    let _ = tell.send(event);
                },
            )
            .unwrap();
        wait_for(
            &events,
            "the page of the web",
            |event| matches!(event, PageEvent::Said(FromHelper::Address { loading: false, url, .. }) if !url.is_empty()),
        );
        let script =
            format!("fetch('http://127.0.0.1:{port}/').then(it => it.text(), () => 'refused')");
        let read = web
            .devtools(page)
            .unwrap()
            .call(
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true, "awaitPromise": true }),
                WAIT,
            )
            .unwrap();
        web.close(page);
        read["result"]["value"].clone()
    };
    assert_eq!(reads(Purpose::Shot, None), "refused");
    assert_eq!(
        reads(Purpose::Beside, Some("task-near".into())),
        "from this computer"
    );
    web.stop();
}

/// The specs read what a page shows over Chromium's own debugging, on the port they give the app: in a test of its own
/// process, which alone has the port in its environment.
#[cfg(feature = "test-hooks")]
#[test]
fn the_specs_reach_a_page_on_their_port() {
    const PORT: &str = "ALTHAR_WEB_DEVTOOLS_PORT";
    let Ok(port) = std::env::var(PORT) else {
        let (free, port) = listener();
        drop(free);
        let ran = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "the_specs_reach_a_page_on_their_port",
                "--nocapture",
            ])
            .env(PORT, port.to_string())
            .status()
            .unwrap();
        assert!(ran.success(), "with a port: {ran}");
        return;
    };
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("port", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let url = serve("<html><head><title>Found by its port</title></head><body>Here</body></html>");
    let (tell, events) = mpsc::channel();
    web.open(
        Opening {
            url,
            width: 400,
            height: 300,
            scale: 1.0,
            purpose: Purpose::Beside,
            profile: Some("a-task".into()),
            listening: Vec::new(),
            allowed: Vec::new(),
        },
        move |event| {
            let _ = tell.send(event);
        },
    )
    .unwrap();
    wait_for(&events, "frame", |event| {
        matches!(event, PageEvent::Frame { .. })
    });
    let asked = || -> std::io::Result<String> {
        use std::io::{Read as _, Write as _};
        let mut stream = std::net::TcpStream::connect(format!("127.0.0.1:{port}"))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(
            stream,
            "GET /json/list HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        )?;
        let mut said = Vec::new();
        // Chromium may leave the connection open: what it said until then is all of it.
        let _ = stream.read_to_end(&mut said);
        Ok(String::from_utf8_lossy(&said).into_owned())
    };
    let deadline = Instant::now() + WAIT;
    let mut last = String::new();
    while Instant::now() < deadline {
        last = asked().unwrap_or_else(|why| why.to_string());
        if last.contains("Found by its port") {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let log = std::fs::read_to_string(cache.path().join("cef.log"));
    panic!("no page on port {port}: {last}\ncef.log: {log:?}");
}

/// Where Chromium has a clipboard of its own, what a page copies is heard for the system's, and what the system has is
/// there for the page to paste, words and a picture.
#[cfg(target_os = "linux")]
#[test]
fn a_page_s_clipboard_is_kept_one_with_the_system_s() {
    use althar_web::clipboard::{Clipboard, Contents};
    use althar_web::protocol::modifiers::CONTROL;
    let cache = tempfile::tempdir().unwrap();
    let Some(web) = web_for("clipboard", cache.path()) else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let (tell, events) = mpsc::channel();
    let opening = Opening {
        url: serve(
            "<body><textarea id=words style='position:absolute;left:20px;top:20px'>of the page</textarea>",
        ),
        width: 400,
        height: 300,
        scale: 1.0,
        purpose: Purpose::Beside,
        profile: None,
        listening: vec![],
        allowed: vec![],
    };
    let page = web
        .open(opening, move |event| {
            let _ = tell.send(event);
        })
        .unwrap();
    wait_for(
        &events,
        "the page",
        |event| matches!(event, PageEvent::Said(FromHelper::Address { loading: false, url, .. }) if !url.is_empty()),
    );
    until_it_takes_a_press(&web, page, 350., 250.);
    let devtools = web.devtools(page).unwrap();
    let evaluate = |script: &str| {
        let params = json!({ "expression": script, "returnByValue": true });
        devtools.call("Runtime.evaluate", params, WAIT).unwrap()["result"]["value"].clone()
    };
    let press = |key_code: i32| {
        for kind in [KeyKind::Down, KeyKind::Up] {
            web.send(ToHelper::Key {
                page,
                kind,
                key_code,
                native: 0,
                character: None,
                modifiers: CONTROL,
            });
        }
    };
    let until = |script: &str| {
        let by = Instant::now() + WAIT;
        while evaluate(script) != true {
            assert!(
                Instant::now() < by,
                "never {script}: {}",
                evaluate("words.value")
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let (copied, heard) = mpsc::channel();
    let clipboard = Clipboard::new(web.clone(), move |contents| {
        let _ = copied.send(contents);
    });
    let words = |text: &str| Contents {
        text: text.into(),
        ..Contents::default()
    };

    clipboard.put(words("from another program"));
    evaluate("words.focus(); words.select()");
    press(0x56);
    until("words.value === 'from another program'");
    // What was put there isn't said back.
    evaluate("words.value = 'two\\nlines'; words.select()");
    press(0x43);
    assert_eq!(heard.recv_timeout(WAIT).unwrap().text, "two\nlines");
    assert!(clipboard.has(&words("two\nlines")) && !clipboard.has(&words("else")));

    evaluate(
        "addEventListener('paste', (event) => { window.pasted = Array.from(event.clipboardData.files, (file) => file.type).join() })",
    );
    let png = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
        .unwrap();
    clipboard.put(Contents {
        png,
        ..Contents::default()
    });
    press(0x56);
    until("window.pasted === 'image/png'");
    web.stop_now();
}
