//! What a card's fields can be set to: its board's lists, labels and people.

use althar_kit::js::trim;

use super::answers::{List, MEMBER_FIELDS, Member, OnBoard};
use super::{PRODUCT, Trello, named, unchanged};
use crate::errors::ConnectorFailed;
use crate::model::{Choice, ChosenField, Issue, IssueField, cant_change};
use crate::shape::shape;

shape! {
    /// A board's label; one with only a colour has no name to match.
    pub(super) struct BoardLabel { id: String, name?: Option<String> }
}

/// Those of a card's fields that are chosen, which are its board's.
#[derive(Clone, Copy)]
enum OfBoard {
    Status,
    Labels,
    Assignee,
}

/// Which of them a field is, or why a card hasn't it.
fn of_board(field: ChosenField) -> Result<OfBoard, ConnectorFailed> {
    let field = match field {
        ChosenField::Status => return Ok(OfBoard::Status),
        ChosenField::Labels => return Ok(OfBoard::Labels),
        ChosenField::Assignee => return Ok(OfBoard::Assignee),
        ChosenField::Project => IssueField::Project,
        ChosenField::Milestone => IssueField::Milestone,
        ChosenField::Cycle => IssueField::Cycle,
        ChosenField::Type => IssueField::Type,
        ChosenField::Components => IssueField::Components,
    };
    let otherwise = || cant_change(PRODUCT, field, "a Trello card hasn’t one");
    Err(unchanged(field).unwrap_or_else(otherwise))
}

impl Trello {
    /// The board a card is on, by its id.
    pub(super) async fn board_of(&self, issue: &Issue) -> Result<String, ConnectorFailed> {
        let card = named(&issue.id, "card")?;
        let on = format!("/cards/{card}?fields=idBoard");
        let OnBoard { board } = self.get(&on).await?;
        named(&board, "board")?;
        Ok(board)
    }

    /// A board's open lists, left to right, as Trello lists them.
    pub(super) async fn lists(&self, board: &str) -> Result<Vec<List>, ConnectorFailed> {
        self.get(&format!(
            "/boards/{board}/lists?filter=open&fields=name,closed"
        ))
        .await
    }

    /// A board's labels. They come fifty at a time unless asked for more; a thousand is the most Trello gives.
    pub(super) async fn labels(&self, board: &str) -> Result<Vec<BoardLabel>, ConnectorFailed> {
        self.get(&format!("/boards/{board}/labels?fields=name&limit=1000"))
            .await
    }

    /// What a field of a card on a board can be set to: Trello's choices are its board's.
    async fn choices_on(
        &self,
        board: &str,
        field: OfBoard,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        Ok(match field {
            // A card's status is its list.
            OfBoard::Status => {
                let lists = self.lists(board).await?.into_iter();
                lists.map(|list| Choice::new(list.id, list.name)).collect()
            }
            // Those with a name; one with only a colour has none to find it by.
            OfBoard::Labels => {
                let labels = self.labels(board).await?.into_iter();
                let named = |label: BoardLabel| {
                    let name = label.name.flatten()?;
                    (!trim(&name).is_empty()).then(|| Choice::new(label.id, name))
                };
                labels.filter_map(named).collect()
            }
            // Its people, who can be put on the card.
            OfBoard::Assignee => {
                let members: Vec<Member> = self
                    .get(&format!("/boards/{board}/members?fields={MEMBER_FIELDS}"))
                    .await?;
                let person = |member: Member| {
                    let login = member.username;
                    let name = member.full_name.flatten();
                    Choice {
                        also: Some(vec![login.clone()]),
                        ..Choice::new(member.id, name.unwrap_or(login))
                    }
                };
                members.into_iter().map(person).collect()
            }
        })
    }

    pub(super) async fn choices(
        &self,
        issue: &Issue,
        field: ChosenField,
        _wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let field = of_board(field)?;
        self.choices_on(&self.board_of(issue).await?, field).await
    }

    /// A card filed on a list is on the list's board, and has its board's choices.
    pub(super) async fn choices_in(
        &self,
        container: &str,
        field: ChosenField,
        _wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let field = of_board(field)?;
        let list = named(container, "list")?;
        let on = format!("/lists/{list}?fields=idBoard");
        let on: OnBoard = self.get(&on).await?;
        self.choices_on(named(&on.board, "board")?, field).await
    }
}
