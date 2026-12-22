//! A project's automations, as its room shows them, and one, as its own page does (`useAutomations.ts`): read from the
//! window's reads, read again as the feed says they changed. What the person does shows at once (turned on or paused,
//! changed, its reviews posting themselves, all of them paused), and gives way to what the runtime kept once it is read
//! again; what it couldn't keep is said, and what it kept is read. A new one is a draft in the window, blank or from a
//! starter, until it is made: saved, off, or turned on.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::{Reads, Watch, keys};
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    AppSettings, AutomationDefinition, AutomationLate, AutomationSnapshot, AutomationState,
    AutomationStep, AutomationWork, AutomationWorkReview, AutomationsSnapshot, Call,
    ChangeAutomationPayload, DeleteAutomationPayload, HeardAutomationDefinition,
    HeardAutomationSummaryPausedBy, HeardAutomationSummaryWork, HeardAutomationView, Lane,
    MakeAutomationPayload, PauseAutomationPayload, RunAutomationNowPayload,
    SetAutomationPostsReviewsPayload, SetAutomationsPausedPayload, TurnOnAutomationPayload, calls,
};
use futures_lite::future::BoxedLocal;
use jiff::tz::TimeZone;

use super::words::{Starter, first_schedule, first_work, is_review, known_definition, needs_you};
use crate::data::gone_at_once::GoneAtOnce;
use crate::model::{Scope, State};

/// How long a new automation's run may work, in minutes (the contract's `AUTOMATION_DEFAULTS`, with everything allowed
/// and a run missed while the computer slept caught up on once).
const DEFAULT_MINUTES: i64 = 45;

/// A review's two choices: only the pull requests that ask for the person's review, and each again on new pushes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReviewOptions {
    pub requested: bool,
    pub pushes: bool,
}

/// What a run does, as a review's choices read it: neither, for work that isn't a review.
pub fn review_options(work: &AutomationWork) -> ReviewOptions {
    match work {
        AutomationWork::Review(review) => ReviewOptions {
            requested: review.review_requested.is_some(),
            pushes: review.new_pushes.is_some(),
        },
        AutomationWork::Task(_) => ReviewOptions::default(),
    }
}

/// A review's work, with its choices.
pub fn review_work(options: ReviewOptions) -> AutomationWork {
    AutomationWork::Review(AutomationWorkReview {
        review_requested: options.requested.then(Default::default),
        new_pushes: options.pushes.then(Default::default),
        ..Default::default()
    })
}

/// Reads again what an automation's change moves: the project's list, and each automation's page named.
fn read_again(reads: &Reads, project_id: &str, automation_id: Option<&str>) {
    reads.read_over(&keys::automations(project_id).key, Lane::Immediate);
    if let Some(id) = automation_id {
        reads.read_over(&keys::automation(id).key, Lane::Immediate);
    }
}

/* ---- the room ---- */

/// A project's automations, as its room lists them.
pub struct AutomationsModel {
    workspace: Rc<Workspace>,
    project_id: String,
    /// None where the workspace keeps them from this window: its room says so instead.
    read: Option<Watch<AutomationsSnapshot>>,
    /// Those deleted here, gone from the press until a read without them lands.
    gone: Rc<GoneAtOnce>,
    error: State<Option<String>>,
}

impl AutomationsModel {
    pub fn new(workspace: Rc<Workspace>, project_id: &str, scope: &Scope) -> Rc<AutomationsModel> {
        let told = scope.clone();
        let may = workspace
            .calls()
            .can_call(<calls::GetAutomations as Call>::RULES.tag);
        let read = may.then(|| {
            workspace
                .reads()
                .watch(&keys::automations(project_id), true, move || told.changed())
        });
        Rc::new(AutomationsModel {
            read,
            project_id: project_id.to_owned(),
            gone: Rc::default(),
            error: State::new(None, scope),
            workspace,
        })
    }

    pub fn set_shown(&self, shown: bool) {
        if let Some(read) = &self.read {
            read.set_shown(shown);
        }
    }

    /// None until it is read.
    pub fn snapshot(&self) -> Option<AutomationsSnapshot> {
        let read = self.read.as_ref()?.data()?;
        let shown = self
            .gone
            .shown(Some(&read.automations), |one| one.id.clone())?;
        Some(AutomationsSnapshot {
            automations: shown,
            ..(*read).clone()
        })
    }

    pub fn error(&self) -> Option<String> {
        self.error
            .cloned()
            .or_else(|| Some(self.read.as_ref()?.failed()?.words()))
    }

    /// One of them paused itself, or waits on the person: the dot on the room's tab.
    pub fn needs_you(&self) -> bool {
        self.snapshot()
            .is_some_and(|snapshot| needs_you(&snapshot.automations))
    }

    /// Pauses every automation, or lets them run again.
    pub fn set_all_paused(&self, paused: bool) {
        self.error.set(None);
        let reads = self.workspace.reads();
        let list = keys::automations(&self.project_id).key;
        let settings = keys::settings().key;
        reads.set::<AutomationsSnapshot>(&list, |was| {
            Some(AutomationsSnapshot {
                all_paused: paused,
                ..was?.clone()
            })
        });
        reads.set::<AppSettings>(&settings, |was| {
            Some(AppSettings {
                automations_paused: paused,
                ..was?.clone()
            })
        });
        let (reads, error) = (reads.clone(), self.error.clone());
        let sent = self.workspace.calls().call::<calls::SetAutomationsPaused>(
            SetAutomationsPausedPayload {
                command_id: command_id(),
                paused,
                ..Default::default()
            },
        );
        self.error.scope().detach(async move {
            match sent.await {
                // Each page says whether all are paused too.
                Ok(()) => {
                    for key in reads.keys("automation", None) {
                        reads.read_over(&key, Lane::Immediate);
                    }
                }
                Err(failure) => {
                    error.set(Some(failure.words()));
                    reads.read_over(&list, Lane::Immediate);
                    reads.read_over(&settings, Lane::Immediate);
                }
            }
        });
    }

    /// Deletes one: gone from the tab at once, and back on it, saying why, where the runtime kept it.
    pub fn remove(&self, automation_id: &str) {
        self.gone.hide(&[automation_id.to_owned()]);
        self.error.set(None);
        let sent =
            self.workspace
                .calls()
                .call::<calls::DeleteAutomation>(DeleteAutomationPayload {
                    automation_id: automation_id.to_owned(),
                    command_id: command_id(),
                    ..Default::default()
                });
        let (reads, project_id) = (self.workspace.reads().clone(), self.project_id.clone());
        let (gone, error, id) = (
            self.gone.clone(),
            self.error.clone(),
            automation_id.to_owned(),
        );
        self.error.scope().detach(async move {
            match sent.await {
                Ok(()) => read_again(&reads, &project_id, None),
                Err(failure) => {
                    gone.back(&id);
                    error.set(Some(failure.words()));
                }
            }
        });
    }
}

/* ---- one automation ---- */

#[derive(Default)]
struct One {
    error: Option<String>,
    pending: bool,
    /// A review's choices as the person last made them, held over reads that started before they were kept.
    scope: Option<ReviewOptions>,
}

/// One automation, as its page shows and changes it.
pub struct AutomationModel {
    workspace: Rc<Workspace>,
    automation_id: String,
    read: Option<Watch<AutomationSnapshot>>,
    inner: State<One>,
    /// Changes in the order they were made: only the latest failing reads again.
    made: Rc<Cell<u64>>,
    scope_writes: Rc<Cell<u64>>,
}

/// Turned on, as its page and its card in a thread show it at once, until it is read again.
fn turned_on(view: &mut HeardAutomationView) {
    view.state = AutomationState::On;
    view.paused_by = None;
    view.pause_reason = None;
}

fn paused(view: &mut HeardAutomationView) {
    view.state = AutomationState::Paused;
    view.next_at = None;
    view.paused_by = Some(HeardAutomationSummaryPausedBy::Person);
    view.pause_reason = None;
}

impl AutomationModel {
    pub fn new(
        workspace: Rc<Workspace>,
        automation_id: &str,
        scope: &Scope,
    ) -> Rc<AutomationModel> {
        let told = scope.clone();
        let may = workspace
            .calls()
            .can_call(<calls::GetAutomation as Call>::RULES.tag);
        let read = may.then(|| {
            workspace
                .reads()
                .watch(&keys::automation(automation_id), true, move || {
                    told.changed()
                })
        });
        Rc::new(AutomationModel {
            read,
            automation_id: automation_id.to_owned(),
            inner: State::new(One::default(), scope),
            made: Rc::default(),
            scope_writes: Rc::default(),
            workspace,
        })
    }

    pub fn id(&self) -> &str {
        &self.automation_id
    }

    pub fn set_shown(&self, shown: bool) {
        if let Some(read) = &self.read {
            read.set_shown(shown);
        }
    }

    /// None until it is read.
    pub fn view(&self) -> Option<HeardAutomationView> {
        let mut view = self.read.as_ref()?.data()?.automation.clone();
        if let Some(scope) = self.inner.get().scope
            && is_review(&view.definition.work)
        {
            view.definition.work = review_work(scope);
        }
        Some(view)
    }

    pub fn error(&self) -> Option<String> {
        self.inner
            .get()
            .error
            .clone()
            .or_else(|| Some(self.read.as_ref()?.failed()?.words()))
    }

    /// Something asked of it is on its way.
    pub fn pending(&self) -> bool {
        self.inner.get().pending
    }

    /// Shows a change at once, as the window keeps the automation.
    fn show(&self, change: impl FnOnce(&mut HeardAutomationView)) {
        let key = keys::automation(&self.automation_id).key;
        self.workspace
            .reads()
            .set::<AutomationSnapshot>(&key, |was| {
                let mut now = was?.clone();
                change(&mut now.automation);
                Some(now)
            });
    }

    /// Sends it, then does `then` where it was kept. What it changes is read again as the feed says it changed; one that
    /// couldn't be done, and is still the latest, says why, and reads again what the runtime kept: the page and the tab.
    fn send(&self, sent: BoxedLocal<Result<(), Failed>>, then: Option<BoxedLocal<()>>) {
        let at = self.made.get() + 1;
        self.made.set(at);
        self.inner.update(|inner| {
            inner.error = None;
            inner.pending = true;
        });
        let (inner, made) = (self.inner.clone(), self.made.clone());
        let (reads, id) = (self.workspace.reads().clone(), self.automation_id.clone());
        self.inner.scope().detach(async move {
            let answer = sent.await;
            let latest = made.get() == at;
            if latest {
                inner.update(|inner| {
                    inner.pending = false;
                    inner.error = answer.as_ref().err().map(Failed::words);
                });
            }
            if latest && answer.is_err() {
                let key = keys::automation(&id).key;
                match reads.get::<AutomationSnapshot>(&key) {
                    Some(read) => read_again(&reads, &read.automation.project_id, Some(&id)),
                    None => reads.read_over(&key, Lane::Immediate),
                }
            }
            if let Some(then) = then {
                then.await;
            }
        });
    }

    /// The whole of what it is, changed: its name, prompt, schedule, lead, work or limits. On a schedule this window
    /// doesn't know nothing of it is, as it would send another in its place.
    pub fn change(&self, definition: HeardAutomationDefinition) {
        let Some(known) = known_definition(&definition) else {
            return;
        };
        let options = review_options(&definition.work);
        let was = self
            .view()
            .map(|view| review_options(&view.definition.work))
            .unwrap_or_default();
        let chosen = self.inner.get().scope.is_some() || options != was;
        let write = self.scope_writes.get() + 1;
        self.scope_writes.set(write);
        if chosen {
            self.inner.update(|inner| inner.scope = Some(options));
        }
        self.show(|view| {
            view.name.clone_from(&definition.name);
            view.prompt.clone_from(&definition.prompt);
            view.schedule = definition.schedule.clone();
            view.work = match is_review(&definition.work) {
                true => HeardAutomationSummaryWork::Review,
                false => HeardAutomationSummaryWork::Task,
            };
            view.definition = definition;
        });
        let sent =
            self.workspace
                .calls()
                .call::<calls::ChangeAutomation>(ChangeAutomationPayload {
                    automation_id: self.automation_id.clone(),
                    command_id: command_id(),
                    definition: known,
                    extra: Default::default(),
                });
        let then: Option<BoxedLocal<()>> = chosen.then(|| {
            let (reads, inner) = (self.workspace.reads().clone(), self.inner.clone());
            let (writes, read) = (
                self.scope_writes.clone(),
                keys::automation(&self.automation_id),
            );
            Box::pin(async move {
                if writes.get() != write {
                    return;
                }
                // Held until a read begun after it was kept has landed.
                reads.read_over(&read.key, Lane::Immediate);
                let _ = reads.fetch(&read, Lane::Immediate).await;
                if writes.get() == write {
                    inner.update(|inner| inner.scope = None);
                }
            }) as BoxedLocal<()>
        });
        self.send(sent, then);
    }

    /// The revision its page shows: one the coordinator changed since is refused, and read again.
    fn revision(&self) -> Option<i64> {
        self.view()?.revision
    }

    pub fn turn_on(&self) {
        let revision = self.revision();
        self.show(turned_on);
        let sent =
            self.workspace
                .calls()
                .call::<calls::TurnOnAutomation>(TurnOnAutomationPayload {
                    automation_id: self.automation_id.clone(),
                    command_id: command_id(),
                    revision,
                    ..Default::default()
                });
        self.send(sent, None);
    }

    pub fn pause(&self) {
        self.show(paused);
        let sent = self
            .workspace
            .calls()
            .call::<calls::PauseAutomation>(PauseAutomationPayload {
                automation_id: self.automation_id.clone(),
                command_id: command_id(),
                ..Default::default()
            });
        self.send(sent, None);
    }

    /// Runs it once, now: busy from the press, the run shows once the runtime has started it.
    pub fn run_now(&self) {
        let sent =
            self.workspace
                .calls()
                .call::<calls::RunAutomationNow>(RunAutomationNowPayload {
                    automation_id: self.automation_id.clone(),
                    command_id: command_id(),
                    revision: self.revision(),
                    ..Default::default()
                });
        self.send(sent, None);
    }

    pub fn set_posts_reviews(&self, on: bool) {
        self.show(|view| view.posts_reviews = on);
        let sent = self
            .workspace
            .calls()
            .call::<calls::SetAutomationPostsReviews>(SetAutomationPostsReviewsPayload {
                automation_id: self.automation_id.clone(),
                command_id: command_id(),
                on,
                ..Default::default()
            });
        self.send(sent, None);
    }
}

/* ---- a new one ---- */

/// What a new automation starts as: blank, the person's usual lead, every weekday at 9:00, its task ending on this
/// computer, with every limit's default.
pub fn blank_definition(lead: AutomationStep, zone: Option<&str>) -> HeardAutomationDefinition {
    let system = TimeZone::system();
    HeardAutomationDefinition {
        name: String::new(),
        prompt: String::new(),
        schedule: first_schedule(),
        zone: zone
            .or_else(|| system.iana_name())
            .unwrap_or("UTC")
            .to_owned(),
        lead,
        work: first_work(),
        allow_everything: true,
        minutes: DEFAULT_MINUTES,
        late: AutomationLate::Once,
        extra: Default::default(),
    }
}

/// A new one from a starter: its name, prompt, schedule and what it ends in; the rest as a blank one's.
pub fn starter_definition(lead: AutomationStep, starter: &Starter) -> HeardAutomationDefinition {
    HeardAutomationDefinition {
        name: starter.name.to_owned(),
        prompt: starter.prompt.to_owned(),
        schedule: starter.schedule.clone(),
        work: starter.work.clone(),
        ..blank_definition(lead, None)
    }
}

struct Draft {
    definition: HeardAutomationDefinition,
    error: Option<String>,
    pending: bool,
    /// It was asked for with nothing to do: said under its prompt until there is.
    missing: bool,
}

/// A new automation, a draft in the window until it is made.
pub struct NewAutomationModel {
    workspace: Rc<Workspace>,
    project_id: String,
    inner: State<Draft>,
}

impl NewAutomationModel {
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: &str,
        lead: AutomationStep,
        starter: Option<&Starter>,
        scope: &Scope,
    ) -> Rc<NewAutomationModel> {
        let definition = match starter {
            Some(starter) => starter_definition(lead, starter),
            None => blank_definition(lead, None),
        };
        Rc::new(NewAutomationModel {
            workspace,
            project_id: project_id.to_owned(),
            inner: State::new(
                Draft {
                    definition,
                    error: None,
                    pending: false,
                    missing: false,
                },
                scope,
            ),
        })
    }

    pub fn definition(&self) -> HeardAutomationDefinition {
        self.inner.get().definition.clone()
    }

    pub fn change(&self, definition: HeardAutomationDefinition) {
        self.inner.update(|inner| {
            if !definition.prompt.trim().is_empty() {
                inner.missing = false;
            }
            inner.definition = definition;
        });
    }

    /// Whether it says what each run does, said under its prompt where it doesn't.
    pub fn check(&self) -> bool {
        let said = !self.inner.get().definition.prompt.trim().is_empty();
        self.inner.update(|inner| inner.missing = !said);
        said
    }

    pub fn missing(&self) -> bool {
        self.inner.get().missing
    }

    pub fn error(&self) -> Option<String> {
        self.inner.get().error.clone()
    }

    pub fn pending(&self) -> bool {
        self.inner.get().pending
    }

    /// Makes it, on or proposed: kept, off until it is turned on, and tried once from its page. `made` opens its page,
    /// which only the answer names: until then the form stays, busy, so a refusal lands in it.
    pub fn make(&self, on: bool, made: impl FnOnce(String) + 'static) {
        let Some(definition) = known_definition(&self.definition()) else {
            return;
        };
        self.inner.update(|inner| {
            inner.error = None;
            inner.pending = true;
        });
        let definition = AutomationDefinition {
            name: definition.name.trim().to_owned(),
            ..definition
        };
        let sent = self
            .workspace
            .calls()
            .call::<calls::MakeAutomation>(MakeAutomationPayload {
                command_id: command_id(),
                definition,
                on: Some(on),
                project_id: self.project_id.clone(),
                extra: Default::default(),
            });
        let (inner, reads) = (self.inner.clone(), self.workspace.reads().clone());
        let project_id = self.project_id.clone();
        self.inner.scope().detach(async move {
            let answer = sent.await;
            inner.update(|inner| {
                inner.pending = false;
                inner.error = answer.as_ref().err().map(Failed::words);
            });
            read_again(&reads, &project_id, None);
            if let Ok(answer) = answer {
                made(answer.automation_id);
            }
        });
    }
}
