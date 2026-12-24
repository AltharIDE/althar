//! What a server's sheet and a skill's are alike in: the rows of who gets one and which projects do, the question before
//! it is taken out, and the frame round the drill, which Escape steps back out of.

use std::rc::Rc;

use althar_kit::{
    css::{El, el},
    primitives::{Button, ButtonVariant, Dialog, Problem, provided},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, SharedString, Window, div,
};

use super::{
    STYLES,
    tool_parts::{ProjectPicks, RoleSwitches},
    tools::{ToolProjectView, ToolRoleId},
};
use crate::{preferences::SettingRow, setting_parts::SettingDrill};

pub(super) type Do = Rc<dyn Fn(&mut Window, &mut App)>;
pub(super) type OnRoles = Rc<dyn Fn(Vec<ToolRoleId>, &mut Window, &mut App)>;
pub(super) type OnProject = Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>;

/// Given to a sheet its tiles no longer show: it draws only its dialog, closed, so that one taken away as it asked
/// leaves its copy fading, as the web's `Dialog` does as it unmounts.
pub(super) struct SheetGone;

/// Escape steps back out of an opened one, unless something inside it heard it first.
pub(super) fn escape_back(on_back: Do) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        if event.keystroke.key != "escape" || window.default_prevented() {
            return;
        }
        window.prevent_default();
        on_back(window, cx);
    }
}

/// Which of the three roles get it.
pub(super) fn who_gets(
    id: &ElementId,
    name: &SharedString,
    roles: &[ToolRoleId],
    on_roles: Option<OnRoles>,
) -> SettingRow {
    let t = &words().kit.setup.tool_words;
    let (switches, name, roles) = ((id.clone(), "roles"), name.clone(), roles.to_vec());
    SettingRow::new(
        (id.clone(), "who-gets"),
        t.who_gets_label,
        move |_, _, _| {
            let mut switches = RoleSwitches::new(switches, name, roles, t);
            if let Some(on) = on_roles {
                switches = switches.on_change(move |roles, window, cx| on(roles, window, cx));
            }
            switches.into_any_element()
        },
    )
}

/// Which of the person's projects get it: none with one project, or where they can't be picked.
pub(super) fn which_projects(
    id: &ElementId,
    name: &SharedString,
    projects: &[ToolProjectView],
    off_in: &[SharedString],
    on_project: Option<OnProject>,
) -> Option<SettingRow> {
    let on = on_project.filter(|_| projects.len() > 1)?;
    let t = &words().kit.setup.tool_words;
    let (picks, name) = ((id.clone(), "projects"), name.clone());
    let (projects, off_in) = (projects.to_vec(), off_in.to_vec());
    let row = SettingRow::new((id.clone(), "projects-row"), t.projects_label, {
        move |_, _, _| {
            ProjectPicks::new(picks, name, projects, off_in, t)
                .on_change(move |project, yes, window, cx| on(project, yes, window, cx))
                .into_any_element()
        }
    });
    Some(row)
}

/// Whether a sheet asks to take what it shows out.
pub(super) struct Asking {
    /// None until it has, so that there is no dialog to leave.
    asked: Entity<Option<bool>>,
    gone: bool,
}

/// What a sheet asks before it takes something out.
pub(super) struct Question {
    pub title: String,
    pub what: Option<SharedString>,
    pub cancel: &'static str,
    pub confirm: &'static str,
    pub removing: bool,
    pub error: Option<SharedString>,
    pub on_remove: Do,
}

impl Asking {
    /// None where the sheet has gone and had asked nothing: nothing of it is drawn.
    pub fn of(id: &ElementId, window: &mut Window, cx: &mut App) -> Option<Asking> {
        let asked = window.use_keyed_state((id.clone(), "asking"), cx, |_, _| None::<bool>);
        let gone = provided::<SheetGone>().is_some();
        if gone {
            asked.update(cx, |asked, _| *asked = asked.map(|_| false));
        }
        (!gone || asked.read(cx).is_some()).then_some(Asking { asked, gone })
    }

    fn set(&self, asks: bool) -> impl Fn(&mut App) + Clone + 'static {
        let asked = self.asked.clone();
        move |cx| {
            asked.update(cx, |asked, cx| {
                *asked = Some(asks);
                cx.notify();
            })
        }
    }

    pub fn ask(&self) -> impl Fn(&mut App) + Clone + 'static {
        self.set(true)
    }

    fn dialog(&self, id: &ElementId, question: Question, open: bool) -> Dialog {
        let (close, cancel) = (self.set(false), self.set(false));
        let on_remove = question.on_remove;
        let cancel = Button::new((id.clone(), "cancel"), question.cancel)
            .variant(ButtonVariant::Quiet)
            .on_click(move |_, _, cx| cancel(cx));
        let confirm = Button::new((id.clone(), "confirm"), question.confirm)
            .variant(ButtonVariant::Danger)
            .busy(question.removing)
            .on_click(move |_, window, cx| on_remove(window, cx));
        let mut dialog = Dialog::new(
            (id.clone(), "remove-dialog"),
            question.title,
            move |_, cx| close(cx),
        )
        .open(open)
        .holding(question.removing)
        .actions([cancel.into_any_element(), confirm.into_any_element()]);
        if let Some(what) = question.what {
            dialog = dialog.description(what);
        }
        // The dialog keeps its body's place where there is nothing to say in it, as the web's does.
        match question.error {
            Some(error) => dialog.child(Problem::new((id.clone(), "remove-error"), error)),
            None => dialog.child(div()),
        }
    }

    /// The sheet: its drill, and over it what it asks.
    pub fn opened(
        self,
        id: &ElementId,
        drill: SettingDrill,
        on_back: Option<Do>,
        question: Option<Question>,
        cx: &App,
    ) -> AnyElement {
        let dialog = (*self.asked.read(cx))
            .zip(question)
            .map(|(open, question)| self.dialog(id, question, open));
        // Gone, under the ids it was drawn under, so that it is the same dialog.
        let root = div().id((id.clone(), "opened"));
        let mut opened = match self.gone {
            true => El::new().style("position", "absolute").on(root),
            false => el(&STYLES, "opened")
                .on(match on_back {
                    Some(on_back) => root.on_key_down(escape_back(on_back)),
                    None => root,
                })
                .element(drill),
        };
        if let Some(dialog) = dialog {
            opened = opened.element(dialog);
        }
        opened.into_any_element()
    }
}
