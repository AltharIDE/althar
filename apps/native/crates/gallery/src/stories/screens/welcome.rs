//! `screens/Welcome`: `<Welcome>`, and its stories' own `FirstRun` (the step, what is ticked, the name from the first
//! one until it is given and the project once made, as a consumer keeps them) and `Bringing` (the welcome with what
//! other tools left, as `FirstRun`'s, without its services or foot).

use std::rc::Rc;

use althar_kit_screens::welcome::{Welcome, WelcomeBring, WelcomeError, WelcomeProps, WelcomeStep};
use althar_kit_setup::CrashReportsLine;
use althar_kit_setup::repository_pick::RepositoryChoice;
use gpui_kit::{AnyElement, App, ElementId, IntoElement as _, SharedString, Window};

use crate::stories::setup::runtimes::entries;
use crate::tree::{Props, Registry};

const MODULE: &str = "src/screens/Welcome/Welcome.tsx";
const STORIES: &str = "src/screens/Welcome/Welcome.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "Welcome", |props, window, cx| {
        drawn(props, false, window, cx)
    });
    registry.local(STORIES, "FirstRun", |props, window, cx| {
        drawn(props, true, window, cx)
    });
    registry.local(STORIES, "Bringing", bringing);
}

/// What a consumer keeps: where the welcome is, what is ticked, the name once typed and whether the project is made.
#[derive(Clone)]
struct Kept {
    step: WelcomeStep,
    picked: Vec<SharedString>,
    name: Option<SharedString>,
    made: bool,
    crash_reports: bool,
}

fn step_of(said: &str) -> Option<WelcomeStep> {
    [
        WelcomeStep::Projects,
        WelcomeStep::Coordinator,
        WelcomeStep::Makers,
        WelcomeStep::Review,
        WelcomeStep::Agents,
        WelcomeStep::Project,
        WelcomeStep::Bring,
        WelcomeStep::Code,
        WelcomeStep::Issues,
    ]
    .into_iter()
    .find(|step| step.as_str() == said)
}

fn kept(
    props: &Props,
    id: &ElementId,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Entity<Kept> {
    let first = Kept {
        step: (props.str("step").or_else(|| props.str("defaultStep")))
            .and_then(step_of)
            .unwrap_or(match props.bool("toured") {
                true => WelcomeStep::Agents,
                false => WelcomeStep::Projects,
            }),
        picked: props.get("picked").unwrap_or_default(),
        name: None,
        made: props.bool("made"),
        crash_reports: true,
    };
    window.use_keyed_state((id.clone(), "welcome"), cx, |_, _| first)
}

/// The welcome's own props, from the story's and what is kept.
fn welcome(props: &Props, id: &ElementId, state: &gpui_kit::Entity<Kept>, cx: &mut App) -> Welcome {
    let now = state.read(cx).clone();
    let repositories: Option<Vec<RepositoryChoice>> = props.get("repositories");
    let name = now.name.clone().unwrap_or_else(|| {
        repositories
            .iter()
            .flatten()
            .find(|one| now.picked.first() == Some(&one.id))
            .map(|one| one.name.clone())
            .unwrap_or_default()
    });
    let mut welcome = Welcome::new(
        id.clone(),
        now.step,
        WelcomeProps {
            toured: props.bool("toured"),
            runtimes: (props.raw("runtimes"))
                .filter(|runtimes| !runtimes.is_null())
                .map(|_| entries(props)),
            repositories,
            picked: now.picked.clone(),
            naming: props.bool("naming"),
            name,
            creating: props.bool("creating"),
            made: now.made,
            host_connected: props.bool("hostConnected"),
            still: props.bool("still"),
        },
    );
    if let Some(error) = props.at("error")
        && let Some(step) = error.str("step").and_then(step_of)
    {
        welcome = welcome.error(WelcomeError {
            step,
            said: error.text("said"),
        });
    }
    // A list given as `null` still has its step, as the web's asks only whether it is left out.
    let slot = |name: &str| {
        (props.raw(name))
            .map(|_| (props.node(name)).unwrap_or_else(|| gpui_kit::div().into_any_element()))
    };
    if let Some(hosts) = slot("hosts") {
        welcome = welcome.hosts(hosts);
    }
    if let Some(trackers) = slot("trackers") {
        welcome = welcome.trackers(trackers);
    }
    if let Some(on) = props.handler("onDrop") {
        welcome = welcome.on_drop(move |paths, _, _| on.call((paths.len(),)));
    }
    let step = state.clone();
    let pick = state.clone();
    let naming = state.clone();
    let create = state.clone();
    let on_pick = props.handler("onPick");
    let on_name = props.handler("onNameChange");
    let on_create = props.handler("onCreate");
    welcome = welcome
        .on_step_change(move |to, _, cx| {
            step.update(cx, |kept, cx| {
                kept.step = to;
                cx.notify();
            })
        })
        .on_pick(move |picked, _, cx| {
            pick.update(cx, |kept, cx| {
                match kept.picked.iter().position(|one| one == picked) {
                    Some(at) => {
                        kept.picked.remove(at);
                    }
                    None => kept.picked.push(picked.clone()),
                }
                cx.notify();
            });
            if let Some(on) = &on_pick {
                on.call(picked.to_string());
            }
        })
        .on_name_change(move |typed, _, cx| {
            naming.update(cx, |kept, cx| {
                kept.name = Some(typed.clone());
                cx.notify();
            });
            if let Some(on) = &on_name {
                on.call(typed.to_string());
            }
        })
        .on_create(move |_, cx| {
            if let Some(on) = &on_create {
                on.call(());
            }
            create.update(cx, |kept, cx| {
                kept.made = true;
                cx.notify();
            });
        });
    let toured = props.mock("onToured");
    let open = props.handler("onOpen");
    let recheck = props.handler("onRecheck");
    let add = props.handler("onAdd");
    welcome = welcome
        .on_toured(move |_, _| toured.call(()))
        .on_open(move |_, _| {
            if let Some(on) = &open {
                on.call(());
            }
        })
        .on_recheck(move |_, _| {
            if let Some(on) = &recheck {
                on.call(());
            }
        })
        .on_add(move |_, _| {
            if let Some(on) = &add {
                on.call(());
            }
        });
    // The web draws each agent's buttons only where it is given what they do.
    if let Some(check) = props.handler("onCheck") {
        welcome = welcome.on_check(move |id, _, _| check.call(id.to_string()));
    }
    welcome
}

fn drawn(props: &Props, foot: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let state = kept(props, &id, window, cx);
    let mut welcome = welcome(props, &id, &state, cx);
    if foot {
        let on = state.read(cx).crash_reports;
        let state = state.clone();
        welcome = welcome.foot(CrashReportsLine::new((id, "crash-reports"), on).on_change(
            move |on, _, cx| {
                state.update(cx, |kept, cx| {
                    kept.crash_reports = on;
                    cx.notify();
                })
            },
        ));
        // `FirstRun`'s own, which its story's args don't name.
        let (sign_in, install) = (props.mock("onSignIn"), props.mock("onInstall"));
        welcome = welcome
            .on_sign_in(move |id, _, _| sign_in.call(id.to_string()))
            .on_install(move |id, _, _| install.call(id.to_string()));
    } else if let Some(foot) = props.node("foot") {
        welcome = welcome.foot(foot);
    }
    props.placed(welcome).into_any_element()
}

/// `Bringing`: what other tools left, as the story's own render draws it.
fn bringing(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let state = kept(props, &id, window, cx);
    let mut welcome = welcome(props, &id, &state, cx);
    if let Some(given) = props.rendered_props(MODULE)
        && let Some(bring) = given.at("bring")
        && let Some(content) = bring.node("content")
    {
        welcome = welcome.bring(WelcomeBring {
            content,
            go: bring.str("go").map(SharedString::from),
            on_go: Rc::new(|_, _| {}),
        });
    }
    props.placed(welcome).into_any_element()
}
