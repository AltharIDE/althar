//! Asks the rules what the vectors ask the TypeScript: each function by its name there, its input as JSON, on a disk that
//! holds what the TypeScript found on its own.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use althar_rules::always::{
    AlwaysDecision, AlwaysScope, always_of, always_rule_of, holds, tally_kind_of,
};
use althar_rules::commands::tears_down;
use althar_rules::context::{RuleContext, Verdict, say_allow_rule, say_rules};
use althar_rules::decide::{decide, decide_inside, runs_inside};
use althar_rules::effort::Effort;
use althar_rules::git_runs::git_runs_of;
use althar_rules::hosts::{command_start_of, host_of, refuses_hosts_under, runs_outside};
use althar_rules::irreversible::{irreversible_of, lasting, lasting_kept};
use althar_rules::mcp::mcp_act_of;
use althar_rules::reach;
use althar_rules::reader::{Trust, decide_reader, reader_words_reason};
use althar_rules::request::PermissionRequest;
use althar_rules::shell::{self, Words};
use althar_rules::system::{Disk, Machine, Platform};
use althar_rules::tool_places::{TOOL_PLACES, caches_of};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;
use serde_json::{Value, json};

/// What was where on the TypeScript's disk, by how it was asked.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct World {
    /// The home folder then, where a test gave the computer another.
    home: Option<String>,
    real: BTreeMap<String, Option<String>>,
    task: BTreeMap<String, Option<String>>,
    exists: BTreeMap<String, bool>,
    is_folder: BTreeMap<String, bool>,
    names: BTreeMap<String, Vec<String>>,
    folders: BTreeMap<String, Vec<String>>,
    read: BTreeMap<String, Option<String>>,
    stashes: BTreeMap<String, Vec<String>>,
}

/// A disk that holds a world, and keeps what it was asked that the TypeScript never asked its own.
#[derive(Debug, Default)]
pub struct KeptDisk {
    world: World,
    /// Whether the test gave where the task's own places lead (`RuleContext`'s `realPath`).
    task: bool,
    unasked: Mutex<BTreeSet<String>>,
}

impl KeptDisk {
    fn look<T: Clone + Default>(&self, how: &str, found: Option<&T>, path: &str) -> T {
        found.cloned().unwrap_or_else(|| {
            let mut unasked = self
                .unasked
                .lock()
                .expect("no test panics while it holds this");
            unasked.insert(format!("{how} {path}"));
            T::default()
        })
    }
}

impl Disk for KeptDisk {
    /// Its paths are as the TypeScript wrote them, on Linux, whatever this runs on.
    fn is_windows(&self) -> bool {
        false
    }
    fn real_path(&self, path: &str) -> Option<String> {
        self.look("real", self.world.real.get(path), path)
    }
    fn task_path(&self, path: &str) -> Option<String> {
        if self.task {
            self.look("task", self.world.task.get(path), path)
        } else {
            self.real_path(path)
        }
    }
    fn exists(&self, path: &str) -> bool {
        self.look("exists", self.world.exists.get(path), path)
    }
    fn is_folder(&self, path: &str) -> bool {
        self.look("isFolder", self.world.is_folder.get(path), path)
    }
    fn names(&self, path: &str) -> Vec<String> {
        self.look("names", self.world.names.get(path), path)
    }
    fn folders(&self, path: &str) -> Vec<String> {
        self.look("folders", self.world.folders.get(path), path)
    }
    fn read(&self, path: &str) -> Option<String> {
        self.look("read", self.world.read.get(path), path)
    }
}

/// The same, where the test gave a repository's stash entries itself (`RuleContext`'s `stashes`).
#[derive(Debug)]
struct GivenStashes(Arc<KeptDisk>);

impl Disk for GivenStashes {
    /// Its paths are as the TypeScript wrote them, on Linux, whatever this runs on.
    fn is_windows(&self) -> bool {
        false
    }
    fn real_path(&self, path: &str) -> Option<String> {
        self.0.real_path(path)
    }
    fn task_path(&self, path: &str) -> Option<String> {
        self.0.task_path(path)
    }
    fn exists(&self, path: &str) -> bool {
        self.0.exists(path)
    }
    fn is_folder(&self, path: &str) -> bool {
        self.0.is_folder(path)
    }
    fn names(&self, path: &str) -> Vec<String> {
        self.0.names(path)
    }
    fn folders(&self, path: &str) -> Vec<String> {
        self.0.folders(path)
    }
    fn read(&self, path: &str) -> Option<String> {
        self.0.read(path)
    }
    fn stashes(&self, folder: &str) -> Vec<String> {
        let found = self.0.world.stashes.get(folder);
        self.0.look("stashes", found, folder)
    }
}

/// The computer the TypeScript answered on.
#[derive(Clone, Debug, Deserialize)]
pub struct Computer {
    platform: Platform,
    home: String,
    cwd: String,
    temp: String,
}

/// What a file's calls are asked on: the computer, its disk now, and the contexts they name by number.
pub struct Asking {
    pub computer: Computer,
    pub world: World,
    pub contexts: Vec<Value>,
}

fn read_text<T: DeserializeOwned>(text: &str) -> T {
    serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("the vectors' {text} doesn't read: {error}"))
}

fn read<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone())
        .unwrap_or_else(|error| panic!("the vectors' {value} doesn't read: {error}"))
}

/// One vector. Its input stays as written, since the first path a request names is the one a reason says.
#[derive(Debug, Deserialize)]
pub struct Case {
    pub name: String,
    pub input: Box<RawValue>,
    pub output: Value,
}

fn text(value: &Value) -> &str {
    value.as_str().expect("the vectors give text")
}

impl Asking {
    /// A context as an input names it: by its number, or whole.
    fn context(&self, input: &Value) -> Value {
        input
            .get("context")
            .and_then(Value::as_u64)
            .and_then(|at| self.contexts.get(usize::try_from(at).ok()?))
            .unwrap_or(input)
            .clone()
    }

    /// The computer with its disk, as a context has it, and the disk itself, to say what it was asked.
    fn machine(&self, context: &Value) -> (Machine, Arc<KeptDisk>) {
        let given = |name: &str| context.get(name) == Some(&Value::Bool(true));
        let kept = Arc::new(KeptDisk {
            world: self.world.clone(),
            task: given("realPath"),
            unasked: Mutex::default(),
        });
        let disk: Arc<dyn Disk> = if given("stashes") {
            Arc::new(GivenStashes(kept.clone()))
        } else {
            kept.clone()
        };
        let Computer {
            platform,
            home,
            cwd,
            temp,
        } = self.computer.clone();
        let machine = Machine {
            platform,
            home: self.world.home.clone().unwrap_or(home),
            cwd,
            drives: Vec::new(),
            temp,
            disk,
        };
        (machine, kept)
    }

    /// What the Rust answers a call, as the TypeScript's JSON has it, and what it looked up that the TypeScript didn't.
    pub fn answer(&self, name: &str, input: &RawValue) -> (Value, Vec<String>) {
        let written: Vec<&RawValue> =
            serde_json::from_str(input.get()).expect("a call's input is a list");
        let input: Vec<Value> = written.iter().map(|each| read_text(each.get())).collect();
        let at = |index: usize| input.get(index).unwrap_or(&Value::Null);
        let context = self.context(at(1));
        let (machine, disk) = self.machine(&context);
        let context = || read::<RuleContext>(&context);
        let request = || read_text::<PermissionRequest>(written[0].get());
        let words = || read::<Words>(at(0));
        let effort = Effort::default();
        // A repository's folder, its root and the system, each as the TypeScript takes it where it isn't given.
        let folder = || text(at(0));
        let root = || at(1).as_str().unwrap_or_else(folder);
        let platform = |given: &Value| read::<Option<Platform>>(given).unwrap_or(machine.platform);
        let answer = match name {
            "decide" => json!(decide(&request(), &context(), &machine)),
            "decideInside" => {
                let given = at(1).is_object().then(context);
                json!(decide_inside(&request(), given.as_ref(), &machine))
            }
            "decideReader" => {
                let options = if at(1).is_null() {
                    json!({})
                } else {
                    at(1).clone()
                };
                json!(decide_reader(&request(), &read(&options), &machine))
            }
            "readerWordsReason" => {
                let trust = match at(1) {
                    Value::Bool(true) => Trust::Trusted,
                    Value::String(_) => Trust::Contained,
                    _ => Trust::None,
                };
                json!(reader_words_reason(&words(), trust))
            }
            "alwaysOf" => json!(always_of(&request(), &context(), &machine)),
            "alwaysRuleOf" => {
                let always = always_of(&request(), &context(), &machine);
                let rules = [AlwaysDecision::Allow, AlwaysDecision::Never].map(|decision| {
                    AlwaysScope::ALL.map(|scope| always_rule_of(&always, decision, scope))
                });
                json!(rules)
            }
            "holds" => json!(holds(&request(), &context(), &read(at(2)), &machine)),
            "tallyKindOf" => json!(tally_kind_of(&request(), &context(), &machine)),
            "lasting" => json!(lasting(&request(), &context(), &machine)),
            "lastingKept" => json!(lasting_kept(&request(), &context(), &machine)),
            "irreversibleOf" => json!(irreversible_of(&request(), &context(), &machine)),
            "gitRunsOf" => json!(git_runs_of(text(at(0)), &context(), &machine)),
            "runsInside" => json!(runs_inside(&request(), &read(at(1)))),
            "commandOf" => json!(request().command()),
            "pathsOf" => json!(request().every_path()),
            "matchesPattern" => {
                json!(althar_rules::matches_pattern(
                    text(at(0)),
                    &read::<Words>(at(1))
                ))
            }
            "refusesHostsUnder" => json!(refuses_hosts_under(text(at(0)))),
            "hostOf" => json!(host_of(text(at(0)))),
            "runsOutside" => json!(runs_outside(text(at(0)))),
            "commandStartOf" => json!(command_start_of(text(at(0)))),
            "tearsDown" => json!(tears_down(text(at(0)))),
            "sayRules" => json!(say_rules(&read(at(0)))),
            "sayAllowRule" => json!(say_allow_rule(&read(at(0)))),
            "mcpActOf" => json!(mcp_act_of(&read(at(0)), read::<Option<_>>(at(1)).as_ref())),
            "reachedIn" => {
                json!(reach::commands_in(
                    folder(),
                    root(),
                    platform(at(2)),
                    &machine
                ))
            }
            "hostsIn" => json!(reach::hosts_in(folder(), root(), &machine)),
            "writesIn" => json!(reach::writes_in(
                folder(),
                root(),
                platform(at(2)),
                &machine
            )),
            "hostsOfRemote" => json!(reach::hosts_of_remote(text(at(0)))),
            "hostsOfTracker" => {
                json!(reach::hosts_of_tracker(
                    read(at(0)),
                    text(at(1)),
                    text(at(2))
                ))
            }
            "runCommandsOf" => json!(reach::run_commands_of(text(at(0)))),
            "setupCommandsOf" => json!(reach::setup_commands_of(text(at(0)))),
            "withEdits" => {
                let edits = |name: &str| at(1).get(name).map_or_else(Vec::new, read::<Words>);
                json!(reach::with_edits(
                    &words(),
                    &edits("added"),
                    &edits("removed")
                ))
            }
            "cachesOf" => {
                let tool = TOOL_PLACES
                    .iter()
                    .find(|tool| Some(tool.name) == at(0).get("name").and_then(Value::as_str));
                json!(caches_of(
                    tool.expect("a tool of the list"),
                    platform(at(1))
                ))
            }
            "cdTarget" => json!(althar_rules::cd_target(&words())),
            "secretCommandReason" => {
                let cwd = at(1).as_str();
                json!(althar_rules::secret_command_reason(
                    text(at(0)),
                    cwd,
                    None,
                    None,
                    &machine
                ))
            }
            "commandsIn" => json!(shell::commands_in(&words(), &effort)),
            "copied" => json!(shell::copied(&words())),
            "onlyRedirects" => json!(shell::only_redirects(&words())),
            "parseCommandLine" => json!(shell::parse(text(at(0)), &effort)),
            "programOf" => json!(shell::program_of(text(at(0)))),
            "readings" => json!(shell::readings(&words())),
            "readsWeb" => json!(shell::reads_web(text(at(0)))),
            "shortCommand" => json!(shell::short_command(text(at(0)))),
            "splitCommandLine" => json!(shell::split(text(at(0)), &effort)),
            "takesScript" => json!(shell::takes_script(&words())),
            "unwrap" => json!(shell::unwrap(&words())),
            "withoutQuotedHeredocs" => {
                let reads = at(1)
                    .is_boolean()
                    .then_some(shell::takes_script as fn(&[String]) -> bool);
                json!(shell::without_quoted_heredocs(text(at(0)), reads, &effort))
            }
            "writes" => json!(shell::writes(&words())),
            "xargsRuns" => json!(shell::xargs_runs(&words())),
            name => panic!("no vector asks {name}"),
        };
        let unasked = disk
            .unasked
            .lock()
            .expect("no test panics while it holds this");
        (answer, unasked.iter().cloned().collect())
    }
}

/// Whether a verdict lets a request through.
#[allow(
    dead_code,
    reason = "each test file takes what it needs of this module"
)]
pub fn allows(verdict: &Verdict) -> bool {
    matches!(verdict, Verdict::Allow { .. })
}
