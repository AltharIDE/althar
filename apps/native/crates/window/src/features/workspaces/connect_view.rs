//! Connect a workspace, drawn (the renderer's `ConnectWorkspace.tsx`, its form): the kit's dialog, the way it's reached
//! (a pairing code or SSH), the field for it, what the host said once checked with its identity to compare, the name to
//! keep it by, and the dialog's button saying what it does next. Laid out by the renderer's own `Connect.module.css`
//! and `Workspaces.module.css`.
//!
//! Stood in for until they're ported: the kit's setup parts (`SetupField`, `SetupMethod`: the kit's `Field` and
//! `Segmented` instead), the drawing of the route beside the form (`Board`), the intro and the set-up routes before
//! the form, WSL's distros, and SSH's options (port, config, profile, launcher).

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_kit::primitives::{
    Button, ButtonVariant, CopyButton, Dialog, Field, Problem, Segmented, SegmentedOption,
};
use althar_words::{Part, words};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Context, IntoElement, ParentElement, Render, SharedString, Window};

use super::connect::{Connect, Method, Stage};

static CONNECT: Module = Module::new("renderer/features/workspaces/Connect.module.css");
static WORKSPACES: Module = Module::new("renderer/features/workspaces/Workspaces.module.css");

/// The command a host prints its identity with, for comparing by eye.
const STATUS_COMMAND: &str = "althar-host status";

/// Connect a workspace, as a window shows it over its screens.
pub struct ConnectWorkspace {
    model: Rc<Connect>,
    close: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl ConnectWorkspace {
    pub fn new(
        model: Rc<Connect>,
        close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ConnectWorkspace {
        ConnectWorkspace {
            model,
            close: Rc::new(close),
        }
    }
}

/// A labelled field (`SetupField`'s stand-in): its label, the kit's field, and why what's in it won't do.
fn field(label: &'static str, input: Field, problem: Option<String>) -> El {
    el(&WORKSPACES, "form")
        .child(El::new().tag("label").text(label))
        .element(input.into_any_element())
        .when_some(problem, |field, problem| {
            field.element(Problem::new("field-problem", problem).into_any_element())
        })
}

impl Render for ConnectWorkspace {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<ConnectWorkspace>,
    ) -> impl IntoElement {
        let text = words().app.connections.connect_workspace;
        let drawing = words().app.connections.drawing;
        let model = self.model.clone();
        let entity = cx.entity().downgrade();
        let changed = move |cx: &mut App| {
            if let Some(shown) = entity.upgrade() {
                shown.update(cx, |_, cx| cx.notify());
            }
        };
        let method = Segmented::new(
            "connect-method",
            vec![
                SegmentedOption::new("pair", drawing.pairing_code),
                SegmentedOption::new("ssh", drawing.ssh),
            ],
            Some(SharedString::from(match model.method() {
                Method::Pair => "pair",
                Method::Ssh => "ssh",
            })),
        )
        .label(drawing.method)
        .on_change({
            let model = model.clone();
            let changed = changed.clone();
            move |value, _, cx| {
                model.set_method(if value.as_ref() == "pair" {
                    Method::Pair
                } else {
                    Method::Ssh
                });
                changed(cx);
            }
        });
        let stage = model.stage();
        let problem = model.problem();
        let fields = match model.method() {
            Method::Ssh => field(
                drawing.ssh_host,
                Field::new("ssh-host")
                    .placeholder(drawing.host_placeholder)
                    .aria_label(drawing.ssh_host)
                    .disabled(model.busy())
                    .on_change({
                        let model = model.clone();
                        let changed = changed.clone();
                        move |value, _, cx| {
                            model.set_target(value);
                            changed(cx);
                        }
                    }),
                problem.clone(),
            ),
            Method::Pair => field(
                drawing.pairing_code,
                Field::new("pairing-code")
                    .aria_label(drawing.pairing_code)
                    .disabled(model.busy())
                    .on_change({
                        let model = model.clone();
                        let changed = changed.clone();
                        move |value, _, cx| {
                            model.set_code(value);
                            changed(cx);
                        }
                    }),
                problem.clone(),
            ),
        };
        let found = match &stage {
            Stage::Found(checked) => Some(checked.clone()),
            _ => None,
        };
        let mut form = el(&CONNECT, "form")
            .element(method.into_any_element())
            .child(fields);
        if let Some(checked) = found {
            let mut note = el(&CONNECT, "note").tag("p");
            for part in text.same_identity(STATUS_COMMAND) {
                note = match part {
                    Part::Words(said) => note.text(said.into_owned()),
                    Part::Item(command) => note.child(El::new().tag("code").text(command)),
                };
            }
            form = form
                .child(
                    el(&WORKSPACES, "identity")
                        .child(
                            el(&WORKSPACES, "workspaceId")
                                .tag("code")
                                .text(checked.workspace_id.clone()),
                        )
                        .element(
                            CopyButton::new("copy-identity", checked.workspace_id.clone())
                                .into_any_element(),
                        ),
                )
                .child(note)
                .child(field(
                    drawing.name,
                    Field::new("workspace-name")
                        .placeholder(drawing.name_placeholder)
                        .default_value(model.name())
                        .aria_label(drawing.name)
                        .on_change({
                            let model = model.clone();
                            move |value, _, _| model.set_name(value)
                        }),
                    None,
                ));
        }
        let close = self.close.clone();
        let cancel = self.close.clone();
        let acting = {
            let model = model.clone();
            let changed = changed.clone();
            let close = self.close.clone();
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                let going = model.act();
                changed(cx);
                let model = model.clone();
                let changed = changed.clone();
                let close = close.clone();
                let handle = window.window_handle();
                cx.spawn(async move |cx| {
                    going.await;
                    let _ = cx.update(|cx| {
                        changed(cx);
                        if model.stage() == Stage::Connected {
                            let _ = handle.update(cx, |_, window, cx| close(window, cx));
                        }
                    });
                })
                .detach();
            }
        };
        Dialog::new("connect-workspace", text.title.form, move |window, cx| {
            close(window, cx)
        })
        .width(660.)
        .holding(model.busy())
        .actions([
            Button::new("connect-cancel", text.cancel)
                .on_click(move |_, window, cx| cancel(window, cx))
                .into_any_element(),
            Button::new("connect-act", model.action())
                .variant(ButtonVariant::Signal)
                .disabled(!model.can_act())
                .on_click(acting)
                .into_any_element(),
        ])
        .child(el(&CONNECT, "body").child(form).into_any_element())
    }
}
