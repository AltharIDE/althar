//! What these tests share: a vector's store and folders, made as the TypeScript's are (packages/runtime/tests/support/
//! agentVectors.ts), and what a case gives said with its ids and its folder by name.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use althar_agents::registry::{Adapters, Registry};
use althar_agents::system::{Computer, System, Variables};
use althar_domain::{MovePolicy, SeededRandom};
use althar_kit::background::{AfterOpen, Background, Scope};
use althar_kit::clock::SteppedClock;
use althar_kit::machine::spawner::Lanes;
use althar_record::{Ledger, Making, Store};
use althar_rt_place::agents::{Agents, Base, Roots};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use rusqlite::Connection;
use serde_json::{Value, json};

#[path = "../../../store/tests/support/migrated.rs"]
mod migrated;

/// When every case starts.
pub const STARTS: i64 = 1_793_610_000_000;

pub const DEVICE: &str = "dev_00000000000000000000000000000001";
/// The launch.
pub const LAUNCH: &str = "rt_00000000000000000000000000000001";
pub const PERSON: &str = "act_00000000000000000000000000000001";

/// The cases of a file of vectors: each its name, what it is given and what comes of it.
pub fn vectors(text: &str) -> Vec<(String, Value, Value)> {
    let cases: Vec<Value> = serde_json::from_str(text).unwrap();
    let case = |mut case: Value| {
        let name = case["name"].as_str().unwrap().to_owned();
        (name, case["input"].take(), case["output"].take())
    };
    cases.into_iter().map(case).collect()
}

/// A case's store and folders, and the agents over them.
pub struct Ground {
    pub folder: tempfile::TempDir,
    /// Where its store is.
    kept: tempfile::TempDir,
    pub clock: SteppedClock,
    pub base: Base,
}

impl Ground {
    /// As a vector's `ground` says it.
    pub async fn of(said: &Value) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let at = std::fs::canonicalize(folder.path()).unwrap();
        for path in ["home", "bin"] {
            std::fs::create_dir(at.join(path)).unwrap();
        }
        for (path, holds) in said["files"].as_object().into_iter().flatten() {
            let holds = holds.as_str();
            let holds = holds.map(|holds| holds.replace("$FOLDER", at.to_str().unwrap()));
            place(&at, path, holds.as_deref());
        }
        let at = at.to_str().unwrap().to_owned();
        let kept = tempfile::tempdir().unwrap();
        let store = migrated::open(&kept.path().join("althar.db"));
        let clock = SteppedClock::at(STARTS);
        let reads_clock = clock.shared();
        let making = Making::random_by(
            Arc::new(move || reads_clock.now_millis()),
            MovePolicy::refusing(),
            SeededRandom::new(1),
        );
        let ledger = Ledger::new(store.clone(), making, || {});
        seed(&store, &at, said);
        let mut env: Variables = [
            ("HOME", format!("{at}/home")),
            ("PATH", format!("{at}/bin:/usr/bin:/bin")),
        ]
        .into_iter()
        .collect();
        for (name, value) in said["env"].as_object().into_iter().flatten() {
            let value = value.as_str().unwrap().replace("$FOLDER", &at);
            env.set(name.as_str(), value);
        }
        let computer = Computer {
            system: System::Linux,
            home: format!("{at}/home"),
            env,
            ..Computer::here()
        };
        // Empty, unless a test puts the agents' own programs there.
        let packages = kept.path().join("packages");
        let registry = Registry::new(computer.clone(), Adapters::new("node", packages)).unwrap();
        let accounts = (said["noRoot"] != true).then(|| format!("{at}/accounts"));
        let base = Base {
            ledger,
            reads: Reads::new(store),
            instance: Arc::new(instance()),
            agents: Agents::new(registry.agents().iter().cloned()),
            computer: Arc::new(computer),
            language: None,
            launch: Arc::from(LAUNCH),
            roots: Arc::new(Roots {
                accounts,
                probe: Some(format!("{at}/probe")),
            }),
            spawner: Arc::new(Lanes::new()),
            background: Background::new(clock.shared()),
            scope: Arc::new(Scope::new()),
            after_open: AfterOpen::immediate(),
            failures: Default::default(),
        };
        Self {
            folder,
            kept,
            clock,
            base,
        }
    }

    /// Its folder.
    pub fn at(&self) -> String {
        let at = std::fs::canonicalize(self.folder.path()).unwrap();
        at.to_str().unwrap().to_owned()
    }

    /// Its store's file.
    pub fn store(&self) -> std::path::PathBuf {
        self.kept.path().join("althar.db")
    }

    /// Puts Claude Code's and Codex's own programs where Althar brings them, so each is here to be started.
    pub fn with_programs(&self) {
        let arch = &self.base.computer.arch;
        let target = match arch.as_str() {
            "arm64" => "aarch64-unknown-linux-musl",
            _ => "x86_64-unknown-linux-musl",
        };
        let packages = [
            ("@agentclientprotocol/claude-agent-acp".to_owned(), None),
            ("@anthropic-ai/claude-agent-sdk".to_owned(), None),
            (
                format!("@anthropic-ai/claude-agent-sdk-linux-{arch}"),
                Some("claude".to_owned()),
            ),
            ("@agentclientprotocol/codex-acp".to_owned(), None),
            ("@openai/codex".to_owned(), None),
            (
                format!("@openai/codex-linux-{arch}"),
                Some(format!("vendor/{target}/bin/codex")),
            ),
        ];
        for (name, program) in packages {
            let folder = self.kept.path().join("packages/node_modules").join(name);
            place(&folder, "package.json", Some("{}"));
            if let Some(program) = program {
                place(&folder, &program, Some("#!/bin/sh\n"));
                runs(&folder.join(program));
            }
        }
    }

    /// As a runtime started again has it: what ran in the background before is over.
    pub async fn again(&mut self) {
        self.base.scope.close().await;
        self.base.scope = Arc::new(Scope::new());
        self.base.background = Background::new(self.clock.shared());
    }

    /// A query's rows, each a list of its columns.
    pub async fn rows(&self, sql: &'static str) -> Value {
        let read = self.base.reads.run(Lane::Interactive, move |connection| {
            let mut statement = connection.prepare(sql)?;
            let columns = statement.column_count();
            let rows = statement.query_map([], |row| {
                (0..columns)
                    .map(|at| row.get::<_, rusqlite::types::Value>(at))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })?;
            let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        });
        let value = |value| match value {
            rusqlite::types::Value::Null => Value::Null,
            rusqlite::types::Value::Integer(whole) => json!(whole),
            rusqlite::types::Value::Real(real) => json!(real),
            rusqlite::types::Value::Text(text) => json!(text),
            rusqlite::types::Value::Blob(_) => json!("bytes"),
        };
        let rows = read.await.unwrap().into_iter();
        rows.map(|row| row.into_iter().map(value).collect::<Value>())
            .collect()
    }
}

/// Puts a folder, a link or a file in a case's folder.
fn place(at: &Path, path: &str, holds: Option<&str>) {
    let there = at.join(path);
    let Some(holds) = holds else {
        return std::fs::create_dir_all(there).unwrap();
    };
    std::fs::create_dir_all(there.parent().unwrap()).unwrap();
    if let Some(to) = holds.strip_prefix("-> ") {
        return std::os::unix::fs::symlink(at.join(to), there).unwrap();
    }
    std::fs::write(&there, holds).unwrap();
    if path.starts_with("bin/") {
        runs(&there);
    }
}

/// Lets a file be run.
fn runs(file: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Puts a case's rows in its store, past the ledger and what a table refers to: a seed is what is there already.
fn seed(store: &Store, folder: &str, said: &Value) {
    let beside = Connection::open(store.filename()).unwrap();
    beside.pragma_update(None, "foreign_keys", false).unwrap();
    beside
        .execute_batch(&format!(
            "INSERT INTO devices (id, name, created_at) VALUES ('{DEVICE}', 'Mac', '2026-11-01T09:00:00.000Z');
             INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{PERSON}', 'person', 'You', '2026-11-01T09:00:00.000Z');"
        ))
        .unwrap();
    for sql in said["seed"].as_array().into_iter().flatten() {
        let sql = sql.as_str().unwrap().replace("$FOLDER", folder);
        beside.execute_batch(&sql).unwrap();
    }
}

fn instance() -> Instance {
    Instance {
        workspace_id: "ws_00000000000000000000000000000001".to_owned(),
        device_id: DEVICE.to_owned(),
        person_id: PERSON.to_owned(),
        system_id: "act_00000000000000000000000000000002".to_owned(),
        coordinator_id: PERSON.to_owned(),
    }
}

/// Why something was refused, as the contract's code says it.
pub fn refusal(error: &ActError) -> Value {
    match error {
        ActError::Refused(code) | ActError::Called { code, .. } | ActError::Said { code, .. } => {
            serde_json::to_value(code).unwrap()
        }
        ActError::Read(ReadError::NotFound { kind, .. }) => {
            json!({ "_tag": "NotFound", "what": kind })
        }
        other => json!(other.to_string()),
    }
}

/// What a case gives, each id made meanwhile said by its kind and the order it is first said in, and the case's folder by
/// name.
pub fn said(value: &Value, folder: &str) -> Value {
    let mut value = value.clone();
    value.sort_all_objects();
    let words = value.to_string().replace(folder, "$FOLDER");
    let mut made: HashMap<String, String> = HashMap::new();
    let mut counts: HashMap<String, u32> = HashMap::new();
    let mut out = String::new();
    let mut rest = words.as_str();
    while let Some(at) = rest.find('_') {
        let hex = rest.get(at + 1..at + 33).unwrap_or_default();
        let after = rest.as_bytes().get(at + 33);
        let is_hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
        let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
        let before = rest.as_bytes().get(..at).unwrap_or_default();
        let letters = before
            .iter()
            .rev()
            .take_while(|byte| byte.is_ascii_lowercase());
        let start = at - letters.count();
        let bounded = start == 0 || !word(before[start - 1]);
        let id = hex.len() == 32
            && hex.bytes().all(is_hex)
            && !hex.starts_with("0000000000000000")
            && after.is_none_or(|byte| !word(*byte))
            && start < at
            && bounded;
        if !id {
            out.push_str(&rest[..=at]);
            rest = &rest[at + 1..];
            continue;
        }
        let (kind, whole) = (&rest[start..at], &rest[start..at + 33]);
        out.push_str(&rest[..start]);
        let name = made.entry(whole.to_owned()).or_insert_with(|| {
            let count = counts.entry(kind.to_owned()).or_default();
            *count += 1;
            format!("{kind}#{count}")
        });
        out.push_str(name);
        rest = &rest[at + 33..];
    }
    out.push_str(rest);
    serde_json::from_str(&out).unwrap()
}

/// Every number as JavaScript has them: one kind, so 40 and 40.0 are the same.
pub fn numbers(value: Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64()),
        Value::Array(all) => all.into_iter().map(numbers).collect(),
        Value::Object(fields) => {
            let fields = fields.into_iter();
            Value::Object(fields.map(|(name, value)| (name, numbers(value))).collect())
        }
        other => other,
    }
}

/// That a case came out as the vector says, and where it didn't.
#[track_caller]
pub fn same(name: &str, mine: &Value, theirs: &Value) {
    let mut apart = Vec::new();
    differ("", mine, theirs, &mut apart);
    assert!(apart.is_empty(), "{name}:\n{}", apart.join("\n"));
}

fn differ(at: &str, mine: &Value, theirs: &Value, apart: &mut Vec<String>) {
    match (mine, theirs) {
        (Value::Object(mine), Value::Object(theirs)) => {
            let more = theirs.keys().filter(|name| !mine.contains_key(*name));
            for name in mine.keys().chain(more) {
                let (mine, theirs) = (mine.get(name), theirs.get(name));
                match (mine, theirs) {
                    (Some(mine), Some(theirs)) => {
                        differ(&format!("{at}.{name}"), mine, theirs, apart);
                    }
                    _ => apart.push(format!("{at}.{name}: mine {mine:?}, theirs {theirs:?}")),
                }
            }
        }
        (Value::Array(mine), Value::Array(theirs)) if mine.len() == theirs.len() => {
            for (n, (mine, theirs)) in mine.iter().zip(theirs).enumerate() {
                differ(&format!("{at}[{n}]"), mine, theirs, apart);
            }
        }
        _ if mine == theirs => {}
        _ => apart.push(format!("{at}: mine {mine}, theirs {theirs}")),
    }
}
