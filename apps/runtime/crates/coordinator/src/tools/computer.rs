//! This computer's apps, used by a task's lead or its reviewer as a person would (`computer`,
//! packages/runtime/src/coordinator/tools/computerTools.ts): the app carries it out, asks the person once a turn, and says
//! which task holds an app. Here is whose turn it is, read from the session that calls, never from what it gives; and that a
//! turn that is over holds nothing more.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_domain::kinds;
use althar_kit::background::{Background, First, Scope};
use althar_kit::js;
use althar_record::fields;
use althar_record::json::Json as Kept;
use althar_record::rusqlite::Connection;
use althar_rt_store::artifacts::handed::{Keeper, Place, decoded};
use althar_rt_store::items::{At, Links, add_linked};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError, Reads, content};
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::app::{App, ComputerAnswer, ComputerPicture, Owner};
use super::pages::sent;
use super::planner::{Planner, Planning, text, there, turn_of};

/// How often what turns hold is looked at, to let go of what one that is over held.
const LOOKED_EVERY: Duration = Duration::from_secs(1);
/// How much of a task's title the app is told.
const TITLE: usize = 240;

/// The turns that asked for the computer and aren't over, by their tasks: each let go of as it ends. Cloning it shares it.
#[derive(Clone)]
pub struct Holding(Arc<Inner>);

struct Inner {
    app: Option<Arc<dyn App>>,
    reads: Reads,
    owners: Mutex<HashMap<String, Owner>>,
}

/// Of these turns, those still under way.
fn under_way(connection: &Connection, turns: &[String]) -> Result<Vec<String>, ReadError> {
    let ids = Kept::from(turns.to_vec()).text();
    rows(
        connection,
        "SELECT id FROM turn_deliveries WHERE id IN (SELECT value FROM json_each(?1)) AND state = 'delivered'",
        [ids],
        |row| row.get(0),
    )
}

impl Holding {
    /// Nobody holds it yet. From now on, a turn that asked for it and is over lets go of it.
    pub fn begin(
        app: Option<Arc<dyn App>>,
        reads: Reads,
        background: &Background,
        scope: &Scope,
    ) -> Self {
        let this = Self(Arc::new(Inner {
            app,
            reads,
            owners: Mutex::default(),
        }));
        let looking = this.clone();
        let round = move || {
            let looking = looking.clone();
            async move { looking.lets_go().await }
        };
        background.every(
            "ComputerTools.release",
            scope,
            LOOKED_EVERY,
            First::Now,
            round,
        );
        this
    }

    fn owners(&self) -> MutexGuard<'_, HashMap<String, Owner>> {
        // Each change of the map is one call, so a panic while it was held left it whole.
        self.0.owners.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets go of what turns that are over held; where the record can't be read, of every one's: none is taken to go on.
    async fn lets_go(&self) {
        let held: Vec<Owner> = self.owners().values().cloned().collect();
        if held.is_empty() {
            return;
        }
        let turns: Vec<String> = held.iter().map(|one| one.turn_id.clone()).collect();
        let read = move |connection: &Connection| under_way(connection, &turns);
        let live = self.0.reads.run(Lane::Background, read).await;
        let live = live.unwrap_or_default();
        for owner in held.iter().filter(|one| !live.contains(&one.turn_id)) {
            let theirs = {
                let mut owners = self.owners();
                let theirs = owners.get(&owner.task_id) == Some(owner);
                if theirs {
                    owners.remove(&owner.task_id);
                }
                theirs
            };
            if theirs {
                self.ended(owner);
            }
        }
    }

    /// The app lets go of what a turn held.
    fn ended(&self, owner: &Owner) {
        if let Some(app) = &self.0.app {
            app.computer_ended(owner);
        }
    }

    /// A turn asks for it: what an earlier turn of its task held goes first, where that wasn't let go of yet.
    fn asked(&self, owner: &Owner) {
        let before = self.owners().insert(owner.task_id.clone(), owner.clone());
        if let Some(before) = before.filter(|before| before.turn_id != owner.turn_id) {
            self.ended(&before);
        }
    }

    /// A turn let go of it itself.
    fn released(&self, owner: &Owner) {
        self.owners().remove(&owner.task_id);
    }
}

fn refused(words: &str) -> Failure {
    Failure::Refused(words.to_owned())
}

impl Planner {
    /// Whose turn calls: a task's, under way in the session that calls, its task not over.
    async fn drives(&self, access: &Access) -> Result<Owner, Failure> {
        let none = || refused("Computer use needs an active task turn.");
        let (Some(task_id), Some(turn_id)) = (&access.task_id, turn_of(access)) else {
            return Err(none());
        };
        let asked = [task_id, &access.project_id, turn_id, &access.session_id].map(str::to_owned);
        let title = self.read(move |connection| {
            let title = "SELECT t.title FROM tasks t
                JOIN threads h ON h.task_id = t.id AND h.project_id = t.project_id
                JOIN turn_deliveries d ON d.thread_id = h.id AND d.project_id = t.project_id
                WHERE t.id = ?1 AND t.project_id = ?2 AND d.id = ?3 AND d.provider_session_id = ?4
                  AND d.state = 'delivered' AND t.state NOT IN ('done', 'abandoned')";
            first(connection, title, asked, |row| row.get::<_, String>(0))
        });
        let title = title.await;
        let title = title.map_err(|_| refused("Althar could not check the active task."))?;
        let title = js::slice_to(&title.ok_or_else(none)?, TITLE);
        Ok(Owner {
            task_id: task_id.clone(),
            session_id: access.session_id.clone(),
            thread_id: access.thread_id.clone(),
            turn_id: turn_id.to_owned(),
            title: match title.is_empty() {
                true => "Task".to_owned(),
                false => title,
            },
        })
    }

    /// Keeps a picture of an app in the task's thread, for its report: what the agent names it by.
    async fn keeps_evidence(
        &self,
        access: &Access,
        owner: &Owner,
        (caption, picture): (&str, ComputerPicture),
    ) -> Result<String, Failure> {
        let id = self.write(|writing| Ok(writing.id::<kinds::ThreadItem>()?));
        let id = id.await?;
        let keeper = Keeper {
            artifacts: self.queries.reading.config.artifacts.clone(),
            ledger: self.parts.ledger.clone(),
        };
        let place = Place {
            project_id: access.project_id.clone(),
            item_id: id.clone(),
            folders: Vec::new(),
        };
        let bytes = decoded(&picture.data);
        let name = Some(caption.to_owned());
        let kept = keeper.picture(&place, bytes, &picture.mime_type, name);
        let kept = kept.await;
        if kept.text_of("sha256").is_none() {
            return Err(refused("Althar could not keep that picture."));
        }
        let at = At {
            session_id: Some(owner.session_id.clone()),
            delivery_id: Some(owner.turn_id.clone()),
            ..At::of(&access.project_id, &access.thread_id)
        };
        let shown = fields! { "caption" => caption, "picture" => kept };
        let content = content!(Pictures;
            "pictures" => Kept::List(vec![shown]),
            "source" => "computer",
        );
        let links = Links {
            id: Some(id.clone()),
            ..Links::default()
        };
        let added = self.parts.ledger.write(None, move |writing| {
            add_linked(writing, &at, &content, links).map(drop)
        });
        let added: Result<(), ActError> = added.await;
        added.map_err(|_| refused("Althar could not attach the picture to the task."))?;
        Ok(format!(
            "Kept the screenshot in the task conversation. In finish_step evidence use computer_capture: {id}."
        ))
    }
}

/// `computer`.
pub(super) async fn computer(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let access = &call.access;
    let given = call.input.unwrap_or_default();
    let owner = planner.drives(access).await?;
    let op = text(&given, "op").unwrap_or_default();
    if op == "request" {
        planner.computer.asked(&owner);
    }
    // No session is offered it where there is no app, nor is one that was granted it before.
    let app = there(
        &planner.app,
        "This Althar can’t use apps: only the desktop app does.",
    )?;
    let answered = app.computer(&owner, sent(Some(&given))).await;
    let ComputerAnswer {
        text: said,
        picture,
    } = answered.map_err(Failure::Refused)?;
    if op == "release" {
        planner.computer.released(&owner);
    }
    let Some(picture) = picture else {
        return Ok(Answer::Text(said));
    };
    if op == "evidence" {
        let caption = text(&given, "caption").unwrap_or_default();
        let kept = planner.keeps_evidence(access, &owner, (caption, picture));
        return kept.await.map(Answer::Text);
    }
    Ok(Answer::Picture {
        text: said,
        data: picture.data,
        mime_type: picture.mime_type,
    })
}

#[cfg(test)]
#[path = "computer_tests.rs"]
mod tests;
