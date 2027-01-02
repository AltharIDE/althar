//! A store in a folder of its own, made as a vector says and read back as it asks
//! (packages/runtime/tests/support/storeVectors.ts): the same rows, the same files, and a clock only the case moves.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use althar_domain::{MovePolicy, SeededRandom};
use althar_kit::background::{Background, Scope};
use althar_kit::clock::{Clock, SteppedClock};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::rusqlite::types::ValueRef;
use althar_record::{Ledger, Making};
use althar_rt_store::artifacts::Artifacts;
use althar_rt_store::missing_mcp::{LeftOut, LeftWhy};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use regex::Regex;
use tempfile::TempDir;

#[path = "migrated.rs"]
mod migrated;

/// 2026-11-02T09:00:00.000Z, when every case starts.
pub const STARTS: i64 = 1_793_610_000_000;
pub const PROJECT: &str = "proj_00000000000000000000000000000001";
pub const PERSON: &str = "act_00000000000000000000000000000001";
pub const THREAD: &str = "thr_00000000000000000000000000000002";
pub const SESSION: &str = "sess_00000000000000000000000000000001";

pub struct Home {
    pub ledger: Ledger,
    pub artifacts: Artifacts,
    pub background: Background,
    pub clock: SteppedClock,
    pub scope: Arc<Scope>,
    /// Another connection to the store, for what a case does and reads beside what it holds.
    pub beside: Connection,
    pub folder: PathBuf,
    root: TempDir,
}

impl Home {
    /// The store `input` says: its `seed` run, and its `files` in its folder.
    pub fn of(input: &Json) -> Self {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("work");
        std::fs::create_dir(&folder).unwrap();
        for (path, bytes) in input.get("files").and_then(Json::fields).unwrap_or(&[]) {
            let Json::Text(bytes) = bytes else {
                panic!("{path} has no bytes")
            };
            let file = folder.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, STANDARD.decode(bytes).unwrap()).unwrap();
        }
        let home = Self::over(root, folder, STARTS, 7);
        // A seed gives only the rows its case is about, not every row they stand on.
        home.beside
            .pragma_update(None, "foreign_keys", false)
            .unwrap();
        for statement in list(input.get("seed")) {
            home.beside.execute_batch(text(statement)).unwrap();
        }
        home
    }

    /// The store as it stands now, as a computer that lost its power leaves it, over the same folder, which this one keeps:
    /// nothing this one still writes reaches it.
    pub fn as_it_stands(&self) -> Self {
        let root = tempfile::tempdir().unwrap();
        let kept = root.path().join("profile.sqlite");
        self.beside
            .execute("VACUUM INTO ?1", [kept.to_string_lossy()])
            .unwrap();
        Self::over(root, self.folder.clone(), self.clock.now_millis(), 11)
    }

    fn over(root: TempDir, folder: PathBuf, now: i64, seed: u64) -> Self {
        let filename = root.path().join("profile.sqlite");
        let store = migrated::open(&filename);
        let beside = Connection::open(&filename).unwrap();
        let clock = SteppedClock::at(now);
        let reads = clock.shared();
        let making = Making::random_by(
            Arc::new(move || reads.now_millis()),
            MovePolicy::refusing(),
            SeededRandom::new(seed),
        );
        Self {
            ledger: Ledger::new(store, making, || {}),
            artifacts: Artifacts::new(root.path().join("artifacts")),
            background: Background::new(clock.shared()),
            clock,
            scope: Arc::new(Scope::new()),
            beside,
            folder,
            root,
        }
    }

    pub fn root(&self) -> &std::path::Path {
        self.root.path()
    }

    /// What a vector says, with this case's folder, and its long words said out.
    pub fn placed(&self, value: &Json) -> Json {
        let folder = in_json(&self.folder.to_string_lossy());
        long_words(&value.text().replace("$FOLDER", &folder))
    }

    /// What `reads` of the vector give, each by its name.
    pub fn rows(&self, reads: &Json) -> Vec<(String, Json)> {
        let read = |(name, query): &(String, Json)| (name.clone(), self.read(text(query)));
        reads.fields().unwrap().iter().map(read).collect()
    }

    /// A query's rows, each a list of its columns.
    pub fn read(&self, query: &str) -> Json {
        let mut statement = self.beside.prepare(query).unwrap();
        let columns = statement.column_count();
        let mut found = statement.query([]).unwrap();
        let mut rows = Vec::new();
        while let Some(row) = found.next().unwrap() {
            let value = |at| match row.get_ref(at).unwrap() {
                ValueRef::Null => Json::Null,
                ValueRef::Integer(number) => Json::from(number),
                ValueRef::Real(number) => Json::from(number),
                ValueRef::Text(text) => Json::from(std::str::from_utf8(text).unwrap()),
                ValueRef::Blob(_) => panic!("no blob is read"),
            };
            rows.push(Json::List((0..columns).map(value).collect()));
        }
        Json::List(rows)
    }

    /// What was made here as the vector says it: each id by its kind and the order it is first said in, and the case's
    /// folder by name.
    pub fn said(&self, value: &Json) -> Json {
        let folder = in_json(&self.folder.to_string_lossy());
        let text = value.text().replace(&folder, "$FOLDER");
        let ids = Regex::new(r"\b([a-z]+)_([0-9a-f]{32})\b").unwrap();
        let mut made: HashMap<String, String> = HashMap::new();
        let mut counts: HashMap<String, usize> = HashMap::new();
        let said = ids.replace_all(&text, |found: &regex::Captures<'_>| {
            if found[2].starts_with(&"0".repeat(16)) {
                return found[0].to_owned();
            }
            let named = made.entry(found[0].to_owned()).or_insert_with(|| {
                let count = counts.entry(found[1].to_owned()).or_default();
                *count += 1;
                format!("{}#{count}", &found[1])
            });
            named.clone()
        });
        Json::parse(&said).unwrap()
    }
}

/// JSON whose `‹words×n›` are the words n times, as a vector says long words.
pub fn long_words(json: &str) -> Json {
    let long = Regex::new(r"‹([^×›]*)×(\d+)›").unwrap();
    let said = long.replace_all(json, |found: &regex::Captures<'_>| {
        found[1].repeat(found[2].parse().unwrap())
    });
    Json::parse(&said).unwrap()
}

/// Text as JSON has it between its quotes.
fn in_json(text: &str) -> String {
    let quoted = Json::from(text).text();
    quoted[1..quoted.len() - 1].to_owned()
}

pub fn list(value: Option<&Json>) -> &[Json] {
    match value {
        Some(Json::List(all)) => all,
        _ => &[],
    }
}

pub fn text(value: &Json) -> &str {
    match value {
        Json::Text(text) => text,
        other => panic!("{} isn't text", other.text()),
    }
}

/// Servers left out of a start, as a vector says them.
pub fn left_out(left: &Json) -> Vec<LeftOut> {
    let one = |one: &Json| {
        let program = || one.text_of("program").unwrap().to_owned();
        LeftOut {
            name: one.text_of("name").unwrap().to_owned(),
            why: match one.text_of("why").unwrap() {
                "update" => LeftWhy::Update,
                "missing" => LeftWhy::Missing(program()),
                "checking" => LeftWhy::Checking(program()),
                _ => LeftWhy::Unreachable,
            },
        }
    };
    list(Some(left)).iter().map(one).collect()
}
