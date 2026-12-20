//! What the specs and the memory budget drive the app through (`test-hooks`, never in a release; docs/plans/native.md,
//! "C4. Budgets"): a driver on a Unix socket or stdin (`ALTHAR_DRIVER=socket:<path>` or `stdin`), one command a line,
//! each answered with a line of JSON. It speaks gpui-kit's protocol (`click label:Send`, `type hello`, `key enter`,
//! `find role:button`, `screenshot /tmp/shot.png`, …), which gpui-kit's own driver serves only in a debug build, and
//! the app's own commands besides:
//!
//! - `open home`, `open project <id>`, `open thread <id>`: goes there as the window does, once it is connected, and is
//!   answered once it shows;
//! - `thread first`: scrolls the conversation on show back to its first item, each earlier page read on the way;
//! - `thread end`: and down to its end;
//! - `still [ms]`: answered once nothing moves (no place opening, no read under way), or fails after `ms`;
//! - `state`: where the window is, and what the conversation on show holds.

use std::io::{BufRead, BufReader, Write};
use std::time::Duration;

use althar_screens::navigation::Place;
use althar_screens::views::WindowView;
use gpui_kit::driver::Session;
use gpui_kit::{AnyWindowHandle, App, AsyncApp, Entity};
use serde_json::{Value, json};

/// How long a command that waits waits, unless it says.
const WAIT: Duration = Duration::from_secs(30);
/// How often a wait looks again.
const LOOK: Duration = Duration::from_millis(25);
/// How many looks in a row must find the window still.
const STILL_LOOKS: u32 = 4;

type Line = (String, async_channel::Sender<String>);

/// Starts the driver where `ALTHAR_DRIVER` asks for one.
pub fn start(window: AnyWindowHandle, view: Entity<WindowView>, cx: &mut App) {
    let Some(asked) = std::env::var("ALTHAR_DRIVER")
        .ok()
        .filter(|asked| !asked.is_empty())
    else {
        return;
    };
    let (lines, heard) = async_channel::unbounded::<Line>();
    let listening = if asked == "stdin" {
        std::thread::Builder::new()
            .name("althar-driver".into())
            .spawn(move || serve(std::io::stdin().lock(), std::io::stdout(), &lines))
            .map(|_| ())
    } else if let Some(path) = asked.strip_prefix("socket:") {
        listen(path.to_owned(), lines)
    } else {
        eprintln!("ALTHAR_DRIVER is stdin or socket:<path>, not {asked}");
        return;
    };
    if let Err(error) = listening {
        eprintln!("the driver can't listen: {error}");
        return;
    }
    let mut session = Session::new();
    session.add_window(window);
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok((line, answer)) = heard.recv().await {
            let said = run(&line, &view, &mut session, cx).await;
            let _ = answer.send(said).await;
        }
    })
    .detach();
}

#[cfg(unix)]
fn listen(path: String, lines: async_channel::Sender<Line>) -> std::io::Result<()> {
    let _ = std::fs::remove_file(&path);
    let listener = std::os::unix::net::UnixListener::bind(&path)?;
    std::thread::Builder::new()
        .name("althar-driver".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let Ok(writer) = stream.try_clone() else {
                    continue;
                };
                serve(BufReader::new(stream), writer, &lines);
            }
        })?;
    Ok(())
}

/// Reads one connection's lines, each answered before the next is read.
fn serve(reader: impl BufRead, mut writer: impl Write, lines: &async_channel::Sender<Line>) {
    for line in reader.lines() {
        let Ok(line) = line else {
            break;
        };
        let (answer, answered) = async_channel::bounded(1);
        if lines.send_blocking((line, answer)).is_err() {
            break;
        }
        let Ok(said) = answered.recv_blocking() else {
            break;
        };
        if writeln!(writer, "{said}")
            .and_then(|_| writer.flush())
            .is_err()
        {
            break;
        }
    }
}

async fn run(
    line: &str,
    view: &Entity<WindowView>,
    session: &mut Session,
    cx: &mut AsyncApp,
) -> String {
    let words: Vec<&str> = line.split_whitespace().collect();
    let answer = match words.as_slice() {
        ["open", "home"] => open(Place::home(), view, cx).await,
        ["open", "project", id] => open(Place::project(*id), view, cx).await,
        ["open", "thread", id] => open(Place::thread(*id), view, cx).await,
        ["thread", "first"] => first(view, cx).await,
        ["thread", "end"] => end(view, cx),
        ["still"] => still(view, WAIT, cx).await,
        ["still", ms] => match ms.parse() {
            Ok(ms) => still(view, Duration::from_millis(ms), cx).await,
            Err(_) => Err(format!("still waits a number of ms, not {ms}")),
        },
        ["state"] => Ok(cx.update(|cx| state(view, cx))),
        _ => {
            return cx
                .update(|cx| session.execute(line, cx))
                .unwrap_or_else(|| json!({ "ok": true }).to_string());
        }
    };
    match answer {
        Ok(Value::Object(mut fields)) => {
            fields.insert("ok".into(), Value::Bool(true));
            Value::Object(fields).to_string()
        }
        Ok(_) => json!({ "ok": true }).to_string(),
        Err(error) => json!({ "ok": false, "error": error }).to_string(),
    }
}

/// Goes to a place, answered once its screen shows.
async fn open(place: Place, view: &Entity<WindowView>, cx: &mut AsyncApp) -> Result<Value, String> {
    let address = place.address();
    // The window goes nowhere until it has its workspace: as the runtime starts, it waits for it.
    wait(WAIT, cx, |cx| view.read(cx).live().is_some())
        .await
        .map_err(|_| "the window didn't connect to the runtime".to_owned())?;
    view.update(cx, |view, cx| view.go(place, cx));
    wait(WAIT, cx, |cx| {
        let view = view.read(cx);
        view.live().is_some()
            && !view.navigator().opening()
            && view.navigator().asked().address() == address
    })
    .await
    .map_err(|_| format!("{address} didn't show"))?;
    Ok(cx.update(|cx| state(view, cx)))
}

/// Scrolls the conversation on show to its first item, reading each earlier page on the way.
async fn first(view: &Entity<WindowView>, cx: &mut AsyncApp) -> Result<Value, String> {
    let thread = cx
        .update(|cx| view.read(cx).shown_thread())
        .ok_or("no conversation on show")?;
    loop {
        let (whole, reading) = thread.update(cx, |thread, cx| {
            thread.scroll_to_top();
            cx.notify();
            let reading = (!thread.whole()).then(|| thread.read_earlier(cx));
            (thread.whole(), reading)
        });
        match reading {
            Some(reading) => reading.await,
            None if whole => break,
            None => {}
        }
        if cx.update(|cx| thread.read(cx).earlier_failed()) {
            return Err("an earlier page didn't read".into());
        }
        // A frame between pages, as a person's scroll has.
        cx.background_executor().timer(LOOK).await;
    }
    thread.update(cx, |thread, cx| {
        thread.scroll_to_top();
        cx.notify();
    });
    Ok(cx.update(|cx| state(view, cx)))
}

fn end(view: &Entity<WindowView>, cx: &mut AsyncApp) -> Result<Value, String> {
    let thread = cx
        .update(|cx| view.read(cx).shown_thread())
        .ok_or("no conversation on show")?;
    thread.update(cx, |thread, cx| {
        thread.list().scroll_to_end();
        cx.notify();
    });
    Ok(cx.update(|cx| state(view, cx)))
}

async fn still(
    view: &Entity<WindowView>,
    within: Duration,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let started = cx.background_executor().now();
    let mut looks = 0;
    wait(within, cx, |cx| {
        looks = if view.read(cx).still(cx) {
            looks + 1
        } else {
            0
        };
        looks >= STILL_LOOKS
    })
    .await
    .map_err(|_| "the window didn't come to rest".to_owned())?;
    let waited = cx
        .background_executor()
        .now()
        .saturating_duration_since(started);
    Ok(json!({ "waited": waited.as_millis() as u64 }))
}

/// Waits until `done`, looking every `LOOK`, for at most `within`.
async fn wait(
    within: Duration,
    cx: &mut AsyncApp,
    mut done: impl FnMut(&App) -> bool,
) -> Result<(), ()> {
    let by = cx.background_executor().now() + within;
    loop {
        if cx.update(|cx| done(cx)) {
            return Ok(());
        }
        if cx.background_executor().now() >= by {
            return Err(());
        }
        cx.background_executor().timer(LOOK).await;
    }
}

fn state(view: &Entity<WindowView>, cx: &App) -> Value {
    let view = view.read(cx);
    let navigator = view.navigator();
    let thread = view.shown_thread().map(|thread| {
        let thread = thread.read(cx);
        json!({
            "id": thread.thread_id(),
            "rows": thread.rows(),
            "whole": thread.whole(),
            "ready": thread.ready(),
        })
    });
    json!({
        "connected": view.live().is_some(),
        "asked": navigator.asked().address(),
        "shown": navigator.shown(),
        "opening": navigator.opening(),
        "thread": thread,
    })
}
