//! What the specs and the memory budget drive the app through (`test-hooks`, never in a release; docs/plans/native.md,
//! "C4. Budgets"): a driver on a Unix socket or stdin (`ALTHAR_DRIVER=socket:<path>`, on Unix, or `stdin`), one command
//! a line, each answered with a line of JSON. It speaks gpui-kit's protocol (`click label:Send`, `type hello`, `key enter`,
//! `find role:button`, `screenshot /tmp/shot.png`, …), which gpui-kit's own driver serves only in a debug build, and
//! the app's own commands besides:
//!
//! - `ready`: answered once the first screen shows as itself and is drawn, as Electron's launch veil goes, with the CPU the
//!   app took until then;
//! - `open home`, `open project <id>`, `open thread <id>`, `open settings <section>`: goes there as the window does, once it is connected, and is
//!   answered once it shows;
//! - `finder`: opens the finder over the window, or closes it where it is open, as ⌘K does;
//! - `thread first`: scrolls the conversation on show back to its first item, each earlier page read on the way, or
//!   fails after two minutes;
//! - `thread through [px]`: and from there down to its end, `px` (40) a frame, as the budget scrolls Electron's;
//! - `thread end`: or there at once;
//! - `page open <url>`, `page link <url>`: opens a page beside the conversation on show, whatever the setting, or as a link
//!   pressed in it goes; `page state`, `page eval <script>`, `page close`: what it shows, what a script says in it, gone;
//! - `web canvas`, `web where`, `web eval <script>`, `web reload <script>`: the canvas drawn in a page of its own: its address and
//!   profile, what a script comes to in it, and it loaded again with a script run before its own;
//! - `canvas open <id> [version]`: opens a canvas beside the conversation on show, answered once it is drawn;
//! - `canvas room <id>`: a canvas drawn as in its artifact's own room, its head's actions over it, answered once drawn;
//! - `idle [ms]`: how many frames the window draws in `ms` (5000) with nothing asked of it, and the CPU they take;
//! - `minimise` and `activate`: puts the window away, and brings it back before the others;
//! - `served …`: a picture as the windows read it, and a screenshot as an agent asks for one (served.rs);
//! - `running`: what moves for as long as work runs, beside the conversation on show;
//! - `dictate [ms]`: hears the microphone for `ms` (500) and writes down what was said, as the window's dictation would:
//!   how many moments it heard, how loud the loudest was, and the words;
//! - `computer <task> <thread> <call>`: what the lead of a task's turn asks of this computer (`computerBridge.ts`), as
//!   the runtime would: what it came to, or that it still waits a second on, as an ask does for the person;
//! - `still [ms]`: answered once nothing moves (no place opening, no read under way), or fails after `ms`;
//! - `workspaces`: the workspaces saved, how each window's stands, and the window on show;
//! - `check <ssh target> [launcher] [profile]`: checks a host over SSH, as Add a workspace does, for the window on show: its check's id;
//! - `connect <check> <name>`: saves the workspace checked and opens it in the window's place;
//! - `pair <code> <name>`: pairs a workspace by its code, as Add a workspace does, and opens it in the window's place;
//! - `switch <local|saved id> …`: opens a workspace in the window's place, as the chip's menu does, or several, each
//!   asked for before the one before it shows;
//! - `forget <saved id>`, `restore <saved id>`: forgets a saved workspace, a paired one's key with it, and puts both
//!   back (Undo), as Manage workspaces does;
//! - `manage`, `manage connect`, `manage close`: shows Manage workspaces, or Connect a workspace, over the window on
//!   show, or takes it away;
//! - `reconnect`: connects the workspace on show again, as Reconnect does;
//! - `tray click`: a click on Althar's mark in the tray, which a spec can't press, as Electron's specs emit it;
//! - `tray tree`, `tray press <x> <y>`: what its sheet shows, as `tree` says a window, and a click in it;
//! - `tray said`: the notifications that said Althar is in the tray;
//! - `computer states`: how many turns ask for this computer or use it;
//! - `tray state`: whether the mark is in the tray and its sheet is open;
//! - `state`: where the window is (the workspace of the place asked for, and how it stands), and what the conversation
//!   on show holds: its rows, how many times its view was made, its composer's words, and why its last message
//!   didn't go;
//! - `tree`: what the end-to-end specs' driver finds parts by (apps/desktop/e2e/driver/native.ts), from a frame drawn
//!   for it: each observed part (its role, label, value, description, states, box and whether it shows), each line of
//!   text painted (its words, box and whether it shows), and the window as `window` says it;
//! - `case`: the window as the conformance suite reads a story, its nodes and its lines of text (case.rs);
//! - `blur`: takes the keys from whatever has them, as a page's `blur()`;
//! - `hand …`: the person's hand, one movement at a time: a key held, the pointer pulled past the window's edge (hand.rs);
//! - `window`: the window's inner size, its scale, the theme it shows and whether motion is reduced;
//! - `zoom in|out|reset`: zooms Althar as the View menu's items do;
//! - `appearance light|dark`: shows the kit's theme, as a page's `prefers-color-scheme` does Electron's;
//! - `motion reduce|full`: reduces motion or lets it play, as a page's `prefers-reduced-motion` does;
//! - `kept <key>`, `keep <key> <value>`: what the window keeps under a key between launches, as a page's `localStorage`;
//! - `conversation [px]`: how far down the conversation on show is scrolled, a task's or a project's, or scrolls it there;
//! - `conversation end`, `conversation by <px>`: brings it to its end, or scrolls it that far;
//! - `back`, `back to <px>`, `back sweep <px>`: how much of the conversation on show is read and where it stands; turns the wheel
//!   back to there, and what is drawn then (`tree`); goes up through it, that far a frame (hooks/back.rs);
//! - `put away`: has the windows count as put away until the app brings itself forward (GPUI hides none);
//! - `windows`: Althar's windows, parked ones among them, each by the name a line starts with to act on it
//!   (`@<name> tree`); `@tray` is the tray's sheet, or the island. A line that names none acts on the one on show, and
//!   one whose window is closed, or parked behind another, is answered with which (`gone`);
//! - `close`: closes the window, as its close button does; `close closing`, `close destroyed`: with a click on Althar's
//!   icon on the Dock arriving as it starts to close, or once it is gone;
//! - `remake`: makes a workspace elsewhere's window again from what it kept, as a page's reload: its name now;
//! - `state workspace`: how the window's workspace is connected, and as what (`ClientIdentity`'s role);
//! - `folder`: picks a folder as the window's parts do: what it was granted, or none where it isn't this computer's;
//! - `apart <saved id>`: opens a workspace in a window of its own, beside this one;
//! - `reopen`: a click on Althar's icon on the Dock, which opens a window where none is;
//! - `menu report`: presses a Mac's Help › Report a problem;
//! - `question`, `question answered`: asks one as the app does what it hasn't a part for, by the system's own box where
//!   `ALTHAR_SYSTEM_BOXES=1`; and which of its two answers was given, none until one is;
//! - `features`: the features the window is told are on, and whether it may change them;
//! - `shown`: the files the app showed in the file manager, which opens nothing for a spec;
//! - `quit`: quits as the menu's Quit does, answered before the app goes;
//! - `menu`, `menu workspaces`: the app's menus, by their labels, their items', and whether a bar shows them; or picks Workspaces;
//! - `menu fill`: picks the menu's full screen, which the system answers in its own time (`window`'s `fullScreen`);
//! - `full screen in|out`: tells the windows they are in full screen, as the system does, without filling it;
//! - `go <address>`: goes to an address as the window writes them (`state`'s `asked`);
//! - `watch <label>`, `watched <label>`: whether a part by that label shows in any frame drawn from then on;
//! - `timed <label>`, `took`: how long the last press took to show in the part by that label, in ms (timed.rs);
//! - `presses`: each press since last asked, by the engine's own clock: from its event to its frame in the system's hands;
//! - `felt <what>`: a hand's movement, and when each frame after it was handed to the system (felt.rs);
//! - `say <words> <ms>`: the agent of the task on show says so many words, one more each `ms` (said.rs);
//! - `memory`: what the app holds, in MB;
//! - `computers`: the tasks that use the computer, or ask to;
//! - `online true`, `online false`: the computer's connection, as if it were there or gone;
//! - `runtime`: its process; `runtime hold`, `runtime release`: holds what the window sends it (`runtime hold TryAgain`,
//!   that call alone), or sends it on (hold.rs);
//! - `attention catch`, `attention away|back`, `attention`, `attention click`: catches notifications, the count and what
//!   keeps this computer awake; has the person be in another app, or back; what was caught; clicks the last notification, or with a title after it, the last of that title;
//! - `power battery|mains`: what powers this computer, once attention is caught;
//! - `outside catch`, `outside`: catches the pages opened outside; those opened since last asked;
//! - `buttons catch`, `buttons`: catches what the bar's window buttons ask for; what they asked for;
//! - `tray said`: the notifications that said Althar is in the tray;
//! - `choose folder ["<path>", …]`: what the folder picker answers from now on, as the specs answer Electron's
//!   (`dialog.showOpenDialog` replaced), taken by [`chosen_folders`];
//! - `pick files ["<path>", …]`: what the picker of files answers from now on, as a page's file input is given them;
//! - `drag files <x> <y> ["<path>", …]`, `drop files <x> <y>`: files on disk held over a point of the window, then let go,
//!   as from the file manager;
//! - `drag text <x> <y> "<words>"`, `drop text <x> <y>`: words held over a point of the window, then let go, as from
//!   another app;
//! - `contrast <window> <text> <link> <gray> <highlight> <on it>`, `contrast off`: a contrast theme on, each colour as
//!   `#rrggbb`, as Windows gives one, and off; `colours`: what words, and what is behind them, are drawn in;
//! - `middle scrolls`: what scrolls does by the middle button from now on, as it does on Windows;
//! - `caret`: how long each phase of a field's caret's blink is;
//! - `copy files ["<path>", …]`: files on the clipboard, as the file manager's Copy puts them there;
//! - `copy picture "<path>"`: a PNG on the clipboard as a picture alone, with no file behind it;
//! - `clipboard`: the words on the clipboard;
//! - `save into <path>`: the folder what is saved goes in from now on, under the name its dialog offers
//!   (`dialog.showSaveDialog` replaced);
//! - `save picture <address> <name>`: saves a picture of Althar's, by its address, as Download on it does;
//! - `saves`: where each save was offered to go, in order;
//! - `frames`: how many frames the window has drawn and presented;
//! - `moving <x> <y> <width> <height> <ms>`: what keeps changing in that box of the window over `ms`;
//! - `listen <card>`, `heard`: what animates in the conversation and which of its blocks move, but the card of that name;
//! - `moved <ms>`: what moved since last asked, once what moves has ended or `ms` later (moved.rs);
//! - `words watch <word>`, `words seen`: each line painted on any frame since that held the word;
//! - `dock`: the picture last put on the Dock;
//! - `grow cards`: each card of a task that isn't at work grows, as one does when a line comes under its title;
//! - `fault`: a fault of the app's own, which ends it, unanswered: it reads what isn't there;
//! - `panic <message>`: a panic on a thread of its own, as a bug in the app would be one;
//! - `break draw <times>`: what a task's conversation says can't be drawn, the next so many times;
//! - `break window <times>`: nor a window, whatever it shows;
//! - `break press`, `break task`: a panic as the window answers a press, halfway through what it does, and in a task of it.
//!
//! `ALTHAR_WINDOW_CLOCK` fixes the window's clock from its first screen (watch.rs).

mod aloud;
mod app;
mod back;
mod case;
pub mod felt;
mod hand;
mod hold;
mod key;
mod moved;
mod said;
mod served;
mod size;
mod timed;
mod timely;
mod watch;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use althar_client::Standing;
use althar_client::reads::ReadEvent;
use althar_kit::files::picker::FilesPicked;
use althar_kit::foundations::{ProjectInk, ProjectMark, TaskStatus};
use althar_kit::observe;
use althar_kit::primitives::{LiveDot, Skeleton, Spinner, StepTrack, TaskGlyph, track_of};
use althar_kit::theme::{ActiveTheme, Appearance, Theme};
use althar_kit_thread::reasoning::thinking;
use althar_window::features::canvases::model::OpenCanvas;
use althar_window::features::canvases::view::CanvasScreen;
use althar_window::host::PictureKept;
use althar_window::navigation::Place;
use althar_window::views::{Screen, TaskScreen, WindowView};
use gpui_kit::driver::Session;
use gpui_kit::test::{ElementSnapshot, TestQueryExt, TestWindowExt};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, ClipboardEntry, ClipboardItem,
    Context, Entity, ExternalPaths, ExternalText, FileDropEvent, IntoElement, Keystroke,
    PaintedText, ParentElement as _, Pixels, PlatformInput, Render, Styled as _, Window, div, px,
};
use serde_json::{Value, json};

use crate::Shell;
use crate::edge::Edge;

pub use app::came_forward;
pub use hold::Holds;
pub use watch::fix_clock;
#[cfg(target_os = "macos")]
pub use watch::put_on_dock;

/// How long a command that waits waits, unless it says.
const WAIT: Duration = Duration::from_secs(30);
/// How long the first screen, a thread's first item or its end may take: as long as the budget gives Electron's.
const LONG_WAIT: Duration = Duration::from_secs(120);
/// How often a wait looks again.
const LOOK: Duration = Duration::from_millis(25);
/// How long the window is given to hear of what was done by another client, which is told in ms, and to draw it.
const HEARD: Duration = Duration::from_millis(1500);
/// How many looks in a row must find the window still.
const STILL_LOOKS: u32 = 4;

type Line = (String, async_channel::Sender<String>);

/// The answer given to the question a spec had asked ([`asks`]).
static ANSWERED: Mutex<Option<usize>> = Mutex::new(None);

/// Asks a question over the window, Go on or Cancel, and keeps which was answered.
fn asks(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<Value, String> {
    let asked = window
        .update(cx, |_, window, cx| {
            let answers = [
                gpui_kit::PromptButton::ok("Go on"),
                gpui_kit::PromptButton::cancel("Cancel"),
            ];
            window.prompt(
                gpui_kit::PromptLevel::Info,
                "Go on?",
                Some("Asked by a spec."),
                &answers,
                cx,
            )
        })
        .map_err(|error| error.to_string())?;
    cx.spawn(async move |_| {
        let answer = asked.await.ok();
        *ANSWERED.lock().unwrap_or_else(|poison| poison.into_inner()) = answer;
    })
    .detach();
    Ok(json!({}))
}

/// The files shown in the file manager, in order.
static SHOWN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Keeps a file that would be shown in the file manager, where a spec drives the app; whether it was kept.
pub fn keeps_shown(path: &std::path::Path) -> bool {
    let driven = std::env::var("ALTHAR_DRIVER").is_ok_and(|asked| !asked.is_empty());
    if driven && let Ok(mut shown) = SHOWN.lock() {
        shown.push(path.to_owned());
    }
    driven
}

/// The folders the folder picker answers with, once a spec has said (`choose folder`).
static CHOSEN: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);

/// The folder saves go in, once a spec has said (`save into`), and where each was offered to go.
static SAVES: Mutex<Option<(PathBuf, Vec<PathBuf>)>> = Mutex::new(None);

/// Where a save goes in a test build, where a spec has said: its dialog, which would open on `offered`, isn't.
pub fn saved_into(offered: &std::path::Path) -> Option<PathBuf> {
    let mut saves = SAVES.lock().ok()?;
    let (into, all) = saves.as_mut()?;
    all.push(offered.to_owned());
    Some(into.clone())
}

/// What the folder picker answers in a test build, where a spec has said (`choose folder`): the shell's picker asks it
/// before the system's, as Electron's main has its dialog replaced.
pub fn chosen_folders() -> Option<Vec<PathBuf>> {
    CHOSEN.lock().ok()?.clone()
}

/// What Althar said, the window gone, of where it is: title and words.
static SAID_IN_TRAY: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Althar says, as a notification, that it is in the tray.
pub fn said_in_tray(title: &str, body: &str) {
    if let Ok(mut said) = SAID_IN_TRAY.lock() {
        said.push((title.to_owned(), body.to_owned()));
    }
}

/// What Althar said so.
fn said_so_far() -> Vec<(String, String)> {
    SAID_IN_TRAY
        .lock()
        .map(|said| said.clone())
        .unwrap_or_default()
}

/// Whether the driver has started: it outlives the window it started with.
static STARTED: AtomicBool = AtomicBool::new(false);

/// Starts the driver where `ALTHAR_DRIVER` asks for one.
///
/// Called for each window opened: the first starts it, and it goes on with those open now.
pub fn start(shell: Rc<Shell>, cx: &mut App) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    // Only the frame a `tree` is read from: what an app draws besides would be kept for ever.
    observe::record(false);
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
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok((line, answer)) = heard.recv().await {
            let said = heard_line(&line, &shell, &mut session, cx).await;
            let _ = answer.send(said).await;
        }
    })
    .detach();
}

/// Which of Althar's windows a line acts on.
#[derive(Debug, PartialEq, Eq)]
enum Named<'a> {
    /// The window on show, in the OS window in front.
    Shown,
    /// The tray's sheet, or the island round the notch.
    Tray,
    /// One by its name, as `windows` lists them.
    One(&'a str),
}

/// A window's name for the driver: its own, whatever OS window it shows in, and never that of one opened after it closed.
fn name_of(view: &Entity<WindowView>) -> String {
    view.entity_id().as_u64().to_string()
}

thread_local! {
    /// Each window made again in its place, by its name before, and its name since.
    static MADE_AGAIN: RefCell<HashMap<String, String>> = RefCell::default();
}

/// A window was made again in its place, as a page loads again: a line that names the one before acts on it.
pub(crate) fn made_again(before: &Entity<WindowView>, since: &Entity<WindowView>) {
    let (before, since) = (name_of(before), name_of(since));
    MADE_AGAIN.with_borrow_mut(|made| made.insert(before, since));
}

/// The name a window goes by now.
fn now_named(name: &str) -> String {
    MADE_AGAIN.with_borrow(|made| {
        let mut name = name;
        while let Some(since) = made.get(name) {
            name = since;
        }
        name.to_owned()
    })
}

/// A line's window (`@<name> …`), and its command.
fn named(line: &str) -> (Named<'_>, &str) {
    let line = line.trim();
    let Some(rest) = line.strip_prefix('@') else {
        return (Named::Shown, line);
    };
    let (name, command) = rest.split_once(' ').unwrap_or((rest, ""));
    match name {
        "tray" => (Named::Tray, command),
        name => (Named::One(name), command),
    }
}

/// Why a line named a window that doesn't show, as the driver tells one from another: `closed`, or `parked` behind
/// another window.
fn not_there(why: &str) -> String {
    json!({ "ok": false, "error": format!("the window is {why}"), "gone": why }).to_string()
}

async fn heard_line(
    line: &str,
    shell: &Rc<Shell>,
    session: &mut Session,
    cx: &mut AsyncApp,
) -> String {
    let said = heard_once(line, shell, session, cx).await;
    // Reading a window draws it: one that couldn't be is read again once it is back.
    let reads = ["tree", "aloud", "window"].contains(&named(line).1);
    if reads && shell.opens_again() {
        return heard_once(line, shell, session, cx).await;
    }
    said
}

async fn heard_once(
    line: &str,
    shell: &Rc<Shell>,
    session: &mut Session,
    cx: &mut AsyncApp,
) -> String {
    let (name, line) = named(line);
    if line == "tree"
        && let Some(wait) = althar_window::views::settling::read_in()
    {
        cx.background_executor().timer(wait).await;
    }
    if let Some(answer) = app::answer(line, shell, cx) {
        return said(answer);
    }
    let edge = shell.edge.borrow().clone();
    if name == Named::Tray {
        let Some(window) = edge.and_then(|edge| edge.shown_window()) else {
            return not_there("closed");
        };
        return on_window(line, window, session, cx);
    }
    // The first screen is waited for from before its window has opened.
    if line == "ready" {
        let _ = wait(LONG_WAIT, cx, |_| !shell.os_windows().is_empty()).await;
    }
    // One that couldn't be drawn has closed, and is on its way back.
    let _ = wait(WAIT, cx, |_| !shell.opens_again()).await;
    let windows = shell.os_windows();
    let on = match &name {
        Named::One(name) => cx.update(|cx| {
            let name = now_named(name);
            windows.iter().find_map(|window| {
                let (workspace, view) =
                    (window.views(cx).into_iter()).find(|(_, view)| name_of(view) == name)?;
                Some((window.handle, view, workspace))
            })
        }),
        _ => cx.update(|cx| {
            let window = shell.front(cx)?;
            let frame = window.frame.read(cx);
            Some((
                window.handle,
                frame.shown().clone(),
                frame.shown_id().to_owned(),
            ))
        }),
    };
    if let Some(asked) = line.trim().strip_prefix("save picture ") {
        let (address, name) = asked.split_once(' ').unwrap_or((asked, "picture"));
        let client = cx.update(|cx| cx.http_client());
        let kept = crate::save_picture::save(address.into(), name.into(), client, cx.clone()).await;
        return said(match kept {
            PictureKept::Failed(why) => Err(why),
            kept => Ok(json!({ "kept": kept == PictureKept::Kept })),
        });
    }
    // What acts on the app's picker or its tray needs no window.
    if let Some(answer) = on_app(line, edge.as_ref(), cx) {
        return said(answer);
    }
    let Some((window, view, workspace)) = on else {
        return not_there("closed");
    };
    if let Some(said) = workspace_command(line, &workspace, shell, cx).await {
        return said;
    }
    // Parked behind another, a window can't be pressed, but keeps what it kept and stands as it does.
    let behind = cx.update(|cx| {
        (windows.iter())
            .find(|one| one.handle == window && one.frame.read(cx).shown_id() != workspace)
            .map(|one| one.frame.clone())
    });
    // What it would draw is read all the same, as a page hidden with its window has it.
    if let Some(frame) = &behind
        && line == "tree"
    {
        let before = frame.update(cx, |frame, cx| frame.draw_instead(&workspace, cx));
        let read = tree(window, cx);
        if let Some(before) = before {
            frame.update(cx, |frame, cx| frame.draw_instead(&before, cx));
        }
        return said(read);
    }
    let reads = line == "state" || line.starts_with("kept ") || line.starts_with("keep ");
    if behind.is_some() && !reads {
        return not_there("parked");
    }
    run(line, &view, window, shell, session, cx).await
}

/// What a spec does in any of Althar's windows: reads what it draws, and presses in it.
fn on_window(
    line: &str,
    window: AnyWindowHandle,
    session: &mut Session,
    cx: &mut AsyncApp,
) -> String {
    // What scrolled is drawn where it is, for what is read of where things are.
    let _ = cx.update(|cx| window.update(cx, |_, window, cx| window.settle(cx)));
    if let Some(at) = hand::clicks_at(line) {
        return said(hand::click(at, window, cx));
    }
    if line.starts_with("click ") {
        timed::pressed();
    }
    match line {
        "tree" => said(tree(window, cx)),
        "aloud" => said(aloud::read(window, cx)),
        "case" => said(case::read(window, cx)),
        _ if line.starts_with("hand ") => said(hand::answer(line, window, cx)),
        "window" => said(facts(window, cx)),
        _ if line.starts_with("insert ") => said(insert(&line["insert ".len()..], window, cx)),
        "close" => said(
            cx.update(|cx| window.update(cx, |_, window, _| window.remove_window()))
                .map(|()| json!({}))
                .map_err(|_| "the window has closed".to_owned()),
        ),
        _ => cx.update(|cx| {
            session.add_window(window);
            session.execute(&format!("target {}", window.window_id().as_u64()), cx);
            session
                .execute(line, cx)
                .unwrap_or_else(|| json!({ "ok": true }).to_string())
        }),
    }
}

/// Words put in the field that has the keys, all at once, as a page's `fill` puts them: `type` draws a frame for each letter.
fn insert(words: &str, window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<Value, String> {
    let words: String = serde_json::from_str(words).map_err(|_| "which words, as JSON")?;
    let taken = cx.update(|cx| {
        window.update(cx, |_, window, cx| {
            // The field of the last frame drawn takes them.
            window.render_frame(cx);
            let whole = Keystroke {
                key_char: Some(words),
                ..Keystroke::default()
            };
            let taken = window.dispatch_keystroke(whole, cx);
            window.render_frame(cx);
            taken
        })
    });
    match taken {
        Ok(true) => Ok(json!({})),
        Ok(false) => Err("no field has the keys".to_owned()),
        Err(_) => Err("the window has closed".to_owned()),
    }
}

fn facts(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<Value, String> {
    cx.update(|cx| window.update(cx, |_, window, cx| window_facts(window, cx)))
        .map_err(|_| "the window has closed".to_owned())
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
                serve(std::io::BufReader::new(stream), writer, &lines);
            }
        })?;
    Ok(())
}

/// The driver's socket is a Unix socket: on Windows a driver speaks on the app's stdin (`ALTHAR_DRIVER=stdin`).
#[cfg(not(unix))]
fn listen(_path: String, _lines: async_channel::Sender<Line>) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "ALTHAR_DRIVER=socket:<path> is a Unix socket; on this system the driver is ALTHAR_DRIVER=stdin",
    ))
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

/// The workspaces' own commands, for the window on `shown`, answered as the others are; none where the line isn't one.
async fn workspace_command(
    line: &str,
    shown: &str,
    shell: &Rc<Shell>,
    cx: &mut AsyncApp,
) -> Option<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let owner = shell.elsewhere.owner_of(shown)?;
    let controller = shell.elsewhere.controller().clone();
    let answer: Result<Value, String> = match words.as_slice() {
        ["workspaces"] => cx.update(|cx| {
            let held = (shell.holding(shown, cx))
                .map(|window| window.frame.read(cx).ids())
                .unwrap_or_default();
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
        // Each at once, as picks made before a window has drawn.
        ["switch", ids @ ..] => (ids.iter())
            .try_for_each(|id| controller.open(owner, &json!(id), None, None, None, None))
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
        ["manage"] => {
            cx.update(|cx| shell.manage(shown, true, cx));
            Ok(json!({}))
        }
        ["manage", "connect"] => {
            cx.update(|cx| shell.connect_dialog(shown, cx));
            Ok(json!({}))
        }
        ["manage", "close"] => {
            cx.update(|cx| shell.manage(shown, false, cx));
            Ok(json!({}))
        }
        ["remake"] => cx
            .update(|cx| shell.remake(shown, None, cx))
            .map(|view| json!({ "id": name_of(&view) })),
        ["state", "workspace"] => {
            let state = controller.state(owner);
            let device = (state.identity.as_ref()).map(|identity| identity.device_id.clone());
            Ok(json!({
                "connection": state.connection,
                "role": state.identity.map(|identity| identity.role),
                "device": device,
            }))
        }
        ["apart", id] => controller
            .open(owner, &json!(id), None, None, Some(&json!(true)), None)
            .map(|()| json!({})),
        ["reconnect"] => {
            shell.elsewhere.reconnect(shown);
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

/// The commands on the app's folder picker and its tray, which need no window; none where it isn't one.
fn on_app(line: &str, edge: Option<&Rc<Edge>>, cx: &mut AsyncApp) -> Option<Result<Value, String>> {
    let words: Vec<&str> = line.split_whitespace().collect();
    // Paths can hold spaces: the rest of the line is a JSON list of them, or one path.
    if let Some(into) = line.trim().strip_prefix("save into ") {
        if let Ok(mut saves) = SAVES.lock() {
            *saves = Some((into.into(), Vec::new()));
        }
        return Some(Ok(json!({ "into": into })));
    }
    if line.trim() == "saves" {
        let offered = SAVES
            .lock()
            .ok()
            .and_then(|saves| Some(saves.as_ref()?.1.clone()));
        return Some(Ok(json!({ "offered": offered.unwrap_or_default() })));
    }
    if let Some(rest) = line.trim().strip_prefix("choose folder") {
        return Some(chosen(rest).map(|folders| {
            let said = json!({ "folders": folders });
            if let Ok(mut held) = CHOSEN.lock() {
                *held = Some(folders);
            }
            said
        }));
    }
    Some(match words.as_slice() {
        ["tray", "click"] => match edge {
            Some(edge) => {
                cx.update(|cx| edge.clicked(cx));
                Ok(json!({}))
            }
            None => Err("the app has no edge".into()),
        },
        // What the edge shows: the sheet, or the island round the notch.
        ["tray", "tree"] => match edge.and_then(|edge| edge.shown_window()) {
            Some(window) => tree(window, cx),
            None => Err("the edge shows nothing".into()),
        },
        // The pointer onto the island, or off it, as the watch on it says where there is one to move.
        ["tray", "point", on] => match edge {
            Some(edge) => {
                cx.update(|cx| edge.point(*on == "on", cx));
                Ok(json!({}))
            }
            None => Err("the app has no edge".into()),
        },
        ["tray", "state"] => Ok(json!({
            "inTray": edge.is_some_and(|edge| edge.in_tray()),
            "notch": edge.is_some_and(|edge| edge.room().0),
            "sheetOpen": edge.is_some_and(|edge| edge.sheet_open()),
            "island": edge.and_then(|edge| edge.island()).map(|stands| json!({
                "visible": stands.visible,
                "pointed": stands.pointed,
            })),
        })),
        _ => return None,
    })
}

async fn run(
    line: &str,
    view: &Entity<WindowView>,
    window: AnyWindowHandle,
    shell: &Rc<Shell>,
    session: &mut Session,
    cx: &mut AsyncApp,
) -> String {
    // Paths can hold spaces: the rest of the line is a JSON list of them.
    let words: Vec<&str> = line.split_whitespace().collect();
    if let ["pick" | "drag" | "drop" | "copy", "files", ..] | ["drag" | "drop", "text", ..] =
        words.as_slice()
    {
        return said(files(line.trim(), window, cx));
    }
    if let ["copy", "picture", ..] = words.as_slice() {
        return said(copy_picture(line.trim(), cx));
    }
    let answer = match words.as_slice() {
        ["frames"] => cx
            .update(|cx| window.update(cx, |_, window, _| window.frames_presented()))
            .map(|presented| {
                let drawn = althar_window::views::DRAWN.load(Ordering::Relaxed);
                json!({ "drawn": drawn, "presented": presented })
            })
            .map_err(|why| why.to_string()),
        ["moving", asked @ ..] => watch::moving(window, asked, cx).await,
        ["listen", ..] => {
            let card = line.trim().trim_start_matches("listen ").to_owned();
            watch::listen(window, card, cx)
        }
        ["heard"] => watch::heard(),
        ["moved", most] => moved::moved(window, most, cx).await,
        ["words", "watch", word] => watch::watch_words(window, (*word).to_owned(), cx),
        ["words", "seen"] => Ok(watch::words_seen()),
        ["dock"] => Ok(watch::dock()),
        ["grow", "cards"] => {
            cx.update(|cx| {
                cx.set_global(althar_kit_coordinator::GrownCards);
                cx.refresh_windows();
            });
            Ok(json!({}))
        }
        ["fault"] => watch::fault(),
        ["break", "draw", times] => match times.parse() {
            Ok(times) => {
                althar_window::views::breaking::draws(times);
                cx.update(|cx| cx.refresh_windows());
                Ok(json!({}))
            }
            Err(_) => Err(format!("how many times, not {times}")),
        },
        ["break", "window", times] => match times.parse() {
            Ok(times) => {
                althar_window::views::breaking::windows(times);
                cx.update(|cx| cx.refresh_windows());
                Ok(json!({}))
            }
            Err(_) => Err(format!("how many times, not {times}")),
        },
        ["break", "press"] => {
            // Refused, as the window has no answer: it goes on.
            let answered = cx.update(|cx| {
                window.update(cx, |_, _, cx| {
                    view.update(cx, |_, cx| {
                        cx.notify();
                        panic!("a press broke");
                    })
                })
            });
            Ok(json!({ "answered": answered.is_ok() }))
        }
        ["break", "task"] => {
            let view = view.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                view.update(cx, |_, _| {
                    let none: Vec<u8> = Vec::new();
                    let at = std::hint::black_box(3);
                    println!("{}", none[at]);
                });
            })
            .detach();
            Ok(json!({}))
        }
        ["below", width, height] => size::below(width, height, window, cx),
        ["panic", ..] => {
            let message = line.trim().trim_start_matches("panic ").to_owned();
            Ok(watch::panic(message))
        }
        ["contrast", "off"] => Ok({
            cx.update(|cx| crate::window_host::show_contrast(None, cx));
            json!({})
        }),
        ["contrast", colours @ ..] => contrast_of(colours).map(|theme| {
            cx.update(|cx| crate::window_host::show_contrast(Some(theme), cx));
            json!({})
        }),
        // What the window's words and what is behind them are drawn in, each as `#rrggbb`.
        ["colours"] => Ok({
            let tokens = cx.update(|cx| cx.theme().tokens);
            let hex = |colour: althar_tokens::Rgba| {
                let [r, g, b, _] = colour.bytes();
                format!("#{r:02x}{g:02x}{b:02x}")
            };
            json!({ "text": hex(tokens.t_1), "behind": hex(tokens.n_2) })
        }),
        ["middle", "scrolls"] => Ok({
            cx.update(|cx| cx.set_middle_button_scrolls(true));
            json!({})
        }),
        // How long each phase of a field's caret is, in milliseconds; none where it doesn't blink.
        ["caret"] => Ok({
            let blink = cx.update(|cx| gpui_kit::base::Theme::global(cx).cursor_blink);
            json!({ "phase": blink.interval().map(|phase| phase.as_millis() as u64) })
        }),
        ["clipboard"] => Ok({
            let held = cx.update(|cx| cx.read_from_clipboard());
            let files = held.iter().flat_map(|held| held.entries());
            let files = files.filter_map(|entry| match entry {
                ClipboardEntry::ExternalPaths(files) => Some(files.paths()),
                _ => None,
            });
            json!({
                "files": files.flatten().collect::<Vec<_>>(),
                "text": held.as_ref().and_then(|held| held.text()),
            })
        }),
        // What the app itself took to come this far, beside what it waited.
        ["ready"] => ready(view, window, cx).await.map(|mut answer| {
            answer["cpuMs"] = json!(crate::cpu::spent().as_millis() as u64);
            answer
        }),
        ["open", "home"] => open(Place::home(), view, cx).await,
        ["open", "project", id] => open(Place::project(*id), view, cx).await,
        ["open", "thread", id] => open(Place::thread(*id), view, cx).await,
        ["open", "settings", section] => open(Place::settings(*section), view, cx).await,
        ["go", address] => {
            let workspace = cx.update(|cx| view.read(cx).navigator().asked().workspace.clone());
            match Place::parse_on(&workspace, address) {
                Some(place) => {
                    view.update(cx, |view, cx| view.go(place, cx));
                    Ok(json!({}))
                }
                None => Err(format!("{address} is no address of the window's")),
            }
        }
        ["watch", ..] => {
            let label = line.trim().trim_start_matches("watch ").to_owned();
            if let Ok(mut watched) = WATCHED.lock() {
                watched.insert(label.clone(), false);
            }
            let _ = window.update(cx, |_, window, _| watch(label, window));
            Ok(json!({}))
        }
        ["timed", ..] => {
            let label = line.trim().trim_start_matches("timed ").to_owned();
            let _ = window.update(cx, |_, window, _| timed::start(label, window));
            Ok(json!({}))
        }
        ["took"] => Ok(timed::took()),
        ["say", count, every] => match (count.parse(), every.parse()) {
            (Ok(count), Ok(every)) => said::say(count, every, view, cx).await,
            _ => Err("how many words, and how many ms apart".to_owned()),
        },
        ["felt", ..] => felt::answer(line.trim().trim_start_matches("felt "), window, cx).await,
        ["presses"] => Ok(json!({
            "presses": crate::slow_frames::presses()
                .into_iter()
                .map(|(event, press, ms)| json!({ "event": event, "press": press, "ms": ms }))
                .collect::<Vec<_>>(),
        })),
        ["watched", ..] => {
            let label = line.trim().trim_start_matches("watched ");
            let seen = WATCHED.lock().ok();
            let seen = seen.and_then(|watched| watched.get(label).copied());
            Ok(json!({ "seen": seen }))
        }
        ["memory"] => {
            let said = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
            let kb = (said.lines().find_map(|line| line.strip_prefix("VmRSS:")))
                .and_then(|held| held.trim().trim_end_matches(" kB").parse::<f64>().ok());
            Ok(json!({ "mb": kb.map(|kb| (kb / 102.4).round() / 10.0) }))
        }
        ["finder"] => {
            view.update(cx, |window, cx| window.toggle_finder(cx));
            Ok(cx.update(|cx| state(view, cx)))
        }
        ["folder"] => {
            let host = cx.update(|cx| {
                view.update(cx, |view, cx| view.keep_host(cx));
                althar_window::views::host(cx)
            });
            let picked = host.pick_folder(althar_window::host::PickFor::Project);
            Ok(json!({ "granted": picked.await }))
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
        ["back"] => back::standing(view, cx),
        ["back", "to", px] => match px.parse() {
            Ok(px) => back::to(px, view, window, cx),
            Err(_) => Err(format!("a place in px, not {px}")),
        },
        ["back", "sweep", step] => match step.parse() {
            Ok(step) if step > 0. => back::sweep(step, view, window, cx).await,
            _ => Err(format!("a sweep goes a number of px a frame, not {step}")),
        },
        ["conversation"] => conversation(view, cx),
        ["conversation", "end"] => scroll(view, None, cx),
        ["conversation", "by", by] => match by.parse::<f32>() {
            Ok(by) => scroll(view, Some(by), cx),
            Err(_) => Err(format!("a distance in px, not {by}")),
        },
        ["conversation", at] => match at.parse::<f32>() {
            Ok(at) => cx.update(|cx| match view.read(cx).shown_list(cx) {
                Some(list) => {
                    scroll_to(&list, px(at));
                    view.update(cx, |_, cx| cx.notify());
                    cx.refresh_windows();
                    Ok(json!({}))
                }
                None => Err("no conversation on show".to_owned()),
            }),
            Err(_) => Err(format!("a place in px, not {at}")),
        },
        ["still"] => still(view, window, WAIT, cx).await,
        ["still", ms] => match ms.parse() {
            Ok(ms) => still(view, window, Duration::from_millis(ms), cx).await,
            Err(_) => Err(format!("still waits a number of ms, not {ms}")),
        },
        // What the window kept from its last frames that a whole one draws otherwise, once it has had the time to hear what
        // was just done elsewhere: no frame says it has, as one it should have drawn and didn't is what is looked for.
        ["stale"] => {
            cx.background_executor().timer(HEARD).await;
            cx.update(|cx| {
                window.update(cx, |_, window, cx| {
                    let stale = althar_window::views::settling::stale(window, cx);
                    json!({ "stale": stale })
                })
            })
            .map_err(|_| "the window has closed".to_owned())
        }
        ["state"] => Ok(cx.update(|cx| state(view, cx))),
        ["menu", "report"] => {
            cx.update(|cx| cx.dispatch_action(&crate::menus::Report));
            Ok(json!({}))
        }
        ["question"] => asks(window, cx),
        ["question", "answered"] => {
            let answered = *ANSWERED.lock().unwrap_or_else(|poison| poison.into_inner());
            Ok(json!({ "answered": answered }))
        }
        ["features"] => Ok(cx.update(|cx| {
            let host = view.read(cx).host();
            json!({ "accounts": host.accounts(), "changes": host.changes_features() })
        })),
        ["shown"] => {
            Ok(json!({ "shown": SHOWN.lock().map(|shown| shown.clone()).unwrap_or_default() }))
        }
        ["close", phase @ ("closing" | "destroyed")] => {
            let destroyed = *phase == "destroyed";
            cx.update(|cx| close_reopened(window, shell.clone(), destroyed, cx));
            Ok(json!({}))
        }
        ["blur"] => cx
            .update(|cx| window.update(cx, |_, window, cx| window.blur(cx)))
            .map(|()| json!({}))
            .map_err(|_| "the window has closed".to_owned()),
        ["appearance", scheme] => match *scheme {
            "light" | "dark" => {
                let appearance = if *scheme == "dark" {
                    Appearance::Dark
                } else {
                    Appearance::Light
                };
                cx.update(|cx| Theme::set(appearance, cx));
                Ok(json!({ "appearance": scheme }))
            }
            _ => Err(format!("appearance is light or dark, not {scheme}")),
        },
        ["motion", motion] => match *motion {
            "reduce" | "full" => {
                cx.update(|cx| {
                    cx.set_reduce_motion(*motion == "reduce");
                    cx.refresh_windows();
                });
                Ok(json!({ "motion": motion }))
            }
            _ => Err(format!("motion is reduce or full, not {motion}")),
        },
        // As the View menu's items, a step at a time.
        ["zoom", step] => {
            let does: Option<Box<dyn gpui_kit::Action>> = match *step {
                "in" => Some(Box::new(crate::menus::ZoomIn)),
                "out" => Some(Box::new(crate::menus::ZoomOut)),
                "reset" => Some(Box::new(crate::menus::ResetZoom)),
                _ => None,
            };
            match does {
                Some(does) => {
                    cx.update(|cx| cx.dispatch_action(does.as_ref()));
                    Ok(json!({ "zoom": step }))
                }
                None => Err(format!("zoom is in, out or reset, not {step}")),
            }
        }
        ["kept", key] => Ok(json!({ "kept": cx.update(|cx| view.read(cx).saved().get(key)) })),
        ["keep", key, ..] => {
            let value = line.splitn(3, ' ').nth(2).unwrap_or("");
            cx.update(|cx| view.read(cx).saved().set(key, value));
            Ok(json!({}))
        }
        ["page", "open", url] => page_open(view, url, cx).await,
        ["page", "link", url] => page_link(view, url, cx).await,
        ["page", "state"] => Ok(cx.update(page_state)),
        ["page", "eval", ..] => page_eval(line.splitn(3, ' ').nth(2).unwrap_or(""), cx).await,
        ["served", ..] => served::answer(line, cx).await,
        ["inside", what, ..] => {
            let rest = line.splitn(3, ' ').nth(2).unwrap_or("");
            crate::page_hooks::answer(what, rest, view, window, cx).await
        }
        ["page", "accessible"] => page_accessible(cx).await,
        ["page", "close"] => page_close(view, cx),
        ["web", "canvas"] => web_canvas(cx).await,
        ["web", "where"] => Ok(json!({ "bounds": cx.update(|cx| canvas_laid_out(cx)) })),
        ["web", "eval", ..] => {
            let script = line.splitn(3, ' ').nth(2).unwrap_or("");
            web_eval(script, cx)
                .await
                .map(|value| json!({ "value": value }))
        }
        ["web", "reload", ..] => web_reload(line.splitn(3, ' ').nth(2).unwrap_or(""), cx).await,
        ["canvas", "open", id] => canvas_open(view, id, None, cx).await,
        ["canvas", "open", id, version] => canvas_open(view, id, version.parse().ok(), cx).await,
        ["canvas", "room", id] => canvas_room(view, id, cx).await,
        ["idle"] => idle(view, window, 5000, cx).await,
        ["idle", ms] => match ms.parse() {
            Ok(ms) => idle(view, window, ms, cx).await,
            Err(_) => Err(format!("a time in ms, not {ms}")),
        },
        ["running"] => running(view, cx),
        ["picture"] => Ok(picture(window, None, cx).await),
        ["picture", path] => Ok(picture(window, Some(path), cx).await),
        ["minimise"] => cx
            .update(|cx| window.update(cx, |_, window, _| window.minimize_window()))
            .map(|()| json!({}))
            .map_err(|why| why.to_string()),
        ["activate"] => cx
            .update(|cx| window.update(cx, |_, window, _| window.activate_window()))
            .map(|()| json!({}))
            .map_err(|why| why.to_string()),
        ["dictate"] => dictate(500, cx).await,
        ["dictate", ms] => match ms.parse() {
            Ok(ms) => dictate(ms, cx).await,
            Err(_) => Err(format!("a time in ms, not {ms}")),
        },
        ["computer", task, thread, ..] => {
            let call = line.splitn(4, ' ').nth(3).unwrap_or("");
            computer_call(task, thread, call, cx).await
        }
        ["agent", owner, ..] => agent(owner, line.splitn(3, ' ').nth(2).unwrap_or(""), cx).await,
        _ => return on_window(line.trim(), window, session, cx),
    };
    said(answer)
}

/// Closes the window with a click on Althar's icon on the Dock arriving meanwhile, heard as the system's is, a turn after
/// it is said: before the window goes, or once it has gone and the shell hasn't heard so.
fn close_reopened(window: AnyWindowHandle, shell: Rc<Shell>, destroyed: bool, cx: &mut App) {
    let reopen = move |cx: &mut App| {
        let shell = shell.clone();
        cx.spawn(async move |cx: &mut AsyncApp| cx.update(|cx| shell.reopened(cx)))
            .detach();
    };
    if destroyed {
        let closing = std::cell::RefCell::new(Some(reopen));
        cx.on_window_closed(move |cx, _| {
            if let Some(reopen) = closing.borrow_mut().take() {
                reopen(cx);
            }
        })
        .detach();
    } else {
        reopen(cx);
    }
    let _ = window.update(cx, |_, window, _| window.remove_window());
}

/// The window's picture as a report goes with it (picture.rs): its size, the colours in it, and none where the system gives
/// none; written to `path` as the pixels' bytes, red first.
async fn picture(window: AnyWindowHandle, path: Option<&str>, cx: &mut AsyncApp) -> Value {
    let Some(taken) = crate::picture::of(window, cx).await else {
        return json!({ "picture": null });
    };
    if let Some(path) = path {
        let _ = std::fs::write(path, taken.as_raw());
    }
    let colours: std::collections::HashSet<[u8; 4]> = taken.pixels().map(|pixel| pixel.0).collect();
    json!({ "picture": { "width": taken.width(), "height": taken.height(), "colours": colours.len() } })
}

/// A command's answer as its line: its fields, and whether it could.
fn said(answer: Result<Value, String>) -> String {
    match answer {
        Ok(Value::Object(mut fields)) => {
            fields.insert("ok".into(), Value::Bool(true));
            Value::Object(fields).to_string()
        }
        Ok(_) => json!({ "ok": true }).to_string(),
        Err(error) => json!({ "ok": false, "error": error }).to_string(),
    }
}

/// The folders `choose folder` names: a JSON list of paths, or one path, the rest of the line.
fn chosen(rest: &str) -> Result<Vec<PathBuf>, String> {
    let rest = rest.trim();
    if rest.is_empty() {
        return Err("choose folder names a path, or a JSON list of them".into());
    }
    if rest.starts_with('[') {
        let folders: Vec<PathBuf> = serde_json::from_str(rest)
            .map_err(|error| format!("choose folder's list isn't JSON: {error}"))?;
        if folders.is_empty() {
            return Err("choose folder names at least one path".into());
        }
        return Ok(folders);
    }
    Ok(vec![PathBuf::from(rest)])
}

/// The parts a spec watches for, by their labels, and whether each has shown since (`watch`).
static WATCHED: Mutex<BTreeMap<String, bool>> = Mutex::new(BTreeMap::new());

/// Looks for a part by its label in every frame the window draws from now on, however short it shows.
fn watch(label: String, window: &mut Window) {
    althar_kit::observe::on_endless_frame(window, move |window, _| {
        let shows = (window.elements().iter())
            .any(|part| part.visible() && part.label().is_some_and(|said| *said == *label));
        if shows && let Ok(mut watched) = WATCHED.lock() {
            watched.insert(label.clone(), true);
        }
        if !shows {
            watch(label, window);
        }
    });
}

/// The contrast theme of six colours: the window, words, a link, what is disabled, what is chosen, and words on that.
fn contrast_of(colours: &[&str]) -> Result<althar_shell::windows::contrast::ContrastTheme, String> {
    let read: Vec<_> = (colours.iter())
        .filter_map(|hex| althar_shell::windows::desktop::parse_hex_accent(hex))
        .collect();
    let [window, text, link, gray, highlight, highlight_text] = read[..] else {
        return Err("contrast takes six colours".to_owned());
    };
    Ok(althar_shell::windows::contrast::ContrastTheme {
        window,
        text,
        link,
        gray,
        highlight,
        highlight_text,
    })
}

/// Files on disk as the person hands them to the window: picked, held over it and let go, or copied. Words too, held over
/// it and let go.
fn files(line: &str, window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<Value, String> {
    let mut words = line.splitn(3, ' ');
    let verb = words.next().unwrap_or_default();
    let text = words.next() == Some("text");
    let rest = words.next().unwrap_or_default();
    let (at, listed) = match verb {
        "drag" | "drop" => {
            let mut parts = rest.splitn(3, ' ');
            let mut number = || parts.next().and_then(|word| word.parse::<f32>().ok());
            let (Some(x), Some(y)) = (number(), number()) else {
                return Err(format!("{verb} files takes a point of the window"));
            };
            (gpui_kit::point(px(x), px(y)), parts.next().unwrap_or(""))
        }
        _ => (Default::default(), rest),
    };
    let event = if verb == "drop" {
        FileDropEvent::Submit { position: at }
    } else if text {
        let words: String = serde_json::from_str(listed).map_err(|error| error.to_string())?;
        FileDropEvent::TextEntered {
            position: at,
            text: ExternalText(words.into()),
        }
    } else {
        let paths = chosen(listed)?;
        if verb == "pick" {
            cx.update(|cx| cx.set_global(FilesPicked(paths)));
            return Ok(json!({}));
        }
        let paths = ExternalPaths(paths.into());
        if verb == "copy" {
            let entries = vec![ClipboardEntry::ExternalPaths(paths)];
            cx.update(|cx| cx.write_to_clipboard(ClipboardItem { entries }));
            return Ok(json!({}));
        }
        FileDropEvent::Entered {
            position: at,
            paths,
        }
    };
    cx.update(|cx| {
        window.update(cx, |_, window, cx| {
            window.dispatch_event(PlatformInput::FileDrop(event), cx);
        })
    })
    .map(|()| json!({}))
    .map_err(|_| "the window has closed".to_owned())
}

/// A PNG on the clipboard as a picture alone, as a screenshot's shortcut puts one there: `copy picture "<path>"`.
fn copy_picture(line: &str, cx: &mut AsyncApp) -> Result<Value, String> {
    let path = line.trim_start_matches("copy picture").trim();
    let path = serde_json::from_str::<String>(path).map_err(|why| why.to_string())?;
    let bytes = std::fs::read(path).map_err(|why| why.to_string())?;
    let picture = gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, bytes);
    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&picture)));
    Ok(json!({}))
}

/// What a frame drawn now shows: each observed part and each line of text, as the specs' driver finds them.
/// The lines of a frame drawn now, the frame's record left for the caller to read and then let go of.
fn lines_drawn(window: &mut Window, cx: &mut App) -> Vec<PaintedText> {
    // Drawn once before its lines are kept: what a change has it draw again before showing it (`refresh_before_shown`,
    // as a thread does with what it has just measured) would otherwise be kept twice, the abandoned draw's and its own.
    window.render_frame(cx);
    // Lines a cached view replays aren't painted again: `render_frame` refreshes the window first.
    window.keep_painted_text(true);
    observe::record(true);
    observe::begin_frame(window);
    window.render_frame(cx);
    observe::painted_text(window)
}

fn tree(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<Value, String> {
    cx.update(|cx| {
        window.update(cx, |_, window, cx| {
            althar_window::views::settling::before_read(window, cx);
            let lines = lines_drawn(window, cx);
            let nodes = observe::nodes(window);
            let marks = marks(&observe::dom(window));
            // What is under a modal dialog is hidden from assistive technology, as a page's is.
            let modal = observe::modal_layer(&nodes);
            let viewport = window.viewport_size();
            // Read before the frame is forgotten, and a line's runs with it.
            let texts: Vec<Value> = (lines.iter().enumerate())
                .map(|(at, line)| {
                    let mut said = text(line, Bounds::new(Default::default(), viewport));
                    said["at"] = at.into();
                    said
                })
                .collect();
            observe::begin_frame(window);
            observe::record(false);
            window.keep_painted_text(false);
            let mut facts = window_facts(window, cx);
            facts["elements"] = window
                .elements()
                .iter()
                .map(|part| {
                    let node = nodes.iter().find(|node| node.path == part.path());
                    let mut said = element(part, node);
                    if let Some(picture) = drawn_picture(&said, cx) {
                        said["picture"] = picture;
                    }
                    // What holds a live region stays, as Radix leaves it (its `hideOthers`).
                    let holds_live = |held: &observe::Node| {
                        (nodes.iter()).any(|one| {
                            one.node.live().is_some() && one.path.starts_with(&held.path)
                        })
                    };
                    if node
                        .zip(modal)
                        .is_some_and(|(node, modal)| node.layer < modal && !holds_live(node))
                    {
                        said["under"] = true.into();
                    }
                    said
                })
                .collect();
            facts["texts"] = texts.into();
            facts["marks"] = marks.into();
            facts
        })
    })
    .map_err(|_| "the window has closed".to_owned())
}

/// The elements the kit marks (`data-review`) and its pictures, as the page's of the same name: those with no role are
/// found by nothing else.
fn marks(dom: &[observe::Dom]) -> Vec<Value> {
    dom.iter()
        .filter_map(|one| {
            let attrs: serde_json::Map<String, Value> = (one.attrs.iter())
                .filter(|(name, _)| name.starts_with("data-") || name.as_ref() == "src")
                .map(|(name, value)| (name.to_string(), Value::from(value.to_string())))
                .collect();
            (!attrs.is_empty()).then(|| {
                json!({
                    "tag": one.tag.to_string(),
                    "attrs": attrs,
                    "bounds": bounds(one.bounds),
                    "visible": one.visible,
                    "from": one.lines.start,
                })
            })
        })
        .collect()
}

/// The window's inner size in logical pixels, its scale, its theme and whether motion is reduced.
fn window_facts(window: &Window, cx: &App) -> Value {
    let size = window.viewport_size();
    json!({
        "width": f32::from(size.width),
        "height": f32::from(size.height),
        "scale": window.scale_factor(),
        "fullScreen": window.is_fullscreen(),
        "active": window.is_window_active(),
        "appearance": cx.theme().appearance.name(),
        "reducedMotion": cx.reduce_motion(),
        "visibility": format!("{:?}", window.visibility()).to_lowercase(),
    })
}

/// The picture a part draws by its address, once it is read: where from, and how wide it is in itself.
fn drawn_picture(part: &Value, cx: &App) -> Option<Value> {
    let address = part["attrs"]["src"].as_str()?;
    if !address.starts_with("althar-picture://") {
        return None;
    }
    let read = althar_kit::foundations::picture::read(address, cx)?;
    Some(json!({ "address": address, "width": i32::from(read.size(0).width) }))
}

/// An observed part, as the driver reads it: with what the kit says of the same part, where it is one of the kit's
/// (`observe::nodes`), its web element's attributes and its heading's level.
fn element(element: &ElementSnapshot, node: Option<&observe::Node>) -> Value {
    let mut said = json!({
        "path": element.path().iter().map(ToString::to_string).collect::<Vec<_>>(),
        "role": element.role().map(role_name),
        "label": element.label(),
        "value": element.value(),
        "description": element.description(),
        "placeholder": element.placeholder(),
        "bounds": bounds(element.bounds()),
        // Playwright's `toBeVisible` counts a part with an opacity of 0, as a tab's × before it is pointed at.
        "visible": element.visible() || element.transparent(),
    });
    for (name, state) in [
        ("checked", element.checked()),
        ("selected", element.selected()),
        ("expanded", element.expanded()),
        ("disabled", element.disabled()),
        // A part that says it takes focus without a binding the window tracks reads as unknown.
        ("focused", element.try_focused().ok().flatten()),
    ] {
        if let Some(state) = state {
            said[name] = state.into();
        }
    }
    if let Some(number) = element.numeric_value() {
        said["number"] = number.into();
    }
    if let Some(node) = node {
        // The lines painted before it are of what is under it; and what it is seen through.
        said["from"] = node.lines.start.into();
        said["to"] = node.lines.end.into();
        said["clip"] = bounds(node.clip);
        if let Some(level) = node.node.level() {
            said["level"] = level.into();
        }
        if node.node.is_read_only() {
            said["readOnly"] = true.into();
        }
        // A part whose focus is another's says where that is, there or not.
        if node.focused || node.said.as_ref().is_some_and(|said| said.focus.is_some()) {
            said["focused"] = node.focused.into();
        }
        if let Some(kit) = &node.said {
            said["attrs"] = kit
                .attrs
                .iter()
                .map(|(name, value)| (name.to_string(), Value::from(value.to_string())))
                .collect::<serde_json::Map<_, _>>()
                .into();
        }
    }
    said
}

/// A role as the driver names it: AccessKit's, in lower case without separators (`checkbox`, `textinput`), as
/// gpui-kit's own `find role:` takes it.
fn role_name(role: gpui_kit::Role) -> String {
    format!("{role:?}")
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// A line of text as it was painted: its words, its box where it was drawn, what it is seen through, and whether any of it
/// shows.
fn text(line: &PaintedText, viewport: Bounds<Pixels>) -> Value {
    let drawn = line.paint_scale.map_bounds(line.bounds);
    let parts = |parts: Vec<PaintedText>| -> Vec<Value> {
        (parts.iter())
            .map(|part| {
                let drawn = part.paint_scale.map_bounds(part.bounds);
                json!({ "text": part.text.as_ref(), "bounds": bounds(drawn) })
            })
            .collect()
    };
    json!({
        "runs": parts(observe::runs_of(line)),
        "spans": parts(observe::spans_of(line)),
        "text": line.text.as_ref(),
        "whole": observe::whole_of(line),
        "bounds": bounds(drawn),
        "clip": bounds(line.content_mask),
        "visible": line.opacity > 0. && shows(drawn, line.content_mask, viewport),
    })
}

/// Whether any of `drawn` shows inside the clip it was painted in and the window.
fn shows(drawn: Bounds<Pixels>, clip: Bounds<Pixels>, viewport: Bounds<Pixels>) -> bool {
    let clipped = drawn.intersect(&clip).intersect(&viewport);
    clipped.size.width > px(0.) && clipped.size.height > px(0.)
}

fn bounds(bounds: Bounds<Pixels>) -> Value {
    json!({
        "x": f32::from(bounds.origin.x),
        "y": f32::from(bounds.origin.y),
        "width": f32::from(bounds.size.width),
        "height": f32::from(bounds.size.height),
    })
}

/// On a Mac, the app comes to the front as it does for a person who opens it: what is started by another program may be
/// left behind it, and only the window in front hears its focus move. The tree says whether it did (`active`).
async fn comes_forward(window: AnyWindowHandle, cx: &mut AsyncApp) {
    if !cfg!(target_os = "macos") || crate::quiet::on() {
        return;
    }
    for _ in 0..20 {
        let active = cx.update(|cx| {
            window.update(cx, |_, window, cx| {
                let active = window.is_window_active();
                if !active {
                    cx.activate(true);
                    window.activate_window();
                }
                active
            })
        });
        if active.unwrap_or(true) {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
    }
}

/// Answered once the first screen shows as itself, connected, and a frame has drawn it.
async fn ready(
    view: &Entity<WindowView>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    wait(LONG_WAIT, cx, |cx| {
        let view = view.read(cx);
        shows_itself(view, cx) || stopped(view)
    })
    .await
    .map_err(|_| "the first screen didn't show".to_owned())?;
    comes_forward(window, cx).await;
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
            // It may come up before its conversation is read, as the window opens on it.
            Screen::Board(board) => board.read(cx).opens(cx),
            Screen::Thread(thread) => thread.read(cx).ready(),
            Screen::Settings(settings) => settings.read(cx).ready(),
            Screen::New(new) => new.read(cx).ready(),
            Screen::Page(_) | Screen::News(_) => true,
        })
}

/// Whether the window shows why its workspace can't open, which is then its first screen.
fn stopped(view: &WindowView) -> bool {
    let workspace = &view.navigator().asked().workspace;
    matches!(
        view.workspaces().standing(workspace),
        Some(Standing::Stopped(_) | Standing::Failed { .. })
    )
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
        let (one, whole) = (thread.clone(), view.clone());
        next_frame(window, cx, move |cx| {
            // As a wheel's step says.
            whole.read(cx).used(cx);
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

/// How far down the conversation on show is scrolled, a task's or a project's, in px.
fn conversation(view: &Entity<WindowView>, cx: &mut AsyncApp) -> Result<Value, String> {
    let list = cx
        .update(|cx| view.read(cx).shown_list(cx))
        .ok_or("no conversation on show")?;
    Ok(json!({ "scrolled": f32::from(-list.scroll_px_offset_for_scrollbar().y) }))
}

/// How far down a task's conversation is scrolled, in px.
fn scrolled(thread: &Entity<TaskScreen>, cx: &App) -> f32 {
    f32::from(-thread.read(cx).list().scroll_px_offset_for_scrollbar().y)
}

thread_local! {
    /// The pane `page open` opened, while it shows.
    static PAGE: std::cell::RefCell<Option<Entity<althar_web_view::PagePane>>> = const { std::cell::RefCell::new(None) };
}

/// `page open <url>`: opens a page beside the conversation on show, as the person opens one (a link, an address
/// typed), on its owner's page, fetching CEF the first time; answered once its first frame is drawn, or fails after
/// five minutes (a first download).
async fn page_open(
    view: &Entity<WindowView>,
    url: &str,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let thread = cx
        .update(|cx| view.read(cx).shown_thread())
        .ok_or("no conversation on show")?;
    let owner = cx.update(|cx| {
        let thread = thread.read(cx);
        thread.task().unwrap_or(thread.thread_id()).to_owned()
    });
    let pane = cx
        .update(|cx| crate::pages::open_beside(&thread, url.to_owned(), &owner, cx))
        .ok_or_else(|| format!("{owner} is neither a task nor a project: no page opens for it"))?;
    page_drawn(pane, cx).await
}

/// `page link <url>`: a link pressed in the conversation on show, going where the person keeps links: the page beside
/// it as `page open` answers it, or `outside` where it went to their browser.
async fn page_link(
    view: &Entity<WindowView>,
    url: &str,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    use althar_window::features::browser::{host, opener};
    let thread = cx
        .update(|cx| view.read(cx).shown_thread())
        .ok_or("no conversation on show")?;
    let beside = cx.update(|cx| {
        let owner = {
            let thread = thread.read(cx);
            thread.task().unwrap_or(thread.thread_id()).to_owned()
        };
        let links = host::links(Some(&owner), cx);
        host::open_link(Some(&owner), url, None, Box::new(|_, _| {}), cx);
        opener::link_opens_beside(links, url)
    });
    if !beside {
        return Ok(json!({ "outside": url }));
    }
    let pane = cx
        .update(|cx| crate::pages::pane_of(&thread, cx))
        .ok_or("no page opened beside the conversation")?;
    page_drawn(pane, cx).await
}

/// Answered once the pane's page has drawn, or says why it can't.
async fn page_drawn(
    pane: Entity<althar_web_view::PagePane>,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    PAGE.with(|shown| *shown.borrow_mut() = Some(pane.clone()));
    let by = cx.background_executor().now() + Duration::from_secs(300);
    loop {
        let (frames, line) = cx.update(|cx| {
            let pane = pane.read(cx);
            (
                pane.page().map_or(0, |page| page.read(cx).frames()),
                pane.state().and_then(|state| state.line),
            )
        });
        if frames > 0 || line.is_some() {
            return Ok(cx.update(page_state));
        }
        if cx.background_executor().now() >= by {
            return Err("the page didn't draw".into());
        }
        cx.background_executor().timer(LOOK).await;
    }
}

/// `canvas open <id> [version]`: opens one of the project's canvases beside the conversation on show, and is answered
/// once what is on it is there to be looked at, or with why it isn't.
async fn canvas_open(
    view: &Entity<WindowView>,
    id: &str,
    version: Option<u32>,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let thread = cx
        .update(|cx| view.read(cx).shown_thread())
        .ok_or("no conversation on show")?;
    let open = OpenCanvas {
        canvas_id: id.to_owned(),
        version,
        follow: false,
    };
    let canvas = cx.update(|cx| thread.update(cx, |thread, cx| thread.open_canvas(open, cx)));
    drawn(&canvas, cx).await
}

/// Answered once what is on a canvas is there to be looked at, or with why it isn't.
async fn drawn(canvas: &Entity<CanvasScreen>, cx: &mut AsyncApp) -> Result<Value, String> {
    let by = cx.background_executor().now() + Duration::from_secs(60);
    loop {
        let (drawn, failed, said) = cx.update(|cx| {
            let canvas = canvas.read(cx);
            let model = canvas.model();
            let version = model.version();
            let said = json!({ "canvas": {
                "version": version.as_ref().map(|version| version.number.get()),
                "title": version.map(|version| version.title),
                "latest": model.latest(),
                "newer": model.newer(),
            } });
            (canvas.is_drawn(), model.failed(), said)
        });
        if drawn {
            return Ok(said);
        }
        if let Some(why) = failed {
            return Err(why);
        }
        if cx.background_executor().now() >= by {
            return Err("the canvas didn't draw".into());
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
}

/// A canvas as its artifact's own room draws it: the head's row, and what is on it.
struct InRoom(Entity<CanvasScreen>);

impl Render for InRoom {
    fn render(&mut self, window: &mut Window, cx: &mut Context<InRoom>) -> impl IntoElement {
        let room = self.0.update(cx, |canvas, cx| canvas.room(window, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex().justify_end().p_2().child(room.actions))
            .child(div().flex_1().min_h_0().child(room.panel))
    }
}

/// `canvas room <id>`: a canvas beside the conversation on show, drawn as in its artifact's room, answered once it is
/// drawn.
async fn canvas_room(
    view: &Entity<WindowView>,
    id: &str,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let shown = cx.update(|cx| {
        let live = view.read(cx).live().cloned().ok_or("not connected")?;
        let thread = view.read(cx).shown_thread().ok_or("no conversation")?;
        let open = OpenCanvas {
            canvas_id: id.to_owned(),
            version: None,
            follow: true,
        };
        let canvas = cx
            .new(|cx| CanvasScreen::new(live, open, None, |_, _| {}, cx).in_room(None, |_, _| {}));
        let room = cx.new(|_| InRoom(canvas.clone()));
        thread.update(cx, |thread, cx| thread.set_beside(Some(room.into()), cx));
        Ok::<_, String>(canvas)
    })?;
    drawn(&shown, cx).await
}

/// `idle [ms]`: what the window does while nothing is asked of it: how many frames it drew in `ms`, how many it showed
/// (more, where the scene alone moves something), and the CPU this process took for them, in ms; and what was read
/// meanwhile, each read by its name and how often, as what draws a still window is what it hears.
async fn idle(
    view: &Entity<WindowView>,
    window: AnyWindowHandle,
    ms: u64,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let landed: Rc<RefCell<BTreeMap<String, u32>>> = Rc::default();
    let reads = cx.update(|cx| {
        let live = view.read(cx).live().cloned()?;
        Some(live.read(cx).workspace().reads().clone())
    });
    let hearing = reads.as_ref().map(|reads| {
        let landed = landed.clone();
        reads.listen(move |event| {
            if let ReadEvent::Landed(key) = event {
                let mut landed = landed.borrow_mut();
                *landed.entry(key.name.to_string()).or_default() += 1;
            }
        })
    });
    let drawn = || althar_window::views::DRAWN.load(std::sync::atomic::Ordering::Relaxed);
    let shown = |cx: &mut AsyncApp| {
        cx.update(|cx| {
            (window.update(cx, |_, window, _| window.frames_presented()))
                .map_err(|why| why.to_string())
        })
    };
    let (before, spent) = (drawn(), crate::cpu::spent());
    let presented = shown(cx)?;
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
    let took = crate::cpu::spent().saturating_sub(spent);
    if let Some((reads, id)) = reads.zip(hearing) {
        reads.unlisten(id);
    }
    Ok(json!({
        "reads": *landed.borrow(),
        // Since the last was asked, as what it stands on opened too.
        "asDrawn": althar_window::model::as_drawn::take(),
        "drawn": drawn() - before,
        "shown": shown(cx)? - presented,
        "cpuMs": took.as_secs_f64() * 1000.,
        "ms": ms,
    }))
}

/// What moves for as long as work runs: a task's steps with one under way, its glyph and its project's mark, what listens
/// and what loads, and an agent thinking.
struct Running;

impl Render for Running {
    fn render(&mut self, _: &mut Window, _: &mut Context<Running>) -> impl IntoElement {
        let steps = track_of(&["Plan", "Build", "Review"], 1, 1, false);
        div()
            .size_full()
            .p_8()
            .flex()
            .flex_col()
            .gap_4()
            .child(StepTrack::new("driver-running", steps))
            .child(TaskGlyph::new("driver-glyph", TaskStatus::Running))
            .child(ProjectMark::new("driver", ProjectInk::Teal).running(true))
            .child(LiveDot::new("driver-dot").ping(true))
            .child(Spinner::new("driver-spinner"))
            .child(Skeleton::new("driver-skeleton"))
            .child(thinking("driver-thinking", None, None, false))
    }
}

/// `running`: what moves for as long as work runs, beside the conversation on show.
fn running(view: &Entity<WindowView>, cx: &mut AsyncApp) -> Result<Value, String> {
    cx.update(|cx| {
        let thread = view.read(cx).shown_thread().ok_or("no conversation")?;
        let shown = cx.new(|_| Running);
        thread.update(cx, |thread, cx| thread.set_beside(Some(shown.into()), cx));
        Ok(json!({}))
    })
}

/// `dictate [ms]`: dictation from the microphone to its words, through the port the window has it by.
async fn dictate(ms: u64, cx: &mut AsyncApp) -> Result<Value, String> {
    let dictation = cx
        .update(|cx| althar_window::shared::dictation::dictation(cx))
        .ok_or("no dictation")?;
    if !dictation.allow().await {
        return Err("the system doesn't let Althar use the microphone".into());
    }
    let (tell, frames) = async_channel::unbounded();
    let recording = (dictation.record(None, tell).await).map_err(|why| format!("{why:?}"))?;
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
    let samples = recording.stop();
    let mut heard = Vec::new();
    while let Ok(frame) = frames.try_recv() {
        heard.push(frame);
    }
    let loudest = heard.iter().fold(0f32, |most, frame| most.max(frame.rms));
    let seconds = samples.len() as f64 / f64::from(althar_client::dictation::RATE);
    let words = dictation.transcribe(samples).await?;
    let microphones: Vec<String> = (dictation.microphones().await.into_iter())
        .map(|one| one.label)
        .collect();
    Ok(json!({
        "moments": heard.len(), "loudest": loudest, "seconds": seconds, "words": words, "microphones": microphones,
    }))
}

/// `computer <task> <thread> <call>`: a call of a task's lead, through the app's own sessions.
async fn computer_call(
    task: &str,
    thread: &str,
    call: &str,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let call: Value = serde_json::from_str(call).map_err(|why| why.to_string())?;
    let owner = json!({
        "taskId": task, "sessionId": "driver", "threadId": thread, "turnId": "driver", "title": "The driver's task",
    });
    let done = crate::computer::asked_by_a_test(owner, call);
    let late = cx.background_executor().timer(Duration::from_secs(1));
    futures_lite::future::or(
        async {
            match done.recv().await {
                Ok(Ok(said)) => Ok(json!({ "text": said.text, "picture": said.picture.is_some() })),
                Ok(Err(why)) => Err(why),
                Err(_) => Err("computer use isn't set up".into()),
            }
        },
        async {
            late.await;
            Ok(json!({ "waiting": true }))
        },
    )
    .await
}

/// `page accessible`: what the page says it holds for assistive technology, each part with its role and name, from now
/// on drawn over it as nodes of the window's (so `find` finds them).
async fn page_accessible(cx: &mut AsyncApp) -> Result<Value, String> {
    use althar_web::accessible::Part;
    fn outline(part: &Part, deep: usize, into: &mut Vec<Value>) {
        into.push(json!({
            "deep": deep, "role": part.role, "name": part.name, "value": part.value, "focused": part.focused,
            "x": part.place.x, "y": part.place.y, "width": part.place.width, "height": part.place.height,
        }));
        for child in &part.children {
            outline(child, deep + 1, into);
        }
    }
    let page = cx
        .update(|cx| {
            PAGE.with(|shown| shown.borrow().clone())?
                .read(cx)
                .page()
                .cloned()
        })
        .ok_or("no page open")?;
    let by = cx.background_executor().now() + Duration::from_secs(10);
    loop {
        if let Some(said) = cx.update(|cx| page.update(cx, |page, cx| page.accessible(cx))) {
            let mut parts = Vec::new();
            outline(&said, 0, &mut parts);
            return Ok(json!({ "parts": parts }));
        }
        if cx.background_executor().now() >= by {
            return Err("the page said nothing of itself".into());
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
}

/// `page state`: how the page beside the conversation stands, as its bar shows it.
fn page_state(cx: &mut App) -> Value {
    let Some(pane) = PAGE.with(|shown| shown.borrow().clone()) else {
        return json!({ "page": null });
    };
    let running = cx.global::<crate::pages::Pages>().web.running();
    let pane = pane.read(cx);
    let Some(state) = pane.state() else {
        return json!({ "page": null, "helper": running });
    };
    let (shown, full) = althar_web_view::bar_address(Some(&state));
    json!({
        "page": {
            "url": full,
            "shown": shown,
            "title": state.title,
            "loading": state.loading,
            "back": state.back,
            "forward": state.forward,
            "viewport": state.viewport.as_str(),
            "line": state.line.as_ref().map(|line| althar_web_view::line_words(line).1),
            "working": state.working,
            "frames": pane.page().map_or(0, |page| page.read(cx).frames()),
        },
        "helper": running,
    })
}

/// `page eval <script>`: runs a script in the page over its DevTools, as the runtime's tools drive a page.
async fn page_eval(script: &str, cx: &mut AsyncApp) -> Result<Value, String> {
    let pane = PAGE
        .with(|shown| shown.borrow().clone())
        .ok_or("no page open")?;
    let devtools = cx
        .update(|cx| {
            let id = pane.read(cx).page()?.read(cx).page()?;
            cx.global::<crate::pages::Pages>().web.devtools(id)
        })
        .ok_or("the page isn't open yet")?;
    let script = script.to_owned();
    let answer = cx
        .background_executor()
        .spawn(async move {
            devtools.call(
                "Runtime.evaluate",
                json!({ "expression": script, "returnByValue": true, "awaitPromise": true }),
                WAIT,
            )
        })
        .await?;
    Ok(json!({ "value": answer["result"]["value"] }))
}

/// The canvas's page on show, over its DevTools, and its profile.
fn web_page(cx: &mut AsyncApp) -> Result<(althar_web::web::Devtools, String), String> {
    cx.update(|cx| {
        let (page, profile) = crate::pages::canvas_shown(cx)?;
        let devtools = cx.global::<crate::pages::Pages>().web.devtools(page)?;
        Some((devtools, profile))
    })
    .ok_or_else(|| "no canvas in a page of its own".to_owned())
}

/// `web canvas`: the canvas drawn in a page of its own, its address and its profile's name; none where none is.
async fn web_canvas(cx: &mut AsyncApp) -> Result<Value, String> {
    let Ok((_, profile)) = web_page(cx) else {
        return Ok(json!({ "canvas": null }));
    };
    let address = web_eval("location.href", cx).await?;
    Ok(json!({ "canvas": { "address": address, "profile": profile } }))
}

/// `web where`: where the canvas is laid out in the window.
fn canvas_laid_out(cx: &App) -> Option<Value> {
    let page = crate::pages::canvas_page(cx)?;
    Some(bounds(page.read(cx).page()?.read(cx).laid_out_in()?))
}

/// `web eval <script>`: runs a JSON string of a script in the canvas's page, as a person's press would run one: what it
/// comes to.
async fn web_eval(script: &str, cx: &mut AsyncApp) -> Result<Value, String> {
    let (devtools, _) = web_page(cx)?;
    let script: String = serde_json::from_str(script).unwrap_or_else(|_| script.to_owned());
    let evaluated = cx.background_executor().spawn(async move {
        let how = json!({
            "expression": script, "returnByValue": true, "awaitPromise": true, "userGesture": true,
        });
        devtools.call("Runtime.evaluate", how, WAIT)
    });
    let answer = evaluated.await?;
    match answer.get("exceptionDetails") {
        Some(threw) => Err(format!("the script threw: {threw}")),
        None => Ok(answer["result"]["value"].clone()),
    }
}

/// `web reload <script>`: loads the canvas's page again, a JSON string of a script run in it before its own.
async fn web_reload(script: &str, cx: &mut AsyncApp) -> Result<Value, String> {
    let (devtools, _) = web_page(cx)?;
    let script: String = serde_json::from_str(script).map_err(|why| why.to_string())?;
    let reloading = cx.background_executor().spawn(async move {
        devtools.call("Page.enable", json!({}), WAIT)?;
        let first = json!({ "source": script });
        devtools.call("Page.addScriptToEvaluateOnNewDocument", first, WAIT)?;
        devtools.call("Page.reload", json!({}), WAIT)
    });
    reloading.await.map(|_| json!({}))
}

/// `agent <owner> <call>`: a call of the agents' browser tools on its owner's page, as the runtime sends one on the
/// control channel (`{"op":"open","url":…}`), answered as the runtime would be.
async fn agent(owner: &str, call: &str, cx: &mut AsyncApp) -> Result<Value, String> {
    let beside = crate::pages::beside().ok_or("no in-page driver in this build")?;
    let call: Value = serde_json::from_str(call).map_err(|why| why.to_string())?;
    let owner = Value::String(owner.to_owned());
    let answer = cx
        .background_executor()
        .spawn(async move { beside.call(&owner, &call) })
        .await?;
    let mut answer = answer;
    // A picture is long: the driver says its size, not its bytes.
    if let Some(picture) = answer.get_mut("picture") {
        picture["png"] = Value::String(format!(
            "{} bytes of base64",
            picture["png"].as_str().map_or(0, str::len)
        ));
    }
    Ok(json!({ "answer": answer }))
}

/// `page close`: closes the page beside the conversation.
fn page_close(view: &Entity<WindowView>, cx: &mut AsyncApp) -> Result<Value, String> {
    if let Some(pane) = PAGE.with(|shown| shown.borrow_mut().take())
        && let Some(beside) = crate::pages::beside()
    {
        beside.close(&cx.update(|cx| pane.read(cx).owner().to_owned()));
    }
    if let Some(thread) = cx.update(|cx| view.read(cx).shown_thread()) {
        thread.update(cx, |thread, cx| thread.set_beside(None, cx));
    }
    Ok(cx.update(page_state))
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

/// Scrolls `list` to `at` px down it. From its start, and not by how far that is from where it is: while a row above isn't
/// measured, where it is counts nothing for it, and scrolling by a distance counts what it is guessed at.
fn scroll_to(list: &gpui_kit::ListState, at: gpui_kit::Pixels) {
    list.scroll_to(gpui_kit::ListOffset::default());
    list.scroll_by(at);
}

/// `conversation end`, `conversation by <px>`: the conversation on show, a task's or a project's, brought to its end,
/// or scrolled that far, as a wheel does.
fn scroll(view: &Entity<WindowView>, by: Option<f32>, cx: &mut AsyncApp) -> Result<Value, String> {
    cx.update(|cx| {
        let list = view
            .read(cx)
            .shown_list(cx)
            .ok_or("no conversation on show")?;
        match by {
            Some(by) => list.scroll_by(px(by)),
            None => list.scroll_to_end(),
        }
        view.update(cx, |_, cx| cx.notify());
        cx.refresh_windows();
        Ok(json!({}))
    })
}

/// How long what moves is waited for, once nothing else is awaited: longer than any motion that ends.
const MOVES: Duration = Duration::from_secs(3);

/// Where each part of the last frame drawn stands: the same from one look to the next once no height or place eases.
fn laid(window: AnyWindowHandle, cx: &mut App) -> Vec<[i32; 4]> {
    let place = |bounds: Bounds<Pixels>| {
        let quarters = |px: Pixels| (f32::from(px) * 4.) as i32;
        let (at, size) = (bounds.origin, bounds.size);
        [at.x, at.y, size.width, size.height].map(quarters)
    };
    let read = window.update(cx, |_, window, _| {
        (window.elements().iter())
            .filter(|part| part.visible())
            .map(|part| place(part.bounds()))
            .collect()
    });
    read.unwrap_or_default()
}

/// Whether a frame is asked for by what moves and ends, a fade as a turn: what is painted moves no part, and Electron's
/// waits for every animation of the page's but an endless one.
fn moves(window: AnyWindowHandle, cx: &App) -> bool {
    let id = window.window_id();
    let state = cx.debug_state();
    let windows = state["windows"].as_array().map_or(&[][..], Vec::as_slice);
    let Some(one) = windows.iter().find(|one| one["id"] == id.as_u64()) else {
        return false;
    };
    let asked = one["frame"]["next_frame_callbacks"].as_u64();
    let asked = asked.expect("GPUI says how many wait for a window's next frame");
    asked > althar_kit::observe::awaited_for_ever(id) as u64
}

/// Answered once the window awaits nothing and what it draws has come to rest, as Electron's `still` is
/// (apps/desktop/e2e/support.ts): with no light over it, and nothing that ends still moving. What moves for as long as it
/// shows is waited for no longer than [`MOVES`].
async fn still(
    view: &Entity<WindowView>,
    window: AnyWindowHandle,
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
    let by = cx.background_executor().now() + MOVES;
    let (mut before, mut same) = (cx.update(|cx| laid(window, cx)), 0);
    while same < STILL_LOOKS && cx.background_executor().now() < by {
        cx.background_executor().timer(LOOK).await;
        let now = cx.update(|cx| laid(window, cx));
        let rests = now == before && !cx.update(|cx| moves(window, cx));
        same = if rests { same + 1 } else { 0 };
        before = now;
    }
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
            "roundsMade": thread.rounds_made(),
            "composer": thread.model().composing().drafts.text(thread.model().draft()),
            "unsent": thread.conversation().error(),
        })
    });
    let workspace = &navigator.asked().workspace;
    json!({
        "connected": view.live().is_some(),
        "workspace": workspace,
        "standing": view.workspaces().standing(workspace).map(|standing| format!("{standing:?}")),
        "asked": navigator.asked().address(),
        "screen": view.asked_screen().map(|screen| screen.view().entity_id().as_u64()),
        "shown": navigator.shown(),
        "opening": navigator.opening(),
        "thread": thread,
        "buttons": view.buttons_look().map(|look| format!("{look:?}").to_lowercase()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, size};

    /// A frame that is drawn anew before it shows, as one is that has just measured what it holds, is read once.
    #[gpui_kit::test]
    fn a_frame_drawn_anew_says_each_line_once(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{
            Context, IntoElement, ParentElement as _, Render, Styled as _, canvas, div,
        };

        struct Anew(std::rc::Rc<std::cell::Cell<bool>>);
        impl Render for Anew {
            fn render(&mut self, _: &mut super::Window, _: &mut Context<Self>) -> impl IntoElement {
                let measured = self.0.clone();
                let measure = canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        if !measured.replace(true) {
                            window.refresh_before_shown();
                        }
                    },
                );
                div().child("Once").child(measure.size_full())
            }
        }
        let measured = std::rc::Rc::new(std::cell::Cell::new(true));
        let changes = measured.clone();
        let (_, cx) = cx.add_window_view(|_, _| Anew(changes));
        cx.run_until_parked();
        // What it holds changed: the next draw measures it.
        measured.set(false);
        let lines = cx.update(super::lines_drawn);
        let said: Vec<&str> = lines.iter().map(|line| line.text.as_ref()).collect();
        assert_eq!(said, ["Once"]);
    }

    #[test]
    fn a_conversation_is_scrolled_to_a_place_whatever_of_it_is_measured() {
        let list = gpui_kit::ListState::new(3, gpui_kit::ListAlignment::Top, px(10.));
        list.scroll_to_end();
        super::scroll_to(&list, px(0.));
        assert_eq!(list.logical_scroll_top().item_ix, 0);
        assert_eq!(list.logical_scroll_top().offset_in_item, px(0.));
        // Each is guessed to be 160 tall until one is measured.
        super::scroll_to(&list, px(170.));
        assert_eq!(list.logical_scroll_top().item_ix, 1);
        assert_eq!(list.logical_scroll_top().offset_in_item, px(10.));
    }

    #[test]
    fn a_folder_is_one_path_or_a_json_list_of_them() {
        assert_eq!(
            chosen(" /tmp/althar e2e /kestrel"),
            Ok(vec![PathBuf::from("/tmp/althar e2e /kestrel")])
        );
        assert_eq!(
            chosen(r#" ["/a b", "/c"]"#),
            Ok(vec![PathBuf::from("/a b"), PathBuf::from("/c")])
        );
        assert!(chosen("").is_err());
        assert!(chosen(" []").is_err());
        assert!(chosen(" [\"/a").is_err());
    }

    #[test]
    fn a_line_names_its_window_before_its_command() {
        assert_eq!(named("tree"), (Named::Shown, "tree"));
        assert_eq!(named("@tray tree"), (Named::Tray, "tree"));
        assert_eq!(
            named("@4294967297 type \"@you hi\""),
            (Named::One("4294967297"), "type \"@you hi\"")
        );
    }

    #[test]
    fn the_folder_chosen_is_kept_for_the_picker() {
        *CHOSEN.lock().unwrap() = Some(vec![PathBuf::from("/kestrel")]);
        assert_eq!(chosen_folders(), Some(vec![PathBuf::from("/kestrel")]));
    }

    #[test]
    fn a_role_is_named_as_gpui_kit_names_it() {
        assert_eq!(role_name(gpui_kit::Role::CheckBox), "checkbox");
        assert_eq!(role_name(gpui_kit::Role::TextInput), "textinput");
        assert_eq!(role_name(gpui_kit::Role::Heading), "heading");
    }

    #[test]
    fn a_line_shows_where_any_of_it_is_inside_its_clip_and_the_window() {
        let window = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)));
        let line = |x: f32, y: f32| Bounds::new(point(px(x), px(y)), size(px(100.), px(20.)));
        assert!(shows(line(10., 10.), window, window));
        // Scrolled out of its list's clip, or past the window's edge.
        let list = Bounds::new(point(px(0.), px(100.)), size(px(800.), px(200.)));
        assert!(!shows(line(10., 10.), list, window));
        assert!(!shows(line(10., 620.), window, window));
        assert!(shows(line(750., 10.), window, window));
    }
}
