//! Manage workspaces, drawn (the renderer's `ManageWorkspaces.tsx`): the kit's dialog, this computer first, then each
//! saved workspace's row with its ⋯ menu and its projects' shelf, and Undo under them after a Forget, laid out by the
//! renderer's own `ManageWorkspaces.module.css` through the kit's engine.
//!
//! Stood in for until they're ported: a connection not over SSH's Edit connection (pairing anew), the security key's
//! setup, and `ListMotion`'s rows growing in.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::elsewhere::model::WorkspaceProjects;
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName, ProjectInk, ProjectMark};
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, Dialog, EscapeKey, Field, IconButton, IconButtonSize,
    LinkButton, LiveDot, Menu, MenuItem, MenuTone, Problem,
};
use althar_words::{Part, words};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, InteractiveElement, IntoElement, ParentElement, Render, Role,
    StatefulInteractiveElement as _, Window, div,
};

use super::edit::{Edit, EditHost};
use super::edit_view::connection;
use super::manage::{Liveness, Manage, Row};

static STYLES: Module = Module::new("renderer/features/workspaces/ManageWorkspaces.module.css");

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
    /// The connection being changed, in place of its row's shelf.
    editing: Rc<RefCell<Option<Rc<Edit>>>>,
}

impl ManageWorkspaces {
    pub fn new(
        model: Rc<Manage>,
        close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ManageWorkspaces {
        ManageWorkspaces {
            model,
            close: Rc::new(close),
            connect: None,
            edit_host: None,
            editing: Rc::default(),
        }
    }

    /// What Edit connection checks and keeps by: given, each workspace reached over SSH offers it.
    pub fn on_edit(mut self, host: Rc<dyn EditHost>) -> ManageWorkspaces {
        self.edit_host = Some(host);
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

/// A workspace's projects, as marks; or why there are none to show.
fn shelf(
    key: &str,
    projects: Option<WorkspaceProjects>,
    live: bool,
    local: bool,
    open: Rc<dyn Fn(Option<String>)>,
) -> El {
    let text = words().app.connections.manage_workspaces;
    let Some(projects) = projects else {
        return el(&STYLES, "empty").tag("p").text(if local {
            text.unread_local
        } else {
            text.unread
        });
    };
    if projects.list.is_empty() {
        // "No projects yet. New project", the link where the sentence puts it.
        let welcome = open.clone();
        let link = LinkButton::new(format!("new-{key}"), text.new_project)
            .on_click(move |_, _, _| welcome(None));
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
        shelf = shelf.child(
            El::new().tag("li").child(
                el(&STYLES, "project")
                    .tag("button")
                    .on(div()
                        .id(format!("project-{key}-{}", project.id))
                        .role(Role::Button)
                        .on_click(move |_, _, _| opening(Some(id.clone()))))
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
    shelf
}

impl ManageWorkspaces {
    fn row(&self, row: Row, cx: &mut Context<ManageWorkspaces>) -> El {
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
        );
        if !row.own {
            let opening = opening.clone();
            let close = close.clone();
            menu = menu.child(MenuItem::new(text.open).icon(IconName::External).on_select(
                move |_, window, cx| {
                    close(window, cx);
                    opening(None);
                },
            ));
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
        if let Some(host) = self.edit_host.clone().filter(|_| workspace.ssh().is_some()) {
            let editing = self.editing.clone();
            let workspace = workspace.clone();
            let entity = cx.entity().downgrade();
            menu = menu.child(
                MenuItem::new(text.edit_connection)
                    .icon(IconName::Plug)
                    .on_select(move |_, _, cx| {
                        *editing.borrow_mut() = Edit::new(host.clone(), workspace.clone());
                        let _ = entity.update(cx, |_, cx| cx.notify());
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
                let entity = entity.clone();
                cx.spawn(async move |cx| {
                    going.await;
                    let _ = entity.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        };
        menu = menu.child(
            MenuItem::new(text.forget)
                .icon(IconName::Remove)
                .tone(MenuTone::Danger)
                .on_select(forgetting),
        );
        el(&STYLES, "workspace")
            .tag("li")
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
                                    let typing = model.clone();
                                    words.child(
                                        el(&STYLES, "nameField").element(
                                            Field::new(format!("name-{id}"))
                                                .default_value(workspace.name.clone())
                                                .aria_label(text.name)
                                                .on_change(move |typed, _, _| {
                                                    typing.type_name(typed)
                                                })
                                                .into_any_element(),
                                        ),
                                    )
                                } else {
                                    words.child(
                                        el(&STYLES, "name")
                                            .tag("span")
                                            .text(workspace.name.clone()),
                                    )
                                }
                            })
                            .child(el(&STYLES, "host").tag("span").text(row.place.clone())),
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
                    .element(menu.into_any_element()),
            )
            .child(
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
                    None => shelf(&id, row.projects, row.live == Liveness::Live, false, {
                        let close = close.clone();
                        Rc::new(move |project| {
                            let _ = &close;
                            opening(project)
                        })
                    }),
                },
            )
    }
}

impl Render for ManageWorkspaces {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<ManageWorkspaces>,
    ) -> impl IntoElement {
        let text = words().app.connections.manage_workspaces;
        let close = self.close.clone();
        let done = self.close.clone();
        let model = self.model.clone();
        let rows: Vec<Row> = model.rows();
        let mut list = el(&STYLES, "workspaces").tag("ul").child(
            el(&STYLES, "workspace")
                .tag("li")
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
                .child(shelf("local", model.local_projects(), true, true, {
                    let model = model.clone();
                    Rc::new(move |project| model.open("local", project.as_deref()))
                })),
        );
        for row in rows {
            list = list.child(self.row(row, cx));
        }
        list = list.child(
            el(&STYLES, "workspace").tag("li").child(
                el(&STYLES, "add")
                    .tag("button")
                    .on({
                        let connect = self.connect.clone();
                        div().id("connect-workspace").role(Role::Button).on_click(
                            move |_, window, cx| {
                                if let Some(connect) = &connect {
                                    connect(window, cx);
                                }
                            },
                        )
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
        let keeping_connection = connecting.clone().map(|edit| {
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
        let resetting_connection = connecting.map(|edit| {
            let entity = cx.entity().downgrade();
            move |key: &mut EscapeKey, _: &mut Window, cx: &mut App| {
                key.prevent_default();
                edit.reset();
                let _ = entity.update(cx, |_, cx| cx.notify());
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
        Dialog::new("manage-workspaces", text.title, move |window, cx| {
            close(window, cx)
        })
        .width(600.)
        .tall(true)
        .actions([Button::new("manage-done", text.done)
            .on_click(move |_, window, cx| done(window, cx))
            .into_any_element()])
        .child(list.into_any_element())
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
