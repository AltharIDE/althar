//! What a task's lead and the coordinator call of issues on the person's trackers (packages/runtime/src/connections/issues/
//! issues.ts, `readIssues`; coordinator/coordinator.ts, `findIssues` and `draftIssue`; workflow/tasks/issueChanges.ts,
//! `changeTool`, `changesTool` and `commentTool`). What each tool is, its words and its input, is the catalog's.

use std::sync::{Arc, OnceLock};

use althar_connectors::model::{IssueQuery, IssueState, Priority, StatusCategory, StatusWanted};
use althar_domain::{IssueChangeState, IssueDraftState};
use althar_kit::js::{date_parse, trim};
use althar_record::json::Json;
use althar_rt_place::code_hosts::said_words::DESCRIPTION_LENGTH;
use althar_rt_place::connections::{IssueRead, Next, Unread, Within};
use althar_rt_place::issues::fields::{Wanted, texts};
use althar_rt_place::issues::keys::{key_range, keys_in, keys_of};
use althar_rt_place::issues::words::{found_line, length_among};
use althar_rt_store::items::change_words::{line_words, lines_of};
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::{Failure, Fault};
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call, Handlers};
use futures_util::stream::{self, StreamExt as _};

use super::Drafts;
use super::changes::{Entry, Row};
use super::drafting::ToDraft;
use super::issue::Row as Draft;
use super::proposing::{By, Proposed, Target, refused, why_not};
use crate::changes::refusal_of;
use crate::failed::Failed;

/// How many issues one read reads at most.
const READ_AT_ONCE: usize = 25;

/// How many issues one change, or one comment, of a lead's goes to at most.
const BATCH: usize = 50;

/// How many issues a page of a search has, unless it says, and at most.
const LISTED: f64 = 50.0;
const LISTED_MOST: f64 = 100.0;

/// How many of the issues a lead names are read at once.
const READING: usize = 4;

/// The tools for issues, once there is all they stand on: they are served before. Cloning it shares it.
#[derive(Clone, Default)]
pub struct IssueTools(Arc<OnceLock<Stood>>);

/// What they stand on, with the runtime's words for what didn't go.
type Stood = (Drafts, fn(Failed) -> Fault);

/// A call as its tool takes it: who calls, and what it was given, as the record keeps it.
struct Asked {
    access: Access,
    given: Json,
}

impl Asked {
    fn text(&self, name: &str) -> Option<&str> {
        self.given.text_of(name)
    }

    fn is(&self, name: &str) -> Option<bool> {
        match self.given.get(name) {
            Some(Json::Bool(is)) => Some(*is),
            _ => None,
        }
    }

    /// The issues it names, `issue` first, then each of `issues`.
    fn named(&self) -> Vec<String> {
        let one = self.text("issue").map(str::to_owned);
        one.into_iter()
            .chain(texts(&self.given, "issues"))
            .collect()
    }

    fn is_coordinators(&self) -> bool {
        self.access.role == Role::Coordinator
    }
}

impl IssueTools {
    /// The runtime has all of it; `says` is its words for what didn't go.
    pub fn stand_on(&self, drafts: Drafts, says: fn(Failed) -> Fault) {
        // The runtime makes one; a second would change nothing.
        let _ = self.0.set((drafts, says));
    }

    /// What a call does over them.
    async fn done<F, Fut>(self, call: Call, does: F) -> Result<Answer, Failure>
    where
        F: FnOnce(Drafts, Asked) -> Fut,
        Fut: Future<Output = Result<String, Failed>>,
    {
        let Some((drafts, says)) = self.0.get().cloned() else {
            let starting = "Althar is still starting. Call it again.";
            return Err(Failure::Refused(starting.to_owned()));
        };
        // What an agent sent is JSON, so it reads as what the record keeps.
        let given = (call.input.as_ref()).and_then(|input| Json::parse(&written(input)).ok());
        let asked = Asked {
            access: call.access,
            given: given.unwrap_or(Json::Null),
        };
        let done = Box::pin(does(drafts, asked)).await;
        done.map(Answer::Text).map_err(|error| match error {
            Failed::Refused(words) => Failure::Refused(words.into_owned()),
            error => match refusal_of(&error) {
                Some(words) => Failure::Refused(words),
                None => Failure::Failed(says(error)),
            },
        })
    }
}

/// The tools done here, with what each answers.
pub fn handlers<A>(tools: &IssueTools) -> Handlers<A> {
    let [reads, own_reads, finds, drafts] = std::array::from_fn(|_| tools.clone());
    let [changes, several, comments] = std::array::from_fn(|_| tools.clone());
    let read = |drafts: Drafts, asked: Asked| async move { drafts.read_issues(&asked).await };
    Handlers::default()
        .with("read_issue (lead)", move |call| {
            own_reads.clone().done(call, read)
        })
        .with("read_issue (coordinator)", move |call| {
            reads.clone().done(call, read)
        })
        .with("find_issues", move |call| {
            finds.clone().done(call, |drafts, asked| async move {
                drafts.find_issues(&asked).await
            })
        })
        .with("draft_issue", move |call| {
            drafts.clone().done(call, |drafts, asked| async move {
                drafts.draft_issue(&asked).await
            })
        })
        .with("change_issue", move |call| {
            changes.clone().done(call, |drafts, asked| async move {
                drafts.change_issue_of(&asked).await
            })
        })
        .with("change_issues", move |call| {
            several.clone().done(call, |drafts, asked| async move {
                drafts.change_issues(&asked).await
            })
        })
        .with("comment_on_issue", move |call| {
            comments.clone().done(call, |drafts, asked| async move {
                drafts.comment_on_issue(&asked).await
            })
        })
}

fn wanted_of(given: &Json) -> Result<Wanted, Failed> {
    Wanted::asked(given).map_err(refused)
}

impl Drafts {
    /// On whose word an agent's card is made, in its thread.
    fn by(&self, access: &Access, direct: bool) -> By {
        let instance = &self.0.instance;
        let (word, actor) = match access.role {
            Role::Coordinator => ("coordinator", &instance.coordinator_id),
            _ => ("lead", &instance.system_id),
        };
        By {
            project_id: access.project_id.clone(),
            thread_id: access.thread_id.clone(),
            actor_id: actor.clone(),
            word,
            direct,
        }
    }

    /// `read_issue`: one or several, by key, link or run of keys, each in words: one with its latest comments, several without
    /// unless asked, to keep it short.
    async fn read_issues(&self, asked: &Asked) -> Result<String, Failed> {
        let wanted = asked.named();
        if wanted.is_empty() {
            return Err(refused(
                "Say which issue, by its key or link, as issue; or several as issues.",
            ));
        }
        let named = wanted.join(", ");
        let is_one =
            || wanted.len() == 1 && wanted.first().is_some_and(|one| key_range(one).is_none());
        let comments = asked.is("comments").unwrap_or_else(is_one);
        let mut each: Vec<String> = Vec::new();
        for one in keys_in(wanted.iter().map(String::as_str)) {
            if !each.contains(&one) {
                each.push(one);
            }
        }
        if each.is_empty() {
            let unread = Unread::NotFound(String::new());
            return Err(refused(unread.refusal(&named)));
        }
        if each.len() > READ_AT_ONCE {
            let count = each.len();
            return Err(refused(format!(
                "That is {count} issues: read at most {READ_AT_ONCE} at once."
            )));
        }
        let length = match each.len() {
            1 => DESCRIPTION_LENGTH,
            count => length_among(count),
        };
        let project = &asked.access.project_id;
        let bound = self.0.bound(project).await?;
        let of = (project.as_str(), bound.as_deref());
        let said = (self.0.connections).issues_said(&each, of, (comments, length));
        said.await.map_err(|unread| refused(unread.refusal(&named)))
    }

    /// `find_issues`: issues as a search narrows them, a line each, and where to read on from; each tracker it couldn't read
    /// or didn't search said as such, never as none found.
    async fn find_issues(&self, asked: &Asked) -> Result<String, Failed> {
        let (query, within, from) = sought(asked)?;
        let project = &asked.access.project_id;
        let bound = self.0.bound(project).await?;
        let found = (self.0.connections)
            .search_issues(project, bound.as_deref(), (&query, &within), from)
            .await?;
        let mut lines: Vec<String> = Vec::new();
        if found.issues.is_empty() && found.failed.is_empty() && found.next.is_none() {
            let plain =
                |(name, _): &(String, Json)| matches!(name.as_str(), "mine" | "limit" | "tracker");
            let is_plain = asked.given.fields().unwrap_or_default().iter().all(plain);
            lines.push(match is_plain && asked.is("mine") != Some(false) {
                true => "The person has no open issues on the connected trackers.".to_owned(),
                false => "No issues found.".to_owned(),
            });
        }
        lines.extend(found.issues.iter().map(|(_, issue)| found_line(issue)));
        lines.extend(found.failed);
        lines.extend(found.next.map(|next| {
            let cursor = next.cursor();
            format!("More: call find_issues again with the same filters and cursor \"{cursor}\".")
        }));
        Ok(lines.join("\n"))
    }

    /// `draft_issue`: a card the person files, changes or discards, unless its agent files it now, as they said to. A lead's
    /// goes where its task's own issue came from, unless it names another place.
    async fn draft_issue(&self, asked: &Asked) -> Result<String, Failed> {
        let fields = Wanted {
            title: None,
            description: None,
            ..wanted_of(&asked.given)?
        };
        let priority = fields.priority;
        let text = |name: &str| asked.text(name).map(str::to_owned);
        let draft = ToDraft {
            tracker: text("tracker"),
            container: text("container"),
            title: text("title").unwrap_or_default(),
            body: text("description").unwrap_or_default(),
            labels: texts(&asked.given, "labels"),
            fields,
            task_id: asked.access.task_id.clone(),
        };
        let now = asked.is("file_now") == Some(true);
        let (card, left) = self.draft(self.by(&asked.access, now), draft).await?;
        let mut left_off = Vec::new();
        if priority.is_some_and(|priority| priority != Priority::None) && card.priority.is_none() {
            left_off.push(format!("{}'s issues have no priority.", card.tracker));
        }
        left_off.extend(left.iter().map(|why| format!("{why}.")));
        let left = match left_off.is_empty() {
            true => String::new(),
            false => format!(" Left off: {}", left_off.join(" ")),
        };
        Ok(match now {
            true => filed_words(&card, &left),
            false => format!(
                "Drafted the issue “{}” on {}, in {}.{left} Nothing is filed until the person files it from its card, where they can change it or discard it; they see it there, so there's no need to repeat it. You'll hear what they decide.",
                card.title, card.tracker, card.container_name
            ),
        })
    }

    /// The one issue a lead's task came from: one of several is named, as each has its own.
    async fn own_issue(&self, access: &Access) -> Result<Target, Failed> {
        let all = self.own_issues(access).await?;
        if let [own] = &all[..] {
            return Ok(own.target());
        }
        let keys: Vec<&str> = all.iter().map(|one| one.key.as_str()).collect();
        let keys = keys.join(", ");
        Err(refused(format!(
            "This task came from {keys}. Name the one you mean, by its key or link, as issue; or several as issues."
        )))
    }

    /// An issue a lead names: any of the project's trackers', whichever task it came from, as the coordinator's are.
    async fn read_for_lead(
        &self,
        project_id: &str,
        bound: Option<&str>,
        named: &str,
    ) -> Result<IssueRead, String> {
        let read = self.0.connections.read_issue(named, project_id, bound);
        let cant = |_| format!("Althar can’t find {named} on a connected tracker.");
        read.await.map_err(cant)
    }

    /// The issues an agent names, by which it named, and a line for each no tracker has. A lead's are read now, and one named
    /// alone that no tracker has is refused; the coordinator's as its card is made.
    async fn targets(
        &self,
        asked: &Asked,
        named: &[String],
    ) -> Result<(Vec<(usize, Target)>, Vec<String>), Failed> {
        let all = named.iter().enumerate();
        if asked.is_coordinators() {
            let targets = all.map(|(at, named)| (at, Target::Named(named.clone())));
            return Ok((targets.collect(), Vec::new()));
        }
        if named.len() > BATCH {
            let count = named.len();
            return Err(refused(format!(
                "That is {count} issues: name at most {BATCH} at once."
            )));
        }
        let project = &asked.access.project_id;
        let bound = self.0.bound(project).await?;
        let bound = bound.as_deref();
        // Made first: a stream that made each as it is read would hold what makes them across its waits.
        let reading: Vec<_> = all
            .map(|(at, named)| async move { (at, self.read_for_lead(project, bound, named).await) })
            .collect();
        let read: Vec<_> = stream::iter(reading).buffered(READING).collect().await;
        let (mut targets, mut said) = (Vec::new(), Vec::new());
        for (at, read) in read {
            match read {
                Ok(read) => targets.push((at, Target::Read(Box::new(read)))),
                Err(why) if named.len() == 1 => return Err(refused(why)),
                Err(why) => said.push(why),
            }
        }
        Ok((targets, said))
    }

    /// `change_issue`, a lead's: to its task's own issue where it names none; the same change to each it names; or a change of
    /// its own to each.
    async fn change_issue_of(&self, asked: &Asked) -> Result<String, Failed> {
        let direct = asked.is("at_once") == Some(true);
        let by = By {
            word: "lead",
            ..self.by(&asked.access, direct)
        };
        let named = asked.named();
        let named = keys_in(named.iter().map(String::as_str));
        let wanted = wanted_of(&asked.given)?;
        let each = match asked.given.get("changes") {
            Some(Json::List(each)) => &each[..],
            _ => &[],
        };
        if named.is_empty() && each.is_empty() {
            let own = self.own_issue(&asked.access).await?;
            let proposed = self.propose(by, vec![(own, wanted)], (None, None)).await?;
            return Ok(proposed_words(&proposed));
        }
        let mut asks: Vec<(String, Wanted)> = (named.into_iter())
            .map(|one| (one, wanted.clone()))
            .collect();
        for one in each {
            let named = one.text_of("issue").unwrap_or_default().to_owned();
            asks.push((named, wanted_of(one)?));
        }
        let names: Vec<String> = asks.iter().map(|(named, _)| named.clone()).collect();
        let (targets, mut said) = self.targets(asked, &names).await?;
        let of = |(at, target): (usize, Target)| Some((target, asks.get(at)?.1.clone()));
        let issues: Vec<(Target, Wanted)> = targets.into_iter().filter_map(of).collect();
        if !issues.is_empty() {
            let proposed = self.propose(by, issues, (None, None)).await?;
            said.insert(0, proposed_words(&proposed));
        }
        Ok(said.join("\n"))
    }

    /// `change_issues`: several on one card, each with its own change.
    async fn change_issues(&self, asked: &Asked) -> Result<String, Failed> {
        let mut issues = Vec::new();
        if let Some(Json::List(each)) = asked.given.get("changes") {
            for one in each {
                let named = one.text_of("issue").unwrap_or_default().to_owned();
                issues.push((Target::Named(named), wanted_of(one)?));
            }
        }
        let note = asked.text("note").map(str::to_owned);
        let direct = asked.is("at_once") == Some(true);
        // As the TypeScript has it, whoever calls: the card is the coordinator's to hear of.
        let by = By {
            word: "coordinator",
            actor_id: self.0.instance.coordinator_id.clone(),
            ..self.by(&asked.access, direct)
        };
        let proposed = self.propose(by, issues, (note, None)).await?;
        Ok(proposed_words(&proposed))
    }

    /// `comment_on_issue`: at once, on one, a lead's own where it names none, or the same on several.
    async fn comment_on_issue(&self, asked: &Asked) -> Result<String, Failed> {
        let several = !texts(&asked.given, "issues").is_empty();
        let one = asked.text("issue");
        let coordinators = asked.is_coordinators();
        if coordinators && !several && one.is_none() {
            return Err(refused("Say which issue, by its key or link, as issue."));
        }
        let by = self.by(&asked.access, true);
        let body = asked.text("body").unwrap_or_default();
        let is_blank = one.is_none_or(|one| trim(one).is_empty());
        if !several && (coordinators || is_blank) {
            let target = match coordinators {
                true => Target::Named(one.unwrap_or_default().to_owned()),
                false => self.own_issue(&asked.access).await?,
            };
            let card = self.comment(by, &target, body).await?;
            let key = card.entries.first().map_or("it", |entry| entry.text("key"));
            return Ok(match why_not(&card) {
                None => format!("Commented on {key}. The thread shows it as a line."),
                Some(why) => format!("The comment on {key} wasn't posted: {why}"),
            });
        }
        let names = asked.named();
        let names = keys_in(names.iter().map(String::as_str));
        let (targets, said) = self.targets(asked, &names).await?;
        let targets: Vec<Target> = targets.into_iter().map(|(_, target)| target).collect();
        let mut lines = Vec::new();
        if !targets.is_empty() {
            let (card, left) = self.comment_on_each(by, &targets, body).await?;
            lines = commented_words(card.as_ref());
            lines.extend(left);
        }
        lines.extend(said);
        Ok(lines.join("\n"))
    }
}

/// What a search for issues asks, from what an agent gave: each filter as every tracker's search means it.
fn sought(asked: &Asked) -> Result<(IssueQuery, Within, Option<Next>), Failed> {
    let given = &asked.given;
    let keys = match given.get("keys") {
        None => None,
        Some(typed) => {
            let typed = match typed {
                Json::Text(typed) => vec![typed.clone()],
                _ => texts(given, "keys"),
            };
            let keys = keys_of(typed.iter().map(String::as_str));
            Some(keys.ok_or_else(|| {
                let typed = typed.join(",");
                refused(format!(
                    "“{typed}” isn’t a run or a list of keys: say it as DEV-170..DEV-185, or DEV-3, DEV-9; at most 50."
                ))
            })?)
        }
    };
    let from = match asked.text("cursor") {
        None => None,
        Some(cursor) => Some(Next::read(cursor).ok_or_else(|| {
            refused(
                "That cursor isn’t one find_issues gave: give the one its last page ended with.",
            )
        })?),
    };
    let text = |name: &str| asked.text(name).map(str::to_owned);
    let updated_since = text("updated_since");
    if let Some(since) = (updated_since.as_ref()).filter(|since| date_parse(since).is_none()) {
        return Err(refused(format!(
            "“{since}” isn’t a day or a moment: say it as 2026-11-01, or with a time."
        )));
    }
    let unassigned = asked.is("unassigned") == Some(true);
    if unassigned && asked.text("assignee").is_some() {
        return Err(refused(
            "Ask for unassigned issues, or for someone’s: not both.",
        ));
    }
    let some = |name: &str| Some(texts(given, name)).filter(|all| !all.is_empty());
    let categories = texts(given, "category");
    let categories = categories
        .iter()
        .filter_map(|one| StatusCategory::from_text(one));
    let status = StatusWanted {
        names: texts(given, "status"),
        categories: categories.collect(),
    };
    let priorities = some("priority");
    let priorities = priorities.map(|all| {
        let all = all.iter().filter_map(|one| Priority::from_text(one));
        all.collect()
    });
    let state = asked.text("state").and_then(IssueState::from_text);
    // A run of keys is read whole, whatever the state of each.
    let whole = if keys.is_some() {
        IssueState::All
    } else {
        IssueState::Open
    };
    let limit = match given.get("limit") {
        Some(Json::Number(limit)) => *limit,
        _ => LISTED,
    };
    let mut query = IssueQuery {
        text: text("text")
            .map(|text| trim(&text).to_owned())
            .filter(|text| !text.is_empty()),
        container: None,
        state: state.unwrap_or(whole),
        mine: None,
        labels: some("labels"),
        status: (status.names.len() + status.categories.len() > 0).then_some(status),
        project: text("project"),
        milestone: text("milestone"),
        cycle: text("cycle"),
        assignee: match unassigned {
            true => Some(None),
            false => text("assignee").map(Some),
        },
        priority: priorities,
        parent: text("parent"),
        updated_since,
        keys: None,
        cursor: None,
        limit: limit.clamp(1.0, LISTED_MOST).ceil() as usize,
    };
    // Nothing asked, the person's open issues; asked for more, everyone's.
    let narrowed = !query.filters().is_empty()
        || asked.text("container").is_some()
        || state.is_some()
        || keys.is_some();
    query.mine = asked.is("mine").unwrap_or(!narrowed).then_some(true);
    let within = Within {
        tracker: text("tracker"),
        container: text("container"),
        keys,
    };
    Ok((query, within, from))
}

/// What an agent that filed its draft at once hears of how it ended: filed, discarded while it waited its turn, perhaps filed,
/// or not.
fn filed_words(card: &Draft, left: &str) -> String {
    let (title, tracker) = (&card.title, &card.tracker);
    let error = card.error.as_deref();
    match card.state {
        IssueDraftState::Discarded => format!(
            "Drafted the issue “{title}”, but the person discarded it while it waited its turn on {tracker}, so nothing was sent. Don't draft it again unless they ask."
        ),
        IssueDraftState::Uncertain => {
            let why = error.unwrap_or("its answer was lost.");
            format!(
                "Drafted the issue “{title}” and asked {tracker} to file it, but Althar can't tell whether it did: {why} Its card says so. Don't draft or file it again: the person looks on {tracker} first."
            )
        }
        _ => match (&card.key, &card.url) {
            (Some(key), Some(url)) => {
                let off = match card.left_off.is_empty() {
                    true => String::new(),
                    false => format!(" {tracker} left off: {}", card.left_off.join(" ")),
                };
                format!(
                    "Filed the issue “{title}” on {tracker}, in {}, as {key}: {url}. Its card in this thread is the record of it.{left}{off}",
                    card.container_name
                )
            }
            _ => {
                let why = error.unwrap_or("the tracker did not take it");
                format!(
                    "Drafted the issue “{title}”, but it wasn't filed: {why}.{left} The person can file it again from its card."
                )
            }
        },
    }
}

/// What a card's agent hears once it is made: waiting on the person, or applied at once, and how; and what was left off or so
/// already.
fn proposed_words(proposed: &Proposed) -> String {
    let (left, already) = (proposed.left.join(" "), proposed.already.join("; "));
    let so = (!proposed.already.is_empty()).then(|| format!("Already so: {already}."));
    let Some(card) = &proposed.card else {
        let left = (!proposed.left.is_empty()).then_some(left);
        let said = ["Nothing changed.".to_owned()];
        let said: Vec<String> = said.into_iter().chain(left).chain(so).collect();
        return said.join(" ");
    };
    let one = |entry: &Entry| {
        let lines: Vec<String> = lines_of(&entry.said()).iter().map(line_words).collect();
        format!("{}: {}", entry.text("key"), lines.join(", "))
    };
    let said: Vec<String> = card.entries.iter().map(one).collect();
    let said = said.join("; ");
    let made = if !card.direct {
        format!(
            "Proposed {said}. Nothing changes until the person applies it from its card in this thread, or discards it; they see it there, so there's no need to repeat it. You'll hear what they decide."
        )
    } else if card.state == IssueChangeState::Applied {
        format!("Done: {said}. The thread shows it as a line.")
    } else {
        let why = |entry: &Entry| Some(format!("{}: {}", entry.text("key"), entry.why_not()?));
        let whys: Vec<String> = card.entries.iter().filter_map(why).collect();
        let whys = whys.join(" ");
        format!(
            "Tried {said}, and not all of it applied: {whys} The person can apply it again from its card."
        )
    };
    let left = (!proposed.left.is_empty()).then(|| format!("Not changed: {left}"));
    let said: Vec<String> = [made].into_iter().chain(left).chain(so).collect();
    said.join(" ")
}

/// What comments came to, on one card: each said posted or not.
fn commented_words(card: Option<&Row>) -> Vec<String> {
    let Some(card) = card else {
        return Vec::new();
    };
    let posted: Vec<&str> = (card.entries.iter())
        .filter(|entry| entry.is_applied())
        .map(|entry| entry.text("key"))
        .collect();
    let mut lines = Vec::new();
    if !posted.is_empty() {
        let posted = posted.join(", ");
        lines.push(format!(
            "Commented on {posted}. The thread shows it as a line."
        ));
    }
    let not = card.entries.iter().filter(|entry| !entry.is_applied());
    lines.extend(not.map(|entry| {
        let why = entry.why_not().or(card.error.as_deref());
        let (key, why) = (entry.text("key"), why.unwrap_or_default());
        format!("{key}: not posted: {why}")
    }));
    lines
}
