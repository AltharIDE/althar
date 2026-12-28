//! The documents and tables an agent handed back, read from a task's worktrees as they are, or from the commit kept as its
//! folder went, held to the TypeScript's (packages/runtime/tests/sessions/readingVectors.test.ts).
#![cfg(unix)]

mod common;

use std::io;

use althar_kit::js::{length, slice_to};
use althar_record::json::Json;
use althar_rt_sessions::reading::table::{TableBytes, count_in, page_in};
use althar_rt_sessions::reading::{
    Kept, TablePage, TablePlace, document_kept, document_text, table_page, table_page_kept,
    table_rows, table_rows_kept,
};
use althar_rt_store::{ActError, ReadError};
use serde_json::{Value, json};

use common::place::{git, read_as, same};
use common::support::home::{Home, list, long_words};
use common::support::{Vector, vectors};

/// A value with each long text said by how it starts and how long it is.
fn short(value: Value) -> Value {
    match value {
        Value::String(text) if length(&text) > 200 => {
            json!(format!("{}… ({})", slice_to(&text, 20), length(&text)))
        }
        Value::Array(all) => all.into_iter().map(short).collect(),
        Value::Object(fields) => {
            let fields = fields.into_iter().map(|(name, one)| (name, short(one)));
            Value::Object(fields.collect())
        }
        other => other,
    }
}

fn told(read: Result<Value, ActError>) -> Value {
    match read {
        Ok(value) => json!({ "value": short(value) }),
        Err(ActError::Read(ReadError::NotFound { kind, id })) => json!({ "gone": [kind, id] }),
        Err(ActError::Refused(code)) => json!({ "refused": *code }),
        Err(other) => panic!("{other}"),
    }
}

fn place(place: Option<TablePlace>) -> Value {
    json!(place.map(|place| json!({ "byte": place.byte, "line": place.line })))
}

fn page(page: TablePage) -> Value {
    json!({
        "path": page.path, "bytes": page.bytes, "head": page.head, "rows": page.rows, "next": place(page.next),
    })
}

fn rows(rows: usize) -> Value {
    json!({ "rows": rows })
}

fn after(given: &Json) -> Option<TablePlace> {
    let after: Value = read_as(given.get("after")?);
    Some(TablePlace {
        byte: after["byte"].as_u64()?,
        line: usize::try_from(after["line"].as_u64()?).ok()?,
    })
}

async fn read(home: &Home, given: &Json) -> Result<Value, ActError> {
    let given = home.placed(given);
    let (does, path) = (
        given.text_of("does").unwrap(),
        given.text_of("path").unwrap(),
    );
    let app = home.folder.join("app").to_string_lossy().into_owned();
    if let Some(kept) = given.get("kept") {
        let (git, kept) = (
            git(),
            Kept {
                root: app,
                head: kept.text_of("head").unwrap_or("main").to_owned(),
                worktree: kept.text_of("worktree").unwrap().to_owned(),
            },
        );
        return match does {
            "document" => document_kept(&git, path, &kept).await.map(document),
            "page" => (table_page_kept(&git, path, &kept, after(&given)).await).map(page),
            _ => table_rows_kept(&git, path, &kept).await.map(rows),
        };
    }
    let worktrees: Vec<String> = given.get("worktrees").map_or(vec![app], read_as);
    match does {
        "document" => document_text(path, &worktrees).await.map(document),
        "page" => (table_page(path, &worktrees, after(&given)).await).map(page),
        _ => table_rows(path, &worktrees).await.map(rows),
    }
}

fn document(read: althar_rt_sessions::reading::Document) -> Value {
    json!({ "path": read.path, "body": read.body, "bytes": read.bytes, "lines": read.lines })
}

/// A table's bytes that notes each read of them, cut shorter than its size says.
struct Noted {
    size: u64,
    whole: Vec<u8>,
    reads: Vec<(u64, u64)>,
}

impl Noted {
    fn of(given: &Json) -> Self {
        let text = long_words(&given.get("text").unwrap().text());
        let Json::Text(text) = text else {
            panic!("a table is text")
        };
        let mut whole = text.into_bytes();
        let size = whole.len() as u64;
        let cut: usize = read_as(given.get("cut").unwrap());
        whole.truncate(whole.len() - cut);
        Self {
            size,
            whole,
            reads: Vec::new(),
        }
    }
}

impl TableBytes for Noted {
    fn size(&self) -> u64 {
        self.size
    }

    fn read(&mut self, at: u64, length: u64) -> io::Result<Vec<u8>> {
        self.reads.push((at, length));
        let place = |byte: u64| usize::try_from(byte).unwrap().min(self.whole.len());
        Ok(self.whole[place(at)..place(at + length)].to_vec())
    }
}

fn pieces(given: &Json) -> Value {
    let (mut paged, mut counted) = (Noted::of(given), Noted::of(given));
    let page = page_in(&mut paged, b',', None).unwrap().unwrap();
    let count = count_in(&mut counted, b',').unwrap().unwrap();
    json!({
        "rows": page.rows.len(), "next": place(page.next), "reads": paged.reads, "counted": rows(count),
        "countReads": counted.reads,
    })
}

#[tokio::test]
async fn what_an_agent_handed_back_reads_as_the_typescript_reads_it() {
    let home = Home::of(&Json::Fields(Vec::new()));
    let mut cases = vectors("reading.json").into_iter();
    let repositories = cases.next().unwrap();
    assert!(list(repositories.input.get("app")).len() > 1);
    let made = Json::Fields(vec![("repositories".to_owned(), repositories.input)]);
    common::repositories::make_all(&home, &made);
    for Vector {
        name,
        input,
        output,
    } in cases
    {
        let mine = match input.text_of("does").unwrap() {
            "pieces" => pieces(&input),
            _ => told(read(&home, &input).await),
        };
        let mine = home.said(&Json::parse(&mine.to_string()).unwrap());
        same(&name, &mine, &output);
    }
}
