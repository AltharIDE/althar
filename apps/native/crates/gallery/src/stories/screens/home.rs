//! `screens/Home`: `<Home needs? running since looked projects ask? chats? open? openChat? elsewhere? … />`, with what the
//! stories put in its middle (`fixtures/home/HomeAsk.tsx`: the place to ask, and a chat open).

use std::rc::Rc;

use althar_kit::{
    primitives::{Button, ButtonProps},
    theme::colour,
};
use althar_kit_chrome::project_tabs::ProjectTabsProps;
use althar_kit_composer::{
    composer::{Composer, ComposerHandlers, ComposerProps},
    model_pick::Opens,
    place_pick::{Pickers, PlacePick, PlacePickProject, PlacePickProps},
};
use althar_kit_home::{
    Brief, ChatListProps, Ideas, IdeasProps, NeedAnswer, NeedLine, NeedLineProps, ProjectList,
    ProjectListItem, ProjectListProps, ProjectListTask, ProjectRef, SinceRowProps,
};
use althar_kit_screens::home::{ChatBarProject, Home, HomeEvent, HomeNeed, HomeOpenChat};
use althar_kit_thread::{
    part::Held,
    task_face::TaskFace,
    thread::Thread,
    turn::{Turn, prose},
    you::You,
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    deferred, div, px,
};
use serde::Deserialize;

use crate::stories::chrome::project_tabs::tabs_of;
use crate::stories::composer::place_pick::chat_pick;
use crate::stories::home::chat_list::chat_list_of;
use crate::stories::reads::code::fixture_of;
use crate::tree::{Props, Registry};

const HOME: &str = "src/screens/Home/Home.tsx";
const STORIES: &str = "src/screens/Home/Home.stories.tsx";
const TABS: &str = "src/chrome/ProjectTabs/ProjectTabs.tsx";
const ASK: &str = "src/fixtures/home/HomeAsk.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(HOME, "Home", home);
    registry.component(ASK, "HomeAsk", |props, window, cx| {
        div().children(ask(props, window, cx)).into_any_element()
    });
    registry.component(ASK, "ChatOpen", chat_open);
    registry.local(STORIES, "Window", story_window);
    for (class, css) in [
        // Both the story's own Window's, which `story_window` draws.
        ("src/screens/Home/Home.stories.module.css#window", ""),
        ("src/screens/Home/Home.stories.module.css#body", ""),
        (
            "src/screens/Home/Home.stories.module.css#cell",
            "position: relative; flex: none; width: 960px; height: 600px; overflow: hidden; box-shadow: inset 0 0 0 1px var(--line-2); zoom: 0.66",
        ),
        (
            "src/screens/Home/Home.stories.module.css#narrowest",
            "position: relative; width: 880px; height: 600px; overflow: hidden",
        ),
        (
            "src/screens/Home/Home.stories.module.css#toggle",
            "position: absolute; left: 16px; bottom: 16px",
        ),
    ] {
        registry.class(class, css);
    }
}

/// What `Day` puts where a call was once it is answered here, by the call and the button pressed: the line's kind, what was
/// said, what came of it, and whether it was a no.
const ANSWERS: [(&str, &str, &str, &str, &str, bool); 5] = [
    (
        "signin",
        "Sign in to Codex",
        "Signed in",
        "Codex",
        "the review on 88 carries on",
        false,
    ),
    (
        "stuck",
        "Stop the spike",
        "Stopped",
        "Spike C",
        "Compare runs on A and B",
        true,
    ),
    (
        "stuck",
        "Try it on Codex",
        "Started afresh",
        "On Codex",
        "a different agent this time",
        false,
    ),
    (
        "publish",
        "Deny",
        "Denied",
        "Once",
        "the lead hears why at Release",
        true,
    ),
    (
        "publish",
        "Allow once",
        "Allowed",
        "Once",
        "in Halyard",
        false,
    ),
];

/// What the story's log calls an answer: which call, by which button.
fn answer_of(call: &str, button: &str) -> String {
    format!("answer {call}: {button}")
}

/// The answer a call was given here, if it was.
fn answered(props: &Props, call: &str) -> Option<(&'static str, NeedAnswer)> {
    ANSWERS
        .iter()
        .find(|(of, button, ..)| *of == call && props.called(&answer_of(of, button)) > 0)
        .map(|(_, _, kind, said, note, denied)| {
            let answer = NeedAnswer {
                said: (*said).into(),
                note: Some((*note).into()),
                denied: *denied,
            };
            (*kind, answer)
        })
}

/// How many of a project's calls were answered here.
fn done_in(home: &Props, project: &ProjectRef) -> u32 {
    let needs = home.list("needs");
    let done = needs.iter().filter(|need| {
        let whose: Option<ProjectRef> = need.get("project");
        whose.is_some_and(|whose| whose.seed == project.seed)
            && answered(home, &need.text("key")).is_some()
    });
    done.count() as u32
}

/// `Window`: the window around the home, its one bar as the app draws it; what waits in it falls as calls are answered.
/// It fills the viewport, or the box a story shrinks it to.
fn story_window(props: &Props, window: &mut Window, _: &mut App) -> AnyElement {
    let height = match props.story() {
        "screens-home--narrowest" | "screens-home--all-states" => px(600.),
        _ => window.viewport_size().height,
    };
    let theme = props.theme();
    let bar = props.rendered(TABS).map(|given| {
        let tabs = Props::new(given, props.scope().child("tabs"));
        let mut said: ProjectTabsProps = tabs.de();
        let done = (ANSWERS.iter())
            .filter(|(call, button, ..)| props.called(&answer_of(call, button)) > 0)
            .count();
        said.yours = said.yours.saturating_sub(done as u32);
        tabs_of(&tabs, said)
    });
    let mut children = props.children();
    if props.story() == "screens-home--call-comes" {
        // Its toggle floats over the page (`z-index`), and comes before it.
        let toggle = children.remove(0);
        children.insert(0, deferred(toggle).into_any_element());
    }
    div()
        .relative()
        .w_full()
        .h(height)
        .flex()
        .flex_col()
        .bg(colour(theme.n_2))
        .children(bar)
        .child(div().flex_1().min_h_0().children(children))
        .into_any_element()
}

/// The chat open, as the story's `Filled` keeps it: what was opened, gone home from and put away since.
fn opened(props: &Props) -> Option<SharedString> {
    let chats = props.nodes("chats");
    let given: ChatListProps = chats.first()?.props()?.de();
    let first = given.open.clone();
    let calls = props.scope().drawing().calls.calls();
    calls.iter().fold(first, |open, call| {
        match (&*call.name, call.args.as_slice()) {
            ("onOpen", [serde_json::Value::String(id)])
                if given.chats.iter().any(|chat| chat.id.as_ref() == id) =>
            {
                Some(id.clone().into())
            }
            ("onBack" | "onNew", _) | ("onArchive", []) => None,
            _ => open,
        }
    })
}

/// The last a chat's bar said of its pin or its title since: `name`'s last call, given one argument.
fn last_said<T: serde::de::DeserializeOwned>(props: &Props, name: &str) -> Option<T> {
    let calls = props.scope().drawing().calls.of(name);
    let last = calls.iter().rev().find(|call| call.args.len() == 1)?;
    serde_json::from_value(last.args[0].clone()).ok()
}

/// A task in progress, as the web's home is given it: a tick in its project's row.
#[derive(Deserialize)]
struct Run {
    #[serde(flatten)]
    task: ProjectListTask,
    project: ProjectRef,
}

/// Something the loop did, as the web's home is given it.
#[derive(Deserialize)]
struct Event {
    id: SharedString,
    #[serde(flatten)]
    line: SinceRowProps,
}

/// A project, as the web's home is given it: its row's tasks are the home's to find.
#[derive(Deserialize)]
struct Project {
    id: SharedString,
    project: ProjectRef,
    yours: u32,
    #[serde(default)]
    note: Option<SharedString>,
}

/// The projects' list, made of what the web's home makes it of.
fn projects(props: &Props) -> ProjectList {
    let running: Vec<Run> = props.get("running").unwrap_or_default();
    let projects = (props.get::<Vec<Project>>("projects").unwrap_or_default())
        .into_iter()
        .map(|one| ProjectListItem {
            tasks: running
                .iter()
                .filter(|run| run.project.seed == one.project.seed)
                .map(|run| run.task.clone())
                .collect(),
            id: one.id,
            yours: one.yours.saturating_sub(done_in(props, &one.project)),
            project: one.project,
            note: one.note,
        })
        .collect();
    let mut list = ProjectList::new((props.id(), "projects"), ProjectListProps { projects });
    if let Some(on) = props.handler("onOpenProject") {
        list = list.on_open_project(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onNewProject") {
        list = list.on_new_project(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onTalk") {
        list = list.on_talk(move |id, _, _| on.call(id.to_string()));
    }
    // `WaitingForAFreeAgent`'s own words, a function the export can't say.
    if props.at("text").is_some() {
        list = list.queued(|n, _| match n {
            1 => "Waiting: 4 of 4 agents busy".to_owned(),
            n => format!("{n} waiting: 4 of 4 agents busy"),
        });
    }
    list
}

fn home(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let needs = props
        .list("needs")
        .iter()
        .filter_map(|need| {
            let key = need.text("key");
            Some(HomeNeed {
                project: need.get("project")?,
                line: need_of(props, &key, need)?,
                key,
            })
        })
        .collect();
    let events: Vec<Event> = props.get("since").unwrap_or_default();
    let opens = props.handler("onOpenEvent");
    let since = events
        .into_iter()
        .map(|event| HomeEvent {
            id: event.id,
            line: event.line,
            opens: opens.is_some(),
        })
        .collect();
    let mut home = Home::new(props.id(), projects(props))
        .needs(needs)
        .since(since, props.text("looked"));
    let open = opened(props);
    let mut title = SharedString::default();
    if let Some(chats) = props.nodes("chats").first()
        && let Some(chats) = chats.props()
    {
        let mut given: ChatListProps = chats.de();
        given.open = open.clone();
        if let Some(shown) = (given.chats.iter_mut()).find(|one| Some(&one.id) == open.as_ref()) {
            shown.pinned = last_said(props, "onPin").unwrap_or(shown.pinned);
            shown.title = last_said(props, "onRename").unwrap_or(shown.title.clone());
            title = shown.title.clone();
        }
        home = home.chats([chat_list_of(&chats, given)]);
    }
    if let Some(on) = opens {
        home = home.on_open_event(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(elsewhere) = props.node("elsewhere") {
        home = home.elsewhere(elsewhere);
    }
    if let Some(back) = props.handler("onBack") {
        home = home.on_back(move |window, _| {
            back.call(());
            window.refresh();
        });
    }
    // Each piece of the place to ask is the middle's own, as a fragment's are.
    if let Some(place) = props.nodes("ask").first()
        && let Some(place) = place.props()
    {
        home = home.ask(ask(&place, window, cx));
    }
    if open.is_some() {
        let shown = chat_open(props, window, cx);
        home = home.open(shown, open_chat(props, title));
    }
    home.into_any_element()
}

/// A call's line, its answers heard: answered, it stays where it was, quiet, and says what was said.
fn need_of(home: &Props, key: &str, need: &Props) -> Option<AnyElement> {
    let nodes = need.nodes("line");
    let line = nodes.first()?.props()?;
    let mut given: NeedLineProps = line.de();
    let done = answered(home, key);
    if let Some((kind, answer)) = done.clone() {
        given.kind = kind.into();
        given.answer = Some(answer);
        given.focus_on_mount = true;
    }
    let mut shown = NeedLine::new(line.id(), given);
    if let Some(brief) = line.str("brief") {
        shown = shown.brief(Brief::Words(brief.to_owned().into()));
    }
    if let Some(on_open) = line.handler("onOpen") {
        shown = shown.on_open(move |_, _| on_open.call(()));
    }
    if done.is_none() {
        let buttons = line.nodes("actions");
        shown = shown.actions(buttons.iter().filter_map(|button| {
            let button = button.props()?;
            let label = button.text("children");
            let press = button.handler("onClick");
            let answers = (ANSWERS.iter())
                .any(|(call, said, ..)| *call == key && *said == label.as_ref())
                .then(|| home.mock(&answer_of(key, &label)));
            Some(
                Button::new(button.id(), label)
                    .props(button.de::<ButtonProps>())
                    .on_click(move |_, window, _| {
                        if let Some(press) = &press {
                            press.call(());
                        }
                        if let Some(answers) = &answers {
                            answers.call(());
                        }
                        window.refresh();
                    })
                    .into_any_element(),
            )
        }));
    }
    Some(shown.into_any_element())
}

/// The chat open, as its bar says it.
fn open_chat(home: &Props, title: SharedString) -> HomeOpenChat {
    let projects: Vec<Project> = home.get("projects").unwrap_or_default();
    let (rename, pin) = (home.mock("onRename"), home.mock("onPin"));
    let (make, archive) = (home.mock("onMakeTask"), home.mock("onArchive"));
    HomeOpenChat {
        title,
        pinned: last_said(home, "onPin").unwrap_or(false),
        projects: projects
            .into_iter()
            .map(|one| ChatBarProject {
                id: one.id,
                project: one.project,
            })
            .collect(),
        on_rename: Some(Rc::new(move |title: &str, window: &mut Window, _| {
            rename.call(title);
            window.refresh();
        })),
        on_pin: Some(Rc::new(move |pinned, window: &mut Window, _| {
            pin.call(pinned);
            window.refresh();
        })),
        on_make_task: Some(Rc::new(move |id: &SharedString, _, _| {
            make.call(id.to_string())
        })),
        on_archive: Some(Rc::new(move |window: &mut Window, _| {
            archive.call(());
            window.refresh();
        })),
        ..HomeOpenChat::default()
    }
}

/// The idea as it is put in the composer: a sentence of its own.
fn as_asked(idea: &str) -> SharedString {
    let mut letters = idea.chars();
    match letters.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), letters.as_str()).into(),
        None => SharedString::default(),
    }
}

/// A composer that keeps what is written, as the web's fixtures' `useState` does.
fn composer(
    id: ElementId,
    draft: gpui_kit::Entity<SharedString>,
    placeholder: SharedString,
    cx: &App,
) -> Composer {
    let (change, submit) = (draft.clone(), draft.clone());
    Composer::new(
        id,
        ComposerProps {
            value: draft.read(cx).clone(),
            placeholder,
            ..ComposerProps::default()
        },
    )
    .handlers(ComposerHandlers {
        on_change: Some(Rc::new(move |next, window, cx| {
            change.update(cx, |draft, _| *draft = next);
            window.refresh();
        })),
        on_submit: Some(Rc::new(move |_, window, cx| {
            submit.update(cx, |draft, _| *draft = SharedString::default());
            window.refresh();
        })),
        ..ComposerHandlers::default()
    })
}

/// `HomeAsk`: ideas over the composer. `computer` null is a home that isn't the person's own computer: no chat on no
/// project, so it starts in a project.
fn ask(props: &Props, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let id = props.id();
    let computer = match props.raw("computer") {
        Some(_) => props.str("computer").map(|name| name.to_owned().into()),
        None => Some(SharedString::from("This Mac")),
    };
    let projects: Vec<PlacePickProject> = fixture_of("home/home", "PROJECT_LIST");
    let first = projects.first().map(|one| one.id.clone());
    let start = if computer.is_none() { first } else { None };
    let place = window.use_keyed_state((id.clone(), "place"), cx, |_, _| start);
    let draft = window.use_keyed_state((id.clone(), "draft"), cx, |_, _| SharedString::default());
    let chosen = place.read(cx).clone();
    let project = projects
        .iter()
        .find(|one| Some(&one.id) == chosen.as_ref())
        .map(|one| one.project.name.clone());
    let ideas = Ideas::new(
        (id.clone(), "ideas"),
        IdeasProps {
            ideas: fixture_of(
                "home/ideas",
                match project {
                    None => "IDEAS_ON_THIS_MAC",
                    Some(_) => "IDEAS_IN_A_PROJECT",
                },
            ),
            resting: draft.read(cx).is_empty(),
            start: Some(props.f32("start").unwrap_or(0.) as usize),
            ..IdeasProps::default()
        },
    )
    .on_take({
        let draft = draft.clone();
        move |idea, window, cx| {
            draft.update(cx, |draft, _| *draft = as_asked(idea));
            window.refresh();
        }
    });
    let picker = Pickers::new()
        .child(
            PlacePick::new(
                (id.clone(), "place-pick"),
                PlacePickProps {
                    value: chosen,
                    projects,
                    computer,
                },
            )
            .on_change(move |next, window, cx| {
                place.update(cx, |place, _| *place = next);
                window.refresh();
            }),
        )
        .child(chat_pick(
            (id.clone(), "chat").into(),
            Opens::Below,
            window,
            cx,
        ));
    let placeholder = match project {
        None => "Ask anything".into(),
        Some(name) => format!("Ask anything in {name}").into(),
    };
    let composer = composer((id, "composer").into(), draft, placeholder, cx).picker(picker);
    vec![ideas.into_any_element(), composer.into_any_element()]
}

/// `ChatOpen`: a chat open, as the window draws one in the home's middle: its thread, and its composer under it.
fn chat_open(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let draft = window.use_keyed_state((id.clone(), "draft"), cx, |_, _| SharedString::default());
    let pick = chat_pick((id.clone(), "chat").into(), Opens::Above, window, cx);
    let composer = composer(
        (id.clone(), "composer").into(),
        draft,
        "Ask Althar".into(),
        cx,
    )
    .picker(pick);
    let you = You::new((id.clone(), "you"))
        .at("10:12")
        .said("Why is my Mac slow since this morning?");
    let turn = Turn::model((id.clone(), "turn"), fixture_of("world/models", "OPUS"))
        .at("10:14")
        .held([
            Held::El(prose(false).text(
                "Two things stand out. Spotlight is indexing a 140 GB folder of build output, and a Docker container left running since Friday holds 6 GB of memory. Stopping the container frees most of it at once; excluding the folder from Spotlight stops the indexing for good.",
            )),
            Held::El(prose(false).text(
                "Shall I stop the container and add the folder to Spotlight’s privacy list?",
            )),
        ]);
    let thread = Thread::new((id.clone(), "thread"), "Why is my Mac slow")
        .held([Held::part(you, window, cx), Held::part(turn, window, cx)]);
    TaskFace::new((id, "face"))
        .composer(composer)
        .held([Held::part(thread, window, cx)])
        .into_any_element()
}
