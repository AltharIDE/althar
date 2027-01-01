//! Work that asks for a place as it is written down (`enter`, packages/runtime/src/workflow/busy/busy.ts): decided in the
//! transaction that writes what it said, so it counts before anything else is decided.

use althar_record::Writing;
use althar_rt_read::standing::line::minding::Minds;
use althar_rt_read::standing::line::queue::{self, Order};
use althar_rt_read::standing::line::{Agent, Places};
use althar_rt_store::ActError;

use super::Busy;
use super::look::unplace;
use super::mind::Hold;
use super::room::{Ground, Taken, has_room};

/// The agent a step follows, done with its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follows {
    Lead,
    Review,
}

/// A step of a task about to start.
#[derive(Clone, Debug)]
pub struct Entering {
    pub task_id: String,
    /// Its reviewer's, not its lead's.
    pub review: bool,
    /// It follows this agent of the same task, whose place it takes, with what that agent left running.
    pub follows: Option<Follows>,
    pub order: Order,
}

impl Entering {
    /// A plan's first step: new work.
    pub fn first(task_id: &str) -> Self {
        Self {
            task_id: task_id.to_owned(),
            review: false,
            follows: None,
            order: Order::New,
        }
    }
}

impl Busy {
    /// The place a step has now, held until what is given is dropped, once it is under way; none where it waits for one, and
    /// is to be written so. What is held is let go of as the transaction fails, too.
    pub fn enter(&self, writing: &Writing<'_>, asked: &Entering) -> Result<Option<Hold>, ActError> {
        let mind = &self.0.mind;
        let _deciding = mind.decide();
        if !mind.gives() {
            return Ok(None);
        }
        let agent = Agent {
            task_id: asked.task_id.clone(),
            review: asked.review,
            helper: None,
        };
        let on_their_way = mind.on_their_way();
        let room = writing.read(|connection| {
            let inner = &self.0;
            let places = Places::read(connection, inner.machine, &inner.minding, on_their_way)?;
            // The agent it follows hands this one its place, ahead of whatever waits: a task never loses its place between its
            // own steps. Not one its task lent while nothing was at work: that is the next to free's.
            let before = asked.follows.map(|follows| Agent {
                review: follows == Follows::Review,
                ..agent.clone()
            });
            if let Some(before) = before.filter(|before| *before != agent) {
                let mut taken = Taken::of(&places, mind.claims());
                taken.place(connection, std::iter::once(&agent))?;
                // Only where both run: a lead's place on a worker is no place here for its reviewer.
                let is_beside = taken.worker_of(&before) == taken.worker_of(&agent);
                if is_beside && taken.has_place(&mind.kept(), &before) {
                    return Ok(true);
                }
            }
            let mut waiting = queue::waiters(connection, &**mind, None)?;
            waiting.retain(|one| one.agent != agent && inner.starters.starts(one));
            let ground = Ground {
                connection,
                places: &places,
                minding: &inner.minding,
                is_live: false,
                standings: mind.standings(),
                waiting,
            };
            Ok::<_, ActError>(has_room(ground, &mut mind.kept(), &agent, asked.order)?)
        })?;
        if !room {
            return Ok(None);
        }
        // At work now, it no longer stands where the person put it in Up next.
        unplace(writing, &asked.task_id)?;
        Ok(Some(mind.hold(&agent)))
    }
}
