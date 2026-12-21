//! What the specs and the memory budget drive the app through (`test-hooks`, never in a release; docs/plans/native.md,
//! "C4. Budgets"): a driver on a Unix socket or stdin (`ALTHAR_DRIVER=socket:<path>` or `stdin`), one command a line,
//! each answered with a line of JSON. It speaks gpui-kit's protocol (`click label:Send`, `type hello`, `key enter`,
//! `find role:button`, `screenshot /tmp/shot.png`, …), which gpui-kit's own driver serves only in a debug build, and
//! the app's own commands besides:
//!
//! - `ready`: answered once the first screen shows as itself and is drawn, as Electron's launch veil goes;
//! - `open home`, `open project <id>`, `open thread <id>`, `open settings <section>`: goes there as the window does, once it is connected, and is
//!   answered once it shows;
//! - `thread first`: scrolls the conversation on show back to its first item, each earlier page read on the way, or
//!   fails after two minutes;
//! - `thread through [px]`: and from there down to its end, `px` (40) a frame, as the budget scrolls Electron's;
//! - `thread end`: or there at once;
//! - `still [ms]`: answered once nothing moves (no place opening, no read under way), or fails after `ms`;
//! - `workspaces`: the workspaces saved, how each window's stands, and the window on show;
//! - `check <ssh target> [launcher] [profile]`: checks a host over SSH, as Add a workspace does, for the window on show: its check's id;
//! - `connect <check> <name>`: saves the workspace checked and opens it in the window's place;
//! - `pair <code> <name>`: pairs a workspace by its code, as Add a workspace does, and opens it in the window's place;
//! - `switch <local|saved id>`: opens a workspace in the window's place, as the chip's menu does;
//! - `forget <saved id>`, `restore <saved id>`: forgets a saved workspace, a paired one's key with it, and puts both
//!   back (Undo), as Manage workspaces does;
//! - `reconnect`: connects the workspace on show again, as Reconnect does;
//! - `state`: where the window is (the workspace of the place asked for, and how it stands), and what the conversation
//!   on show holds: its rows, how many times its view was made, its composer's words, and why its last message
//!   didn't go.

use std::io::{BufRead, BufReader, Write};
use std::rc::Rc;
use std::time::Duration;

use althar_window::navigation::{At, Place};
use althar_window::views::{Screen, ThreadScreen, WindowView};
use gpui_kit::driver::Session;
use gpui_kit::{AnyWindowHandle, App, AsyncApp, Entity, px};
use serde_json::{Value, json};

use crate::Shell;

/// How long a command that waits waits, unless it says.
const WAIT: Duration = Duration::from_secs(30);
/// How long the first screen, a thread's first item or its end may take: as long as the budget gives Electron's.
const LONG_WAIT: Duration = Duration::from_secs(120);
/// How often a wait looks again.
const LOOK: Duration = Duration::from_millis(25);
/// How many looks in a row must find the window still.
const STILL_LOOKS: u32 = 4;

type Line = (String, async_channel::Sender<String>);

/// Starts the driver where `ALTHAR_DRIVER` asks for one.
pub fn start(window: AnyWindowHandle, shell: Rc<Shell>, cx: &mut App) {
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
            // Each command acts on the window on show: the workspace's window shown last.
            let Some((_, view)) = cx.update(|cx| shell.shown(cx)) else {
                continue;
            };
            let said = match workspace_command(&line, &shell, cx).await {
                Some(said) => said,
                None => run(&line, &view, window, &mut session, cx).await,
            };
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

/// The workspaces' own commands, answered as the others are; none where the line isn't one.
async fn workspace_command(line: &str, shell: &Rc<Shell>, cx: &mut AsyncApp) -> Option<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let shown = cx.update(|cx| shell.shown(cx)).map(|(id, _)| id)?;
    let owner = shell.elsewhere.owner_of(&shown)?;
    let controller = shell.elsewhere.controller().clone();
    let answer: Result<Value, String> = match words.as_slice() {
        ["workspaces"] => cx.update(|cx| {
            let frame = shell.frame.borrow().clone();
            let held = frame.map(|frame| frame.read(cx).ids()).unwrap_or_default();
            controller.overview().map(|overview| {
                let saved: Vec<Value> = overview
                    .workspaces
                    .iter()
                    .map(|one| {
                        json!({
                            "id": one.id,
                            "name": one.name,
                            "kind": one.kind(),
                            "standing": shell.elsewhere_standing(&one.id),
                        })
                    })
                    .collect();
                json!({
                    "saved": saved,
                    "windows": overview.windows,
                    "opened": overview.opened,
                    "shown": shown,
                    "held": held,
                })
            })
        }),
        ["check", target, rest @ ..] if rest.len() <= 2 => {
            let mut asked = json!({ "target": target });
            if let Some(launcher) = rest.first() {
                asked["launcher"] = json!(launcher);
            }
            if let Some(profile) = rest.get(1) {
                asked["profile"] = json!(profile);
            }
            controller.inspect(owner, &asked).await.map(
                |checked| json!({ "check": checked.check_id, "workspace": checked.workspace_id }),
            )
        }
        ["connect", check, name] => controller
            .connect(owner, &json!(check), &json!(name), None)
            .map(|()| json!({})),
        ["pair", code, name] => controller
            .pair(owner, &json!(code), &json!(name))
            .await
            .map(|()| json!({})),
        ["switch", id] => controller
            .open(owner, &json!(id), None, None, None, None)
            .map(|()| json!({})),
        ["forget", id] => shell
            .elsewhere
            .connections
            .forget(owner, &json!(id))
            .await
            .map(|()| json!({})),
        ["restore", id] => shell
            .elsewhere
            .connections
            .restore(owner, &json!(id))
            .await
            .map(|()| json!({})),
        ["reconnect"] => {
            shell.elsewhere.reconnect(&shown);
            Ok(json!({}))
        }
        _ => return None,
    };
    Some(match answer {
        Ok(Value::Object(mut fields)) => {
            fields.insert("ok".into(), Value::Bool(true));
            Value::Object(fields).to_string()
        }
        Ok(_) => json!({ "ok": true }).to_string(),
        Err(error) => json!({ "ok": false, "error": error }).to_string(),
    })
}

async fn run(
    line: &str,
    view: &Entity<WindowView>,
    window: AnyWindowHandle,
    session: &mut Session,
    cx: &mut AsyncApp,
) -> String {
    let words: Vec<&str> = line.split_whitespace().collect();
    let answer = match words.as_slice() {
        ["ready"] => ready(view, window, cx).await,
        ["open", "home"] => open(Place::home(), view, cx).await,
        ["open", "project", id] => open(Place::project(*id), view, cx).await,
        ["open", "thread", id] => open(Place::thread(*id), view, cx).await,
        ["open", "settings", section] => {
            let settings = At::Settings {
                section: (*section).to_owned(),
            };
            open(Place::on(althar_client::HERE, settings), view, cx).await
        }
        ["thread", "first"] => first(view, cx).await,
        ["thread", "through"] => through(view, window, 40.0, cx).await,
        ["thread", "through", step] => match step.parse() {
            Ok(step) if step > 0.0 => through(view, window, step, cx).await,
            _ => Err(format!(
                "thread through scrolls a number of px a frame, not {step}"
            )),
        },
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

/// Answered once the first screen shows as itself, connected, and a frame has drawn it.
async fn ready(
    view: &Entity<WindowView>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    wait(LONG_WAIT, cx, |cx| shows_itself(view.read(cx), cx))
        .await
        .map_err(|_| "the first screen didn't show".to_owned())?;
    next_frame(window, cx, |_| {}).await?;
    Ok(cx.update(|cx| state(view, cx)))
}

/// Whether the window is connected and the screen asked for shows as itself.
fn shows_itself(view: &WindowView, cx: &App) -> bool {
    view.live().is_some()
        && !view.navigator().opening()
        && view.navigator().shown().is_some()
        && view.asked_screen().is_some_and(|screen| match screen {
            Screen::Home(home) => home.read(cx).ready(),
            Screen::Board(board) => board.read(cx).ready(),
            Screen::Thread(thread) => thread.read(cx).ready(),
            Screen::Settings(settings) => settings.read(cx).ready(),
        })
}

/// Runs `then` as the window's next frame starts, answered once that frame is drawn.
async fn next_frame(
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
    then: impl FnOnce(&mut App) + 'static,
) -> Result<(), String> {
    let (drawn, frame) = async_channel::bounded(1);
    cx.update(|cx| {
        window.update(cx, |_, window, _| {
            window.on_next_frame(move |_, cx| {
                then(cx);
                let _ = drawn.try_send(());
            })
        })
    })
    .map_err(|_| "the window has closed".to_owned())?;
    frame
        .recv()
        .await
        .map_err(|_| "the window drew no frame".to_owned())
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
    let by = cx.background_executor().now() + LONG_WAIT;
    loop {
        if cx.background_executor().now() >= by {
            let rows = cx.update(|cx| thread.read(cx).rows());
            return Err(format!(
                "the conversation's first item wasn't reached in {} s ({rows} rows read)",
                LONG_WAIT.as_secs()
            ));
        }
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

/// Scrolls the conversation on show from its first row down to its end, `step` px a frame: each step taken as a frame
/// starts and drawn in it, as a page's `requestAnimationFrame` does. Answered with how many frames it took.
async fn through(
    view: &Entity<WindowView>,
    window: AnyWindowHandle,
    step: f32,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let thread = cx
        .update(|cx| view.read(cx).shown_thread())
        .ok_or("no conversation on show")?;
    let top = thread.clone();
    next_frame(window, cx, move |cx| {
        top.update(cx, |thread, cx| {
            thread.scroll_to_top();
            cx.notify();
        })
    })
    .await?;
    let by = cx.background_executor().now() + LONG_WAIT;
    let (mut frames, mut stuck) = (0u32, 0u32);
    let mut last = cx.update(|cx| scrolled(&thread, cx));
    // At its end once the list says so, or once its offset stops moving for two frames: the list stops it there.
    while stuck < 2 && cx.update(|cx| thread.read(cx).list().is_scrolled_to_end()) != Some(true) {
        if cx.background_executor().now() >= by {
            return Err(format!(
                "the conversation's end wasn't reached in {} s",
                LONG_WAIT.as_secs()
            ));
        }
        let one = thread.clone();
        next_frame(window, cx, move |cx| {
            one.update(cx, |thread, cx| {
                thread.list().scroll_by(px(step));
                cx.notify();
            })
        })
        .await?;
        frames += 1;
        let now = cx.update(|cx| scrolled(&thread, cx));
        stuck = if now > last { 0 } else { stuck + 1 };
        last = now;
    }
    let mut said = cx.update(|cx| state(view, cx));
    said["frames"] = frames.into();
    Ok(said)
}

/// How far down the conversation is scrolled, in px.
fn scrolled(thread: &Entity<ThreadScreen>, cx: &App) -> f32 {
    f32::from(-thread.read(cx).list().scroll_px_offset_for_scrollbar().y)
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
            "made": thread.views_made(),
            "composer": thread.composer().text(),
            "unsent": thread.composer().failed(),
        })
    });
    let workspace = &navigator.asked().workspace;
    json!({
        "connected": view.live().is_some(),
        "workspace": workspace,
        "standing": view.workspaces().standing(workspace).map(|standing| format!("{standing:?}")),
        "asked": navigator.asked().address(),
        "shown": navigator.shown(),
        "opening": navigator.opening(),
        "thread": thread,
    })
}
