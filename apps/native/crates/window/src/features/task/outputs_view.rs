//! What a task made, drawn (the renderer's `features/task/Outputs.tsx`, `outputs/ShipControl.tsx` and `Failure.tsx`): its
//! pull requests as one card, or as one track where it has several, its branch, what was merged here, and what it used. What
//! the task's state allows is pressed from here, each once; what stands in its way is said on its own card.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::rc::Rc;

use althar_contract::{
    ChangeSummary, ChangeSummaryState, ChangedFile, ShipFar, ShipRoute, ShipStop, ShipUnderWay,
    TaskKind, TaskPhase, ThreadItem, ThreadSnapshot, ThreadSnapshotTask,
};
use althar_kit::css::{El, el};
use althar_kit::foundations::code_host::CodeHost;
use althar_kit::foundations::keys::mod_key;
use althar_kit::foundations::vocabulary::{
    ChangeState, CheckState as KitCheck, ShipFar as KitFar, ShipStop as KitStop,
};
use althar_kit::foundations::{BrandMark, IconName};
use althar_kit::primitives::{
    Align, Button, ButtonSize, ButtonVariant, ChangeCheck as KitChangeCheck,
    ChangedFile as KitFile, LinkButton, Menu, MenuItem, MergeButton, MergeStanding as KitStanding,
    SplitButton,
};
use althar_kit_outputs::{
    ChangeReview, ChangeSet, ChangeSetProps, ChangeTrack, ChangeTrackProps, ChecksWait,
    ChecksWaitCheck, ChecksWaitProps, ChecksWent, MadeShot, MergeNeed, MergeNeedState,
    NewPullRequest, PostScreenshots, PostScreenshotsProps, PostShot, PullRequest, Remote,
    ShipAbout, ShipButton, ShipButtonProps, ShipRoute as KitRoute, Story, TrackStanding, TrackStop,
    UnderWay, UsageCard, WhatItMade, WhatItMadeProps,
};
use althar_words::args::{
    AppTaskOutputsEarlierChange, AppTaskScreenshotsDestinationChange, Merged, Named,
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Window, div,
};

use super::failure_view::Failure;
use super::model::{GitSaid, TaskModel, doing};
use super::outcome::{Outcome, outcome_of};
use super::outputs::{
    Accept, Outputs, called_off, conflicts_of, files_in, host_of_page, label_of, latest_of,
    name_of, parted_of, review_of, route_of, to_ship, waited_checks_of,
};
use super::screen::STYLES;
use crate::data::merges::{MergeStanding, shown_queued};
use crate::shared::cards::put_on_host::{HostChoice, PutOnHost};
use crate::shared::cards::put_on_host_view::put_on_host;
use crate::shared::merges::merge_here::merge_here_label;
use crate::shared::models::model_names::ModelNames;
use crate::shared::models::usage::{set_usage_open, usage_lines, usage_open};
use crate::shared::tasks::standing::{
    MergeNow, check_failures_of, offers_merge_when_green, person_pushes,
};
use crate::shared::tasks::{CheckState, check_of};
use crate::shared::thread::kit;
use crate::shared::thread::view::id_of;
use crate::shared::words::{product_brand, product_name};
use crate::state::Saved;
use crate::views::brands::service_mark;

/// Opens what it changed, on a file or the first.
pub type OnFile = Rc<dyn Fn(Option<&str>, &mut Window, &mut App)>;
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// Says words to the task's lead, as its composer does.
pub type Tell = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Putting a repository only on this computer on a host, from its card.
pub struct PutOn {
    pub hosts: Vec<HostChoice>,
    pub putting: Option<Rc<PutOnHost>>,
    /// Puts it on a host, by its id: connected first where it isn't.
    pub on_put: OnPut,
}

pub type OnPut = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What its outputs are drawn from.
pub struct Shown<'a> {
    pub head: &'a ThreadSnapshot,
    pub items: &'a [ThreadItem],
    pub model: &'a Rc<TaskModel>,
    pub names: &'a ModelNames,
    pub saved: &'a Saved,
    /// Where a merge here lands: this computer, or the workspace the window is on.
    pub place: &'a str,
    /// Opens what it changed over the window. Without it, its files aren't pressed.
    pub on_file: Option<OnFile>,
    /// Tells the lead something, in the person's words.
    pub tell: Tell,
    /// Connects its code host.
    pub on_connect: Act,
    /// The hosts its one repository, only on this computer, can be put on, and the form that puts it on the one chosen.
    pub put_on: Option<PutOn>,
    /// How wide the page is: narrow, what it changed comes first, and what it made under it (`.side`'s `order`).
    pub width: f32,
}

/// The widest a page can be and still be in one column (Task.module.css's `@container (max-width: 960px)`).
const ONE_COLUMN: f32 = 960.;

/// A Ship's route as the kit draws it.
fn kit_route(route: &ShipRoute) -> KitRoute {
    KitRoute {
        review: route.review,
        far: match route.far {
            ShipFar::Push => KitFar::Push,
            ShipFar::Ready => KitFar::Ready,
            ShipFar::Merge => KitFar::Merge,
        },
    }
}

/// The route the kit's button gave, as the wire has it.
fn wire_route(route: KitRoute) -> ShipRoute {
    ShipRoute {
        review: route.review,
        far: match route.far {
            KitFar::Push => ShipFar::Push,
            KitFar::Ready => ShipFar::Ready,
            KitFar::Merge => ShipFar::Merge,
        },
        extra: Default::default(),
    }
}

fn kit_stop(stop: ShipStop) -> KitStop {
    match stop {
        ShipStop::Review => KitStop::Review,
        ShipStop::Push => KitStop::Push,
        ShipStop::Ready => KitStop::Ready,
        ShipStop::Merge => KitStop::Merge,
    }
}

fn kit_files(files: Vec<&ChangedFile>, folder: Option<&str>) -> Vec<KitFile> {
    files
        .into_iter()
        .map(|file| {
            let path = folder
                .and_then(|folder| file.path.strip_prefix(folder)?.strip_prefix('/'))
                .unwrap_or(&file.path);
            KitFile {
                path: path.to_owned().into(),
                add: file.add.get() as u32,
                del: file.del.get() as u32,
            }
        })
        .collect()
}

fn kit_checks(change: &ChangeSummary) -> Option<Vec<KitChangeCheck>> {
    let checks = change.checks.as_ref()?;
    Some(
        checks
            .list
            .iter()
            .enumerate()
            .map(|(at, check)| {
                let check = check_of(check, at);
                KitChangeCheck {
                    id: check.id.into(),
                    name: check.name.into(),
                    state: match check.state {
                        CheckState::Queued => KitCheck::Queued,
                        CheckState::Running => KitCheck::Running,
                        CheckState::Passed => KitCheck::Passed,
                        CheckState::Failed => KitCheck::Failed,
                        CheckState::Skipped => KitCheck::Skipped,
                    },
                    detail: check.detail.map(Into::into),
                    by: None,
                    added: false,
                }
            })
            .collect(),
    )
}

fn kit_went(change: &ChangeSummary) -> Option<ChecksWent> {
    change.checks_went.as_ref().map(|went| ChecksWent {
        pushes: went.pushes.get() as u32,
        fixes: went.fixes.get() as u32,
    })
}

fn kit_host(change: &ChangeSummary) -> CodeHost {
    CodeHost {
        name: product_name(change.product).into(),
        brand: kit::brand(&format!("{:?}", product_brand(change.product))),
    }
}

/// PR #142: a pull request in its host's words.
fn named(change: &ChangeSummary) -> String {
    format!("{} {}{}", change.short, change.prefix, change.number.get())
}

fn named_words(change: &ChangeSummary) -> Named<'_> {
    Named {
        short: &change.short,
        prefix: &change.prefix,
        number: change.number.get(),
    }
}

/// The pull request's own needs, with `pushed` crossed: its branch has parted from it.
fn parted_needs(needs: &[MergeNeed]) -> Vec<MergeNeed> {
    let crossed = MergeNeed {
        kind: "pushed".into(),
        state: MergeNeedState::Unmet,
        have: Some(0.),
        need: None,
        who: None,
        said: None,
        required: None,
        apart: None,
    };
    if needs.iter().any(|need| need.kind == "pushed") {
        needs
            .iter()
            .map(|need| {
                if need.kind == "pushed" {
                    crossed.clone()
                } else {
                    need.clone()
                }
            })
            .collect()
    } else {
        std::iter::once(crossed)
            .chain(needs.iter().cloned())
            .collect()
    }
}

/// A line under its cards.
fn quiet(words: impl Into<SharedString>) -> El {
    el(&STYLES, "quiet").tag("p").text(words)
}

/// What the presses of one frame read: what the task's state allows, and what is under way.
struct Face<'a> {
    shown: &'a Shown<'a>,
    task: &'a ThreadSnapshotTask,
    outputs: &'a Outputs,
    /// The action on its way, where one is: the others wait, but aren't working.
    doing: Option<Cow<'static, str>>,
    error: Option<String>,
    /// What git said of the error, where it did.
    git_said: Option<GitSaid>,
    review: Option<ChangeReview>,
    ship: Option<ShipUnderWay>,
    /// Its pull requests, or those still to merge here, are several.
    several: bool,
    /// Finished: waiting in Needs you, or kept for later.
    ready: bool,
    waits_for_ship: bool,
    open: Vec<&'a ChangeSummary>,
    pushes: Vec<&'a ChangeSummary>,
    parted: Vec<&'a str>,
}

/// The kinds of press its cards show as working.
const SHOWN: [&str; 10] = [
    doing::SHIP,
    doing::ACCEPT,
    "push",
    "mark-ready",
    doing::MARK_ALL_READY,
    doing::OPEN_CHANGE,
    doing::MERGE_HERE,
    doing::PUSH_HERE,
    doing::PUSH_BRANCH,
    "bring-in",
];

/// The press its cards show as working, of those under way.
fn shown_of(busy: &BTreeSet<Cow<'static, str>>) -> Option<Cow<'static, str>> {
    let kind = |which: &str| {
        which
            .split_once(':')
            .map_or(which.to_owned(), |(kind, _)| kind.to_owned())
    };
    SHOWN
        .iter()
        .find_map(|shown| busy.iter().find(|which| kind(which) == *shown))
        .cloned()
}

impl<'a> Face<'a> {
    fn model(&self) -> Rc<TaskModel> {
        self.shown.model.clone()
    }

    /// This press is the one under way.
    fn at(&self, which: &str) -> bool {
        self.doing.as_deref() == Some(which)
    }

    /// What went wrong, in the card it went wrong in.
    fn failure(&self) -> Option<Failure> {
        let error = self.error.clone()?;
        Some(Failure::new("failure", error, self.git_said.clone()))
    }

    /// Another press is under way, which this one waits for.
    fn waits(&self, which: &str) -> bool {
        self.doing.as_deref().is_some_and(|doing| doing != which)
    }

    /// A press on its outputs: only the one pressed shows as working; while it does, the others wait.
    fn button(
        &self,
        id: impl Into<ElementId>,
        which: &str,
        label: impl Into<SharedString>,
        variant: ButtonVariant,
        act: impl Fn(&TaskModel) + 'static,
    ) -> Button {
        let model = self.model();
        Button::new(id, label)
            .variant(variant)
            .busy(self.at(which))
            .disabled(self.waits(which))
            .on_click(move |_, _, _| act(&model))
    }

    fn waits_green(&self, change: &ChangeSummary) -> bool {
        self.outputs
            .waits_green(self.task, self.ship.as_ref(), change)
    }

    fn standing(&self, change: &ChangeSummary) -> Option<MergeStanding> {
        self.outputs.standing(self.task, &change.url)
    }

    /// Its Ship goes as far as merged: it merges them itself, so Merge when checks pass isn't offered beside it.
    fn ship_merges(&self) -> bool {
        self.ship
            .as_ref()
            .is_some_and(|ship| ship.route.far == ShipFar::Merge)
    }

    fn offers_green(&self, change: &ChangeSummary) -> bool {
        let merging = self.standing(change).map(|standing| match standing {
            MergeStanding::Merging => "merging",
            MergeStanding::Queued => "queued",
            MergeStanding::Merged => "merged",
        });
        !self.ship_merges()
            && offers_merge_when_green(
                change,
                MergeNow {
                    merging,
                    awaits: self.outputs.awaits(self.task, &change.url),
                    held: self.task.held.is_some(),
                    waits_on_ship: !self.pushes.is_empty(),
                },
            )
    }

    /// Merges pull requests in order, each at the head shown, so one that moved on since isn't merged unseen.
    fn accepts(&self, changes: &[&ChangeSummary], bypass: bool) -> Act {
        let accept: Vec<Accept> = changes
            .iter()
            .filter(|one| one.state == ChangeSummaryState::Open)
            .map(|one| Accept {
                head: one.head.clone().unwrap_or_default(),
                url: one.url.clone(),
                bypass_queue: bypass,
            })
            .collect();
        let outputs = self.outputs.clone();
        Rc::new(move |_, _| outputs.accept(accept.clone()))
    }

    /// Where Merge when checks pass stands, with Don't merge beside it.
    fn checks_wait(&self, change: Option<&ChangeSummary>) -> AnyElement {
        let waited = change.map(waited_checks_of).unwrap_or_default();
        let leave = self.leaves(change);
        ChecksWait::new(
            "checks-wait",
            ChecksWaitProps {
                checks: waited
                    .checks
                    .into_iter()
                    .map(|(name, state)| ChecksWaitCheck {
                        name: name.into(),
                        state: state.into(),
                    })
                    .collect(),
                have: waited.have,
                need: waited.need,
                passed: waited.passed,
            },
        )
        .on_leave(move |window, cx| leave(window, cx))
        .into_any_element()
    }

    fn leaves(&self, change: Option<&ChangeSummary>) -> Act {
        let (outputs, task, ship) = (
            self.outputs.clone(),
            Rc::new(self.task.clone()),
            self.ship.clone(),
        );
        let url = change.map(|change| change.url.clone());
        Rc::new(move |_, _| outputs.leave_green(&task, ship.as_ref(), url.as_deref()))
    }

    fn green_button(&self, change: &ChangeSummary, label: Option<String>) -> AnyElement {
        let (outputs, task, change) = (self.outputs.clone(), self.task.id.clone(), change.clone());
        let mut button = MergeButton::new("merge-when-green")
            .when_green(true)
            .on_merge(move |_, _| outputs.merge_when_green(&task, &change));
        if let Some(label) = label {
            button = button.label(label);
        }
        button.into_any_element()
    }

    /// Don't merge, for one its host's queue already has.
    fn leave_button(&self, change: &ChangeSummary) -> AnyElement {
        let leave = self.leaves(Some(change));
        Button::new("leave-queue", words().kit.primitives.merge_button.leave)
            .variant(ButtonVariant::Quiet)
            .on_click(move |_, window, cx| leave(window, cx))
            .into_any_element()
    }

    /// Ship: its route on the button; under way, the same button greyed at the stop it is at, from the press on.
    fn ship_control(&self, disabled: bool, waiting: bool) -> AnyElement {
        let t = &words().app.task.ship_control;
        let task = self.task;
        let own = route_of(task);
        let first = task
            .changes
            .iter()
            .find(|one| one.state == ChangeSummaryState::Open);
        let commits = task
            .held
            .as_ref()
            .map_or_else(|| to_ship(task), |held| held.commits.get());
        let approval = own.bent.is_some();
        let about = ShipAbout {
            commits: t.commits(commits).into(),
            to: first.map_or_else(|| t.new_pull_request.into(), |one| named(one).into()),
            reviewer: task
                .steps
                .iter()
                .find(|step| step.key == althar_contract::PlanStepKey::Review)
                .map(|step| {
                    self.shown
                        .names
                        .model(Some(&step.agent_id), step.model.as_deref(), None)
                        .name
                        .into()
                }),
            theirs: approval,
        };
        let ready_already = first.is_some_and(|one| !one.draft);
        let model = self.model();
        if let Some(under) = &self.ship {
            let label = match under.at {
                ShipStop::Review if task.step.as_deref() == Some("settle") => t.settling.into(),
                ShipStop::Review => t.reviewing.into(),
                ShipStop::Push => t.pushing(&about.commits).into(),
                ShipStop::Ready => t.marking_ready.into(),
                _ => t.merging.into(),
            };
            let outputs = self.outputs.clone();
            let mut button = ShipButton::new(
                "ship",
                ShipButtonProps {
                    route: kit_route(&under.route),
                    about,
                    reviewable: own.reviewable,
                    ready_already,
                    default_route: None,
                    note: None,
                    under_way: Some(UnderWay {
                        label,
                        at: kit_stop(under.at),
                    }),
                    waiting: waiting && under.at == ShipStop::Merge,
                    disabled: false,
                },
            )
            .on_route(move |route, _, _| outputs.route_ship(&wire_route(route)));
            if task.skip_review == Some(true) {
                button = button.on_skip_review(move |_, _| model.skip_review());
            }
            return button.into_any_element();
        }
        let choice = self.outputs.ship_choice();
        let route = choice.clone().unwrap_or_else(|| own.route.clone());
        let outputs = self.outputs.clone();
        let mine = self.outputs.default_route();
        let fallback = mine.clone().flatten().unwrap_or_else(|| own.route.clone());
        let mut button = ShipButton::new(
            "ship",
            ShipButtonProps {
                route: kit_route(&route),
                about,
                reviewable: own.reviewable,
                ready_already,
                default_route: Some(kit_route(&fallback)),
                note: (approval && choice.is_none()).then(|| t.bent.into()),
                under_way: None,
                waiting: false,
                disabled,
            },
        )
        .on_route(move |route, _, _| outputs.choose_route(Some(wire_route(route))))
        .on_ship(move |_, _| model.ship());
        if choice.is_some() && mine.is_some() {
            let outputs = self.outputs.clone();
            button = button.on_make_default(move |_, _| outputs.make_default_route(route.clone()));
        }
        button.into_any_element()
    }

    /// The press that ships what waits on its branch, or connects its host first; none where nothing does.
    fn ship_action(&self) -> Option<AnyElement> {
        if called_off(self.ship.as_ref()) {
            return None;
        }
        if self.ship.is_some() {
            let waiting = self.open.iter().any(|one| {
                one.state == ChangeSummaryState::Open
                    && one.queued != Some(true)
                    && self.waits_green(one)
            }) || Outputs::ship_waits_unnamed(self.task, self.ship.as_ref());
            return Some(self.ship_control(false, waiting));
        }
        let head = self.shown.head;
        let running = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        let commits = to_ship(self.task);
        if !self.waits_for_ship
            || !(self.ready || self.task.phase == Some(TaskPhase::Stopped))
            || running
            || (commits > 0. && head.host.is_none())
        {
            return None;
        }
        match &head.host {
            Some(host) if commits > 0. && !host.connected => Some(self.connect_button(&host.name)),
            _ => Some(self.ship_control(self.waits(doing::SHIP), false)),
        }
    }

    fn connect_button(&self, host: &str) -> AnyElement {
        let connect = self.shown.on_connect.clone();
        Button::new("connect", words().app.task.outputs.connect(host))
            .variant(ButtonVariant::Signal)
            .on_click(move |_, window, cx| connect(window, cx))
            .into_any_element()
    }

    fn open_change_button(&self, label: &'static str) -> AnyElement {
        self.button(
            "open-change",
            doing::OPEN_CHANGE,
            label,
            ButtonVariant::Signal,
            TaskModel::open_change,
        )
        .into_any_element()
    }

    /// Only those Althar held, where the project's rules push the lead's commits on their own (ADR-072); held for Ship,
    /// none.
    fn push_buttons(&self, label: impl Fn(&ChangeSummary) -> String) -> Vec<AnyElement> {
        self.pushes
            .iter()
            .filter(|one| !self.waits_for_ship && person_pushes(one))
            .map(|one| {
                let (head, url) = (one.local_head.clone().unwrap_or_default(), one.url.clone());
                self.button(
                    id_of("push", &one.url),
                    &doing::push(&one.url),
                    label(one),
                    ButtonVariant::Signal,
                    move |model| model.push(&head, &url),
                )
                .into_any_element()
            })
            .collect()
    }

    /// Parted, its one line says so, with the one press that puts it right: the lead merging what each has.
    fn ask_lead(&self, change: &ChangeSummary) -> Option<AnyElement> {
        if !self.parted.contains(&change.url.as_str()) {
            return None;
        }
        let t = &words().app.task.outputs;
        let asking = self.at(&doing::bring_in(&change.url));
        let (outputs, url, tell) = (
            self.outputs.clone(),
            change.url.clone(),
            self.shown.tell.clone(),
        );
        Some(
            LinkButton::new(
                id_of("ask-lead", &change.url),
                if asking { t.asking_lead } else { t.ask_lead },
            )
            .busy(asking)
            .disabled(self.doing.is_some())
            .on_click(move |_, window, cx| {
                let (note, tell) = (outputs.bring_in(&url), tell.clone());
                window
                    .spawn(cx, async move |cx| {
                        if let Some(note) = note.await {
                            let _ = cx.update(|window, cx| tell(note, window, cx));
                        }
                    })
                    .detach();
            })
            .into_any_element(),
        )
    }

    fn mark_ready(&self, id: &str, label: String, urls: Vec<String>) -> Button {
        let which = match urls.as_slice() {
            [url] => doing::mark_ready(url),
            _ => doing::MARK_ALL_READY.to_owned(),
        };
        self.button(
            id_of("mark-ready", id),
            &which,
            label,
            ButtonVariant::Default,
            move |model| model.mark_ready(&urls),
        )
    }

    /// A card with what every one of them has: its review, its presses, and what opens its files.
    fn dressed(&self, card: ChangeSet, actions: Vec<AnyElement>) -> ChangeSet {
        let mut card = card.actions(actions);
        if let Some(on) = self.shown.on_file.clone() {
            let all = on.clone();
            card = card
                .on_review_diff(move |window, cx| all(None, window, cx))
                .on_open_file(move |path, window, cx| on(Some(path), window, cx));
        }
        card
    }

    /// Its one pull request, as its card.
    fn change(&self) -> Option<AnyElement> {
        let t = &words().app.task.outputs;
        let first = *self.open.first()?;
        let open = |one: &&&ChangeSummary| one.state == ChangeSummaryState::Open;
        let state = if self
            .open
            .iter()
            .all(|one| one.state == ChangeSummaryState::Merged)
        {
            ChangeState::Merged
        } else if self.open.iter().filter(open).any(|one| one.draft) {
            ChangeState::Draft
        } else if shown_queued(&self.task.changes)
            || (self.open.len() == 1 && self.standing(first) == Some(MergeStanding::Queued))
        {
            // In its queue as read, or as pressed: going into it, it is there once Merge has answered the press.
            ChangeState::Queued
        } else {
            ChangeState::Ready
        };
        // What the lead committed since goes up first: accepting merges what the pull request has.
        let accepting = (self.ready || self.task.mergeable.is_some())
            && state == ChangeState::Ready
            && self.pushes.is_empty()
            && self.task.held.is_none();
        if self.open.len() > 1 {
            return Some(self.track(accepting, state == ChangeState::Ready));
        }
        let standing = self.standing(first);
        let waits_green = self.waits_green(first);
        let offers_green = !waits_green && state == ChangeState::Ready && self.offers_green(first);
        let sent_back = self.outputs.sent_back(self.task, self.ship.as_ref(), first);
        let ship = self.ship_action();
        // Ship offered while a merge is under way on its pull request: said before it meets it.
        let ship_note =
            (ship.is_some() && self.ship.is_none() && first.state == ChangeSummaryState::Open)
                .then(|| {
                    let t = &words().app.task.ship_control;
                    if first.queued == Some(true) {
                        Some(t.queued(&named(first)))
                    } else {
                        waits_green.then(|| t.merge_waits(&named(first)))
                    }
                })
                .flatten();
        let mut actions: Vec<AnyElement> = ship.into_iter().collect();
        actions.extend(self.push_buttons(|one| {
            if self.several {
                t.push_to(one.unpushed.get(), name_of(&one.repository))
            } else {
                t.push(one.unpushed.get())
            }
        }));
        if waits_green {
            actions.push(if first.queued == Some(true) {
                self.leave_button(first)
            } else {
                self.checks_wait(Some(first))
            });
        } else if offers_green {
            actions.push(self.green_button(first, None));
        } else if accepting {
            let count = self.open.iter().filter(open).count();
            let mut button = MergeButton::new("accept").variant(ButtonVariant::Signal);
            if standing == Some(MergeStanding::Merging) {
                button = button.standing(Some(KitStanding::Merging));
            } else {
                let accept = self.accepts(&self.open, false);
                button = button
                    .words(t.accept(count as f64))
                    .busy(self.at(doing::ACCEPT))
                    .disabled(self.waits(doing::ACCEPT))
                    .on_merge(move |window, cx| accept(window, cx));
                if first.can_bypass_queue == Some(true) {
                    let bypass = self.accepts(&[first], true);
                    button = button.on_bypass_queue(move |window, cx| bypass(window, cx));
                }
            }
            actions.push(button.into_any_element());
        }
        if self.offers_bypass(first) {
            if standing == Some(MergeStanding::Merging) {
                // Its bypass under way, wherever pressed: Merging in its place, not the bypass again.
                if !accepting {
                    actions.push(self.merging_button("queued"));
                }
            } else {
                actions.push(self.bypass_button(first, None));
            }
        }
        // Ship marks them ready where its route goes that far: under way, not Mark ready beside it.
        if self.ship.is_none() {
            for one in self.open.iter().filter(open).filter(|one| one.draft) {
                let label = if self.several {
                    t.mark_ready_in(name_of(&one.repository))
                } else {
                    t.mark_ready.to_owned()
                };
                actions.push(
                    self.mark_ready(&one.url, label, vec![one.url.clone()])
                        .into_any_element(),
                );
            }
        }
        actions.extend(self.open_new());
        let needs: Vec<MergeNeed> = first.needs.iter().flatten().filter_map(kit::same).collect();
        let ask = self
            .ask_lead(first)
            .filter(|_| first.state == ChangeSummaryState::Open);
        let needs = if first.state != ChangeSummaryState::Open {
            None
        } else if ask.is_some() {
            Some(parted_needs(&needs))
        } else {
            (!needs.is_empty()).then_some(needs)
        };
        let props = ChangeSetProps {
            label: Some(self.task.title.clone().into()),
            state,
            host: Some(kit_host(first)),
            prs: self
                .open
                .iter()
                .map(|one| PullRequest {
                    repo: one.repository.clone().into(),
                    number: Some(one.number.get() as u32),
                    new_pull_request: None,
                    url: Some(one.url.clone().into()),
                    files: kit_files(
                        files_in(
                            &self.task.files,
                            one.slug.as_deref().unwrap_or(name_of(&one.repository)),
                            self.several,
                        ),
                        None,
                    ),
                })
                .collect(),
            branch: None,
            remote: None,
            uncommitted: 0,
            checks: kit_checks(first),
            went: kit_went(first),
            needs,
            target: first
                .target
                .clone()
                .filter(|_| first.state == ChangeSummaryState::Open)
                .map(Into::into),
            review: self.review.clone(),
            diff_key: Some(mod_key("D").into()),
            folders: 6,
        };
        let mut card = ChangeSet::new("change", props).numbered(
            first.short.clone(),
            first.prefix.clone(),
            |name, host| words().app.task.outputs.open_on_host(name, host),
        );
        if let Some(note) = ship_note {
            card = card.note(SharedString::from(note));
        }
        if let Some(ask) = ask {
            card = card.need_action("pushed", ask);
        }
        if let Some(failure) = self.failure() {
            card = card.error(failure);
        } else if let Some(back) = sent_back {
            card = card.error(SharedString::from(back));
        }
        Some(self.dressed(card, actions).into_any_element())
    }

    fn offers_bypass(&self, change: &ChangeSummary) -> bool {
        change.queued == Some(true)
            && change.can_bypass_queue == Some(true)
            && change.unpushed.get() == 0.
            && self.task.held.is_none()
    }

    fn merging_button(&self, id: &'static str) -> AnyElement {
        MergeButton::new(id)
            .variant(ButtonVariant::Signal)
            .standing(Some(KitStanding::Merging))
            .into_any_element()
    }

    fn bypass_button(&self, change: &ChangeSummary, words: Option<String>) -> AnyElement {
        let bypass = self.accepts(&[change], true);
        let mut button = MergeButton::new("queued")
            .queued(true)
            .busy(self.at(doing::ACCEPT))
            .disabled(self.waits(doing::ACCEPT))
            .on_bypass_queue(move |window, cx| bypass(window, cx));
        if let Some(words) = words {
            button = button.words(words);
        }
        button.into_any_element()
    }

    /// Commits after its last pull request, in none yet: a new one opens for them, as the person says.
    fn shipping(&self) -> Option<f64> {
        let commits = self.task.unshipped.as_ref()?.commits as f64;
        let connected = self
            .shown
            .head
            .host
            .as_ref()
            .is_some_and(|host| host.connected);
        (self.ready && commits > 0. && connected).then_some(commits)
    }

    fn open_new(&self) -> Option<AnyElement> {
        (!self.waits_for_ship && self.shipping().is_some())
            .then(|| self.open_change_button(words().app.task.outputs.open_new_change))
    }

    /// Several repositories, a pull request in each: one track, in the order they merge. Each says where it stands and how
    /// its checks do; what can be done is one press for all of them, each one's own a menu away.
    fn track(&self, accepting: bool, standing: bool) -> AnyElement {
        let t = &words().app.task.outputs;
        let left: Vec<&ChangeSummary> = self
            .open
            .iter()
            .copied()
            .filter(|one| one.state == ChangeSummaryState::Open)
            .collect();
        let merging = self.outputs.merging(&self.task.changes);
        let at = merging
            .as_ref()
            .and_then(|url| self.open.iter().position(|one| one.url == *url));
        let refused_at = self
            .error
            .as_ref()
            .and_then(|_| self.outputs.merge_refused());
        let back_of = |one: &ChangeSummary| {
            (one.state == ChangeSummaryState::Open)
                .then(|| self.outputs.sent_back(self.task, self.ship.as_ref(), one))
                .flatten()
        };
        // Several asked for as one merge go one after another: each waits for the one before, unless something of its own
        // stands in its way, which its line says.
        let waits_after = |one: &ChangeSummary, i: usize| {
            let errand = one
                .when_green
                .as_ref()
                .and_then(|green| green.errand.as_ref());
            self.waits_green(one)
                && errand.is_some()
                && self.open[..i].iter().any(|before| {
                    before
                        .when_green
                        .as_ref()
                        .and_then(|green| green.errand.as_ref())
                        == errand
                        && self.waits_green(before)
                })
                && one.queued != Some(true)
                && !one.draft
                && one.conflicts != Some(true)
                && !self.parted.contains(&one.url.as_str())
                && check_failures_of(one).failed == 0.
        };
        let standing_of = |one: &ChangeSummary, i: usize| {
            let now = self.standing(one);
            if one.state == ChangeSummaryState::Merged {
                TrackStanding::Merged
            } else if refused_at.as_ref() == Some(&one.url) || back_of(one).is_some() {
                TrackStanding::Refused
            } else if now == Some(MergeStanding::Queued) {
                TrackStanding::Queued
            } else if merging.as_ref() == Some(&one.url) || now == Some(MergeStanding::Merging) {
                TrackStanding::Merging
            } else if (at.is_some_and(|at| i > at) && self.at(doing::ACCEPT))
                || self.outputs.awaits(self.task, &one.url)
                || waits_after(one, i)
            {
                TrackStanding::Waiting
            } else if one.queued == Some(true) {
                TrackStanding::Queued
            } else if one.draft {
                TrackStanding::Draft
            } else {
                TrackStanding::Open
            }
        };
        let stops: Vec<TrackStop> = self
            .open
            .iter()
            .enumerate()
            .map(|(i, one)| {
                // Its files are under its repository's folder here, which needn't be named as the host names it.
                let folder = one.slug.as_deref().unwrap_or(label_of(one));
                let refused = if refused_at.as_ref() == Some(&one.url) {
                    self.error.clone()
                } else {
                    // The track says Not merged itself.
                    back_of(one).map(|why| {
                        why.strip_prefix("Not merged: ")
                            .map(str::to_owned)
                            .unwrap_or(why)
                    })
                };
                TrackStop {
                    name: label_of(one).to_owned().into(),
                    number: format!("{}{}", one.prefix, one.number.get()).into(),
                    url: Some(one.url.clone().into()),
                    host: Some(kit_host(one)),
                    standing: standing_of(one, i),
                    target: one.target.clone().map(Into::into),
                    checks: kit_checks(one),
                    went: kit_went(one),
                    conflicts: one.conflicts == Some(true),
                    refused: refused.map(Into::into),
                    files: kit_files(files_in(&self.task.files, folder, true), Some(folder)),
                    folder: Some(folder.to_owned().into()),
                }
            })
            .collect();
        let next = left.first().copied();
        // The next to merge, its checks still running, is the one Merge when checks pass schedules, so they merge in order.
        let waits = left.iter().copied().find(|one| self.waits_green(one));
        let green = next.and_then(|next| {
            if waits.is_none() && Outputs::ship_waits_unnamed(self.task, self.ship.as_ref()) {
                // Its Ship waits on one of them its workspace doesn't name: the wait is the task's.
                Some(self.checks_wait(None))
            } else if let Some(waits) = waits {
                Some(if waits.queued == Some(true) {
                    self.leave_button(waits)
                } else {
                    self.checks_wait(Some(waits))
                })
            } else if standing && self.offers_green(next) {
                let label = format!(
                    "{}: {}",
                    words().kit.primitives.merge_button.when_green,
                    label_of(next)
                );
                Some(self.green_button(next, Some(label)))
            } else {
                None
            }
        });
        // The next to merge still in its merge queue holds the rest: nothing to press until it has landed.
        let accept = green.or_else(|| {
            let next = next?;
            let now = self.standing(next);
            if accepting && next.queued != Some(true) && now.is_none() {
                let label = if left.len() == self.open.len() {
                    t.accept(left.len() as f64)
                } else {
                    let names: Vec<&str> = left.iter().map(|one| label_of(one)).collect();
                    t.accept_left(&names)
                };
                let all = self.accepts(&left, false);
                let (busy, disabled) = (self.at(doing::ACCEPT), self.waits(doing::ACCEPT));
                let bypass =
                    (next.can_bypass_queue == Some(true)).then(|| self.accepts(&[next], true));
                if left.len() == 1 {
                    let mut button = MergeButton::new("accept")
                        .variant(ButtonVariant::Signal)
                        .words(label)
                        .busy(busy)
                        .disabled(disabled)
                        .on_merge(move |window, cx| all(window, cx));
                    if let Some(bypass) = bypass {
                        button = button.on_bypass_queue(move |window, cx| bypass(window, cx));
                    }
                    return Some(button.into_any_element());
                }
                let only = self.accepts(&[next], false);
                let name = label_of(next).to_owned();
                return Some(
                    SplitButton::new("accept", label, t.each_alone)
                        .variant(ButtonVariant::Signal)
                        .busy(busy)
                        .disabled(disabled)
                        .on_click(move |_, window, cx| all(window, cx))
                        .menu(move |trigger| {
                            let mut menu =
                                Menu::new("accept-each", trigger, t.each_alone).align(Align::End);
                            menu = menu.child(
                                MenuItem::new(t.merge_only(&name))
                                    .on_select(move |_, window, cx| only(window, cx)),
                            );
                            if let Some(bypass) = bypass {
                                menu = menu.child(
                                    MenuItem::new(t.merge_without_queue(&name))
                                        .on_select(move |_, window, cx| bypass(window, cx)),
                                );
                            }
                            menu.into_any_element()
                        })
                        .into_any_element(),
                );
            }
            if now == Some(MergeStanding::Merging) {
                // Pressed, here or anywhere in the window: Merging in its place, never the press again meanwhile.
                return Some(self.merging_button("accept"));
            }
            self.offers_bypass(next)
                .then(|| self.bypass_button(next, Some(t.merge_without_queue(label_of(next)))))
        });
        let drafts: Vec<&ChangeSummary> = left.iter().copied().filter(|one| one.draft).collect();
        let mark_ready = match drafts.as_slice() {
            [] => None,
            [one] => Some(
                self.mark_ready(
                    &one.url,
                    t.mark_ready_in(name_of(&one.repository)),
                    vec![one.url.clone()],
                )
                .into_any_element(),
            ),
            many => {
                let urls: Vec<String> = many.iter().map(|one| one.url.clone()).collect();
                let each: Vec<(String, String)> = many
                    .iter()
                    .map(|one| (t.mark_ready_in(label_of(one)), one.url.clone()))
                    .collect();
                let (model, one) = (self.model(), self.model());
                Some(
                    SplitButton::new(
                        "mark-ready",
                        t.mark_all_ready(many.len() as f64, many.len() == left.len()),
                        t.each_alone,
                    )
                    .busy(self.at(doing::MARK_ALL_READY))
                    .disabled(self.waits(doing::MARK_ALL_READY))
                    .on_click(move |_, _, _| model.mark_ready(&urls))
                    .menu(move |trigger| {
                        let mut menu =
                            Menu::new("ready-each", trigger, t.each_alone).align(Align::End);
                        for (label, url) in each {
                            let model = one.clone();
                            menu = menu.child(MenuItem::new(label).on_select(move |_, _, _| {
                                model.mark_ready(std::slice::from_ref(&url))
                            }));
                        }
                        menu.into_any_element()
                    })
                    .into_any_element(),
                )
            }
        };
        let mut actions: Vec<AnyElement> = self.ship_action().into_iter().collect();
        actions.extend(self.push_buttons(|one| t.push_to(one.unpushed.get(), label_of(one))));
        actions.extend(accept);
        actions.extend(mark_ready.filter(|_| self.ship.is_none()));
        actions.extend(self.open_new());
        let said_there = refused_at
            .as_ref()
            .is_some_and(|url| self.open.iter().any(|one| one.url == *url));
        let mut track = ChangeTrack::new(
            "change-track",
            ChangeTrackProps {
                stops,
                review: self.review.clone(),
                diff_key: Some(mod_key("D").into()),
                folders: 6,
            },
        )
        .label(self.task.title.clone())
        .actions(actions);
        for (at, one) in self.open.iter().enumerate() {
            if one.state == ChangeSummaryState::Open
                && let Some(ask) = self.ask_lead(one)
            {
                track = track.parted(at, ask);
            }
        }
        if let Some(on) = self.shown.on_file.clone() {
            let all = on.clone();
            track = track
                .on_review_diff(move |window, cx| all(None, window, cx))
                .on_open_file(move |path, window, cx| on(Some(path), window, cx));
        }
        // A merge refused is said on its own repository's stop.
        if let Some(failure) = self.failure().filter(|_| !said_there) {
            track = track.error(failure);
        }
        track.into_any_element()
    }

    /// Merged here: what is merged, and whether its remote has it, which one press pushes.
    fn local(&self) -> AnyElement {
        let t = &words().app.task.outputs;
        let merged = merged_words(self.task);
        let behind = self
            .task
            .merged
            .iter()
            .any(|one| one.ahead.get() > 0. && one.remote.is_some());
        let props = ChangeSetProps {
            label: Some(self.task.title.clone().into()),
            state: ChangeState::Merged,
            host: None,
            prs: self
                .task
                .merged
                .iter()
                .map(|one| on_branch(&one.name, &one.repository, self.task, self.several))
                .collect(),
            branch: None,
            remote: None,
            uncommitted: 0,
            checks: None,
            went: None,
            needs: None,
            target: None,
            review: self.review.clone(),
            diff_key: Some(mod_key("D").into()),
            folders: 6,
        };
        let mut card = ChangeSet::new("merged-here", props)
            .note(SharedString::from(t.merged(&merged, self.shown.place)));
        if let Some(failure) = self.failure() {
            let outputs = self.outputs.clone();
            card = card.error(failure.on_retry(move || outputs.push_here()));
        }
        let mut actions = Vec::new();
        if behind {
            let outputs = self.outputs.clone();
            actions.push(
                self.button(
                    "push-here",
                    doing::PUSH_HERE,
                    t.push_here(&merged, merged.iter().map(|one| one.ahead).sum()),
                    ButtonVariant::Signal,
                    move |_| outputs.push_here(),
                )
                .into_any_element(),
            );
        }
        self.dressed(card, actions).into_any_element()
    }

    /// The hosts its repository can be put on.
    fn put_on_button(&self, put: &PutOn) -> AnyElement {
        let t = &words().app.task.outputs;
        let trigger = Button::new("put-on", t.put_on)
            .trailing_icon(IconName::ChevronD)
            .disabled(self.at(doing::MERGE_HERE));
        let mut menu = Menu::new("put-on-hosts", trigger, t.put_on_label);
        for one in &put.hosts {
            let label = if one.connected {
                t.new_on(one.thing, &one.name)
            } else {
                t.connect_for(&one.name)
            };
            let (on_put, id) = (put.on_put.clone(), one.id.clone());
            menu = menu.child(
                MenuItem::new(label)
                    .lead(BrandMark::new(service_mark(one.brand)).size(14.))
                    .on_select(move |_, window, cx| on_put(&id, window, cx)),
            );
        }
        menu.into_any_element()
    }

    /// Work on its branch: the repositories without a pull request, which merge here once it is ready.
    fn here(&self, closed: bool) -> Option<AnyElement> {
        let t = &words().app.task.outputs;
        let (task, head) = (self.task, self.shown.head);
        let no_change = self.open.is_empty();
        let branch_only = no_change
            && task.merged.is_empty()
            && (!task.files.is_empty() || task.commits.get() > 0.);
        if task.here.is_empty() && !branch_only {
            return None;
        }
        // Its draft pull request opens whenever no agent is at work on it. At work, its run opens it as it ends.
        let running = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        let idle = (self.ready
            || matches!(task.phase, Some(TaskPhase::Stopped | TaskPhase::Waiting)))
            && !running;
        let opening = idle && no_change && task.commits.get() > 0.;
        let host = head.host.as_ref();
        let connected = host.is_some_and(|host| host.connected);
        let opens = opening && connected && !self.waits_for_ship;
        // Else connecting it is what to do, where Althar knows the host: by its name.
        let connects = host.filter(|host| opening && !host.connected);
        let hostless = opening && host.is_none();
        let merges = self.ready && !task.here.is_empty() && to_ship(task) == 0.;
        let ship = self.ship_action().filter(|_| no_change);
        // Its one repository only on this computer: merged here, unless it's put on a host first, which the card offers
        // quietly.
        let only_here = match task.here.as_slice() {
            [one] if hostless && one.remote.is_none() => self.shown.put_on.as_ref(),
            _ => None,
        };
        if let Some(putting) = only_here.and_then(|put| put.putting.as_ref()) {
            return Some(put_on_host("put-on-host", putting).into_any_element());
        }
        // Ship, opening its pull request or connecting its host leads the card: merging here is then the quieter choice.
        let led = ship.is_some() || opens || connects.is_some();
        let mut actions: Vec<AnyElement> = Vec::new();
        actions.extend(
            only_here
                .filter(|put| !put.hosts.is_empty())
                .map(|put| self.put_on_button(put)),
        );
        if let Some(ship) = ship {
            actions.push(ship);
        } else if opens {
            actions.push(self.open_change_button(if closed {
                t.open_new_change
            } else {
                t.open_change
            }));
        } else if let Some(host) = connects {
            actions.push(self.connect_button(&host.name));
        }
        if merges {
            let outputs = self.outputs.clone();
            actions.push(
                self.button(
                    "merge-here",
                    doing::MERGE_HERE,
                    t.merge_here(&merge_here_label(&task.here, !no_change), self.shown.place),
                    if led {
                        ButtonVariant::Default
                    } else {
                        ButtonVariant::Signal
                    },
                    move |_| outputs.merge_here(),
                )
                .into_any_element(),
            );
        }
        let remote = self.remote();
        let note = if let Some(host) = connects {
            Some(if self.waits_for_ship {
                t.connect_ship(&host.name)
            } else {
                t.connect_first(&host.name)
            })
        } else {
            // Where Althar can tell no host for it, the card says so, rather than leave a merge here as all there is.
            (hostless && only_here.is_none()).then(|| {
                t.no_host(
                    task.here
                        .iter()
                        .find_map(|repo| repo.remote.as_ref())
                        .map(|remote| remote.name.as_str()),
                )
            })
        };
        let page = host.map(|host| (host.web_url.as_str(), host.name.as_str()));
        let prs = if task.here.is_empty() {
            vec![PullRequest {
                files: kit_files(files_in(&task.files, "", false), None),
                ..on_branch(&head.project.name, "", task, true)
            }]
        } else {
            task.here
                .iter()
                .map(|repo| PullRequest {
                    // Where Althar can't open it, the host's page for one, where its remote has the branch.
                    new_pull_request: repo
                        .remote
                        .as_ref()
                        .filter(|remote| remote.pushed && !connected)
                        .and_then(|remote| remote.new_pull_request.as_ref())
                        .map(|url| NewPullRequest {
                            url: url.clone().into(),
                            host: host_of_page(url, page).map(Into::into),
                        }),
                    ..on_branch(&repo.name, &repo.repository, task, self.several)
                })
                .collect()
        };
        let ahead = remote.as_ref().filter(|remote| remote.ahead > 0);
        let push = ahead.filter(|_| !self.waits_for_ship).map(|remote| {
            let outputs = self.outputs.clone();
            self.button(
                "push-branch",
                doing::PUSH_BRANCH,
                t.push_branch(&remote.name),
                ButtonVariant::Quiet,
                move |_| outputs.push_branch(),
            )
            .size(ButtonSize::Small)
        });
        let props = ChangeSetProps {
            label: Some(self.task.title.clone().into()),
            state: ChangeState::Branch,
            host: None,
            prs,
            branch: task.branch.clone().map(Into::into),
            uncommitted: task.files.iter().filter(|file| file.uncommitted).count() as u32,
            remote,
            checks: None,
            went: None,
            needs: None,
            target: None,
            review: self.review.clone().filter(|_| no_change),
            diff_key: Some(mod_key("D").into()),
            folders: 6,
        };
        let mut card = ChangeSet::new("on-its-branch", props);
        if let Some(note) = note {
            card = card.note(SharedString::from(note));
        }
        if let Some(push) = push {
            card = card.push(push);
        }
        if no_change {
            if let Some(conflict) = self.outputs.conflict() {
                card = card.error(self.conflicted(&conflict));
            } else if let Some(failure) = self.failure() {
                let outputs = self.outputs.clone();
                card = card.error(failure.on_retry(move || outputs.push_branch()));
            }
        }
        Some(self.dressed(card, actions).into_any_element())
    }

    /// Where its branch stands on its repositories' remotes: what of it they don't have, once they have all said.
    fn remote(&self) -> Option<Remote> {
        let remotes: Vec<_> = self
            .task
            .here
            .iter()
            .filter_map(|repo| repo.remote.as_ref())
            .collect();
        if remotes.is_empty() || remotes.iter().any(|one| one.ahead.is_none()) {
            return None;
        }
        let mut names: Vec<&str> = Vec::new();
        for one in &remotes {
            if !names.contains(&one.name.as_str()) {
                names.push(&one.name);
            }
        }
        Some(Remote {
            name: words().app.task.outputs.remotes(&names).into(),
            pushed: remotes.iter().all(|one| one.pushed),
            ahead: remotes
                .iter()
                .filter_map(|one| one.ahead.as_ref())
                .map(|ahead| ahead.get() as u32)
                .sum(),
        })
    }

    /// A merge that conflicts is the lead's to settle: one press asks it.
    fn conflicted(&self, conflict: &str) -> El {
        let t = &words().app.task.outputs;
        let said = conflicts_of(conflict, &self.task.here)
            .iter()
            .map(|one| {
                let files: Vec<&str> = one.files.split(", ").collect();
                t.conflicts(one.name.as_deref(), &one.branch, &files)
            })
            .collect::<Vec<_>>()
            .join(" ");
        let (outputs, tell) = (self.outputs.clone(), self.shown.tell.clone());
        let asks = resolve_words(conflict, self.task);
        El::new().tag("span").text(format!("{said} ")).inline(
            Button::new("resolve", t.resolve)
                .size(ButtonSize::Small)
                .on_click(move |_, window, cx| {
                    outputs.dismiss_conflict();
                    tell(asks.clone(), window, cx);
                }),
        )
    }
}

/// What the lead is told, to settle where merging here conflicts.
fn resolve_words(conflict: &str, task: &ThreadSnapshotTask) -> String {
    let t = &words().app.task.view;
    let all = conflicts_of(conflict, &task.here);
    let parts: Vec<_> = all
        .iter()
        .map(|one| althar_words::args::AppTaskViewResolveConflictsItem {
            name: one.name.as_deref(),
            branch: &one.branch,
            files: &one.files,
        })
        .collect();
    t.resolve(&parts)
}

fn merged_words(task: &ThreadSnapshotTask) -> Vec<Merged<'_>> {
    task.merged
        .iter()
        .map(|one| Merged {
            branch: &one.branch,
            remote: one.remote.as_deref(),
            ahead: one.ahead.get(),
        })
        .collect()
}

/// A repository whose work stays on its branch, with its files.
fn on_branch(name: &str, folder: &str, task: &ThreadSnapshotTask, several: bool) -> PullRequest {
    PullRequest {
        repo: name.to_owned().into(),
        number: None,
        new_pull_request: None,
        url: None,
        files: kit_files(files_in(&task.files, folder, several), None),
    }
}

/// What it is, how it looks now, and what its lead last checked of it, with its screenshots on its pull request where its
/// host takes them.
fn what_it_made(shown: &Shown<'_>, made: Outcome) -> WhatItMade {
    let task = &shown.head.task;
    let change =
        task.kind == Some(TaskKind::Change) || !task.changes.is_empty() || !task.files.is_empty();
    let shots = &made.shots;
    let post = task
        .changes
        .iter()
        .find(|one| one.state == ChangeSummaryState::Open && one.screenshots.is_some())
        .map(|one| PostingShots {
            change: one.clone(),
            shots: shots
                .iter()
                .map(|shot| PostShot {
                    key: shot.key.clone().into(),
                    caption: shot.caption.clone().into(),
                    image: kit::evidence_image(&shot.shot),
                })
                .collect(),
            model: shown.model.clone(),
        });
    let props = WhatItMadeProps {
        story: made.story.map(|story| Story {
            lede: story.lede.into(),
            rest: story.rest.into(),
        }),
        heading: Some(words().app.task.outputs.story(change).into()),
        shots: made
            .shots
            .iter()
            .map(|shot| MadeShot {
                id: shot.id.clone().into(),
                caption: shot.caption.clone().into(),
                note: shot.note.map(Into::into),
                image: kit::evidence_image(&shot.shot),
            })
            .collect(),
        checked: made.checked.iter().map(kit::checked).collect(),
        unverified: made.unverified,
        ..WhatItMadeProps::default()
    };
    let drawn = WhatItMade::new("what-it-made", props);
    match post {
        Some(post) => drawn.looks_action(post),
        None => drawn,
    }
}

/// The task's screenshots on its pull request (`ScreenshotsOnPullRequest.tsx`): a quiet line saying where they stand there,
/// which opens the screenshots Outputs shows, each to leave out or keep, and the button that posts them.
#[derive(IntoElement)]
struct PostingShots {
    change: ChangeSummary,
    shots: Vec<PostShot>,
    model: Rc<TaskModel>,
}

/// What its sheet keeps: whether it is open, posting, and what went wrong pressing it.
#[derive(Default)]
struct Posting {
    open: bool,
    posting: bool,
    failed: Option<String>,
}

impl RenderOnce for PostingShots {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().app.task.screenshots;
        let Some(on) = self.change.screenshots.clone() else {
            return div().into_any_element();
        };
        let kept = window.use_keyed_state("posting-shots", cx, |_, _| Posting::default());
        let (open, posting, failed) = {
            let now = kept.read(cx);
            (now.open, now.posting, now.failed.clone())
        };
        let standing = if on.synced {
            "synced"
        } else {
            on.standing.as_str()
        };
        let named = named_words(&self.change);
        let props = PostScreenshotsProps {
            standing: kit::named(standing).unwrap_or_default(),
            pull_request: t.named(&named).into(),
            shots: self.shots,
            left_out: on.left_out.iter().cloned().map(Into::into).collect(),
            changed: Some(on.changed.get()),
            destination: t
                .destination(&AppTaskScreenshotsDestinationChange {
                    repository: &self.change.repository,
                    prefix: &self.change.prefix,
                    number: self.change.number.get(),
                })
                .into(),
            comment_url: on.comment_url.clone().map(Into::into),
            host: Some(product_name(self.change.product).into()),
            posting,
            // What went wrong pressing it, else why the last try failed, as the runtime kept it.
            error: failed.or_else(|| on.failed.clone()).map(Into::into),
            ..PostScreenshotsProps::default()
        };
        let (opens, model, url) = (kept.clone(), self.model, self.change.url.clone());
        PostScreenshots::new("post-screenshots", props)
            .open(open)
            .on_open_change(move |open, window, cx| {
                opens.update(cx, |now, _| {
                    now.open = open;
                    if !open {
                        now.failed = None;
                    }
                });
                window.refresh();
            })
            .on_post(move |left_out, window, cx| {
                kept.update(cx, |now, _| {
                    now.posting = true;
                    now.failed = None;
                });
                window.refresh();
                let left_out = left_out.iter().map(ToString::to_string).collect();
                let going = model.post_screenshots(&url, left_out);
                let kept = kept.downgrade();
                window
                    .spawn(cx, async move |cx| {
                        let said = going.await;
                        let _ = kept.update_in(cx, |now, window, _| {
                            now.posting = false;
                            // Up: the sheet closes, and the line says it is.
                            now.open = now.open && said.is_some();
                            now.failed = said;
                            window.refresh();
                        });
                    })
                    .detach();
            })
            .into_any_element()
    }
}

/// What it made: its change, what was merged here, its branch, its earlier pull requests and what it used.
pub fn outputs(shown: &Shown<'_>) -> AnyElement {
    let t = &words().app.task.outputs;
    let task = &shown.head.task;
    let outputs = shown.model.outputs();
    let (latest, earlier) = latest_of(&task.changes);
    let (closed, open): (Vec<&ChangeSummary>, Vec<&ChangeSummary>) = latest
        .iter()
        .copied()
        .partition(|change| change.state == ChangeSummaryState::Closed);
    let busy = outputs.busy(&task.changes);
    let refused = outputs.refused();
    let parted: Vec<&str> = parted_of(&open, refused.as_deref())
        .iter()
        .map(|one| one.change.url.as_str())
        .collect();
    let review = review_of(shown.head, shown.items).map(|review| ChangeReview {
        state: if review.failed {
            KitCheck::Failed
        } else {
            KitCheck::Passed
        },
        by: review
            .by
            .iter()
            .map(|(agent, model)| {
                kit::model(&shown.names.model(Some(agent), model.as_deref(), None))
            })
            .collect(),
    });
    let face = Face {
        shown,
        task,
        outputs,
        doing: shown_of(&busy),
        error: shown.model.error(),
        git_said: shown.model.git_said(),
        review,
        ship: outputs.ship(task, shown.model.ship_pressed()),
        several: open.len() + task.here.len() + task.merged.len() > 1,
        ready: matches!(task.phase, Some(TaskPhase::Ready | TaskPhase::Kept)),
        waits_for_ship: task.held.is_some() || to_ship(task) > 0.,
        pushes: open
            .iter()
            .copied()
            .filter(|one| {
                one.state == ChangeSummaryState::Open
                    && one.unpushed.get() > 0.
                    && one.local_head.is_some()
                    && !parted.contains(&one.url.as_str())
            })
            .collect(),
        parted,
        open,
    };
    let change = face.change();
    let settled_here = task.here.is_empty() && !task.merged.is_empty();
    // Nothing left between it and its base, pushed or without a remote: a line says so, with no diff to show.
    let done = settled_here
        && !task
            .merged
            .iter()
            .any(|one| one.ahead.get() > 0. && one.remote.is_some())
        && task.files.is_empty()
        && task.commits.get() == 0.;
    let here = face.here(!closed.is_empty());
    let loose = change.is_none() && here.is_none();
    let made = outcome_of(shown.head, shown.items);
    let telling = made.tells();
    let mut side = el(&STYLES, if telling { "side" } else { "sideAlone" })
        .tag("aside")
        .on(div().id("task-outputs-side").role(Role::Complementary))
        .observed();
    if let Some(change) = change {
        side = side.element(change);
    }
    if settled_here && !done {
        side = side.element(face.local());
    }
    if done {
        side = side.child(quiet(t.merged_all(&merged_words(task), shown.place)));
    }
    if let Some(here) = here {
        side = side.element(here);
    }
    for one in &closed {
        side = side.child(quiet(
            t.closed(&named_words(one), product_name(one.product)),
        ));
    }
    for one in &earlier {
        let host = product_name(one.product);
        let said = t.earlier(
            &AppTaskOutputsEarlierChange {
                short: &one.short,
                prefix: &one.prefix,
                number: one.number.get(),
                state: one.state.as_str(),
            },
            host,
            face.several.then(|| name_of(&one.repository)),
        );
        let url = one.url.clone();
        side = side.child(
            quiet(format!("{said} ")).inline(
                LinkButton::new(id_of("earlier", &one.url), t.open_on(host))
                    .link(true)
                    .on_click(move |_, _, cx| althar_kit::links::open(&url, cx)),
            ),
        );
    }
    if let Some(commits) = face.shipping() {
        let after = latest
            .iter()
            .rfind(|one| one.state != ChangeSummaryState::Open)
            .filter(|_| !face.several)
            .map(|one| named_words(one));
        side = side.child(quiet(t.unshipped(commits, after.as_ref())));
    }
    // With no pull request still open to hold it, nor its branch's card, a new one is pressed from here.
    if loose && let Some(action) = face.ship_action().or_else(|| face.open_new()) {
        side = side.element(action);
    }
    let usage: Vec<_> = usage_lines(shown.head.usage.as_deref(), shown.names)
        .into_iter()
        .map(kit::usage_line)
        .collect();
    let used = !usage.is_empty();
    if used {
        let saved = shown.saved.clone();
        side = side.element(
            UsageCard::new("usage", usage, usage_open(shown.saved)).on_open_change(
                move |open, window, _| {
                    set_usage_open(&saved, open);
                    // What is saved is no entity: only the whole window is sure to read it again.
                    window.refresh_whole();
                },
            ),
        );
    }
    let changed = !loose
        || settled_here
        || !closed.is_empty()
        || !earlier.is_empty()
        || face.shipping().is_some()
        || used;
    let columns = match (telling, changed) {
        (true, true) => "outputsWide",
        (true, false) => "outputsAlone",
        (false, _) => "outputsChanged",
    };
    let mut both = el(&STYLES, columns);
    // Placed by its row alone, as `order` is: what it made is still read, and reached by Tab, first.
    let stacked = telling && changed && shown.width <= ONE_COLUMN;
    if telling {
        let place = El::new()
            .style("min-width", "0")
            .when(stacked, |place| place.style("grid-row", "2"));
        both = both.child(place.element(what_it_made(shown, made)));
    }
    if changed {
        both = both.child(side.when(stacked, |side| side.style("grid-row", "1")));
    }
    // By an id, so it scrolls and keeps how far.
    el(&STYLES, "outputs")
        .id("task-outputs")
        .child(both)
        .into_any_element()
}
