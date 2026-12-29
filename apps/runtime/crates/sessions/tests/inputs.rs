//! The files and images the person sends with a message, checked, copied and linked for the turn that delivers them, held to
//! the TypeScript's (packages/runtime/tests/sessions/input/inputVectors.test.ts).
#![cfg(unix)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_record::json::Json;
use althar_rt_sessions::input::files::{InputFile, SentFile, SentFiles, kept_id};
use althar_rt_sessions::input::images::{ImageSource, SentImage, keep_images};
use althar_rt_store::{ActError, ReadError, Reads};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use common::place::{read_as, same};
use common::repositories::make_all;
use common::support::home::{Home, PROJECT, THREAD, list, text};
use common::support::{Vector, vectors};
use common::{home, instance};

const TASK: &str = "task_00000000000000000000000000000001";

fn told(done: Result<Value, ActError>) -> Value {
    match done {
        Ok(value) => json!({ "value": value }),
        Err(ActError::Read(ReadError::NotFound { kind, id })) => json!({ "gone": [kind, id] }),
        Err(ActError::Refused(code)) => json!({ "refused": *code }),
        Err(other) => panic!("{other}"),
    }
}

/// What keeps the files sent in a case: a grant is the path it was given for.
fn sent_files(home: &Home) -> SentFiles {
    let trees = home.folder.join("trees");
    SentFiles {
        reads: Reads::new(home.ledger.store().clone()),
        device_id: instance().device_id,
        coordinator_folder: Arc::new(move |slug| trees.join(slug).join(".coordinator")),
        granted: Arc::new(|grant| grant.starts_with('/').then(|| grant.to_owned())),
    }
}

fn said(file: &InputFile) -> Value {
    json!({
        "name": file.name,
        "kind": if file.folder { "folder" } else { "file" },
        "mediaType": file.media_type,
        "bytes": file.bytes,
        "entries": file.entries,
        "path": file.path,
    })
}

async fn sends(home: &Home, given: &Json) -> Result<Value, ActError> {
    let file = |file: &Json| match (file.text_of("dropped"), file.text_of("kept")) {
        (Some(path), _) => SentFile::Grant(path.to_owned()),
        (None, Some(id)) => SentFile::Kept(id.to_owned()),
        (None, None) => SentFile::Grant(file.text_of("grant").unwrap().to_owned()),
    };
    let sent: Vec<SentFile> = list(given.get("files")).iter().map(file).collect();
    let (files, thread) = (sent_files(home), given.text_of("thread").unwrap());
    let kept = match given.get("meanwhile") {
        None => files.keep(thread, sent).await?,
        Some(meanwhile) => {
            let checked = files.check(thread, sent).await?;
            let changed = Json::Fields(vec![("repositories".to_owned(), meanwhile.clone())]);
            make_all(home, &changed);
            files.copy(thread, checked).await?
        }
    };
    Ok(kept.iter().map(said).collect())
}

async fn done(home: &Home, given: &Json) -> Result<Value, ActError> {
    if given.get("files").is_some() {
        return sends(home, given).await;
    }
    let files = sent_files(home);
    if let Some(turn) = given.get("turn") {
        let turn: Vec<String> = read_as(turn);
        let turn = files.for_turn(&turn).await?;
        return Ok(json!({ "files": turn.files, "gone": turn.gone }));
    }
    // Its files are copied once: a second turn links the same.
    let mut all = Vec::new();
    for _ in 0..2 {
        let (files, gone) = files.of_request(THREAD, TASK).await?;
        all.push(json!({ "files": files, "gone": gone }));
    }
    Ok(Value::Array(all))
}

/// Every file below a folder, links left out.
fn below(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            below(&path, found);
        } else {
            found.push(path);
        }
    }
}

/// Every file kept for messages in the case's folder, by its path in it, with its words where they are few.
fn kept_in(home: &Home) -> Value {
    let mut found = Vec::new();
    below(&home.folder, &mut found);
    found.sort();
    let said = |path: PathBuf| {
        let name = path.strip_prefix(&home.folder).unwrap().to_owned();
        let size = path.metadata().unwrap().len();
        let words = if size > 100 {
            json!(size)
        } else {
            json!(std::fs::read_to_string(path).unwrap())
        };
        json!([name, words])
    };
    let kept = found
        .into_iter()
        .filter(|path| path.components().any(|part| part.as_os_str() == ".althar"));
    kept.map(said).collect()
}

/// The folder a message's copies are in is named at random: said by one name.
fn named(value: &Value) -> Json {
    let made = regex::Regex::new(r"attachments/[0-9a-f]{12}\b").unwrap();
    Json::parse(&made.replace_all(&value.to_string(), "attachments/made")).unwrap()
}

async fn images(home: &Home, given: &Json) -> Value {
    if given.get("blocked").is_some() {
        std::fs::write(home.root().join("artifacts"), "").unwrap();
    }
    if let Some(before) = given.get("before") {
        let before = STANDARD.decode(text(before)).unwrap();
        home.artifacts.put(before).await.unwrap();
    }
    let image = |image: &Json| SentImage {
        source: match image.text_of("data") {
            Some(data) => ImageSource::Data(data.to_owned()),
            None => ImageSource::Digest(image.text_of("digest").unwrap().to_owned()),
        },
        name: image.text_of("name").map(str::to_owned),
    };
    let sent = list(given.get("images")).iter().map(image).collect();
    let reads = Reads::new(home.ledger.store().clone());
    let kept = keep_images(&reads, &home.artifacts, PROJECT, sent).await;
    told(kept.map(|kept| {
        let said = |image: &althar_rt_sessions::input::images::InputImage| {
            let (width, height) = image.pixels.unzip();
            json!({
                "sha256": image.sha256, "size": image.size, "mediaType": image.media_type, "width": width,
                "height": height, "name": image.name,
            })
        };
        kept.iter().map(said).collect()
    }))
}

#[tokio::test]
async fn what_the_person_sends_with_a_message_is_kept_as_the_typescript_keeps_it() {
    let base = &vectors("briefs.json")[0].input;
    for Vector {
        name,
        input,
        output,
    } in vectors("inputs.json")
    {
        let does = input.text_of("does").unwrap();
        if does == "id" {
            let (input_id, position) = (
                input.text_of("input").unwrap(),
                read_as(input.get("position").unwrap()),
            );
            assert_eq!(kept_id(input_id, position), text(&output));
            continue;
        }
        let home = home(base, &input);
        let given = home.placed(&input);
        let mine = if does == "images" {
            images(&home, &given).await
        } else {
            make_all(&home, &input);
            let done = told(done(&home, &given).await);
            json!({ "done": done, "kept": kept_in(&home) })
        };
        same(&name, &home.said(&named(&mine)), &output);
    }
}
