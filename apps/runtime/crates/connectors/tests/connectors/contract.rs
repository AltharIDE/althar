//! The models' contracts (packages/connectors/tests/contract.json), run on the Rust as `contract.ts` runs them on the
//! TypeScript: on the fake, and on every adapter, answered as the small services behind the TypeScript's answered.
//!
//! A step calls the connector, asks the subject to act as someone else, keeps a value, finds one in a list, goes through a
//! list, or is steps of its own; what the words of each mean is said there.

use std::collections::VecDeque;
use std::sync::LazyLock;

use althar_connectors::json::{Fields, stringify};
use althar_connectors::products::{Adapter, product_info};
use futures_util::future::LocalBoxFuture;
use regex::Regex;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::adapters::{Made, capabilities, text};
use crate::fakes::Fake;
use crate::replay::{Case, Play, Stage, Step, cases, read};

const CONTRACT: &str = include_str!("../../../../../../packages/connectors/tests/contract.json");
const SUBJECTS: &str =
    include_str!("../../../../../../packages/connectors/tests/contractSubjects.json");

/// What must hold: a value, how it is compared, what with, and why.
#[derive(Deserialize)]
struct Check(
    Value,
    String,
    #[serde(default)] Value,
    #[serde(default)] String,
);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Failing {
    reason: Option<Value>,
    #[serde(default)]
    says: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContractStep {
    /// Why, for whoever reads the data.
    #[serde(default, rename = "says")]
    _says: String,
    #[serde(default)]
    when: Vec<Check>,
    call: Option<String>,
    #[serde(rename = "do")]
    act: Option<String>,
    #[serde(default)]
    with: Vec<Value>,
    #[serde(default, rename = "let", deserialize_with = "given")]
    keep: Option<Value>,
    find: Option<Value>,
    #[serde(rename = "where")]
    of: Option<(String, String, Value)>,
    each: Option<Value>,
    #[serde(default)]
    steps: Vec<ContractStep>,
    #[serde(default)]
    finally: Vec<ContractStep>,
    #[serde(rename = "as")]
    name: Option<String>,
    fails: Option<Failing>,
    #[serde(default)]
    expect: Vec<Check>,
    #[serde(default)]
    check: Vec<Check>,
}

/// A null that is given is a value: none is one left out.
fn given<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(from).map(Some)
}

/// Whether one is the other: nothing at all is null, in an object as by itself.
fn same(one: &Value, other: &Value) -> bool {
    match (one, other) {
        (Value::Array(all), Value::Array(others)) => {
            all.len() == others.len() && all.iter().zip(others).all(|(one, other)| same(one, other))
        }
        (Value::Object(fields), Value::Object(others)) => fields
            .keys()
            .chain(others.keys())
            .all(|name| same(&one[name.as_str()], &other[name.as_str()])),
        _ => one == other,
    }
}

/// Whether an entry of a list is the one meant: the value itself, or an object with the fields given.
fn like(one: &Value, wanted: &Value) -> bool {
    match (one, wanted) {
        (Value::Object(_), Value::Object(fields)) => {
            fields.iter().all(|(name, wanted)| same(&one[name], wanted))
        }
        _ => same(one, wanted),
    }
}

fn lower(value: &Value) -> Value {
    match value {
        Value::String(text) => json!(text.to_lowercase()),
        Value::Array(values) => values.iter().map(lower).collect(),
        other => other.clone(),
    }
}

/// A value within a text, as JavaScript puts it there.
fn within(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| stringify(value), str::to_owned)
}

/// Whether a value compares as the contract's words for it say.
fn holds(value: &Value, how: &str, what: &Value) -> bool {
    let none = Vec::new();
    let entries = value.as_array().unwrap_or(&none);
    let of_text = |compare: fn(&str, &str) -> bool| {
        let both = value.as_str().zip(what.as_str());
        both.is_some_and(|(value, what)| compare(value, what))
    };
    match how {
        "is" => same(value, what),
        "is not" => !same(value, what),
        "is, in any case" => same(&lower(value), &lower(what)),
        "is one of" => what
            .as_array()
            .is_some_and(|all| all.iter().any(|one| same(value, one))),
        "is a list" => value.is_array(),
        "is from" => within(value) >= within(what),
        "filled" => !entries.is_empty() || value.as_str().is_some_and(|text| !text.is_empty()),
        "holds" => json!(entries.len()) == *what,
        "says" => of_text(|value, what| value.contains(what)),
        "starts" => of_text(|value, what| value.starts_with(what)),
        "has" => entries.iter().any(|one| like(one, what)),
        "has no" => value.is_array() && !entries.iter().any(|one| like(one, what)),
        "has one" => entries.iter().filter(|one| like(one, what)).count() == 1,
        "has first, if at all" => {
            let at = entries.iter().position(|one| like(one, what));
            at.unwrap_or_default() == 0
        }
        other => panic!("the contract compares nothing by {other:?}"),
    }
}

/// A connector the contract runs on, with what stands around it.
trait Subject {
    /// What it says of itself: its capabilities, and how it releases.
    fn host(&self) -> Value;
    /// Calls it: what the call gave, or failed with, as the vectors hold it.
    fn call<'a>(&'a mut self, name: &'a str, given: Vec<Value>) -> LocalBoxFuture<'a, Value>;
    /// Acts as someone else, or gives a name.
    fn act<'a>(&'a mut self, name: &'a str, given: &'a [Value]) -> LocalBoxFuture<'a, Value>;
}

type Held = Result<(), String>;

/// One test of a contract as it runs: what it has kept so far.
struct Running<'a> {
    subject: &'a mut dyn Subject,
    kept: Fields,
}

static WHOLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\{([\w.]+)\}$").expect("a pattern"));
static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{([\w.]+)\}").expect("a pattern"));

impl Running<'_> {
    /// What is at a path of what was kept: `last` is a list's last, and what isn't there is none.
    fn at(&self, path: &str) -> Option<&Value> {
        let mut path = path.split('.');
        let first = self.kept.get(path.next()?);
        path.fold(first, |within, name| match within? {
            Value::Array(all) if name == "last" => all.last(),
            Value::Array(all) => all.get(name.parse::<usize>().ok()?),
            within => within.get(name),
        })
    }

    /// A value with what was kept in place of its names; none where all it is wasn't there.
    fn filled(&self, value: &Value) -> Option<Value> {
        Some(match value {
            Value::String(text) => {
                if let Some(path) = WHOLE.captures(text) {
                    return self.at(&path[1]).cloned();
                }
                let put = |path: &regex::Captures<'_>| {
                    self.at(&path[1])
                        .map_or_else(|| "undefined".to_owned(), within)
                };
                json!(PART.replace_all(text, put))
            }
            Value::Array(all) => all
                .iter()
                .map(|one| self.filled(one).unwrap_or_default())
                .collect(),
            Value::Object(fields) => {
                let mut all = Fields::new();
                for (name, value) in fields {
                    match self.filled(value) {
                        Some(Value::Object(spread)) if name == "..." => all.extend(spread),
                        Some(value) if name != "..." => drop(all.insert(name.clone(), value)),
                        _ => {}
                    }
                }
                Value::Object(all)
            }
            other => other.clone(),
        })
    }

    fn value(&self, value: &Value) -> Value {
        self.filled(value).unwrap_or_default()
    }

    fn checked(&self, checks: &[Check]) -> Held {
        for Check(value, how, what, why) in checks {
            let (found, wanted) = (self.value(value), self.value(what));
            if !holds(&found, how, &wanted) {
                let value = within(value);
                let (wanted, found) = (stringify(&wanted), stringify(&found));
                return Err(format!("{value} {how} {wanted} ({why}): {found}"));
            }
        }
        Ok(())
    }

    async fn all(&mut self, steps: &[ContractStep]) -> Held {
        for step in steps {
            Box::pin(self.step(step)).await?;
        }
        Ok(())
    }

    /// A call that is to fail, and how it did.
    async fn failed(&mut self, call: &str, given: Vec<Value>, fails: &Failing) -> Held {
        let said = self.subject.call(call, given).await;
        let Some(failed) = said.get("failed") else {
            return Err(format!("{call} is refused: {}", stringify(&said)));
        };
        let reason = fails.reason.as_ref();
        if reason.is_some_and(|reason| *reason != failed["reason"]) {
            return Err(format!("{call} fails with {reason:?}: {failed}"));
        }
        let message = &failed["message"];
        let unsaid = |says: &&Value| !holds(message, "says", &self.value(says));
        match fails.says.iter().find(unsaid) {
            Some(says) => Err(format!("{call}'s failure says {says}: {message}")),
            None => Ok(()),
        }
    }

    async fn step(&mut self, step: &ContractStep) -> Held {
        let met =
            |Check(value, how, what, _): &Check| holds(&self.value(value), how, &self.value(what));
        if !step.when.iter().all(met) {
            return Ok(());
        }
        let given: Vec<Value> = step.with.iter().map(|given| self.value(given)).collect();
        let mut kept = self.kept.get("it").cloned();
        if let Some(call) = &step.call {
            if let Some(fails) = &step.fails {
                return self.failed(call, given, fails).await;
            }
            let said = self.subject.call(call, given).await;
            let Some(ok) = said.get("ok") else {
                return Err(format!("{call} gave {}", stringify(&said)));
            };
            kept = Some(ok.clone());
        } else if let Some(act) = &step.act {
            kept = Some(self.subject.act(act, &given).await);
        } else if let (Some(list), Some((field, how, what))) = (&step.find, &step.of) {
            let (all, what) = (self.value(list), self.value(what));
            let mut all = all.as_array().into_iter().flatten();
            let found = all.find(|one| holds(&one[field], how, &what));
            let missing = || format!("one of {list} has a {field} that {how} {what}");
            kept = Some(found.ok_or_else(missing)?.clone());
        } else if let Some(value) = &step.keep {
            kept = self.filled(value);
        } else if let Some(list) = &step.each {
            let name = step.name.as_deref().unwrap_or("it");
            for one in self.value(list).as_array().into_iter().flatten() {
                self.keep(name, Some(one.clone()));
                self.all(&step.steps).await?;
            }
            return Ok(());
        } else if !step.steps.is_empty() {
            let held = self.all(&step.steps).await;
            // Done whatever they came to, and nothing said of how it went.
            drop(self.all(&step.finally).await);
            held?;
            kept = self.kept.get("it").cloned();
        }
        if let Some(name) = &step.name {
            self.keep(name, kept.clone());
        }
        self.keep("it", kept);
        self.checked(&step.expect)?;
        self.checked(&step.check)
    }

    fn keep(&mut self, name: &str, value: Option<Value>) {
        match value {
            Some(value) => drop(self.kept.insert(name.to_owned(), value)),
            None => drop(self.kept.remove(name)),
        }
    }
}

/// Runs a contract's tests on a subject, each from nothing but what it is given, and says each that doesn't hold.
async fn run(contract: &str, name: &str, subject: &mut dyn Subject, given: &Value) -> Vec<String> {
    let all: Value = serde_json::from_str(CONTRACT).expect("the contract is JSON");
    let tests = all[contract].as_object().expect("a contract of that name");
    let mut broken = Vec::new();
    for (says, steps) in tests {
        let mut kept = given.as_object().expect("what it is given").clone();
        kept.insert("host".to_owned(), subject.host());
        let steps: Vec<ContractStep> = read(steps);
        let mut running = Running { subject, kept };
        if let Err(why) = running.all(&steps).await {
            broken.push(format!("{name}, {contract}: {says}\n    {why}"));
        }
    }
    broken
}

fn said_of(made: &Adapter) -> Value {
    let releasing = made.host.as_ref().map(|host| host.releasing());
    json!({ "capabilities": capabilities(made), "releasing": releasing })
}

/// The Rust fake, whose controls act as CI and other people do.
struct Faked {
    fake: Box<Fake>,
    path: Value,
    /// How many names or changes it has given.
    given: usize,
}

impl Faked {
    async fn of(options: Value, path: &[&str]) -> Self {
        let fake = Fake::of(&options);
        let mut faked = Self {
            fake,
            path: json!(path),
            given: 0,
        };
        faked.control("addRepository", vec![json!(path)]).await;
        faked
    }

    async fn control(&mut self, name: &str, given: Vec<Value>) -> Value {
        let said = self.call(name, given).await;
        said.get("ok")
            .unwrap_or_else(|| panic!("{name} gave {said}"))
            .clone()
    }
}

impl Subject for Faked {
    fn host(&self) -> Value {
        said_of(self.fake.adapter())
    }

    fn call<'a>(&'a mut self, name: &'a str, given: Vec<Value>) -> LocalBoxFuture<'a, Value> {
        Box::pin(async move {
            let step = Step::of(name, given);
            let said = self.fake.play(&step).await;
            said.unwrap_or_else(|| panic!("the fake has no call {name}"))
        })
    }

    fn act<'a>(&'a mut self, name: &'a str, given: &'a [Value]) -> LocalBoxFuture<'a, Value> {
        Box::pin(async move {
            self.given += 1;
            let (path, nth) = (self.path.clone(), self.given);
            let tag = given.first().cloned().unwrap_or_default();
            match name {
                "branch" => json!(format!("althar/contract-{nth}")),
                "tagName" => json!(format!("v0.7.{nth}")),
                "cleanup" => Value::Null,
                "ready" => {
                    let opened = json!({ "path": path, "title": "Retry refunds", "author": "you" });
                    let opened = self.control("addPullRequest", vec![opened]).await;
                    opened["number"].clone()
                }
                "startRun" => {
                    let gates = json!([{ "name": "release" }, { "name": "production", "approvable": false }]);
                    let run = json!({ "ref": tag, "gates": gates });
                    self.control("startRun", vec![path, run]).await
                }
                "draft" => {
                    let files = json!(["Althar-arm64.dmg"]);
                    self.control("draftRelease", vec![path, tag, files]).await
                }
                "failedRun" => {
                    let run = json!({ "ref": tag, "state": "failed" });
                    self.control("startRun", vec![path, run]).await
                }
                other => panic!("the subject does nothing called {other:?}"),
            }
        })
    }
}

fn holding(broken: &[String]) {
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

#[tokio::test]
async fn the_fake_is_a_code_host_and_a_tracker_as_the_contract_has_them() {
    let path = ["meridian", "api"];
    let mut fake = Faked::of(json!({ "pushUrl": "/tmp/fake" }), &path).await;
    let issue = json!({ "ref": "MER-231", "title": "Rate-limit refunds like charges" });
    fake.control("addIssue", vec![issue]).await;
    let mut broken = run("host", "the fake", &mut fake, &json!({ "path": path })).await;
    broken.extend(
        run(
            "tracker",
            "the fake",
            &mut fake,
            &json!({ "ref": "MER-231" }),
        )
        .await,
    );
    holding(&broken);
}

#[tokio::test]
async fn the_fake_merges_as_each_host_does_and_the_contract_has_it() {
    let path = ["meridian", "api"];
    let mut broken = Vec::new();
    for (product, queue) in [
        ("github", false),
        ("github", true),
        ("gitlab", false),
        ("gitlab", true),
        ("bitbucket_cloud", false),
        ("bitbucket_cloud", true),
        ("bitbucket_dc", false),
    ] {
        let mut fake = Faked::of(json!({ "product": product }), &path).await;
        if queue {
            fake.control("mergeQueue", Vec::new()).await;
        }
        let name = format!("the fake as {product}, with a queue {queue}");
        broken.extend(run("merging", &name, &mut fake, &json!({ "path": path })).await);
    }
    holding(&broken);
}

#[tokio::test]
async fn the_fake_releases_as_each_host_does_and_the_contract_has_it() {
    let path = ["meridian", "desktop"];
    let other = "5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e";
    let mut broken = Vec::new();
    for product in ["github", "gitlab", "bitbucket_cloud", "bitbucket_dc"] {
        let mut fake = Faked::of(json!({ "product": product }), &path).await;
        let given = json!({ "path": path, "otherCommit": other });
        broken.extend(run("releasing", product, &mut fake, &given).await);
    }
    holding(&broken);
}

/// An adapter over what its small service answered the TypeScript's: the contract makes the same calls of it, in the same
/// order, and each asks the same.
struct Adapted {
    stage: Stage,
    made: Made,
    /// The calls the TypeScript's contract made, each with what it gave.
    calls: VecDeque<(Step, Value)>,
    /// What the subject gives, by its name in the data, in order.
    gives: Value,
    given: Fields,
    differs: Vec<String>,
}

impl Adapted {
    fn of(case: &Case, subject: &Value) -> Self {
        let stage = Stage::default();
        let make = product_info(text(&subject["make"])).and_then(|info| info.make);
        let made = make.expect("a product with an adapter")(stage.options(&case.input.options));
        let steps = case.input.steps.iter().cloned();
        Self {
            stage,
            made: Made(made),
            calls: steps.zip(case.output.iter().cloned()).collect(),
            gives: subject.clone(),
            given: Fields::new(),
            differs: Vec::new(),
        }
    }

    /// What the subject gives next under a name.
    fn next(&mut self, name: &str) -> Value {
        let at = self.given.get(name).and_then(Value::as_u64);
        let at = at.unwrap_or_default();
        self.given.insert(name.to_owned(), json!(at + 1));
        let one = usize::try_from(at)
            .ok()
            .and_then(|at| self.gives[name].get(at));
        one.unwrap_or_else(|| panic!("the subject gives no {name} number {at}"))
            .clone()
    }
}

impl Subject for Adapted {
    fn host(&self) -> Value {
        said_of(&self.made.0)
    }

    fn call<'a>(&'a mut self, name: &'a str, given: Vec<Value>) -> LocalBoxFuture<'a, Value> {
        Box::pin(async move {
            let Some((step, wanted)) = self.calls.pop_front() else {
                panic!("{name} is one more call than the TypeScript's contract made");
            };
            let given = json!(given);
            if step.call != name || !same(&json!(step.input), &given) {
                let (was, input) = (&step.call, stringify(&json!(step.input)));
                let now = stringify(&given);
                self.differs.push(format!(
                    "the call\n      TypeScript: {was} {input}\n      Rust:       {name} {now}"
                ));
            }
            let (said, differs) = self.stage.compare(&self.made, &step, &wanted).await;
            self.differs
                .extend(differs.iter().map(|differs| format!("{name}: {differs}")));
            said
        })
    }

    fn act<'a>(&'a mut self, name: &'a str, _given: &'a [Value]) -> LocalBoxFuture<'a, Value> {
        Box::pin(std::future::ready(match name {
            "branch" | "ready" | "tagName" => self.next(name),
            // What was done to the service, its answers already tell.
            "startRun" | "draft" | "failedRun" | "cleanup" => Value::Null,
            other => panic!("the subject does nothing called {other:?}"),
        }))
    }
}

#[tokio::test(start_paused = true)]
async fn every_adapter_keeps_the_contract() {
    let subjects: Vec<Value> = serde_json::from_str(SUBJECTS).expect("the subjects are JSON");
    let cases = cases(include_str!("../vectors/contract.adapters.json"));
    assert_eq!(cases.len(), subjects.len(), "a case for each subject");
    let mut broken = Vec::new();
    for (case, subject) in cases.iter().zip(&subjects) {
        let name = text(&subject["name"]);
        assert_eq!(case.input.make, text(&subject["make"]), "{name}");
        let mut adapted = Adapted::of(case, subject);
        broken.extend(run(text(&subject["contract"]), name, &mut adapted, subject).await);
        broken.extend(
            adapted
                .differs
                .iter()
                .map(|differs| format!("{name}: {differs}")),
        );
        if !adapted.calls.is_empty() {
            let left = adapted.calls.len();
            broken.push(format!(
                "{name}: {left} calls the TypeScript's contract made weren't"
            ));
        }
    }
    holding(&broken);
}
