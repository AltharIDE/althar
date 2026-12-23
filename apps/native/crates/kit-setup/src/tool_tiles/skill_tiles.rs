//! `setup/SkillTiles`: Settings › Skills, as tiles: Althar ships none of its own, so what is here is the person's
//! (their agents' skill folders and plugins, and what they added from GitHub) and a repository's own
//! (`.claude/skills`). A tile per skill, as servers: the round switch gives it to every role or none, the name opens
//! it in place. Under it, who gets it and where, or Update ready (violet) for one added from GitHub that has a newer
//! version; before both, Didn't load (red) for one of the person's own an agent leaves out, or Frontmatter ignored
//! for one it loads without what its frontmatter sets. Those sort first. Add from GitHub is the dashed tile, and
//! Same skills everywhere sits beside it: it only links each skill into the agents' folders, so it turns on at once,
//! and asks on the way off whether its links stay.

use std::rc::Rc;

use althar_kit::{
    css::el,
    foundations::{Icon, IconName},
    motion::list_motion::{Lists, Options as MotionOptions, list_motion},
    primitives::{Button, ButtonVariant, Dialog, HeadingLevel, Problem, Provide},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, KeyDownEvent, ParentElement as _, RenderOnce,
    SharedString, Window,
};

use super::{
    STYLES,
    server_sheet::SheetGone,
    tool_parts::{
        AddTile, TileGrid, TileLine, TileTone, TilesFailed, TilesLoading, ToolGroup, ToolPlace,
        ToolTile, ToolsEmpty, project_name, reach_of,
    },
    tools::{
        SkillTileModel, TOOL_ROLES, ToolAgentView, ToolProjectView, ToolRoleId, ToolSyncModel,
    },
};
use crate::{
    control_center::ControlToggle,
    control_center::opening,
    said::{Bit, Said},
};

/// Where a repository keeps its own skills.
const SKILLS_FOLDER: &str = ".claude/skills";

type Do = Rc<dyn Fn(&mut Window, &mut App)>;
type Open = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
type Sheet = Rc<dyn Fn(&SkillTileModel, Do) -> AnyElement>;
type OnRoles = Rc<dyn Fn(&SkillTileModel, Vec<ToolRoleId>, &mut Window, &mut App)>;
type OnSync = Rc<dyn Fn(bool, bool, &mut Window, &mut App)>;
type OnOpenChange = Rc<dyn Fn(Option<&SharedString>, &mut Window, &mut App)>;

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

fn is_failed(skill: &SkillTileModel) -> bool {
    skill.failed.is_some()
}

/// Settings › Skills: the person's skills as tiles, a repository's own, and the switch that links them into every agent.
#[derive(IntoElement)]
pub struct SkillTiles {
    id: ElementId,
    skills: Vec<SkillTileModel>,
    agents: Vec<ToolAgentView>,
    projects: Vec<ToolProjectView>,
    sync: ToolSyncModel,
    loading: bool,
    error: Option<SharedString>,
    on_retry: Option<Do>,
    open: Option<Option<SharedString>>,
    default_open: Option<SharedString>,
    on_open_change: Option<OnOpenChange>,
    sheet: Option<Sheet>,
    on_roles: Option<OnRoles>,
    on_add: Option<Do>,
    on_sync: Option<OnSync>,
    heading_level: HeadingLevel,
}

impl SkillTiles {
    pub fn new(
        id: impl Into<ElementId>,
        skills: Vec<SkillTileModel>,
        agents: Vec<ToolAgentView>,
        projects: Vec<ToolProjectView>,
        sync: ToolSyncModel,
    ) -> SkillTiles {
        SkillTiles {
            id: id.into(),
            skills,
            agents,
            projects,
            sync,
            loading: false,
            error: None,
            on_retry: None,
            open: None,
            default_open: None,
            on_open_change: None,
            sheet: None,
            on_roles: None,
            on_add: None,
            on_sync: None,
            heading_level: HeadingLevel::H3,
        }
    }

    /// The skills are still being read: their place, in their shape.
    pub fn loading(mut self, loading: bool) -> SkillTiles {
        self.loading = loading;
        self
    }

    /// Why they couldn't be read, in words; with `on_retry`, Try again beside it.
    pub fn error(mut self, error: Option<SharedString>) -> SkillTiles {
        self.error = error;
        self
    }

    pub fn on_retry(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SkillTiles {
        self.on_retry = Some(Rc::new(on));
        self
    }

    /// The open skill's id, controlled; `None` for the tiles.
    pub fn open(mut self, open: Option<SharedString>) -> SkillTiles {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: Option<SharedString>) -> SkillTiles {
        self.default_open = open;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(Option<&SharedString>, &mut Window, &mut App) + 'static,
    ) -> SkillTiles {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// An opened skill, in place of the tiles: a `SkillSheet`, given its way back. Without it, a name opens nothing.
    pub fn sheet(
        mut self,
        sheet: impl Fn(&SkillTileModel, Do) -> AnyElement + 'static,
    ) -> SkillTiles {
        self.sheet = Some(Rc::new(sheet));
        self
    }

    /// A tile's round switch: every role, or none.
    pub fn on_roles(
        mut self,
        on: impl Fn(&SkillTileModel, Vec<ToolRoleId>, &mut Window, &mut App) + 'static,
    ) -> SkillTiles {
        self.on_roles = Some(Rc::new(on));
        self
    }

    /// Add from GitHub: the consumer opens an `AddSkillDialog`. Without it, nothing offers to add.
    pub fn on_add(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SkillTiles {
        self.on_add = Some(Rc::new(on));
        self
    }

    /// Same skills everywhere, on; or off, with its links left in or taken back out.
    pub fn on_sync(
        mut self,
        on: impl Fn(bool, bool, &mut Window, &mut App) + 'static,
    ) -> SkillTiles {
        self.on_sync = Some(Rc::new(on));
        self
    }

    /// The rank of the groups' names: one under the section's title.
    pub fn heading_level(mut self, level: HeadingLevel) -> SkillTiles {
        self.heading_level = level;
        self
    }
}

impl RenderOnce for SkillTiles {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // The tile opened in place has the focus again as the tiles come back.
        let opened = opening(&self.id, window, cx);
        Provide::new(opened, self.drawn(window, cx))
    }
}

impl SkillTiles {
    fn drawn(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let (t, tw) = (
            &words().kit.setup.skill_tiles,
            &words().kit.setup.tool_words,
        );
        let id = self.id.clone();
        let level = self.heading_level;
        let kept_open = window.use_keyed_state((id.clone(), "open"), cx, {
            let start = self.default_open.clone();
            move |_, _| start
        });
        let asking = window.use_keyed_state((id.clone(), "asking"), cx, |_, _| false);
        let open_id = match &self.open {
            Some(open) => open.clone(),
            None => kept_open.read(cx).clone(),
        };
        let set_open: Open = {
            let controlled = self.open.is_some();
            let on_open_change = self.on_open_change.clone();
            Rc::new(move |next, window, cx| {
                if !controlled {
                    let next = next.clone();
                    kept_open.update(cx, |open, cx| {
                        *open = next;
                        cx.notify();
                    });
                }
                if let Some(on) = &on_open_change {
                    on(next.as_ref(), window, cx);
                }
            })
        };
        let root = el(&STYLES, "section").id((id.clone(), "section"));
        let opened = self
            .sheet
            .as_ref()
            .and(open_id.as_ref())
            .and_then(|open| self.skills.iter().find(|one| &one.id == open));
        // The skill last opened, whose sheet may have been asking something as it went.
        let last = window.use_keyed_state((id.clone(), "last-opened"), cx, |_, _| None);
        let back: Do = {
            let set_open = set_open.clone();
            Rc::new(move |window, cx| set_open(None, window, cx))
        };
        if let (Some(skill), Some(sheet)) = (opened, &self.sheet) {
            last.update(cx, |last, _| *last = Some(skill.clone()));
            return root.element(sheet(skill, back)).into_any_element();
        }
        let root = match (last.read(cx).clone(), &self.sheet) {
            (Some(skill), Some(sheet)) => {
                root.element(Provide::new(Rc::new(SheetGone), sheet(&skill, back)))
            }
            _ => root,
        };
        if self.loading {
            return root
                .element(TilesLoading::new((id, "loading"), tw.loading))
                .into_any_element();
        }
        if let Some(error) = self.error.clone() {
            let mut failed = TilesFailed::new((id, "failed"), error, tw.retry);
            if let Some(on_retry) = self.on_retry.clone() {
                failed = failed.on_retry(move |window, cx| on_retry(window, cx));
            }
            return root.element(failed).into_any_element();
        }

        // A tile as it stands: what fades once its skill is gone, too.
        let still = {
            let (id, projects) = (id.clone(), self.projects.clone());
            Rc::new(move |skill: &SkillTileModel| -> ToolTile {
                let mut tile = ToolTile::new(
                    (id.clone(), SharedString::from(format!("tile-{}", skill.id))),
                    skill.id.clone(),
                    skill.name.clone(),
                    !skill.roles.is_empty(),
                );
                match &skill.failed {
                    Some(failed) => {
                        let words = if failed.loads == Some(true) {
                            t.front_ignored
                        } else {
                            t.didnt_load
                        };
                        tile = tile
                            .opens_name(format!("{} {words}", skill.name))
                            .line(TileLine::new(Some(TileTone::Failed), words));
                    }
                    None if skill.update => {
                        tile = tile
                            .opens_name(format!(
                                "{} {} , {}",
                                skill.name,
                                t.update_ready,
                                words().kit.setup.control_line.yours
                            ))
                            .line(TileLine::new(Some(TileTone::Yours), t.update_ready));
                    }
                    None => {
                        let line = reach_of(skill, &projects, tw);
                        if !line.is_empty() {
                            tile = tile
                                .opens_name(format!("{} {line}", skill.name))
                                .line(SharedString::from(line));
                        }
                    }
                }
                tile
            })
        };
        let tile = |lists: &Lists, skill: &SkillTileModel| -> AnyElement {
            let mut tile = still(skill).moving(lists, {
                let (still, skill) = (still.clone(), skill.clone());
                move || still(&skill)
            });
            if let Some(on_roles) = self.on_roles.clone() {
                let model = skill.clone();
                tile = tile.on_change(move |on, window, cx| {
                    let roles = if on { TOOL_ROLES.to_vec() } else { Vec::new() };
                    on_roles(&model, roles, window, cx)
                });
            }
            if self.sheet.is_some() {
                let (set_open, key) = (set_open.clone(), skill.id.clone());
                tile = tile.on_open(move |window, cx| set_open(Some(key.clone()), window, cx));
            }
            tile.into_any_element()
        };
        let sorted = |list: Vec<&SkillTileModel>| -> Vec<SkillTileModel> {
            let mut list = list;
            list.sort_by(|a, b| {
                is_failed(b)
                    .cmp(&is_failed(a))
                    .then_with(|| b.update.cmp(&a.update))
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
            list.into_iter().cloned().collect()
        };

        let names: Vec<&str> = self
            .agents
            .iter()
            .map(|agent| agent.name.as_ref())
            .collect();
        let same = {
            let (asking, on_sync) = (asking.clone(), self.on_sync.clone());
            el(&STYLES, "cell").element(
                ControlToggle::new(
                    (id.clone(), "same"),
                    t.same,
                    self.sync.on,
                    Icon::new(IconName::Copy).size(16.),
                )
                .class(&STYLES, "tile")
                .line(SharedString::from(if self.sync.on {
                    tw.and(&names)
                } else {
                    tw.off.to_owned()
                }))
                .on_change(move |on, window, cx| {
                    if on {
                        if let Some(on_sync) = &on_sync {
                            on_sync(true, false, window, cx);
                        }
                    } else {
                        asking.update(cx, |asking, cx| {
                            *asking = true;
                            cx.notify();
                        });
                    }
                }),
            )
        };
        let add = self.on_add.clone().map(|on_add| {
            AddTile::new((id.clone(), "add"), t.add).on_click(move |window, cx| on_add(window, cx))
        });
        let linked: usize = self
            .sync
            .targets
            .iter()
            .map(|target| target.adds.len())
            .sum();

        let yours = sorted(
            self.skills
                .iter()
                .filter(|one| one.repository.is_none())
                .collect(),
        );
        let mut repositories: Vec<SharedString> = Vec::new();
        for skill in &self.skills {
            if let Some(repository) = &skill.repository
                && !repositories.contains(repository)
            {
                repositories.push(repository.clone());
            }
        }
        let repositories: Vec<(SharedString, Vec<SkillTileModel>)> = (repositories.into_iter())
            .map(|project| {
                let theirs = (self.skills.iter())
                    .filter(|one| one.repository.as_ref() == Some(&project))
                    .collect();
                let theirs = sorted(theirs);
                (project, theirs)
            })
            .collect();
        // The tiles move as one, in their own grid and each repository's.
        let keys =
            |list: &[SkillTileModel]| list.iter().map(|one| one.id.clone()).collect::<Vec<_>>();
        let version = std::iter::once((SharedString::from("yours"), keys(&yours)))
            .chain(repositories.iter().map(|(project, theirs)| {
                (SharedString::from(format!("repo-{project}")), keys(theirs))
            }))
            .collect();
        let lists = list_motion(
            (id.clone(), "motion"),
            version,
            MotionOptions::default(),
            window,
            cx,
        );
        let mut body = root;
        if yours.is_empty() {
            let places = self
                .agents
                .iter()
                .map(|agent| ToolPlace {
                    id: agent.id.clone(),
                    name: agent.name.clone(),
                    brand: agent.brand,
                    path: agent.folder.clone(),
                })
                .collect();
            let mut grid = TileGrid::new((id.clone(), "none-grid"));
            if let Some(add) = add {
                grid = grid.child(add);
            }
            body = body.element(
                ToolsEmpty::new(
                    (id.clone(), "none"),
                    IconName::Knowledge,
                    t.none_title,
                    t.none_line,
                    level,
                )
                .places(places)
                .child(grid.child(same)),
            );
        } else {
            let mut grid = TileGrid::new((id.clone(), "yours"));
            for one in &yours {
                grid = grid.child(tile(&lists, one));
            }
            if let Some(add) = add {
                grid = grid.child(add);
            }
            body = body.element(grid.child(same));
        }
        if let Some(errors) = &self.sync.errors
            && !errors.is_empty()
        {
            let joined: Vec<&str> = errors.iter().map(|one| one.as_ref()).collect();
            body = body.element(Problem::new((id.clone(), "errors"), joined.join(" ")));
        }
        for (project, theirs) in repositories {
            let mut grid =
                TileGrid::new((id.clone(), SharedString::from(format!("repo-{project}"))));
            for one in &theirs {
                grid = grid.child(tile(&lists, one));
            }
            body = body.element(
                ToolGroup::new(
                    (id.clone(), SharedString::from(format!("group-{project}"))),
                    tw.in_repository(&project_name(&self.projects, &project)),
                    level,
                )
                // Among the note's words, as the web's `<code>` is in its line: the line is as tall as the two faces make it.
                .note(Said::Line(vec![Bit::Span(Box::new(
                    el(&STYLES, "code").tag("code").text(SKILLS_FOLDER),
                ))]))
                .child(grid),
            );
        }
        // Drawn whether or not it is asked: answered, it leaves its copy fading.
        let asked = *asking.read(cx);
        {
            let close = {
                let asking = asking.clone();
                move |cx: &mut App| {
                    asking.update(cx, |asking, cx| {
                        *asking = false;
                        cx.notify();
                    })
                }
            };
            let leave = |take_back: bool| {
                let (close, on_sync) = (close.clone(), self.on_sync.clone());
                move |window: &mut Window, cx: &mut App| {
                    close(cx);
                    if let Some(on_sync) = &on_sync {
                        on_sync(false, take_back, window, cx);
                    }
                }
            };
            let (cancel_close, dialog_close) = (close.clone(), close.clone());
            let (take, keep) = (leave(true), leave(false));
            body = body.element(
                Dialog::new((id.clone(), "stop"), t.off_title, move |_, cx| {
                    dialog_close(cx)
                })
                .open(asked)
                .description(t.off_what(linked as f64))
                .actions([
                    Button::new((id.clone(), "cancel"), t.cancel)
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, _, cx| cancel_close(cx))
                        .into_any_element(),
                    Button::new((id.clone(), "take-back"), t.take_back)
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, window, cx| take(window, cx))
                        .into_any_element(),
                    Button::new((id.clone(), "keep-them"), t.keep_them)
                        .on_click(move |_, window, cx| keep(window, cx))
                        .into_any_element(),
                ]),
            );
        }
        lists.root(body).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use gpui_kit::IntoElement as _;

    use super::{SkillTileModel, SkillTiles, ToolSyncModel};
    use crate::{
        harness::{after, app, frame, named, open, painted, press},
        tool_tiles::SkillSheet,
    };

    /// Removing a skill takes its sheet away as it asks, and the dialog with it: it leaves a copy fading, which
    /// answers nothing, and then nothing.
    #[test]
    fn a_dialog_taken_away_with_its_sheet_leaves_a_copy_fading() {
        let skill: SkillTileModel = serde_json::from_value(serde_json::json!({
            "id": "tag", "name": "tag", "about": "Tags it.", "roles": [], "offIn": [],
            "repository": null, "here": {}, "home": null, "from": "o/r", "update": false,
        }))
        .unwrap();
        let skills = Rc::new(RefCell::new(vec![skill]));
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let removes = skills.clone();
            let sync = ToolSyncModel {
                on: false,
                targets: Vec::new(),
                changes: None,
                errors: None,
            };
            SkillTiles::new(
                "skills",
                skills.borrow().clone(),
                Vec::new(),
                Vec::new(),
                sync,
            )
            .default_open(Some("tag".into()))
            .sheet(move |skill, back| {
                let removes = removes.clone();
                SkillSheet::new(
                    "sheet",
                    skill.clone(),
                    Vec::new(),
                    Vec::new(),
                    move |w, cx| back(w, cx),
                )
                .on_remove(move |window, _| {
                    removes.borrow_mut().clear();
                    window.refresh();
                })
                .into_any_element()
            })
            .into_any_element()
        });
        let button = gpui_kit::Role::Button;
        press("Remove…", cx);
        after(Duration::from_millis(400), cx);
        press("Remove", cx);
        after(Duration::from_millis(40), cx);
        assert!(painted(cx).contains("Remove tag?"));
        assert!(
            named(cx, button, "Remove").is_none(),
            "the copy answers nothing"
        );
        after(Duration::from_millis(200), cx);
        frame(cx);
        assert!(!painted(cx).contains("Remove tag?"));
    }
}
