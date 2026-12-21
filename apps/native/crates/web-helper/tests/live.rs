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
        if let Ok(event) = events.recv_timeout(Duration::from_millis(100))
            && found(&event)
        {
            return event;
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
