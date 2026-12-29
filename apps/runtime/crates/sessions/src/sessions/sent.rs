//! What goes to an agent beside the words of an input, and where its thread shows it (`imagesFor`, `sentWithRequest` and
//! `shownWhereRead`, packages/runtime/src/sessions/sessions.ts).

use std::collections::HashMap;

use althar_agents::connection::{PromptFile, PromptImage};
use althar_record::Writing;
use althar_record::rusqlite::params_from_iter;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::items::{At, add_item, move_to_end};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError, content};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::Core;
use super::running::Running;
use crate::state::prompt::SentWith;
use crate::state::thread::TaskThread;
use crate::state::words::passed_on_of;
use crate::turns::steering::Images;

/// The images sent with some inputs, for an agent.
#[derive(Clone, Debug, Default)]
pub(super) struct SentImages {
    pub images: Images,
    /// How many of each input's it doesn't get: all of them where it takes none, else any no longer kept.
    pub withheld: HashMap<String, usize>,
}

/// What the person sent with what a task was asked for.
#[derive(Clone, Debug, Default)]
pub(super) struct SentAsking {
    pub images: Vec<PromptImage>,
    pub files: Vec<PromptFile>,
    pub withheld: usize,
    pub gone: usize,
}

impl SentAsking {
    pub fn count(&self) -> SentWith {
        SentWith {
            images: self.images.len(),
            files: self.files.len(),
            withheld: self.withheld,
            gone: self.gone,
        }
    }
}

/// `?1, ?2, …` for a list of ids.
fn places(count: usize) -> String {
    let each: Vec<String> = (1..=count).map(|n| format!("?{n}")).collect();
    each.join(", ")
}

/// An input a turn gives its agent, as its thread shows it.
pub(super) struct Shown<'a> {
    pub id: &'a str,
    pub body: &'a str,
    /// A turn gave it to an agent before: it stays where that one read it.
    pub given: bool,
}

impl Core {
    /// The images sent with each input, from the store, in order.
    pub(super) async fn images_for(
        &self,
        input_ids: &[String],
        takes: bool,
    ) -> Result<SentImages, ReadError> {
        if input_ids.is_empty() {
            return Ok(SentImages::default());
        }
        let ids = input_ids.to_vec();
        let kept = self.reads.run(Lane::Interactive, move |connection| {
            let query = format!(
                "SELECT ii.user_input_id, a.sha256, a.media_type
                FROM user_input_images ii JOIN artifacts a ON a.id = ii.artifact_id
                WHERE ii.user_input_id IN ({}) ORDER BY ii.user_input_id, ii.position",
                places(ids.len())
            );
            rows(connection, &query, params_from_iter(&ids), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
        });
        let kept = kept.await?;
        if kept.is_empty() {
            return Ok(SentImages::default());
        }
        let artifacts = self.artifacts.clone();
        let read = on_disk(move || {
            let mut sent = SentImages::default();
            for (input, sha256, mime_type) in kept {
                match takes.then(|| artifacts.read(&sha256)).flatten() {
                    None => *sent.withheld.entry(input).or_default() += 1,
                    Some(bytes) => sent.images.entry(input).or_default().push(PromptImage {
                        data: STANDARD.encode(bytes),
                        mime_type,
                    }),
                }
            }
            sent
        });
        Ok(read.await.unwrap_or_default())
    }

    /// The images and files the person sent with what a task was asked for, in their messages to the coordinator, for the
    /// turn that gives its lead its brief.
    pub(super) async fn sent_asking(
        &self,
        thread: &TaskThread,
        takes: bool,
    ) -> Result<SentAsking, ReadError> {
        let task = thread.task_id.clone();
        let ids = self.reads.run(Lane::Interactive, move |connection| {
            let asked = "SELECT user_input_id FROM task_request_inputs WHERE task_id = ?1 ORDER BY position";
            rows(connection, asked, [task], |row| row.get::<_, String>(0))
        });
        let ids = ids.await?;
        let mut sent = self.images_for(&ids, takes).await?;
        let files = self.files.of_request(&thread.thread_id, &thread.task_id);
        let (files, gone) = files.await?;
        Ok(SentAsking {
            images: (ids.iter())
                .flat_map(|id| sent.images.remove(id).unwrap_or_default())
                .collect(),
            files,
            withheld: sent.withheld.values().sum(),
            gone,
        })
    }
}

/// The thread shows what a turn gives the agent where the agent reads it, in the order it reads it: once the turn before
/// has ended, not where it was sent. What the person said moves to the end of the thread, unless nothing but what comes
/// after it in this turn follows it already; what the coordinator passed on is said now (a lead mid-turn reads it only once
/// that turn ends, and one that isn't running only once one starts). What an earlier turn gave an agent stays where that one
/// read it.
pub(super) fn show_where_read(
    writing: &Writing<'_>,
    running: &Running,
    turn_id: &str,
    inputs: &[Shown<'_>],
) -> Result<(), ActError> {
    let fresh: Vec<&Shown<'_>> = inputs.iter().filter(|input| !input.given).collect();
    if fresh.is_empty() {
        return Ok(());
    }
    let (project_id, thread_id) = (running.project_id(), running.thread_id());
    let items: Vec<(String, String)> = writing.read(|connection| {
        let query = format!(
            "SELECT user_input_id, id FROM thread_items WHERE user_input_id IN ({}) AND thread_id = ?{}",
            places(fresh.len()),
            fresh.len() + 1
        );
        let of = fresh.iter().map(|input| input.id).chain([thread_id]);
        rows(connection, &query, params_from_iter(of), |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .map_err(ActError::from)
    })?;
    let items_of = |input: &Shown<'_>| {
        let id = input.id.to_owned();
        let own = items.iter().filter(move |(of, _)| *of == id);
        own.map(|(_, item)| item.as_str())
    };
    for (at, input) in fresh.iter().enumerate() {
        // What the coordinator passed on, by the words it is passed on with: Althar writes the input for it, as for every
        // quiet one.
        if let Some((from, words)) = passed_on_of(input.body) {
            let at = running.at(Some(turn_id));
            let relayed = content! { Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("From {from}:"),
                "description" => words,
                "role" => "relayed",
            };
            add_item(writing, &at, &relayed)?;
        }
        let after: Vec<&str> = (fresh[at + 1..].iter())
            .flat_map(|after| items_of(after))
            .collect();
        for item in items_of(input) {
            move_to_end(writing, project_id, thread_id, item, &after)?;
        }
    }
    Ok(())
}

impl Running {
    /// Where something of the session's goes in its thread: of a turn, where it is one's.
    pub(super) fn at(&self, turn_id: Option<&str>) -> At {
        At {
            project_id: self.project_id().to_owned(),
            thread_id: self.thread_id().to_owned(),
            session_id: Some(self.session_id.clone()),
            delivery_id: turn_id.map(str::to_owned),
        }
    }
}
