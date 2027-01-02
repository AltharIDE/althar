//! A project's automations, as its Automations tab shows them, and one, as its own page does (the renderer's
//! `useAutomations.ts`): read from the window's cache, read again as the feed says they changed. What the person does
//! shows at once (turned on or paused, changed, its reviews posting themselves, all of them paused), and gives way to
//! what the runtime kept once it is read again; what it couldn't keep is said, and what it kept is read. A new one is a
//! draft in the window, blank or from a starter, until it is made: saved, off, or turned on.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    AgentStatus, AppSettings, AutomationDefinition, AutomationLate, AutomationSnapshot,
    AutomationState, AutomationStep, AutomationWork, AutomationsSnapshot, Call,
    ChangeAutomationPayload, DeleteAutomationPayload, HeardAutomationSummary,
    HeardAutomationSummaryPausedBy, HeardAutomationSummaryWork, HeardAutomationView, Lane,
    MakeAutomationPayload, PauseAutomationPayload, RunAutomationNowPayload,
    SetAutomationPostsReviewsPayload, SetAutomationsPausedPayload, TurnOnAutomationPayload, calls,
};
use jiff::tz::TimeZone;

use super::changing::{Changing, define};
use super::schedule::{first_schedule, heard};
use super::words::{ReviewOptions, Starter, first_work, needs_you, review_options, review_work};
use crate::data::gone_at_once::GoneAtOnce;
use crate::model::{Scope, State};
use crate::shared::unsent::Unsent;

/// A project's automations.
pub struct AutomationsModel {
    workspace: Rc<Workspace>,
    project_id: String,
    listed: Watch<AutomationsSnapshot>,
    /// Those deleted here, gone from the press until a read without them lands.
    gone: Rc<GoneAtOnce>,
    failed: State<Option<String>>,
    scope: Scope,
}

impl AutomationsModel {
    pub fn new(workspace: Rc<Workspace>, project_id: &str, scope: &Scope) -> Rc<AutomationsModel> {
        let told = scope.clone();
        let read = keys::automations(project_id);
        Rc::new(AutomationsModel {
            listed: workspace.reads().watch(&read, true, move || told.changed()),
            gone: Rc::new(GoneAtOnce::new()),
            failed: State::new(None, scope),
            scope: scope.clone(),
            project_id: project_id.to_owned(),
            workspace,
        })
    }

    pub fn set_shown(&self, shown: bool) {
        self.listed.set_shown(shown);
    }

    /// None until they are read.
    pub fn automations(&self) -> Option<Vec<HeardAutomationSummary>> {
        let read = self.listed.data()?;
        self.gone
            .shown(Some(&read.automations), |one| one.id.clone())
    }

    /// Every automation is paused.
    pub fn all_paused(&self) -> bool {
        self.listed.data().is_some_and(|read| read.all_paused)
    }

    pub fn error(&self) -> Option<String> {
        self.failed
            .cloned()
            .or_else(|| self.listed.failed().map(|failure| failure.words()))
    }

    /// One of them paused itself: the violet dot on the tab.
    pub fn needs_you(&self) -> bool {
        self.automations().is_some_and(|all| needs_you(&all))
    }

    /// Pauses every automation, or lets them run again.
    pub fn set_all_paused(&self, paused: bool) {
        self.failed.set(None);
        let (read, settings) = (keys::automations(&self.project_id), keys::settings());
        let reads = self.workspace.reads();
        let holds = (reads.hold(&read.key), reads.hold(&settings.key));
        reads.set(&read.key, move |was: Option<&AutomationsSnapshot>| {
            was.map(|was| AutomationsSnapshot {
                all_paused: paused,
                ..was.clone()
            })
        });
        reads.set(&settings.key, move |was: Option<&AppSettings>| {
            was.map(|was| AppSettings {
                automations_paused: paused,
                ..was.clone()
            })
        });
        let (workspace, failed) = (self.workspace.clone(), self.failed.clone());
        self.scope.detach(async move {
            let kept = workspace
                .calls()
                .call::<calls::SetAutomationsPaused>(SetAutomationsPausedPayload {
                    command_id: command_id(),
                    paused,
                    extra: Default::default(),
                })
                .await;
            drop(holds);
            let reads = workspace.reads();
            match kept {
                Ok(_) => {
                    for key in reads.keys("automation", None) {
                        reads.invalidate(&key, Again::Shown, Lane::Immediate);
                    }
                }
                Err(failure) => {
                    failed.set(Some(failure.words()));
                    reads.invalidate(&read.key, Again::Shown, Lane::Immediate);
                    reads.invalidate(&settings.key, Again::Shown, Lane::Immediate);
                }
            }
        });
    }

    /// Deletes one: gone from the tab at once, and back on it, saying why, where the runtime kept it.
    pub fn remove(&self, automation_id: &str) {
        self.gone.hide(&[automation_id.to_owned()]);
        self.failed.set(None);
        let (workspace, failed, gone) = (
            self.workspace.clone(),
            self.failed.clone(),
            self.gone.clone(),
        );
        let (id, key) = (
            automation_id.to_owned(),
            keys::automations(&self.project_id).key,
        );
        self.scope.detach(async move {
            let deleted = workspace
                .calls()
                .call::<calls::DeleteAutomation>(DeleteAutomationPayload {
                    automation_id: id.clone(),
                    command_id: command_id(),
                    extra: Default::default(),
                })
                .await;
            match deleted {
                Ok(_) => workspace
                    .reads()
                    .invalidate(&key, Again::Shown, Lane::Immediate),
                Err(failure) => {
                    gone.back(&id);
                    failed.set(Some(failure.words()));
                }
            }
        });
    }
}

#[derive(Default)]
struct Inner {
    failed: Option<String>,
    /// How many asked of it that hold its buttons are on their way.
    pending: u32,
    /// A review's choices, held over reads that started before the write.
    options: Option<ReviewOptions>,
}

/// One automation, as its own page has it.
pub struct AutomationModel {
    workspace: Rc<Workspace>,
    automation_id: String,
    read: Watch<AutomationSnapshot>,
    inner: State<Inner>,
    /// The name the person gave it, where that didn't hold.
    unsent: Unsent,
    /// Changes in the order they were made: only the latest failing says so.
    writes: Rc<Cell<u64>>,
    changing: Changing,
    scope: Scope,
}

/// How something asked of an automation is sent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sends {
    /// Its page's buttons wait for it.
    Holds,
    /// A change: it shows at once, and holds nothing.
    Change,
    /// What runs it: it holds too, and waits for a change on its way.
    Runs,
}

impl AutomationModel {
    pub fn new(
        workspace: Rc<Workspace>,
        automation_id: &str,
        scope: &Scope,
    ) -> Rc<AutomationModel> {
        let told = scope.clone();
        let read = keys::automation(automation_id);
        Rc::new(AutomationModel {
            read: workspace.reads().watch(&read, true, move || told.changed()),
            inner: State::new(Inner::default(), scope),
            unsent: Unsent::new(scope),
            writes: Rc::default(),
            changing: Changing::default(),
            scope: scope.clone(),
            automation_id: automation_id.to_owned(),
            workspace,
        })
    }

    pub fn id(&self) -> &str {
        &self.automation_id
    }

    pub fn set_shown(&self, shown: bool) {
        self.read.set_shown(shown);
    }

    /// None until it is read.
    pub fn view(&self) -> Option<HeardAutomationView> {
        let mut view = self.read.data()?.automation.clone();
        let options = self.inner.read(|inner| inner.options);
        if let (AutomationWork::Review(_), Some(options)) = (&view.definition.work, options) {
            view.definition.work = review_work(options);
        }
        Some(view)
    }

    pub fn error(&self) -> Option<String> {
        self.inner
            .read(|inner| inner.failed.clone())
            .or_else(|| self.read.failed().map(|failure| failure.words()))
    }

    /// Something asked of it is on its way, short of a change, which shows at once and holds nothing.
    pub fn pending(&self) -> bool {
        self.inner.read(|inner| inner.pending > 0)
    }

    /// Shows a change at once, as the window keeps the automation.
    fn show(&self, change: impl FnOnce(&mut HeardAutomationView)) {
        let key = keys::automation(&self.automation_id).key;
        self.workspace
            .reads()
            .set(&key, move |was: Option<&AutomationSnapshot>| {
                was.map(|was| {
                    let mut was = was.clone();
                    change(&mut was.automation);
                    was
                })
            });
    }

    /// Sends it. What it changes is read again as the feed says it changed; one that couldn't be done says why, and reads
    /// again what the runtime kept: the page and the tab. But a change made again since, whose whole definition is the
    /// later one's to say.
    fn send<C: Call + 'static>(
        &self,
        how: Sends,
        payload: C::Payload,
        then: impl FnOnce(bool) + 'static,
    ) where
        C::Success: 'static,
        C::Payload: 'static,
    {
        let at = self.writes.get();
        self.inner.update(|inner| {
            inner.failed = None;
            inner.pending += u32::from(how != Sends::Change);
        });
        let changed = (how == Sends::Runs).then(|| self.changing.over());
        let change = (how == Sends::Change).then(|| self.changing.sends());
        let (workspace, inner, writes) = (
            self.workspace.clone(),
            self.inner.clone(),
            self.writes.clone(),
        );
        let key = keys::automation(&self.automation_id).key;
        self.scope.detach(async move {
            let waited = match changed {
                Some(changed) => changed.await,
                None => Ok(()),
            };
            let kept: Result<_, Failed> = match waited {
                Ok(()) => workspace.calls().call::<C>(payload).await,
                Err(failed) => Err(failed),
            };
            if let Some(change) = change {
                change.over(&kept);
            }
            let went = kept.is_ok();
            let says = how != Sends::Change || writes.get() == at;
            inner.update(|inner| {
                inner.pending -= u32::from(how != Sends::Change);
                if let (Err(failure), true) = (&kept, says) {
                    inner.failed = Some(failure.words());
                }
            });
            if says && !went {
                let reads = workspace.reads();
                let project = reads
                    .get::<AutomationSnapshot>(&key)
                    .map(|read| read.automation.project_id.clone());
                reads.invalidate(&key, Again::Shown, Lane::Immediate);
                if let Some(project) = project {
                    reads.invalidate(
                        &keys::automations(&project).key,
                        Again::Shown,
                        Lane::Immediate,
                    );
                }
            }
            then(went);
        });
    }

    /// The name that didn't go through, to rename it from.
    pub fn name_unsent(&self) -> Option<String> {
        self.unsent.of("name")
    }

    /// The prompt that didn't go through, to edit it from.
    pub fn prompt_unsent(&self) -> Option<String> {
        self.unsent.of("prompt")
    }

    /// The whole of what it is, changed: its name, prompt, schedule, lead, work or limits.
    pub fn change(&self, definition: AutomationDefinition) {
        let options = review_options(&definition.work);
        let view = self.view();
        let renamed = (view.as_ref()).is_some_and(|view| view.name != definition.name);
        let rewritten = view.is_some_and(|view| view.prompt != definition.prompt);
        let previous = self
            .view()
            .map(|view| review_options(&view.definition.work))
            .unwrap_or_default();
        let held = self.inner.read(|inner| inner.options.is_some());
        let chosen = held || options != previous;
        let write = self.writes.get() + 1;
        self.writes.set(write);
        if chosen {
            self.inner.update(|inner| inner.options = Some(options));
        }
        if let Some(shown) = heard(&definition) {
            self.show(move |was| {
                was.name.clone_from(&shown.name);
                was.prompt.clone_from(&shown.prompt);
                was.schedule = shown.schedule.clone();
                was.work = match shown.work {
                    AutomationWork::Task(_) => HeardAutomationSummaryWork::Task,
                    AutomationWork::Review(_) => HeardAutomationSummaryWork::Review,
                };
                define(&mut was.definition, &mut was.revision, shown);
            });
        }
        let (workspace, inner, writes) = (
            self.workspace.clone(),
            self.inner.clone(),
            self.writes.clone(),
        );
        let (read, scope) = (keys::automation(&self.automation_id), self.scope.clone());
        let sending: Vec<_> = [
            renamed.then(|| self.unsent.say("name", &definition.name)),
            rewritten.then(|| self.unsent.say("prompt", &definition.prompt)),
        ]
        .into_iter()
        .flatten()
        .collect();
        self.send::<calls::ChangeAutomation>(
            Sends::Change,
            ChangeAutomationPayload {
                automation_id: self.automation_id.clone(),
                command_id: command_id(),
                definition,
                extra: Default::default(),
            },
            move |went| {
                for sending in sending {
                    sending.went(went);
                }
                if !chosen || writes.get() != write {
                    return;
                }
                scope.detach(async move {
                    let _ = workspace.reads().fetch_since(&read, Lane::Immediate).await;
                    if writes.get() == write {
                        inner.update(|inner| inner.options = None);
                    }
                });
            },
        );
    }

    fn revision(&self) -> Option<i64> {
        self.read.data()?.automation.revision
    }

    /// As its page shows it: one the coordinator changed since is refused, and read again.
    pub fn turn_on(&self) {
        let revision = self.revision();
        self.show(|was| {
            was.state = AutomationState::On;
            was.paused_by = None;
            was.pause_reason = None;
        });
        self.send::<calls::TurnOnAutomation>(
            Sends::Runs,
            TurnOnAutomationPayload {
                automation_id: self.automation_id.clone(),
                command_id: command_id(),
                item_id: None,
                revision,
                extra: Default::default(),
            },
            |_| {},
        );
    }

    pub fn pause(&self) {
        self.show(|was| {
            was.state = AutomationState::Paused;
            was.next_at = None;
            was.paused_by = Some(HeardAutomationSummaryPausedBy::Person);
            was.pause_reason = None;
        });
        self.send::<calls::PauseAutomation>(
            Sends::Holds,
            PauseAutomationPayload {
                automation_id: self.automation_id.clone(),
                command_id: command_id(),
                extra: Default::default(),
            },
            |_| {},
        );
    }

    /// Busy from the press; the run shows once the runtime has started it.
    pub fn run_now(&self) {
        self.send::<calls::RunAutomationNow>(
            Sends::Runs,
            RunAutomationNowPayload {
                automation_id: self.automation_id.clone(),
                command_id: command_id(),
                item_id: None,
                revision: self.revision(),
                extra: Default::default(),
            },
            |_| {},
        );
    }

    pub fn set_posts_reviews(&self, on: bool) {
        self.show(move |was| was.posts_reviews = on);
        self.send::<calls::SetAutomationPostsReviews>(
            Sends::Holds,
            SetAutomationPostsReviewsPayload {
                automation_id: self.automation_id.clone(),
                command_id: command_id(),
                on,
                extra: Default::default(),
            },
            |_| {},
        );
    }
}

/// What a new automation starts as: blank, or from a starter, its name, prompt, schedule and what it ends in; the person's
/// usual lead, every weekday at 9:00, its task ending on this computer, with every limit's default.
pub fn new_definition(
    lead: AutomationStep,
    starter: Option<&Starter>,
    zone: Option<String>,
) -> AutomationDefinition {
    let when = starter.map_or_else(first_schedule, |starter| starter.when.clone());
    AutomationDefinition {
        allow_everything: true,
        late: AutomationLate::Once,
        lead,
        minutes: 45,
        name: starter.map(|one| one.name.to_owned()).unwrap_or_default(),
        prompt: starter.map(|one| one.prompt.to_owned()).unwrap_or_default(),
        schedule: when
            .schedule()
            .expect("a schedule this window makes is one it knows"),
        work: starter.map_or_else(first_work, |starter| starter.work.clone()),
        zone: zone.unwrap_or_else(|| TimeZone::system().iana_name().unwrap_or("UTC").to_owned()),
        extra: Default::default(),
    }
}

/// Who leads a new automation's runs, to begin with: the person's usual lead, the one their latest planned task's work
/// went to (`planned`, the latest last), while its agent can work; else the first agent that can, on its own model.
pub fn usual_lead(planned: &[AutomationStep], agents: &[AgentStatus]) -> AutomationStep {
    planned
        .iter()
        .rev()
        .find(|step| agents.iter().any(|agent| agent.id == step.agent_id))
        .cloned()
        .unwrap_or_else(|| AutomationStep {
            agent_id: agents
                .first()
                .map_or_else(|| "claude-code".to_owned(), |agent| agent.id.clone()),
            model: None,
            effort: Some(None),
            extra: Default::default(),
        })
}

struct Draft {
    definition: AutomationDefinition,
    failed: Option<String>,
    pending: bool,
}

/// A new one, a draft in the window until it is made.
pub struct NewAutomationModel {
    workspace: Rc<Workspace>,
    project_id: String,
    draft: State<Draft>,
    scope: Scope,
}

impl NewAutomationModel {
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: &str,
        definition: AutomationDefinition,
        scope: &Scope,
    ) -> Rc<NewAutomationModel> {
        Rc::new(NewAutomationModel {
            workspace,
            project_id: project_id.to_owned(),
            draft: State::new(
                Draft {
                    definition,
                    failed: None,
                    pending: false,
                },
                scope,
            ),
            scope: scope.clone(),
        })
    }

    pub fn definition(&self) -> AutomationDefinition {
        self.draft.read(|draft| draft.definition.clone())
    }

    pub fn change(&self, definition: AutomationDefinition) {
        self.draft.update(|draft| draft.definition = definition);
    }

    pub fn error(&self) -> Option<String> {
        self.draft.read(|draft| draft.failed.clone())
    }

    pub fn pending(&self) -> bool {
        self.draft.read(|draft| draft.pending)
    }

    /// Makes it, on, or proposed: kept, off until it is turned on, and tried once from its page. `then` hears its id once
    /// made.
    pub fn make(&self, on: bool, then: impl FnOnce(String) + 'static) {
        if self.pending() {
            return;
        }
        self.draft.update(|draft| {
            draft.failed = None;
            draft.pending = true;
        });
        let mut definition = self.definition();
        definition.name = definition.name.trim().to_owned();
        let (workspace, draft) = (self.workspace.clone(), self.draft.clone());
        let project_id = self.project_id.clone();
        self.scope.detach(async move {
            let made = workspace
                .calls()
                .call::<calls::MakeAutomation>(MakeAutomationPayload {
                    command_id: command_id(),
                    definition,
                    on: Some(on),
                    project_id: project_id.clone(),
                    extra: Default::default(),
                })
                .await;
            workspace.reads().invalidate(
                &keys::automations(&project_id).key,
                Again::Shown,
                Lane::Immediate,
            );
            let id = draft.update(|draft| {
                draft.pending = false;
                match made {
                    Ok(made) => Some(made.automation_id),
                    Err(failure) => {
                        draft.failed = Some(failure.words());
                        None
                    }
                }
            });
            if let Some(id) = id {
                then(id);
            }
        });
    }
}
