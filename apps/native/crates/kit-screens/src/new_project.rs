//! `screens/NewProject`: a project before it is made, in a tab of its own. The page is the project as it takes shape: on
//! the left its mark, large, in a wash of its colour, its name in the size of a title, its colour and what it is made of;
//! on the right the consumer's own setup of where its code comes from ([`NewProject::side`]), with what reading its
//! folders found and what this computer has named like it under it, and Create in the foot.
//!
//! - Given no `side`, it draws its folders itself ([`NewProject::folders`]): where they will be, the folders' rows, and
//!   the repositories on a host. The app always gives a `side`.
//! - What was typed and pressed is told by the consumer's handlers; what is missing as Create is pressed is the page's own.

use std::{path::PathBuf, rc::Rc};

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _},
    control::{focus_as_drawn, focus_handle},
    css::{El, Module, State, el},
    dom::{Scroller, drag_over::takes_files},
    foundations::{
        BrandMark, CodeHost, Icon, IconName, ProjectInk, ProjectMark, command_down, device::device,
        keys, mod_key,
    },
    observe::{Observe as _, say_focus},
    primitives::{
        Button, ButtonSize, ButtonVariant, Heading, HeadingLevel, IconButton, IconButtonSize,
        InkSwatches, LineInput, LinkButton, Problem, ProblemSize, Provide, Spinner, SpinnerSize,
        VisuallyHidden, overlaid,
    },
    theme::colour,
};
use althar_words::{
    Part,
    types::{KitScreensNewProjectOn, NewProjectText},
    words,
};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, EntityInputHandler as _, ExternalPaths, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    base::input::{InputEditorStyle, InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
    px,
};
use icu_normalizer::DecomposingNormalizerBorrowed;

static STYLES: Module = Module::new("screens/NewProject/NewProject.module.css");

/// The page's words, on this computer, with the keys this system has.
pub fn new_project_text() -> NewProjectText {
    words().kit.screens.new_project(&KitScreensNewProjectOn {
        this: device().this,
        create_kbd: &mod_key(keys().enter),
    })
}

/// A repository it is made of: its name, and where its code is hosted; none for one with no host yet.
#[derive(Clone, Debug, PartialEq)]
pub struct NewProjectRepository {
    pub id: SharedString,
    pub name: SharedString,
    pub host: Option<CodeHost>,
}

/// A repository on this computer that could be added in one press.
#[derive(Clone, Debug, PartialEq)]
pub struct NewProjectSuggestion {
    pub id: SharedString,
    pub name: SharedString,
    pub place: SharedString,
    /// The project it is in already, by name: said in place of Add.
    pub project: Option<SharedString>,
}

/// The repositories offered: those named like the project first, when there are any, and the rest behind a link.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewProjectFound {
    /// The project's name, when `first` are those named like it.
    pub like: Option<SharedString>,
    pub first: Vec<NewProjectSuggestion>,
    pub more: Vec<NewProjectSuggestion>,
}

/// A folder added, as it was read: its repository, where it is, and where its remote is.
#[derive(Clone, Debug, PartialEq)]
pub enum NewProjectFolder {
    /// Still being read: its name, where it is known already, and what it is being cloned from.
    Reading {
        id: SharedString,
        name: Option<SharedString>,
        cloning: Option<NewProjectCloning>,
    },
    /// A new repository, made as the project is: where it will be, with no host and no remote yet.
    Fresh {
        id: SharedString,
        name: SharedString,
        place: SharedString,
    },
    Read {
        id: SharedString,
        name: SharedString,
        /// Where it is, as the person knows the place: ~/code/northwind/app.
        place: SharedString,
        /// Where its code is hosted; none without a remote, or one on no host Althar knows.
        host: Option<CodeHost>,
        remote: Option<SharedString>,
    },
}

/// Being cloned: from which host and repository, and into where.
#[derive(Clone, Debug, PartialEq)]
pub struct NewProjectCloning {
    pub host: CodeHost,
    pub place: SharedString,
}

/// A repository on a host Althar is connected to, not on this computer: cloned in one press.
#[derive(Clone, Debug, PartialEq)]
pub struct NewProjectHostedRepo {
    pub id: SharedString,
    pub host: CodeHost,
    pub remote: SharedString,
    pub facts: Option<SharedString>,
}

/// The repositories on connected hosts named like the project.
#[derive(Clone, Debug, PartialEq)]
pub struct NewProjectHosted {
    pub like: SharedString,
    pub repos: Vec<NewProjectHostedRepo>,
}

/// The page's own folders, where it is given no `side`: what it is made of, and the ways to add one.
#[derive(Default)]
pub struct NewProjectFolders {
    pub folders: Vec<NewProjectFolder>,
    pub hosted: Option<NewProjectHosted>,
    /// Beside Choose a folder: the consumer's own picker of the repositories on a host.
    pub clone: Option<AnyElement>,
    pub on_remove: Option<OnWords>,
    pub on_choose: Option<Then>,
    /// Asks where a new repository named after the project goes. Without it, or with one in the folders, there is no way to.
    pub on_start_fresh: Option<Then>,
    pub on_clone: Option<OnWords>,
}

/// Something reading the folders found beyond each one.
#[derive(Clone, Debug, PartialEq)]
pub enum NewProjectFinding {
    /// Their code is on a host Althar is connected to.
    Connected {
        id: SharedString,
        host: CodeHost,
        /// Whose repositories they are there: northwind-co.
        owners: Vec<SharedString>,
        account: SharedString,
    },
    /// One is on a host Althar isn't connected to.
    Unconnected {
        id: SharedString,
        host: CodeHost,
        remote: SharedString,
        /// What its tasks would open there, connected: pull requests, merge requests.
        changes: SharedString,
    },
    /// One is in another project already.
    Shared {
        id: SharedString,
        name: SharedString,
        project: SharedString,
    },
}

/// What the page shows, beside its slots and its handlers.
#[derive(Clone, Debug, PartialEq)]
pub struct NewProjectProps {
    /// What its mark is drawn from: the id it will have, so the mark shown is the mark it gets.
    pub seed: SharedString,
    pub name: SharedString,
    pub ink: ProjectInk,
    /// Which other project has each ink, by its name.
    pub taken: Vec<(ProjectInk, SharedString)>,
    /// What it is made of, as read.
    pub made_of: Vec<NewProjectRepository>,
    /// A folder is still being read: Create waits for it.
    pub reading: bool,
    /// What is on this computer to add; none while it is still being looked for, or where nothing is offered.
    pub found: Option<NewProjectFound>,
    pub findings: Vec<NewProjectFinding>,
    /// Making it is under way: Create shows it and ignores presses.
    pub creating: bool,
    /// What Create says, in place of its own words with the project's name.
    pub create: Option<SharedString>,
    /// Said where Create is pressed with nothing it is made of, in place of the page's own words.
    pub needs_folder: Option<SharedString>,
}

pub type Then = Rc<dyn Fn(&mut Window, &mut App)>;
pub type OnWords = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type OnInk = Rc<dyn Fn(ProjectInk, &mut Window, &mut App)>;
type OnDrop = Rc<dyn Fn(&[PathBuf], &mut Window, &mut App)>;

/// A project being made in its own tab: its name, mark and colour, and where its code comes from.
#[derive(IntoElement)]
pub struct NewProject {
    id: ElementId,
    props: NewProjectProps,
    side: Option<El>,
    own: NewProjectFolders,
    foot_note: Option<SharedString>,
    error: Option<El>,
    on_name_change: Option<OnWords>,
    on_ink_change: Option<OnInk>,
    on_drop: Option<OnDrop>,
    on_add: Option<OnWords>,
    on_connect: Option<OnWords>,
    on_create: Option<Then>,
    on_cancel: Option<Then>,
}

impl NewProject {
    /// `side` is the consumer's own way of choosing where the project's code comes from and how it is set up, given the
    /// side's room; without one, the page draws its folders ([`NewProject::folders`]).
    pub fn new(
        id: impl Into<ElementId>,
        props: NewProjectProps,
        side: impl Into<Option<El>>,
    ) -> NewProject {
        NewProject {
            id: id.into(),
            props,
            side: side.into(),
            own: NewProjectFolders::default(),
            foot_note: None,
            error: None,
            on_name_change: None,
            on_ink_change: None,
            on_drop: None,
            on_add: None,
            on_connect: None,
            on_create: None,
            on_cancel: None,
        }
    }

    /// The page's own folders, drawn where there is no `side`: what it is made of and whether one is still being read
    /// come from these, not from the props.
    pub fn folders(mut self, own: NewProjectFolders) -> NewProject {
        self.own = own;
        self
    }

    /// In the foot, before Create: what Create will do.
    pub fn foot_note(mut self, note: Option<impl Into<SharedString>>) -> NewProject {
        self.foot_note = note.map(Into::into);
        self
    }

    /// Why the last try didn't go through, said in the foot.
    pub fn error(mut self, error: Option<El>) -> NewProject {
        self.error = error;
        self
    }

    pub fn on_name_change(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> NewProject {
        self.on_name_change = Some(Rc::new(on));
        self
    }

    pub fn on_ink_change(
        mut self,
        on: impl Fn(ProjectInk, &mut Window, &mut App) + 'static,
    ) -> NewProject {
        self.on_ink_change = Some(Rc::new(on));
        self
    }

    /// Folders dropped on the page. Without it, a drop does nothing.
    pub fn on_drop(
        mut self,
        on: impl Fn(&[PathBuf], &mut Window, &mut App) + 'static,
    ) -> NewProject {
        self.on_drop = Some(Rc::new(on));
        self
    }

    /// Adds a repository found, by its id.
    pub fn on_add(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> NewProject {
        self.on_add = Some(Rc::new(on));
        self
    }

    /// Connects the host a finding names, by the finding's id. Without it, no way to from here.
    pub fn on_connect(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> NewProject {
        self.on_connect = Some(Rc::new(on));
        self
    }

    /// Makes the project: pressed with a name and something it is made of, once every folder is read.
    pub fn on_create(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> NewProject {
        self.on_create = Some(Rc::new(on));
        self
    }

    /// Escape: nothing is made.
    pub fn on_cancel(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> NewProject {
        self.on_cancel = Some(Rc::new(on));
        self
    }
}

/// What is missing when Create is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Missing {
    Name,
    Folder,
}

/// A list whose row went with the button focus was on: focus goes to the same place in it.
#[derive(Clone)]
struct Refocus {
    list: List,
    at: usize,
    pressed: FocusHandle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Folders,
    Found,
    Hosted,
}

/// What it keeps between frames.
#[derive(Default)]
struct Kept {
    /// The name took the focus, as the tab opens to be named.
    opened: bool,
    missing: Option<Missing>,
    /// The name as the consumer last gave it: only one it changes takes the place of what is typed.
    shown: Option<SharedString>,
    /// Folders are held over the page.
    over: bool,
    /// Every repository found shows.
    all: bool,
    /// What the name's typing is told to, as the last frame has it.
    typed: Option<OnWords>,
    typing: Option<Subscription>,
    /// A row's button was pressed: in which list, where it was among its buttons, and its focus. The row goes with it.
    refocus: Option<Refocus>,
}

fn sub(id: &ElementId, name: impl Into<SharedString>) -> ElementId {
    (id.clone(), name.into()).into()
}

impl RenderOnce for NewProject {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = new_project_text();
        let (id, mut p) = (self.id.clone(), self.props);
        let own = self.own;
        let side = self.side;
        // Given no setup of the consumer's, its folders say what it is made of.
        if side.is_none() {
            p.made_of = (own.folders.iter())
                .filter_map(|folder| match folder {
                    NewProjectFolder::Reading { .. } => None,
                    NewProjectFolder::Fresh { id, name, .. } => Some(NewProjectRepository {
                        id: id.clone(),
                        name: name.clone(),
                        host: None,
                    }),
                    NewProjectFolder::Read { id, name, host, .. } => Some(NewProjectRepository {
                        id: id.clone(),
                        name: name.clone(),
                        host: host.clone(),
                    }),
                })
                .collect();
            p.reading = p.made_of.len() < own.folders.len();
        }
        let kept = window.use_keyed_state(sub(&id, "kept"), cx, |_, _| Kept::default());
        let theme = cx.theme().tokens;
        // The folders' side scrolls; a part of it that grows may bring itself into view.
        let scroll = window
            .use_keyed_state(sub(&id, "scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();

        // The name's line, kept across frames; what the consumer names it goes in it.
        let line = window.use_keyed_state(sub(&id, "line"), cx, |window, cx| {
            InputState::new(window, cx)
                .placeholder(t.name_placeholder.clone())
                .default_value(p.name.clone())
        });
        let field = line.read(cx).focus_handle(cx);
        if kept.read(cx).shown.as_ref() != Some(&p.name) {
            kept.update(cx, |kept, _| kept.shown = Some(p.name.clone()));
            let name = p.name.clone();
            if line.read(cx).value() != name {
                line.update(cx, |line, cx| line.set_value(name, window, cx));
            }
        }
        line.update(cx, |line, _| {
            line.set_editor_style(InputEditorStyle {
                foreground: colour(theme.t_1),
                muted_foreground: colour(theme.t_3),
                caret: colour(theme.t_1),
                selection: colour(theme.selection),
                ..InputEditorStyle::default()
            });
        });
        kept.update(cx, |kept, _| kept.typed = self.on_name_change.clone());
        if kept.read(cx).typing.is_none() {
            let told = kept.downgrade();
            let typing = window.subscribe(&line, cx, move |line, event, window, cx| {
                let (InputEvent::Change, Some(kept)) = (event, told.upgrade()) else {
                    return;
                };
                let typed = kept.update(cx, |kept, _| {
                    if kept.missing == Some(Missing::Name) {
                        kept.missing = None;
                    }
                    kept.typed.clone()
                });
                if let Some(typed) = typed {
                    let value = line.read(cx).value();
                    typed(&value, window, cx);
                }
                window.refresh();
            });
            kept.update(cx, |kept, _| kept.typing = Some(typing));
        }
        // The tab opens to be named. As the browser's `focus()` does, the project's side then scrolls to show the caret,
        // where its column is wider than the side (a name in it is long). GPUI's focus scrolls nothing.
        let who = window
            .use_keyed_state(sub(&id, "who-scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        if !kept.read(cx).opened {
            kept.update(cx, |kept, _| kept.opened = true);
            focus_as_drawn(&field, window, cx);
            let (who, line) = (who.clone(), line.clone());
            window.defer(cx, move |window, cx| reveal_caret(&who, &line, window, cx));
        }

        let named: SharedString = p.name.trim().to_owned().into();
        let missing = kept
            .read(cx)
            .missing
            .filter(|missing| *missing == Missing::Name || p.made_of.is_empty());
        let choose = focus_handle(&sub(&id, "choose"), window, cx);
        let create: Then = {
            let (kept, field, on_create) = (kept.clone(), field.clone(), self.on_create.clone());
            let choose = choose.clone();
            let (busy, unnamed, nothing) = (
                p.creating || p.reading,
                named.is_empty(),
                p.made_of.is_empty(),
            );
            Rc::new(move |window, cx| {
                if busy {
                    return;
                }
                let missing = if unnamed {
                    field.focus(window, cx);
                    Some(Missing::Name)
                } else {
                    if nothing {
                        choose.focus(window, cx);
                    }
                    nothing.then_some(Missing::Folder)
                };
                kept.update(cx, |kept, _| kept.missing = missing);
                window.refresh();
                if let (None, Some(on_create)) = (missing, &on_create) {
                    on_create(window, cx);
                }
            })
        };

        // Escape makes nothing, and ⌘↵ makes it, from anywhere on the page; what is open over it hears Escape first.
        let mut root = div().id(id.clone()).on_key_down({
            let (create, cancel, creating) = (create.clone(), self.on_cancel, p.creating);
            move |event, window, cx| {
                let keystroke = &event.keystroke;
                match keystroke.key.as_str() {
                    // Once it is being made, there is nothing to leave.
                    "escape" if !creating && !overlaid(window, cx) => {
                        if let Some(cancel) = &cancel {
                            cancel(window, cx);
                        }
                    }
                    "enter" if command_down(&keystroke.modifiers) => create(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }
        });
        let over = self.on_drop.is_some() && kept.read(cx).over && cx.has_active_drag();
        if let Some(on_drop) = self.on_drop {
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

        let who = {
            let invalid = missing == Some(Missing::Name);
            let name = name_field(&id, &t, &line, invalid, window, cx);
            let mark = if named.is_empty() {
                el(&STYLES, "blank").tag("span").attr("aria-hidden", "true")
            } else {
                // Keyed by its being there, so it is drawn in as the first letter is typed.
                el(&STYLES, "mark")
                    .id(sub(&id, "mark"))
                    .element(ProjectMark::new(p.seed.clone(), p.ink).size(112.))
            };
            let mut swatches = InkSwatches::new(sub(&id, "ink"), p.ink)
                .label(t.colour.clone())
                .taken(p.taken);
            if let Some(on) = self.on_ink_change {
                swatches = swatches.on_change(move |ink, window, cx| on(ink, window, cx));
            }
            el(&STYLES, "who")
                .tag("section")
                .on(div()
                    .id(sub(&id, "who"))
                    .role(Role::Region)
                    .aria_label(t.label.clone())
                    .overflow_y_scroll()
                    .track_scroll(&who))
                .observed()
                .child(
                    el(&STYLES, "whoInner")
                        .element(hidden_heading(
                            sub(&id, "title"),
                            HeadingLevel::H1,
                            t.label.clone(),
                        ))
                        .child(mark)
                        .child(el(&STYLES, "label").tag("label").text(t.name.clone()))
                        .child(name)
                        .when(invalid, |inner| {
                            inner.element(
                                Problem::new(
                                    sub(&id, "needs-name"),
                                    SharedString::from(t.needs_name.clone()),
                                )
                                .size(ProblemSize::Small),
                            )
                        })
                        .child(el(&STYLES, "note").tag("p").text(t.name_note.clone()))
                        .child(el(&STYLES, "label gap").tag("span").text(t.colour.clone()))
                        .element(swatches)
                        .when(!p.made_of.is_empty(), |inner| {
                            inner
                                .child(el(&STYLES, "label gap").tag("span").text(t.made_of.clone()))
                                .child(el(&STYLES, "made").tag("p").children(p.made_of.iter().map(
                                    |one| {
                                        el(&STYLES, "repo")
                                            .tag("span")
                                            .child(host_mark(one.host.as_ref(), 12.))
                                            .text(one.name.clone())
                                    },
                                )))
                        }),
                )
        };

        let offers = p
            .found
            .as_ref()
            .is_some_and(|found| !found.first.is_empty() || !found.more.is_empty());
        let cloneable = side.is_none()
            && own.on_clone.is_some()
            && own
                .hosted
                .as_ref()
                .is_some_and(|hosted| !hosted.repos.is_empty());
        // The buttons of each list's rows that have one, as they are drawn, for the focus to go to.
        let mut buttons: Vec<(List, Vec<FocusHandle>)> = Vec::new();
        let below = (!p.findings.is_empty() || offers || cloneable).then(|| {
            el(&STYLES, "below")
                .when(!p.findings.is_empty(), |below| {
                    below.child(findings(&id, &t, &p.findings, self.on_connect.as_ref()))
                })
                .when_some(p.found.clone().filter(|_| offers), |below, found| {
                    let all = kept.read(cx).all;
                    let more = {
                        let kept = kept.clone();
                        Rc::new(move |window: &mut Window, cx: &mut App| {
                            kept.update(cx, |kept, _| kept.all = true);
                            window.refresh();
                        })
                    };
                    let (rows, adds) = found_rows(
                        &id,
                        &t,
                        found,
                        (all, &kept),
                        self.on_add.as_ref(),
                        more,
                        (window, cx),
                    );
                    buttons.push((List::Found, adds));
                    below.child(rows)
                })
                .when_some(
                    own.hosted.as_ref().filter(|_| cloneable),
                    |below, hosted| {
                        let (rows, clones) = hosted_rows(
                            &id,
                            &t,
                            hosted,
                            &kept,
                            own.on_clone.as_ref(),
                            (window, cx),
                        );
                        buttons.push((List::Hosted, clones));
                        below.child(rows)
                    },
                )
        });
        let empty = own.folders.is_empty();
        let mine = side.is_none().then(|| {
            let fresh = own.on_start_fresh.is_some()
                && !own
                    .folders
                    .iter()
                    .any(|folder| matches!(folder, NewProjectFolder::Fresh { .. }));
            let start: Option<Then> = own.on_start_fresh.clone().map(|on| {
                let (kept, field, unnamed) = (kept.clone(), field.clone(), named.is_empty());
                Rc::new(move |window: &mut Window, cx: &mut App| {
                    if unnamed {
                        kept.update(cx, |kept, _| kept.missing = Some(Missing::Name));
                        field.focus(window, cx);
                    } else {
                        kept.update(cx, |kept, _| {
                            if kept.missing == Some(Missing::Folder) {
                                kept.missing = None;
                            }
                        });
                        on(window, cx);
                    }
                    window.refresh();
                }) as Then
            });
            let need = if fresh {
                t.needs_folder_or_fresh.clone()
            } else {
                t.needs_folder.clone()
            };
            let folder_missing = missing == Some(Missing::Folder);
            let mut choose_button = Button::new(sub(&id, "choose"), t.choose.clone())
                .size(ButtonSize::Small)
                .icon(IconName::Folder)
                .track_focus(&choose);
            if folder_missing {
                choose_button = choose_button.description(need.clone());
            }
            if let Some(on) = own.on_choose.clone() {
                choose_button = choose_button.on_click(move |_, window, cx| on(window, cx));
            }
            let fresh_button = start.filter(|_| fresh).map(|on| {
                Button::new(sub(&id, "fresh"), t.fresh.clone())
                    .size(ButtonSize::Small)
                    .icon(IconName::Plus)
                    .on_click(move |_, window, cx| on(window, cx))
            });
            let rows = (!own.folders.is_empty()).then(|| {
                let (rows, leaves) = folder_rows(
                    &id,
                    &t,
                    &own.folders,
                    &kept,
                    own.on_remove.as_ref(),
                    (window, cx),
                );
                buttons.push((List::Folders, leaves));
                rows
            });
            let chooser = if empty {
                let zone = el(&STYLES, if over { "zone zoneOver" } else { "zone" })
                    .child(
                        el(&STYLES, "zoneIcon")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .glyph(Icon::new(IconName::Folder).size(18.)),
                    )
                    .child(el(&STYLES, "zoneTitle").tag("p").text(t.zone.clone()))
                    .child(
                        el(&STYLES, "zoneButtons")
                            .element(choose_button)
                            .when_some(fresh_button, El::element)
                            .when_some(own.clone, El::element),
                    );
                if folder_missing {
                    zone.child(
                        el(&STYLES, "zoneProblem").element(
                            Problem::new(sub(&id, "needs-folder"), SharedString::from(need))
                                .size(ProblemSize::Small),
                        ),
                    )
                } else {
                    let words = (!named.is_empty()).then(|| repository_folder(&named));
                    zone.when(fresh, |zone| {
                        zone.child(
                            el(&STYLES, "note")
                                .tag("p")
                                .text(t.fresh_note(words.as_deref())),
                        )
                    })
                }
            } else {
                let row = el(&STYLES, "chooseRow")
                    .element(choose_button)
                    .when_some(fresh_button, El::element)
                    .when_some(own.clone, El::element);
                if folder_missing {
                    row.child(
                        El::new().tag("span").element(
                            Problem::new(sub(&id, "needs-folder"), SharedString::from(need))
                                .size(ProblemSize::Small),
                        ),
                    )
                } else {
                    row.child(el(&STYLES, "note").tag("span").text(t.choose_note.clone()))
                }
            };
            (over && !empty, rows, chooser)
        });
        refocus(&kept, &buttons, &choose, window, cx);
        let said = match (self.error, missing) {
            (Some(error), _) => Some(error),
            (None, Some(Missing::Folder)) if side.is_some() => Some(
                El::new().tag("span").text(
                    p.needs_folder
                        .unwrap_or_else(|| t.needs_folder.clone().into()),
                ),
            ),
            _ => None,
        };
        let foot = el(&STYLES, "foot").tag("footer");
        let foot = match (said, self.foot_note) {
            (Some(said), _) => foot.child(
                el(&STYLES, "error")
                    .element(Problem::new(sub(&id, "error"), said).size(ProblemSize::Small)),
            ),
            (None, Some(note)) => foot.child(el(&STYLES, "footNote").tag("span").text(note)),
            _ => foot,
        };
        let label = p.create.unwrap_or_else(|| {
            if named.is_empty() {
                t.create_unnamed.clone().into()
            } else {
                t.create(&named).into()
            }
        });
        let foot = foot.element(
            Button::new(sub(&id, "create"), label)
                .kbd(t.create_kbd.clone())
                .variant(if p.made_of.is_empty() {
                    ButtonVariant::Quiet
                } else {
                    ButtonVariant::Default
                })
                .busy(p.creating || p.reading)
                .on_click(move |_, window, cx| create(window, cx)),
        );

        el(&STYLES, "page")
            .when(over, |page| page.maybe_class(&STYLES, "over"))
            .style("--ink", format!("var(--project-{})", p.ink.as_str()))
            .on(root)
            .child(who)
            .child(
                el(&STYLES, "side")
                    .tag("section")
                    .on(div()
                        .id(sub(&id, "side"))
                        .role(Role::Region)
                        .aria_label(t.folders.clone()))
                    .observed()
                    .child(
                        el(&STYLES, "sideInner")
                            .on(div()
                                .id(sub(&id, "side-inner"))
                                .overflow_y_scroll()
                                .track_scroll(&scroll))
                            .when(side.is_some(), |inner| {
                                inner.element(hidden_heading(
                                    sub(&id, "folders"),
                                    HeadingLevel::H2,
                                    t.folders.clone(),
                                ))
                            })
                            .when(side.is_none(), |inner| {
                                inner.child(el(&STYLES, "title").tag("h2").styling(Heading::new(
                                    sub(&id, "folders"),
                                    HeadingLevel::H2,
                                    t.folders.clone(),
                                )))
                            })
                            .when_some(side, |inner, side| {
                                inner.element(Provide::new(Rc::new(Scroller(scroll)), side))
                            })
                            .when_some(mine, |inner, (held_over, rows, chooser)| {
                                inner
                                    .when(held_over, |inner| {
                                        inner
                                            .child(el(&STYLES, "empty").attr("aria-hidden", "true"))
                                    })
                                    .when_some(rows, El::child)
                                    .child(chooser)
                            })
                            .when_some(below, El::child),
                    )
                    .child(foot),
            )
    }
}

/// A heading only a screen reader hears, as the web's `VisuallyHidden` holds one.
fn hidden_heading(id: ElementId, level: HeadingLevel, words: String) -> AnyElement {
    // The web's heading is a block in a 1px box pulled out of the flow, as tall as its line: an h1's is 2em, an h2's 1.5em.
    // Its margin is the browser's own for a heading, which the kit's CSS leaves.
    let (line, margin) = match level {
        HeadingLevel::H1 => (37.69, 17.42),
        _ => (28.27, 16.18),
    };
    div()
        .id(id.clone())
        .role(Role::Heading)
        .aria_level(level.rank())
        .aria_label(words.clone())
        .absolute()
        .w(px(1.))
        .h(px(line))
        .m(px(-1.))
        .mt(px(margin - 1.))
        .child(VisuallyHidden::new(words))
        .observe()
        .into_any_element()
}

/// Its name, in the size of a title.
fn name_field(
    id: &ElementId,
    t: &NewProjectText,
    line: &gpui_kit::Entity<InputState>,
    invalid: bool,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let handle = line.read(cx).focus_handle(cx);
    let typed = line.read(cx).value();
    let described = if invalid {
        format!("{} {}", t.needs_name, t.name_note)
    } else {
        t.name_note.clone()
    };
    let host = div()
        .id(sub(id, "name"))
        .role(Role::TextInput)
        // Its label is set in capitals (`.label`), and named as it is set.
        .aria_label(althar_kit::text::Case::Upper.of(&t.name))
        .aria_placeholder(t.name_placeholder.clone())
        .aria_description(described)
        .when(!typed.is_empty(), |host| host.aria_value(typed))
        .cursor_text();
    let mut name = el(&STYLES, "name")
        .tag("input")
        .state(State::Focus, handle.is_focused(window));
    if invalid {
        name = name.attr("aria-invalid", "true");
    }
    name.on(host)
        .finish(move |host| {
            // The input's focus is this part's: tracked here too, it would be two tab stops.
            say_focus(handle.clone());
            host.aria(Aria {
                invalid,
                ..Aria::default()
            })
            .focused_by(&handle)
            .observe()
            .into_any_element()
        })
        .element(
            div()
                .w_full()
                .min_w(px(0.))
                .child(LineInput::new(line).spell_check(false)),
        )
}

/// Scrolls `scroll` to the caret at the end of `line`'s words where it is past the side's edge, as Chromium reveals a
/// field it focuses: to the middle, no further than the end.
fn reveal_caret(
    scroll: &ScrollHandle,
    line: &Entity<InputState>,
    window: &mut Window,
    cx: &mut App,
) {
    let caret = line.update(cx, |line, cx| {
        let end = line.value().encode_utf16().count();
        line.bounds_for_range(end..end, Default::default(), window, cx)
    });
    let (Some(caret), port) = (caret, scroll.bounds()) else {
        return;
    };
    if caret.left() < port.right() {
        return;
    }
    let mut offset = scroll.offset();
    offset.x = (offset.x - (caret.left() - port.center().x)).max(-scroll.max_offset().x);
    scroll.set_offset(offset);
    window.refresh();
}

/// A host's mark, a folder for a host Althar has none for, and a dashed tile without one.
fn host_mark(host: Option<&CodeHost>, size: f32) -> El {
    match host {
        None => el(&STYLES, "noHost")
            .tag("span")
            .attr("aria-hidden", "true")
            .style("width", format!("{}px", size - 2.))
            .style("height", format!("{}px", size - 2.)),
        Some(CodeHost {
            brand: Some(brand), ..
        }) => El::new()
            .tag("span")
            .style("display", "inline-flex")
            .glyph(BrandMark::new(*brand).size(size)),
        Some(_) => El::new()
            .tag("span")
            .style("display", "inline-flex")
            .glyph(Icon::new(IconName::Folder).size(size)),
    }
}

/// What reading the folders found beyond each one: where their code is hosted, as whom, and any in another project.
fn findings(
    id: &ElementId,
    t: &NewProjectText,
    all: &[NewProjectFinding],
    on_connect: Option<&OnWords>,
) -> El {
    let code = |name: &SharedString| el(&STYLES, "code").tag("code").text(name.clone());
    let place = |line: El, parts: Vec<Part<El>>| {
        parts.into_iter().fold(line, |line, part| match part {
            Part::Words(words) => line.text(words),
            Part::Item(item) => line.child(item),
        })
    };
    let plain = || El::new().tag("span");
    let rows = all.iter().map(|finding| {
        let of = match finding {
            NewProjectFinding::Connected { id, .. }
            | NewProjectFinding::Unconnected { id, .. }
            | NewProjectFinding::Shared { id, .. } => id,
        };
        let row = el(&STYLES, "finding")
            .tag("li")
            .on(div()
                .id(sub(id, format!("finding-{of}")))
                .role(Role::ListItem))
            .observed();
        match finding {
            NewProjectFinding::Connected {
                host,
                owners,
                account,
                ..
            } => {
                let owners = owners
                    .iter()
                    .enumerate()
                    .fold(plain(), |line, (at, owner)| {
                        let line = if at > 0 {
                            line.text(t.comma.clone())
                        } else {
                            line
                        };
                        line.child(code(owner))
                    });
                row.element(finding_mark(host))
                    .child(place(plain(), t.connected(&host.name, owners, account)))
            }
            NewProjectFinding::Unconnected {
                id: finding,
                host,
                remote,
                changes,
            } => row
                .element(finding_mark(host))
                .child(place(
                    plain(),
                    t.unconnected(code(remote), &host.name, changes),
                ))
                .when_some(on_connect.cloned(), |row, on| {
                    let of = finding.clone();
                    row.element(
                        LinkButton::new(
                            sub(id, format!("connect-{finding}")),
                            t.connect(&host.name),
                        )
                        .on_click(move |_, window, cx| on(&of, window, cx)),
                    )
                }),
            NewProjectFinding::Shared { name, project, .. } => row
                .glyph(Icon::new(IconName::Folder).size(13.))
                .child(place(
                    plain(),
                    t.shared(plain().text(name.clone()), project),
                )),
        }
    });
    section(id, "findings", "findings", t.read.clone()).child(
        el(&STYLES, "findingRows")
            .tag("ul")
            .on(div().id(sub(id, "finding-rows")).role(Role::List))
            .observed()
            .children(rows),
    )
}

fn finding_mark(host: &CodeHost) -> AnyElement {
    match host.brand {
        Some(brand) => BrandMark::new(brand).size(13.).into_any_element(),
        None => Icon::new(IconName::Globe).size(13.).into_any_element(),
    }
}

/// A part under the setup, with its heading.
fn section(id: &ElementId, class: &'static str, name: &'static str, title: String) -> El {
    El::new()
        .maybe_class(&STYLES, class)
        .tag("section")
        .on(div()
            .id(sub(id, name))
            .role(Role::Region)
            .aria_label(title.clone()))
        .observed()
        .child(el(&STYLES, "sub").tag("h3").styling(Heading::new(
            sub(id, format!("{name}-title")),
            HeadingLevel::H3,
            title,
        )))
}

/// A row added or left out takes its button with it: the focus it had goes to the button now in its place, else to
/// Choose a folder, so the keys still have the page.
fn refocus(
    kept: &Entity<Kept>,
    lists: &[(List, Vec<FocusHandle>)],
    choose: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(was) = kept.read(cx).refocus.clone() else {
        return;
    };
    let none = Vec::new();
    let buttons = (lists.iter())
        .find(|(list, _)| *list == was.list)
        .map_or(&none, |(_, buttons)| buttons);
    if buttons.contains(&was.pressed) {
        return;
    }
    kept.update(cx, |kept, _| kept.refocus = None);
    if window.focused(cx).is_some_and(|focus| focus != was.pressed) {
        return;
    }
    let next = buttons.get(was.at.min(buttons.len().saturating_sub(1)));
    focus_as_drawn(next.unwrap_or(choose), window, cx);
}

/// The folder a new repository named after the project gets, as the runtime names it (`slugify`).
pub fn repository_folder(name: &str) -> String {
    let mut folder = String::new();
    let split = DecomposingNormalizerBorrowed::new_nfkd().normalize(name);
    for c in split
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
    {
        match c.to_ascii_lowercase() {
            c if c.is_ascii_alphanumeric() => folder.push(c),
            _ if folder.ends_with('-') => {}
            _ => folder.push('-'),
        }
    }
    let folder = folder.trim_matches('-');
    folder[..folder.len().min(48)]
        .trim_end_matches('-')
        .to_owned()
}

/// Each folder as it was read, and the leave-out button of each that has one.
fn folder_rows(
    id: &ElementId,
    t: &NewProjectText,
    folders: &[NewProjectFolder],
    kept: &Entity<Kept>,
    on_remove: Option<&OnWords>,
    (window, cx): (&mut Window, &mut App),
) -> (El, Vec<FocusHandle>) {
    let mut handles = Vec::new();
    let mut rows = Vec::new();
    for (at, folder) in folders.iter().enumerate() {
        let of = match folder {
            NewProjectFolder::Reading { id, .. }
            | NewProjectFolder::Fresh { id, .. }
            | NewProjectFolder::Read { id, .. } => id.clone(),
        };
        let mut row = div()
            .id(sub(id, format!("folder-{of}")))
            .role(Role::ListItem);
        if matches!(folder, NewProjectFolder::Reading { .. }) {
            row = row.aria_label(SharedString::default());
        }
        let mut leave = |name: &SharedString, row: El, window: &mut Window, cx: &mut App| {
            let key = sub(id, format!("leave-{of}"));
            let focus = focus_handle(&key, window, cx);
            handles.push(focus.clone());
            let mut button = IconButton::new(key, IconName::Close, t.leave_out(name))
                .size(IconButtonSize::Small)
                .track_focus(&focus);
            if let Some(on) = on_remove.cloned() {
                let (kept, of) = (kept.clone(), of.clone());
                button = button.on_click(move |_, window, cx| {
                    kept.update(cx, |kept, _| {
                        kept.refocus = Some(Refocus {
                            list: List::Folders,
                            at,
                            pressed: focus.clone(),
                        });
                    });
                    on(&of, window, cx);
                });
            }
            row.element(button)
        };
        let fact = |words: String| el(&STYLES, "fact").tag("span").text(words);
        let mono = |words: SharedString| el(&STYLES, "mono").tag("span").text(words);
        let icon = || el(&STYLES, "folderIcon").tag("span");
        let main = || el(&STYLES, "folderMain").tag("span");
        let facts = || el(&STYLES, "facts").tag("span");
        let named = |name: SharedString| el(&STYLES, "folderName").tag("span").text(name);
        let line = el(&STYLES, "folder").tag("li").on(row).observed();
        rows.push(match folder {
            NewProjectFolder::Reading { name, cloning, .. } => line
                .attr("aria-busy", "true")
                .child(icon().element(
                    Spinner::new(sub(id, format!("reading-{of}"))).size(SpinnerSize::Small),
                ))
                .child(
                    main()
                        .when_some(name.clone(), |main, name| main.child(named(name)))
                        .when_some(cloning.clone(), |main, cloning| {
                            main.child(
                                facts().child(mono(cloning.place)).child(
                                    el(&STYLES, "fact")
                                        .tag("span")
                                        .child(host_mark(Some(&cloning.host), 11.))
                                        .text(t.cloning(&cloning.host.name)),
                                ),
                            )
                        }),
                ),
            NewProjectFolder::Fresh { name, place, .. } => {
                let line = line
                    .child(icon().glyph(Icon::new(IconName::Branch).size(14.)))
                    .child(
                        main().child(named(name.clone())).child(
                            facts()
                                .child(mono(place.clone()))
                                .child(fact(t.fresh_fact.clone())),
                        ),
                    );
                leave(name, line, window, cx)
            }
            NewProjectFolder::Read {
                name,
                place,
                host,
                remote,
                ..
            } => {
                let mark = icon();
                let mark = match host.as_ref().and_then(|host| host.brand) {
                    Some(brand) => mark.glyph(BrandMark::new(brand).size(14.)),
                    None => mark.glyph(Icon::new(IconName::Folder).size(14.)),
                };
                let hosted = match (host, remote) {
                    (Some(host), Some(remote)) => el(&STYLES, "fact")
                        .tag("span")
                        .text(format!("{} · ", host.name))
                        .child(mono(remote.clone())),
                    _ => fact(t.no_remote.clone()),
                };
                let line = line.child(mark).child(
                    main()
                        .child(named(name.clone()))
                        .child(facts().child(mono(place.clone())).child(hosted)),
                );
                leave(name, line, window, cx)
            }
        });
    }
    let list = el(&STYLES, "folders")
        .tag("ul")
        .on(div()
            .id(sub(id, "folder-list"))
            .role(Role::List)
            .aria_label(t.folders.clone()))
        .observed()
        .children(rows);
    (list, handles)
}

/// The repositories on connected hosts named like the project, not on this computer: each cloned in one press.
fn hosted_rows(
    id: &ElementId,
    t: &NewProjectText,
    hosted: &NewProjectHosted,
    kept: &Entity<Kept>,
    on_clone: Option<&OnWords>,
    (window, cx): (&mut Window, &mut App),
) -> (El, Vec<FocusHandle>) {
    let mut names: Vec<&str> = Vec::new();
    for repo in &hosted.repos {
        if !names.contains(&repo.host.name.as_ref()) {
            names.push(repo.host.name.as_ref());
        }
    }
    let title = t.hosted_like(&t.host_names(&names), &hosted.like);
    let mut handles = Vec::new();
    let mut rows = Vec::new();
    for (at, repo) in hosted.repos.iter().enumerate() {
        let key = sub(id, format!("clone-{}", repo.id));
        let focus = focus_handle(&key, window, cx);
        handles.push(focus.clone());
        let mut button = Button::new(key, t.clone.clone())
            .size(ButtonSize::Small)
            .icon(IconName::Download)
            .aria_label(t.clone_label(&repo.remote))
            .track_focus(&focus);
        if let Some(on) = on_clone.cloned() {
            let (kept, of) = (kept.clone(), repo.id.clone());
            button = button.on_click(move |_, window, cx| {
                kept.update(cx, |kept, _| {
                    kept.refocus = Some(Refocus {
                        list: List::Hosted,
                        at,
                        pressed: focus.clone(),
                    });
                });
                on(&of, window, cx);
            });
        }
        rows.push(
            el(&STYLES, "foundRow")
                .tag("li")
                .on(div()
                    .id(sub(id, format!("hosted-{}", repo.id)))
                    .role(Role::ListItem))
                .observed()
                .child(
                    el(&STYLES, "hostedMark")
                        .tag("span")
                        .child(host_mark(Some(&repo.host), 14.)),
                )
                .child(
                    el(&STYLES, "foundMain")
                        .tag("span")
                        .child(
                            el(&STYLES, "foundName")
                                .tag("span")
                                .text(repo.remote.clone()),
                        )
                        .when_some(repo.facts.clone(), |main, facts| {
                            main.child(el(&STYLES, "facts").tag("span").text(facts))
                        }),
                )
                .element(button),
        );
    }
    let section = section(id, "found", "hosted", title).child(
        el(&STYLES, "foundRows")
            .tag("ul")
            .on(div().id(sub(id, "hosted-rows")).role(Role::List))
            .observed()
            .children(rows),
    );
    (section, handles)
}

/// The repositories on this computer, those named like the project first; each added in one press.
fn found_rows(
    id: &ElementId,
    t: &NewProjectText,
    found: NewProjectFound,
    (all, kept): (bool, &Entity<Kept>),
    on_add: Option<&OnWords>,
    show_all: Then,
    (window, cx): (&mut Window, &mut App),
) -> (El, Vec<FocusHandle>) {
    let title = match &found.like {
        None => t.found.clone(),
        Some(name) => t.found_like(name),
    };
    let left = found.more.len();
    let shown = found
        .first
        .into_iter()
        .chain(found.more.into_iter().filter(|_| all));
    let shown: Vec<NewProjectSuggestion> = shown.collect();
    // The Add of each that has one, in the order they stand.
    let adds: Vec<FocusHandle> = (shown.iter())
        .filter(|one| one.project.is_none())
        .map(|one| focus_handle(&sub(id, format!("add-{}", one.id)), window, cx))
        .collect();
    let mut next = adds.clone().into_iter().enumerate();
    let rows = shown.into_iter().map(|one| {
        let row = el(&STYLES, "foundRow")
            .tag("li")
            .on(div()
                .id(sub(id, format!("found-{}", one.id)))
                .role(Role::ListItem))
            .observed()
            .child(
                el(&STYLES, "foundMain")
                    .tag("span")
                    .child(el(&STYLES, "foundName").tag("span").text(one.name.clone()))
                    .child(
                        el(&STYLES, "facts")
                            .tag("span")
                            .child(el(&STYLES, "mono").tag("span").text(one.place)),
                    ),
            );
        match one.project {
            Some(project) => row.child(el(&STYLES, "in").tag("span").text(t.in_project(&project))),
            None => {
                let mut add = Button::new(sub(id, format!("add-{}", one.id)), t.add.clone())
                    .size(ButtonSize::Small)
                    .icon(IconName::Plus)
                    .aria_label(t.add_label(&one.name));
                if let (Some(on), Some((at, focus))) = (on_add.cloned(), next.next()) {
                    add = add.track_focus(&focus);
                    let kept = kept.clone();
                    add = add.on_click(move |_, window, cx| {
                        kept.update(cx, |kept, _| {
                            kept.refocus = Some(Refocus {
                                list: List::Found,
                                at,
                                pressed: focus.clone(),
                            });
                        });
                        on(&one.id, window, cx);
                    });
                }
                row.element(add)
            }
        }
    });
    let section = section(id, "found", "found", title)
        .child(
            el(&STYLES, "foundRows")
                .tag("ul")
                .on(div().id(sub(id, "found-rows")).role(Role::List))
                .observed()
                .children(rows),
        )
        .when(!all && left > 0, |section| {
            section.child(
                el(&STYLES, "more")
                    .tag("p")
                    .style("display", "flex")
                    .element(
                        LinkButton::new(sub(id, "more"), t.more(left as f64))
                            .on_click(move |_, window, cx| show_all(window, cx)),
                    ),
            )
        });
    (section, adds)
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::{Appearance, Theme, foundations::Brand, observe, primitives::Button};
    use gpui_kit::{
        AppContext as _, Context, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
        Render, Role, TestAppContext, TestDispatcher, VisualTestContext, Window, div,
    };

    use super::*;

    /// The page, with what is found but for what was added.
    struct Page {
        added: Rc<RefCell<Vec<String>>>,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Page>) -> impl IntoElement {
            let added = self.added.borrow().clone();
            let props = NewProjectProps {
                seed: "seed".into(),
                name: "Tide".into(),
                ink: ProjectInk::Clay,
                taken: Vec::new(),
                made_of: Vec::new(),
                reading: false,
                found: Some(NewProjectFound {
                    like: None,
                    first: ["app", "site", "docs"]
                        .into_iter()
                        .filter(|one| !added.iter().any(|gone| gone == one))
                        .map(|one| NewProjectSuggestion {
                            id: one.into(),
                            name: one.into(),
                            place: format!("~/code/{one}").into(),
                            project: None,
                        })
                        .collect(),
                    more: Vec::new(),
                }),
                findings: Vec::new(),
                creating: false,
                create: None,
                needs_folder: None,
            };
            let (heard, again) = (self.added.clone(), cx.entity().downgrade());
            div().size_full().child(
                NewProject::new("new", props, El::new().element(Button::new("way", "Way"))).on_add(
                    move |id, _, cx| {
                        heard.borrow_mut().push(id.to_string());
                        let _ = again.update(cx, |_, cx| cx.notify());
                    },
                ),
            )
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            observe::begin_frame(window);
            window.simulate_next_frame(cx);
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    fn enter(cx: &mut VisualTestContext) {
        let keystroke =
            cx.update(|_, cx| Keystroke::parse_with_os("enter", cx.platform_info().os).unwrap());
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke });
        frame(cx);
        frame(cx);
    }

    #[test]
    fn after_add_the_keys_are_on_the_add_now_in_its_place() {
        let added: Rc<RefCell<Vec<String>>> = Rc::default();
        let app = TestAppContext::build(TestDispatcher::new(0), None);
        app.update(|cx| {
            gpui_kit::base::init(cx);
            althar_kit::fonts::load(cx);
            Theme::set(Appearance::Light, cx);
        });
        let mut app = app;
        let heard = added.clone();
        let (_, cx) = app.add_window_view(|window, cx| {
            let page = cx.new(|_| Page { added: heard });
            gpui_kit::base::Root::new(page, window, cx)
        });
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(900.)));
        frame(cx);
        frame(cx);
        let first = cx
            .update(|window, _| observe::nodes(window))
            .into_iter()
            .find(|node| {
                node.node.role() == Role::Button
                    && node.node.label().is_some_and(|said| said.contains("app"))
            })
            .expect("the first repository's Add");
        cx.simulate_mouse_move(first.bounds.center(), None, Modifiers::none());
        frame(cx);
        cx.simulate_click(first.bounds.center(), Modifiers::none());
        frame(cx);
        frame(cx);
        assert_eq!(*added.borrow(), ["app"]);
        // Its row is gone: Enter presses the one that moved up into its place.
        enter(cx);
        assert_eq!(*added.borrow(), ["app", "site"]);
        enter(cx);
        assert_eq!(*added.borrow(), ["app", "site", "docs"]);
    }

    const LONG: &str = "northwind-invoicing-partner-export-service-with-a-long-name";

    /// A page with a repository of a name longer than its side of the window, on the host said.
    struct Narrow(Option<CodeHost>);

    impl Render for Narrow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Narrow>) -> impl IntoElement {
            let props = NewProjectProps {
                seed: "seed".into(),
                name: "Northwind invoicing and the partner export, end to end".into(),
                ink: ProjectInk::Clay,
                taken: Vec::new(),
                made_of: ["northwind-app", LONG]
                    .map(|name| NewProjectRepository {
                        id: name.into(),
                        name: name.into(),
                        host: self.0.clone(),
                    })
                    .into(),
                reading: false,
                found: None,
                findings: Vec::new(),
                creating: false,
                create: None,
                needs_folder: None,
            };
            div()
                .w(gpui_kit::px(680.))
                .h(gpui_kit::px(900.))
                .child(NewProject::new(
                    "new",
                    props,
                    El::new().element(Button::new("way", "Way")),
                ))
        }
    }

    /// Whatever its mark is, a repository's long name takes a second line, so the page has nothing to scroll sideways to.
    #[test]
    fn a_repositorys_long_name_wraps_in_its_side() {
        let github = CodeHost {
            name: "GitHub".into(),
            brand: Some(Brand::GitHub),
        };
        for host in [None, Some(github)] {
            let mut app = TestAppContext::build(TestDispatcher::new(0), None);
            app.update(|cx| {
                gpui_kit::base::init(cx);
                althar_kit::fonts::load(cx);
                Theme::set(Appearance::Light, cx);
            });
            let given = host.clone();
            let (_, cx) = app.add_window_view(|window, cx| {
                let page = cx.new(|_| Narrow(given));
                gpui_kit::base::Root::new(page, window, cx)
            });
            cx.simulate_resize(gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(900.)));
            frame(cx);
            frame(cx);
            let nodes = cx.update(|window, _| observe::nodes(window));
            let of = |role| {
                (nodes.iter())
                    .find(|node| node.node.role() == role)
                    .expect("drawn")
                    .bounds
            };
            let (field, side) = (of(Role::TextInput), of(Role::Region));
            assert!(
                field.left() > side.left() && field.right() < side.right(),
                "{field:?} in {side:?}, on {host:?}"
            );
        }
    }
}
