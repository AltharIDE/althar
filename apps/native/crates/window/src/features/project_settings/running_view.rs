//! What a project runs with no agent (the renderer's `RunningSection.tsx`), in the person's order: the first is what Run
//! starts and what an agent runs by default. Each is made what Run starts, moved up, changed or taken out on hover, and
//! more are added in the same dialogs as from Run. A long list shows its first few until all are asked for. Then how each
//! new task's folder of each repository gets ready before its lead starts, and what is undone as it goes: a module each,
//! with its setup in a line, that opens in place of the page into a task's folder through its life. Then where its tasks'
//! work goes: their worktrees on this computer, or the person's own checkout, changed in the project's Tasks.

use std::rc::Rc;

use althar_contract::{KeptSetup, KeptSetupBy, ProjectRepository, Runnable, RunnableFrom, WorksIn};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, Code, HeadingLevel, IconButton, IconButtonSize, Problem,
};
use althar_kit_setup::runnables::AddWay;
use althar_kit_setup::setup_timeline::{FolderSetup, SetupLines, SetupTimeline};
use althar_kit_setup::{
    SettingDrill, SettingGroup, SettingItem, SettingItems, SettingList, SettingRow,
};
use althar_words::words;
use gpui_kit::{AnyElement, IntoElement as _, ParentElement as _, SharedString};

use super::code_view::OnManage;
use super::setups::{Lines, SetupsModel};
use crate::features::runs::dialogs_view::{RunDialog, RunDialogs};
use crate::features::runs::model::moved;
use crate::features::settings::choices::alike;
use crate::model::State;
use crate::shared::words::short_folder;

static STYLES: Module = Module::new("renderer/features/projectSettings/RunningSection.module.css");
static PAGE: Module = Module::new("renderer/features/projectSettings/ProjectSettings.module.css");

/// How many of what it runs show until all are asked for.
const SHOWN: usize = 6;

/// What of the section is the person's look at it.
#[derive(Clone, Debug, Default)]
pub struct RunningLook {
    /// The repository whose setup is open in place of the page.
    opened: Option<String>,
    all: bool,
}

pub struct Running<'a> {
    pub dialogs: &'a RunDialogs,
    pub setups: &'a SetupsModel,
    pub repositories: Option<Rc<Vec<ProjectRepository>>>,
    /// Where its tasks' worktrees are; none before it has had a task.
    pub worktrees: Option<String>,
    /// Where its new tasks start: a worktree each, or the person's checkout.
    pub works_in: WorksIn,
    pub look: &'a State<RunningLook>,
    /// Goes to where that is set: its Tasks.
    pub on_works_in: OnManage,
}

/// A setup in a few words: what it runs and copies, and whether anything is undone as its folder goes.
pub fn setup_line(setup: Option<&KeptSetup>) -> String {
    let t = &words().app.settings.running;
    let mut said = Vec::new();
    if let Some(setup) = setup {
        match setup.commands.as_slice() {
            [] => {}
            [only] => said.push(only.clone()),
            several => said.push(t.commands(several.len() as f64)),
        }
        if !setup.copy.is_empty() {
            said.push(t.files_copied(setup.copy.len() as f64));
        }
        if setup.teardown.as_ref().is_some_and(|all| !all.is_empty()) {
            said.push(t.undone.to_owned());
        }
    }
    if said.is_empty() {
        t.nothing_to_set_up.to_owned()
    } else {
        said.join(" · ")
    }
}

fn from(one: RunnableFrom) -> &'static str {
    let t = &words().app.settings.running.from;
    match one {
        RunnableFrom::Repository => t.repository,
        RunnableFrom::Person => t.person,
        RunnableFrom::Coordinator => t.coordinator,
        RunnableFrom::Agent => t.agent,
    }
}

impl Running<'_> {
    pub fn draw(&self) -> Vec<AnyElement> {
        let mut drawn = match self.setup() {
            Some(setup) => vec![setup],
            None => {
                let mut parts = vec![self.runs().into_any_element()];
                parts.extend(self.setups_group().map(|group| group.into_any_element()));
                parts.push(self.place().into_any_element());
                parts
            }
        };
        let names: Vec<String> = self
            .repositories
            .iter()
            .flat_map(|all| all.iter())
            .map(|one| one.name.clone())
            .collect();
        drawn.extend(self.dialogs.draw("", &names));
        drawn
    }

    /// A repository's setup, opened in place of the page.
    fn setup(&self) -> Option<AnyElement> {
        let t = &words().app.settings.running;
        let opened = self.look.read(|look| look.opened.clone())?;
        let one = self
            .repositories
            .as_ref()?
            .iter()
            .find(|one| one.id == opened)?;
        let shown = self.setups.shown(&one.id, one.setup.as_ref());
        let (changing, clearing) = (self.setups.clone(), self.setups.clone());
        let (id, cleared) = (one.id.clone(), one.id.clone());
        let mut timeline = SetupTimeline::new(
            "setup-timeline",
            shown.as_ref().and_then(alike::<_, FolderSetup>),
        )
        .on_change(move |next: &SetupLines, _, _| {
            let lines = |all: &[SharedString]| all.iter().map(ToString::to_string).collect();
            changing.change(
                &id,
                Some(Lines {
                    copy: lines(&next.copy),
                    commands: lines(&next.commands),
                    teardown: lines(&next.teardown),
                }),
            );
        })
        .on_clear(move |_, _| clearing.change(&cleared, None));
        if let Some(why) = self.setups.failed() {
            timeline = timeline.error(why);
        }
        let look = self.look.clone();
        Some(
            SettingDrill::new("setup-drill", one.name.clone(), t.back, timeline)
                .aside(t.setups)
                .heading_level(HeadingLevel::H3)
                .on_back(move |_, _| look.update(|look| look.opened = None))
                .into_any_element(),
        )
    }

    /* ---- what it runs ---- */

    fn runs(&self) -> SettingGroup {
        let t = &words().app.settings.running;
        let adding = self.dialogs.clone();
        let mut group = SettingGroup::new("runs", t.runs)
            .heading_level(HeadingLevel::H3)
            .note(t.runs_note)
            .action(
                Button::new("runs-add", t.add)
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .icon(IconName::Plus)
                    .on_click(move |_, _, _| adding.show(Some(RunDialog::Add(AddWay::Type)))),
            );
        let Some(ordered) = self.dialogs.model.shown() else {
            return group;
        };
        if ordered.is_empty() {
            return group.child(
                SettingItems::new("runs-none").item(
                    SettingItem::new("runs-empty", t.empty)
                        .icon(IconName::Play)
                        .detail(t.empty_line),
                ),
            );
        }
        let all = self.look.read(|look| look.all);
        let ids: Vec<String> = ordered.iter().map(|one| one.id.clone()).collect();
        let several = ordered
            .iter()
            .any(|one| one.repository != ordered[0].repository);
        let count = if all { ordered.len() } else { SHOWN };
        group = group.child(
            SettingItems::new("runs-items").label(t.runs).items(
                ordered
                    .iter()
                    .take(count)
                    .enumerate()
                    .map(|(at, one)| self.run(at, one, &ids, several))
                    .collect::<Vec<_>>(),
            ),
        );
        if ordered.len() > SHOWN {
            let look = self.look.clone();
            group = group.child(
                Button::new(
                    "runs-all",
                    if all {
                        t.fewer.to_owned()
                    } else {
                        t.all(ordered.len() as f64)
                    },
                )
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .class(&STYLES, "more")
                .expanded(all)
                .on_click(move |_, _, _| look.update(|look| look.all = !look.all)),
            );
        }
        // What went wrong in a dialog is said in it; here, only what went wrong in the list.
        match self
            .dialogs
            .model
            .error()
            .filter(|_| self.dialogs.showing.read(Option::is_none))
        {
            Some(error) => group.child(Problem::new("runs-error", error)),
            None => group,
        }
    }

    fn run(&self, at: usize, one: &Runnable, ids: &[String], several: bool) -> SettingItem {
        let t = &words().app.settings.running;
        let label = one.name.clone().unwrap_or_else(|| one.command.clone());
        let words_of = el(&STYLES, "runWords").tag("span");
        let mut name = el(&STYLES, "runName").tag("span").child(match &one.name {
            Some(name) => words_of.text(name.clone()),
            None => words_of.child(el(&STYLES, "command").tag("code").text(one.command.clone())),
        });
        if at == 0 {
            name = name.child(el(&STYLES, "first").tag("span").text(t.first));
        }
        let button = |part: &str, icon, label: String| {
            IconButton::new(
                SharedString::from(format!("run-{part}-{}", one.id)),
                icon,
                label,
            )
            .size(IconButtonSize::Small)
        };
        let orders = |next: Vec<String>| {
            let model = self.dialogs.model.clone();
            move |_: &gpui_kit::ClickEvent, _: &mut gpui_kit::Window, _: &mut gpui_kit::App| {
                model.order(next.clone());
            }
        };
        let mut actions = El::new().style("display", "flex").style("gap", "2px");
        if at > 1 {
            actions = actions.element(
                button("up", IconName::Up, t.up(&label)).on_click(orders(moved(ids, at, at - 1))),
            );
        }
        if at > 0 {
            actions = actions.element(
                button("first", IconName::Play, t.make_first(&label))
                    .on_click(orders(moved(ids, at, 0))),
            );
        }
        let (editing, edited) = (self.dialogs.clone(), one.id.clone());
        let (dropping, dropped) = (self.dialogs.model.clone(), one.id.clone());
        actions = actions
            .element(
                button("edit", IconName::Pencil, t.edit(&label)).on_click(move |_, _, _| {
                    editing.show(Some(RunDialog::Edit(edited.clone())));
                }),
            )
            .element(
                button("remove", IconName::Close, t.remove(&label))
                    .on_click(move |_, _, _| dropping.drop_one(&dropped)),
            );
        let mut item = SettingItem::new(
            SharedString::from(format!("run-{}", one.id)),
            name.into_any_element(),
        )
        .icon(if at == 0 {
            IconName::Play
        } else {
            IconName::Terminal
        })
        .heard(label)
        .actions(actions);
        if one.name.is_some() {
            item = item.detail(one.command.clone()).mono(true);
        }
        if several {
            item.aside(one.repository.clone())
        } else {
            item.aside(from(one.from))
        }
    }

    /* ---- how a task's folder gets ready ---- */

    fn setups_group(&self) -> Option<SettingGroup> {
        let t = &words().app.settings.running;
        let all = self.repositories.as_ref().filter(|all| !all.is_empty())?;
        let items = all
            .iter()
            .map(|one| {
                let setup = self.setups.shown(&one.id, one.setup.as_ref());
                let (look, id) = (self.look.clone(), one.id.clone());
                let mut item = SettingItem::new(
                    SharedString::from(format!("setup-{}", one.id)),
                    one.name.clone(),
                )
                .icon(IconName::Folder)
                .detail(setup_line(setup.as_ref()))
                .on_open(move |_, _| {
                    look.update(|look| look.opened = Some(id.clone()));
                });
                if setup.is_some_and(|setup| setup.by == KeptSetupBy::Agent) {
                    item = item.aside(t.by_agent);
                }
                item
            })
            .collect::<Vec<_>>();
        Some(
            SettingGroup::new("setups", t.setups)
                .heading_level(HeadingLevel::H3)
                .note(t.setups_note)
                .child(
                    SettingItems::new("setup-items")
                        .label(t.setups)
                        .items(items),
                ),
        )
    }

    fn place(&self) -> SettingGroup {
        let t = &words().app.settings.running;
        let on = self.on_works_in.clone();
        let checkout = self.works_in == WorksIn::Checkout;
        let row = SettingRow::new(
            "work-place",
            if checkout { t.checkout } else { t.worktrees },
            move |ids, _, _| {
                Button::new("work-place-change", t.change)
                    .size(ButtonSize::Small)
                    .description(ids.labelled_by)
                    .on_click(move |_, window, cx| on(window, cx))
                    .into_any_element()
            },
        )
        .mark(el(&PAGE, "glyph").styling(Icon::new(IconName::Folder).size(15.)));
        let row = match (&self.worktrees, checkout) {
            (_, true) => row.note(t.checkout_note),
            (None, _) => row.note(t.worktrees_unmade),
            (Some(at), _) => row.note(
                Code::el(short_folder(at))
                    .class(&PAGE, "code")
                    // Alone in the note, as a word of it is: its chip is as wide as its words.
                    .style("width", "fit-content")
                    // Nor does its padding make its line any taller, as an inline box's doesn't.
                    .style("margin-bottom", "-2px")
                    .into_any_element(),
            ),
        };
        SettingGroup::new("work-places", t.r#where)
            .heading_level(HeadingLevel::H3)
            .child(SettingList::new().rows(row))
    }
}
