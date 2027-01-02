//! What a step that waits keeps of its wait, in its attempt's output (`Waiting` and `CheckoutHold`,
//! packages/runtime/src/workflow/runs/runRecords.ts): how it starts once it has what it waits for, and since when it waits.

use althar_kit::js::date_parse;
use althar_record::fields;
use althar_record::json::Json;

use super::leading::Onto;

/// A step's wait, as it is kept.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Waiting {
    /// How it starts, with what that takes.
    pub place: Json,
    pub since: String,
    /// What the person agreed of the checkouts it waits for, as they were then.
    pub consents: Option<Json>,
}

impl Waiting {
    /// As it was kept; one Althar can't read carries on as after a restart, from `now`.
    pub fn read(output: Option<&str>, now: &str) -> Self {
        let kept = output.and_then(|output| Json::parse(output).ok());
        let read = kept.and_then(|kept| {
            let place = kept.get("place")?;
            if !matches!(place, Json::Fields(_) | Json::List(_)) {
                return None;
            }
            Some(Self {
                place: place.clone(),
                since: kept.text_of("since")?.to_owned(),
                consents: kept.get("consents").cloned(),
            })
        });
        read.unwrap_or_else(|| Self {
            place: fields! { "how" => "restart" },
            since: now.to_owned(),
            consents: None,
        })
    }

    /// Whether it goes on as the person answered.
    pub fn is_answered(&self) -> bool {
        matches!(self.how(), "answered" | "handed")
    }

    /// How it starts: afresh, resumed, answered, and so on.
    pub fn how(&self) -> &str {
        self.place.text_of("how").unwrap_or_default()
    }
}

/// How a first step starts: on its plan's lead, or on the `lead` picked for it as it was carried on before its folder was made.
pub(super) fn starts_on(lead: Option<&Onto>) -> Json {
    let lead = lead.map(|lead| {
        fields! {
            "agentId" => &lead.agent_id,
            "model" => lead.model.clone(),
            "effort" => lead.effort.clone(),
            "accountId" if lead.account_id.clone(),
        }
    });
    fields! { "how" => "start", "lead" if lead }
}

/// The lead picked for a first step that waits, where not its plan's.
pub(super) fn picked_in(place: &Json) -> Option<Onto> {
    let lead = place.get("lead")?;
    let text = |name: &str| lead.text_of(name).map(str::to_owned);
    Some(Onto {
        agent_id: text("agentId")?,
        model: text("model"),
        effort: text("effort"),
        account_id: text("accountId"),
        said: None,
    })
}

/// When a wait began, in milliseconds; `now` where that can't be read.
pub(super) fn waited_since(since: &str, now: i64) -> i64 {
    date_parse(since).unwrap_or(now)
}
