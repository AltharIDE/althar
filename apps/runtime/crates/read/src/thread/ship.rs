//! A Ship's route (packages/runtime/src/workflow/runs/shipRoute.ts): whether its review comes first, and how far it goes,
//! as a push, ready for review, or merged; the task's own, which a press without one takes, and that of a Ship under way
//! with the stop it is at.

use serde_json::{Value, json};

use crate::json::{is_true, parse, text, text_or_none};

const FAR: [&str; 3] = ["push", "ready", "merge"];

/// A route, as it was chosen or as a task's ending says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub review: bool,
    pub far: String,
}

impl Route {
    pub fn read(kept: &Value) -> Option<Self> {
        let far = text_or_none(kept, "far").filter(|far| FAR.contains(far))?;
        Some(Self {
            review: kept.get("review")?.as_bool()?,
            far: far.to_owned(),
        })
    }

    fn said(&self) -> Value {
        json!({ "review": self.review, "far": self.far })
    }
}

/// Steps, each with its kind and whether it is skipped; none where one doesn't read.
fn steps(parameters: &Value) -> Option<&Vec<Value>> {
    let steps = parameters.get("steps")?.as_array()?;
    let reads = |step: &Value| {
        text_or_none(step, "key").is_some() && step.get("skipped").is_none_or(Value::is_boolean)
    };
    steps.iter().all(reads).then_some(steps)
}

/// A key that may be left out, and otherwise is one of these.
fn may_be(value: &Value, key: &str, one: impl Fn(&Value) -> bool) -> bool {
    value.get(key).is_none_or(one)
}

fn end_reads(parameters: &Value) -> bool {
    may_be(parameters, "end", |end| end.is_null() || end.is_string())
        && may_be(parameters, "reviewAfterMerge", Value::is_boolean)
}

fn has_review(steps: &[Value]) -> bool {
    let review = |step: &Value| text(step, "key") == "review" && !is_true(step, "skipped");
    steps.iter().any(review)
}

/// A plan, as far as a Ship goes by it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Planned {
    /// It has a reviewer who reads before the work goes up, not only after the merge.
    pub reviewable: bool,
    pub end: Option<String>,
    /// Its work stays here.
    pub here: bool,
}

/// None where the parameters aren't a plan's.
pub fn planned_of(parameters: &str) -> Option<Planned> {
    let kept = parse(parameters);
    let steps = steps(&kept)?;
    (end_reads(&kept) && may_be(&kept, "here", Value::is_boolean)).then(|| Planned {
        reviewable: !is_true(&kept, "reviewAfterMerge") && has_review(steps),
        end: text_or_none(&kept, "end").map(str::to_owned),
        here: is_true(&kept, "here"),
    })
}

/// Whether merging an open pull request, as its host last said, needs an approval from someone else.
pub fn approval_short(snapshot: &str) -> bool {
    let kept = parse(snapshot);
    if text(&kept, "state") != "open" {
        return false;
    }
    let needs = kept.pointer("/rules/needs").and_then(Value::as_array);
    let needs = needs.map_or(&[][..], Vec::as_slice);
    let reads = |need: &Value| {
        ["kind", "state"]
            .iter()
            .all(|key| text_or_none(need, key).is_some())
            && ["have", "need"]
                .iter()
                .all(|key| may_be(need, key, Value::is_number))
    };
    let short = |need: &Value| {
        let count = |key| need.get(key).and_then(Value::as_f64);
        text(need, "kind") == "approvals"
            && match count("need") {
                Some(needs) => count("have").unwrap_or(0.0) < needs,
                None => ["unmet", "waiting"].contains(&text(need, "state")),
            }
    };
    needs.iter().all(reads) && needs.iter().any(short)
}

/// The route a Ship takes when none is chosen for it: the person's default, else what the task's ending says, bent where
/// the task makes a stop pointless.
pub fn route_of(
    chosen: Option<Route>,
    reviewable: bool,
    end: Option<&str>,
    approval_short: bool,
) -> Value {
    let far = if end == Some("ready") {
        "ready"
    } else {
        "push"
    };
    let wanted = chosen.unwrap_or(Route {
        review: true,
        far: far.to_owned(),
    });
    let bent = wanted.far == "merge" && approval_short;
    let route = Route {
        review: wanted.review && reviewable,
        far: if bent { "ready".to_owned() } else { wanted.far },
    };
    json!({
        "route": route.said(),
        "reviewable": reviewable,
        "bent": bent.then_some("approval"),
    })
}

/// A Ship under way, from its running run's parameters and the step it is on: its route, as changed since, and its stop.
/// None for a review added after the work went up, which sends nothing.
pub fn under_way(parameters: &str, step: Option<&str>) -> Option<Value> {
    let run = parse(parameters);
    let steps = steps(&run)?;
    let ships = run.get("ships")?;
    let kept_route = ships.get("route").map(Route::read);
    let waiting = |all: &Value| {
        all.as_array()
            .is_some_and(|all| all.iter().all(Value::is_string))
    };
    let reads = end_reads(&run)
        && ships.is_object()
        && kept_route != Some(None)
        && ["merges", "reviewOnly"]
            .iter()
            .all(|key| may_be(ships, key, Value::is_boolean))
        && may_be(ships, "at", |at| at == "ready" || at == "merge")
        && may_be(ships, "waiting", waiting);
    if !reads || is_true(ships, "reviewOnly") {
        return None;
    }
    let reviews = has_review(steps);
    let at = match (text_or_none(ships, "at"), step) {
        (Some(at), _) => at,
        (None, Some("review" | "settle")) => "review",
        (None, Some("publish")) => "push",
        _ if reviews && !is_true(&run, "reviewAfterMerge") => "review",
        _ => "push",
    };
    // One admitted before routes went as far as its ending said, or merged for Review and merge.
    let route = kept_route.flatten().unwrap_or_else(|| Route {
        review: reviews,
        far: match text(&run, "end") {
            _ if is_true(ships, "merges") => "merge",
            "ready" => "ready",
            _ => "push",
        }
        .to_owned(),
    });
    let mut said = json!({ "route": route.said(), "at": at });
    if at == "merge" {
        said["waiting"] = ships.get("waiting").cloned().unwrap_or_else(|| json!([]));
    }
    Some(said)
}
