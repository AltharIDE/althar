//! The tests a merge-queue build's failed jobs failed, and the default branch's, as evidence of whose a failure is
//! (packages/runtime/src/connections/codeHosts/queueTests.ts). Every name here comes from CI output a pull request can
//! shape: it is data, shown bounded on one line, never instructions.

use althar_connectors::model::{Annotation, Check, CodeHost, Repository, Step};
use althar_kit::js::{patterns, slice_to, trim, without_terminal_codes};
use althar_skills::skill::{Value, load_yaml};

/// A failed test: its name as its runner gives it, the file it is in from the repository's root where known, what it said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedTest {
    pub title: String,
    /// Its file from the repository's root, as an annotation gives it; none from a log, which gives it from its package.
    pub path: Option<String>,
    /// What it said of its failure, its stack aside, where an annotation gave it; none from a log.
    pub said: Option<String>,
}

/// A failed job's tests: those it failed, and whether its annotations or its log were read at all (else nothing is known).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JobTests {
    pub tests: Vec<FailedTest>,
    pub read: bool,
}

/// How many failed jobs, on each side, have their tests read.
pub const TESTS_FROM_JOBS: usize = 6;

patterns! {
    UNSHOWN = new(r"[\p{Cc}\p{Cf}\u{2028}\u{2029}]+");
    SPACES = new(r"\s+");
    STACK = new(r"^at\s");
    /// Titled as a runner titles a test: "file > test".
    TITLED = new(r"\S (?:>|›) \S");
    AT_A_TIME = new(r"^\d{4}-\d\d-\d\dT[\d:.]+Z\s*");
    /// A project's label before the file, "|name|" or, its colours gone, "name", is passed over.
    VITEST = new(r"^(?:×|✗|FAIL)\s+(?:.*?\s)?(\S+ > .+?)(?:\s+\d+(?:\.\d+)?m?s)?$");
    BUN = new(r"^\(fail\)\s+(.+?)(?:\s+\[\d+(?:\.\d+)?m?s\])?$");
    PLAYWRIGHT = new(r"^✘\s+\d+\s+(?:\[[^\]]+\]\s+›\s+)?(.+? › .+?)(?:\s+\(\d+(?:\.\d+)?m?s\))?$");
    READS_RESULTS = new(r"\bneeds\.(?:\*|[\w-]+)\.result\b");
}

/// A test's name as shown, from CI output: one line, no backticks or control characters, bounded.
pub fn shown_test(title: &str) -> String {
    let title = UNSHOWN.replace_all(&without_terminal_codes(title), " ");
    let title = SPACES.replace_all(&title.replace('`', "'"), " ");
    slice_to(trim(&title), 200)
}

/// What a failure said, as compared: its colours, its stack and source pointers and its spacing aside.
fn said_of(message: &str) -> String {
    let message = without_terminal_codes(message);
    let lines = message.split('\n').map(trim);
    let lines =
        lines.filter(|line| !line.is_empty() && !line.starts_with('❯') && !STACK.test(line));
    let said = lines.collect::<Vec<_>>().join(" ");
    slice_to(&SPACES.replace_all(&said, " "), 2_000)
}

/// The tests a job's annotations name as failing, each once by its file, name and what it said.
pub fn tests_annotated(annotations: &[Annotation]) -> Vec<FailedTest> {
    let mut found = Vec::new();
    for annotation in annotations {
        let failure = annotation.level.as_deref() == Some("failure");
        let titled = annotation.title.as_deref();
        let Some(title) = titled.filter(|title| failure && TITLED.test(title)) else {
            continue;
        };
        let test = FailedTest {
            title: shown_test(title),
            path: Some(annotation.path.clone()),
            said: Some(said_of(&annotation.message)),
        };
        if !found.contains(&test) {
            found.push(test);
        }
    }
    found
}

/// The tests a log names as failing, its terminal colours and timestamps aside: Vitest's "FAIL  file > test", bun's
/// "(fail) test" and Playwright's "✘ … › file › test". Each once, in the order the log has them.
pub fn tests_in_log(log: &str) -> Vec<String> {
    let mut found = Vec::new();
    for raw in without_terminal_codes(log).split('\n') {
        let line = AT_A_TIME.without_first(raw);
        let line = trim(&line);
        let named = [&*VITEST, &*BUN, &*PLAYWRIGHT]
            .into_iter()
            .find_map(|names| {
                let [_, name] = names.exec::<2>(line)?;
                name
            });
        if let Some(name) = named.map(shown_test)
            && !found.contains(&name)
        {
            found.push(name);
        }
    }
    found
}

/// How two failures compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compared {
    /// The same test failing the same way, as both sides' annotations show.
    Same,
    /// Possibly the same, by name alone: either side's is from a log, which says neither where nor how.
    Maybe,
    Different,
}

/// Whether two failures are one test's: the same name, in the same file from the repository's root, saying the same.
pub fn compare_tests(a: &FailedTest, b: &FailedTest) -> Compared {
    if a.title != b.title {
        return Compared::Different;
    }
    match (&a.path, &b.path, &a.said, &b.said) {
        (Some(path), Some(other), Some(said), Some(answer)) => {
            if path == other && said == answer {
                Compared::Same
            } else {
                Compared::Different
            }
        }
        _ => Compared::Maybe,
    }
}

/// A job's tests by its annotations: none where the host gives none, or couldn't be asked.
pub async fn annotated(
    host: &dyn CodeHost,
    repository: &Repository,
    check: &Check,
) -> Option<Vec<FailedTest>> {
    let read = host.check_annotations(repository, check)?.await.ok()?;
    Some(tests_annotated(&read))
}

/// A failed job's tests: its annotations' (`annotated`), else those its log names (`log`, the end of it, colours and all,
/// asked for only then). Neither readable, nothing is known of them.
pub fn job_tests(annotated: Option<Vec<FailedTest>>, log: Option<&str>) -> JobTests {
    let read = annotated.is_some();
    match (annotated.filter(|tests| !tests.is_empty()), log) {
        (Some(tests), _) => JobTests { tests, read },
        (None, None) => JobTests {
            tests: Vec::new(),
            read,
        },
        (None, Some(log)) => {
            let named = tests_in_log(log).into_iter().map(|title| FailedTest {
                title,
                path: None,
                said: None,
            });
            JobTests {
                tests: named.collect(),
                read: true,
            }
        }
    }
}

/// A step of a job's that only frames it: setting it up, finishing it, an action's own clean-up.
fn framing(name: &str) -> bool {
    name == "Set up job" || name == "Complete job" || name.starts_with("Post ")
}

/// Whether a failed job's run looks like the roll-up of the others: it failed no test of its own, started only once every
/// other failed job was done, and failed in its first step, every step after it skipped. Its workflow is read only then
/// ([`is_roll_up`]).
pub fn shaped_as_roll_up(
    check: &Check,
    others: &[&Check],
    tests: Option<&JobTests>,
    steps: Option<&[Step]>,
) -> bool {
    let (Some(Some(started)), Some(steps)) = (&check.started_at, steps) else {
        return false;
    };
    if others.is_empty() || !tests.is_some_and(|tests| tests.read && tests.tests.is_empty()) {
        return false;
    }
    let ended = |other: &&Check| matches!(&other.completed_at, Some(Some(at)) if at <= started);
    if !others.iter().all(ended) {
        return false;
    }
    let mut steps = steps.iter().filter(|step| !framing(&step.name));
    let concluded = |step: &Step, as_: &str| step.conclusion.as_deref() == Some(as_);
    steps
        .next()
        .is_some_and(|first| concluded(first, "failure"))
        && steps.all(|step| concluded(step, "skipped"))
}

/// Whether a failed job shaped as one ([`shaped_as_roll_up`]) is the roll-up of the others: its workflow file, at the
/// commit it ran on, has it need a job that failed, and that first step read its needed jobs' results. A job that failed in
/// its own first script, checking something of its own, reads none, and isn't one.
pub fn is_roll_up(check: &Check, others: &[&Check], workflow: &str) -> bool {
    let Some(jobs) = jobs_of(workflow) else {
        return false;
    };
    let name_of = |id: &str, job: &Value| {
        let name = field(job, "name").and_then(Value::text);
        name.unwrap_or(id).to_owned()
    };
    let Some((_, own)) = jobs.iter().find(|(id, job)| name_of(id, job) == check.name) else {
        return false;
    };
    let needs: Vec<&str> = match field(own, "needs") {
        Some(Value::Text(one)) => vec![one],
        Some(Value::List(several)) => several.iter().filter_map(Value::text).collect(),
        _ => Vec::new(),
    };
    let mut needed = needs.iter().map(|id| {
        let job = jobs.iter().find(|(own, _)| own == id);
        job.map_or_else(|| (*id).to_owned(), |(id, job)| name_of(id, job))
    });
    let failed = needed.any(|name| {
        let part = format!("{name} / ");
        let mut others = others.iter();
        others.any(|other| other.name == name || other.name.starts_with(&part))
    });
    let step = match field(own, "steps") {
        Some(Value::List(steps)) => steps.first(),
        _ => None,
    };
    let reads = |value: &Value| value.text().is_some_and(|text| READS_RESULTS.test(text));
    let Some(step) = step.filter(|_| failed) else {
        return false;
    };
    let env = match field(step, "env") {
        Some(Value::Map(env)) => env.iter().any(|(_, value)| reads(value)),
        Some(Value::List(env)) => env.iter().any(reads),
        _ => false,
    };
    env || ["run", "if"]
        .iter()
        .any(|name| field(step, name).is_some_and(reads))
}

fn field<'v>(of: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Map(fields) = of else {
        return None;
    };
    fields
        .iter()
        .find(|(own, _)| own == name)
        .map(|(_, value)| value)
}

/// A workflow's jobs by their ids, as its YAML has them; none where it can't be read.
fn jobs_of(text: &str) -> Option<Vec<(String, Value)>> {
    match field(&load_yaml(text)?, "jobs")? {
        Value::Map(jobs) => Some(jobs.to_vec()),
        _ => None,
    }
}
