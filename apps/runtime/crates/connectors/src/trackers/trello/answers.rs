//! What Trello answers with, and the same as Althar has it.

use serde_json::Value;

use crate::dates::{date_parse, day_in, iso};
use crate::json::Fields;
use crate::model::{Account, Issue, Person, Status, StatusCategory};
use crate::shape::{Misread, Shape, needed, shape};

/// What Althar reads of a card, wherever it reads one.
pub(super) const CARD_FIELDS: &str =
    "name,desc,url,shortLink,dateLastActivity,closed,due,dueComplete,labels,idBoard,idList";

/// What it reads of a card's people.
pub(super) const MEMBER_FIELDS: &str = "fullName,username";

shape! {
    pub(super) struct Member {
        id: String,
        username: String,
        full_name("fullName")?: Option<String>,
    }

    #[derive(Eq)]
    pub(super) struct List { id: String, name: String, closed?: bool }

    #[derive(Eq)]
    pub(super) struct Board { id: String, name: String, closed?: bool }

    /// A board with its lists.
    pub(super) struct Listing {
        id: String,
        name: String,
        closed?: bool,
        lists: Vec<List>,
    }

    /// A label; one with only a colour has no name.
    pub(super) struct Label { name?: Option<String> }

    pub(super) struct Card {
        id: String,
        name: String,
        desc?: String,
        url: String,
        short_link("shortLink"): String,
        active_at("dateLastActivity"): String,
        closed: bool,
        due?: Option<String>,
        due_complete("dueComplete")?: bool,
        labels?: Vec<Label>,
        board("idBoard"): String,
        list("idList"): String,
        members?: Vec<Member>,
    }

    /// Which board something is on.
    pub(super) struct OnBoard { board("idBoard"): String }
}

/// A card with the list and the board it is on.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Placed {
    pub(super) card: Card,
    list: List,
    board: Board,
}

impl Shape for Placed {
    fn named() -> String {
        Fields::named()
    }

    fn is(value: &Value) -> bool {
        value.is_object()
    }

    fn inside(value: &Value) -> Result<Self, Misread> {
        let fields = Fields::inside(value)?;
        Ok(Self {
            card: Card::inside(value)?,
            list: needed(&fields, "list")?,
            board: needed(&fields, "board")?,
        })
    }
}

impl Placed {
    pub(super) fn issue(&self) -> Issue {
        self.card.issue(&self.list, &self.board)
    }
}

althar_kit::js::patterns! {
    CANCELLED = new(r"\b(cancell?ed|won['’]?t do|dropped|rejected)\b");
    NOT_DONE = new(r"\b(not|un)\s*done\b");
    DONE = new(r"\b(done|complete|completed|finished|shipped)\b");
    STARTED = new(r"\b(doing|in[ -]progress|review|qa|testing|blocked)\b");
    BACKLOG = new(r"\b(backlog|icebox)\b");
    /// Work under way now.
    NOW = any_case(r"\b(doing|in[ -]progress)\b");
    /// An id of Trello's, which says when what it is of was made.
    DATED = any_case(r"^[0-9a-f]{24}$");
}

/// A list's name as a category. A board's lists are its people's own, so this reads the usual names and calls anything else to
/// do. Order matters: "Won't do" is cancelled, "Not done" to do, and "Review done" done.
pub fn category_of(list: &str) -> StatusCategory {
    let name = list.to_lowercase();
    if CANCELLED.test(&name) {
        StatusCategory::Cancelled
    } else if NOT_DONE.test(&name) {
        StatusCategory::Todo
    } else if DONE.test(&name) {
        StatusCategory::Done
    } else if STARTED.test(&name) {
        StatusCategory::Started
    } else if BACKLOG.test(&name) {
        StatusCategory::Backlog
    } else {
        StatusCategory::Todo
    }
}

/// The day a card is due, in UTC; none where it has no due date, one that isn't a moment, or one past the
/// year 9999, which no day is written as.
pub(super) fn day_of(due: Option<&str>) -> Option<String> {
    day_in(&iso(date_parse(due?)?)?)
}

/// When a card was made: its id's first eight hex digits are the Unix seconds; none for an id that isn't one of Trello's.
pub fn made_at(id: &str) -> Option<String> {
    let seconds = id.get(..8).filter(|_| DATED.test(id))?;
    iso(i64::from_str_radix(seconds, 16).ok()? * 1000)
}

/// Labels by name: one with only a colour has no words to show.
pub(super) fn labels_of(labels: Option<&Vec<Label>>) -> Vec<String> {
    let names = labels
        .into_iter()
        .flatten()
        .filter_map(|label| label.name.as_ref()?.as_ref());
    names.filter(|name| !name.is_empty()).cloned().collect()
}

impl Member {
    pub(super) fn person(self) -> Person {
        Person {
            id: self.id,
            login: self.username,
            name: self.full_name.flatten(),
            bot: false,
        }
    }

    pub(super) fn account(self) -> Account {
        Account {
            id: self.id,
            login: self.username,
            name: self.full_name.flatten(),
            workspace: None,
        }
    }
}

impl List {
    /// A list a card moves to as its work starts: one named for work under way now, not one for review, testing or what is
    /// blocked, which also read as started.
    pub(super) fn under_way(&self) -> bool {
        self.closed != Some(true)
            && category_of(&self.name) == StatusCategory::Started
            && NOW.test(&self.name)
    }
}

impl Listing {
    /// The board alone.
    pub(super) fn board(&self) -> Board {
        Board {
            id: self.id.clone(),
            name: self.name.clone(),
            closed: self.closed,
        }
    }

    /// A card on one of its lists; none for one on a list it doesn't say.
    pub(super) fn issue(&self, card: &Card) -> Option<Issue> {
        let list = self.lists.iter().find(|list| list.id == card.list)?;
        Some(card.issue(list, &self.board()))
    }
}

impl Card {
    /// A card's category. Archived (the card, its list or its board), it is done. A ticked due date is only a hint, since some
    /// tick a milestone on a card still under way: it says done only where the list's name says to do.
    fn category(&self, list: &List, board: &Board) -> StatusCategory {
        if self.closed || list.closed == Some(true) || board.closed == Some(true) {
            return StatusCategory::Done;
        }
        match category_of(&list.name) {
            StatusCategory::Todo if self.due_complete == Some(true) => StatusCategory::Done,
            named => named,
        }
    }

    /// It as Althar has an issue, on its list and board.
    pub(super) fn issue(&self, list: &List, board: &Board) -> Issue {
        let members = self.members.iter().flatten().cloned();
        Issue {
            id: self.id.clone(),
            reference: self.short_link.clone(),
            key: self.short_link.clone(),
            title: self.name.clone(),
            body: self.desc.clone().unwrap_or_default(),
            url: self.url.clone(),
            status: Status {
                name: list.name.clone(),
                category: self.category(list, board),
            },
            priority: None,
            assignees: members.map(Member::person).collect(),
            labels: labels_of(self.labels.as_ref()),
            container: Some(board.name.clone()),
            updated_at: self.active_at.clone(),
            created_at: made_at(&self.id),
            project: None,
            milestone: None,
            cycle: None,
            parent: None,
            kind: None,
            due: Some(day_of(self.due.as_ref().and_then(Option::as_deref))),
            estimate: None,
            components: None,
        }
    }
}
