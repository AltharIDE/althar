//! `setup/ServerSheet`: a server, opened in place of the page, on the settings system: one panel of rows (why its last
//! start failed, and where; what it runs; who gets it, as the three roles' round switches; the projects that get it,
//! each by its mark pressed in or out, absent with one project); then, as a section of its own, each agent's own file
//! side by side, with the server's lines as that agent keeps them: those Althar copied in green, those kept out struck
//! through, and where an agent runs it its own way, its own lines beside the others'. Each file's foot says whose it
//! is, what can be done there, and its sign-in. Its tool count sits at the head's end, where it is known; Remove…,
//! quiet in the danger colour, under everything, asks first.
//!
//! The file actions (Take it out, Put it back, Use this way) are drawn here from `LinkButton`'s module, since the kit's
//! `LinkButton` has no `aria-label` of its own to name them by (`Take linear out of Codex`).

use std::rc::Rc;

use althar_kit::{
    aria::AriaExt as _,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{BrandMark, Icon, IconName},
    observe::Observe as _,
    primitives::{
        Button, ButtonSize, ButtonVariant, Dialog, HeadingLevel, Path, Pressable, Problem,
        Skeleton, SkeletonShape, Tooltip, VisuallyHidden, provided,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};

use super::{
    STYLES,
    server_tiles::escape_back,
    tool_parts::{ProjectPicks, RemoveAction, RoleSwitches, TilesFailed, under},
    tools::{
        ServerTileModel, ToolAgentView, ToolFileState, ToolFileView, ToolHereState,
        ToolProjectView, ToolRoleId, ToolSignInState,
    },
};
use crate::{
    preferences::{SettingGroup, SettingList, SettingRow},
    said::Said,
    setting_parts::SettingDrill,
};

/// `LinkButton.module.css`, which the file actions are drawn from.
static LINK: Module = Module::new("primitives/LinkButton/LinkButton.module.css");

type Do = Rc<dyn Fn(&mut Window, &mut App)>;
type OnRoles = Rc<dyn Fn(Vec<ToolRoleId>, &mut Window, &mut App)>;
type OnProject = Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>;
type OnAgentOut = Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>;
type OnAgent = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

fn has(state: ToolFileState) -> bool {
    matches!(
        state,
        ToolFileState::Yours | ToolFileState::Copied | ToolFileState::Differs
    )
}

/// Given to a sheet its tiles no longer show: it draws only its dialog, closed, so that one taken away as it asked
/// leaves its copy fading, as the web's `Dialog` does as it unmounts.
pub(super) struct SheetGone;

/// A server opened out: what it runs, who gets it, which projects, each agent's own file, and removing it.
#[derive(IntoElement)]
pub struct ServerSheet {
    id: ElementId,
    server: ServerTileModel,
    agents: Vec<ToolAgentView>,
    projects: Vec<ToolProjectView>,
    /// Same servers everywhere is on: each file offers to take it out, put it back, or use its way everywhere.
    sync: bool,
    /// Each agent's file as it keeps the server; none while they are read.
    files: Option<Vec<ToolFileView>>,
    files_error: Option<SharedString>,
    on_retry_files: Option<Do>,
    tools: Option<u32>,
    on_back: Option<Do>,
    on_roles: Option<OnRoles>,
    on_project: Option<OnProject>,
    on_keep_out: Option<OnAgentOut>,
    on_use_way: Option<OnAgent>,
    on_sign_in: Option<OnAgent>,
    on_remove: Option<Do>,
    removing: bool,
    remove_error: Option<SharedString>,
    heading_level: HeadingLevel,
    back: Option<SharedString>,
}

impl ServerSheet {
    pub fn new(
        id: impl Into<ElementId>,
        server: ServerTileModel,
        agents: Vec<ToolAgentView>,
        projects: Vec<ToolProjectView>,
        sync: bool,
        files: Option<Vec<ToolFileView>>,
    ) -> ServerSheet {
        ServerSheet {
            id: id.into(),
            server,
            agents,
            projects,
            sync,
            files,
            files_error: None,
            on_retry_files: None,
            tools: None,
            on_back: None,
            on_roles: None,
            on_project: None,
            on_keep_out: None,
            on_use_way: None,
            on_sign_in: None,
            on_remove: None,
            removing: false,
            remove_error: None,
            heading_level: HeadingLevel::H3,
            back: None,
        }
    }

    /// Why the files couldn't be read; with `on_retry_files`, Try again beside it.
    pub fn files_error(mut self, error: Option<SharedString>) -> ServerSheet {
        self.files_error = error;
        self
    }

    pub fn on_retry_files(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ServerSheet {
        self.on_retry_files = Some(Rc::new(on));
        self
    }

    /// How many tools it offers, where Althar's own check could count them.
    pub fn tools(mut self, tools: Option<u32>) -> ServerSheet {
        self.tools = tools;
        self
    }

    pub fn on_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ServerSheet {
        self.on_back = Some(Rc::new(on));
        self
    }

    pub fn on_roles(
        mut self,
        on: impl Fn(Vec<ToolRoleId>, &mut Window, &mut App) + 'static,
    ) -> ServerSheet {
        self.on_roles = Some(Rc::new(on));
        self
    }

    pub fn on_project(
        mut self,
        on: impl Fn(&SharedString, bool, &mut Window, &mut App) + 'static,
    ) -> ServerSheet {
        self.on_project = Some(Rc::new(on));
        self
    }

    pub fn on_keep_out(
        mut self,
        on: impl Fn(&SharedString, bool, &mut Window, &mut App) + 'static,
    ) -> ServerSheet {
        self.on_keep_out = Some(Rc::new(on));
        self
    }

    pub fn on_use_way(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ServerSheet {
        self.on_use_way = Some(Rc::new(on));
        self
    }

    pub fn on_sign_in(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ServerSheet {
        self.on_sign_in = Some(Rc::new(on));
        self
    }

    /// Takes it out of every agent that has it. Only for the person's own; without it, there is no Remove….
    pub fn on_remove(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ServerSheet {
        self.on_remove = Some(Rc::new(on));
        self
    }

    pub fn removing(mut self, removing: bool) -> ServerSheet {
        self.removing = removing;
        self
    }

    pub fn remove_error(mut self, error: Option<SharedString>) -> ServerSheet {
        self.remove_error = error;
        self
    }

    /// What its way back says: the page it goes back to, where the consumer names it.
    pub fn back(mut self, back: impl Into<SharedString>) -> ServerSheet {
        self.back = Some(back.into());
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> ServerSheet {
        self.heading_level = level;
        self
    }
}

impl RenderOnce for ServerSheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, tw) = (
            &words().kit.setup.server_sheet,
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
        let server = self.server;
        let agents = self.agents;
        let name_of = |agent: &str| -> SharedString {
            agents
                .iter()
                .find(|one| one.id.as_ref() == agent)
                .map(|one| one.name.clone())
                .unwrap_or_else(|| match agent {
                    "repository" => t.repository.into(),
                    other => other.to_owned().into(),
                })
        };
        let failed_by = server
            .failed
            .as_ref()
            .and_then(|failed| failed.agent.clone());
        let holders: Vec<SharedString> = match &self.files {
            None => agents
                .iter()
                .filter(|agent| {
                    matches!(
                        server
                            .here
                            .get(&agent.id)
                            .copied()
                            .unwrap_or(ToolHereState::Missing),
                        ToolHereState::In | ToolHereState::Added | ToolHereState::Differs
                    )
                })
                .map(|agent| agent.name.clone())
                .collect(),
            Some(files) => files
                .iter()
                .filter(|file| has(file.state))
                .map(|file| name_of(&file.agent))
                .collect(),
        };
        let two_ways = self
            .files
            .iter()
            .flatten()
            .any(|file| file.state == ToolFileState::Differs);

        // The panel of rows.
        let mut list = SettingList::new();
        if let Some(failed) = &server.failed {
            let why = match &failed_by {
                None => failed.why.to_string(),
                Some(agent) => t.failed_in(&name_of(agent), &failed.why),
            };
            list = list.rows(
                SettingRow::new((id.clone(), "last-start"), t.last_start, |_, _, _| {
                    div().into_any_element()
                })
                .note(Said::element(
                    Problem::new((id.clone(), "failed"), why.clone())
                        .size(althar_kit::primitives::ProblemSize::Small),
                ))
                .described(why),
            );
        }
        let runs = server.runs.clone();
        list = list.rows(SettingRow::new(
            (id.clone(), "runs"),
            t.runs,
            move |_, _, _| {
                el(&STYLES, "runs runsAtEnd")
                    .tag("code")
                    .text(runs)
                    .into_any_element()
            },
        ));
        {
            let (name, roles, on_roles) = (
                server.name.clone(),
                server.roles.clone(),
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
        if server.repository.is_none() && self.projects.len() > 1 && self.on_project.is_some() {
            let (name, projects, off_in, on_project) = (
                server.name.clone(),
                self.projects.clone(),
                server.off_in.clone(),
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

        // Each agent's own file.
        let mut parts: Vec<AnyElement> = vec![list.into_any_element()];
        if self.files_error.is_some()
            || self.files.is_none()
            || self.files.as_ref().is_some_and(|f| !f.is_empty())
        {
            let mut group = SettingGroup::new((id.clone(), "files"), t.files)
                .heading_level(under(self.heading_level));
            group = match (&self.files_error, &self.files) {
                (Some(error), _) => {
                    let mut failed =
                        TilesFailed::new((id.clone(), "files-failed"), error.clone(), tw.retry);
                    if let Some(on_retry) = self.on_retry_files.clone() {
                        failed = failed.on_retry(move |window, cx| on_retry(window, cx));
                    }
                    group.child(failed)
                }
                (None, None) => {
                    let mut files = el(&STYLES, "files")
                        .attr("aria-busy", "true")
                        .on(div().id((id.clone(), "reading")).role(Role::Status))
                        .finish(|status| {
                            status
                                .aria(super::tool_parts::polite())
                                .observe()
                                .into_any_element()
                        })
                        .element(VisuallyHidden::new(t.reading));
                    for agent in &agents {
                        files = files.element(
                            Skeleton::new((
                                id.clone(),
                                SharedString::from(format!("ghost-{}", agent.id)),
                            ))
                            .shape(SkeletonShape::Sheet)
                            .height(150.),
                        );
                    }
                    group.child(files)
                }
                (None, Some(files)) => {
                    let mut cards = el(&STYLES, "files");
                    for file in files {
                        let agent = agents.iter().find(|one| one.id == file.agent);
                        cards = cards.child(file_card(
                            &id,
                            file,
                            agent,
                            &server.name,
                            self.sync && server.repository.is_none(),
                            two_ways,
                            self.on_keep_out.clone(),
                            self.on_use_way.clone(),
                            self.on_sign_in.clone(),
                            &name_of(&file.agent),
                        ));
                    }
                    group.child(cards)
                }
            };
            parts.push(group.into_any_element());
        }
        if server.repository.is_none() && self.on_remove.is_some() {
            let asking = asking.clone();
            parts.push(
                RemoveAction::new((id.clone(), "remove"), t.remove)
                    .on_click(move |_, cx| {
                        asking.update(cx, |asking, cx| {
                            *asking = Some(true);
                            cx.notify();
                        })
                    })
                    .into_any_element(),
            );
        }
        // The body of the drill is a grid of the three: this fragment stands as its children.
        let mut body = El::new().style("display", "grid").style("gap", "24px");
        for part in parts {
            body = body.element(part);
        }
        let on_back = self.on_back.clone();
        let mut drill = SettingDrill::new(
            (id.clone(), "drill"),
            server.name.clone(),
            self.back.unwrap_or_else(|| tw.back.into()),
            body,
        )
        .takes_focus()
        .heading_level(self.heading_level);
        if let Some(tools) = self.tools {
            drill = drill.aside(t.tools(f64::from(tools)));
        }
        if let Some(on_back) = on_back.clone() {
            drill = drill.on_back(move |window, cx| on_back(window, cx));
        }
        let mut opened = el(&STYLES, "opened").on(match on_back {
            Some(on_back) => div()
                .id((id.clone(), "opened"))
                .on_key_down(escape_back(on_back)),
            None => div().id((id.clone(), "opened")),
        });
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
            let names: Vec<&str> = holders.iter().map(|one| one.as_ref()).collect();
            let mut dialog = Dialog::new(
                (id.clone(), "remove-dialog"),
                t.remove_title(&server.name),
                move |_, cx| close(cx),
            )
            .open(open)
            .holding(self.removing)
            .actions([cancel.into_any_element(), confirm.into_any_element()]);
            if !names.is_empty() {
                dialog =
                    dialog.description(t.remove_from(&words().kit.setup.tool_words.and(&names)));
            }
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

/// A `<button class="link">` named apart from its words: the file actions' `LinkButton`.
#[derive(IntoElement)]
struct NamedLink {
    id: ElementId,
    name: SharedString,
    words: SharedString,
    on_click: Do,
}

impl RenderOnce for NamedLink {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on_click = self.on_click;
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| on_click(window, cx),
            )),
            ..Pressable::new(
                self.id.clone(),
                self.name,
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        el(&LINK, "link")
            .tag("button")
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(|link| link.observe().into_any_element())
            .text(self.words)
    }
}

/// One agent's file: its lines as it keeps the server, whose they are, what can be done there, and its sign-in.
#[allow(clippy::too_many_arguments)]
fn file_card(
    id: &ElementId,
    file: &ToolFileView,
    agent: Option<&ToolAgentView>,
    server: &str,
    acts: bool,
    two_ways: bool,
    on_keep_out: Option<OnAgentOut>,
    on_use_way: Option<OnAgent>,
    on_sign_in: Option<OnAgent>,
    name: &SharedString,
) -> El {
    let t = &words().kit.setup.server_sheet;
    let part = |what: &str| -> ElementId {
        (
            id.clone(),
            SharedString::from(format!("{what}-{}", file.agent)),
        )
            .into()
    };
    let mut action: Option<AnyElement> = None;
    if acts
        && file.state == ToolFileState::Copied
        && let Some(on) = on_keep_out.clone()
    {
        let agent_id = file.agent.clone();
        action = Some(
            NamedLink {
                id: part("take-out"),
                name: t.take_out_of(server, name).into(),
                words: t.take_out.into(),
                on_click: Rc::new(move |window, cx| on(&agent_id, true, window, cx)),
            }
            .into_any_element(),
        );
    } else if acts
        && file.state == ToolFileState::Out
        && let Some(on) = on_keep_out
    {
        let agent_id = file.agent.clone();
        action = Some(
            NamedLink {
                id: part("put-back"),
                name: t.put_back_in(server, name).into(),
                words: t.put_back.into(),
                on_click: Rc::new(move |window, cx| on(&agent_id, false, window, cx)),
            }
            .into_any_element(),
        );
    } else if acts
        && two_ways
        && matches!(file.state, ToolFileState::Differs | ToolFileState::Yours)
        && let Some(on) = on_use_way
    {
        let agent_id = file.agent.clone();
        action = Some(
            NamedLink {
                id: part("use-way"),
                name: t.use_this_way_of(name).into(),
                words: t.use_this_way.into(),
                on_click: Rc::new(move |window, cx| on(&agent_id, window, cx)),
            }
            .into_any_element(),
        );
    }
    let mut sign_in: Option<AnyElement> = None;
    if has(file.state) && file.sign_in == ToolSignInState::Yes {
        sign_in = Some(
            el(&STYLES, "signedIn")
                .tag("span")
                .glyph(Icon::new(IconName::Check).size(11.))
                .text(t.signed_in)
                .into_any_element(),
        );
    } else if has(file.state)
        && file.sign_in == ToolSignInState::No
        && let Some(on) = on_sign_in
    {
        let agent_id = file.agent.clone();
        sign_in = Some(
            Button::new(part("sign-in"), t.sign_in)
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Signal)
                .aria_label(t.sign_in_to(server, name))
                .on_click(move |_, window, cx| on(&agent_id, window, cx))
                .into_any_element(),
        );
    }
    let tag = match file.state {
        ToolFileState::Yours => t.tag.yours,
        ToolFileState::Copied => t.tag.copied,
        ToolFileState::Differs => t.tag.differs,
        ToolFileState::Out => t.tag.out,
        ToolFileState::Missing => t.tag.missing,
        ToolFileState::Cant => t.tag.cant,
    };
    let lines = match file.state {
        ToolFileState::Missing | ToolFileState::Cant => None,
        _ if file.lines.is_empty() => None,
        _ => Some(&file.lines),
    };
    let mark = match agent.and_then(|agent| agent.brand) {
        Some(brand) => BrandMark::new(brand).size(13.).into_any_element(),
        None => Icon::new(IconName::File).size(12.).into_any_element(),
    };
    let path = el(&STYLES, "filePath")
        .tag("code")
        .element(Path::new(part("path"), file.r#where.clone()).hover(false));
    let mut card = el(&STYLES, "file")
        .tag("article")
        .on(div()
            .id(part("file"))
            .role(Role::Article)
            .aria_label(name.clone()))
        .observed()
        .child(
            el(&STYLES, "fileHead")
                .child(
                    el(&STYLES, "fileMark")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .element(mark),
                )
                .child(el(&STYLES, "fileAgent").tag("span").text(name.clone()))
                .element(Tooltip::new(
                    part("tip"),
                    path.into_any_element(),
                    file.r#where.clone(),
                )),
        );
    card = match lines {
        None => card.child(el(&STYLES, "fileEmpty").tag("span").text(match file.state {
            ToolFileState::Cant => file.why.clone().unwrap_or_else(|| t.missing.into()),
            _ => t.missing.into(),
        })),
        Some(lines) => {
            if file.state == ToolFileState::Copied {
                card = card.element(VisuallyHidden::new(t.copied_lines));
            }
            if file.state == ToolFileState::Out {
                card = card.element(VisuallyHidden::new(t.kept_out_lines));
            }
            let class = match file.state {
                ToolFileState::Copied => "lines linesAdded",
                ToolFileState::Out => "lines linesOut",
                _ => "lines",
            };
            card.child(
                el(&STYLES, class).tag("pre").children(
                    lines
                        .iter()
                        .map(|line| el(&STYLES, "line").tag("span").text(format!("{line}\n"))),
                ),
            )
        }
    };
    if !tag.is_empty() || action.is_some() || sign_in.is_some() {
        let mut tagged = el(&STYLES, "fileTag").tag("span").text(tag);
        if !tag.is_empty() && action.is_some() {
            tagged = tagged.text(" · ");
        }
        if let Some(action) = action {
            tagged = tagged.inline(action);
        }
        let mut foot = el(&STYLES, "fileFoot").child(tagged);
        if let Some(sign_in) = sign_in {
            foot = foot.element(sign_in);
        }
        card = card.child(foot);
    }
    card
}
