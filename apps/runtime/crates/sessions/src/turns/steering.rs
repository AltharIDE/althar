//! What the person sends now while an agent works is said in the turn it is at, where its agent takes words into a turn
//! (packages/runtime/src/sessions/turns/steering.ts): the turn goes on, and reads them at its next step, rather than being
//! stopped and told them in a new one. Everywhere else, and whenever the agent can't take them, it is stopped and told them
//! as before. Althar's queue stays what decides (docs/architecture/01, "Interruption"): the words go into the turn's own
//! delivery, recorded as given before they are said, as a turn's prompt is, so a restart never says them twice; where the
//! agent says no turn could take them, or doesn't answer, they go back to wait, in their place.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use althar_agents::connection::{PromptImage, PromptPart};
use althar_domain::AggregateType;
use althar_kit::clock::SharedClock;
use althar_record::ledger::Table;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Ledger, Writing, fields, set, sql};
use althar_rt_store::reads::{Lane, first, rows};
use althar_rt_store::{ActError, ReadError, Reads};
use futures_util::future::BoxFuture;

use crate::briefs::compact::COMPACT;
use crate::input::files::SentFiles;
use crate::state::prompt::{Disposition, Said, steered_for};

/// How long the agent has to say it took the words before they go back to wait and its turn is stopped.
pub const STEER_WAIT: Duration = Duration::from_secs(10);
/// How long the turn's own prompt has to go out first.
const PROMPT_WAIT: Duration = Duration::from_secs(5);

/// One input of the person's or Althar's, as it waited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub id: String,
    pub body: String,
    pub disposition: Disposition,
    pub dictated: bool,
    /// `queued`, or `noted` for one that waits to go with another.
    pub state: String,
    /// The kind of its author: the person, an agent or Althar.
    pub author: String,
    pub sender_kind: String,
    /// The thread shows it.
    pub shown: bool,
    /// A turn was given it before, and may have acted on it.
    given: bool,
}

/// The images sent with inputs, by the input's id.
pub type Images = HashMap<String, Vec<PromptImage>>;

/// The session on a thread, as steering needs it: what the sessions themselves keep of the turn running, and its agent.
pub trait SteeredSession: Send + Sync + 'static {
    fn project_id(&self) -> &str;
    fn thread_id(&self) -> &str;

    /// The turn running that words may be said in; none where there is none, its agent doesn't take words into a turn or its
    /// connection doesn't say it does, or what waits is for the person's own word or a goal's round, which go as a turn
    /// says them.
    fn turn(&self) -> Option<String>;

    /// Over once the turn's prompt has gone out: before, the agent has no turn of Althar's to take words in.
    fn prompt_sent(&self) -> BoxFuture<'_, ()>;

    /// Whether the turn can still be told: running, its own, and nothing taking the session or its folder away.
    fn open(&self, turn_id: &str) -> bool;

    /// The images sent with each of these inputs, for its agent; none where one can't be had, which a turn says with why.
    fn images<'a>(
        &'a self,
        input_ids: &'a [String],
    ) -> BoxFuture<'a, Result<Option<Images>, ReadError>>;

    /// Shows what a turn is given where the agent reads it, as part of giving it.
    fn show(
        &self,
        writing: &Writing<'_>,
        turn_id: &str,
        inputs: &[Waiting],
    ) -> Result<(), ActError>;

    /// The turn was given these: they are its own, as what it began with is, and what the agent says next goes after them.
    fn given(&self, turn_id: &str, inputs: &[Waiting]);

    /// The turn's no longer: they wait again.
    fn given_back(&self, turn_id: &str, input_ids: &[String]);

    /// The turn's agent didn't take them, and they couldn't be recorded as waiting again: the turn's end puts them back.
    fn untaken(&self, turn_id: &str, input_ids: &[String]);

    /// Says it in the turn running: whether the agent took it.
    fn steer<'a>(
        &'a self,
        words: String,
        parts: Vec<PromptPart>,
    ) -> BoxFuture<'a, Result<bool, String>>;

    /// What the person said in the thread is in the turn, which makes it theirs: where a task's worktrees stand is kept for
    /// Ship, as at the start of one begun so. Nothing where it was theirs already.
    fn persons_turn<'a>(&'a self, turn_id: &'a str) -> BoxFuture<'a, ()>;
}

/// What says words in a turn running.
#[derive(Clone)]
pub struct Steering {
    pub ledger: Ledger,
    pub reads: Reads,
    pub files: SentFiles,
    pub clock: SharedClock,
    /// Who gives a turn its inputs: Althar itself.
    pub system_id: String,
}

/// What waits on a thread, in its order.
fn waiting_on(connection: &Connection, thread_id: &str) -> Result<Vec<Waiting>, ReadError> {
    rows(
        connection,
        "SELECT i.id, i.body, i.disposition, i.dictated, i.state, i.sender_kind, a.kind AS author,
          EXISTS (SELECT 1 FROM thread_items ti WHERE ti.user_input_id = i.id) AS shown,
          EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
            WHERE di.user_input_id = i.id AND d.delivered_at IS NOT NULL) AS given
        FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
        WHERE i.thread_id = ?1 AND i.state IN ('queued', 'noted')
        ORDER BY i.sequence",
        [thread_id],
        |row| {
            Ok(Waiting {
                id: row.get(0)?,
                body: row.get(1)?,
                disposition: Disposition::read(&row.get::<_, String>(2)?),
                dictated: row.get(3)?,
                state: row.get(4)?,
                sender_kind: row.get(5)?,
                author: row.get(6)?,
                shown: row.get(7)?,
                given: row.get(8)?,
            })
        },
    )
}

/// Runs what waits no longer than `most`: none past it.
async fn within<F: Future>(clock: &SharedClock, most: Duration, work: F) -> Option<F::Output> {
    tokio::select! {
        biased;
        done = work => Some(done),
        () = clock.sleep(most) => None,
    }
}

impl Steering {
    /// Says what waits in the turn running, where the person sent it now and its agent takes it: true once it has it. False
    /// where it can't, or didn't take it, which leaves the words waiting, for its turn to be stopped and the next to say
    /// them.
    pub async fn steer<S: SteeredSession>(&self, session: Arc<S>) -> bool {
        match self.say(&session).await {
            Ok(said) => said,
            Err(error) => {
                tracing::warn!(%error, "Could not say what was sent now in the turn running");
                false
            }
        }
    }

    async fn say<S: SteeredSession>(&self, session: &Arc<S>) -> Result<bool, ActError> {
        let Some(turn) = session.turn() else {
            return Ok(false);
        };
        within(&self.clock, PROMPT_WAIT, session.prompt_sent()).await;
        if !session.open(&turn) {
            return Ok(false);
        }
        // All that waits, in its order, as the next turn would take it: up to a compaction, which is a turn of its own. Only
        // what no agent was given before, so nothing is said again that a turn may have acted on.
        let thread = session.thread_id().to_owned();
        let waiting = self.reads.run(Lane::Interactive, move |connection| {
            waiting_on(connection, &thread)
        });
        let waiting = waiting.await?;
        let compact_at = waiting.iter().position(|input| input.body == COMPACT);
        let inputs = waiting[..compact_at.unwrap_or(waiting.len())].to_vec();
        let sent_now = inputs.iter().any(|input| {
            input.state == "queued" && input.disposition == Disposition::InterruptAndContinue
        });
        if !sent_now || inputs.iter().any(|input| input.given) {
            return Ok(false);
        }
        // Their images and files go after the words, as in a prompt. One the agent can't have is said in a turn, with why.
        let ids: Vec<String> = inputs.iter().map(|input| input.id.clone()).collect();
        let Some(mut images) = session.images(&ids).await? else {
            return Ok(false);
        };
        let mut linked = self.files.for_turn(&ids).await?;
        if !linked.gone.is_empty() {
            return Ok(false);
        }
        let mut parts = Vec::new();
        for id in &ids {
            let images = images.remove(id).unwrap_or_default();
            parts.extend(images.into_iter().map(PromptPart::Image));
            let files = linked.files.remove(id).unwrap_or_default();
            parts.extend(files.into_iter().map(PromptPart::File));
        }
        // Given with the turn's delivery before they are said, as a turn's prompt is: after a crash, the turn may have read
        // them.
        let waited: Vec<String> = waiting.into_iter().map(|input| input.id).collect();
        let claiming = Claiming {
            session: Arc::clone(session),
            turn: turn.clone(),
            system_id: self.system_id.clone(),
        };
        let claimed = inputs.clone();
        let claimed = self.ledger.write(None, move |writing| {
            claiming.claim(writing, &waited, claimed)
        });
        if !claimed.await? {
            return Ok(false);
        }
        let said: Vec<Said> = (inputs.iter())
            .map(|input| Said {
                body: input.body.clone(),
                disposition: input.disposition,
                dictated: input.dictated,
                ..Said::default()
            })
            .collect();
        // Not answered in time, it is taken as not taken: stopped and told again, its turn may read them twice, never none.
        let steered = session.steer(steered_for(&said), parts);
        let took = match within(&self.clock, STEER_WAIT, steered).await {
            None => false,
            Some(Ok(took)) => took,
            Some(Err(error)) => {
                tracing::warn!(%error, "Could not steer a turn");
                false
            }
        };
        if !took {
            if let Err(error) = self.give_back(session, &turn, inputs).await {
                session.untaken(&turn, &ids);
                return Err(error);
            }
            return Ok(false);
        }
        if inputs.iter().any(|input| input.shown) {
            session.persons_turn(&turn).await;
        }
        Ok(true)
    }

    /// What the agent didn't take goes back to wait as it was, a note a note, and is no longer the turn's: unless the
    /// turn's end put it back already, as it does its own.
    async fn give_back<S: SteeredSession>(
        &self,
        session: &Arc<S>,
        turn: &str,
        inputs: Vec<Waiting>,
    ) -> Result<(), ActError> {
        let (project_id, turn_id) = (session.project_id().to_owned(), turn.to_owned());
        let system_id = self.system_id.clone();
        let session = Arc::clone(session);
        let given_back = self.ledger.write(None, move |writing| {
            for input in &inputs {
                let now: Option<String> = writing.read(|connection| {
                    first(
                        connection,
                        "SELECT state FROM user_inputs WHERE id = ?1",
                        [&input.id],
                        |row| row.get(0),
                    )
                    .map_err(ActError::from)
                })?;
                if now.as_deref() != Some("delivered") {
                    continue;
                }
                writing.run(
                    sql!("DELETE FROM turn_delivery_inputs WHERE delivery_id = ?1 AND user_input_id = ?2"),
                    [&turn_id, &input.id],
                )?;
                let state = if input.state == "noted" {
                    "noted"
                } else {
                    "queued"
                };
                let revision = writing.change(&input.id, &set!("user_inputs"; "state" => state.to_owned()))?;
                writing.record(&Fact {
                    project_id: Some(&project_id),
                    aggregate_type: AggregateType::UserInput,
                    aggregate_id: &input.id,
                    revision,
                    kind: "user_input.requeued",
                    payload: fields! {},
                    actor_id: &system_id,
                    command_id: None,
                })?;
            }
            let ids: Vec<String> = inputs.into_iter().map(|input| input.id).collect();
            writing.once_kept(move || session.given_back(&turn_id, &ids));
            Ok(())
        });
        given_back.await
    }
}

/// Gives a turn what waits, where it still can be told.
struct Claiming<S> {
    session: Arc<S>,
    turn: String,
    system_id: String,
}

impl<S: SteeredSession> Claiming<S> {
    /// Whether the turn was given `inputs`: not where it can't be told any more, or something else waits since they were
    /// read.
    fn claim(
        self,
        writing: &Writing<'_>,
        waited: &[String],
        inputs: Vec<Waiting>,
    ) -> Result<bool, ActError> {
        let Self {
            session,
            turn,
            system_id,
        } = self;
        let project_id = session.project_id().to_owned();
        let still = writing.read(|connection| {
            waiting_on(connection, session.thread_id()).map_err(ActError::from)
        })?;
        let same = still.iter().map(|input| &input.id).eq(waited);
        if !same || !session.open(&turn) {
            return Ok(false);
        }
        let delivery: Option<(i64, i64)> = writing.read(|connection| {
            first(
                connection,
                "SELECT d.revision, COALESCE((SELECT max(position) FROM turn_delivery_inputs WHERE delivery_id = d.id), 0) AS last
            FROM turn_deliveries d WHERE d.id = ?1 AND d.state = 'delivered'",
                [&turn],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(ActError::from)
        })?;
        let Some((revision, last)) = delivery else {
            return Ok(false);
        };
        let fact = |aggregate_type, id: &str, revision, kind, payload| {
            writing.record(&Fact {
                project_id: Some(&project_id),
                aggregate_type,
                aggregate_id: id,
                revision,
                kind,
                payload,
                actor_id: &system_id,
                command_id: None,
            })
        };
        for (input, position) in inputs.iter().zip(last + 1..) {
            writing.insert(&set!("turn_delivery_inputs";
                "project_id" => project_id.clone(),
                "delivery_id" => turn.clone(),
                "user_input_id" => input.id.clone(),
                "position" => position,
            ))?;
            let revision = writing.change(
                &input.id,
                &set!("user_inputs"; "state" => "delivered".to_owned()),
            )?;
            let kind = "user_input.delivered";
            let payload = fields! { "steered" => true };
            fact(AggregateType::UserInput, &input.id, revision, kind, payload)?;
        }
        let ids: Vec<&str> = inputs.iter().map(|input| input.id.as_str()).collect();
        let revision = writing.bump(Table::TurnDeliveries, &turn, revision)?;
        let kind = "turn_delivery.steered";
        let payload = fields! { "inputs" => ids };
        fact(AggregateType::TurnDelivery, &turn, revision, kind, payload)?;
        // Shown where the agent reads them, as a turn's are, and what it says next after them: how never stops the words
        // going.
        if let Err(error) = session.show(writing, &turn, &inputs) {
            tracing::warn!(%error, "Could not show what was said in a turn where it was read");
        }
        writing.once_kept(move || session.given(&turn, &inputs));
        Ok(true)
    }
}
