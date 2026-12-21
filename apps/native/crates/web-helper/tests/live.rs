//! The helper, live: a page opened through the app's end ([`althar_web::web::Web`]), drawn into shared memory, clicked
//! and typed into through the protocol, driven over CEF's DevTools API as the runtime's tools drive a page, and shot
//! and printed offscreen. It needs CEF unpacked where `ALTHAR_CEF_DIR` says (the `install_cef` example puts it there),
//! and is skipped, saying so, where it isn't.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use althar_web::protocol::{Button, FromHelper, KeyKind, MouseKind, Purpose, ToHelper};
use althar_web::web::{Opening, PageEvent, Web};
use base64::Engine;
use serde_json::json;

const WAIT: Duration = Duration::from_secs(30);

fn cef() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("ALTHAR_CEF_DIR")?);
    dir.join(if cfg!(windows) {
        "libcef.dll"
    } else {
        "libcef.so"
    })
    .exists()
    .then_some(dir)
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

#[test]
fn a_page_takes_the_mouse_and_keys_and_is_driven_shot_and_printed() {
    let Some(cef) = cef() else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let cache = tempfile::tempdir().unwrap();
    let web = Web::new(
        PathBuf::from(env!("CARGO_BIN_EXE_althar-web-helper")),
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
    click(100.0, 35.0);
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

#[test]
fn a_canvas_is_served_through_the_window_kept_from_althar_s_listeners_and_printed() {
    let Some(cef) = cef() else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let cache = tempfile::tempdir().unwrap();
    let web = Web::new(
        PathBuf::from(env!("CARGO_BIN_EXE_althar-web-helper")),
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

#[test]
fn a_shot_s_page_never_goes_where_it_was_not_asked_to_be() {
    let Some(cef) = cef() else {
        eprintln!("skipped: ALTHAR_CEF_DIR doesn't hold CEF");
        return;
    };
    let cache = tempfile::tempdir().unwrap();
    let web = Web::new(
        PathBuf::from(env!("CARGO_BIN_EXE_althar-web-helper")),
        cache.path().into(),
        format!("shot-{}", std::process::id()),
    );
    web.set_cef(cef);
    // A page on this computer that sends itself elsewhere as it loads.
    let (server, port) = listener();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            use std::io::{Read, Write};
            let Ok(mut stream) = stream else { continue };
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer);
            let body = "<html><head><title>Here</title></head><body>here<script>\
                        setTimeout(()=>location='http://127.0.0.2:9/elsewhere',50)</script></body></html>";
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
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
    let Some(cef) = cef() else {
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
    use althar_web::agent::Agent;
    use althar_web::bridge::{PageCall, call_of};
    let cache = tempfile::tempdir().unwrap();
    let web = Web::new(
        PathBuf::from(env!("CARGO_BIN_EXE_althar-web-helper")),
        cache.path().into(),
        format!("agent-{}", std::process::id()),
    );
    web.set_cef(cef);
    let form = "<html><head><title>Sign up</title></head><body><h1>Sign up</h1>\
        <label>Name <input id=name></label> <button id=go onclick=\"document.getElementById('said').textContent='Hello, '+document.getElementById('name').value\">Sign up</button>\
        <p id=said></p></body></html>";
    let (tell, events) = mpsc::channel();
    let page = web
        .open(
            Opening {
                url: format!(
                    "data:text/html,{}",
                    form.replace('#', "%23").replace(' ', "%20")
                ),
                width: 600,
                height: 400,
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
    wait_for(&events, "frame", |event| {
        matches!(event, PageEvent::Frame { .. })
    });
    let devtools = web.devtools(page).unwrap();
    let agent = Agent::new(&devtools, &overlay, false);
    // Each call read as the runtime's tools send it, every field checked (bridge.rs), then carried out.
    let run = |call: serde_json::Value| {
        let call: PageCall = call_of(&call).unwrap_or_else(|why| panic!("{why}"));
        agent.run(&call)
    };
    let snapshot = run(json!({ "op": "snapshot" })).unwrap().text;
    eprintln!("{snapshot}");
    assert!(snapshot.contains("Sign up"), "{snapshot}");
    assert!(snapshot.contains("textbox"), "{snapshot}");
    let typed = run(json!({ "op": "type", "target": { "selector": "#name" }, "text": "Grace", "replace": true, "submit": false })).unwrap();
    assert!(typed.text.starts_with("Typed 5"), "{}", typed.text);
    run(json!({ "op": "click", "target": { "selector": "#go" }, "button": "left", "double": false })).unwrap();
    let waited = run(json!({ "op": "wait", "text": "Hello, Grace", "seconds": 10 })).unwrap();
    assert_eq!(waited.text, "It came about.");
    let read =
        run(json!({ "op": "evaluate", "script": "document.getElementById('said').textContent" }))
            .unwrap();
    assert_eq!(read.text, "Hello, Grace");
    run(json!({ "op": "press", "key": "ControlOrMeta+A", "target": { "selector": "#name" } }))
        .unwrap();
    let shot =
        run(json!({ "op": "screenshot", "target": { "selector": "#go" }, "fullPage": false }))
            .unwrap();
    let picture = shot.picture.unwrap();
    assert!(
        picture.width > 20 && picture.width < 200 && picture.height < 80,
        "the button alone: {picture:?}"
    );
    let whole = run(json!({ "op": "screenshot", "fullPage": true }))
        .unwrap()
        .picture
        .unwrap();
    assert_eq!(whole.width, 600);
    assert!(
        run(json!({ "op": "open", "url": "https://example.com/" })).is_err(),
        "the window's to do"
    );
    web.stop();
}
