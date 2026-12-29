//! Who said something on a change, for who hears it (`voiceOf`, `repliesOf`, packages/runtime/src/workflow/changes/
//! listening.ts).

use std::collections::HashSet;

use althar_connectors::model::Person;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::said_words::from_althar;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;

/// Whose words something said on a change is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    /// Althar, in a reply it posted: by its receipt, or, when that was lost, its signature on the account's own comment.
    Althar,
    Bot,
    /// The person, whose account the connection is.
    Person,
    /// One of the repository's people.
    Member,
    /// Anyone else, as on a public repository.
    Outsider,
}

/// What a voice is told by, of a comment or a review alike.
#[derive(Clone, Copy, Debug)]
pub struct Spoke<'a> {
    pub id: &'a str,
    pub author: &'a Person,
    /// Whether they are one of the repository's people, as its host says.
    pub member: bool,
    pub body: &'a str,
}

/// Whose words they are, on the connection of `account_id`, given the replies Althar posted.
pub fn voice_of(said: Spoke<'_>, account_id: &str, replies: &HashSet<String>) -> Voice {
    let author = said.author;
    let mine = author.id == account_id;
    if replies.contains(said.id) || (mine && from_althar(said.body)) {
        Voice::Althar
    } else if author.bot {
        Voice::Bot
    } else if mine {
        Voice::Person
    } else if said.member {
        Voice::Member
    } else {
        Voice::Outsider
    }
}

/// The ids of the replies Althar posted on a change, from their receipts.
pub fn replies_of(connection: &Connection, link_id: &str) -> Result<HashSet<String>, ReadError> {
    let kept: Vec<String> = rows(
        connection,
        "SELECT m.response FROM mutation_receipts m JOIN work_items w ON w.id = m.work_item_id
            WHERE w.subject_type = 'external_link' AND w.subject_id = ?1 AND m.operation = 'reply' AND m.response IS NOT NULL",
        [link_id],
        |row| row.get(0),
    )?;
    let ids = kept.iter().filter_map(|kept| {
        let kept = Json::parse(kept).ok()?;
        match kept.get("id")? {
            Json::Text(id) => Some(id.clone()),
            Json::Number(id) => Some(althar_connectors::json::Num(*id).to_string()),
            _ => None,
        }
    });
    Ok(ids.collect())
}
