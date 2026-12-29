//! What an issue's fields can be set to on Linear: its team's states, people, projects, milestones and cycles, and the labels
//! any of its team's issues may take.

use serde_json::json;

use super::answers::{Connection, Items, Labels, NamedAnswer, OfIssue, OfTeam};
use super::{Linear, PRODUCT};
use crate::errors::ConnectorFailed;
use crate::http::paged;
use crate::json::Num;
use crate::model::{Choice, ChosenField, Issue, IssueField, cant_change};
use crate::shape::{Shape, shape};

shape! {
    /// A team's workflow state: its type, and where it sits on the board.
    pub(super) struct StateAnswer {
        id: String,
        name: String,
        kind("type"): String,
        position: Num,
    }

    /// A team's label or the workspace's, which any team's issue may take; a group only holds labels, and takes none itself.
    pub(super) struct LabelAnswer {
        id: String,
        name: String,
        group("isGroup")?: bool,
    }

    /// Someone on a team, who an issue can be assigned to.
    struct Member {
        id: String,
        name: String,
        display("displayName")?: String,
        email?: Option<String>,
        active?: bool,
    }

    struct Milestones { nodes: Vec<NamedAnswer> }

    /// A project with its milestones, which an issue can be put in only with it.
    struct ProjectAnswer {
        id: String,
        name: String,
        milestones("projectMilestones"): Milestones,
    }

    /// A team's cycle: its number, and its name where it has one.
    struct CycleAnswer {
        id: String,
        number: Num,
        name?: Option<String>,
        active("isActive")?: bool,
        next("isNext")?: bool,
    }

    struct Id { id: String }
}

/// One of a team's lists Althar reads: which, how many to a page, narrowed how, and what of each.
struct List {
    list: &'static str,
    first: usize,
    filter: &'static str,
    fields: &'static str,
}

const STATES: List = List {
    list: "states",
    first: 100,
    filter: "",
    fields: "id name type position",
};

const MEMBERS: List = List {
    list: "members",
    first: 250,
    filter: "",
    fields: "id name displayName email active",
};

const PROJECTS: List = List {
    list: "projects",
    first: 100,
    filter: "",
    fields: "id name",
};

/// Fewer to a page: Linear counts each project's milestones against a query's bound.
const MILESTONES: List = List {
    list: "projects",
    first: 50,
    filter: "",
    fields: "id name projectMilestones(first: 50) { nodes { id name } }",
};

/// Those not past: the one under way, and those to come.
const CYCLES: List = List {
    list: "cycles",
    first: 100,
    filter: ", filter: { isPast: { eq: false } }",
    fields: "id number name isActive isNext",
};

/// Which team's lists to read: an issue's, by its id, or a team's own, before an issue is filed in it.
#[derive(Clone, Copy)]
pub(super) enum TeamOf<'a> {
    Issue(&'a str),
    Team(&'a str),
}

impl Linear {
    /// A team's labels and the workspace's, which any of its issues may take: page after page.
    pub(super) async fn team_labels(
        &self,
        team: &str,
    ) -> Result<Vec<LabelAnswer>, ConnectorFailed> {
        paged(None, |after: Option<String>| async move {
            let query = "query($teamId: ID!, $after: String) { issueLabels(first: 250, after: $after, filter: { or: [{ team: { id: { eq: $teamId } } }, { team: { null: true } }] }) { nodes { id name isGroup } pageInfo { hasNextPage endCursor } } }";
            let from = json!({ "teamId": team, "after": after });
            let page = self.http.graphql(&self.url, query, from);
            let Labels::<Connection<LabelAnswer>>(page) = page.await?;
            Ok(page.into())
        })
        .await
    }

    /// One of a team's lists, page by page: an issue's team's, in the one query.
    async fn of_team<T: Shape>(
        &self,
        of: TeamOf<'_>,
        which: &List,
    ) -> Result<Vec<T>, ConnectorFailed> {
        let List {
            list,
            first,
            filter,
            fields,
        } = which;
        let items = format!(
            "items: {list}(first: {first}, after: $after{filter}) {{ nodes {{ {fields} }} pageInfo {{ hasNextPage endCursor }} }}"
        );
        let items = &items;
        paged(None, |after: Option<String>| async move {
            let given = "query($id: String!, $after: String)";
            Ok(match of {
                TeamOf::Issue(id) => {
                    let query = format!("{given} {{ issue(id: $id) {{ team {{ {items} }} }} }}");
                    let from = json!({ "id": id, "after": after });
                    let page = self.http.graphql(&self.url, &query, from);
                    let OfIssue::<OfTeam<Items<Connection<T>>>>(OfTeam(Items(page))) = page.await?;
                    page.into()
                }
                TeamOf::Team(id) => {
                    let query = format!("{given} {{ team(id: $id) {{ {items} }} }}");
                    let from = json!({ "id": id, "after": after });
                    let page = self.http.graphql(&self.url, &query, from);
                    let OfTeam::<Items<Connection<T>>>(Items(page)) = page.await?;
                    page.into()
                }
            })
        })
        .await
    }

    /// A team's id: its own, or an issue's team's, asked of Linear.
    async fn team_of(&self, of: TeamOf<'_>) -> Result<String, ConnectorFailed> {
        match of {
            TeamOf::Team(team) => Ok(team.to_owned()),
            TeamOf::Issue(id) => {
                let query = "query($id: String!) { issue(id: $id) { team { id } } }";
                let team = self.http.graphql(&self.url, query, json!({ "id": id }));
                let OfIssue::<OfTeam<Id>>(OfTeam(team)) = team.await?;
                Ok(team.id)
            }
        }
    }

    /// A team's states, in their order on its board.
    pub(super) async fn states(&self, of: TeamOf<'_>) -> Result<Vec<StateAnswer>, ConnectorFailed> {
        let mut states: Vec<StateAnswer> = self.of_team(of, &STATES).await?;
        states.sort_by(on_the_board);
        Ok(states)
    }

    pub(super) async fn choices(
        &self,
        issue: &Issue,
        field: ChosenField,
        _wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        self.choices_of(TeamOf::Issue(&issue.id), field).await
    }

    pub(super) async fn choices_in(
        &self,
        team: &str,
        field: ChosenField,
        _wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        self.choices_of(TeamOf::Team(team), field).await
    }

    /// What a field can be set to for an issue in a team: the same whether the issue is filed yet or not.
    async fn choices_of(
        &self,
        of: TeamOf<'_>,
        field: ChosenField,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        Ok(match field {
            ChosenField::Status => {
                let states = self.states(of).await?.into_iter();
                states
                    .map(|state| Choice::new(state.id, state.name))
                    .collect()
            }
            // Its team's and the workspace's; a group only holds labels.
            ChosenField::Labels => {
                let labels = self.team_labels(&self.team_of(of).await?).await?;
                let labels = labels.into_iter();
                let labels = labels.filter(|label| label.group != Some(true));
                labels
                    .map(|label| Choice::new(label.id, label.name))
                    .collect()
            }
            // Its team's people, still active: who Linear lets it be assigned to.
            ChosenField::Assignee => {
                let members: Vec<Member> = self.of_team(of, &MEMBERS).await?;
                let members = members.into_iter();
                let members = members.filter(|member| member.active != Some(false));
                members.map(Member::choice).collect()
            }
            ChosenField::Project => {
                let projects: Vec<NamedAnswer> = self.of_team(of, &PROJECTS).await?;
                let projects = projects.into_iter();
                projects.map(|one| Choice::new(one.id, one.name)).collect()
            }
            // Each of its team's projects' milestones, in the project it puts the issue in, by both names as Linear shows them
            // together.
            ChosenField::Milestone => {
                let projects: Vec<ProjectAnswer> = self.of_team(of, &MILESTONES).await?;
                projects
                    .into_iter()
                    .flat_map(ProjectAnswer::choices)
                    .collect()
            }
            // Its team's cycles not past, by number as well as name, and the one under way and the next by those words.
            ChosenField::Cycle => {
                let mut cycles: Vec<CycleAnswer> = self.of_team(of, &CYCLES).await?;
                cycles.sort_by(|a, b| a.number.0.total_cmp(&b.number.0));
                cycles.into_iter().map(CycleAnswer::choice).collect()
            }
            ChosenField::Type => {
                let why = "Linear has no issue types: a label says what kind it is";
                return Err(cant_change(PRODUCT, IssueField::Type, why));
            }
            ChosenField::Components => {
                let why = "Linear has no components: a label or a project says what part it is in";
                return Err(cant_change(PRODUCT, IssueField::Components, why));
            }
        })
    }
}

/// States in their order on the board.
pub(super) fn on_the_board(a: &StateAnswer, b: &StateAnswer) -> std::cmp::Ordering {
    a.position.0.total_cmp(&b.position.0)
}

impl Member {
    fn choice(self) -> Choice {
        let also = [self.display, self.email.flatten()].into_iter().flatten();
        Choice {
            also: Some(also.filter(|word| !word.is_empty()).collect()),
            ..Choice::new(self.id, self.name)
        }
    }
}

impl ProjectAnswer {
    fn choices(self) -> Vec<Choice> {
        let milestones = self.milestones.nodes.into_iter();
        milestones
            .map(|milestone| Choice {
                also: Some(vec![format!("{} / {}", self.name, milestone.name)]),
                within: Some(self.id.clone()),
                ..Choice::new(milestone.id, milestone.name)
            })
            .collect()
    }
}

impl CycleAnswer {
    fn choice(self) -> Choice {
        let number = self.number;
        let mut also = vec![number.to_string()];
        if self.active == Some(true) {
            also.push("current".to_owned());
        }
        if self.next == Some(true) {
            also.push("next".to_owned());
        }
        let name = self.name.flatten();
        Choice {
            also: Some(also),
            ..Choice::new(self.id, name.unwrap_or_else(|| format!("Cycle {number}")))
        }
    }
}
