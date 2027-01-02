//! Edit connection, drawn (the renderer's `ConnectionFields` and Manage workspaces' `SshConnection`): the host as the
//! workspace has it, what checking it found, and the workspace's identity beneath, in place of the row's shelf.
//! Its options are under a line that opens them, open already where it has any.

use std::cell::Cell;
use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, Field, Fold, Problem, ProblemSize, Spinner, SpinnerSize,
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, IntoElement, ParentElement as _, Window};

use super::connect_view::{LONGEST_HOST, identity, more, option_fields};
use super::edit::{Edit, Options, Phase, options_of};

static MANAGE: Module = Module::new("renderer/features/workspaces/ManageWorkspaces.module.css");
static WORKSPACES: Module = Module::new("renderer/features/workspaces/Workspaces.module.css");

/// What's done once it changes: the view drawn again.
pub type Changed = Rc<dyn Fn(&mut App)>;
/// What closes it.
pub type Done = Rc<dyn Fn(&mut Window, &mut App)>;

/// A host as the check says it: past the user it's given with.
fn host_of(target: &str) -> &str {
    target.rsplit_once('@').map_or(target, |(_, host)| host)
}

/// The saved workspace's connection, being changed.
pub fn connection(edit: &Rc<Edit>, changed: Changed, done: Done) -> El {
    let text = words().app.connections.edit_connection;
    let workspace = edit.workspace().clone();
    let target = edit.target();
    let host = target.trim().to_owned();
    let (dirty, checking) = (edit.dirty(), edit.checking());
    let refused = match edit.phase() {
        Phase::Refused(why) => Some(why),
        _ => None,
    };
    let saving = {
        let (edit, changed) = (edit.clone(), changed.clone());
        move |_: &mut Window, cx: &mut App| {
            let going = edit.save();
            changed(cx);
            let changed = changed.clone();
            cx.spawn(async move |cx| {
                going.await;
                cx.update(|cx| changed(cx));
            })
            .detach();
        }
    };
    let resetting = {
        let (edit, changed) = (edit.clone(), changed.clone());
        move |_: &mut Window, cx: &mut App| {
            edit.reset();
            changed(cx);
        }
    };
    let fields = el(&WORKSPACES, "connection")
        .child(
            el(&WORKSPACES, "field")
                .tag("label")
                .child(El::new().tag("span").text(text.ssh_host))
                .element(
                    Field::new(format!("edit-host-{}-{}", workspace.id, edit.resets()))
                        .spell_check(false)
                        .default_value(target.clone())
                        .aria_label(text.ssh_host)
                        .invalid(refused.is_some())
                        .max_length(LONGEST_HOST)
                        // Edit connection was pressed to change the host: its field takes the keys.
                        .focus_when(Rc::new(Cell::new(edit.opens())))
                        .on_change({
                            let (edit, changed) = (edit.clone(), changed.clone());
                            move |typed, _, cx| {
                                edit.set_target(typed);
                                changed(cx);
                            }
                        })
                        .into_any_element(),
                ),
        )
        .element({
            let (edit, changed) = (edit.clone(), changed.clone());
            let any = workspace.ssh().map(options_of) != Some(Options::default());
            let fields = option_fields(&edit.options(), edit.resets(), move |field, typed, cx| {
                edit.set_option(field, typed);
                changed(cx);
            });
            more("edit-options", &WORKSPACES, text.options)
                .default_open(any)
                .child(Fold::new().bleed(false).child(fields))
        })
        .when(checking, |it| {
            it.child(
                el(&WORKSPACES, "working")
                    .tag("output")
                    .element(
                        Spinner::new("edit-checking")
                            .size(SpinnerSize::Small)
                            .into_any_element(),
                    )
                    .text(text.checking(host_of(&host))),
            )
        })
        .when_some(refused, |it, why| {
            it.element(
                Problem::new("edit-refused", why)
                    .size(ProblemSize::Small)
                    .into_any_element(),
            )
        })
        .when_some(edit.problem(), |it, why| {
            it.element(
                Problem::new("edit-problem", why)
                    .size(ProblemSize::Small)
                    .into_any_element(),
            )
        })
        .when_some(edit.other(), |it, _| {
            let ssh = workspace
                .ssh()
                .map(|ssh| ssh.target.clone())
                .unwrap_or_default();
            let (edit, changed) = (edit.clone(), changed.clone());
            it.element(
                Problem::new("edit-other", text.different(&host, &workspace.name, &ssh))
                    .size(ProblemSize::Small)
                    .action(
                        Button::new("edit-save-new", text.save_new)
                            .size(ButtonSize::Small)
                            .on_click(move |_, _, cx| {
                                edit.save_new();
                                changed(cx);
                            }),
                    )
                    .into_any_element(),
            )
        })
        .when_some(edit.saved_new(), |it, name| {
            it.child(kept(text.saved_new(&name)))
        })
        .when(edit.same() && !dirty, |it| {
            it.child(kept(text.same.to_owned()))
        })
        .when(dirty && !checking, |it| {
            let other = edit.other().is_some();
            it.child(
                el(&WORKSPACES, "editActions")
                    .tag("span")
                    .element(
                        Button::new("edit-cancel", text.cancel)
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, window, cx| resetting(window, cx))
                            .into_any_element(),
                    )
                    .when(!other, |it| {
                        it.element(
                            Button::new("edit-save", text.save)
                                .size(ButtonSize::Small)
                                .variant(ButtonVariant::Signal)
                                .on_click(move |_, window, cx| saving(window, cx))
                                .into_any_element(),
                        )
                    }),
            )
        })
        .child(
            el(&WORKSPACES, "identityRow")
                .child(el(&WORKSPACES, "label").tag("span").text(text.identity))
                .child(identity(&workspace.workspace_id)),
        );
    let close = words().app.connections.manage_workspaces.close;
    el(&MANAGE, "edit")
        .child(fields)
        .when(!dirty && !checking, |it| {
            it.child(
                el(&MANAGE, "done").tag("span").element(
                    Button::new("edit-close", close)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, window, cx| done(window, cx))
                        .into_any_element(),
                ),
            )
        })
}

/// A quiet line that what was asked is done.
fn kept(said: String) -> El {
    el(&WORKSPACES, "kept")
        .tag("output")
        .child(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Check).size(13.)),
        )
        .text(said)
}
