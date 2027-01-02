//! An issue's fields as agents name them, read against its tracker: what is set, what is so already and what is left off, and
//! why; and an issue in words: held to the TypeScript's (packages/runtime/tests/connections/issues/issueFields.test.ts,
//! issueWords.test.ts).

use std::collections::{BTreeMap, HashMap};

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{
    Account, Asked, Assignees, Choice, ChosenField, Container, Issue, IssueChange, IssueComment,
    IssueField, IssuePage, IssueQuery, Mine, NewIssue, NewLink, Product, Started, Tracker,
    TrackerCapabilities,
};
use althar_record::json::Json;
use althar_rt_place::issues::fields::{At, Choices, Wanted};
use althar_rt_place::issues::words::{issue_words, length_among};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Case {
    name: String,
    input: Value,
    output: Value,
}

/// What the tracker has of its own.
#[derive(Clone, Deserialize)]
struct There {
    choices: HashMap<ChosenField, Vec<Choice>>,
    issues: HashMap<String, Issue>,
}

#[derive(Deserialize)]
struct Given {
    wanted: Value,
    issue: Option<Issue>,
    product: Product,
    changes: Vec<IssueField>,
    gaps: BTreeMap<IssueField, String>,
    assignees: Assignees,
    login: Option<String>,
    people: Vec<Choice>,
    fails: Option<ChosenField>,
}

/// A tracker that reads what it is asked from a case, and does nothing.
struct Stood {
    there: There,
    given: Given,
    can: TrackerCapabilities,
}

impl Stood {
    fn of(there: There, given: Given) -> Self {
        let can = TrackerCapabilities {
            links: true,
            starts: true,
            changes: given.changes.clone(),
            creates: Vec::new(),
            assignees: given.assignees,
            finds: BTreeMap::new(),
            repositories: false,
            gaps: given.gaps.clone(),
        };
        Self { there, given, can }
    }

    fn failed(&self, message: impl Into<String>) -> ConnectorFailed {
        ConnectorFailed::new(self.given.product, Reason::Unreachable, message)
    }

    /// Choices as it lists them; a label it makes as it is asked for one, as GitHub's.
    fn listed<'a>(&'a self, field: ChosenField, wanted: Option<&'a str>) -> Asked<'a, Vec<Choice>> {
        Box::pin(async move {
            if self.given.fails == Some(field) {
                return Err(self.failed("timed out"));
            }
            let made = wanted.filter(|name| name.starts_with("new-"));
            if let (ChosenField::Labels, Some(name)) = (field, made) {
                return Ok(serde_json::from_value(json!([{ "id": name, "name": name }])).unwrap());
            }
            let mut all = match field {
                ChosenField::Assignee => self.given.people.clone(),
                _ => Vec::new(),
            };
            all.extend(self.there.choices[&field].iter().cloned());
            Ok(all)
        })
    }
}

impl Tracker for Stood {
    fn product(&self) -> Product {
        self.given.product
    }

    fn capabilities(&self) -> &TrackerCapabilities {
        &self.can
    }

    fn account(&self) -> Asked<'_, Account> {
        let login = self.given.login.as_deref();
        let id = if login.is_some() { "u9" } else { "u1" };
        let account = json!({ "id": id, "login": login.unwrap_or("ada"), "name": "Ada" });
        Box::pin(async move { Ok(serde_json::from_value(account).unwrap()) })
    }

    fn issue<'a>(&'a self, reference: &'a str) -> Asked<'a, Issue> {
        Box::pin(async move {
            let found = self.there.issues.get(reference).cloned();
            found.ok_or_else(|| self.failed(format!("no issue {reference}")))
        })
    }

    fn choices<'a>(
        &'a self,
        _: &'a Issue,
        field: ChosenField,
        wanted: Option<&'a str>,
    ) -> Asked<'a, Vec<Choice>> {
        self.listed(field, wanted)
    }

    fn choices_in<'a>(
        &'a self,
        _: &'a str,
        field: ChosenField,
        wanted: Option<&'a str>,
    ) -> Asked<'a, Vec<Choice>> {
        self.listed(field, wanted)
    }

    fn mine<'a>(&'a self, _: &'a Mine) -> Asked<'a, Vec<Issue>> {
        unreachable!("lists none")
    }

    fn find<'a>(&'a self, _: &'a IssueQuery) -> Asked<'a, IssuePage> {
        unreachable!("searches nothing")
    }

    fn comments<'a>(&'a self, _: &'a Issue, _: usize) -> Asked<'a, Vec<IssueComment>> {
        unreachable!("reads no comments")
    }

    fn comment<'a>(&'a self, _: &'a Issue, _: &'a str) -> Asked<'a, ()> {
        unreachable!("writes nothing")
    }

    fn link<'a>(&'a self, _: &'a Issue, _: &'a NewLink) -> Asked<'a, ()> {
        unreachable!("writes nothing")
    }

    fn start<'a>(&'a self, _: &'a Issue) -> Asked<'a, Started> {
        unreachable!("writes nothing")
    }

    fn containers(&self) -> Asked<'_, Vec<Container>> {
        unreachable!("lists none")
    }

    fn create<'a>(&'a self, _: &'a str, _: &'a NewIssue) -> Asked<'a, Issue> {
        unreachable!("writes nothing")
    }

    fn update<'a>(&'a self, _: &'a Issue, _: &'a IssueChange) -> Asked<'a, Issue> {
        unreachable!("writes nothing")
    }
}

fn asked(given: &Value) -> Result<Wanted, String> {
    Wanted::asked(&Json::parse(&given.to_string()).unwrap())
}

#[tokio::test]
async fn each_field_reads_as_the_typescript_reads_it() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("vectors/issueFields.json")).unwrap();
    let there = cases.iter().find(|case| case.name == "what there is");
    let there: There = serde_json::from_value(there.unwrap().output.clone()).unwrap();
    let mut read = 0;
    for case in cases {
        match case.name.as_str() {
            "what there is" => {}
            "a priority said" => {
                let said = case.input.as_array().unwrap().iter();
                let levels: Vec<Value> = said
                    .map(|said| match asked(&json!({ "priority": said })) {
                        Ok(wanted) => serde_json::to_value(wanted.priority).unwrap(),
                        Err(why) => {
                            let said = said.as_str().unwrap();
                            assert!(why.ends_with(&format!("not “{said}”.")), "{why}");
                            Value::Null
                        }
                    })
                    .collect();
                assert_eq!(Value::from(levels), case.output);
            }
            name => {
                let given: Given = serde_json::from_value(case.input).unwrap();
                let wanted = asked(&given.wanted).unwrap();
                let stood = Stood::of(there.clone(), given);
                let at = At {
                    tracker: &stood,
                    issue: stood.given.issue.as_ref(),
                    container: "Meridian",
                    repository: Some("acme/web".to_owned()),
                    read: &Choices::default(),
                    connection_id: "conn",
                };
                let came = at.read(&wanted).await;
                let came =
                    json!({ "change": came.change, "left": came.left, "already": came.already });
                assert_eq!(
                    whole(came),
                    whole(case.output),
                    "{name}: {}",
                    stood.given.wanted
                );
                read += 1;
            }
        }
    }
    assert!(read >= 40, "{read}");
}

#[test]
fn an_issue_is_said_as_the_typescript_says_it() {
    #[derive(Deserialize)]
    struct Said {
        issue: Issue,
        comments: Value,
        length: Option<usize>,
    }
    let cases: Vec<Case> = serde_json::from_str(include_str!("vectors/issueWords.json")).unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let said: Said = serde_json::from_value(case.input).unwrap();
        // None asked for, why they couldn't be read, or those there are.
        let comments = match said.comments {
            Value::Null => None,
            Value::String(why) => Some(Err(why)),
            all => Some(Ok(serde_json::from_value(all).unwrap())),
        };
        let words = issue_words(
            &said.issue,
            comments,
            said.length.unwrap_or(length_among(1)),
        );
        assert_eq!(Value::from(words), case.output, "{}", case.name);
    }
}

/// A value with each number as JavaScript has it, whole or not.
fn whole(value: Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64()),
        Value::Array(all) => all.into_iter().map(whole).collect(),
        Value::Object(all) => all
            .into_iter()
            .map(|(key, one)| (key, whole(one)))
            .collect(),
        value => value,
    }
}
