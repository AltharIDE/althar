//! Computer use, as the app holds it (Electron's `main/computer/main.ts`): the sessions a task's lead uses this
//! computer's screen and apps in (`althar_shell::computer`), asked for by the runtime's tools over its own process,
//! and allowed, paused and stopped in Althar's own window. Every session stops when the runtime goes, its task ends, the
//! screen locks or its layout changes, the computer sleeps, the last window closes, Althar quits, or the person presses
//! Cmd/Ctrl+Shift+Esc (hotkey.rs).

use std::rc::Rc;
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use althar_client::computer::{ComputerState, Phase};
use althar_shell::computer::away::{Away, away, grants};
use althar_shell::computer::calls::Call;
use althar_shell::computer::channel::{Channel, answer_of};
use althar_shell::computer::display::{Frame, Layout, Rectangle, input_problem};
use althar_shell::computer::sessions::{Computer, Grants, Sessions, Worker};
use althar_shell::computer::worker::Driver;
use althar_shell::resources::or_built;
use althar_shell::runtime::{FromRuntime, Runtime, ToRuntime, find_node};
use althar_window::shared::computer::{computer_changed, set_computer};
use althar_words::words;
use gpui_kit::{App, AsyncApp, Bounds, Pixels};

/// How long a call waits for the window's thread to say where Althar's windows are.
const PLACED_WITHIN: Duration = Duration::from_secs(2);

/// The computer as it is laid out, as the window's thread last said.
#[derive(Clone)]
struct Placed {
    layout: Layout,
    displays: usize,
    /// A window is open on this computer's workspace, for the person to answer in, and Althar isn't quitting.
    open: bool,
}

/// What the sessions tell the window's thread, or ask of it.
enum Told {
    Changed(Box<ComputerState>),
    Place(SyncSender<Placed>),
}

struct Here {
    told: async_channel::Sender<Told>,
    /// None where the window's thread didn't say in time: nothing is sent to the display then.
    placed: Mutex<Option<Placed>>,
}

struct Core {
    here: Arc<Here>,
    sessions: Sessions,
    channel: Channel,
}

static CORE: OnceLock<Core> = OnceLock::new();

/// The end-to-end tests' stand-in for this computer, in a build with their hooks alone.
fn stands_in() -> bool {
    cfg!(feature = "test-hooks") && std::env::var("ALTHAR_TEST_COMPUTER").is_ok_and(|on| on == "1")
}

impl Here {
    fn placed(&self) -> Option<Placed> {
        (self
            .placed
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()))
        .clone()
    }

    /// Has the window's thread say where everything is, before a call that may reach it.
    fn place(&self) {
        let (say, said) = mpsc::sync_channel(1);
        let placed = self
            .told
            .send_blocking(Told::Place(say))
            .ok()
            .and_then(|()| said.recv_timeout(PLACED_WITHIN).ok());
        *self
            .placed
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = placed;
    }
}

impl Computer for Here {
    fn worker(&self) -> Arc<dyn Worker> {
        #[cfg(feature = "test-hooks")]
        if stands_in() {
            return Arc::new(althar_shell::computer::fake::FakeWorker::default());
        }
        // The runtime runs on it, so it is there; where it isn't, the driver says it can't start.
        let node = find_node(None).unwrap_or_else(|_| "node".into());
        Arc::new(Driver::new(node, or_built("computer/worker.js")))
    }

    fn changed(&self, state: ComputerState) {
        let _ = self.told.send_blocking(Told::Changed(Box::new(state)));
    }

    fn can_ask(&self) -> bool {
        self.placed().is_some_and(|placed| placed.open)
    }

    fn can_share_display(&self) -> bool {
        // The Linux driver can compose all displays into one frame, which a yes to the primary one can't take in.
        !cfg!(target_os = "linux") || self.placed().is_some_and(|placed| placed.displays == 1)
    }

    fn available(&self) -> bool {
        let shown = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        stands_in() || !cfg!(target_os = "linux") || shown("DISPLAY") || shown("WAYLAND_DISPLAY")
    }

    fn grants(&self) -> Option<Grants> {
        if stands_in() { None } else { grants() }
    }

    fn display_problem(&self, call: &Call, frame: Option<Frame>) -> Option<String> {
        match self.placed() {
            Some(placed) => input_problem(call, frame, &placed.layout),
            None => Some("Althar can’t tell where its own window is right now, so nothing was sent to \"desktop\". Try again, or use an app’s window as target.".into()),
        }
    }

    fn over(&self) -> Option<&'static str> {
        if stands_in() {
            return None;
        }
        let said = &words().main.processes.computer;
        away().map(|away| match away {
            Away::Locked => said.locked,
            Away::Elsewhere => said.session_changed,
        })
    }
}

fn rectangle(bounds: Bounds<Pixels>) -> Rectangle {
    let number = |at: Pixels| f64::from(f32::from(at));
    Rectangle {
        x: number(bounds.origin.x),
        y: number(bounds.origin.y),
        width: number(bounds.size.width),
        height: number(bounds.size.height),
    }
}

/// How many displays there are.
fn displays(cx: &App) -> usize {
    #[cfg(target_os = "linux")]
    if let Some(lit) = crate::screens::lit() {
        return lit;
    }
    cx.displays().len()
}

/// Where Althar's windows and the display are now.
fn placed(open: bool, cx: &mut App) -> Placed {
    let ours = (cx.windows().into_iter())
        .filter_map(|window| {
            // One put away covers nothing.
            window
                .update(cx, |_, window, _| {
                    (!window.is_minimized()).then(|| rectangle(window.bounds()))
                })
                .ok()?
        })
        .collect::<Vec<_>>();
    let primary = crate::displays::primary(cx);
    let display = primary.as_ref().map_or(
        Rectangle {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        |display| rectangle(display.bounds()),
    );
    // macOS keeps the menu bar above the room for windows; elsewhere a panel at the top is the system's too.
    let menu_bar = primary.map(|shown| Rectangle {
        height: (rectangle(shown.visible_bounds()).y - display.y).max(0.0),
        ..display
    });
    Placed {
        open,
        displays: displays(cx),
        layout: Layout {
            display,
            ours,
            in_front: cx.active_window().is_some(),
            menu_bar,
        },
    }
}

/// Sets computer use up, once: no driver starts until the person has a task's ask to answer. `open_thread` brings the
/// window forward on the conversation that asks; `can_ask` says whether a window is there to ask in; `in_use` is told as a task may use it.
pub fn set_up(
    open_thread: impl Fn(&str, &mut App) + 'static,
    can_ask: impl Fn(&App) -> bool + 'static,
    in_use: impl Fn() + 'static,
    cx: &mut App,
) {
    if CORE.get().is_some() {
        return;
    }
    let (told, tellings) = async_channel::unbounded();
    let here = Arc::new(Here {
        told,
        placed: Mutex::default(),
    });
    let sessions = Sessions::new(here.clone());
    let channel = Channel::new(sessions.clone());
    set_computer(Rc::new(sessions.clone()), cx);
    let _ = CORE.set(Core {
        here,
        sessions,
        channel,
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut asked = false;
        while let Ok(told) = tellings.recv().await {
            cx.update(|cx| match told {
                Told::Place(say) => {
                    let _ = say.try_send(placed(can_ask(cx), cx));
                }
                Told::Changed(state) => {
                    let asks = (state.phase == Phase::Asking).then(|| state.thread_id.clone());
                    // At work before the person was asked, it only looks for what is open.
                    match state.phase {
                        Phase::Asking => asked = true,
                        Phase::Active if asked => in_use(),
                        Phase::Active | Phase::Paused => {}
                        Phase::Stopped => asked = false,
                    }
                    computer_changed(*state, cx);
                    if let Some(thread) = asks {
                        open_thread(&thread, cx);
                    }
                }
            });
        }
    })
    .detach();
    let said = &words().main.processes.computer;
    cx.on_system_sleep(|_| {
        stop(said.asleep);
    })
    .detach();
    cx.observe_displays(|_, _| {
        stop(said.layout_changed);
    })
    .detach();
    // On X11 GPUI hears of none.
    #[cfg(target_os = "linux")]
    crate::screens::follow(|| {
        stop(said.layout_changed);
    });
}

/// Hears what the runtime says of the computer; anything else it leaves.
pub fn hear(said: &FromRuntime, runtime: &Arc<Runtime>) {
    let Some(core) = CORE.get() else {
        if let FromRuntime::Computer { id, .. } = said {
            let request_id = id.clone();
            runtime.post(ToRuntime::ComputerDone {
                request_id,
                answer: answer_of(Err(
                    "Open the task in Althar to approve computer use.".into()
                )),
            });
        }
        return;
    };
    if let FromRuntime::Settled { owners } = said {
        for owner in owners {
            (core.sessions).stop(owner, words().main.processes.computer.task_ended);
        }
    }
    let (here, runtime) = (core.here.clone(), runtime.clone());
    core.channel.hear(
        said,
        move || here.place(),
        move |request_id, done| {
            runtime.post(ToRuntime::ComputerDone {
                request_id,
                answer: answer_of(done),
            });
        },
    );
}

/// Carries out a call as the runtime's would be, for the driver.
#[cfg(feature = "test-hooks")]
pub fn asked_by_a_test(
    owner: serde_json::Value,
    call: serde_json::Value,
) -> async_channel::Receiver<althar_shell::computer::calls::Done> {
    let (tell, told) = async_channel::bounded(1);
    if let Some(core) = CORE.get() {
        let here = core.here.clone();
        core.channel.hear(
            &FromRuntime::Computer {
                id: uuid::Uuid::new_v4().to_string(),
                owner,
                call,
            },
            move || here.place(),
            move |_, done| {
                let _ = tell.send_blocking(done);
            },
        );
    }
    told
}

/// How many turns ask for this computer or use it, for the driver.
#[cfg(feature = "test-hooks")]
pub fn under_way() -> usize {
    CORE.get().map_or(0, |core| core.sessions.states().len())
}

/// Stops every session, saying why; whether there was one.
pub fn stop(why: &str) -> bool {
    CORE.get().is_some_and(|core| {
        let any = !core.sessions.states().is_empty();
        core.channel.stop(why);
        any
    })
}
