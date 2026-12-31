//! What a Ship's run keeps of it, in its plan's parameters (`PlanParameters.ships`, packages/runtime/src/store/plans/
//! parameters.ts): what it sends and how far it goes, as the run has it now.

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_read::thread::ship::Route;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;

use crate::changes::shipping::{Heads, Sending};

/// A plan's fields, in the order its schema writes them, as every rewrite of it does.
const PLAN: &[&str] = &[
    "steps",
    "reason",
    "end",
    "endChosen",
    "here",
    "workspaceOnly",
    "aside",
    "publishes",
    "ships",
    "smallChange",
    "preset",
    "reviewAfterMerge",
    "reads",
    "worksIn",
    "worksInWhy",
    "reviewerNote",
    "leadChanged",
];
const STEP: &[&str] = &["key", "agentId", "model", "effort", "skipped"];
const NOTE: &[&str] = &["agentId", "model", "why"];
const SHIPS: &[&str] = &[
    "from",
    "openDraft",
    "heads",
    "snapshots",
    "rebranching",
    "merges",
    "route",
    "at",
    "mergeHeads",
    "only",
    "next",
    "nextHeads",
    "left",
    "seen",
    "reviewOnly",
    "stays",
];
const ROUTE: &[&str] = &["review", "far"];

/// An object's fields of these names, in their order; anything else as it is.
fn picked(kept: &Json, names: &[&str]) -> Json {
    match kept.fields() {
        None => kept.clone(),
        Some(_) => {
            let names = names.iter();
            let picked = names.filter_map(|&name| Some((name.to_owned(), kept.get(name)?.clone())));
            Json::Fields(picked.collect())
        }
    }
}

/// A plan's parameters as they are read and written again: only what its schema names, in its order.
pub(super) fn plan_of(text: &str) -> Result<Json, ReadError> {
    let unreadable = |why: String| ReadError::unreadable("a run’s parameters", why);
    let kept = Json::parse(text).map_err(|error| unreadable(error.to_string()))?;
    let mut plan = picked(&kept, PLAN);
    let Some(Json::List(steps)) = plan.get_mut("steps") else {
        return Err(unreadable("no steps".to_owned()));
    };
    for step in steps {
        *step = picked(step, STEP);
    }
    for (name, names) in [("ships", SHIPS), ("reviewerNote", NOTE)] {
        if let Some(part) = plan.get_mut(name) {
            *part = picked(part, names);
        }
    }
    if let Some(route) = plan
        .get_mut("ships")
        .and_then(|ships| ships.get_mut("route"))
    {
        *route = picked(route, ROUTE);
    }
    Ok(plan)
}

pub(super) fn is(kept: &Json, name: &str) -> bool {
    kept.get(name) == Some(&Json::Bool(true))
}

fn steps(plan: &Json) -> &[Json] {
    match plan.get("steps") {
        Some(Json::List(steps)) => steps,
        _ => &[],
    }
}

/// Whether it has a review step that isn't skipped.
pub(super) fn has_review(plan: &Json) -> bool {
    let review = |step: &Json| step.text_of("key") == Some("review") && !is(step, "skipped");
    steps(plan).iter().any(review)
}

/// Whether a Ship of this plan has a review before the work goes up: a reviewer, and not one that reads only after the merge.
pub(super) fn reviews_before(plan: &Json) -> bool {
    !is(plan, "reviewAfterMerge") && has_review(plan)
}

pub(super) fn route_json(route: &Route) -> Json {
    althar_record::fields! { "review" => route.review, "far" => route.far.as_str() }
}

fn texts(kept: Option<&Json>) -> Option<Vec<String>> {
    let Some(Json::List(all)) = kept else {
        return None;
    };
    let text = |one: &Json| match one {
        Json::Text(text) => Some(text.clone()),
        _ => None,
    };
    Some(all.iter().filter_map(text).collect())
}

/// Text by a name of its own: a folder, or an address.
pub(super) fn by_folder(kept: Option<&Json>) -> Option<Heads> {
    let all = kept?.fields()?.iter();
    let of = |(folder, head): &(String, Json)| match head {
        Json::Text(head) => Some((folder.clone(), head.clone())),
        _ => None,
    };
    Some(all.filter_map(of).collect())
}

/// A Ship, as its run keeps it.
#[derive(Clone, Debug)]
pub(super) struct Ship {
    /// The folders of the change it sends, where its task has several.
    pub only: Option<Vec<String>>,
    pub heads: Option<Heads>,
    /// The copies its last review read, until each is a commit.
    pub snapshots: Option<Heads>,
    /// The changes that ship after it, each its folders' ids joined by commas.
    pub next: Vec<String>,
    /// The commit each of those was at as the person pressed Ship, by folder; none once they are given up.
    pub next_heads: Option<Heads>,
    /// The folders of changes it leaves to the person, their pull requests from a branch only they push to: nothing of them goes
    /// up, is marked ready or merges, and what it did says so.
    pub left: Vec<String>,
    /// The commit each open pull request of the task's was at as the person pressed Ship, by address: at its merge stop, one
    /// merges at that or at what Althar sent it since, never at what someone else pushed there.
    pub seen: Option<Heads>,
    pub route: Option<Route>,
    pub merges: bool,
    pub open_draft: bool,
    pub review_only: bool,
    /// Its task came to stay here while it shipped.
    pub stays: bool,
    /// The stop past its push it has reached: `ready` or `merge`.
    pub at: Option<String>,
    /// The commit each pull request at its merge stop merges at, by address, those beneath them in their stacks too: what it had
    /// as the Ship came to it.
    pub merge_heads: Option<Heads>,
    /// A branch it was moving as an earlier runtime stopped, which only that one can put back.
    pub rebranching: bool,
}

impl Ship {
    pub fn of(plan: &Json) -> Option<Self> {
        let ships = plan.get("ships")?;
        let route = ships.get("route").and_then(|route| {
            Some(Route {
                review: is(route, "review"),
                far: route.text_of("far")?.to_owned(),
            })
        });
        Some(Self {
            only: texts(ships.get("only")),
            heads: by_folder(ships.get("heads")),
            snapshots: by_folder(ships.get("snapshots")),
            next: texts(ships.get("next")).unwrap_or_default(),
            next_heads: by_folder(ships.get("nextHeads")),
            left: texts(ships.get("left")).unwrap_or_default(),
            seen: by_folder(ships.get("seen")),
            route,
            merges: is(ships, "merges"),
            open_draft: is(ships, "openDraft"),
            review_only: is(ships, "reviewOnly"),
            stays: is(ships, "stays"),
            at: ships.text_of("at").map(str::to_owned),
            merge_heads: by_folder(ships.get("mergeHeads")),
            rebranching: (ships.get("rebranching"))
                .and_then(Json::fields)
                .is_some_and(|moves| !moves.is_empty()),
        })
    }

    /// How far it goes; none for one admitted before routes, which said merging alone.
    pub fn far(&self) -> Option<&str> {
        let route = self.route.as_ref().map(|route| route.far.as_str());
        route.or(self.merges.then_some("merge"))
    }

    /// Out of what it sends, what it leaves to the person.
    pub fn leaves_out(&mut self) {
        let left = self.left.clone();
        self.without(&left);
    }

    pub fn without(&mut self, folders: &[String]) {
        if let Some(heads) = &mut self.heads {
            heads.retain(|(folder, _)| !folders.contains(folder));
        }
    }

    pub fn sending(&self) -> Sending<'_> {
        Sending {
            only: self.only.as_deref(),
            heads: self.heads.as_deref().unwrap_or_default(),
        }
    }
}

/// Whether what Merge now sends is owed a review after its merge: its task has a reviewer, before the work ships or after.
pub(super) fn owes_review(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let kept: Option<String> = first(
        connection,
        "SELECT parameters FROM task_plans WHERE task_id = ?1 ORDER BY proposed_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let Some(plan) = kept.as_deref().map(plan_of).transpose()? else {
        return Ok(false);
    };
    let after = is(&plan, "reviewAfterMerge");
    let review =
        |step: &Json| step.text_of("key") == Some("review") && (after || !is(step, "skipped"));
    Ok(steps(&plan).iter().any(review))
}
