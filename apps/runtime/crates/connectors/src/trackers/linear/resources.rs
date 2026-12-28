//! Linear's documents, projects, milestones, initiatives and updates, and how issues relate, as the calls past the model ask
//! for them: its public GraphQL contracts, checked against @linear/sdk 102.0.0. Variables carry all of a person's text.

use serde_json::{Value, json};

use crate::json::{Fields, fields};
use crate::model::words;
use crate::service_api::ApiRequest;

words! {
    /// One of Linear's resources beside its issues.
    LinearResource {
        /// A document.
        Document = "document",
        /// A project.
        Project = "project",
        /// A project's milestone.
        Milestone = "milestone",
        /// An initiative.
        Initiative = "initiative",
        /// An update on a project.
        ProjectUpdate = "project_update",
        /// An update on an initiative.
        InitiativeUpdate = "initiative_update",
    }

    /// Which way an issue's relations go.
    RelationDirection {
        /// From it.
        Outgoing = "outgoing",
        /// To it.
        Incoming = "incoming",
    }

    /// How an issue relates to another.
    LinearRelation {
        /// It blocks the other.
        Blocks = "blocks",
        /// The other blocks it.
        BlockedBy = "blocked_by",
        /// They have to do with each other.
        Related = "related",
        /// It is the other again.
        Duplicate = "duplicate",
    }
}

/// What Linear's API calls a resource.
struct Spec {
    list: &'static str,
    kind: &'static str,
    fields: &'static str,
    result: &'static str,
}

impl LinearResource {
    fn spec(self) -> Spec {
        let (list, kind, fields, result) = match self {
            Self::Document => (
                "documents",
                "Document",
                "id title content url updatedAt",
                "document",
            ),
            Self::Project => (
                "projects",
                "Project",
                "id name description content url targetDate status { id name }",
                "project",
            ),
            Self::Milestone => (
                "projectMilestones",
                "ProjectMilestone",
                "id name description targetDate project { id name }",
                "projectMilestone",
            ),
            Self::Initiative => (
                "initiatives",
                "Initiative",
                "id name description content url status targetDate",
                "initiative",
            ),
            Self::ProjectUpdate => (
                "projectUpdates",
                "ProjectUpdate",
                "id body url health createdAt project { id name }",
                "projectUpdate",
            ),
            Self::InitiativeUpdate => (
                "initiativeUpdates",
                "InitiativeUpdate",
                "id body url health createdAt initiative { id name }",
                "initiativeUpdate",
            ),
        };
        Spec {
            list,
            kind,
            fields,
            result,
        }
    }

    /// A page of them.
    pub fn list(
        self,
        cursor: Option<&str>,
        limit: Option<usize>,
        filter: Option<&Fields>,
    ) -> ApiRequest {
        let Spec {
            list, kind, fields, ..
        } = self.spec();
        let query = format!(
            "query($first: Int!, $after: String, $filter: {kind}Filter) {{ result: {list}(first: $first, after: $after, filter: $filter) {{ nodes {{ {fields} }} pageInfo {{ hasNextPage endCursor }} }} }}"
        );
        let first = limit.unwrap_or(50);
        let filter = filter.cloned().unwrap_or_default();
        let variables = json!({ "first": first, "after": cursor, "filter": filter });
        asking(query, variables)
    }

    /// One of them.
    pub fn read(self, id: Option<&str>) -> ApiRequest {
        let Spec { fields, result, .. } = self.spec();
        let query = format!("query($id: String!) {{ result: {result}(id: $id) {{ {fields} }} }}");
        asking(query, by_id(id))
    }

    /// Makes one, or changes the one of an id.
    pub fn save(self, id: Option<&str>, data: Option<&Fields>) -> ApiRequest {
        let Spec {
            kind,
            fields: seen,
            result,
            ..
        } = self.spec();
        let (given, how, which) = match id {
            Some(_) => ("$id: String!, ", "Update", "id: $id, "),
            None => ("", "Create", ""),
        };
        let query = format!(
            "mutation({given}$input: {kind}{how}Input!) {{ result: {result}{how}({which}input: $input) {{ success {result} {{ {seen} }} }} }}"
        );
        let data = data.cloned().unwrap_or_default();
        let input = Some(Value::Object(data));
        let variables = fields([("id", id.map(|id| json!(id))), ("input", input)]);
        asking(query, variables)
    }
}

fn by_id(id: Option<&str>) -> Value {
    fields([("id", id.map(|id| json!(id)))])
}

fn asking(query: impl Into<String>, variables: Value) -> ApiRequest {
    let variables = match variables {
        Value::Object(variables) => Some(variables),
        _ => None,
    };
    ApiRequest {
        query: Some(query.into()),
        variables,
        ..ApiRequest::default()
    }
}

/// A page of how an issue relates to others.
pub fn linear_relations_request(
    issue: &str,
    direction: RelationDirection,
    cursor: Option<&str>,
) -> ApiRequest {
    let list = match direction {
        RelationDirection::Incoming => "inverseRelations",
        RelationDirection::Outgoing => "relations",
    };
    let query = format!(
        "query($id: String!, $after: String) {{ issue(id: $id) {{ result: {list}(first: 100, after: $after) {{ nodes {{ id type issue {{ id identifier title state {{ name }} }} relatedIssue {{ id identifier title state {{ name }} }} }} pageInfo {{ hasNextPage endCursor }} }} }} }}"
    );
    asking(query, json!({ "id": issue, "after": cursor }))
}

/// Relates an issue to another, or takes the relation of an id away.
pub fn linear_relation_change(
    issue: &str,
    related: &str,
    kind: LinearRelation,
    remove: Option<&str>,
) -> ApiRequest {
    if let Some(id) = remove {
        let query = "mutation($id: String!) { result: issueRelationDelete(id: $id) { success } }";
        return asking(query, json!({ "id": id }));
    }
    // Linear says only what blocks: what is blocked by the other is the other blocking it.
    let (from, to, kind) = match kind {
        LinearRelation::BlockedBy => (related, issue, "blocks"),
        kind => (issue, related, kind.as_str()),
    };
    let query = "mutation($input: IssueRelationCreateInput!) { result: issueRelationCreate(input: $input) { success issueRelation { id type issue { identifier } relatedIssue { identifier } } } }";
    let input = json!({ "issueId": from, "relatedIssueId": to, "type": kind });
    asking(query, json!({ "input": input }))
}
