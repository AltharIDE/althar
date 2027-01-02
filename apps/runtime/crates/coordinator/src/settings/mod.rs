//! The settings agents read and change (`SettingsTools`, packages/runtime/src/coordinator/tools/settingsTools.ts; ADR-097):
//! the sections the Settings screens show, each setting with its words there and what it takes, changed through what the
//! screen's own call does. Each change is a line in the agent's thread, before and after, with Undo; Settings says who
//! changed a setting last while it stays as they left it.
//!
//! What an agent asks is never the person's word. A change is made and read back in one transaction, and Althar reads from
//! what moved whether agents may do more by it, spend more or reach further, or the person is asked less ([`widens`]): then
//! nothing of it is kept, and a card asks the person, saying exactly what would change. Their yes makes it only where it is
//! still that. The TypeScript lets the person's message in the turn stand for that yes, whatever it said, and asks of only
//! some settings.

mod looking;
mod making;
mod pressing;
mod reading;
mod rows;
mod sections;
#[cfg(test)]
pub(crate) mod tests;
mod values;
mod widens;
mod words;

use std::sync::Arc;

use althar_kit::background::KeyedLock;
use althar_kit::js;
use althar_record::json::Json;
use althar_record::{Ledger, Writing};
use althar_rt_place::agents::services::AgentServices;
use althar_rt_place::cloud::CloudAccount;
use althar_rt_place::connections::Connections;
use althar_rt_place::policy::permissions::Permissions;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::projects::Projects;
use althar_rt_place::projects::setting::SettingStep;
use althar_rt_place::setups::Setups;
use althar_rt_read::Queries;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_store::{ActError, Instance, Lane, ReadError};
use althar_rt_workflow::automations::running::Automations;
use althar_rt_workflow::busy::Busy;
use althar_rt_workflow::changes::Changes;
use althar_rt_workflow::folders::Cleanup;
use althar_skills::store::Listed;

use self::looking::unknown;
use self::making::{After, Making, refused};
use self::reading::Ready;
use self::rows::{Decided, Ends, From as MadeFrom, Kept, Move, Stands};
use self::sections::{Field, Section, section_of};
use self::values::{holds, moved, named};
use self::widens::{Moved, Widened, widens};
use self::words::{Room, changes_of, said};

pub use self::rows::Changer;
pub use self::widens::setup_waits;

/// What they stand on.
pub struct Parts {
    pub ledger: Ledger,
    pub queries: Queries,
    pub instance: Instance,
    pub projects: Projects,
    pub policies: Policies,
    pub permissions: Permissions,
    pub changes: Changes,
    pub agents: AgentServices,
    pub connections: Connections,
    pub sessions: Sessions,
    pub busy: Busy,
    pub cleanup: Cleanup,
    pub automations: Automations,
    pub setups: Setups,
    pub cloud: CloudAccount,
}

/// The settings, as agents have them. Cloning it shares it.
#[derive(Clone)]
pub struct Settings(Arc<Inner>);

struct Inner {
    parts: Parts,
    /// One change at a time, from looking at what is there to keeping it.
    one: KeyedLock,
}

/// Where a change is asked from.
#[derive(Clone, Debug)]
pub struct Asking {
    pub project_id: String,
    pub thread_id: String,
    pub by: Changer,
}

/// What an agent asks to change: a section's settings, or one of its changes put back.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    pub section: Option<String>,
    pub change: Option<Json>,
    pub undo: Option<String>,
    pub why: Option<String>,
    /// Why it waits for the person's yes though it lets agents do no more, in the words that say what waits.
    pub waits: Option<&'static str>,
}

/// Why a transaction kept nothing.
enum Unmade {
    Failed(ActError),
    /// It is so already.
    Nothing,
    /// It waits for the person's yes, for these.
    Waits(Vec<Widened>, Box<Decided>),
    /// It isn't what the card said any more.
    Moot,
}

impl<E: Into<ActError>> From<E> for Unmade {
    fn from(error: E) -> Self {
        Self::Failed(error.into())
    }
}

/// A change looked at, ready to be made.
struct Planned {
    section: &'static Section,
    project_id: String,
    change: Json,
    /// What its settings held as they were looked at, which must hold still as it is made: a change goes back, or is said yes
    /// to, only from there.
    stood: Option<Json>,
    ready: Ready,
    steps: Vec<SettingStep>,
    /// Why it waits for the person whatever it moves.
    waits: Option<&'static str>,
}

/// What a change made moved, in words, and what it sets going.
struct Made {
    decided: Decided,
    waits: Vec<Widened>,
    after: After,
}

impl Planned {
    /// Makes it, and says what that moved of its section, whatever it named.
    fn make(
        self,
        writing: &Writing<'_>,
        actor_id: &str,
        instance: &Instance,
    ) -> Result<Made, Unmade> {
        let Self {
            section,
            project_id,
            change,
            stood,
            mut ready,
            steps,
            waits: asked_to,
        } = self;
        let read = |ready: &Ready| {
            writing.read(|connection| {
                Ok::<_, ActError>(reading::read(section.id, connection, ready, &project_id)?)
            })
        };
        let before = read(&ready)?;
        if stood.is_some_and(|stood| !all_hold(section, &before, &stood)) {
            return Err(Unmade::Moot);
        }
        let making = Making {
            instance,
            actor_id,
            project_id: &project_id,
        };
        let after = making.make(writing, section.id, &change, (&mut ready, steps))?;
        let now = read(&ready)?;
        let machine = writing.read(|connection| Ok::<_, ActError>(ready.at_once(connection)?))?;
        let mut waits = widens(
            section,
            &Moved {
                before: &before,
                after: &now,
                machine,
                names: &ready,
            },
        );
        if let Some(words) = asked_to.filter(|_| waits.is_empty()) {
            waits.push(Widened {
                words: words.to_owned(),
                keys: section.fields.iter().map(|field| field.key).collect(),
            });
        }
        // A card says all of it, as the person's yes is to what it says.
        let room = match waits.is_empty() {
            true => Room::Cut,
            false => Room::Whole,
        };
        let (mut from, mut to, mut moves) = (Vec::new(), Vec::new(), Vec::new());
        // As they were asked for, then what else moved with them.
        let asked = change.fields().unwrap_or_default().iter();
        let asked: Vec<&str> = asked.map(|(key, _)| key.as_str()).collect();
        let of_asked = asked.iter().filter_map(|key| section.field(key));
        let others = section
            .fields
            .iter()
            .filter(|field| !asked.contains(&field.key));
        for field in of_asked.chain(others) {
            let of = |values: &Json| values.get(field.key).cloned().unwrap_or(Json::Null);
            let Some((was, is)) = moved(field.map, &of(&before), &of(&now)) else {
                continue;
            };
            let changes = lines_of(field, &was, &is, &ready, room);
            moves.push(Move {
                key: field.key,
                label: field.label,
                before: field.diffed().words(Some(&was), room),
                after: field.diffed().words(Some(&is), room),
                changes,
                widens: waits.iter().any(|one| one.keys.contains(&field.key)),
            });
            from.push((field.key.to_owned(), was));
            to.push((field.key.to_owned(), is));
        }
        if moves.is_empty() {
            return Err(Unmade::Nothing);
        }
        // What the person is asked for comes first.
        moves.sort_by_key(|one| !one.widens);
        let decided = Decided {
            change,
            before: Json::Fields(from),
            after: Json::Fields(to),
            moves,
        };
        Ok(Made {
            decided,
            waits,
            after,
        })
    }
}

/// Skills turned on or off in Althar's store, each as it is now.
type Turned = Vec<(String, bool)>;

/// Whether every setting named still holds what is given of it.
fn all_hold(section: &Section, now: &Json, given: &Json) -> bool {
    let given = given.fields().unwrap_or_default();
    given.iter().all(|(key, value)| {
        let field = section.field(key);
        field.is_some_and(|field| holds(field.map, now.get(key), value))
    })
}

/// What moved between two values of a setting, a line for each.
fn lines_of(field: &Field, was: &Json, is: &Json, ready: &Ready, room: Room) -> Vec<String> {
    let lines = match field.say {
        Some(say) => say(Some(was), Some(is), ready, room),
        None => changes_of(field.label, Some(was), Some(is), field.diffed(), room),
    };
    // One that moved nothing a line can name still says which setting it was.
    match lines.is_empty() {
        true => vec![format!("{} changed", field.label)],
        false => lines,
    }
}

/// What changed since a change left the settings so: of what it named, and nothing beside.
fn since(section: &Section, left: &Json, now: &Json, ready: &Ready) -> Vec<String> {
    let of = |(key, value): &(String, Json)| {
        let field = section.field(key)?;
        if holds(field.map, now.get(key), value) {
            return None;
        }
        let is = named(field.map, now.get(key).unwrap_or(&Json::Null), value);
        Some(lines_of(field, value, &is, ready, Room::Cut))
    };
    let left = left.fields().unwrap_or_default().iter();
    left.filter_map(of).flatten().collect()
}

/// What of a change its section takes, each setting read as its screen takes it.
fn taken(section: &Section, given: &Json) -> Result<Vec<(String, Json)>, ActError> {
    let mut change: Vec<(String, Json)> = Vec::new();
    for (key, value) in given.fields().unwrap_or_default() {
        let Some(field) = section.field(key) else {
            return Err(refused(format!(
                "{} has no setting {key}. Its settings: {}.",
                section.id,
                section.keys()
            )));
        };
        let Some(read) = field.takes.read(value) else {
            return Err(refused(format!(
                "Althar couldn't read {key}: it takes {}.",
                field.words
            )));
        };
        change.push((key.clone(), read));
    }
    Ok(change)
}

impl Settings {
    pub fn new(parts: Parts) -> Self {
        let one = KeyedLock::default();
        Self(Arc::new(Inner { parts, one }))
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&althar_record::rusqlite::Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        let queries = &self.0.parts.queries;
        queries
            .read(Lane::Interactive, |connection, _| read(connection))
            .await
    }

    /// The change an agent asks for, made at once where it lets agents do no more than they did, and otherwise asked of the
    /// person on a card. What is told of it.
    pub async fn change(&self, asking: Asking, asked: Asked) -> Result<String, ActError> {
        let changing = Box::pin(self.changes(asking, asked));
        self.0.one.with_lock("settings", changing).await
    }

    async fn changes(&self, asking: Asking, asked: Asked) -> Result<String, ActError> {
        let Asking {
            project_id,
            thread_id,
            by,
        } = asking;
        let undoing = match asked.undo {
            None => None,
            Some(id) => Some(self.to_undo(&project_id, id).await?),
        };
        let (section, given) = match (&undoing, asked.section, asked.change) {
            (Some(row), ..) => {
                let section =
                    section_of(&row.section).ok_or_else(|| unknown(&row.section, true))?;
                (section, row.before.clone())
            }
            (None, Some(section), Some(change)) => (
                section_of(&section).ok_or_else(|| unknown(&section, true))?,
                change,
            ),
            _ => {
                return Err(refused(
                    "Name the section and give what of it changes, as read_settings shows it; or undo a change by its id.",
                ));
            }
        };
        if section.fields.is_empty() {
            let note = section.note.map(|note| format!(" {note}"));
            return Err(refused(format!(
                "{} has nothing to change here.{}",
                section.title,
                note.unwrap_or_default()
            )));
        }
        let mut change = taken(section, &given)?;
        let (ready, now) = self.look(section, &project_id).await?;
        let mut ready = ready;
        // Undone, a change takes back nothing changed after it, by the person or another.
        if let Some(row) = &undoing
            && !all_hold(section, &now, &row.after)
        {
            return Err(self
                .changed_since(section, &row.after, (&now, ready))
                .await?);
        }
        change.retain(|(key, value)| {
            let map = section.field(key).map(|field| field.map);
            !holds(map.unwrap_or_default(), now.get(key), value)
        });
        let already = || format!("Nothing changed: {} is so already.", section.title);
        if change.is_empty() {
            return Ok(already());
        }
        let mut change = Json::Fields(change);
        if section.id == "althar/skills" {
            change = making::skills_moved(&change, &mut ready)?;
        }
        self.know_accounts(&mut ready, [&now, &change]).await?;
        let left = undoing.as_ref().map(|row| row.after.clone());
        let mut planned = self
            .plan(section, &project_id, (left.clone(), change), ready, false)
            .await?;
        planned.waits = asked.waits;
        let instance = &self.0.parts.instance;
        let actor_id = match by.is_lead {
            true => &instance.system_id,
            false => &instance.coordinator_id,
        };
        let actor_id = actor_id.clone();
        // A skill is on or off in Althar's store, which the record follows: turned off first, as that waits for nobody.
        let turned = match section.id == "althar/skills" && !turns_on(&planned.change) {
            true => match self.turn_skills(&planned.change).await? {
                Some(turned) => turned,
                None => return Err(refused("The skills changed just now: read them again.")),
            },
            false => Vec::new(),
        };
        let undoes = undoing.is_some();
        let made = {
            let (from, by, instance) = (project_id.clone(), by.clone(), instance.clone());
            let thread_id = thread_id.clone();
            let make = move |writing: &Writing<'_>| {
                let made = planned.make(writing, &actor_id, &instance)?;
                if !made.waits.is_empty() {
                    return Err(Unmade::Waits(made.waits, Box::new(made.decided)));
                }
                let moves = made.decided.moves.iter();
                let lines: Vec<_> = moves.flat_map(|one| one.changes.clone()).collect();
                let from = MadeFrom {
                    project_id: &from,
                    thread_id: &thread_id,
                    by: &by,
                    actor_id: &actor_id,
                };
                let id = rows::keep(writing, &from, section, made.decided, &Stands::Made)?;
                if let Some(row) = &undoing {
                    rows::settle(writing, row, Ends::Undone, &instance)?;
                }
                Ok((id, lines, made.after))
            };
            self.0.parts.ledger.write(None, make).await
        };
        if made.is_err() {
            self.turn_back(turned).await;
        }
        match made {
            Ok((id, lines, after)) => {
                self.goes_on(&project_id, after).await;
                let did = if undoes { "Undid" } else { "Changed" };
                Ok(format!(
                    "{did} {}: {}. A line in your thread says so, with Undo; Settings shows it at once. To put it back yourself, change_settings with undo: {id}.",
                    section.title,
                    said(&lines)
                ))
            }
            Err(Unmade::Failed(error)) => Err(error),
            // It changed between the look and the write.
            Err(Unmade::Moot) => {
                let left = left.unwrap_or(Json::Null);
                let (ready, now) = self.look(section, &project_id).await?;
                Err(self.changed_since(section, &left, (&now, ready)).await?)
            }
            Err(Unmade::Nothing) => Ok(already()),
            Err(Unmade::Waits(waits, decided)) => {
                let waits: Vec<_> = waits.into_iter().map(|one| one.words).collect();
                let why = asked.why.map(|why| js::trim(&why).to_owned());
                let why = why.filter(|why| !why.is_empty());
                let asks = move |writing: &Writing<'_>| {
                    let from = MadeFrom {
                        project_id: &project_id,
                        thread_id: &thread_id,
                        by: &by,
                        actor_id: "",
                    };
                    let why = why.as_deref();
                    rows::keep(writing, &from, section, *decided, &Stands::Asked { why })
                };
                self.0.parts.ledger.write(None, asks).await?;
                Ok(format!(
                    "That needs the person's yes ({}), so it waits for them on a card in your thread: it is made once they press it. Say so in a sentence.",
                    waits.join(", ")
                ))
            }
        }
    }

    /// Why a change isn't undone where its settings aren't as it left them: what changed since.
    async fn changed_since(
        &self,
        section: &'static Section,
        left: &Json,
        (now, mut ready): (&Json, Ready),
    ) -> Result<ActError, ActError> {
        self.know_accounts(&mut ready, [now, left]).await?;
        let since = since(section, left, now, &ready);
        Ok(refused(if since.is_empty() {
            // And back again.
            format!(
                "{} changed just now, so that change isn't undone: undo it again.",
                section.title
            )
        } else {
            format!(
                "{} changed again since ({}), so that change isn't undone: read_settings shows how it is now.",
                section.title,
                said(&since)
            )
        }))
    }

    /// The change an agent asks to undo: one of its project or of Althar's own, made and not undone.
    async fn to_undo(&self, project_id: &str, id: String) -> Result<Kept, ActError> {
        let (project_id, named) = (project_id.to_owned(), id.clone());
        let row = self
            .read(move |connection| rows::named(connection, &project_id, &named))
            .await?;
        let Some(row) = row else {
            return Err(refused(format!("There is no change {id} to undo.")));
        };
        if row.state != "done" {
            return Err(refused(format!(
                "That change is {} already: there is nothing to undo.",
                row.state
            )));
        }
        Ok(row)
    }

    /// Asks git what a change to a section needs of it, before the transaction that makes it: where it goes only from what its
    /// settings `stood` as, with that, which must hold there still.
    async fn plan(
        &self,
        section: &'static Section,
        project_id: &str,
        (stood, change): (Option<Json>, Json),
        ready: Ready,
        back: bool,
    ) -> Result<Planned, ActError> {
        let projects = &self.0.parts.projects;
        let steps = making::steps(projects, &ready, project_id, &change, back).await?;
        Ok(Planned {
            section,
            project_id: project_id.to_owned(),
            change,
            stood,
            ready,
            steps,
            waits: None,
        })
    }

    /// Turns skills on or off in Althar's store, as a change to them says, and says which: all of them looked at first, so one
    /// that isn't there, or can't be turned, turns none; and none are where one is so already, as another turned it since.
    async fn turn_skills(&self, change: &Json) -> Result<Option<Turned>, ActError> {
        let named = making::skills_in(change).map(|(id, on)| (id.to_owned(), on));
        let turns: Turned = named.collect();
        let turned = self.0.parts.agents.tools.in_store(move |store| {
            let installs = store.listed()?;
            let on = |id: &str| {
                installs.iter().find_map(|one| match one {
                    Listed::Install(install) if install.id == id => Some(install.active),
                    _ => None,
                })
            };
            if turns.iter().any(|(id, to)| on(id) == Some(*to)) {
                return Ok(None);
            }
            for (at, (id, to)) in turns.iter().enumerate() {
                if let Err(error) = store.set_active(id, *to) {
                    for (id, to) in &turns[..at] {
                        store.set_active(id, !to)?;
                    }
                    return Err(error);
                }
            }
            Ok(Some(turns))
        });
        turned.await.map_err(|error| refused(error.to_string()))
    }

    /// Puts skills back as they were in Althar's store, where the record of turning them wasn't kept.
    async fn turn_back(&self, turned: Turned) {
        if turned.is_empty() {
            return;
        }
        let back = self.0.parts.agents.tools.in_store(move |store| {
            for (id, on) in &turned {
                store.set_active(id, !on)?;
            }
            Ok(())
        });
        if let Err(error) = back.await {
            tracing::error!("Could not put skills back as they were: {error}");
        }
    }

    /// Looks up the accounts there are of each agent a change to which of them work runs on is about.
    async fn know_accounts(&self, ready: &mut Ready, sides: [&Json; 2]) -> Result<(), ActError> {
        let [now, change] = sides;
        if change.get("onlyAccounts").is_none() {
            return Ok(());
        }
        let parts = &self.0.parts.agents;
        for side in [now, change] {
            let only = side.get("onlyAccounts").and_then(Json::fields);
            for (agent_id, _) in only.unwrap_or_default() {
                let is_known = ready.accounts.iter().any(|(id, _)| id == agent_id);
                if is_known || parts.base.agents.find(agent_id).is_none() {
                    continue;
                }
                let there = parts.accounts.of(agent_id).await?.into_iter();
                let there = there.map(|account| account.id).collect();
                ready.accounts.push((agent_id.clone(), there));
            }
        }
        Ok(())
    }

    /// What a change sets going, now that it is kept.
    async fn goes_on(&self, project_id: &str, after: After) {
        let parts = &self.0.parts;
        if let Some(rules) = after.rules {
            rules
                .goes(&parts.permissions, &parts.changes, project_id)
                .await;
        }
        // Each session on an agent turned off hands its thread on from its next turn, and what waits for one goes where its
        // work goes now.
        for (agent_id, off) in &after.agents {
            if *off {
                parts.sessions.leave_agent(agent_id).await;
            }
        }
        if !after.agents.is_empty() {
            parts.agents.plan_usage.retell().await;
        }
        for (agent_id, _) in &after.agents {
            parts.sessions.agent_turned(agent_id);
        }
        if after.places {
            parts.busy.wake();
        }
        if after.workers {
            parts.busy.says_again();
        }
        if after.folders {
            parts.cleanup.sweep_now();
        }
        if after.automations {
            parts.automations.changed();
        }
    }
}

/// Whether a change to the skills turns any on, which waits for the person.
fn turns_on(change: &Json) -> bool {
    making::skills_in(change).any(|(_, on)| on)
}
