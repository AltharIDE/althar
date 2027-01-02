//! A session taking its thread over (`activate` and `discard`, packages/runtime/src/sessions/sessionConnections.ts): its
//! row says it is active before anything is given it, and from then on it is supervised, so whatever ends it is recorded.
//! One that fails before that is let go of here, with nothing left running.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::connection::{Session, SessionEvent};
use althar_agents::registry::{Agent, LaunchSpec, StartingAt};
use althar_agents::servers::skills_in;
use althar_agents::system::Variables;
use althar_domain::ProviderSessionState;
use althar_kit::background::{Latch, Listening, Queue, Scope};
use althar_kit::js::date_parse;
use althar_record::json::Json;
use althar_record::{Writing, fields, set, sql};
use althar_rt_place::policy::permissions::{Reach, move_session};
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::items::At;
use althar_rt_store::items::recorder::{
    BetweenTurns, ContextTrail, Place, QUIET, Recorder, TOOL_GATHER, Writes,
};
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane};

use super::Core;
use super::calls::StartCall;
use super::connecting::{Connected, Connecting};
use super::errors::{STOPPED_STARTING, SessionError, SessionFailed};
use super::handing::UnderWay;
use super::keeping::{Keeper, process_gone};
use super::running::{Aside, Now, Running, Spent, StopRequest};
use crate::briefs::{AsideState, aside_state};
use crate::state::options::option_value;
use crate::state::thread::{Brief, Starting, ThreadContext};
use crate::state::words::{skills_said, up_front_said};

/// What a session takes its thread over with.
#[derive(Default)]
pub(super) struct Taking {
    pub brief: Brief,
    /// Input an earlier session already dispatched, or that is held for the person.
    pub blocked: Option<HashSet<String>>,
    /// What says it is under way: over in one step with the thread being its, and with who was picked to lead it from its first
    /// turn meanwhile.
    pub handing: Option<UnderWay>,
}

/// What a session's row says once it takes its thread.
struct Active {
    external_id: String,
    model: Option<String>,
    effort: Option<String>,
    mode: String,
    config: String,
    /// The skills it was given, fixed for the session: each by id and the version's tree hash (ADR-008).
    skills: Option<Json>,
}

impl Active {
    fn of(connected: &Connected) -> Self {
        let agent = &connected.connecting.agent;
        let session = &connected.session;
        let (options, mode) = (session.options(), session.mode());
        let on = |id| option_value(&options, id).map(str::to_owned);
        let given = connected.holds.skills.given();
        Self {
            external_id: session.id().to_owned(),
            model: on(Some(agent.options.model.as_str())),
            effort: on(agent.options.effort.as_deref()),
            config: serde_json::json!({
                "mode": mode, "agent": connected.holds.connection.info(), "options": options,
            })
            .to_string(),
            mode,
            skills: given.map(|given| {
                let each = given.given.iter().map(|skill| {
                    fields! { "id" => skill.id.clone(), "treeHash" => skill.tree_hash.clone() }
                });
                Json::List(each.collect())
            }),
        }
    }

    fn keep(
        self,
        writing: &Writing<'_>,
        keeper: &Keeper,
        project_id: &str,
        session_id: &str,
    ) -> Result<(), ActError> {
        let set = set!("provider_sessions";
            "external_session_id" => self.external_id.clone(),
            "model" => self.model,
            "effort" => self.effort,
            "config" => self.config,
        );
        let to = ProviderSessionState::Active;
        let revision = move_session(writing, session_id, to, set, "a session that started")?;
        let payload = fields! {
            "externalSessionId" => self.external_id,
            "mode" => self.mode,
            "skills" if self.skills,
        };
        let kind = "provider_session.active";
        keeper.session_fact(writing, project_id, session_id, revision, kind, payload)?;
        Ok(())
    }
}

impl Core {
    /// Keeps what a session that connected runs on, though it is active only once it has its thread: what the thread says of it
    /// before then names its model too.
    pub(super) async fn runs_on_from_here(&self, connected: &Connected) -> Result<(), ActError> {
        let active = Active::of(connected);
        let session = connected.connecting.session_id.clone();
        let kept = self.ledger.write(None, move |writing| {
            writing.run(
                sql!("UPDATE provider_sessions SET model = ?1, effort = ?2 WHERE id = ?3"),
                (active.model, active.effort, session),
            )?;
            Ok::<_, ActError>(())
        });
        kept.await
    }

    /// Makes a session that started take its thread over. Stopped before it is recorded as active, it never takes the
    /// thread; after, it is stopped here before its first turn is woken.
    pub(super) async fn activate(
        self: &Arc<Self>,
        connected: Connected,
        mut taking: Taking,
        call: StartCall,
    ) -> Result<Arc<Running>, SessionError> {
        let agent_id = connected.connecting.agent.id.clone();
        if call.is_off() {
            self.discard(connected, STOPPED_STARTING, call.is_quit())
                .await;
            return Err(call.failure(&agent_id, STOPPED_STARTING).into());
        }
        let connecting = connected.connecting.clone();
        let session = connecting.session_id.clone();
        let project = connecting.thread().project_id().to_owned();
        let before = match self.before_taking(&connecting).await {
            Ok(before) => before,
            Err(error) => {
                self.discard(connected, &error.to_string(), false).await;
                return Err(error.into());
            }
        };
        let (active, keeper) = (Active::of(&connected), self.keeper.clone());
        let of = session.clone();
        let kept = self.ledger.write(None, move |writing| {
            active.keep(writing, &keeper, &project, &of)
        });
        if let Err(error) = kept.await {
            self.discard(connected, &error.to_string(), false).await;
            return Err(error.into());
        }
        let handing = taking.handing.take();
        let (running, events) = self.running_of(connected, taking, before);
        let running = Arc::new(running);
        let picked = {
            let mut all = self.running();
            let picked = handing.and_then(UnderWay::over);
            let mut now = running.now();
            now.adopted_lead = picked.is_some();
            now.moves.next_lead.clone_from(&picked);
            drop(now);
            all.insert(running.thread_id().to_owned(), running.clone());
            picked
        };
        // Supervised from the moment its thread is its: whatever ends it from here is recorded by that.
        self.supervise(&running);
        self.keep_readings(&running);
        self.hear(&running, events);
        self.deliveries(&running);
        self.see_skills(&running).await;
        self.live.tell(LiveEvent::SessionStarted {
            thread_id: running.thread_id().to_owned(),
            session_id: session,
            agent_id: agent_id.clone(),
            model: self.on_model(&running),
        });
        // From here its stop is no longer the start's: in one step with whether one came first.
        if let Some(why) = call.over() {
            self.stop_running(&running, StopRequest::Completed(why))
                .await;
            return Err(SessionFailed::stopped(&agent_id, STOPPED_STARTING).into());
        }
        if let Some(picked) = picked {
            self.adopted(&running, picked).await;
        }
        running.wake.offer(());
        Ok(running)
    }

    /// The model a session is on, as its agent says.
    pub(super) fn on_model(&self, running: &Running) -> Option<String> {
        let id = running.agent.options.model.as_str();
        option_value(&running.session.options(), Some(id)).map(str::to_owned)
    }

    /// How long the session took to start, and how its task stands as an aside: an aside's lead is briefed lightly, and one
    /// started with + and nothing said yet waits for the person's first words.
    async fn before_taking(
        &self,
        connecting: &Connecting,
    ) -> Result<(Duration, AsideState), ActError> {
        let thread = connecting.thread();
        let task = match thread {
            ThreadContext::Task(task) => Some(task.task_id.clone()),
            ThreadContext::Coordinator(_) | ThreadContext::Reviewer(_) => None,
        };
        let session = connecting.session_id.clone();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            let started = "SELECT started_at FROM provider_sessions WHERE id = ?1";
            let started: Option<String> = first(connection, started, [session], |row| row.get(0))?;
            let aside = match &task {
                Some(task) => aside_state(connection, task)?,
                None => AsideState::default(),
            };
            Ok((started, aside))
        });
        let (started, aside) = read.await?;
        let started = started.and_then(|at| date_parse(&at));
        let took = started.map_or(0, |started| (self.now() - started).max(0));
        Ok((Duration::from_millis(took.unsigned_abs()), aside))
    }

    fn running_of(
        &self,
        connected: Connected,
        taking: Taking,
        (took, aside): (Duration, AsideState),
    ) -> (Running, Listening<SessionEvent>) {
        let Connected {
            connecting,
            holds,
            session,
            events,
            tools,
            request,
            up_front,
        } = connected;
        let thread = connecting.loaded.thread;
        let starting = taking.brief.starting.unwrap_or(Starting::Start);
        let given: Vec<String> = holds
            .skills
            .given()
            .into_iter()
            .flat_map(|skills| &skills.given)
            .map(|one| one.id.clone())
            .collect();
        let brief = briefed(taking.brief, up_front.as_ref(), aside.aside, &given);
        let scope = Arc::new(self.scope.child());
        let place = place_of(
            &thread,
            &connecting.agent,
            &connecting.session_id,
            request.sandbox.is_some(),
        );
        let trail = ContextTrail::default();
        let between_items = Recorder::new(place, self.writes(&scope), trail.clone());
        let opened_at = self.now();
        let now = Now {
            brief: Some(brief),
            blocked: taking.blocked,
            last: crate::state::context::LastUse {
                opened_at,
                touched_at: opened_at,
                ..Default::default()
            },
            waits_for_words: aside.unsaid,
            aside: aside.aside.then(|| Aside {
                sandbox: up_front.as_ref().map(up_front_said),
            }),
            before: Spent {
                session: i64::try_from(took.as_millis()).unwrap_or(i64::MAX),
                starting: Some(starting),
                place: 0,
            },
            ..Now::default()
        };
        let running = Running {
            session_id: connecting.session_id,
            agent: connecting.agent,
            account: connecting.account,
            thread,
            request,
            session,
            info: holds.connection.info().clone(),
            process: holds.connection.process().cloned(),
            closed: holds.connection.closed(),
            scope,
            holds: Mutex::new(Some(holds)),
            tools: Mutex::new(Some(tools)),
            let_go: tokio::sync::OnceCell::new(),
            wake: Queue::sliding(1),
            delivering: tokio::sync::Mutex::default(),
            lead_lock: tokio::sync::Mutex::default(),
            finishing: Arc::default(),
            no_room: tokio::sync::watch::Sender::new(false),
            readings: Queue::unbounded(),
            stop: Queue::unbounded(),
            stop_recorded: Latch::default(),
            ended: Latch::default(),
            between: BetweenTurns::new(between_items.clone(), QUIET),
            between_items,
            trail,
            now: Mutex::new(now),
        };
        (running, events)
    }

    /// What a recorder of the session's writes with.
    pub(super) fn writes(&self, scope: &Arc<Scope>) -> Writes {
        Writes {
            ledger: self.ledger.clone(),
            artifacts: self.artifacts.clone(),
            background: self.background.clone(),
            scope: scope.clone(),
            gather: TOOL_GATHER,
        }
    }

    /// Hears what its agent says between its turns.
    fn hear(self: &Arc<Self>, running: &Arc<Running>, events: Listening<SessionEvent>) {
        let (core, of) = (self.clone(), running.clone());
        self.background
            .run("Sessions.hear", &running.scope, |looping| async move {
                core.hear_between(&looping, &of, &events).await;
            });
    }

    /// Says which skills a lead could see, for an agent that doesn't say so itself: read where it reads. A review's lead
    /// loads none of the repository's.
    async fn see_skills(&self, running: &Running) {
        let ThreadContext::Task(thread) = &running.thread else {
            return;
        };
        let agent = running.agent.clone();
        if thread.review.is_some() || !agent.has_skill_folders() {
            return;
        }
        let at = read_from(
            agent.launch().ok().as_ref(),
            &self.environment,
            &self.machine.home,
            &thread.cwd,
        );
        let seen = on_disk(move || skills_in(&agent.skill_folders(&at))).await;
        let seen = SessionEvent::SkillsSeen {
            skills: seen.unwrap_or_default(),
        };
        if let Err(error) = running.between.record(&seen).await {
            tracing::warn!(%error, "Could not record the skills an agent could see");
        }
    }

    /// Lets go of a session that started but never took over its thread, as when its brief couldn't be written: its process
    /// stops, its tools are taken back, and it is recorded as ended, so it holds no place. Let go of only as Althar closes,
    /// `quit`, its session stays as one still starting, which the next launch takes up.
    pub(super) async fn discard(&self, connected: Connected, why: &str, quit: bool) {
        let Connected {
            connecting,
            holds,
            session,
            tools,
            ..
        } = connected;
        drop::<Session>(session);
        drop(tools);
        let stop = holds.connection.close().await;
        drop(holds.there);
        holds.skills.away().await;
        let (session, thread) = (connecting.session_id, connecting.loaded.thread);
        tracing::warn!(
            agent = connecting.agent.id,
            session,
            thread = thread.thread_id(),
            cause = why,
            "Agent started but could not take over its thread"
        );
        let (keeper, project) = (self.keeper.clone(), thread.project_id().to_owned());
        let reason = why.to_owned();
        let kept = self.ledger.write(None, move |writing| {
            process_gone(writing, &session, stop, None)?;
            if quit {
                return Ok(());
            }
            keeper.never_took(writing, &project, &session, &reason)
        });
        if let Err(error) = kept.await {
            tracing::warn!(%error, "Could not let go of a session that never took over");
        }
    }
}

/// Where an agent that doesn't say so itself reads its skills from: out on the device, as a Flatpak's workspace is the
/// device's by path (ADR-027), or beside Althar, in its sandbox where it has one.
fn read_from(
    launched: Option<&LaunchSpec>,
    environment: &Variables,
    home: &str,
    cwd: &str,
) -> StartingAt {
    let on_device = launched.is_some_and(|spec| spec.on_device.is_some());
    StartingAt {
        env: if on_device {
            Variables::none()
        } else {
            environment.clone()
        },
        home: home.to_owned(),
        cwd: cwd.to_owned(),
        in_sandbox: !on_device && environment.get("FLATPAK_ID").is_some(),
    }
}

/// Where what a session's agent says goes, and what it says it in.
fn place_of(thread: &ThreadContext, agent: &Agent, session_id: &str, sandboxed: bool) -> Place {
    let lead = matches!(thread, ThreadContext::Task(_));
    Place {
        at: At {
            project_id: thread.project_id().to_owned(),
            thread_id: thread.thread_id().to_owned(),
            session_id: Some(session_id.to_owned()),
            delivery_id: None,
        },
        folders: thread.folders().into_iter().map(str::to_owned).collect(),
        sandboxed,
        lead: lead.then(|| agent.name.clone()),
        lead_id: lead.then(|| agent.id.clone()),
    }
}

impl Running {
    /// Where what its agent says goes, between its turns.
    pub(super) fn place(&self) -> Place {
        let sandboxed = self.request.sandbox.is_some();
        place_of(&self.thread, &self.agent, &self.session_id, sandboxed)
    }
}

/// A brief as its session is told it: a lead with what its sandbox lets through from the start, and how a command runs
/// outside it, and with the skills it was given. An aside is told what its sandbox lets through once it becomes work, with a
/// lead's whole brief: a quick word needs none. One its first turn writes is told of them there.
fn briefed(brief: Brief, up_front: Option<&Reach>, aside: bool, skills: &[String]) -> Brief {
    let mut given: Vec<String> = Vec::new();
    given.extend(up_front.filter(|_| !aside).map(up_front_said));
    if !skills.is_empty() {
        given.push(skills_said(
            &skills.iter().map(String::as_str).collect::<Vec<_>>(),
        ));
    }
    let brief = Brief { given, ..brief };
    match brief.carries_on {
        Some(_) => brief,
        None => brief.written(brief.text.clone()),
    }
}

#[cfg(test)]
mod tests {
    use althar_agents::registry::{Adapters, LaunchSpec, OutOnDevice, Registry, Sandbox};
    use althar_agents::system::{Computer, Variables};

    use super::{briefed, read_from};
    use crate::state::thread::{Brief, Why};
    use crate::state::words::skills_said;

    #[test]
    fn an_agent_in_a_flatpaks_sandbox_reads_the_persons_own_skills_too() {
        let adapters = Adapters::new("node", std::path::Path::new("/nowhere"));
        let registry = Registry::with_sandbox(Computer::here(), adapters, Sandbox::found(false));
        let registry = registry.unwrap();
        let agent = registry.get("opencode").unwrap();
        let outside = Variables::from_iter([("XDG_CONFIG_HOME", "/app/config")]);
        let flatpak = outside
            .clone()
            .with(&Variables::from_iter([("FLATPAK_ID", "ide.althar")]));
        let folders = |spec: &LaunchSpec, environment: &Variables| {
            let at = read_from(Some(spec), environment, "/home/someone", "/work");
            agent.skill_folders(&at)
        };
        let theirs = |folders: &[String]| {
            let of = |one: &&String| {
                one.replace('\\', "/")
                    .ends_with("someone/.config/opencode/skills")
            };
            folders.iter().filter(of).count()
        };
        let inside = LaunchSpec::new("opencode", ["acp"]);
        assert_eq!(theirs(&folders(&inside, &flatpak)), 1);
        assert_eq!(theirs(&folders(&inside, &outside)), 0);
        // Out on the device, it reads what an agent there does.
        let out = LaunchSpec {
            on_device: Some(OutOnDevice::new(|_| LaunchSpec::new("opencode", ["acp"]))),
            ..inside
        };
        assert!(!read_from(Some(&out), &flatpak, "/home/someone", "/work").in_sandbox);
    }

    #[test]
    fn what_a_session_was_given_is_said_after_a_brief_its_first_turn_writes() {
        let skills = ["gardening".to_owned()];
        let said = skills_said(&["gardening"]);
        let now = Brief {
            text: "The brief".to_owned(),
            ..Brief::default()
        };
        let whole = format!("The brief\n\n{said}");
        assert_eq!(briefed(now, None, false, &skills).text, whole);
        let later = Brief {
            carries_on: Some(Why::Start),
            waits_for_words: true,
            ..Brief::default()
        };
        let later = briefed(later, None, false, &skills);
        assert_eq!(later.text, "");
        let written = later.written("The brief".to_owned());
        assert_eq!((written.text, written.carries_on), (whole, None));
    }
}
