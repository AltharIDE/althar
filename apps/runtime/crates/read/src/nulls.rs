//! What a card, or a canvas, says is null, said as null. The contract's schema writes a field that may be left out and one that may be
//! null alike, so a generated type of an answer reads both as none and leaves both out (packages/contracts/scripts/
//! rust.ts), where the TypeScript sends a card as it was worked out: `handed: null`, for one. A null a card is made or
//! kept with goes in what its type keeps beside what it knows, so the card is sent as it was.

use althar_wire::generated::{
    BoardTask, BoardTaskPlan, CanvasDetail, CanvasSummary, ChangeSummary, HeldForLimit, HomeTask,
    IssueChangesCard, IssueDraftCard, ReviewDraftCard, RunItemContent, SessionSummary,
    SmallChangeItemContent, TaskCard, TaskRepositoryHere, ThreadSnapshotTask,
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// A type some of whose nulls its generated form would leave out.
pub trait SaysNulls: DeserializeOwned {
    /// Keeps each null `said` has that the type read as none.
    fn say_nulls(&mut self, said: &Value);
}

/// A card, or a part of one, read with its nulls.
pub fn with_nulls<T: SaysNulls>(said: &Value) -> Result<T, serde_json::Error> {
    let mut read: T = serde_json::from_value(said.clone())?;
    read.say_nulls(said);
    Ok(read)
}

fn keep(extra: &mut Map<String, Value>, said: &Value, keys: &[&str]) {
    for key in keys {
        if said.get(key).is_some_and(Value::is_null) {
            extra.insert((*key).to_owned(), Value::Null);
        }
    }
}

/// What a type keeps beside what it knows, where the one field `key` of it is said as null.
pub fn said_null(key: &str, is_null: bool) -> Map<String, Value> {
    is_null
        .then(|| (key.to_owned(), Value::Null))
        .into_iter()
        .collect()
}

fn part<T: SaysNulls>(part: &mut Option<T>, said: &Value, key: &str) {
    if let (Some(part), Some(said)) = (part, said.get(key)) {
        part.say_nulls(said);
    }
}

/// The fields of a card that may be left out or be null.
const CARD: [&str; 13] = [
    "automation",
    "checksBack",
    "conflictUnchecked",
    "conflictUnsent",
    "handed",
    "handedBack",
    "keptAt",
    "notInWorkspace",
    "reconnects",
    "reviewing",
    "stopped",
    "unshipped",
    "waitsForCheckout",
];

macro_rules! cards {
    ($($card:ident $([$($list:ident)*])?)*) => {$(
        impl SaysNulls for $card {
            fn say_nulls(&mut self, said: &Value) {
                keep(&mut self.extra, said, &CARD);
                part(&mut self.plan, said, "plan");
                part(&mut self.change, said, "change");
                part(&mut self.earlier, said, "earlier");
                part(&mut self.waits, said, "waits");
                $($(self.$list.say_nulls(&said[stringify!($list)]);)*)?
            }
        }
    )*};
}
cards! { BoardTask [here] HomeTask [here] TaskCard }

impl SaysNulls for TaskRepositoryHere {
    fn say_nulls(&mut self, said: &Value) {
        keep(&mut self.extra, said, &["remote"]);
    }
}

impl SaysNulls for BoardTaskPlan {
    fn say_nulls(&mut self, said: &Value) {
        keep(
            &mut self.extra,
            said,
            &["localTaken", "toward", "worksInWhy"],
        );
    }
}

impl SaysNulls for ChangeSummary {
    fn say_nulls(&mut self, said: &Value) {
        keep(&mut self.extra, said, &["conflicts"]);
    }
}

impl SaysNulls for SmallChangeItemContent {
    fn say_nulls(&mut self, said: &Value) {
        keep(&mut self.extra, said, &["reviewer"]);
        keep(&mut self.lead.extra, &said["lead"], &["effort"]);
        part(&mut self.change, said, "change");
    }
}

impl SaysNulls for RunItemContent {
    fn say_nulls(&mut self, said: &Value) {
        keep(
            &mut self.extra,
            said,
            &["runnableId", "name", "branch", "ref"],
        );
    }
}

impl SaysNulls for HeldForLimit {
    fn say_nulls(&mut self, said: &Value) {
        keep(&mut self.extra, said, &["accountId"]);
    }
}

impl SaysNulls for SessionSummary {
    fn say_nulls(&mut self, said: &Value) {
        keep(&mut self.extra, said, &["nextLead", "standsIn"]);
    }
}

impl SaysNulls for ThreadSnapshotTask {
    fn say_nulls(&mut self, said: &Value) {
        const TASK: [&str; 12] = [
            "checksBack",
            "conflictUnchecked",
            "conflictUnsent",
            "end",
            "goal",
            "handedBack",
            "madeChangeAt",
            "notInWorkspace",
            "placing",
            "review",
            "unshipped",
            "workerId",
        ];
        keep(&mut self.extra, said, &TASK);
        self.changes.say_nulls(&said["changes"]);
        self.here.say_nulls(&said["here"]);
        part(&mut self.waits, said, "waits");
    }
}

impl SaysNulls for CanvasSummary {
    fn say_nulls(&mut self, said: &Value) {
        keep(&mut self.extra, said, &["chat", "saved", "seen"]);
    }
}

impl SaysNulls for CanvasDetail {
    fn say_nulls(&mut self, said: &Value) {
        self.summary.say_nulls(&said["summary"]);
    }
}

impl<T: SaysNulls> SaysNulls for Vec<T> {
    fn say_nulls(&mut self, said: &Value) {
        for (one, said) in self.iter_mut().zip(said.as_array().into_iter().flatten()) {
            one.say_nulls(said);
        }
    }
}

impl SaysNulls for ReviewDraftCard {
    fn say_nulls(&mut self, said: &Value) {
        keep(&mut self.extra, said, &["automation"]);
    }
}

impl SaysNulls for IssueDraftCard {
    fn say_nulls(&mut self, said: &Value) {
        keep(&mut self.extra, said, &["waitingUntil"]);
    }
}

impl SaysNulls for IssueChangesCard {
    fn say_nulls(&mut self, said: &Value) {
        keep(&mut self.extra, said, &["noteUrl", "task"]);
        for (at, issue) in self.issues.iter_mut().enumerate() {
            keep(&mut issue.extra, &said["issues"][at], &["became", "from"]);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_card_is_said_with_the_nulls_it_was_kept_with() {
        let card = json!({
            "taskId": "t", "threadId": "h", "title": "A", "slug": "a", "phase": "planned", "kind": "change",
            "handed": null, "issue": null, "step": null, "summary": null, "lead": null, "leadModel": null,
            "branch": null, "startedAt": null, "waits": null, "queued": null,
            "plan": { "id": "p", "steps": [], "startsAt": null, "reason": null, "end": null, "worksInWhy": null },
            "change": null, "changed": null, "here": [], "state": "open", "createdAt": "c", "settledAt": null,
        });
        let read: BoardTask = with_nulls(&card).unwrap();
        let said = serde_json::to_value(&read).unwrap();
        assert_eq!(said["handed"], Value::Null);
        assert!(said.as_object().unwrap().contains_key("handed"));
        assert!(!said.as_object().unwrap().contains_key("unshipped"));
        assert!(said["plan"].as_object().unwrap().contains_key("worksInWhy"));
        assert!(!said["plan"].as_object().unwrap().contains_key("toward"));
        // Each key once, those the type itself writes as null among them.
        let text = serde_json::to_string(&read).unwrap();
        assert_eq!(text.matches("\"change\":").count(), 1);
        assert_eq!(text.matches("\"handed\":").count(), 1);
    }
}
