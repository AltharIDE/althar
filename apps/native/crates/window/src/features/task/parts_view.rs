//! A task's parts, as its bar shows them (the renderer's `features/task/parts.tsx`): its worktree, its pull requests, a
//! review it drafted, its issue, what it runs, and what it made. Each acts through what the window can already do: Merge
//! accepts, Post it posts the draft, a failing check asks the lead to fix it, Remove takes the folder. What a task takes on
//! comes from Add: a pull request, opened or attached, and what only its lead can take on (a worktree, a review, an issue, a
//! page), asked of it in the person's words.

use std::rc::Rc;

use althar_contract::{
    ChangeSummary, ChangeSummaryState, ChecksSummaryListItemState, ChecksSummaryOutcome,
    ReviewDraftState, ShipUnderWay, TaskAction, TaskPhase, ThreadItem, ThreadSnapshot,
    ThreadSnapshotTask, ThreadSnapshotTaskLine, WorksIn,
};
use althar_kit::css::{Module, el};
use althar_kit::foundations::IconName;
use althar_kit::foundations::keys::mod_key;
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, Field, MergeStanding as KitStanding, Segmented,
    SegmentedOption,
};
use althar_kit_chrome::task_parts::{
    PartAct, PartAction, PartConfirm, PartForm, PartIcon, PartKind, PartLine, PartShots, PartTone,
    PartVariant, TaskPartModel, TaskParts, WorktreeBody, WorktreeBodyProps, WorktreeFile,
    part_lines,
};
use althar_words::{args, words};
use gpui_kit::{
    AnyElement, App, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, RenderOnce,
    SharedString, Window, div,
};

use super::model::{TaskModel, WORKSPACE};
use super::outputs::Accept;
use crate::data::merges::MergeStanding;
use crate::features::project::worker_placement::worker_name_of;
use crate::shared::tasks::run_address::address_of;
use crate::shared::tasks::standing::{
    CheckFailures, MergeNow, check_failures_of, offers_merge_when_green,
};
use crate::shared::thread::kit;
use crate::shared::words::{device, product_brand};
use crate::styles;

static STYLES: Module = styles::module("renderer/features/task/parts.module.css");

pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;
/// Something told, by name: an address, a branch, words for the lead.
type Told = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// How many of a drafted review's findings its part shows.
const SHOWN: usize = 5;

/// What the parts do that isn't the model's alone: what the screen opens and shows.
pub struct PartsActions {
    pub see_changes: Option<Act>,
    /// The editor files open in, by name, and opening its folder there.
    pub open_in_editor: Option<(String, Act)>,
    /// Copies its files here from its worker, and whether it is copying them.
    pub copy_worker: Option<(bool, Act)>,
    /// Opens where a run answers: beside the conversation.
    pub open_run: Told,
    pub to_outputs: Act,
    /// Says something to the lead, in the person's words.
    pub ask_lead: Told,
    /// Attaches a pull request it didn't open.
    pub attach: Option<Told>,
    /// The tasks its lead started: a part of its own.
    pub started: Option<TaskPartModel>,
}

fn act(does: impl Fn() + 'static) -> Option<Act> {
    Some(Rc::new(move |_: &mut Window, _: &mut App| does()))
}

fn press(model: &Rc<TaskModel>, does: impl Fn(&TaskModel) + 'static) -> Option<Act> {
    let model = model.clone();
    act(move || does(&model))
}

fn opens(url: &str) -> Option<Act> {
    let url = url.to_owned();
    Some(Rc::new(move |_: &mut Window, cx: &mut App| {
        althar_kit::links::open(&url, cx);
    }))
}

fn action(label: impl Into<SharedString>, on: Option<Act>) -> PartAction {
    PartAction {
        on_click: on,
        ..PartAction::new(label)
    }
}

fn quiet(label: impl Into<SharedString>, on: Option<Act>) -> PartAction {
    PartAction {
        variant: Some(PartVariant::Quiet),
        ..action(label, on)
    }
}

/// Out of Althar: its page, in the person's browser.
fn outside(label: impl Into<SharedString>, url: &str) -> PartAction {
    PartAction {
        icon: Some(IconName::External),
        ..quiet(label, opens(url))
    }
}

fn kit_standing(standing: MergeStanding) -> KitStanding {
    match standing {
        MergeStanding::Merging => KitStanding::Merging,
        MergeStanding::Queued => KitStanding::Queued,
        MergeStanding::Merged => KitStanding::Merged,
    }
}

/// Whether its first change, the one Work toward moves, has an open pull request it follows: what decides what working
/// toward another branch does there. Only where every repository of it is known to have one, or none, is it said for sure.
fn open_of(task: &ThreadSnapshotTask) -> &'static str {
    let mut open = task
        .changes
        .iter()
        .filter(|change| change.state == ChangeSummaryState::Open)
        .peekable();
    if open.peek().is_none() {
        return "none";
    }
    let unplaced = open.clone().any(|change| change.change.is_none());
    let first = open.any(|change| {
        change
            .change
            .as_ref()
            .is_some_and(|change| change.name.is_none())
    });
    if !first && !unplaced {
        return "none";
    }
    let named = task.changes.iter().any(|change| {
        change
            .change
            .as_ref()
            .is_some_and(|change| change.name.is_some())
    });
    if !unplaced && !named && task.here.is_empty() {
        "all"
    } else {
        "some"
    }
}

/// The branch a worktree started from, as the branch it goes into: origin/main is main.
fn base_of(base: Option<&str>) -> Option<&str> {
    let base = base.filter(|base| !base.is_empty())?;
    let base = base.strip_prefix("refs/remotes/").unwrap_or(base);
    Some(base.strip_prefix("origin/").unwrap_or(base))
}

/// Merge, or, on a change stacked on another whose pull request is open, the stack through it: the one below first.
fn merge_label(change: &ChangeSummary) -> SharedString {
    let t = &words().app.task.parts;
    match change.change.as_ref().and_then(|one| one.below.as_deref()) {
        None => t.merge.into(),
        Some(below) => t.merge_through(below, &change.short).into(),
    }
}

/// The task as the parts read it.
struct Reading<'a> {
    head: &'a ThreadSnapshot,
    task: &'a ThreadSnapshotTask,
    model: &'a Rc<TaskModel>,
    ship: Option<ShipUnderWay>,
    host: &'a str,
}

/// The task's parts, from what the window knows of it.
pub fn parts_of(
    head: &ThreadSnapshot,
    items: &[ThreadItem],
    model: &Rc<TaskModel>,
    mut on: PartsActions,
) -> Vec<TaskPartModel> {
    let t = &words().app.task.parts;
    let read = Reading {
        head,
        task: &head.task,
        model,
        ship: model.outputs().ship(&head.task, model.ship_pressed()),
        host: head
            .host
            .as_ref()
            .map_or(t.the_host, |host| host.name.as_str()),
    };
    let mut parts = Vec::new();
    parts.extend(read.worktree(&on));
    parts.extend(read.helpers());
    parts.extend(read.lines());
    parts.extend(head.task.changes.iter().map(|one| read.change(one, &on)));
    parts.extend(read.drafts(items));
    parts.extend(read.issues());
    parts.extend(read.runs(&on));
    parts.extend(on.started.take());
    parts.extend(read.shots(&on));
    parts
}

impl Reading<'_> {
    fn worktree(&self, on: &PartsActions) -> Option<TaskPartModel> {
        let t = &words().app.task.parts;
        let (task, model) = (self.task, self.model);
        let worktree = task.worktree.as_deref()?;
        let settled = task.phase == Some(TaskPhase::Settled);
        let moving = task.moving.as_ref();
        let seen = moving.and_then(|moving| Some((moving.to, moving.seen.clone()?)));
        // A move between the workspace and a worker that waits for its lead's turn: said, and called off, here.
        let placing = task
            .placing
            .as_ref()
            .filter(|placing| !placing.why.is_empty());
        let movable = !settled && task.branch.is_some();
        let switch = || {
            let (to, consent) = seen.clone()?;
            press(model, move |model| {
                model.move_to_checkout(to, Some(&consent))
            })
        };
        let drops = || press(model, TaskModel::drop_move);
        let moves = if !movable {
            Vec::new()
        } else if placing.is_some() {
            // Back where it runs: the move that waited is called off.
            let back = task.worker_id.clone().unwrap_or_else(|| WORKSPACE.into());
            vec![quiet(
                t.call_off,
                press(model, move |model| model.move_to(&back, None)),
            )]
        } else if moving.is_none() {
            let local = task.local == Some(true);
            if !local && task.worker_id.is_some() {
                // On a worker, its folder there is its work: it comes to the home before it can work Local.
                Vec::new()
            } else {
                let to = if local {
                    WorksIn::Worktree
                } else {
                    WorksIn::Checkout
                };
                vec![quiet(
                    if local { t.to_worktree } else { t.to_local },
                    press(model, move |model| model.move_to_checkout(to, None)),
                )]
            }
        } else if seen.is_none() {
            vec![quiet(t.call_off, drops())]
        } else {
            vec![
                PartAction {
                    variant: Some(PartVariant::Signal),
                    ..action(t.switch_it, switch())
                },
                quiet(t.stay_in_worktree, drops()),
            ]
        };
        let why = moving
            .map(|moving| moving.why.clone())
            .or_else(|| placing.map(|placing| placing.why.clone()));
        let mut part = TaskPartModel::new(
            "worktree",
            PartIcon::Icon(IconName::Folder),
            if task.local == Some(true) {
                t.local
            } else {
                t.worktree
            },
            // A move that waits says why, in place of its files; one that asks waits on the person.
            why.unwrap_or_else(|| t.files(task.files.len() as f64)),
        );
        if movable && seen.is_some() {
            part.tone = Some(PartTone::You);
            part.act = Some(PartAct {
                label: t.switch_it.into(),
                on_click: switch(),
                ..PartAct::default()
            });
        }
        let mut body = WorktreeBody::new(
            "task-worktree",
            WorktreeBodyProps {
                branch: task.branch.clone().map(Into::into),
                target: task
                    .toward
                    .as_deref()
                    .or(base_of(task.base_ref.as_deref()))
                    .map(|branch| branch.to_owned().into()),
                // On a worker, its folder is there: the workspace's copy of it is no place to open.
                folder: task.worker_id.is_none().then(|| worktree.to_owned().into()),
                place: task
                    .worker_id
                    .as_deref()
                    .map(|worker| worker_name_of(worker, None).into()),
                files: task
                    .files
                    .iter()
                    .map(|file| WorktreeFile {
                        path: file.path.clone().into(),
                        add: file.add.get() as u32,
                        del: file.del.get() as u32,
                        binary: file.binary,
                    })
                    .collect(),
                toward_note: movable.then(|| t.toward_note(open_of(task)).into()),
            },
        );
        if movable {
            let towards = model.clone();
            body = body.on_toward(move |branch, _, cx| {
                let going = towards.work_toward(branch);
                cx.spawn(async move |_| going.await.map(SharedString::from))
            });
        }
        part.body = Some(body.into_any_element());
        part.actions = moves;
        if let Some((editor, open)) = &on.open_in_editor
            && task.worker_id.is_none()
        {
            part.actions.push(PartAction {
                icon: Some(IconName::External),
                ..quiet(t.open_in(editor), Some(open.clone()))
            });
        }
        part.actions
            .extend(copy_action(task.worker_id.as_deref(), &on.copy_worker));
        if settled {
            let uncommitted = task.files.iter().filter(|file| file.uncommitted).count();
            part.actions.push(PartAction {
                end: true,
                confirm: Some(PartConfirm {
                    says: if uncommitted > 0 {
                        t.uncommitted(uncommitted as f64).into()
                    } else {
                        t.remove_all.into()
                    },
                    keep: t.keep.into(),
                    go: t.remove.into(),
                }),
                ..quiet(t.remove, press(model, TaskModel::remove_folder))
            });
        }
        if let Some(see) = on.see_changes.as_ref().filter(|_| !task.files.is_empty()) {
            part.actions.push(PartAction {
                variant: Some(PartVariant::Signal),
                end: true,
                kbd: Some(mod_key("D").into()),
                ..action(t.see_changes, Some(see.clone()))
            });
        }
        Some(part)
    }

    /// Its lead's helpers at work, each on one of its changes, with Stop.
    fn helpers(&self) -> Vec<TaskPartModel> {
        let t = &words().app.task.parts;
        let helpers = self.task.helpers.iter().flatten();
        helpers
            .map(|helper| {
                let id = helper.id.clone();
                TaskPartModel {
                    tone: Some(PartTone::Live),
                    actions: vec![quiet(
                        t.stop_helper,
                        press(self.model, move |model| model.stop_helper(&id)),
                    )],
                    ..TaskPartModel::new(
                        format!("helper:{}", helper.id),
                        PartIcon::Icon(IconName::Agents),
                        t.helper(&helper.name),
                        t.helper_on(helper.change.as_deref(), &helper.model),
                    )
                }
            })
            .collect()
    }

    fn ship_of(&self, line: &ThreadSnapshotTaskLine) -> Option<PartAction> {
        let name = line.name.clone();
        line.waiting.then(|| {
            quiet(
                words().app.task.parts.ship,
                press(self.model, move |model| model.ship_change(&name)),
            )
        })
    }

    /// Several changes: a row for each, named; one with a pull request is that pull request's row, with its own Ship where
    /// commits wait on it.
    fn lines(&self) -> Vec<TaskPartModel> {
        let t = &words().app.task.parts;
        let has = |url: &str| self.task.changes.iter().any(|change| change.url == url);
        let lines = self.task.lines.iter().flatten();
        lines
            .filter(|line| !line.url.as_deref().is_some_and(has))
            .map(|line| {
                let standing = match &line.waits_for {
                    None => t.no_pull_request.to_owned(),
                    Some(on) => t.waits_for(on),
                };
                TaskPartModel {
                    tone: line.helper.is_some().then_some(PartTone::Live),
                    facts: line_facts(line),
                    actions: self.ship_of(line).into_iter().collect(),
                    ..TaskPartModel::new(
                        format!("change:{}", line.id),
                        PartIcon::Icon(IconName::Branch),
                        line.name.clone(),
                        if line.waiting {
                            format!("{standing} · {}", t.waiting_for_ship)
                        } else {
                            standing
                        },
                    )
                }
            })
            .collect()
    }

    /// A pull request, with what is done from its row.
    fn change(&self, change: &ChangeSummary, on: &PartsActions) -> TaskPartModel {
        let t = &words().app.task.parts;
        let merging = &words().kit.primitives.merge_button;
        let outputs = self.model.outputs();
        let is_open = change.state == ChangeSummaryState::Open;
        // Only the checks its host requires: an optional one's failure neither fails the row nor holds Merge back.
        let counted = check_failures_of(change);
        let failing = is_open && counted.outcome == ChecksSummaryOutcome::Failed;
        let merge = outputs.standing(self.task, &change.url);
        let awaits = outputs.awaits(self.task, &change.url);
        let ready = merge.is_none()
            && !awaits
            && is_open
            && !change.draft
            && counted.outcome == ChecksSummaryOutcome::Passed
            && change.queued != Some(true);
        let line = self
            .task
            .lines
            .iter()
            .flatten()
            .find(|one| one.url.as_deref() == Some(change.url.as_str()));
        let waits_on_ship = line.is_some_and(|line| line.waiting);
        let said = merge.map(|merge| match merge {
            MergeStanding::Merging => "merging",
            MergeStanding::Queued => "queued",
            MergeStanding::Merged => "merged",
        });
        // Its checks still running, all that stands in the way: Merge when checks pass in Merge's place, and once pressed,
        // where it stands with Don't merge beside it; one that came back says why.
        let waits_green = is_open && outputs.waits_green(self.task, self.ship.as_ref(), change);
        let ship_merges = self
            .ship
            .as_ref()
            .is_some_and(|ship| ship.route.far == althar_contract::ShipFar::Merge);
        let offers_green = !ship_merges
            && !waits_green
            && offers_merge_when_green(
                change,
                MergeNow {
                    merging: said,
                    awaits,
                    held: self.task.held.is_some(),
                    waits_on_ship,
                },
            );
        let accept = |bypass: bool| {
            let (outputs, accept) = (
                outputs.clone(),
                Accept {
                    head: change.head.clone().unwrap_or_default(),
                    url: change.url.clone(),
                    bypass_queue: bypass,
                },
            );
            act(move || outputs.accept(vec![accept.clone()])).filter(|_| change.head.is_some())
        };
        let green = || {
            let (outputs, task, change) = (outputs.clone(), self.task.id.clone(), change.clone());
            act(move || outputs.merge_when_green(&task, &change))
        };
        let leaves = || {
            let (outputs, task, ship) = (
                outputs.clone(),
                Rc::new(self.task.clone()),
                self.ship.clone(),
            );
            let url = change.url.clone();
            act(move || outputs.leave_green(&task, ship.as_ref(), Some(&url)))
        };

        let waits_for = change
            .change
            .as_ref()
            .and_then(|one| one.waits_for.as_deref());
        let standing = match waits_for.filter(|_| merge.is_none()) {
            Some(on) => t.waits_for(on),
            None => stands(change, said, &counted),
        };
        let mut part = TaskPartModel::new(
            format!("pr:{}", change.url),
            PartIcon::Icon(IconName::Pr),
            // One of several changes: by its name, its pull request's number in where it stands.
            line.map_or_else(|| change.short.clone(), |line| line.name.clone()),
            match line {
                None => standing,
                Some(line) => {
                    let ship = if line.waiting {
                        format!(" · {}", t.waiting_for_ship)
                    } else {
                        String::new()
                    };
                    format!("{} · {standing}{ship}", change.short.clone())
                }
            },
        );
        let merges = |standing: Option<KitStanding>, on_click: Option<Act>| PartAct {
            label: merge_label(change),
            standing: Some(standing),
            on_click,
            ..PartAct::default()
        };
        (part.tone, part.act) = if failing {
            let see = PartAct {
                label: t.see_check.into(),
                ..PartAct::default()
            };
            (Some(PartTone::Bad), Some(see))
        } else if waits_green {
            let queued = change.queued == Some(true);
            let waits = PartAct {
                label: merging.when_green.into(),
                standing: Some(Some(if queued {
                    KitStanding::Queued
                } else {
                    KitStanding::Waiting
                })),
                when_green: true,
                on_leave: leaves(),
                ..PartAct::default()
            };
            (Some(PartTone::Live), Some(waits))
        } else if offers_green {
            let offers = PartAct {
                label: merging.when_green.into(),
                standing: Some(None),
                when_green: true,
                on_click: green(),
                ..PartAct::default()
            };
            (Some(PartTone::You), Some(offers))
        } else if ready {
            (Some(PartTone::You), Some(merges(None, accept(false))))
        } else {
            match merge {
                // Pressed: the row stays, Merge answering the press in its place, until its host has it.
                Some(MergeStanding::Merging) => (
                    Some(PartTone::Live),
                    Some(merges(Some(KitStanding::Merging), None)),
                ),
                Some(MergeStanding::Queued) => (Some(PartTone::Live), None),
                _ => (None, None),
            }
        };

        part.facts
            .push((t.title.into(), change.title.clone().into()));
        part.facts
            .extend(line.map(line_facts).into_iter().flatten());
        if let Some(checks) = &change.checks {
            let optional: Vec<&str> = counted.optional.iter().map(String::as_str).collect();
            let said = t.checks_said(
                &args::Checks {
                    outcome: checks.outcome.as_str(),
                    passed: checks.passed.get(),
                    running: checks.running.get(),
                },
                &args::Failures {
                    outcome: counted.outcome.as_str(),
                    failed: counted.failed,
                    optional: &optional,
                },
            );
            part.facts.push((t.checks.into(), said.into()));
        }
        if let Some(back) = outputs
            .sent_back(self.task, self.ship.as_ref(), change)
            .filter(|_| is_open)
        {
            part.facts.push((t.not_merged.into(), back.into()));
        }
        if let Some(target) = &change.target {
            part.facts.push((t.into.into(), target.clone().into()));
        }
        if failing && let Some(checks) = &change.checks {
            let lines = checks
                .list
                .iter()
                .filter(|check| {
                    check.state == ChecksSummaryListItemState::Failed
                        && !counted.optional.contains(&check.name)
                })
                .map(|check| {
                    let more = check
                        .summary
                        .as_ref()
                        .map_or_else(String::new, |summary| format!("\n  {summary}"));
                    PartLine::new(format!("✗ {}{more}", check.name), "")
                })
                .collect();
            part.body = Some(part_lines("failing-checks", lines, true).into_any_element());
        }

        let signal = |action: PartAction| PartAction {
            variant: Some(PartVariant::Signal),
            ..action
        };
        if ready || merge == Some(MergeStanding::Merging) {
            let bypasses = ready
                && change.can_bypass_queue == Some(true)
                && change.unpushed.get() == 0.
                && self.task.held.is_none()
                && !waits_on_ship;
            part.actions.push(signal(PartAction {
                // Merge, and where it stands from the press on: pressed, it answers in its place.
                standing: Some(merge.filter(|_| !ready).map(kit_standing)),
                on_bypass_queue: bypasses.then(|| accept(true)).flatten(),
                ..action(merge_label(change), accept(false))
            }));
        }
        if offers_green {
            part.actions.push(signal(PartAction {
                standing: Some(None),
                ..action(merging.when_green, green())
            }));
        } else if waits_green {
            part.actions.push(quiet(merging.leave, leaves()));
        }
        part.actions
            .extend(line.and_then(|line| self.ship_of(line)));
        if failing && change.checks.is_some() {
            let failed: Vec<&str> = counted.failing.iter().map(String::as_str).collect();
            let (asks, ask) = (on.ask_lead.clone(), t.fix_ask(&failed, &change.short));
            part.actions.push(action(
                t.fix_it,
                Some(Rc::new(move |window: &mut Window, cx: &mut App| {
                    asks(&ask, window, cx)
                })),
            ));
        }
        part.actions
            .push(outside(t.on_host(self.host), &change.url));
        part
    }

    /// The review drafts in the thread still waiting to be posted: the latest of each.
    fn drafts(&self, items: &[ThreadItem]) -> Vec<TaskPartModel> {
        let t = &words().app.task.parts;
        let drafts = items.iter().filter_map(|item| match item {
            ThreadItem::ReviewDraftItem(item)
                if item.content.state == ReviewDraftState::Pending =>
            {
                Some(&item.content)
            }
            _ => None,
        });
        drafts
            .map(|draft| {
                let posts = || {
                    let (id, revision) = (draft.draft_id.clone(), draft.revision);
                    press(self.model, move |model| {
                        model.conversation().post_review(&id, revision, None)
                    })
                };
                let lines = draft
                    .comments
                    .iter()
                    .take(SHOWN)
                    .enumerate()
                    .map(|(at, comment)| {
                        let first = comment.body.split('\n').next().unwrap_or_default();
                        PartLine::new(format!("{}. {first}", at + 1), "")
                    })
                    .collect();
                TaskPartModel {
                    tone: Some(PartTone::You),
                    act: Some(PartAct {
                        label: t.post_it.into(),
                        on_click: posts(),
                        ..PartAct::default()
                    }),
                    body: Some(
                        part_lines(format!("draft-{}", draft.draft_id), lines, false)
                            .into_any_element(),
                    ),
                    actions: vec![
                        PartAction {
                            variant: Some(PartVariant::Signal),
                            ..action(t.post_on(&format!("#{}", draft.number)), posts())
                        },
                        outside(t.on_host(self.host), &draft.url),
                    ],
                    ..TaskPartModel::new(
                        format!("draft:{}", draft.draft_id),
                        PartIcon::Icon(IconName::Answer),
                        t.draft,
                        t.findings(draft.comments.len() as f64),
                    )
                }
            })
            .collect()
    }

    /// Each issue it came from, on any trackers: from a runtime before, its one issue.
    fn issues(&self) -> Vec<TaskPartModel> {
        let t = &words().app.task.parts;
        super::issues::issues_of(self.task)
            .into_iter()
            .enumerate()
            .map(|(at, issue)| {
                let linear = issue.product == althar_contract::Product::Linear;
                TaskPartModel {
                    facts: vec![
                        (t.title.into(), issue.title.clone().into()),
                        (t.issue_status.into(), issue.status.name.clone().into()),
                    ],
                    actions: vec![outside(
                        t.in_tracker(if linear { "Linear" } else { self.host }),
                        &issue.url,
                    )],
                    ..TaskPartModel::new(
                        // Its first keeps the id one issue always had.
                        if at == 0 {
                            "issue".to_owned()
                        } else {
                            format!("issue:{}:{}", issue.product.as_str(), issue.r#ref)
                        },
                        kit::brand(&format!("{:?}", product_brand(issue.product)))
                            .map_or(PartIcon::Icon(IconName::List), PartIcon::Brand),
                        issue.key.clone(),
                        issue.title.clone(),
                    )
                }
            })
            .collect()
    }

    fn runs(&self, on: &PartsActions) -> Vec<TaskPartModel> {
        let t = &words().app.task.parts;
        let runs = self.task.launches.iter().filter(|one| one.ended.is_none());
        runs.map(|launch| {
            let address = launch.url.as_deref();
            // One on a worker answers through the workspace, at an address of Althar's own: it says its port by the
            // worker's name, where its home does.
            let worker = launch
                .worker_id
                .as_deref()
                .map(|worker| worker_name_of(worker, None));
            let shown = address
                .filter(|_| worker.is_none() || launch.shown.is_some())
                .map(|address| address_of(address, launch.shown.as_deref()));
            let name = launch
                .name
                .clone()
                .or_else(|| shown.clone())
                .or_else(|| launch.label.clone())
                .unwrap_or_else(|| launch.command.clone());
            let answers = shown.map(|shown| match (&worker, address) {
                (None, Some(address)) => address.to_owned(),
                _ => shown,
            });
            let mut actions = Vec::new();
            if let Some(address) = address {
                let (opens, address) = (on.open_run.clone(), address.to_owned());
                actions.push(PartAction {
                    icon: Some(IconName::External),
                    ..action(
                        t.open,
                        Some(Rc::new(move |window: &mut Window, cx: &mut App| {
                            opens(&address, window, cx)
                        })),
                    )
                });
            }
            let id = launch.id.clone();
            actions.push(PartAction {
                end: true,
                ..quiet(
                    t.stop,
                    press(self.model, move |model| {
                        model.conversation().stop_launch(&id)
                    }),
                )
            });
            TaskPartModel {
                tone: Some(PartTone::Live),
                facts: answers
                    .map(|at| (t.answers_at.into(), at.into()))
                    .into_iter()
                    .collect(),
                actions,
                ..TaskPartModel::new(
                    format!("run:{}", launch.id),
                    PartIcon::Icon(if address.is_none() {
                        IconName::Play
                    } else {
                        IconName::Globe
                    }),
                    name,
                    worker.map_or_else(|| t.running.to_owned(), |worker| t.running_on(&worker)),
                )
            }
        })
        .collect()
    }

    fn shots(&self, on: &PartsActions) -> Option<TaskPartModel> {
        let t = &words().app.task.parts;
        let shots = super::outcome::outcome_of(self.head, &self.model.items()).shots;
        let first = shots.first()?;
        let drawn = shots
            .iter()
            .filter_map(|shot| {
                let picture = &shot.shot.shot;
                let src = picture.thumb.clone().or_else(|| picture.src.clone())?;
                Some((
                    shot.id.clone().into(),
                    src.into(),
                    shot.caption.clone().into(),
                ))
            })
            .collect();
        Some(TaskPartModel {
            body: Some(
                PartShots::new("part-shots", drawn)
                    .into_el()
                    .into_any_element(),
            ),
            actions: vec![action(t.in_outputs, Some(on.to_outputs.clone()))],
            ..TaskPartModel::new(
                "shots",
                PartIcon::Icon(IconName::Image),
                t.shots(shots.len() as f64),
                first.caption.clone(),
            )
        })
    }
}

fn line_facts(line: &ThreadSnapshotTaskLine) -> Vec<(SharedString, SharedString)> {
    let t = &words().app.task.parts;
    let mut facts = vec![(t.branch.into(), line.branch.clone().into())];
    if let Some(on) = &line.stacked_on {
        facts.push((t.stacked_on.into(), on.clone().into()));
    }
    if let Some(helper) = &line.helper {
        facts.push((t.helper_on_it.into(), helper.clone().into()));
    }
    facts
}

/// Where a pull request stands, in a few words.
fn stands(change: &ChangeSummary, merge: Option<&str>, counted: &CheckFailures) -> String {
    words().app.task.parts.stands(
        &args::AppTaskPartsStandsChange {
            state: change.state.as_str(),
            draft: change.draft,
            queued: change.queued,
            checks: change.checks.as_ref().map(|checks| args::ChangeChecks {
                outcome: checks.outcome.as_str(),
            }),
        },
        merge,
        &args::AppTaskPartsStandsCounted {
            outcome: counted.outcome.as_str(),
            failed: counted.failed,
        },
    )
}

/// A small button under a form.
fn go(id: &'static str, label: &'static str, on: Act) -> AnyElement {
    div()
        .child(
            Button::new(id, label)
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Signal)
                .on_click(move |_, window, cx| on(window, cx)),
        )
        .into_any_element()
}

fn note(words: impl Into<SharedString>) -> althar_kit::css::El {
    el(&STYLES, "note").tag("p").text(words)
}

/// A short form: one field and its button, which asks or does at once and goes back to the list.
fn one_field(label: &'static str, button: &'static str, on: Told, done: Act) -> OneField {
    OneField {
        label,
        button,
        on,
        done,
    }
}

#[derive(IntoElement)]
struct OneField {
    label: &'static str,
    button: &'static str,
    on: Told,
    done: Act,
}

impl RenderOnce for OneField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let OneField {
            label,
            button,
            on,
            done,
        } = self;
        // Kept as the form is drawn again: its task moves while it is written in.
        let typed = window.use_keyed_state((label, 1usize), cx, |_, _| SharedString::default());
        let hears = typed.clone();
        let submit: Act = Rc::new(move |window: &mut Window, cx: &mut App| {
            let said = typed.read(cx).trim().to_owned();
            if !said.is_empty() {
                on(&said, window, cx);
                done(window, cx);
            }
        });
        let enters = submit.clone();
        el(&STYLES, "form")
            .element(
                div()
                    .id(label)
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" {
                            cx.stop_propagation();
                            enters(window, cx);
                        }
                    })
                    .child(
                        Field::new((label, 0usize))
                            .placeholder(label)
                            .aria_label(label)
                            .on_change(move |value, _, cx| {
                                let value = value.clone();
                                hears.update(cx, |typed, _| *typed = value);
                            }),
                    ),
            )
            .element(go("part-form-go", button, submit))
    }
}

/// A pull request taken on: a draft of its own opened, or one attached.
#[derive(IntoElement)]
struct PullRequestForm {
    branch: Option<String>,
    open: Option<Act>,
    attach: Option<Told>,
    done: Act,
}

impl RenderOnce for PullRequestForm {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let PullRequestForm {
            branch,
            open,
            attach,
            done,
        } = self;
        let t = &words().app.task.parts;
        let attaches = window.use_keyed_state("part-pr-how", cx, |_, _| open.is_none());
        let mut form = el(&STYLES, "form");
        if open.is_some() && attach.is_some() {
            let chooses = attaches.clone();
            form = form.element(
                Segmented::new(
                    "part-pr-how",
                    vec![
                        SegmentedOption::new("open", t.open_one),
                        SegmentedOption::new("attach", t.attach_one),
                    ],
                    Some(if *attaches.read(cx) { "attach" } else { "open" }.into()),
                )
                .label(t.add.pr.name)
                .on_change(move |how, window, cx| {
                    let attach = how == "attach";
                    chooses.update(cx, |now, _| *now = attach);
                    window.refresh();
                }),
            );
        }
        let opening = open.filter(|_| !*attaches.read(cx));
        match (opening, attach) {
            (Some(open), _) => form
                .child(note(
                    t.draft_note(branch.as_deref().unwrap_or(t.its_branch)),
                ))
                .element(go(
                    "part-form-go",
                    t.open_it,
                    Rc::new(move |window: &mut Window, cx: &mut App| {
                        open(window, cx);
                        done(window, cx);
                    }),
                )),
            (None, Some(attach)) => form.element(one_field(t.pr_field, t.add_it, attach, done)),
            (None, None) => form,
        }
    }
}

/// What a task can take on from Add, each with its form; one that can't be taken on now has none, and isn't offered.
pub fn kinds_of(head: &ThreadSnapshot, model: &Rc<TaskModel>, on: &PartsActions) -> Vec<PartKind> {
    let t = &words().app.task.parts;
    let task = &head.task;
    let working = task.phase != Some(TaskPhase::Settled);
    let kind = |kind: &'static str,
                icon: IconName,
                name: &'static str,
                about: &'static str,
                form: Option<PartForm>| PartKind {
        kind: kind.into(),
        icon: Some(icon),
        name: name.into(),
        about: about.into(),
        form: form.filter(|_| working),
    };
    // What only its lead can take on, asked of it in the person's words.
    let asks = |label: &'static str, words: fn(&str) -> String| -> Option<PartForm> {
        let ask = on.ask_lead.clone();
        Some(Rc::new(move |done: Act| {
            let ask = ask.clone();
            let tells: Told = Rc::new(move |said: &str, window: &mut Window, cx: &mut App| {
                ask(&words(said), window, cx)
            });
            one_field(label, althar_words::words().app.task.parts.ask, tells, done)
                .into_any_element()
        }))
    };
    let connected = head.host.as_ref().is_some_and(|host| host.connected);
    let open = (task.changes.is_empty() && connected)
        .then(|| press(model, TaskModel::open_change))
        .flatten();
    let attach = on
        .attach
        .clone()
        .filter(|_| task.actions.contains(&TaskAction::Abandon) && task.review.is_none());
    let pull_request: Option<PartForm> =
        (task.worktree.is_some() && (open.is_some() || attach.is_some())).then(|| {
            let branch = task.branch.clone();
            Rc::new(move |done: Act| {
                PullRequestForm {
                    branch: branch.clone(),
                    open: open.clone(),
                    attach: attach.clone(),
                    done,
                }
                .into_any_element()
            }) as PartForm
        });
    // A chat has no worktree: its lead makes it a change; a task with one has its own already.
    let worktree: Option<PartForm> = task.worktree.is_none().then(|| {
        let ask = on.ask_lead.clone();
        Rc::new(move |done: Act| {
            let ask = ask.clone();
            el(&STYLES, "form")
                .child(note(t.make_change))
                .element(go(
                    "part-form-go",
                    t.ask,
                    Rc::new(move |window: &mut Window, cx: &mut App| {
                        ask(t.make_change_ask, window, cx);
                        done(window, cx);
                    }),
                ))
                .into_any_element()
        }) as PartForm
    });
    let access: PartForm = Rc::new(move |_| note(t.access_note).into_any_element());
    vec![
        kind(
            "pr",
            IconName::Pr,
            t.add.pr.name,
            t.add.pr.about,
            pull_request,
        ),
        kind(
            "worktree",
            IconName::Folder,
            t.add.worktree.name,
            t.add.worktree.about,
            worktree,
        ),
        kind(
            "review",
            IconName::Answer,
            t.add.review.name,
            t.add.review.about,
            asks(t.review_field, |pr| words().app.task.parts.review_ask(pr)),
        ),
        kind(
            "issue",
            IconName::List,
            t.add.issue.name,
            t.add.issue.about,
            asks(t.issue_field, |issue| {
                words().app.task.parts.issue_ask(issue)
            }),
        ),
        kind(
            "browser",
            IconName::Globe,
            t.add.browser.name,
            t.add.browser.about,
            asks(t.page_field, |url| words().app.task.parts.page_ask(url)),
        ),
        kind(
            "access",
            IconName::Lock,
            t.add.access.name,
            t.add.access.about,
            Some(access),
        ),
    ]
}

/// Copies its worker's files here, where it runs on one and the app can: said as copying while it does.
fn copy_action(worker: Option<&str>, copy: &Option<(bool, Act)>) -> Option<PartAction> {
    let t = &words().app.task.parts;
    let (copying, copy) = copy.as_ref().filter(|_| worker.is_some())?;
    let label = match copying {
        true => t.copying_worker.to_owned(),
        false => t.copy_worker(device().this),
    };
    Some(PartAction {
        icon: Some(IconName::Download),
        disabled: *copying,
        ..quiet(label, Some(copy.clone()))
    })
}

/// Its parts, in the bar just before the faces.
pub fn task_parts(
    head: &ThreadSnapshot,
    items: &[ThreadItem],
    model: &Rc<TaskModel>,
    on: PartsActions,
) -> TaskParts {
    let kinds = kinds_of(head, model, &on);
    TaskParts::new("task-parts", parts_of(head, items, model, on), kinds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_a_copy_of_a_worker_s_files_alone_and_shows_while_it_is_being_copied() {
        let copy =
            |copying: bool| Some((copying, Rc::new(|_: &mut Window, _: &mut App| {}) as Act));
        let said = |worker, copy: &Option<(bool, Act)>| {
            copy_action(worker, copy).map(|action| (action.label.to_string(), action.disabled))
        };
        let offered = format!("Copy to {}…", device().this);
        assert_eq!(said(Some("wrk_1"), &copy(false)), Some((offered, false)));
        let copying = Some(("Copying…".to_owned(), true));
        assert_eq!(said(Some("wrk_1"), &copy(true)), copying);
        // Its folder is here already; or the app copies none.
        assert_eq!(said(None, &copy(false)), None);
        assert_eq!(said(Some("wrk_1"), &None), None);
    }

    struct Around {
        told: Told,
    }

    impl gpui_kit::Render for Around {
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut gpui_kit::Context<Around>,
        ) -> impl IntoElement {
            let form = one_field("Which?", "Ask", self.told.clone(), Rc::new(|_, _| {}));
            div().child(form)
        }
    }

    /// Its task moves as the lead works, and the form is drawn again with it.
    #[gpui_kit::test]
    fn a_short_form_asks_with_what_was_typed_though_it_was_drawn_again_since(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::{AppContext as _, Modifiers, point, px};

        cx.update(|cx| {
            crate::styles::register();
            gpui_kit::base::init(cx);
            althar_kit::Theme::set(althar_kit::Appearance::Light, cx);
        });
        let asked = Rc::new(std::cell::RefCell::new(Vec::new()));
        let hears = asked.clone();
        let told: Told = Rc::new(move |said: &str, _: &mut Window, _: &mut App| {
            hears.borrow_mut().push(said.to_owned());
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|_| Around { told });
            gpui_kit::base::Root::new(view, window, cx)
        });
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        };
        draw(cx);
        cx.simulate_click(point(px(20.), px(12.)), Modifiers::none());
        cx.simulate_input("#12");
        draw(cx);
        draw(cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(*asked.borrow(), ["#12"]);
    }
}
