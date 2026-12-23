//! `setup/SkillSheet`: a skill, opened in place of the page, on the settings system: one panel of rows (why an agent
//! doesn't load it, where one doesn't; where it came from on GitHub, with Update where a newer version waits; who gets
//! it; the projects that get it; which of the person's agents have it, faint where one hasn't); then its SKILL.md as
//! the agent reads it (where it is, its name and description); and Remove…, quiet in the danger colour, for one added
//! from GitHub, whose links come out of each agent's folder.

use std::rc::Rc;

use althar_kit::{
    css::{El, el},
    foundations::{Brand, BrandMark, Icon, IconName},
    primitives::{
        Button, ButtonSize, ButtonVariant, Dialog, HeadingLevel, Path, Problem, ProblemSize,
        Tooltip, VisuallyHidden, provided,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};

use super::{
    STYLES,
    server_sheet::SheetGone,
    skill_tiles::escape_back,
    tool_parts::{ProjectPicks, RemoveAction, RoleSwitches},
    tools::{SkillTileModel, ToolAgentView, ToolHereState, ToolProjectView, ToolRoleId},
};
use crate::{
    preferences::{SettingList, SettingRow},
    said::Said,
    setting_parts::SettingDrill,
};

/// SKILL.md's own keys, as the file writes them.
const FRONT_NAME: &str = "name:";
const FRONT_DESCRIPTION: &str = "description:";

type Do = Rc<dyn Fn(&mut Window, &mut App)>;
type OnRoles = Rc<dyn Fn(Vec<ToolRoleId>, &mut Window, &mut App)>;
type OnProject = Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>;

/// A skill opened out: its SKILL.md, where it came from, who gets it, which projects and agents have it.
#[derive(IntoElement)]
pub struct SkillSheet {
    id: ElementId,
    skill: SkillTileModel,
    agents: Vec<ToolAgentView>,
    projects: Vec<ToolProjectView>,
    on_back: Do,
    on_roles: Option<OnRoles>,
    on_project: Option<OnProject>,
    on_update: Option<Do>,
    updating: bool,
    on_remove: Option<Do>,
    removing: bool,
    remove_error: Option<SharedString>,
    heading_level: HeadingLevel,
    back: Option<SharedString>,
}

impl SkillSheet {
    pub fn new(
        id: impl Into<ElementId>,
        skill: SkillTileModel,
        agents: Vec<ToolAgentView>,
        projects: Vec<ToolProjectView>,
        on_back: impl Fn(&mut Window, &mut App) + 'static,
    ) -> SkillSheet {
        SkillSheet {
            id: id.into(),
            skill,
            agents,
            projects,
            on_back: Rc::new(on_back),
            on_roles: None,
            on_project: None,
            on_update: None,
            updating: false,
            on_remove: None,
            removing: false,
            remove_error: None,
            heading_level: HeadingLevel::H3,
            back: None,
        }
    }

    pub fn on_roles(
        mut self,
        on: impl Fn(Vec<ToolRoleId>, &mut Window, &mut App) + 'static,
    ) -> SkillSheet {
        self.on_roles = Some(Rc::new(on));
        self
    }

    pub fn on_project(
        mut self,
        on: impl Fn(&SharedString, bool, &mut Window, &mut App) + 'static,
    ) -> SkillSheet {
        self.on_project = Some(Rc::new(on));
        self
    }

    /// Reviews the newer version, where there is one.
    pub fn on_update(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SkillSheet {
        self.on_update = Some(Rc::new(on));
        self
    }

    pub fn updating(mut self, updating: bool) -> SkillSheet {
        self.updating = updating;
        self
    }

    /// For one added from GitHub: its links come out of each agent's folder.
    pub fn on_remove(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SkillSheet {
        self.on_remove = Some(Rc::new(on));
        self
    }

    pub fn removing(mut self, removing: bool) -> SkillSheet {
        self.removing = removing;
        self
    }

    pub fn remove_error(mut self, error: Option<SharedString>) -> SkillSheet {
        self.remove_error = error;
        self
    }

    /// What its way back says: the page it goes back to, where the consumer names it.
    pub fn back(mut self, back: impl Into<SharedString>) -> SkillSheet {
        self.back = Some(back.into());
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> SkillSheet {
        self.heading_level = level;
        self
    }
}

impl RenderOnce for SkillSheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, tw) = (
            &words().kit.setup.skill_sheet,
            &words().kit.setup.tool_words,
        );
        let id = self.id.clone();
        // Whether it asks to remove it; nothing until it has, so that there is no dialog to leave.
        let asking = window.use_keyed_state((id.clone(), "asking"), cx, |_, _| None::<bool>);
        let gone = provided::<SheetGone>().is_some();
        if gone {
            asking.update(cx, |asked, _| *asked = asked.map(|_| false));
        }
        let asked = *asking.read(cx);
        if gone && asked.is_none() {
            return div().absolute().into_any_element();
        }
        let skill = self.skill;
        let path: SharedString = match &skill.home {
            None => "SKILL.md".into(),
            Some(home) => format!("{}/SKILL.md", home.trim_end_matches('/')).into(),
        };

        let mut list = SettingList::new();
        if let Some(failed) = &skill.failed {
            list = list.rows(
                SettingRow::new(
                    (id.clone(), "failed-row"),
                    if failed.loads == Some(true) {
                        t.front_ignored
                    } else {
                        t.didnt_load
                    },
                    |_, _, _| div().into_any_element(),
                )
                .note(Said::element(
                    Problem::new((id.clone(), "failed"), failed.why.clone())
                        .size(ProblemSize::Small),
                ))
                .described(failed.why.clone()),
            );
        }
        if let Some(from) = skill.from.clone() {
            let (update, updating, row_id) = (
                (skill.update, self.on_update.clone()),
                self.updating,
                (id.clone(), "update"),
            );
            list = list.rows(SettingRow::new(
                (id.clone(), "from"),
                t.from,
                move |_, _, _| {
                    let mut line = el(&STYLES, "fromLine")
                        .tag("span")
                        .glyph(BrandMark::new(Brand::GitHub).size(13.))
                        .child(el(&STYLES, "runs truncate").tag("code").text(from));
                    if let (true, Some(on_update)) = update.clone() {
                        line = line.element(
                            Button::new(row_id.clone(), t.update)
                                .size(ButtonSize::Small)
                                .variant(ButtonVariant::Signal)
                                .busy(updating)
                                .on_click(move |_, window, cx| on_update(window, cx)),
                        );
                    }
                    line.into_any_element()
                },
            ));
        }
        {
            let (name, roles, on_roles) = (
                skill.name.clone(),
                skill.roles.clone(),
                self.on_roles.clone(),
            );
            let switches_id = (id.clone(), "roles");
            list = list.rows(SettingRow::new(
                (id.clone(), "who-gets"),
                tw.who_gets_label,
                move |_, _, _| {
                    let mut switches = RoleSwitches::new(switches_id, name, roles, tw);
                    if let Some(on_roles) = on_roles {
                        switches = switches
                            .on_change(move |roles, window, cx| on_roles(roles, window, cx));
                    }
                    switches.into_any_element()
                },
            ));
        }
        if skill.repository.is_none() && self.projects.len() > 1 && self.on_project.is_some() {
            let (name, projects, off_in, on_project) = (
                skill.name.clone(),
                self.projects.clone(),
                skill.off_in.clone(),
                self.on_project.clone(),
            );
            let picks_id = (id.clone(), "projects");
            list = list.rows(SettingRow::new(
                (id.clone(), "projects-row"),
                tw.projects_label,
                move |_, _, _| {
                    let mut picks = ProjectPicks::new(picks_id, name, projects, off_in, tw);
                    if let Some(on_project) = on_project {
                        picks = picks.on_change(move |project, on, window, cx| {
                            on_project(project, on, window, cx)
                        });
                    }
                    picks.into_any_element()
                },
            ));
        }
        {
            let (agents, here, list_id, id) = (
                self.agents.clone(),
                skill.here.clone(),
                (id.clone(), "agents"),
                id.clone(),
            );
            list = list.rows(SettingRow::new(
                (id.clone(), "agents-row"),
                t.agents_label,
                move |_, _, _| {
                    let mut picks = el(&STYLES, "picks")
                        .tag("ul")
                        .on(div().id(list_id.clone()).role(Role::List))
                        .observed();
                    for agent in &agents {
                        let state = here
                            .get(&agent.id)
                            .copied()
                            .unwrap_or(ToolHereState::Missing);
                        let yes = matches!(
                            state,
                            ToolHereState::In | ToolHereState::Added | ToolHereState::Differs
                        );
                        let mark: AnyElement = match agent.brand {
                            None => Icon::new(IconName::Plug).size(13.).into_any_element(),
                            Some(brand) => BrandMark::new(brand).size(13.).into_any_element(),
                        };
                        picks = picks.child(
                            el(
                                &STYLES,
                                if yes {
                                    "pick agentChip"
                                } else {
                                    "pick agentChip pickOut"
                                },
                            )
                            .tag("li")
                            .on(div()
                                .id((
                                    id.clone(),
                                    SharedString::from(format!("agent-{}", agent.id)),
                                ))
                                .role(Role::ListItem))
                            .observed()
                            .child(
                                el(&STYLES, "pickMark")
                                    .tag("span")
                                    .attr("aria-hidden", "true")
                                    .element(mark),
                            )
                            .child(el(&STYLES, "truncate").tag("span").text(agent.name.clone()))
                            .element(VisuallyHidden::new(format!(
                                ", {}",
                                if yes { t.has_it } else { t.hasnt_it }
                            ))),
                        );
                    }
                    picks.into_any_element()
                },
            ));
        }

        let file = el(&STYLES, "skillFile")
            .tag("article")
            .on(div()
                .id((id.clone(), "file"))
                .role(Role::Article)
                .aria_label(path.clone()))
            .observed()
            .child(
                el(&STYLES, "fileHead")
                    .child(
                        el(&STYLES, "fileMark")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .glyph(Icon::new(IconName::File).size(12.)),
                    )
                    .element(Tooltip::new(
                        (id.clone(), "tip"),
                        el(&STYLES, "filePath")
                            .tag("code")
                            .element(Path::new((id.clone(), "path"), path.clone()).hover(false))
                            .into_any_element(),
                        path.clone(),
                    )),
            )
            .child(
                el(&STYLES, "front")
                    .tag("pre")
                    .child(el(&STYLES, "frontRule").tag("span").text("---"))
                    .text("\n")
                    .child(el(&STYLES, "frontKey").tag("span").text(FRONT_NAME))
                    .text(format!(" {}\n", skill.name))
                    .child(el(&STYLES, "frontKey").tag("span").text(FRONT_DESCRIPTION))
                    .text(format!(" {}\n", skill.about))
                    .child(el(&STYLES, "frontRule").tag("span").text("---")),
            );

        let mut body = el(&STYLES, "skillBody")
            .style("display", "grid")
            .style("gap", "24px");
        body = body.element(list).child(file);
        if skill.from.is_some() && skill.repository.is_none() && self.on_remove.is_some() {
            let asking = asking.clone();
            body = body.element(
                RemoveAction::new((id.clone(), "remove"), t.remove).on_click(move |_, cx| {
                    asking.update(cx, |asking, cx| {
                        *asking = Some(true);
                        cx.notify();
                    })
                }),
            );
        }
        let on_back = self.on_back.clone();
        let mut drill = SettingDrill::new(
            (id.clone(), "drill"),
            skill.name.clone(),
            self.back.unwrap_or_else(|| tw.back.into()),
            body,
        )
        .takes_focus()
        .heading_level(self.heading_level);
        {
            let on_back = on_back.clone();
            drill = drill.on_back(move |window, cx| on_back(window, cx));
        }
        let mut opened = el(&STYLES, "opened").on(div()
            .id((id.clone(), "opened"))
            .on_key_down(escape_back(on_back)));
        opened = opened.element(drill);
        if let Some(open) = asked
            && let Some(on_remove) = self.on_remove.clone()
        {
            let close = {
                let asking = asking.clone();
                move |cx: &mut App| {
                    asking.update(cx, |asking, cx| {
                        *asking = Some(false);
                        cx.notify();
                    })
                }
            };
            let cancel = {
                let close = close.clone();
                Button::new((id.clone(), "cancel"), t.cancel)
                    .variant(ButtonVariant::Quiet)
                    .on_click(move |_, _, cx| close(cx))
            };
            let confirm = Button::new((id.clone(), "confirm"), t.remove_confirm)
                .variant(ButtonVariant::Danger)
                .busy(self.removing)
                .on_click(move |_, window, cx| on_remove(window, cx));
            let mut dialog = Dialog::new(
                (id.clone(), "remove-dialog"),
                t.remove_title(&skill.name),
                move |_, cx| close(cx),
            )
            .description(t.remove_what)
            .open(open)
            .holding(self.removing)
            .actions([cancel.into_any_element(), confirm.into_any_element()]);
            // The dialog keeps its body's place where there is nothing to say in it, as the web's does.
            dialog = match self.remove_error.clone() {
                Some(error) => dialog.child(Problem::new((id.clone(), "remove-error"), error)),
                None => dialog.child(div()),
            };
            if gone {
                // Under the ids it was drawn under, so that it is the same dialog.
                return El::new()
                    .style("position", "absolute")
                    .on(div().id((id.clone(), "opened")))
                    .element(dialog)
                    .into_any_element();
            }
            opened = opened.element(dialog);
        }
        opened.into_any_element()
    }
}
