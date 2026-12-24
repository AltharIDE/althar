//! `screens/ProjectRepositories`: a project's repositories, in its settings: what its tasks may change, and where their
//! work goes. The folders on this computer as modules fanning into the code hosts their work goes to, each opening the
//! repository's own page, under a heading with the ways to add one: a folder picked, or dropped anywhere on them, or a
//! repository cloned. The screen gives what chooses one to clone ([`ProjectRepositories::cloning`]), which opens under the
//! map as everything opens, and folds away as it is cloned or put away. With none, and none being read, one line says how
//! one gets here.

use std::{path::PathBuf, rc::Rc, time::Duration};

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    dom::drag_over::takes_files,
    foundations::IconName,
    motion::leave_behind::afterimage,
    observe::Observe as _,
    primitives::{Button, ButtonSize, ButtonVariant, Disclosure, Fold, HeadingLevel, Problem},
};
use althar_kit_setup::{
    Said, SettingGroup, SettingNote,
    repository_map::{RepositoryMap, RepositoryMapProps},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, ExternalPaths, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};

static STYLES: Module = Module::new("screens/ProjectRepositories/ProjectRepositories.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Named = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type OnDrop = Rc<dyn Fn(&[PathBuf], &mut Window, &mut App)>;

/// What draws a part, live and then still.
type Draws = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// How long the fold round what chose a clone takes to shut.
const FOLDED: Duration = Duration::from_millis(400);

/// A project's repositories, with the ways to add one.
#[derive(IntoElement)]
pub struct ProjectRepositories {
    id: ElementId,
    map: RepositoryMapProps,
    note: Option<Said>,
    cloning: Option<Draws>,
    adding: bool,
    place: Option<SharedString>,
    error: Option<SharedString>,
    heading_level: HeadingLevel,
    on_add: Option<Then>,
    on_drop: Option<OnDrop>,
    on_clone: Option<Then>,
    on_open: Option<Named>,
    on_connect: Option<Named>,
}

impl ProjectRepositories {
    pub fn new(id: impl Into<ElementId>, map: RepositoryMapProps) -> ProjectRepositories {
        ProjectRepositories {
            id: id.into(),
            map,
            note: None,
            cloning: None,
            adding: false,
            place: None,
            error: None,
            heading_level: HeadingLevel::H2,
            on_add: None,
            on_drop: None,
            on_clone: None,
            on_open: None,
            on_connect: None,
        }
    }

    /// What they are, under the heading's ⓘ.
    pub fn note(mut self, note: impl Into<Said>) -> ProjectRepositories {
        self.note = Some(note.into());
        self
    }

    /// What chooses a repository to clone and where it goes, under the map, while one is being chosen.
    /// Once it is put away, what it last was is drawn still as it folds.
    pub fn cloning(
        mut self,
        cloning: Option<impl Fn(&mut Window, &mut App) -> AnyElement + 'static>,
    ) -> ProjectRepositories {
        self.cloning = cloning.map(|draws| Rc::new(draws) as Draws);
        self
    }

    /// Where they are, inside a sentence, where that isn't this device.
    pub fn place(mut self, place: impl Into<SharedString>) -> ProjectRepositories {
        self.place = Some(place.into());
        self
    }

    /// A folder is being added.
    pub fn adding(mut self, adding: bool) -> ProjectRepositories {
        self.adding = adding;
        self
    }

    /// Why the last change didn't happen.
    pub fn error(mut self, error: Option<impl Into<SharedString>>) -> ProjectRepositories {
        self.error = error.map(Into::into);
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> ProjectRepositories {
        self.heading_level = level;
        self
    }

    /// Opens the system's folder picker. Without it, nothing is added here.
    pub fn on_add(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ProjectRepositories {
        self.on_add = Some(Rc::new(on));
        self
    }

    /// Folders dropped on them. Without it, a drop does nothing.
    pub fn on_drop(
        mut self,
        on: impl Fn(&[PathBuf], &mut Window, &mut App) + 'static,
    ) -> ProjectRepositories {
        self.on_drop = Some(Rc::new(on));
        self
    }

    /// Starts cloning one: the screen shows what chooses it. Without it, nothing is cloned here.
    pub fn on_clone(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ProjectRepositories {
        self.on_clone = Some(Rc::new(on));
        self
    }

    /// Opens a repository's own page.
    pub fn on_open(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectRepositories {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Connects a host, or signs in to it again.
    pub fn on_connect(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectRepositories {
        self.on_connect = Some(Rc::new(on));
        self
    }
}

fn sub(id: &ElementId, name: &'static str) -> ElementId {
    (id.clone(), name).into()
}

impl RenderOnce for ProjectRepositories {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.screens.project_repositories;
        let id = self.id;
        let held = window.use_keyed_state(sub(&id, "over"), cx, |_, _| false);
        let over = self.on_drop.is_some() && *held.read(cx) && cx.has_active_drag();
        let open = self.cloning.is_some();

        let mut group = SettingGroup::new(id.clone(), t.title)
            .heading_level(self.heading_level)
            .class(
                &STYLES,
                if over {
                    "repositories over"
                } else {
                    "repositories"
                },
            );
        if let Some(note) = self.note {
            group = group.note(note);
        }
        if self.on_add.is_some() || self.on_clone.is_some() {
            let mut action = El::new()
                .style("display", "flex")
                .style("align-items", "center")
                .style("gap", "8px");
            if over {
                action = action.child(
                    el(&STYLES, "drop")
                        .tag("span")
                        .id(sub(&id, "dropping"))
                        .finish(|host| {
                            host.aria(Aria {
                                live: Some(Live::Polite),
                                ..Aria::default()
                            })
                            .observe()
                            .into_any_element()
                        })
                        .text(t.dropping),
                );
            }
            if let Some(on) = self.on_add {
                action = action.element(
                    Button::new(sub(&id, "add"), t.add)
                        .variant(ButtonVariant::Quiet)
                        .size(ButtonSize::Small)
                        .icon(IconName::Plus)
                        .busy(self.adding)
                        .on_click(move |_, window, cx| on(window, cx)),
                );
            }
            if let Some(on) = self.on_clone.clone() {
                action = action.element(
                    Button::new(sub(&id, "clone"), t.clone)
                        .variant(ButtonVariant::Quiet)
                        .size(ButtonSize::Small)
                        .icon(IconName::Download)
                        .expanded(open)
                        .on_click(move |_, window, cx| on(window, cx)),
                );
            }
            group = group.action(action);
        }
        if let Some(error) = self.error {
            group = group.child(Problem::new(sub(&id, "error"), error));
        }

        let none = self.map.repositories.is_empty() && self.map.reading.is_empty();
        let mut body = el(&STYLES, "body");
        body = if none {
            body.element(SettingNote::new(if self.on_clone.is_some() {
                t.none_clone
            } else {
                t.none
            }))
        } else {
            let mut map = RepositoryMap::new(sub(&id, "map"), self.map);
            if let Some(place) = self.place {
                map = map.place(place);
            }
            if let Some(on) = self.on_open {
                map = map.on_open(move |id, window, cx| on(id, window, cx));
            }
            if let Some(on) = self.on_connect {
                map = map.on_connect(move |id, window, cx| on(id, window, cx));
            }
            body.element(map)
        };
        // Always there where one can be cloned, so it opens as everything does, rather than appearing.
        if self.on_clone.is_some() {
            let was = afterimage(sub(&id, "cloning-was"), self.cloning, FOLDED, window, cx);
            let shown = was.map(|was| {
                let still = !was.live;
                div()
                    .relative()
                    .child((was.value)(window, cx))
                    // Put away, nothing in it answers.
                    .when(still, |shown| {
                        shown.child(div().absolute().inset_0().occlude())
                    })
            });
            body = body.element(Disclosure::new(sub(&id, "cloning")).open(open).child(
                Fold::new().child(
                    el(&STYLES, "cloning").children(shown.map(|shown| El::new().element(shown))),
                ),
            ));
        }
        let group = group.child(body);

        let mut root = div().id(sub(&id, "drop"));
        if let Some(on_drop) = self.on_drop {
            let dropped = held.clone();
            root = takes_files(
                root.on_drag_move::<ExternalPaths>(move |event, window, cx| {
                    let inside = event.bounds.contains(&event.event.position);
                    if *held.read(cx) != inside {
                        held.update(cx, |held, _| *held = inside);
                        window.refresh();
                    }
                }),
                Some(
                    move |paths: &[PathBuf], window: &mut Window, cx: &mut App| {
                        dropped.update(cx, |held, _| *held = false);
                        on_drop(paths, window, cx);
                    },
                ),
            );
        }
        root.map(|root| root.child(group))
    }
}
