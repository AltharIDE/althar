//! A project's Automations room (the renderer's `AutomationsView.tsx`): the tab, with its automations as cards, or, opened
//! from it, one automation as its own page, which is how it is changed; or a new one, blank or from one of the starters
//! the tab offers while there are none, which saving it or turning it on makes. Where they run is said while Althar doesn't
//! open at login, with the way to have it so, where the system can.

use std::rc::Rc;
use std::time::Duration;

use althar_client::reads::Watch;
use althar_client::reads::keys;
use althar_client::{HERE, Workspace};
use althar_contract::{
    AgentStatus, AutomationDefinition, AutomationLate, AutomationState, AutomationStep,
    AutomationWork, HeardAutomationDefinition, HeardAutomationSummary, PlanStepKey, Status,
    ThreadItem,
};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::IconName;
use althar_kit::foundations::vocabulary::AutomationRunState as KitRun;
use althar_kit::primitives::{Problem, SelectOption};
use althar_kit_coordinator::AutomationStage;
use althar_kit_screens::automations::{
    AutomationLimit, AutomationPage, AutomationPageProps, AutomationRunMark, AutomationStarter,
    AutomationTile, AutomationTone, AutomationTrigger, Automations, AutomationsProps, LimitKind,
    RunRow, StatusTone,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement as _, IntoElement, Render, SharedString,
    Styled as _, Task, Window, div,
};
use jiff::ZonedDateTime;

use super::card_of::{CardOf, Offers, OnDefinition, OnUnfinished};
use super::model::{
    AutomationModel, AutomationsModel, NewAutomationModel, new_definition, usual_lead,
};
use super::schedule::{Left, Subject, When, heard, known_definition};
use super::words::{
    Dot, ReviewOptions, RunMark, RunState, Stands, Tone, active_run, ends_in_pull_request,
    in_order, limit_words, mark_of, minute_choices, paused_itself, review_options, review_work,
    standing_of, starters,
};
use crate::behind;
use crate::data::models::{Models, Watching};
use crate::features::project::talk_view::TalkScreen;
use crate::features::workspaces::holds_view::{Holds, Part, Unshown};
use crate::features::workspaces::updating::LAST_WITHOUT_PROJECT_SETTINGS;
use crate::model::{Scope, State};
use crate::navigation::Place;
use crate::shared::models::agents::can_pick;
use crate::shared::models::browser::Browsing;
use crate::shared::window::pending_view::part_pending;
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::shared::words::workspace_name;
use crate::shared::words::{Platform, device, platform};
use crate::state::Saved;
use crate::views::Goes;
use crate::views::live::{Live, scope};

pub(super) static STYLES: Module =
    Module::new("renderer/features/automations/Automations.module.css");

/// What the tab says of when each runs next moves on with the clock, a minute at a time.
const MINUTE: Duration = Duration::from_secs(60);

/// What is open in place of the tab.
#[derive(Clone)]
enum Open {
    /// A new one, and whether it was asked for with no prompt.
    New(Rc<NewAutomationModel>, State<bool>),
    One(Rc<AutomationModel>),
}

/// Whether when an automation runs is half written on its card, and whether it was asked to run so: what would run it as
/// it is kept asks for the rest first.
#[derive(Clone, Copy, Default, PartialEq)]
struct Written {
    unfinished: bool,
    asked: bool,
}

/// The automations of a project, kept while its screen is.
pub struct AutomationsScreen {
    workspace: Rc<Workspace>,
    /// The workspace, by name.
    home: String,
    project_id: String,
    project: String,
    goes: Goes,
    saved: Saved,
    /// Every model, behind the pickers of the automation that is open.
    browsing: Browsing,
    /// Kept by the room, not its tab: one deleted from its page is gone from the tab it goes back to, and a failure is said
    /// there.
    model: Rc<AutomationsModel>,
    preferences: PreferencesModel,
    status: Watch<Status>,
    models: Models,
    watching: Option<Watching>,
    open: Option<Open>,
    /// The coordinator's conversation: the lead its latest plan went to starts a new one.
    talk: Option<Entity<TalkScreen>>,
    /// One just made, and the page that made it: opened as it is next drawn.
    made: State<Option<(usize, String)>>,
    /// Each page opened has parts of its own, so a new one is blank again.
    opened: usize,
    /// When it runs, as the card of the one open has it.
    written: State<Written>,
    /// What each start of that card was left on.
    left: Left,
    shown: bool,
    scope: Scope,
    _telling: Task<()>,
    _ticking: Option<Task<()>>,
}

impl AutomationsScreen {
    /// `elsewhere`: the workspace, by name, where the window is on another computer's.
    pub fn new(
        project_id: &str,
        live: &Entity<Live>,
        preferences: &Rc<PreferenceStore>,
        goes: Goes,
        saved: Saved,
        elsewhere: Option<&str>,
        cx: &mut Context<AutomationsScreen>,
    ) -> AutomationsScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, _telling) = scope(&workspace, cx);
        let told = scope.clone();
        AutomationsScreen {
            model: AutomationsModel::new(workspace.clone(), project_id, &scope),
            home: workspace_name(workspace.id != HERE, elsewhere).title,
            preferences: PreferencesModel::new(preferences, &scope),
            status: workspace
                .reads()
                .watch(&keys::status(), false, move || told.changed()),
            models: Models::of(&workspace),
            watching: None,
            project_id: project_id.to_owned(),
            project: String::new(),
            open: None,
            talk: None,
            made: State::new(None, &scope),
            opened: 0,
            written: State::new(Written::default(), &scope),
            left: Left::default(),
            shown: false,
            goes,
            browsing: Browsing::new(&workspace, &saved, &scope),
            saved,
            scope,
            workspace,
            _telling,
            _ticking: None,
        }
    }

    /// The project's name, as the cards say it, and its coordinator's conversation, once it is made.
    pub fn follow(&mut self, project: &str, talk: Option<&Entity<TalkScreen>>) {
        project.clone_into(&mut self.project);
        self.talk = talk.cloned();
    }

    /// It shows, or no longer does. Its list is read either way, as the project's header says one needs the person.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<AutomationsScreen>) {
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        self.status.set_shown(shown);
        self.watching = shown.then(|| {
            let scope = self.scope.clone();
            self.models.watch(move || scope.changed())
        });
        if let Some(Open::One(one)) = &self.open {
            one.set_shown(shown);
        }
        self._ticking = shown.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(MINUTE).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        });
        cx.notify();
    }

    /// The project shows, or no longer does.
    pub fn set_read(&self, read: bool) {
        self.model.set_shown(read);
    }

    /// One of them paused itself: the violet dot by the room's name.
    pub fn needs_you(&self) -> bool {
        self.model.needs_you()
    }

    /// The agents a lead or reviewer can be.
    fn agents(&self) -> Vec<AgentStatus> {
        self.status
            .data()
            .map(|status| {
                status
                    .agents
                    .iter()
                    .filter(|agent| can_pick(agent))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Who leads a new one's runs, to begin with.
    fn lead(&self, cx: &Context<AutomationsScreen>) -> AutomationStep {
        let items = self.talk.as_ref().map(|talk| talk.read(cx).model().items());
        let planned: Vec<AutomationStep> = items
            .iter()
            .flat_map(|items| items.iter())
            .filter_map(|item| match item {
                ThreadItem::TaskItem(item) => item.content.plan.as_ref(),
                _ => None,
            })
            .filter_map(|plan| {
                let step = plan
                    .steps
                    .iter()
                    .find(|step| step.key == PlanStepKey::Implement)?;
                Some(AutomationStep {
                    agent_id: step.agent_id.clone(),
                    model: step.model.clone(),
                    effort: Some(step.effort.clone().flatten()),
                    extra: Default::default(),
                })
            })
            .collect();
        usual_lead(&planned, &self.agents())
    }

    /// Opens a new one, blank or from the starter named.
    pub fn open_new(&mut self, starter: Option<&str>, cx: &mut Context<AutomationsScreen>) {
        let all = starters();
        let starter = all.iter().find(|one| Some(one.id) == starter);
        let definition = new_definition(self.lead(cx), starter, None);
        let model = NewAutomationModel::new(
            self.workspace.clone(),
            &self.project_id,
            definition,
            &self.scope,
        );
        self.show(Some(Open::New(model, State::new(false, &self.scope))), cx);
    }

    /// Opens one as its own page.
    pub fn open(&mut self, automation_id: &str, cx: &mut Context<AutomationsScreen>) {
        // An address names a new one so.
        if automation_id == "new" {
            return self.open_new(None, cx);
        }
        let one = AutomationModel::new(self.workspace.clone(), automation_id, &self.scope);
        self.show(Some(Open::One(one)), cx);
    }

    /// The one open, as an address names it: by its id, or `new`.
    pub fn asked(&self) -> Option<String> {
        self.open.as_ref().map(|open| match open {
            Open::New(..) => "new".to_owned(),
            Open::One(one) => one.id().to_owned(),
        })
    }

    /// Which page of them it is, of those opened here: another keeps nothing half written on the one before.
    pub fn opened(&self) -> usize {
        self.opened
    }

    /// What an address asks: one by its id, or a new one. The one open already stays, with what is half written on it.
    pub fn visit(&mut self, automation: &str, cx: &mut Context<AutomationsScreen>) {
        if self.asked().as_deref() != Some(automation) {
            self.open(automation, cx);
        }
    }

    fn show(&mut self, open: Option<Open>, cx: &mut Context<AutomationsScreen>) {
        self.open = open;
        self.opened += 1;
        self.written = State::new(Written::default(), &self.scope);
        self.left = Left::default();
        cx.notify();
    }

    /* ---- the tab ---- */

    fn tab(&self, now: &ZonedDateTime, cx: &Context<AutomationsScreen>) -> AnyElement {
        let t = &words().app.projects.automations_view;
        let Some(all) = self.model.automations() else {
            return waiting(t.reading, self.model.error());
        };
        let all_paused = self.model.all_paused();
        let props = AutomationsProps {
            automations: in_order(&all)
                .into_iter()
                .map(|one| tile_of(one, all_paused, now))
                .collect(),
            starters: starters()
                .into_iter()
                .map(|one| AutomationStarter {
                    id: one.id.into(),
                    name: one.name.into(),
                    prompt: one.prompt.into(),
                    when: one.when.words().into(),
                    trigger: trigger_of(&one.when),
                })
                .collect(),
            all_paused,
            location: (!self.preferences.now().open_at_login).then(|| t.r#where.into()),
            error: self.model.error().map(Into::into),
        };
        let (opens, news) = (cx.entity().downgrade(), cx.entity().downgrade());
        let pauses = self.model.clone();
        let mut tab = Automations::new("automations", props)
            .on_open(move |id, _, cx| {
                let _ = opens.update(cx, |this, cx| this.open(id, cx));
            })
            .on_new(move |starter, _, cx| {
                let _ = news.update(cx, |this, cx| {
                    this.open_new(starter.map(AsRef::as_ref), cx);
                });
            })
            .on_pause_all(move |paused, _, _| pauses.set_all_paused(paused));
        // The system lets Althar open at login: a Mac, and Windows.
        if matches!(platform(), Platform::Mac | Platform::Windows) {
            let preferences = self.preferences.clone();
            tab = tab.on_open_at_login(move |_, _| preferences.set("openAtLogin", true));
        }
        tab.into_any_element()
    }

    /* ---- one, as its page ---- */

    /// Goes back to the tab.
    fn back(cx: &Context<AutomationsScreen>) -> impl Fn(&mut Window, &mut gpui_kit::App) + 'static {
        let me = cx.entity().downgrade();
        move |_, cx| {
            let _ = me.update(cx, |this, cx| this.show(None, cx));
        }
    }

    /// Hears whether when it runs is half written: once it isn't, nothing it lacked is asked for any more.
    fn unfinished(&self) -> OnUnfinished {
        let written = self.written.clone();
        Rc::new(move |unfinished| {
            written.update(|written| {
                written.unfinished = unfinished;
                written.asked &= unfinished;
            });
        })
    }

    /// Whether what its card shows of when it runs is what is kept; where it isn't, each part says what it lacks.
    fn finished(&self) -> impl Fn() -> bool + 'static {
        let written = self.written.clone();
        move || {
            written.update(|written| {
                written.asked = written.unfinished;
                !written.unfinished
            })
        }
    }

    fn part(&self, part: &str) -> SharedString {
        format!("automation-{part}-{}", self.opened).into()
    }

    /// One automation's own page: its card, its limits and its runs, each opening its task.
    fn page(
        &self,
        model: &Rc<AutomationModel>,
        now: &ZonedDateTime,
        cx: &Context<AutomationsScreen>,
    ) -> AnyElement {
        let t = &words().app.projects.automations_view;
        let said = &words().app.projects.automation_words;
        let Some(view) = model.view() else {
            return waiting(t.reading_one, model.error());
        };
        let definition = &view.definition;
        let when = When::from(&definition.schedule);
        let standing = standing_of(
            Stands {
                state: view.state,
                paused_by: view.paused_by,
                all_paused: view.all_paused,
                runs: &view.runs,
                next_at: view.next_at.as_deref(),
                when: &when,
            },
            now,
        );
        // On a schedule this window doesn't know, nothing of it is changed here: each change is the whole definition again.
        let known = known_definition(definition);
        let posts = Posts {
            on: view.posts_reviews,
            set: {
                let model = model.clone();
                Rc::new(move |on| model.set_posts_reviews(on))
            },
        };
        let changes: OnDefinition = {
            let model = model.clone();
            Rc::new(move |definition| model.change(definition))
        };
        let (known_models, agents) = (self.models.known(), self.agents());
        let card = CardOf {
            id: self.part("card"),
            definition,
            was: None,
            project: &self.project,
            next_at: view.next_at.as_deref(),
            from_schedule: view.state == AutomationState::Proposed,
            offers: Offers {
                known: known_models.as_deref().map_or(&[], Vec::as_slice),
                agents: &agents,
                saved: &self.saved,
                browsing: &self.browsing,
            },
            stage: AutomationStage::Kept,
            holds: false,
            writing: false,
            prompt_missing: false,
            prompt_unsent: model.prompt_unsent(),
            busy: false,
            on_change: Some(changes.clone()),
            edits_prompt: true,
            when_asked: self.written.read(|written| written.asked),
            on_unfinished: Some(self.unfinished()),
            left: self.left.clone(),
        }
        .draw();
        let props = AutomationPageProps {
            name: view.name.clone().into(),
            unsent: model.name_unsent().map(Into::into),
            status: standing.status.into(),
            status_tone: dot_of(standing.dot),
            tone: tone_of(standing.tone),
            paused: standing.paused,
            trigger: trigger_of(&when),
            proposed: view.state == AutomationState::Proposed,
            on: view.state == AutomationState::On,
            paused_itself: paused_itself(view.state, view.paused_by)
                .then(|| why(view.pause_reason.as_ref())),
            limits: match &known {
                Some(known) => limits_of(known, &changes, Some(posts)),
                None => limits_said(definition, posts),
            },
            runs: Some(
                view.runs
                    .iter()
                    .map(|run| RunRow {
                        run: mark(mark_of(run, now)),
                        opens: run.task.is_some(),
                    })
                    .collect(),
            ),
            does_note: known.is_none().then(|| said.unknown_schedule_note.into()),
            error: model.error().map(Into::into),
            busy: model.pending(),
            ..AutomationPageProps::default()
        };
        let (switches, runs_now, turns_on) = (model.clone(), model.clone(), model.clone());
        let to_task = {
            let (goes, workspace) = (self.goes.clone(), self.workspace.id.clone());
            Rc::new(move |thread_id: String, cx: &mut gpui_kit::App| {
                goes.go(Place::thread(thread_id).in_workspace(workspace.clone()), cx);
            })
        };
        let (deletes, id) = (cx.entity().downgrade(), view.id.clone());
        let mut page = AutomationPage::new(self.part("page"), props, card)
            .on_switch(move |on, _, _| {
                if on {
                    switches.turn_on();
                } else {
                    switches.pause();
                }
            })
            .check({
                let finished = self.finished();
                move |_| finished()
            })
            .on_run_now(move |_, _| runs_now.run_now())
            .on_turn_on(move |_, _| turns_on.turn_on())
            // Gone, and back on the tab, at once: where it couldn't be, the tab says why.
            .on_delete(move |_, cx| {
                let _ = deletes.update(cx, |this, cx| {
                    this.model.remove(&id);
                    this.show(None, cx);
                });
            })
            .on_back(AutomationsScreen::back(cx));
        if let Some(task) = active_run(&view.runs).and_then(|run| run.task.as_ref()) {
            let (opens, thread_id) = (to_task.clone(), task.thread_id.clone());
            page = page.on_open_current_run(move |_, cx| opens(thread_id.clone(), cx));
        }
        if let Some(known) = known {
            page = page.on_rename(move |name, _, _| {
                changes(AutomationDefinition {
                    name: name.to_string(),
                    ..known.clone()
                });
            });
        }
        let threads: Vec<(String, String)> = view
            .runs
            .iter()
            .filter_map(|run| Some((run.id.clone(), run.task.as_ref()?.thread_id.clone())))
            .collect();
        page.on_open_run(move |id, _, cx| {
            if let Some((_, thread_id)) = threads.iter().find(|(run, _)| *run == id.as_ref()) {
                to_task(thread_id.clone(), cx);
            }
        })
        .into_any_element()
    }

    /// A new one, blank or from a starter: its name and prompt to write, every other choice at its default; saving it, off,
    /// or turning it on makes it, and opens its page. What it is missing is said under its field.
    fn new_page(
        &self,
        model: &Rc<NewAutomationModel>,
        missing: &State<bool>,
        cx: &Context<AutomationsScreen>,
    ) -> AnyElement {
        let said = &words().app.projects.automation_words;
        let definition = model.definition();
        let when = heard(&definition).map_or(When::Unknown, |heard| When::from(&heard.schedule));
        let changes: OnDefinition = {
            let (model, missing) = (model.clone(), missing.clone());
            Rc::new(move |definition: AutomationDefinition| {
                if !definition.prompt.trim().is_empty() {
                    missing.set(false);
                }
                model.change(definition);
            })
        };
        let (known_models, agents) = (self.models.known(), self.agents());
        let Some(shown) = heard(&definition) else {
            return div().into_any_element();
        };
        let card = CardOf {
            id: self.part("card"),
            definition: &shown,
            was: None,
            project: &self.project,
            next_at: None,
            from_schedule: true,
            offers: Offers {
                known: known_models.as_deref().map_or(&[], Vec::as_slice),
                agents: &agents,
                saved: &self.saved,
                browsing: &self.browsing,
            },
            stage: AutomationStage::Kept,
            holds: false,
            writing: true,
            prompt_missing: missing.cloned(),
            prompt_unsent: None,
            busy: false,
            on_change: Some(changes.clone()),
            edits_prompt: true,
            when_asked: self.written.read(|written| written.asked),
            on_unfinished: Some(self.unfinished()),
            left: self.left.clone(),
        }
        .draw();
        let props = AutomationPageProps {
            name: definition.name.clone().into(),
            making: true,
            status: said.proposed.into(),
            trigger: trigger_of(&when),
            proposed: true,
            limits: limits_of(&definition, &changes, None),
            error: model.error().map(Into::into),
            busy: model.pending(),
            ..AutomationPageProps::default()
        };
        // Its page opens by the id it is made under, which only the answer names. The form stays, busy, so a refusal lands
        // in it; put away before the answer, the tab has it instead.
        let making = |on: bool| {
            let (model, made) = (model.clone(), self.made.clone());
            let opened = self.opened;
            move |_: &mut Window, _: &mut gpui_kit::App| {
                let made = made.clone();
                model.make(on, move |id| made.set(Some((opened, id))));
            }
        };
        let (checked, missing, finished) = (model.clone(), missing.clone(), self.finished());
        let naming = definition;
        AutomationPage::new(self.part("page"), props, card)
            .on_name_change(move |name, _, _| {
                changes(AutomationDefinition {
                    name: name.to_string(),
                    ..naming.clone()
                });
            })
            .on_save(making(false))
            .on_turn_on(making(true))
            .check(move |_| {
                let said = !checked.definition().prompt.trim().is_empty();
                missing.set(!said);
                let finished = finished();
                said && finished
            })
            .on_back(AutomationsScreen::back(cx))
            .into_any_element()
    }
}

impl Render for AutomationsScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<AutomationsScreen>) -> impl IntoElement {
        // Made: its page, where the one that made it is still open.
        if let Some((opened, id)) = self.made.update(Option::take)
            && opened == self.opened
        {
            self.open(&id, cx);
        }
        // Deleted, here or by the coordinator, it is gone from the tab too.
        if let Some(Open::One(one)) = &self.open
            && one
                .view()
                .is_some_and(|view| view.state == AutomationState::Deleted)
        {
            self.show(None, cx);
        }
        let now = ZonedDateTime::now();
        let room = match self.open.clone() {
            None => self.tab(&now, cx),
            Some(Open::New(model, missing)) => self.new_page(&model, &missing, cx),
            Some(Open::One(model)) => self.page(&model, &now, cx),
        };
        let holds = Holds::of(&self.workspace, self.home.clone());
        let shown = el(&STYLES, "room").on(div().id("automations-room").flex().flex_col());
        let shown = (holds.part(held_part(&holds), move || vec![room.into_any_element()]))
            .into_iter()
            .fold(shown, El::element);
        match self.browsing.over("automations-models") {
            Some(every) => shown.element(every),
            None => shown,
        }
    }
}

/// The automations as another computer's workspace lets this window have them.
fn held_part(holds: &Holds) -> Part {
    let t = &words().app.projects.automations_view;
    let far = &words().app.connections.workspace_holds;
    Part {
        id: "held-automations",
        reads: &["GetAutomations", "GetAutomation"],
        changes: &[
            "MakeAutomation",
            "ChangeAutomation",
            "PauseAutomation",
            "DeleteAutomation",
        ],
        unshown: Unshown {
            icon: IconName::Automation,
            title: t.unshown_title(holds.name()),
            line: t.unshown_line(&far.far("them")),
        },
        behind: behind!(shown, holds.name(), LAST_WITHOUT_PROJECT_SETTINGS),
    }
}

/* ---- as the kit draws them ---- */

fn waiting(label: &'static str, error: Option<String>) -> AnyElement {
    match error {
        Some(error) => el(&STYLES, "failure")
            .element(Problem::new("automations-failure", error))
            .into_any_element(),
        None => el(&STYLES, "pending")
            .element(part_pending("automations-pending", label))
            .into_any_element(),
    }
}

fn trigger_of(when: &When) -> AutomationTrigger {
    match when.trigger() {
        None => AutomationTrigger::Time,
        Some(Subject::PullRequest) => AutomationTrigger::PullRequests,
        Some(Subject::Branch) => AutomationTrigger::Branch,
        Some(Subject::Issue) => AutomationTrigger::Issues,
    }
}

fn tone_of(tone: Tone) -> AutomationTone {
    match tone {
        Tone::Yours => AutomationTone::Yours,
        Tone::Paused => AutomationTone::Paused,
        Tone::Live => AutomationTone::Live,
        Tone::Quiet => AutomationTone::Quiet,
    }
}

fn dot_of(dot: Dot) -> StatusTone {
    match dot {
        Dot::On => StatusTone::On,
        Dot::Off => StatusTone::Off,
        Dot::Yours => StatusTone::Yours,
    }
}

fn mark(run: RunMark) -> AutomationRunMark {
    AutomationRunMark {
        id: run.id.into(),
        state: match run.state {
            RunState::NeedsYou => KitRun::NeedsYou,
            RunState::Of(state) => KitRun::ALL
                .into_iter()
                .find(|one| one.as_str() == state.as_str())
                .unwrap_or(KitRun::Starting),
        },
        at: run.at.into(),
        words: run.words.into(),
    }
}

/// Why it paused itself: as the runtime says it, or that it did.
fn why(reason: Option<&String>) -> SharedString {
    reason.cloned().map_or_else(
        || words().app.projects.automations_view.why.into(),
        Into::into,
    )
}

/// One automation as its card on the tab.
fn tile_of(one: &HeardAutomationSummary, all_paused: bool, now: &ZonedDateTime) -> AutomationTile {
    let when = When::from(&one.schedule);
    let standing = standing_of(
        Stands {
            state: one.state,
            paused_by: one.paused_by,
            all_paused,
            runs: &one.latest,
            next_at: one.next_at.as_deref(),
            when: &when,
        },
        now,
    );
    AutomationTile {
        id: one.id.clone().into(),
        name: one.name.clone().into(),
        when: when.words().into(),
        trigger: trigger_of(&when),
        standing: standing.words.into(),
        tone: tone_of(standing.tone),
        paused: standing.paused,
        prompt: one.prompt.clone().into(),
        why: paused_itself(one.state, one.paused_by).then(|| why(one.pause_reason.as_ref())),
        runs: one
            .latest
            .iter()
            .map(|run| mark(mark_of(run, now)))
            .collect(),
    }
}

/* ---- its limits ---- */

/// Whether its reviews post themselves, and the way to say so.
struct Posts {
    on: bool,
    set: Rc<dyn Fn(bool)>,
}

fn switch(
    id: &'static str,
    title: &'static str,
    note: Option<&'static str>,
    on: bool,
    set: impl Fn(bool) + 'static,
) -> AutomationLimit {
    AutomationLimit {
        id: id.into(),
        title: title.into(),
        note: note.map(Into::into),
        kind: LimitKind::Switch {
            on,
            on_change: Rc::new(move |on, _, _| set(on)),
        },
    }
}

fn select(
    id: &'static str,
    title: impl Into<SharedString>,
    note: Option<&'static str>,
    value: impl Into<SharedString>,
    options: Vec<(String, String)>,
    set: impl Fn(&str) + 'static,
) -> AutomationLimit {
    AutomationLimit {
        id: id.into(),
        title: title.into(),
        note: note.map(Into::into),
        kind: LimitKind::Select {
            value: value.into(),
            options: options
                .into_iter()
                .map(|(value, label)| SelectOption {
                    value: value.into(),
                    label: label.into(),
                    disabled: false,
                })
                .collect(),
            on_change: Rc::new(move |value, _, _| set(&value)),
        },
    }
}

fn said(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    words: impl Into<SharedString>,
) -> AutomationLimit {
    AutomationLimit {
        id: id.into(),
        title: title.into(),
        note: None,
        kind: LimitKind::Words(words.into()),
    }
}

/// Its reviews posting themselves: a switch of its own, not a change to its definition.
fn posts_limit(posts: Posts) -> AutomationLimit {
    let t = &words().app.projects.automation_words;
    let set = posts.set;
    switch(
        "posts",
        t.posts_reviews,
        Some(t.posts_reviews_note),
        posts.on,
        move |on| set(on),
    )
}

/// Its limits, as its page shows them: each change is the whole definition again; its reviews posting themselves only once
/// it is made.
fn limits_of(
    definition: &AutomationDefinition,
    change: &OnDefinition,
    posts: Option<Posts>,
) -> Vec<AutomationLimit> {
    let t = &words().app.projects.automation_words;
    let when = heard(definition).map_or(When::Unknown, |heard| When::from(&heard.schedule));
    let reviews = matches!(definition.work, AutomationWork::Review(_));
    // One change to it, sent as the whole of it.
    let with = |change_it: fn(&mut AutomationDefinition, &str)| {
        let (definition, change) = (definition.clone(), change.clone());
        move |value: &str| {
            let mut next = definition.clone();
            change_it(&mut next, value);
            change(next);
        }
    };
    let when_on = |change_it: fn(&mut AutomationDefinition, bool)| {
        let (definition, change) = (definition.clone(), change.clone());
        move |on: bool| {
            let mut next = definition.clone();
            change_it(&mut next, on);
            change(next);
        }
    };
    let pair = |value: &str, label: &str| (value.to_owned(), label.to_owned());
    let mut limits = Vec::new();
    // Which pull requests a review takes, and again on new pushes, only at a time or as each opens.
    if reviews && when.scoped() {
        let options = review_options(&definition.work);
        limits.push(select(
            "reviewScope",
            t.review_scope,
            None,
            if options.requested {
                "requested"
            } else {
                "all"
            },
            vec![
                pair("all", t.review_every),
                pair("requested", t.review_requested),
            ],
            with(|next, value| {
                next.work = review_work(ReviewOptions {
                    requested: value == "requested",
                    ..review_options(&next.work)
                });
            }),
        ));
        limits.push(switch(
            "newPushes",
            t.new_pushes,
            None,
            options.pushes,
            when_on(|next, pushes| {
                next.work = review_work(ReviewOptions {
                    pushes,
                    ..review_options(&next.work)
                });
            }),
        ));
    }
    limits.push(switch(
        "allow",
        t.allow_everything,
        Some(t.allow_everything_note),
        definition.allow_everything,
        when_on(|next, on| next.allow_everything = on),
    ));
    if let Some(posts) = posts.filter(|_| reviews) {
        limits.push(posts_limit(posts));
    }
    limits.push(select(
        "minutes",
        t.stops_after,
        None,
        definition.minutes.to_string(),
        minute_choices(definition.minutes),
        with(|next, value| {
            if let Ok(minutes) = value.parse() {
                next.minutes = minutes;
            }
        }),
    ));
    // One that runs as something happens finds what happened while the computer slept once it wakes: nothing to choose.
    if !when.comes_in() {
        limits.push(select(
            "late",
            t.asleep(device().the),
            Some(t.asleep_note),
            definition.late.as_str(),
            vec![pair("once", t.late_once), pair("skip", t.late_skip)],
            with(|next, value| {
                next.late = if value == "skip" {
                    AutomationLate::Skip
                } else {
                    AutomationLate::Once
                };
            }),
        ));
    }
    limits.push(said("places", t.places, t.places_words));
    limits.push(said("fails", t.fails, t.fails_words));
    if ends_in_pull_request(&definition.work) {
        limits.push(said("pullRequests", t.pull_requests, t.pull_requests_words));
    }
    limits
}

/// Its limits where none of them can be changed here, on a schedule this window doesn't know: each said as the card's
/// foldout says it, and its reviews posting themselves, which still can, right after Allow everything as above.
fn limits_said(definition: &HeardAutomationDefinition, posts: Posts) -> Vec<AutomationLimit> {
    let t = &words().app.projects.automation_words;
    let mut posts = matches!(definition.work, AutomationWork::Review(_)).then_some(posts);
    let mut limits = Vec::new();
    for (title, words) in limit_words(definition) {
        let allows = title == t.allow_everything;
        limits.push(said(title.clone(), title, words));
        if let Some(posts) = posts.take_if(|_| allows) {
            limits.push(posts_limit(posts));
        }
    }
    limits
}
