//! `screens/NewProject`: a project before it is made, in a tab of its own. The page is the project as it takes shape: on
//! the left its mark, large, in a wash of its colour, its name in the size of a title, its colour and what it is made of;
//! on the right the consumer's own setup of where its code comes from ([`NewProject::side`]), with what reading its
//! folders found and what this computer has named like it under it, and Create in the foot.
//!
//! - The web's page draws its folders itself where it is given no `side` (its zone, the folders' rows, those on a host);
//!   the app always gives one, so that way is not here.
//! - What was typed and pressed is told by the consumer's handlers; what is missing as Create is pressed is the page's own.

use std::{path::PathBuf, rc::Rc};

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _},
    control::{focus_as_drawn, focus_handle},
    css::{El, Module, State, el},
    dom::{Scroller, drag_over::takes_files},
    foundations::{
        BrandMark, CodeHost, Icon, IconName, ProjectInk, ProjectMark, device::device, keys, mod_key,
    },
    observe::{Observe as _, say_focus},
    primitives::{
        Button, ButtonSize, ButtonVariant, Heading, HeadingLevel, InkSwatches, LineInput,
        LinkButton, Problem, ProblemSize, Provide, VisuallyHidden, overlaid,
    },
    theme::colour,
};
use althar_words::{
    Part,
    types::{KitScreensNewProjectOn, NewProjectText},
    words,
};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, ExternalPaths, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    base::input::{InputEditorStyle, InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
    px,
};

static STYLES: Module = Module::new("screens/NewProject/NewProject.module.css");

/// The page's words, on this computer, with the keys this system has.
pub fn new_project_text() -> NewProjectText {
    words().kit.screens.new_project(&KitScreensNewProjectOn {
        this: device().this,
        create_kbd: &mod_key(keys().r#return),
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

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnWords = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type OnInk = Rc<dyn Fn(ProjectInk, &mut Window, &mut App)>;
type OnDrop = Rc<dyn Fn(&[PathBuf], &mut Window, &mut App)>;

/// A project being made in its own tab: its name, mark and colour, and where its code comes from.
#[derive(IntoElement)]
pub struct NewProject {
    id: ElementId,
    props: NewProjectProps,
    side: El,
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
    /// side's room.
    pub fn new(id: impl Into<ElementId>, props: NewProjectProps, side: El) -> NewProject {
        NewProject {
            id: id.into(),
            props,
            side,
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
    /// A repository's Add was pressed: where it was among them, and its focus. The row goes with it.
    refocus: Option<(usize, FocusHandle)>,
}

fn sub(id: &ElementId, name: impl Into<SharedString>) -> ElementId {
    (id.clone(), name.into()).into()
}

impl RenderOnce for NewProject {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = new_project_text();
        let (id, p) = (self.id.clone(), self.props);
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
        // The tab opens to be named.
        if !kept.read(cx).opened {
            kept.update(cx, |kept, _| kept.opened = true);
            focus_as_drawn(&field, window, cx);
        }

        let named: SharedString = p.name.trim().to_owned().into();
        let missing = kept
            .read(cx)
            .missing
            .filter(|missing| *missing == Missing::Name || p.made_of.is_empty());
        let create: Then = {
            let (kept, field, on_create) = (kept.clone(), field.clone(), self.on_create.clone());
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
                    "enter" if keystroke.modifiers.secondary(cx) => create(window, cx),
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
                    .overflow_y_scroll())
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
        let below = (!p.findings.is_empty() || offers).then(|| {
            el(&STYLES, "below")
                .when(!p.findings.is_empty(), |below| {
                    below.child(findings(&id, &t, &p.findings, self.on_connect.as_ref()))
                })
                .when_some(p.found.filter(|_| offers), |below, found| {
                    let all = kept.read(cx).all;
                    let more = {
                        let kept = kept.clone();
                        Rc::new(move |window: &mut Window, cx: &mut App| {
                            kept.update(cx, |kept, _| kept.all = true);
                            window.refresh();
                        })
                    };
                    below.child(found_rows(
                        &id,
                        &t,
                        found,
                        (all, &kept),
                        self.on_add.as_ref(),
                        more,
                        (window, cx),
                    ))
                })
        });
        let said = match (self.error, missing) {
            (Some(error), _) => Some(error),
            (None, Some(Missing::Folder)) => Some(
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

        el(&STYLES, if over { "page over" } else { "page" })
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
                            .element(hidden_heading(
                                sub(&id, "folders"),
                                HeadingLevel::H2,
                                t.folders.clone(),
                            ))
                            .element(Provide::new(Rc::new(Scroller(scroll)), self.side))
                            .when_some(below, El::child),
                    )
                    .child(foot),
            )
    }
}

/// A heading only a screen reader hears, as the web's `VisuallyHidden` holds one.
fn hidden_heading(id: ElementId, level: HeadingLevel, words: String) -> AnyElement {
    div()
        .id(id.clone())
        .role(Role::Heading)
        .aria_level(level.rank())
        .aria_label(words.clone())
        .absolute()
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
        .element(div().w_full().min_w(px(0.)).child(LineInput::new(line)))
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
        let row = el(&STYLES, "finding").tag("li");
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
    el(&STYLES, class)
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

/// A row added takes its button with it: the focus it had goes to the button now in its place, so the keys still have
/// the page.
fn refocus(kept: &Entity<Kept>, adds: &[FocusHandle], window: &mut Window, cx: &mut App) {
    let Some((at, pressed)) = kept.read(cx).refocus.clone() else {
        return;
    };
    if adds.contains(&pressed) {
        return;
    }
    kept.update(cx, |kept, _| kept.refocus = None);
    if window.focused(cx).is_some_and(|focus| focus != pressed) {
        return;
    }
    if let Some(next) = adds.get(at.min(adds.len().saturating_sub(1))) {
        focus_as_drawn(next, window, cx);
    }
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
) -> El {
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
    refocus(kept, &adds, window, cx);
    let mut next = adds.into_iter().enumerate();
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
                        kept.update(cx, |kept, _| kept.refocus = Some((at, focus.clone())));
                        on(&one.id, window, cx);
                    });
                }
                row.element(add)
            }
        }
    });
    section(id, "found", "found", title)
        .child(
            el(&STYLES, "foundRows")
                .tag("ul")
                .on(div().id(sub(id, "found-rows")).role(Role::List))
                .observed()
                .children(rows),
        )
        .when(!all && left > 0, |section| {
            section.child(
                el(&STYLES, "more").tag("p").element(
                    LinkButton::new(sub(id, "more"), t.more(left as f64))
                        .on_click(move |_, window, cx| show_all(window, cx)),
                ),
            )
        })
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::{Appearance, Theme, observe, primitives::Button};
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
}
