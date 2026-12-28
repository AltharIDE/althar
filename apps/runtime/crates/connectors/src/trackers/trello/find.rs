//! Trello's cards as they are read and found: one by its short link, the account's, a list's, a board's, or those its search
//! gives; and what of a search it can't narrow by, Althar does.

use althar_kit::js::{is_space, trim};

use super::answers::{Board, CARD_FIELDS, Card, List, Listing, MEMBER_FIELDS, Member, Placed};
use super::{PRODUCT, TRELLO_TRACKING, Trello, named};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::together;
use crate::model::{
    Account, Asked, Issue, IssuePage, IssueQuery, IssueState, Mine, StatusWanted, cant_find,
    in_issue_state, page_at,
};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// The most cards Trello's search gives at once.
const SEARCHED: usize = 1000;

/// How many cards, or boards, are read at once.
const AT_ONCE: usize = 4;

/// How many of the account's cards are listed where it isn't said.
const MINE: usize = 50;

shape! {
    /// The account, with its cards and its boards' lists, in one call.
    struct OfAccount { cards: Vec<Card>, boards: Vec<Listing> }

    /// A list, and the board it is on.
    struct ListOnBoard {
        id: String,
        name: String,
        closed?: bool,
        board("idBoard"): String,
    }

    /// What Trello answers a search with: cards, each with its list and board.
    struct Found { cards: Vec<Placed> }
}

/// Cards still on their list, or archived ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Archive {
    /// Still on it.
    Open,
    /// Archived.
    Archived,
}

/// The status a search narrows to by a list's name: the one name asked, alone; any other narrowing of status is Althar's, after.
fn one_list(status: Option<&StatusWanted>) -> Option<&str> {
    let status = status.filter(|status| status.categories.is_empty())?;
    match status.names.as_slice() {
        [name] => Some(trim(name)).filter(|name| !name.is_empty()),
        _ => None,
    }
}

/// What Trello's search is asked for a query, of open cards or archived ones: its words, a label operator for each label, a list
/// operator where one status name alone is asked, and the account's cards where only they are. A name goes in quotes, its own
/// quotes dropped.
pub fn search_query(query: &IssueQuery, archive: Archive) -> String {
    let quoted = |operator: &str, name: &str| {
        let name = name.replace('"', "");
        format!("{operator}:\"{}\"", trim(&name))
    };
    let words = query.text.as_deref().unwrap_or_default().split(is_space);
    let words = words.filter(|word| !word.is_empty()).map(str::to_owned);
    let labels = query
        .labels
        .iter()
        .flatten()
        .filter(|label| !trim(label).is_empty());
    let mut asked: Vec<String> = words.collect();
    asked.extend(labels.map(|label| quoted("label", label)));
    asked.extend(one_list(query.status.as_ref()).map(|list| quoted("list", list)));
    asked.push(match archive {
        Archive::Open => "is:open".to_owned(),
        Archive::Archived => "is:archived".to_owned(),
    });
    if query.mine == Some(true) {
        asked.push("member:me".to_owned());
    }
    asked.join(" ")
}

/// Whether Trello's search has something to narrow by: words, a label, or a list's name.
fn searchable(query: &IssueQuery) -> bool {
    let text = query.text.as_deref().unwrap_or_default();
    let mut labels = query.labels.iter().flatten();
    !trim(text).is_empty()
        || labels.any(|label| !trim(label).is_empty())
        || one_list(query.status.as_ref()).is_some()
}

/// Which cards are read: those not archived, on open boards, or all of them.
fn filter_of(state: IssueState) -> &'static str {
    match state {
        IssueState::Open => "open",
        IssueState::Closed | IssueState::All => "all",
    }
}

/// Each card once, where it first came, as it last did.
fn once(cards: impl Iterator<Item = Issue>) -> Vec<Issue> {
    let mut each: Vec<Issue> = Vec::new();
    for card in cards {
        match each.iter_mut().find(|had| had.id == card.id) {
            Some(had) => *had = card,
            None => each.push(card),
        }
    }
    each
}

impl Trello {
    pub(super) async fn account(&self) -> Result<Account, ConnectorFailed> {
        let me = self.get::<Member>("/members/me?fields=id,username,fullName");
        Ok(me.await?.account())
    }

    /// A card, on its list and board.
    async fn read_card(&self, reference: &str) -> Result<Placed, ConnectorFailed> {
        let card = named(reference, "card")?;
        self.get(&format!(
            "/cards/{card}?fields={CARD_FIELDS}&members=true&member_fields={MEMBER_FIELDS}&list=true&board=true&board_fields=name,closed"
        ))
        .await
    }

    pub(super) async fn issue(&self, reference: &str) -> Result<Issue, ConnectorFailed> {
        Ok(self.read_card(reference).await?.issue())
    }

    /// The cards the account is on, each on its list and board: those not archived, on open boards, or all of them, archived
    /// boards' too.
    async fn member_cards(&self, filter: &str) -> Result<Vec<Issue>, ConnectorFailed> {
        let OfAccount { cards, boards } = self
            .get(&format!(
                "/members/me?fields=id&cards={filter}&card_fields={CARD_FIELDS}&card_members=true&card_member_fields={MEMBER_FIELDS}&boards={filter}&board_fields=name,closed&board_lists=all"
            ))
            .await?;
        let issue = |card: &Card| {
            let mut last = boards.iter().rev();
            last.find(|board| board.id == card.board)?.issue(card)
        };
        Ok(cards.iter().filter_map(issue).collect())
    }

    /// Every card on the boards the account can see, anyone's or no one's, each on its list and board: those not archived, on
    /// open boards, or all of them. One call for the boards and their lists, then one for each board.
    async fn board_cards(&self, filter: &str) -> Result<Vec<Issue>, ConnectorFailed> {
        let boards: Vec<Listing> = self
            .get(&format!(
                "/members/me/boards?filter={filter}&fields=name,closed&lists=all"
            ))
            .await?;
        let mut asking: Vec<Asked<'_, Vec<Issue>>> = Vec::new();
        for board in &boards {
            asking.push(Box::pin(async move {
                let id = named(&board.id, "board")?;
                let cards: Vec<Card> = self
                    .get(&format!(
                        "/boards/{id}/cards/{filter}?fields={CARD_FIELDS}&members=true&member_fields={MEMBER_FIELDS}"
                    ))
                    .await?;
                Ok(cards.iter().filter_map(|card| board.issue(card)).collect())
            }));
        }
        Ok(together(AT_ONCE, asking).await?.concat())
    }

    /// A list's cards, on it and its board: those not archived, or all of them.
    async fn list_cards(
        &self,
        container: &str,
        filter: &str,
    ) -> Result<Vec<Issue>, ConnectorFailed> {
        let list = named(container, "list")?;
        let cards: Vec<Card> = self
            .get(&format!(
                "/lists/{list}/cards?filter={filter}&fields={CARD_FIELDS}&members=true&member_fields={MEMBER_FIELDS}"
            ))
            .await?;
        let on: ListOnBoard = self
            .get(&format!("/lists/{list}?fields=name,closed,idBoard"))
            .await?;
        let board = named(&on.board, "board")?;
        let board: Board = self
            .get(&format!("/boards/{board}?fields=name,closed"))
            .await?;
        let list = List {
            id: on.id,
            name: on.name,
            closed: on.closed,
        };
        Ok(cards.iter().map(|card| card.issue(&list, &board)).collect())
    }

    /// Cards Trello's search finds, as `search_query` asks for them, to the most it gives. It leaves archived cards out unless
    /// asked for them alone, so closed and all ask twice: a card done is often in a Done list, not archived.
    async fn search_cards(&self, query: &IssueQuery) -> Result<Vec<Issue>, ConnectorFailed> {
        let archives: &[Archive] = match query.state {
            IssueState::Open => &[Archive::Open],
            _ => &[Archive::Open, Archive::Archived],
        };
        let mut found = Vec::new();
        for archive in archives {
            let asked = encode_component(&search_query(query, *archive));
            let Found { cards } = self
                .get(&format!(
                    "/search?query={asked}&modelTypes=cards&cards_limit={SEARCHED}&card_fields={CARD_FIELDS}&card_board=true&card_list=true&card_members=true"
                ))
                .await?;
            found.extend(cards);
        }
        Ok(once(found.iter().map(Placed::issue)))
    }

    /// The cards keys name, each read by its short link, on a list where one is asked: a key no card has is left out.
    async fn keyed_cards(
        &self,
        keys: &[String],
        container: Option<&str>,
    ) -> Result<Vec<Issue>, ConnectorFailed> {
        let mut each: Vec<&str> = Vec::new();
        for key in keys.iter().map(|key| trim(key)) {
            if !key.is_empty() && !each.contains(&key) {
                each.push(key);
            }
        }
        let mut asking: Vec<Asked<'_, Option<Placed>>> = Vec::new();
        for key in each {
            asking.push(Box::pin(async move {
                match self.read_card(key).await {
                    Err(refused) if refused.reason == Reason::NotFound => Ok(None),
                    card => card.map(Some),
                }
            }));
        }
        let cards = together(AT_ONCE, asking).await?;
        let there = |one: &&Placed| container.is_none_or(|list| one.card.list == list);
        let cards = cards.iter().flatten().filter(there);
        Ok(once(cards.map(Placed::issue)))
    }

    /// Cards by key; else a list's; else those Trello's search finds by words, labels or a list's name; else the account's own
    /// where only those are asked, or every card on its boards. What Trello can't narrow by, Althar does (`IssueQuery::matches`),
    /// and pages through them by offset.
    pub(super) async fn find(&self, query: &IssueQuery) -> Result<IssuePage, ConnectorFailed> {
        let refused = TRELLO_TRACKING.unfindable(query);
        if !refused.is_empty() {
            let refused: Vec<&str> = refused.iter().map(|filter| filter.as_str()).collect();
            let why = refused.join(" or ");
            let why = format!("A Trello card has no {why} to find it by");
            return Err(cant_find(PRODUCT, why));
        }
        let filter = filter_of(query.state);
        let mine = query.mine == Some(true);
        let keys = query.keys.as_deref().unwrap_or_default();
        let container = query.container.as_deref();
        let issues = match container {
            _ if !keys.is_empty() => self.keyed_cards(keys, container).await?,
            Some(list) => self.list_cards(list, filter).await?,
            None if searchable(query) => self.search_cards(query).await?,
            None if mine => self.member_cards(filter).await?,
            None => self.board_cards(filter).await?,
        };
        // Only the account's where asked: Trello's search, and the account's own cards, keep to them already; cards by key or on
        // a list don't.
        let me = if mine && (!keys.is_empty() || container.is_some()) {
            Some(self.account().await?.id)
        } else {
            None
        };
        let found = |issue: &Issue| query.matches(issue, me.as_deref());
        let issues: Vec<Issue> = issues.into_iter().filter(found).collect();
        Ok(page_at(&issues, query.cursor.as_deref(), query.limit))
    }

    /// The cards the account is on, not archived, on an open board; those done or cancelled left out, as other trackers' are.
    pub(super) async fn mine(&self, which: &Mine) -> Result<Vec<Issue>, ConnectorFailed> {
        let wanted = |issue: &Issue| {
            in_issue_state(IssueState::Open, issue.status.category)
                && (which.container.is_none() || issue.container == which.container)
        };
        let issues = self.member_cards("open").await?;
        let issues: Vec<Issue> = issues.into_iter().filter(wanted).collect();
        Ok(page_at(&issues, None, which.limit.unwrap_or(MINE)).issues)
    }
}
