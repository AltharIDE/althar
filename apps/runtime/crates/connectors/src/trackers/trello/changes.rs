//! Trello's cards as they are filed, changed, commented on, linked to, and moved on as their task starts.

use althar_kit::clock::iso_of_millis;
use althar_kit::js::trim;
use serde_json::{Value, json};

use super::answers::{
    Label, List, Listing, MEMBER_FIELDS, Member, category_of, day_of, labels_of, made_at,
};
use super::{TRELLO_TRACKING, Trello, failed, named, unchanged};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::fields;
use crate::model::{
    AddRemove, Choice, Container, Issue, IssueChange, IssueComment, NewIssue, NewLink, Started,
    Status, StatusCategory, unstarted,
};
use crate::shape::shape;

shape! {
    /// What Trello answers a filing with: the card, as it was made.
    struct Created {
        id: String,
        short_link("shortLink"): String,
        url: String,
        name: String,
        desc?: String,
        active_at("dateLastActivity")?: String,
        labels?: Vec<Label>,
        due?: Option<String>,
    }

    struct Said { text?: String }

    /// A comment on a card, as Trello lists its actions: who wrote it, its words, and when.
    struct CommentAction {
        date: String,
        data: Said,
        by("memberCreator")?: Option<Member>,
    }

    struct Attached { url?: Option<String> }

    /// A list a card is filed on.
    struct FiledOn { board("idBoard"): String, name: String }
}

althar_kit::js::patterns! {
    DAY = new(r"^\d{4}-\d{2}-\d{2}$");
    /// Trello's refusal of what is so already.
    ALREADY = any_case(r"already|not found|not on|isn['’]?t");
}

/// A day as Trello takes a due date: noon UTC, so it is the same day nearly everywhere it is read.
fn due_at(day: &str) -> Result<String, ConnectorFailed> {
    let noon = format!("{day}T12:00:00.000Z");
    if DAY.test(day) && day_of(Some(&noon)).as_deref() == Some(day) {
        return Ok(noon);
    }
    Err(failed(Reason::Rejected, format!("Not a day: {day}")))
}

/// The ids of the people a change puts on a card, and takes off it, checked before anything is asked.
struct Members<'a> {
    add: Vec<&'a str>,
    remove: Vec<&'a str>,
}

impl<'a> Members<'a> {
    fn of(change: Option<&'a AddRemove>) -> Result<Self, ConnectorFailed> {
        let ids = |people: &'a [Choice]| {
            let ids = people.iter().map(|person| named(&person.id, "member"));
            ids.collect::<Result<Vec<&str>, _>>()
        };
        let of = |which: fn(&AddRemove) -> &[Choice]| change.map(which).unwrap_or_default();
        Ok(Self {
            add: ids(of(|change| &change.add))?,
            remove: ids(of(|change| &change.remove))?,
        })
    }
}

/// A person or a label is added and taken off by its id, leaving the others; one already on, or already off, Trello refuses, and
/// nothing changes.
fn settled(asked: Result<Value, ConnectorFailed>) -> Result<(), ConnectorFailed> {
    match asked {
        Err(refused) if refused.reason != Reason::Rejected || !ALREADY.test(&refused.message) => {
            Err(refused)
        }
        _ => Ok(()),
    }
}

impl Trello {
    pub(super) async fn update(
        &self,
        issue: &Issue,
        wanted: &IssueChange,
    ) -> Result<Issue, ConnectorFailed> {
        if let Some(refused) = wanted.fields().into_iter().find_map(unchanged) {
            return Err(refused);
        }
        let card = named(&issue.id, "card")?;
        let list = wanted.status.as_ref();
        let list = list.map(|status| named(&status.id, "list")).transpose()?;
        let members = Members::of(wanted.assignee.as_ref().and_then(Option::as_ref))?;
        let due = match &wanted.due {
            None => None,
            Some(None) => Some(Value::Null),
            Some(Some(day)) => Some(json!(due_at(day)?)),
        };
        // Its title, description, list and due date, everyone taken off, and archived to close it, in one edit.
        let edit = fields([
            ("name", wanted.title.as_ref().map(|title| json!(title))),
            ("desc", wanted.description.as_ref().map(|text| json!(text))),
            ("idList", list.map(|list| json!(list))),
            ("due", due),
            (
                "idMembers",
                matches!(wanted.assignee, Some(None)).then(|| json!("")),
            ),
            ("closed", wanted.close.then(|| json!(true))),
        ]);
        let at = format!("/cards/{card}");
        if edit.as_object().is_some_and(|edit| !edit.is_empty()) {
            self.call::<Value>("PUT", &at, Some(&edit)).await?;
        }
        for member in members.add {
            if issue.assignees.iter().any(|had| had.id == member) {
                continue;
            }
            let (to, value) = (format!("{at}/idMembers"), json!({ "value": member }));
            settled(self.call("POST", &to, Some(&value)).await)?;
        }
        for member in members.remove {
            let from = format!("{at}/idMembers/{member}");
            settled(self.call("DELETE", &from, None).await)?;
        }
        let labels = wanted.labels.as_ref();
        for label in labels.iter().flat_map(|labels| &labels.add) {
            let name = label.name.to_lowercase();
            if issue.labels.iter().any(|had| had.to_lowercase() == name) {
                continue;
            }
            let value = json!({ "value": named(&label.id, "label")? });
            let to = format!("{at}/idLabels");
            settled(self.call("POST", &to, Some(&value)).await)?;
        }
        for label in labels.iter().flat_map(|labels| &labels.remove) {
            let from = format!("{at}/idLabels/{}", named(&label.id, "label")?);
            settled(self.call("DELETE", &from, None).await)?;
        }
        self.issue(card).await
    }

    /// Its latest, oldest first: Trello lists a card's comments newest first, as actions on it.
    pub(super) async fn comments(
        &self,
        issue: &Issue,
        limit: usize,
    ) -> Result<Vec<IssueComment>, ConnectorFailed> {
        if limit < 1 {
            return Ok(Vec::new());
        }
        let card = named(&issue.id, "card")?;
        let limit = limit.min(1000);
        let actions: Vec<CommentAction> = self
            .get(&format!(
                "/cards/{card}/actions?filter=commentCard&limit={limit}&fields=data,date&memberCreator=true&memberCreator_fields={MEMBER_FIELDS}"
            ))
            .await?;
        let comment = |action: CommentAction| IssueComment {
            author: action.by.flatten().map(Member::person),
            body: action.data.text.unwrap_or_default(),
            at: action.date,
        };
        Ok(actions.into_iter().rev().map(comment).collect())
    }

    pub(super) async fn comment(&self, issue: &Issue, body: &str) -> Result<(), ConnectorFailed> {
        let at = format!("/cards/{}/actions/comments", issue.id);
        let said = json!({ "text": body });
        self.call::<Value>("POST", &at, Some(&said)).await?;
        Ok(())
    }

    /// Trello attaches a link as often as it is asked: one already there is left as it is.
    pub(super) async fn link(&self, issue: &Issue, link: &NewLink) -> Result<(), ConnectorFailed> {
        let at = format!("/cards/{}/attachments", issue.id);
        let attached: Vec<Attached> = self.get(&format!("{at}?fields=url")).await?;
        let mut there = attached.iter().filter_map(|one| one.url.as_ref()?.as_ref());
        if there.any(|url| *url == link.url) {
            return Ok(());
        }
        let link = json!({ "url": link.url, "name": link.title });
        self.call::<Value>("POST", &at, Some(&link)).await?;
        Ok(())
    }

    /// A card's status is its list: one still to do goes to the top of its board's first open list named for work under way, as a
    /// person would drag it.
    pub(super) async fn start(&self, issue: &Issue) -> Result<Started, ConnectorFailed> {
        if !unstarted(issue.status.category) {
            return Ok(Started::left_as_it_is(issue));
        }
        let board = self.board_of(issue).await?;
        let lists = self.lists(&board).await?;
        let missing = || {
            let message = "Its board has no list named Doing or In progress";
            failed(Reason::Rejected, message)
        };
        let into = lists.into_iter().find(List::under_way);
        let into = into.ok_or_else(missing)?;
        let to = json!({ "idList": into.id, "pos": "top" });
        let at = format!("/cards/{}", issue.id);
        self.call::<Value>("PUT", &at, Some(&to)).await?;
        Ok(Started {
            moved: true,
            status: Status {
                name: into.name,
                category: StatusCategory::Started,
            },
        })
    }

    /// A list is where a card is filed: every open list on the account's open boards, named with its board. Trello lists every
    /// board in one answer, unpaged.
    pub(super) async fn containers(&self) -> Result<Vec<Container>, ConnectorFailed> {
        let boards: Vec<Listing> = self
            .get("/members/me/boards?filter=open&fields=name&lists=open")
            .await?;
        let lists = |board: Listing| {
            let open = board.lists.into_iter();
            let open = open.filter(|list| list.closed != Some(true));
            let container = |list: List| Container {
                id: list.id,
                key: None,
                name: format!("{} / {}", board.name, list.name),
            };
            open.map(container).collect::<Vec<_>>()
        };
        Ok(boards.into_iter().flat_map(lists).collect())
    }

    /// The ids of a board's labels of these names, each once. A board may have two labels of a name, in two colours: the first is
    /// the one.
    async fn label_ids(
        &self,
        board: &str,
        wanted: &[String],
    ) -> Result<Vec<String>, ConnectorFailed> {
        let mut found: Vec<String> = Vec::new();
        let mut ids = Vec::new();
        for label in self.labels(board).await? {
            let name = label.name.flatten().unwrap_or_default();
            let name = trim(&name).to_lowercase();
            if wanted.contains(&name) && !found.contains(&name) {
                found.push(name);
                ids.push(label.id);
            }
        }
        Ok(ids)
    }

    pub(super) async fn create(
        &self,
        container: &str,
        draft: &NewIssue,
    ) -> Result<Issue, ConnectorFailed> {
        let list = named(container, "list")?;
        // What else it is filed with is checked before anything is asked: only its people and due date go with it.
        let with = draft.fields.clone().unwrap_or_default();
        let after = |field: &_| !TRELLO_TRACKING.creates.contains(field);
        if let Some(field) = with.fields().into_iter().find(after) {
            let after = || {
                let message = format!("Trello files a card without its {field}: it is set after");
                failed(Reason::Rejected, message)
            };
            return Err(unchanged(field).unwrap_or_else(after));
        }
        let members = Members::of(with.assignee.as_ref().and_then(Option::as_ref))?;
        let due = with.due.as_ref().and_then(Option::as_ref);
        let due = due.map(|day| due_at(day)).transpose()?;
        // A label belongs to a board, and a card takes it by id: the list's board's are read only when some are asked for.
        let wanted = draft.labels.iter().map(|label| trim(label).to_lowercase());
        let wanted: Vec<String> = wanted.filter(|label| !label.is_empty()).collect();
        let (on, labels) = if wanted.is_empty() {
            (None, Vec::new())
        } else {
            let on = format!("/lists/{list}?fields=idBoard,name");
            let on: FiledOn = self.get(&on).await?;
            let labels = self.label_ids(&on.board, &wanted).await?;
            (Some(on), labels)
        };
        let joined = |ids: String| (!ids.is_empty()).then(|| json!(ids));
        let filing = fields([
            ("idList", Some(json!(list))),
            ("name", Some(json!(draft.title))),
            ("desc", Some(json!(draft.body))),
            ("idLabels", joined(labels.join(","))),
            ("idMembers", joined(members.add.join(","))),
            ("due", due.map(|due| json!(due))),
        ]);
        let card: Created = self.call("POST", "/cards", Some(&filing)).await?;
        // Filed: a failed read of it now is no reason to file it again, so it is as Trello answered the filing.
        let now = self.http.now();
        match self.issue(&card.short_link).await {
            Ok(issue) => Ok(issue),
            Err(_) => Ok(card.issue(draft, on, &iso_of_millis(now))),
        }
    }
}

impl Created {
    /// It as Trello answered its filing, on a list that is named only where it was read.
    fn issue(self, draft: &NewIssue, on: Option<FiledOn>, now: &str) -> Issue {
        let status = on.map_or_else(
            || Status {
                name: "To do".to_owned(),
                category: StatusCategory::Todo,
            },
            |list| Status {
                category: category_of(&list.name),
                name: list.name,
            },
        );
        Issue {
            created_at: Some(made_at(&self.id).unwrap_or_else(|| now.to_owned())),
            id: self.id,
            reference: self.short_link.clone(),
            key: self.short_link,
            title: self.name,
            body: self.desc.unwrap_or_else(|| draft.body.clone()),
            url: self.url,
            status,
            priority: None,
            assignees: Vec::new(),
            labels: labels_of(self.labels.as_ref()),
            container: None,
            updated_at: self.active_at.unwrap_or_else(|| now.to_owned()),
            project: None,
            milestone: None,
            cycle: None,
            parent: None,
            kind: None,
            due: Some(day_of(self.due.flatten().as_deref())),
            estimate: None,
            components: None,
        }
    }
}
