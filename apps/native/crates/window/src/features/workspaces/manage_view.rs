//! Manage workspaces, drawn (the renderer's `ManageWorkspaces.tsx`): the kit's dialog, this computer first, then each
//! saved workspace's row with its ⋯ menu and its projects' shelf, and Undo under them after a Forget, laid out by the
//! renderer's own `ManageWorkspaces.module.css` through the kit's engine.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::elsewhere::model::{RemoteWorkspace, WorkspaceProjects};
use althar_kit::control::{focus_handle, focus_shows};
use althar_kit::css::{El, Module, State, el};
use althar_kit::foundations::{Icon, IconName, ProjectInk, ProjectMark};
use althar_kit::motion::list_motion::{Enter, Options as MotionOptions, list_motion};
use althar_kit::observe::Observe as _;
use althar_kit::primitives::{
    Align, Button, ButtonSize, ButtonVariant, Dialog, EscapeKey, IconButton, IconButtonSize,
    LineInput, LinkButton, LiveDot, Menu, MenuItem, MenuSeparator, MenuTone, Problem, ProblemSize,
    Spinner, SpinnerSize,
};
use althar_kit::theme::{ActiveTheme as _, colour};
use althar_words::{Part, words};
use gpui_kit::Focusable as _;
use gpui_kit::Styled as _;
use gpui_kit::base::input::{InputEditorStyle, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClipboardItem, Context, Div, ElementId, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Render, RenderOnce, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Subscription, Task, Window, div, px,
};

use super::connect_view::identity;
use super::edit::{Edit, EditHost};
use super::edit_view::connection;
use super::experimental::Experimental;
use super::manage::{Liveness, Manage, Row};

static STYLES: Module = Module::new("renderer/features/workspaces/ManageWorkspaces.module.css");

/// The longest a workspace's name is kept.
const LONGEST: usize = 120;

/// A name changed in place, bare in its own box (`NameField`): the name chosen whole as it opens, kept with Enter
/// and as the focus leaves it. The dialog has Escape.
#[derive(IntoElement)]
struct NameField {
    id: ElementId,
    name: SharedString,
    model: Rc<Manage>,
    /// Says it was kept, to what shows the name.
    kept: Rc<dyn Fn(&mut App)>,
}

impl RenderOnce for NameField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let first = self.name.clone();
        let line = window.use_keyed_state(ElementId::from((self.id.clone(), "line")), cx, {
            move |window, cx| InputState::new(window, cx).default_value(first)
        });
        let heard = window.use_keyed_state(ElementId::from((self.id.clone(), "heard")), cx, {
            |_, _| None::<Subscription>
        });
        if heard.read(cx).is_none() {
            let (model, kept) = (self.model.clone(), self.kept.clone());
            let hearing = window.subscribe(&line, cx, move |line, event, window, cx| match event {
                InputEvent::Change => {
                    let mut typed = line.read(cx).value();
                    // What is typed past it isn't shown either, or it would seem kept.
                    if typed.chars().count() > LONGEST {
                        typed = typed.chars().take(LONGEST).collect::<String>().into();
                        line.update(cx, |line, cx| line.set_value(typed.clone(), window, cx));
                    }
                    model.type_name(&typed);
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    model.keep_name();
                    kept(cx);
                }
                _ => {}
            });
            heard.update(cx, |heard, _| *heard = Some(hearing));
            // Once it is drawn, past the menu giving the focus back to the button it was opened from.
            let line = line.downgrade();
            window.on_next_frame(move |window, cx| {
                let _ = line.update(cx, |line, cx| {
                    line.focus(window, cx);
                    line.select_all(window, cx);
                });
            });
        }
        let theme = cx.theme().tokens;
        line.update(cx, |line, _| {
            line.set_editor_style(InputEditorStyle {
                foreground: colour(theme.t_1),
                muted_foreground: colour(theme.t_3),
                caret: colour(theme.t_1),
                selection: colour(theme.selection),
                ..InputEditorStyle::default()
            })
        });
        let value = line.read(cx).value();
        div()
            .id(self.id)
            .track_focus(&line.read(cx).focus_handle(cx))
            .role(Role::TextInput)
            .aria_label(words().app.connections.manage_workspaces.name)
            .when(!value.is_empty(), |field| field.aria_value(value))
            .flex_1()
            .min_w(px(0.))
            .child(LineInput::new(&line).spell_check(false))
            .observe()
    }
}

/// What closes the dialog.
type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// Manage workspaces, as a window shows it over its screens.
pub struct ManageWorkspaces {
    model: Rc<Manage>,
    close: Close,
    /// What Connect a workspace opens, where the app gives it.
    connect: Option<Close>,
    /// What Edit connection checks and keeps by, where the app gives it.
    edit_host: Option<Rc<dyn EditHost>>,
    experimental: Experimental,
    /// The connection being changed, in place of its row's shelf.
    editing: Rc<RefCell<Option<Rc<Edit>>>>,
    /// The paired workspace whose connection was to be edited: it is paired anew instead.
    pairing: Option<String>,
    /// The workspace whose identity was copied a moment ago.
    copied: Option<(String, Task<()>)>,
    /// Takes Undo away once it has stood long enough.
    undoing: Option<Task<()>>,
    /// A security key's setup, by the workspace it is for.
    key: Option<(String, KeySetup)>,
    /// Whose ⋯ menu is open.
    more: HashMap<String, bool>,
    /// What takes focus as it opens: the dialog itself, not its first project, so opening it puts none under Enter
    /// (`useQuietFocus`).
    quiet: Option<FocusHandle>,
}

/// How setting a security key up is going, in the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
enum KeySetup {
    Opening,
    Opened,
    Failed(String),
}

/// How long a copy says it was, in milliseconds.
/// How long Undo stands after a Forget.
const UNDO_FOR: std::time::Duration = std::time::Duration::from_secs(8);

const COPIED: std::time::Duration = std::time::Duration::from_millis(1_600);

impl ManageWorkspaces {
    /// New project on a workspace, from its shelf: the dialog away first, as its projects open.
    fn new_on(&self, id: &str) -> Option<Close> {
        let (model, close, id) = (self.model.clone(), self.close.clone(), id.to_owned());
        Some(Rc::new(move |window: &mut Window, cx: &mut App| {
            close(window, cx);
            model.open_new(&id);
        }))
    }

    pub fn new(
        model: Rc<Manage>,
        close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ManageWorkspaces {
        ManageWorkspaces {
            model,
            close: Rc::new(close),
            connect: None,
            edit_host: None,
            experimental: Experimental::default(),
            editing: Rc::default(),
            undoing: None,
            pairing: None,
            copied: None,
            key: None,
            more: HashMap::new(),
            quiet: None,
        }
    }

    /// What Edit connection checks and keeps by: given, each workspace reached over SSH offers it.
    pub fn on_edit(mut self, host: Rc<dyn EditHost>) -> ManageWorkspaces {
        self.edit_host = Some(host);
        self
    }

    /// Whether it says that workspaces are experimental, as claimed.
    pub fn saying(mut self, experimental: Experimental) -> ManageWorkspaces {
        self.experimental = experimental;
        self
    }

    /// What Connect a workspace opens.
    pub fn on_connect(
        mut self,
        connect: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ManageWorkspaces {
        self.connect = Some(Rc::new(connect));
        self
    }
}

fn ink_of(name: &str) -> ProjectInk {
    serde_json::from_value(serde_json::Value::String(name.to_owned())).unwrap_or(ProjectInk::Clay)
}

/// Opens a workspace on a project of it, or its home.
type OpensProject = Rc<dyn Fn(Option<String>, &mut Window, &mut App)>;

/// A button the engine draws on `host`, reached by Tab, with the kit's ring while the keyboard has it.
pub(super) fn reached(
    button: El,
    id: impl Into<ElementId>,
    window: &mut Window,
    cx: &mut App,
) -> (El, Stateful<Div>) {
    let id = id.into();
    let focus = focus_handle(&id, window, cx);
    let shows = focus.is_focused(window) && focus_shows(window);
    let host = div()
        .id(id)
        .role(Role::Button)
        .track_focus(&focus.clone().tab_index(0).tab_stop(true));
    (
        button
            .tag("button")
            .state(State::Focus, shows)
            .state(State::FocusVisible, shows),
        host,
    )
}

/// A workspace's projects, as marks; or why there are none to show.
fn shelf(
    key: &str,
    projects: Option<WorkspaceProjects>,
    live: bool,
    open: OpensProject,
    new: Option<Close>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let text = words().app.connections.manage_workspaces;
    let Some(projects) = projects else {
        return el(&STYLES, "empty").tag("p").text(if key == "local" {
            text.unread_local
        } else {
            text.unread
        });
    };
    if projects.list.is_empty() {
        // "No projects yet. New project", the link where the sentence puts it.
        let welcome = open.clone();
        let link = LinkButton::new(format!("new-{key}"), text.new_project)
            .on_click(move |_, window, cx| welcome(None, window, cx));
        let mut empty = el(&STYLES, "empty").tag("p");
        for part in text.no_projects(link) {
            empty = match part {
                Part::Words(said) => empty.text(said.into_owned()),
                Part::Item(link) => empty.inline(link),
            };
        }
        return empty;
    }
    let alive = live && projects.live;
    let mut shelf = el(&STYLES, "shelf")
        .tag("ul")
        .when(!alive, |it| it.attr("data-rest", "true"));
    for project in projects.list {
        let opening = open.clone();
        let id = project.id.clone();
        let (button, host) = reached(
            el(&STYLES, "project"),
            format!("project-{key}-{}", project.id),
            window,
            cx,
        );
        shelf = shelf.child(
            El::new().tag("li").child(
                button
                    .on(host.on_click(move |_, window, cx| {
                        opening(Some(id.clone()), window, cx);
                    }))
                    .observed()
                    .child(
                        el(&STYLES, "mark").styling(
                            ProjectMark::new(project.id.clone(), ink_of(&project.ink))
                                .size(28.)
                                .running(alive && project.working > 0)
                                .yours(alive && project.yours > 0)
                                .quiet(!alive),
                        ),
                    )
                    .child(
                        el(&STYLES, "projectName")
                            .tag("span")
                            .attr("title", project.name.clone())
                            .text(project.name.clone()),
                    )
                    .when(alive, |button| {
                        button.child(
                            el(&STYLES, "doing").tag("span").text(
                                words()
                                    .app
                                    .connections
                                    .manage_workspaces
                                    .doing(project.working as f64, project.yours as f64),
                            ),
                        )
                    }),
            ),
        );
    }
    let text = words().app.connections.manage_workspaces;
    shelf.when_some(new, |shelf, new| {
        let (button, host) = reached(
            el(&STYLES, "project").class(&STYLES, "adding"),
            format!("project-{key}-new"),
            window,
            cx,
        );
        shelf.child(
            El::new().tag("li").child(
                button
                    .on(host
                        .aria_label(text.new_project)
                        .on_click(move |_, window, cx| new(window, cx)))
                    .observed()
                    .child(
                        el(&STYLES, "addMark").tag("span").child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(IconName::Plus).size(14.)),
                        ),
                    )
                    .child(
                        el(&STYLES, "projectName")
                            .tag("span")
                            .text(text.new_project),
                    ),
            ),
        )
    })
}

impl ManageWorkspaces {
    fn row(&self, row: Row, window: &mut Window, cx: &mut Context<ManageWorkspaces>) -> El {
        let text = words().app.connections.manage_workspaces;
        let workspace = row.workspace.clone();
        let id = workspace.id.clone();
        let glyph = match (row.live, &workspace.reach) {
            (Liveness::Down, _) => IconName::Unlinked,
            (_, althar_client::elsewhere::model::Reach::Wsl { .. }) => IconName::Terminal,
            _ => IconName::Home,
        };
        let model = self.model.clone();
        let close = self.close.clone();
        let opening: Rc<dyn Fn(Option<String>)> = {
            let model = model.clone();
            let id = id.clone();
            Rc::new(move |project| model.open(&id, project.as_deref()))
        };
        let mut menu = Menu::new(
            format!("more-{id}"),
            IconButton::new(
                format!("more-button-{id}"),
                IconName::More,
                text.more(&workspace.name),
            )
            .size(IconButtonSize::Small),
            workspace.name.clone(),
        )
        .align(Align::End)
        .on_open_change({
            let (entity, id) = (cx.entity().downgrade(), id.clone());
            move |open, _, cx| {
                let id = id.clone();
                let _ = entity.update(cx, |this, cx| {
                    this.more.insert(id, open);
                    cx.notify();
                });
            }
        });
        if !row.own {
            let apart: Rc<dyn Fn()> = {
                let (model, id) = (model.clone(), id.clone());
                Rc::new(move || model.open_apart(&id))
            };
            let (opening, close, on_its_own) = (opening.clone(), close.clone(), apart.clone());
            menu = menu.child(MenuItem::new(text.open).icon(IconName::External).on_select(
                move |pick, window, cx| {
                    close(window, cx);
                    if pick.apart {
                        on_its_own();
                    } else {
                        opening(None);
                    }
                },
            ));
            let close = self.close.clone();
            let item = MenuItem::new(text.open_new_window).icon(IconName::Tab);
            menu = menu.child(item.on_select(move |_, window, cx| {
                close(window, cx);
                apart();
            }));
        }
        {
            let model = model.clone();
            let workspace = workspace.clone();
            let entity = cx.entity().downgrade();
            menu = menu.child(MenuItem::new(text.rename).icon(IconName::Pencil).on_select(
                move |_, _, cx| {
                    model.edit(Some(&workspace));
                    if let Some(shown) = entity.upgrade() {
                        shown.update(cx, |_, cx| cx.notify());
                    }
                },
            ));
        }
        if workspace.https().is_some() {
            let (entity, id) = (cx.entity().downgrade(), id.clone());
            menu = menu.child(
                MenuItem::new(text.edit_connection)
                    .icon(IconName::Plug)
                    .on_select(move |_, _, cx| {
                        let _ = entity.update(cx, |this, cx| {
                            this.editing.borrow_mut().take();
                            this.pairing = Some(id.clone());
                            cx.notify();
                        });
                    }),
            );
            if row.own && row.live == Liveness::Live {
                let (entity, opening) = (
                    cx.entity().downgrade(),
                    matches!(&self.key, Some((on, KeySetup::Opening)) if *on == workspace.id),
                );
                let on = workspace.id.clone();
                menu = menu.child(
                    MenuItem::new(text.key.set_up)
                        .icon(IconName::Lock)
                        .disabled(opening)
                        .on_select(move |_, _, cx| {
                            let _ = entity.update(cx, |this, cx| this.set_up_key(on.clone(), cx));
                        }),
                );
            }
        }
        if let Some(host) = self.edit_host.clone().filter(|_| workspace.ssh().is_some()) {
            let editing = self.editing.clone();
            let workspace = workspace.clone();
            let entity = cx.entity().downgrade();
            menu = menu.child(
                MenuItem::new(text.edit_connection)
                    .icon(IconName::Plug)
                    .on_select(move |_, _, cx| {
                        *editing.borrow_mut() = Edit::new(host.clone(), workspace.clone());
                        let _ = entity.update(cx, |this, cx| {
                            this.pairing = None;
                            cx.notify();
                        });
                    }),
            );
        }
        let forgetting = {
            let model = model.clone();
            let workspace = workspace.clone();
            let entity = cx.entity().downgrade();
            move |_: althar_kit::primitives::MenuPick, _: &mut Window, cx: &mut App| {
                let going = model.forget(&workspace);
                // Gone at once; told again once the app has forgotten it, or couldn't.
                if let Some(shown) = entity.upgrade() {
                    shown.update(cx, |_, cx| cx.notify());
                }
                let (undone, id) = (model.clone(), workspace.id.clone());
                let _ = entity.update(cx, |this, cx| {
                    // Forgotten again meanwhile, or another, Undo is that one's from then.
                    this.undoing = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(UNDO_FOR).await;
                        if undone.settled(&id) {
                            let _ = this.update(cx, |_, cx| cx.notify());
                        }
                    }));
                });
                let entity = entity.clone();
                cx.spawn(async move |cx| {
                    going.await;
                    let _ = entity.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        };
        {
            let (entity, on) = (cx.entity().downgrade(), workspace.clone());
            menu = menu.child(
                MenuItem::new(text.copy_identity)
                    .icon(IconName::Copy)
                    .on_select(move |_, _, cx| {
                        let _ = entity.update(cx, |this, cx| this.copy_identity(&on, cx));
                    }),
            );
        }
        menu = menu.child(MenuSeparator::new()).child(
            MenuItem::new(text.forget)
                .icon(IconName::Remove)
                .tone(MenuTone::Danger)
                .on_select(forgetting),
        );
        el(&STYLES, "workspace")
            .tag("li")
            .id(format!("workspace-{id}"))
            .child(
                el(&STYLES, "head")
                    .child(
                        el(&STYLES, "glyph")
                            .tag("span")
                            .when(row.live == Liveness::Down, |it| {
                                it.attr("data-down", "true")
                            })
                            .child(El::new().tag("svg").styling(Icon::new(glyph).size(15.))),
                    )
                    .child(
                        el(&STYLES, "words")
                            .tag("span")
                            .map(|words| {
                                if model.editing().as_deref() == Some(id.as_str()) {
                                    // Kept as it's left with Enter, put back with Escape (`NameField`).
                                    words.child(el(&STYLES, "nameField").tag("input").element(
                                        NameField {
                                            id: format!("name-{id}").into(),
                                            name: workspace.name.clone().into(),
                                            model: model.clone(),
                                            kept: {
                                                let entity = cx.entity().downgrade();
                                                Rc::new(move |cx| {
                                                    let _ = entity.update(cx, |_, cx| cx.notify());
                                                })
                                            },
                                        },
                                    ))
                                } else {
                                    words.child(
                                        el(&STYLES, "name")
                                            .tag("span")
                                            .attr("title", workspace.name.clone())
                                            .text(workspace.name.clone()),
                                    )
                                }
                            })
                            .child(match &self.copied {
                                Some((on, _)) if *on == id => el(&STYLES, "host")
                                    .tag("span")
                                    .on(div().id(format!("copied-{id}")).role(Role::Status))
                                    .text(text.identity_copied),
                                _ => el(&STYLES, "host")
                                    .tag("span")
                                    .attr("title", row.place.clone())
                                    .when(workspace.wsl().is_some(), |host| {
                                        host.attr("data-words", "true")
                                    })
                                    .text(row.place.clone()),
                            }),
                    )
                    .child(
                        el(&STYLES, "status")
                            .tag("span")
                            .when(row.live == Liveness::Down, |it| {
                                it.attr("data-down", "true")
                            })
                            .when(row.live == Liveness::Live, |status| {
                                status
                                    .element(LiveDot::new(format!("live-{id}")).into_any_element())
                            })
                            .when(row.live == Liveness::Connecting, |status| {
                                status.element(
                                    LiveDot::new(format!("live-{id}"))
                                        .ping(true)
                                        .into_any_element(),
                                )
                            })
                            .when(row.live == Liveness::Down, |status| {
                                status.child(el(&STYLES, "dropped").tag("span"))
                            })
                            .text(row.status.clone()),
                    )
                    // The ⋯ shows as the workspace is pointed at, holds the focus or has its menu open.
                    .child(
                        el(&STYLES, "more")
                            .when(self.more.get(&id).copied() == Some(true), |more| {
                                more.attr("data-state", "open")
                            })
                            .element(menu.into_any_element()),
                    ),
            )
            .when_some(self.key_line(&id, cx), El::child)
            .child(if self.pairing.as_deref() == Some(id.as_str()) {
                self.pair_anew(&workspace, cx)
            } else {
                match self
                    .editing
                    .borrow()
                    .clone()
                    .filter(|edit| edit.workspace().id == id)
                {
                    Some(edit) => {
                        let entity = cx.entity().downgrade();
                        let changed: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
                            let _ = entity.update(cx, |_, cx| cx.notify());
                        });
                        let editing = self.editing.clone();
                        let done = {
                            let changed = changed.clone();
                            Rc::new(move |_: &mut Window, cx: &mut App| {
                                editing.borrow_mut().take();
                                changed(cx);
                            })
                        };
                        connection(&edit, changed, done)
                    }
                    None => shelf(
                        &id,
                        row.projects,
                        row.live == Liveness::Live,
                        // Away first, as from the menu: the window goes to it with nothing over it.
                        Rc::new(move |project, window, cx| {
                            close(window, cx);
                            opening(project);
                        }),
                        self.new_on(&id),
                        window,
                        cx,
                    ),
                }
            })
    }

    fn copy_identity(&mut self, workspace: &RemoteWorkspace, cx: &mut Context<ManageWorkspaces>) {
        cx.write_to_clipboard(ClipboardItem::new_string(workspace.workspace_id.clone()));
        let putting_back = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            });
        });
        self.copied = Some((workspace.id.clone(), putting_back));
        cx.notify();
    }

    /// Sets a security key up for the workspace's permission answers: in the browser, from a page the workspace serves.
    fn set_up_key(&mut self, id: String, cx: &mut Context<ManageWorkspaces>) {
        let Some(enrolling) = self.model.enroll_key() else {
            return;
        };
        self.key = Some((id.clone(), KeySetup::Opening));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let now = match enrolling.await {
                Ok(()) => KeySetup::Opened,
                Err(why) => KeySetup::Failed(why),
            };
            let _ = this.update(cx, |this, cx| {
                this.key = Some((id, now));
                cx.notify();
            });
        })
        .detach();
    }

    /// The line under a workspace while the browser has its key, or why it hasn't.
    fn key_line(&self, id: &str, cx: &mut Context<ManageWorkspaces>) -> Option<El> {
        let text = words().app.connections.manage_workspaces.key;
        let (_, setup) = self.key.as_ref().filter(|(on, _)| on == id)?;
        let line = |mark: El, said: &'static str| {
            el(&STYLES, "keyLine")
                .tag("output")
                .on(div().id("workspace-key").role(Role::Status))
                .child(mark)
                .child(El::new().tag("span").text(said))
        };
        Some(match setup {
            KeySetup::Opening => line(
                El::new().element(Spinner::new("workspace-key-spinner").size(SpinnerSize::Small)),
                text.opening,
            ),
            KeySetup::Opened => line(
                el(&STYLES, "keyMark")
                    .tag("svg")
                    .styling(Icon::new(IconName::External).size(12.)),
                text.opened,
            ),
            KeySetup::Failed(why) => {
                let (entity, on) = (cx.entity().downgrade(), id.to_owned());
                let again =
                    LinkButton::new("workspace-key-again", text.again).on_click(move |_, _, cx| {
                        let _ = entity.update(cx, |this, cx| this.set_up_key(on.clone(), cx));
                    });
                el(&STYLES, "keyProblem").element(
                    Problem::new("workspace-key-problem", why.clone())
                        .size(ProblemSize::Small)
                        .action(again),
                )
            }
        })
    }

    /// A paired workspace's connection isn't changed: it is paired anew, with its identity to know it by.
    fn pair_anew(&self, workspace: &RemoteWorkspace, cx: &mut Context<ManageWorkspaces>) -> El {
        let text = words().app.connections.manage_workspaces;
        let entity = cx.entity().downgrade();
        let connect = self.connect.clone();
        el(&STYLES, "edit")
            .child(El::new().tag("p").text(text.repair))
            .child(identity(&workspace.workspace_id))
            .child(
                el(&STYLES, "done")
                    .element(
                        Button::new("pair-close", text.close)
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, _, cx| {
                                let _ = entity.update(cx, |this, cx| {
                                    this.pairing = None;
                                    cx.notify();
                                });
                            }),
                    )
                    .element(
                        Button::new("pair-new", text.pair_new)
                            .size(ButtonSize::Small)
                            .on_click(move |_, window, cx| {
                                if let Some(connect) = &connect {
                                    connect(window, cx);
                                }
                            }),
                    ),
            )
    }
}

impl Render for ManageWorkspaces {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<ManageWorkspaces>,
    ) -> impl IntoElement {
        let text = words().app.connections.manage_workspaces;
        let close = self.close.clone();
        let done = self.close.clone();
        let model = self.model.clone();
        let rows: Vec<Row> = model.rows();
        // The rows move as one: one connected grows in, and those under one forgotten close up. It goes at once: the
        // web's fading copy is drawn below its dialogs, so never seen here.
        let keys = (std::iter::once("workspace-local".into()))
            .chain(
                rows.iter()
                    .map(|row| format!("workspace-{}", row.workspace.id).into()),
            )
            .chain(std::iter::once("workspace-add".into()))
            .collect();
        let lists = list_motion(
            "manage-motion",
            vec![("workspaces".into(), keys)],
            MotionOptions {
                enter: Enter::Grow,
                ..MotionOptions::default()
            },
            window,
            cx,
        );
        let paper = colour(cx.theme().tokens.paper);
        let moving = |item: El, key: SharedString| {
            let lists = lists.clone();
            (item.on(div().id(key.clone())))
                .finish(move |host| lists.item(key, host).backdrop(paper).into_any_element())
        };
        let mut list = el(&STYLES, "workspaces").tag("ul").child(
            moving(el(&STYLES, "workspace").tag("li"), "workspace-local".into())
                .child(
                    el(&STYLES, "head")
                        .child(
                            el(&STYLES, "glyph").tag("span").child(
                                El::new()
                                    .tag("svg")
                                    .styling(Icon::new(IconName::Computer).size(15.)),
                            ),
                        )
                        .child(
                            el(&STYLES, "words")
                                .tag("span")
                                .child(el(&STYLES, "name").tag("span").text(text.this_computer)),
                        )
                        .when(model.here_is_local(), |head| {
                            head.child(
                                el(&STYLES, "status")
                                    .tag("span")
                                    .element(LiveDot::new("live-local").into_any_element())
                                    .text(text.this_window),
                            )
                        }),
                )
                .child(shelf(
                    "local",
                    model.local_projects(),
                    true,
                    {
                        let (model, close) = (model.clone(), self.close.clone());
                        Rc::new(move |project, window, cx| {
                            close(window, cx);
                            model.open("local", project.as_deref());
                        })
                    },
                    self.new_on("local"),
                    window,
                    cx,
                )),
        );
        for row in rows {
            let key = format!("workspace-{}", row.workspace.id).into();
            list = list.child(moving(self.row(row, window, cx), key));
        }
        let (button, host) = reached(el(&STYLES, "add"), "connect-workspace", window, cx);
        list = list.child(
            moving(el(&STYLES, "workspace").tag("li"), "workspace-add".into()).child(
                button
                    .on({
                        let connect = self.connect.clone();
                        host.on_click(move |_, window, cx| {
                            if let Some(connect) = &connect {
                                connect(window, cx);
                            }
                        })
                    })
                    .observed()
                    .child(
                        el(&STYLES, "glyph").tag("span").child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(IconName::Plus).size(15.)),
                        ),
                    )
                    .text(text.connect),
            ),
        );
        let undo = model.last().map(|last| {
            let model = model.clone();
            let entity = cx.entity().downgrade();
            el(&STYLES, "undo")
                .tag("output")
                .child(
                    el(&STYLES, "undoWords")
                        .tag("span")
                        .text(text.forgot(&last.workspace.name)),
                )
                .element(
                    Button::new("undo-forget", text.undo)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, _, cx| {
                            let back = model.undo();
                            let entity = entity.clone();
                            cx.spawn(async move |cx| {
                                back.await;
                                let _ = entity.update(cx, |_, cx| cx.notify());
                            })
                            .detach();
                        })
                        .into_any_element(),
                )
        });
        // While a name is being changed, Enter keeps it and Escape puts it back, before the dialog takes either.
        let connecting = self
            .editing
            .borrow()
            .clone()
            .filter(|edit| edit.dirty() && !edit.checking());
        let keeping_connection = connecting.map(|edit| {
            let entity = cx.entity().downgrade();
            move |_: &mut Window, cx: &mut App| {
                let going = edit.save();
                let _ = entity.update(cx, |_, cx| cx.notify());
                let entity = entity.clone();
                cx.spawn(async move |cx| {
                    going.await;
                    let _ = entity.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        });
        // Escape puts back what was typed, and goes back to the row where nothing was: only then is it the dialog's.
        let open = self.editing.borrow().is_some() || self.pairing.is_some();
        let resetting_connection = open.then(|| {
            let entity = cx.entity().downgrade();
            move |key: &mut EscapeKey, _: &mut Window, cx: &mut App| {
                key.prevent_default();
                let _ = entity.update(cx, |this, cx| {
                    let edit = this.editing.borrow().clone();
                    match edit.filter(|edit| edit.dirty()) {
                        Some(edit) => edit.reset(),
                        None => {
                            if let Some(edit) = this.editing.borrow_mut().take() {
                                edit.reset();
                            }
                            this.pairing = None;
                        }
                    }
                    cx.notify();
                });
            }
        });
        let keeping = model.editing().is_some().then(|| {
            let model = model.clone();
            let entity = cx.entity().downgrade();
            move |_: &mut Window, cx: &mut App| {
                model.keep_name();
                let _ = entity.update(cx, |_, cx| cx.notify());
            }
        });
        let escaping = model.editing().is_some().then(|| {
            let model = model.clone();
            let entity = cx.entity().downgrade();
            move |key: &mut EscapeKey, _: &mut Window, cx: &mut App| {
                key.prevent_default();
                model.edit(None);
                let _ = entity.update(cx, |_, cx| cx.notify());
            }
        });
        let problem = model.problem();
        let quiet = (self.quiet)
            .get_or_insert_with(|| cx.focus_handle().tab_stop(false))
            .clone();
        Dialog::new("manage-workspaces", text.title, move |window, cx| {
            close(window, cx)
        })
        .width(600.)
        .tall(true)
        .actions([Button::new("manage-done", text.done)
            .on_click(move |_, window, cx| done(window, cx))
            .into_any_element()])
        .when_some(self.experimental.notice(&STYLES), |dialog, notice| {
            dialog.child(notice.into_any_element())
        })
        .auto_focus(&quiet)
        .child(div().w_full().track_focus(&quiet).child(lists.root(list)))
        .when_some(problem, |dialog, problem| {
            dialog.child(Problem::new("manage-problem", problem).into_any_element())
        })
        .when_some(undo, |dialog, undo| dialog.child(undo.into_any_element()))
        .when_some(keeping, |dialog, keeping| dialog.on_submit(keeping))
        .when_some(keeping_connection, |dialog, keeping| {
            dialog.on_submit(keeping)
        })
        .when_some(resetting_connection, |dialog, resetting| {
            dialog.on_escape_key_down(resetting)
        })
        .when_some(escaping, |dialog, escaping| {
            dialog.on_escape_key_down(escaping)
        })
    }
}
