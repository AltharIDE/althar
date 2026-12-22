//! `screens/Welcome`: the first thing Althar shows, before there is a project: one card, the same size on every step, with
//! a track of its steps along its head.
//!
//! It opens on a short tour, a page for each of what is new here, each playing a scene made of the real components
//! ([`scenes`]). Skip leaves the tour for the setup; once the tour has been seen it is left out. Then the setup, one
//! thing a step: the agents on this computer and those it could have; the first project; what other tools left in its
//! folders, where they left anything; where its code is; and a tracker. The project is made on its step, so the last steps
//! know where its code is; the last step opens it.
//!
//! Return presses the step's main button, which takes the focus as each step arrives; on the project's, the field that
//! finds a repository takes it ([`Welcome::find`]), and Return ticks what it found. The arrows walk the tour. With
//! reduced motion, or `still`, every scene arrives finished.
//!
//! - The step is the consumer's to keep ([`Welcome::on_step_change`]): the web's uncontrolled `defaultStep` is not here.
//! - `.field`'s `mask-image` isn't drawn by the engine: the ground is drawn over the light by what the mask lets go of
//!   ([`veil`]), which on a plain ground is the same picture. The dots of `.frame` are drawn as `radial-gradient` has them.
//! - The scenes are `aria-hidden` and `inert` on the web; GPUI can't leave a subtree out of the tree, so their parts are in
//!   it. Station's pencil sketch isn't drawn ([`station`]).

mod demo;
mod scenes;
mod station;

use std::{cell::Cell, path::PathBuf, rc::Rc};

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _, Live},
    control::focus_handle,
    css::{El, Module, el},
    dom::{drag_over::takes_files, focus_quietly},
    foundations::{
        BrandMark, HalftoneMark, Light, LightMotion,
        device::device,
        keys, mod_key,
        vocabulary::{RuntimeState, TaskStatus},
    },
    motion::reduced_motion,
    observe::Observe as _,
    primitives::{
        Button, ButtonSize, ButtonVariant, Field, Heading, HeadingLevel, LinkButton, Placement,
        Problem, Skeleton, StepTrack, Tooltip, VisuallyHidden, after_frame, track_of,
    },
    theme::colour,
};
use althar_kit_setup::{
    AgentsAway, RuntimeEntry, Runtimes,
    repository_pick::{RepositoryChoice, RepositoryPick, RepositoryPickProps},
};
use althar_words::{
    types::{KitScreensWelcomeOn, WelcomePageText, WelcomeText},
    words,
};
use gpui_kit::{
    AnyElement, App, ElementId, ExternalPaths, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Window, canvas, div, linear_color_stop, linear_gradient,
    prelude::FluentBuilder as _, px, relative,
};
use serde::Deserialize;

static STYLES: Module = Module::new("screens/Welcome/Welcome.module.css");

/// Where the welcome is: the tour's four pages, then the setup's steps, bringing in other tools' work only where it found
/// some.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WelcomeStep {
    Projects,
    Coordinator,
    Makers,
    Review,
    Agents,
    Project,
    Bring,
    Code,
    Issues,
}

const TOUR: [WelcomeStep; 4] = [
    WelcomeStep::Projects,
    WelcomeStep::Coordinator,
    WelcomeStep::Makers,
    WelcomeStep::Review,
];

impl WelcomeStep {
    pub fn as_str(self) -> &'static str {
        match self {
            WelcomeStep::Projects => "projects",
            WelcomeStep::Coordinator => "coordinator",
            WelcomeStep::Makers => "makers",
            WelcomeStep::Review => "review",
            WelcomeStep::Agents => "agents",
            WelcomeStep::Project => "project",
            WelcomeStep::Bring => "bring",
            WelcomeStep::Code => "code",
            WelcomeStep::Issues => "issues",
        }
    }

    /// Whether it is a page of the tour.
    pub fn touring(self) -> bool {
        TOUR.contains(&self)
    }
}

/// The welcome's words, on this computer, with the keys this system has.
pub fn welcome_text() -> WelcomeText {
    words().kit.screens.welcome(&KitScreensWelcomeOn {
        this: device().this,
        make_kbd: &mod_key(keys().r#return),
    })
}

/// The step's label on the track, its title, and its line.
fn page(t: &WelcomeText, step: WelcomeStep) -> (&str, &str, &str) {
    fn of(page: &WelcomePageText) -> (&str, &str, &str) {
        (&page.label, &page.title, &page.body)
    }
    match step {
        WelcomeStep::Projects => of(&t.tour.projects),
        WelcomeStep::Coordinator => of(&t.tour.coordinator),
        WelcomeStep::Makers => of(&t.tour.makers),
        WelcomeStep::Review => of(&t.tour.review),
        WelcomeStep::Agents => (&t.agents.label, &t.agents.title, &t.agents.line),
        WelcomeStep::Project => (&t.project.label, &t.project.title, &t.project.line),
        WelcomeStep::Bring => (&t.bring.label, &t.bring.title, &t.bring.line),
        WelcomeStep::Code => (&t.code.label, &t.code.title, &t.code.line),
        WelcomeStep::Issues => (&t.issues.label, &t.issues.title, &t.issues.line),
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type ById = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type OnStep = Rc<dyn Fn(WelcomeStep, &mut Window, &mut App)>;
type OnDrop = Rc<dyn Fn(&[PathBuf], &mut Window, &mut App)>;

/// What the welcome shows, beside its slots and its handlers.
#[derive(Default)]
pub struct WelcomeProps {
    /// The tour has been seen: the welcome starts at the agents, and its track leaves the tour out.
    pub toured: bool,
    /// Every agent Althar runs, as each answered; none while they are still being asked. Their marks are the makers'
    /// page's too.
    pub runtimes: Option<Vec<RuntimeEntry>>,
    /// The repositories found, and any added; none while they are still being looked for.
    pub repositories: Option<Vec<RepositoryChoice>>,
    /// The repositories ticked, by id.
    pub picked: Vec<SharedString>,
    /// The name shows before anything is picked: for a way the project is named first, such as a new repository named
    /// after it.
    pub naming: bool,
    /// The project's name as it stands.
    pub name: SharedString,
    pub creating: bool,
    /// The project is made: the welcome goes on to its code, and the steps before can't be gone back to.
    pub made: bool,
    /// A code host is connected: the code's step goes on with Continue, not Not now.
    pub host_connected: bool,
    /// Every scene arrives finished: for stills. Reduced motion does the same.
    pub still: bool,
}

/// What went wrong, said on the step it belongs to: the agents', or the project's.
pub struct WelcomeError {
    pub step: WelcomeStep,
    pub said: SharedString,
}

/// After the project is made: what other tools left in its folders, to bring in, with its main button.
pub struct WelcomeBring {
    pub content: AnyElement,
    /// What its button says, with something ticked; none where nothing is.
    pub go: Option<SharedString>,
    pub on_go: Then,
}

/// The first run: a short tour of what Althar does, then the agents, the first project, its code host and a tracker.
#[derive(IntoElement)]
pub struct Welcome {
    id: ElementId,
    step: WelcomeStep,
    props: WelcomeProps,
    error: Option<WelcomeError>,
    project: Option<AnyElement>,
    bring: Option<WelcomeBring>,
    hosts: Option<AnyElement>,
    trackers: Option<AnyElement>,
    foot: Option<AnyElement>,
    find: Option<Rc<Cell<bool>>>,
    on_step_change: Option<OnStep>,
    on_toured: Option<Then>,
    on_sign_in: Option<ById>,
    on_cancel: Option<ById>,
    on_check: Option<ById>,
    on_help: Option<ById>,
    on_install: Option<ById>,
    on_pick: Option<ById>,
    on_add: Option<Then>,
    on_drop: Option<OnDrop>,
    on_name_change: Option<ById>,
    on_create: Option<Then>,
    on_recheck: Option<Then>,
    on_open: Option<Then>,
    style: StyleRefinement,
}

impl Welcome {
    pub fn new(id: impl Into<ElementId>, step: WelcomeStep, props: WelcomeProps) -> Welcome {
        Welcome {
            id: id.into(),
            step,
            props,
            error: None,
            project: None,
            bring: None,
            hosts: None,
            trackers: None,
            foot: None,
            find: None,
            on_step_change: None,
            on_toured: None,
            on_sign_in: None,
            on_cancel: None,
            on_check: None,
            on_help: None,
            on_install: None,
            on_pick: None,
            on_add: None,
            on_drop: None,
            on_name_change: None,
            on_create: None,
            on_recheck: None,
            on_open: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn error(mut self, error: WelcomeError) -> Welcome {
        self.error = Some(error);
        self
    }

    /// In place of the repositories found: the consumer's own way of choosing where the first project's code comes from,
    /// such as a clone. Make still waits on something picked, and the name shows once it is.
    pub fn project(mut self, project: impl IntoElement) -> Welcome {
        self.project = Some(project.into_any_element());
        self
    }

    /// Without it, as where nothing was found, the step is left out.
    pub fn bring(mut self, bring: WelcomeBring) -> Welcome {
        self.bring = Some(bring);
        self
    }

    /// Where its code is: the code hosts, to connect one. Without it, as for a clone that came from its host, the step is
    /// left out.
    pub fn hosts(mut self, hosts: impl IntoElement) -> Welcome {
        self.hosts = Some(hosts.into_any_element());
        self
    }

    /// The trackers, to connect one, the same way. Without them, where none can be connected, there is no step for issues.
    pub fn trackers(mut self, trackers: impl IntoElement) -> Welcome {
        self.trackers = Some(trackers.into_any_element());
        self
    }

    /// One quiet line in the card's foot on the agents' step, such as crash reports with their switch.
    pub fn foot(mut self, foot: impl IntoElement) -> Welcome {
        self.foot = Some(foot.into_any_element());
        self
    }

    /// Set as the project's step arrives, for the field in the consumer's `project` that finds a repository to take the
    /// focus (`RepositoryPick::focus_when`).
    pub fn find(mut self, find: Rc<Cell<bool>>) -> Welcome {
        self.find = Some(find);
        self
    }

    pub fn on_step_change(
        mut self,
        on: impl Fn(WelcomeStep, &mut Window, &mut App) + 'static,
    ) -> Welcome {
        self.on_step_change = Some(Rc::new(on));
        self
    }

    /// Folders dropped on the window, on the project's step. Without it, a drop does nothing.
    pub fn on_drop(mut self, on: impl Fn(&[PathBuf], &mut Window, &mut App) + 'static) -> Welcome {
        self.on_drop = Some(Rc::new(on));
        self
    }
}

/// The handlers that only call back.
macro_rules! then {
    ($($(#[$doc:meta])* $name:ident),+ $(,)?) => {
        impl Welcome {
            $($(#[$doc])* pub fn $name(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Welcome {
                self.$name = Some(Rc::new(on));
                self
            })+
        }
    };
}
/// The handlers that call back with an agent's id, a repository's, or a name.
macro_rules! by_id {
    ($($(#[$doc:meta])* $name:ident),+ $(,)?) => {
        impl Welcome {
            $($(#[$doc])* pub fn $name(
                mut self,
                on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
            ) -> Welcome {
                self.$name = Some(Rc::new(on));
                self
            })+
        }
    };
}
then! {
    /// The tour is over, finished or skipped.
    on_toured,
    /// Asks for a folder to add.
    on_add,
    /// Makes the project of what is ticked.
    on_create,
    /// Asks the agents again, after their list couldn't be read: beside the agents' error.
    on_recheck,
    /// Opens the project, on the last step.
    on_open,
}
by_id! {
    /// Opens an agent's own sign-in.
    on_sign_in,
    /// Stops waiting on a sign-in that was opened.
    on_cancel,
    /// Looks again, after installing or updating.
    on_check,
    /// Opens the agent's own instructions, to install or update it.
    on_help,
    /// Downloads a missing agent Althar can fetch.
    on_install,
    /// Ticks a repository, or unticks it.
    on_pick,
    /// The project's name, as it is typed.
    on_name_change,
}

impl Styled for Welcome {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A step's main button: what it says, and what it does.
struct Main {
    label: String,
    act: Then,
    /// The lesser choice: going on without what the step offers.
    quiet: bool,
    busy: bool,
    kbd: Option<String>,
}

impl Main {
    fn new(label: impl Into<String>, act: &Then) -> Main {
        Main {
            label: label.into(),
            act: act.clone(),
            quiet: false,
            busy: false,
            kbd: None,
        }
    }

    fn quiet(self) -> Main {
        Main {
            quiet: true,
            ..self
        }
    }
}

/// What it keeps between frames.
#[derive(Default)]
struct Kept {
    /// The step whose main button took the focus.
    arrived: Option<WelcomeStep>,
    /// Make was pressed with nothing ticked.
    nothing: bool,
    /// Files are held over it.
    over: bool,
    /// Made, it went on from the project's step.
    went_on: bool,
}

fn sub(id: &ElementId, name: &'static str) -> ElementId {
    (id.clone(), name).into()
}

fn call(on: &Option<Then>) -> Then {
    on.clone().unwrap_or_else(|| Rc::new(|_, _| {}))
}

impl RenderOnce for Welcome {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = welcome_text();
        let id = self.id.clone();
        let p = self.props;
        let mut steps: Vec<WelcomeStep> = if p.toured { Vec::new() } else { TOUR.to_vec() };
        steps.extend([WelcomeStep::Agents, WelcomeStep::Project]);
        steps.extend(self.bring.is_some().then_some(WelcomeStep::Bring));
        steps.extend(self.hosts.is_some().then_some(WelcomeStep::Code));
        steps.extend(self.trackers.is_some().then_some(WelcomeStep::Issues));
        let at = steps.iter().position(|one| *one == self.step).unwrap_or(0);
        let step = steps[at];
        let after = steps.get(at + 1).copied();
        let last = after.is_none();
        let touring = step.touring();
        let instant = p.still || reduced_motion(cx);

        let kept = window.use_keyed_state(sub(&id, "kept"), cx, |_, _| Kept::default());

        let go: OnStep = {
            let (on_toured, on_step, kept) = (
                self.on_toured.clone(),
                self.on_step_change.clone(),
                kept.clone(),
            );
            Rc::new(move |to, window, cx| {
                if step.touring()
                    && !to.touring()
                    && let Some(on_toured) = &on_toured
                {
                    on_toured(window, cx);
                }
                kept.update(cx, |kept, _| kept.nothing = false);
                if let Some(on_step) = &on_step {
                    on_step(to, window, cx);
                }
                window.refresh();
            })
        };
        let next: Then = {
            let go = go.clone();
            Rc::new(move |window, cx| {
                if let Some(to) = after {
                    go(to, window, cx);
                }
            })
        };
        // Once the project is made, the steps up to it are done with.
        let project_at = steps.iter().position(|one| *one == WelcomeStep::Project);
        let previous = at
            .checked_sub(1)
            .filter(|before| !(p.made && Some(*before) <= project_at))
            .map(|before| steps[before]);

        // Made, the welcome goes on to where its code is, or to its issues where it came from its host.
        if p.made
            && step == WelcomeStep::Project
            && let (Some(after), false) = (after, kept.read(cx).went_on)
        {
            kept.update(cx, |kept, _| kept.went_on = true);
            if let Some(on_step) = self.on_step_change.clone() {
                after_frame(window, cx, move |window, cx| on_step(after, window, cx));
            }
        }

        // Each step's main button takes the focus as the step arrives, so Return goes on; the project's step is about
        // finding a repository, so its field takes it, where there are any to find.
        let primary = focus_handle(&sub(&id, "primary"), window, cx);
        let find = self.find.unwrap_or_default();
        if kept.read(cx).arrived != Some(step) {
            kept.update(cx, |kept, _| kept.arrived = Some(step));
            find.set(step == WelcomeStep::Project);
            let primary = primary.clone();
            after_frame(window, cx, move |window, cx| {
                focus_quietly(&primary, None, window, cx);
            });
        }

        let over = kept.read(cx).over && cx.has_active_drag();
        // Said only while nothing is ticked: a folder added, ticked, answers it.
        let nothing = kept.read(cx).nothing && p.picked.is_empty();
        let ready = p
            .runtimes
            .iter()
            .flatten()
            .filter(|one| one.state == RuntimeState::Ready)
            .count();
        let said = self
            .error
            .filter(|error| error.step == step)
            .map(|error| error.said);
        let problem = |said: SharedString, banner: bool| {
            let mut problem = Problem::new(sub(&id, "problem"), said).banner(banner);
            if step == WelcomeStep::Agents
                && let Some(on) = self.on_recheck.clone()
            {
                problem = problem.action(
                    Button::new(sub(&id, "recheck"), t.agents.retry.clone())
                        .size(ButtonSize::Small)
                        .on_click(move |_, window, cx| on(window, cx)),
                );
            }
            problem
        };
        let make: Then = {
            let (kept, on_create) = (kept.clone(), call(&self.on_create));
            let empty = p.picked.is_empty();
            Rc::new(move |window, cx| {
                kept.update(cx, |kept, _| kept.nothing = empty);
                window.refresh();
                if !empty {
                    on_create(window, cx);
                }
            })
        };
        let bringing = self
            .bring
            .as_ref()
            .and_then(|bring| Some((bring.go.clone()?, bring.on_go.clone())));
        let main = {
            let on_open = call(&self.on_open);
            let named = match p.name.trim() {
                "" => t.issues.the_project.as_str(),
                name => name,
            };
            let open = || Main::new(t.issues.open(named), &on_open);
            match step {
                WelcomeStep::Projects | WelcomeStep::Coordinator | WelcomeStep::Makers => {
                    Main::new(t.next.clone(), &next)
                }
                WelcomeStep::Review => Main::new(t.set_up.clone(), &next),
                WelcomeStep::Agents if ready > 0 => Main::new(t.agents.go.clone(), &next),
                WelcomeStep::Agents => Main::new(t.agents.without.clone(), &next).quiet(),
                // Made, with no step after it, as a clone with no tracker to connect: it opens.
                WelcomeStep::Project if p.made && last => open(),
                WelcomeStep::Project => Main {
                    busy: p.creating,
                    kbd: Some(t.project.make_kbd.clone()),
                    ..Main::new(t.project.make.clone(), &make)
                },
                WelcomeStep::Bring => match bringing {
                    None if last => open(),
                    None => Main::new(t.bring.not_now.clone(), &next).quiet(),
                    Some((label, on_go)) => {
                        let then = if last { on_open.clone() } else { next.clone() };
                        let act: Then = Rc::new(move |window, cx| {
                            on_go(window, cx);
                            then(window, cx);
                        });
                        Main::new(label.to_string(), &act)
                    }
                },
                WelcomeStep::Code if last => open(),
                WelcomeStep::Code if p.host_connected => Main::new(t.code.go.clone(), &next),
                WelcomeStep::Code => Main::new(t.code.not_now.clone(), &next).quiet(),
                WelcomeStep::Issues => open(),
            }
        };
        let (_, title, line) = page(&t, step);
        let title = if step == WelcomeStep::Project && over {
            t.project.over.as_str()
        } else {
            title
        };
        let title: SharedString = title.to_owned().into();

        // The card's head: the brand, the track, and Skip or the room it takes.
        let labels: Vec<&str> = steps.iter().map(|one| page(&t, *one).0).collect();
        let mut head = el(&STYLES, "head")
            .tag("header")
            .child(
                el(&STYLES, "brand")
                    .tag("span")
                    .element(HalftoneMark::new(sub(&id, "mark")).size(26.).rise(false))
                    .text(t.name.clone()),
            )
            .element(
                StepTrack::new(sub(&id, "track"), track_of(&labels, at, at, false))
                    .status(TaskStatus::Running)
                    .labels(true)
                    .class(&STYLES, "track"),
            );
        head = if touring {
            let go = go.clone();
            head.element(
                LinkButton::new(sub(&id, "skip"), t.skip.clone())
                    .class(&STYLES, "skip")
                    .on_click(move |_, window, cx| go(WelcomeStep::Agents, window, cx)),
            )
        } else {
            head.child(el(&STYLES, "skip").tag("span").attr("aria-hidden", "true"))
        };

        // The step.
        let body_id: ElementId = (id.clone(), format!("body-{}", step.as_str())).into();
        let mut said_words = el(&STYLES, "words")
            .child(el(&STYLES, "title").tag("h1").styling(Heading::new(
                sub(&id, "title"),
                HeadingLevel::H1,
                title.clone(),
            )))
            .child(el(&STYLES, "line").tag("p").text(line.to_owned()));
        if step == WelcomeStep::Makers {
            said_words = said_words.child(makers(&id, p.runtimes.as_deref(), &t.makers));
        }
        let mut body = el(&STYLES, "body")
            .on(div().id(body_id.clone()).overflow_y_scroll())
            .when(!instant, |body| body.class(&STYLES, "arrive"))
            .child(said_words);
        if touring {
            body = body.child(scene_fit(&body_id, step, instant, window, cx));
        }
        match step {
            WelcomeStep::Agents => match p.runtimes {
                None => {
                    body = body.child(
                        el(&STYLES, "waiting")
                            .on(div()
                                .id(sub(&id, "asking"))
                                .role(Role::Group)
                                .aria_label(t.agents.asking.clone()))
                            .finish(|waiting| {
                                waiting
                                    .aria(Aria {
                                        busy: true,
                                        ..Aria::default()
                                    })
                                    .observe()
                                    .into_any_element()
                            })
                            .element(Skeleton::new(sub(&id, "asking-1")).height(36.))
                            .element(Skeleton::new(sub(&id, "asking-2")).height(36.))
                            .element(Skeleton::new(sub(&id, "asking-3")).height(36.)),
                    );
                    if let Some(said) = said {
                        body = body.element(problem(said, false));
                    }
                }
                Some(runtimes) => {
                    // On this computer, a row each, with who it is signed in as; the others, quieter, a tile each.
                    let (away, here): (Vec<_>, Vec<_>) =
                        runtimes.into_iter().partition(|one: &RuntimeEntry| {
                            matches!(one.state, RuntimeState::Missing | RuntimeState::Installing)
                        });
                    // With none here and an error, it isn't that none were found: the error stands where they would be,
                    // with the way to ask again.
                    let unread = here.is_empty();
                    let mut section = el(&STYLES, "here")
                        .tag("section")
                        .on(div()
                            .id(sub(&id, "here"))
                            .role(Role::Region)
                            .aria_label(t.agents.here.clone()))
                        .observed()
                        .child(el(&STYLES, "section").tag("h2").styling(Heading::new(
                            sub(&id, "here-title"),
                            HeadingLevel::H2,
                            t.agents.here.clone(),
                        )));
                    let mut below = None;
                    if !here.is_empty() {
                        section = section.element(rows(
                            Runtimes::new(sub(&id, "agents"), t.agents.list.clone(), here),
                            [
                                &self.on_sign_in,
                                &self.on_cancel,
                                &self.on_check,
                                &self.on_help,
                                &self.on_install,
                            ],
                        ));
                        below = said;
                    } else if let (true, Some(said)) = (unread, said) {
                        section = section.element(problem(said, true));
                    } else {
                        section =
                            section.child(el(&STYLES, "none").tag("p").text(if away.is_empty() {
                                t.agents.none_at_all.clone()
                            } else {
                                t.agents.none_here.clone()
                            }));
                    }
                    let mut tiles = AgentsAway::new(sub(&id, "away"), away);
                    if let Some(on) = self.on_install.clone() {
                        tiles = tiles.on_install(move |id, window, cx| on(id, window, cx));
                    }
                    if let Some(on) = self.on_help.clone() {
                        tiles = tiles.on_help(move |id, window, cx| on(id, window, cx));
                    }
                    body = body.child(el(&STYLES, "agents").child(section).element(tiles));
                    if let Some(said) = below {
                        body = body.element(problem(said, false));
                    }
                }
            },
            WelcomeStep::Project => {
                body = body.element(match self.project {
                    Some(project) => project,
                    None => {
                        let mut pick = RepositoryPick::new(sub(&id, "repositories"))
                            .props(RepositoryPickProps {
                                repositories: p.repositories,
                                picked: p.picked.clone(),
                                ..RepositoryPickProps::default()
                            })
                            .focus_when(find);
                        if let Some(on) = self.on_pick.clone() {
                            pick = pick.on_pick(move |id, window, cx| on(id, window, cx));
                        }
                        if let Some(on) = self.on_add.clone() {
                            pick = pick.on_add(move |window, cx| on(window, cx));
                        }
                        pick.into_any_element()
                    }
                });
                if nothing {
                    body =
                        body.element(Problem::new(sub(&id, "nothing"), t.project.nothing.clone()));
                }
                if !p.picked.is_empty() || p.naming {
                    let label = SharedString::from(t.project.name.clone());
                    body = body.child(
                        el(&STYLES, "named")
                            .child(el(&STYLES, "namedLabel").tag("label").text(label.clone()))
                            .element(NameField {
                                id: id.clone(),
                                label,
                                name: p.name.clone(),
                                on_change: self.on_name_change.clone(),
                            }),
                    );
                }
                if let Some(said) = said {
                    body = body.element(problem(said, false));
                }
            }
            WelcomeStep::Bring => {
                if let Some(bring) = self.bring {
                    body = body.element(bring.content);
                }
            }
            WelcomeStep::Code => {
                if let Some(hosts) = self.hosts {
                    body = body.element(hosts);
                }
            }
            WelcomeStep::Issues => {
                if let Some(trackers) = self.trackers {
                    body = body.element(trackers);
                }
            }
            _ => {}
        }

        // The foot: Back, a quiet line, and the step's main button.
        let mut foot = el(&STYLES, "foot").tag("footer");
        if let Some(previous) = previous {
            let go = go.clone();
            foot = foot.element(
                LinkButton::new(sub(&id, "back"), t.back.clone())
                    .on_click(move |_, window, cx| go(previous, window, cx)),
            );
        }
        if step == WelcomeStep::Agents
            && let Some(line) = self.foot
        {
            foot = foot.child(el(&STYLES, "footLine").element(line));
        }
        let act = main.act;
        let mut button = Button::new(sub(&id, "primary"), main.label)
            .variant(if main.quiet {
                ButtonVariant::Default
            } else {
                ButtonVariant::Signal
            })
            .busy(main.busy)
            .track_focus(&primary)
            .on_click(move |_, window, cx| act(window, cx));
        if let Some(kbd) = main.kbd {
            button = button.kbd(kbd);
        }
        foot = foot.child(el(&STYLES, "grow").tag("span")).element(button);

        // The arrows walk the tour while focus is in the welcome.
        let (left, right) = (at.checked_sub(1).map(|at| steps[at]), after);
        let arrows = go.clone();
        let mut root = div().id(id.clone()).when(touring, |root| {
            root.on_key_down(move |event, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let to = match event.keystroke.key.as_str() {
                    "right" => right,
                    "left" => left,
                    _ => None,
                };
                if let Some(to) = to {
                    arrows(to, window, cx);
                    cx.stop_propagation();
                }
            })
        });
        if let (WelcomeStep::Project, Some(on_drop)) = (step, self.on_drop) {
            let (held, dropped) = (kept.clone(), kept.clone());
            root = takes_files(
                root.on_drag_move::<ExternalPaths>(move |event, window, cx| {
                    let inside = event.bounds.contains(&event.event.position);
                    if held.read(cx).over != inside {
                        held.update(cx, |kept, _| kept.over = inside);
                        window.refresh();
                    }
                }),
                Some(
                    move |paths: &[PathBuf], window: &mut Window, cx: &mut App| {
                        dropped.update(cx, |kept, _| kept.over = false);
                        on_drop(paths, window, cx);
                    },
                ),
            );
        }
        let arrived = t.arrived((at + 1) as f64, steps.len() as f64, &title);
        el(&STYLES, "welcome")
            .when(over, |root| root.class(&STYLES, "over"))
            .on(root)
            .refine(&self.style)
            .child(
                el(&STYLES, "field").attr("aria-hidden", "true").element(
                    Light::new(sub(&id, "light"))
                        .height(0.5)
                        .motion(if instant {
                            LightMotion::Still
                        } else {
                            LightMotion::Drift
                        }),
                ),
            )
            .element(veil(cx))
            .child(
                el(&STYLES, "card")
                    .tag("section")
                    .on(div()
                        .id(sub(&id, "card"))
                        .role(Role::Region)
                        .aria_label(title))
                    .observed()
                    .child(head)
                    .child(body)
                    .child(foot)
                    .element(
                        div()
                            .id(sub(&id, "arrived"))
                            .aria(Aria {
                                live: Some(Live::Polite),
                                ..Aria::default()
                            })
                            .child(VisuallyHidden::new(arrived)),
                    ),
            )
    }
}

/// The agents' rows with what each may do.
fn rows(mut rows: Runtimes, on: [&Option<ById>; 5]) -> Runtimes {
    let [sign_in, cancel, check, help, install] = on;
    if let Some(on) = sign_in.clone() {
        rows = rows.on_sign_in(move |id, window, cx| on(id, window, cx));
    }
    if let Some(on) = cancel.clone() {
        rows = rows.on_cancel(move |id, window, cx| on(id, window, cx));
    }
    if let Some(on) = check.clone() {
        rows = rows.on_check(move |id, window, cx| on(id, window, cx));
    }
    if let Some(on) = help.clone() {
        rows = rows.on_help(move |id, window, cx| on(id, window, cx));
    }
    if let Some(on) = install.clone() {
        rows = rows.on_install(move |id, window, cx| on(id, window, cx));
    }
    rows
}

/// The project's name, in a field that takes what the consumer changes it to. A part of its own with nothing between it
/// and its field, so the line it sets is the one the field draws ([`Field::state`]).
#[derive(IntoElement)]
struct NameField {
    id: ElementId,
    label: SharedString,
    name: SharedString,
    on_change: Option<ById>,
}

impl RenderOnce for NameField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let field_id = sub(&self.id, "name");
        let shown =
            window.use_keyed_state(sub(&self.id, "name-shown"), cx, |_, _| None::<SharedString>);
        if shown.read(cx).as_ref() != Some(&self.name) {
            shown.update(cx, |shown, _| *shown = Some(self.name.clone()));
            let line = Field::state(field_id.clone(), window, cx);
            if line.read(cx).value() != self.name {
                line.update(cx, |line, cx| line.set_value(self.name, window, cx));
            }
        }
        let mut field = Field::new(field_id).aria_label(self.label.to_string());
        if let Some(on) = self.on_change {
            field = field.on_change(move |name, window, cx| on(name, window, cx));
        }
        field
    }
}

/// Every agent Althar runs, a mark each, as the runtime lists them, its name on hover and read out. Its line is held while
/// the agents are still asked, so the page doesn't move when they answer.
fn makers(id: &ElementId, runtimes: Option<&[RuntimeEntry]>, label: &str) -> El {
    el(&STYLES, "makers")
        .tag("ul")
        .on(div()
            .id(sub(id, "makers"))
            .role(Role::List)
            .aria_label(label.to_owned()))
        .observed()
        .children(runtimes.into_iter().flatten().map(|one| {
            let mark_id: ElementId = (sub(id, "maker"), one.id.clone()).into();
            let mark = el(&STYLES, "maker")
                .tag("span")
                .on(div()
                    .id(mark_id.clone())
                    .role(Role::Image)
                    .aria_label(one.name.clone()))
                .observed();
            let mark = match one.brand {
                Some(brand) => mark.element(BrandMark::new(brand).size(18.)),
                None => mark.child(el(&STYLES, "makerName").tag("span").text(one.name.clone())),
            };
            El::new().tag("li").element(
                Tooltip::new((mark_id, "tip"), mark.into_any_element(), one.name.clone())
                    .placement(Placement::Below),
            )
        }))
}

/// The ground over the light, by what `.field`'s mask lets go of: all of it down to a fifth of the way, 60% at 55%, and
/// none at its foot.
pub(crate) fn veil(cx: &App) -> AnyElement {
    let ground = colour(cx.theme().tokens.n_2);
    let part = |share: f32, from: f32, to: f32| {
        div()
            .w_full()
            .h(relative(share))
            .flex_none()
            .bg(linear_gradient(
                180.,
                linear_color_stop(ground.opacity(from), 0.),
                linear_color_stop(ground.opacity(to), 1.),
            ))
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .flex_col()
        .child(part(0.2, 1., 1.))
        .child(part(0.35, 1., 0.6))
        .child(part(0.45, 0.6, 0.))
        .into_any_element()
}

/// Room round a scene, so it never meets its frame's edge.
const PAD: f32 = 12.;

/// A scene, playing, as large as its frame lets it be and never larger than itself, on the drafting table's dots.
fn scene_fit(
    id: &ElementId,
    step: WelcomeStep,
    instant: bool,
    window: &mut Window,
    cx: &mut App,
) -> El {
    #[derive(Clone, Copy, Default, PartialEq)]
    struct Fit {
        room: (f32, f32),
        scene: (f32, f32),
    }
    let fit = window.use_keyed_state(sub(id, "fit"), cx, |_, _| Fit::default());
    let Fit { room, scene } = *fit.read(cx);
    let measured = room.0 > 0. && scene.0 > 0.;
    let scale = if measured {
        ((room.0 - PAD * 2.) / scene.0)
            .min((room.1 - PAD * 2.) / scene.1)
            .min(1.)
    } else {
        1.
    };
    // What is laid out is heard as it is, and the next frame drawn to it where it changed.
    let hears = |set: fn(&mut Fit, (f32, f32))| {
        let fit = fit.clone();
        canvas(
            move |bounds, window, cx| {
                let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let mut now = *fit.read(cx);
                set(&mut now, size);
                if now != *fit.read(cx) {
                    fit.update(cx, |fit, _| *fit = now);
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    };
    let scene_id = sub(id, "scene");
    let drawn = match step {
        WelcomeStep::Projects => scenes::project(&scene_id, instant, window, cx),
        WelcomeStep::Coordinator => scenes::coordinator(&scene_id, instant, window, cx),
        WelcomeStep::Makers => scenes::makers(&scene_id, instant, window, cx),
        _ => scenes::review(&scene_id, instant, window, cx),
    };
    el(&STYLES, "frame")
        .attr("aria-hidden", "true")
        .element(dots(cx))
        .element(hears(|fit, size| fit.room = size))
        .child(
            el(&STYLES, "stage")
                .style("width", format!("{}px", scene.0))
                .style("height", format!("{}px", scene.1))
                .style("transform", format!("translate(-50%, -50%) scale({scale})"))
                .style("opacity", if measured { "1" } else { "0" })
                .child(station::station(drawn).element(hears(|fit, size| fit.scene = size))),
        )
}

/// The drafting table's dots: `radial-gradient(circle, var(--line-2) 0.8px, transparent 1.2px)` every 14px.
fn dots(cx: &App) -> AnyElement {
    let ink = colour(cx.theme().tokens.line_2);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let mut y = 7.;
            while y - 1. < f32::from(bounds.size.height) {
                let mut x = 7.;
                while x - 1. < f32::from(bounds.size.width) {
                    let at = bounds.origin + gpui_kit::point(px(x - 1.), px(y - 1.));
                    window.paint_quad(
                        gpui_kit::fill(
                            gpui_kit::Bounds::new(at, gpui_kit::size(px(2.), px(2.))),
                            ink,
                        )
                        .corner_radii(px(1.)),
                    );
                    x += 14.;
                }
                y += 14.;
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}
