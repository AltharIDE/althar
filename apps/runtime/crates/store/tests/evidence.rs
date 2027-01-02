//! What a lead shows of its work, held to the TypeScript's (packages/runtime/tests/store/artifacts/evidenceVectors.test.ts):
//! what each piece is kept as, and what it is told of one that can't be.

mod support;

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_store::artifacts::handed::{Keeper, PICTURE_KEPT, Place};
use althar_rt_store::evidence::for_review::showed;
use althar_rt_store::evidence::handing::{
    Captures, Refusal, built_ask, capture_of, captured, captures_named, evidence_files, given_in,
    keep_evidence, keep_shown, read_evidence, read_shown, unverified_of,
};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use support::home::{Home, PROJECT, THREAD, list, text};
use support::{Vector, vectors};

/// A case's store, its two folders, and where what it keeps goes.
fn case(store: &Json) -> (Home, Vec<String>, Keeper, Place) {
    let home = Home::of(store);
    let large = home.folder.join(store.text_of("large").unwrap());
    let large = std::fs::OpenOptions::new().write(true).open(large);
    large.unwrap().set_len(PICTURE_KEPT as u64 + 1).unwrap();
    // Spelled as a vector's paths are, so each is said back so on Windows too.
    let folders = home.placed(&vec!["$FOLDER/one", "$FOLDER/two"].into());
    let folders = list(Some(&folders)).iter().map(|one| text(one).to_owned());
    let keeper = Keeper {
        artifacts: home.artifacts.clone(),
        ledger: home.ledger.clone(),
    };
    let place = Place {
        project_id: PROJECT.to_owned(),
        item_id: format!("item_{:032x}", 9),
        folders: Vec::new(),
    };
    let folders = folders.collect();
    (home, folders, keeper, place)
}

fn refused(Refusal(words): Refusal) -> Json {
    fields! { "refused" => words }
}

async fn evidence(store: &Json, input: &Json) -> Json {
    let (home, folders, keeper, place) = case(store);
    let given = given_in(home.placed(input).get("given"));
    let mut captures = Captures::new();
    for named in captures_named(&given) {
        let kept = capture_of(&home.beside, THREAD, &named).unwrap();
        let kept = kept.and_then(|(sha, kind)| Some((home.artifacts.read(&sha)?, kind)));
        captures.insert(named, captured(kept));
    }
    let done = match read_evidence(given, &folders, &captures) {
        Err(refusal) => refused(refusal),
        Ok(read) => {
            let files = evidence_files(&read);
            let files = files
                .into_iter()
                .map(|(tree, file)| vec![tree, file].into());
            let files = Json::List(files.collect());
            fields! { "files" => files, "kept" => keep_evidence(&keeper, &place, read).await }
        }
    };
    home.said(&done)
}

async fn shown(store: &Json, input: &Json) -> Json {
    let (home, folders, keeper, place) = case(store);
    let done = match read_shown(
        list(input.get("pictures")),
        &folders,
        input.text_of("where"),
    ) {
        Err(refusal) => refused(refusal),
        Ok(read) => Json::List(keep_shown(&keeper, &place, read).await),
    };
    home.said(&done)
}

/// What a lead's reports showed, as its reviewer is given it.
async fn for_a_reviewer(store: &Json, input: &Json) -> Json {
    let (home, folders, keeper, _) = case(store);
    for (index, report) in list(input.get("reports")).iter().enumerate() {
        let item_id = format!("item_{:032x}", 20 + index);
        let given = report.get("given").map(|given| home.placed(given));
        let given = given_in(given.as_ref());
        let read = read_evidence(given, &folders, &Captures::new());
        let read = read.unwrap_or_else(|Refusal(words)| panic!("{words}"));
        let place = Place {
            project_id: PROJECT.to_owned(),
            item_id: item_id.clone(),
            folders: Vec::new(),
        };
        let mut evidence = keep_evidence(&keeper, &place, read).await;
        evidence.extend(list(report.get("kept")).iter().cloned());
        let content = fields! {
            "summary" => "Did it.",
            "evidence" => evidence,
            "unverified" if report.get("unverified").cloned(),
        };
        let kept = "INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, step, content, created_at)
            VALUES (?1, ?2, ?3, ?4, 'step_result', 'implement', ?5, '2026-11-02T09:00:00.000Z')";
        let row = (&item_id, PROJECT, THREAD, 20 + index as i64, content.text());
        home.beside.execute(kept, row).unwrap();
    }
    let folder = home.folder.join("evidence");
    let away = input.get("away") == Some(&Json::Bool(true));
    let showed = showed(&home.beside, THREAD).unwrap();
    let said = showed.written(&home.artifacts, &folder, away).unwrap();
    // Windows' paths, as the TypeScript's were written.
    let said = said.replace(&*home.folder.to_string_lossy(), "$FOLDER");
    let said = said.replace(r"$FOLDER\evidence\", "$FOLDER/evidence/");
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .map(|files| files.map(|file| file.unwrap().path()).collect())
        .unwrap_or_default();
    files.sort();
    let files = files.iter().map(|file| {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        Json::from(vec![name, STANDARD.encode(std::fs::read(file).unwrap())])
    });
    home.said(&fields! { "said" => said, "files" => Json::List(files.collect()) })
}

#[tokio::test]
async fn keeps_and_refuses_what_a_lead_shows_as_the_typescript_does() {
    let mut all = vectors("evidence.json").into_iter();
    let store = all.next().unwrap().input;
    for Vector {
        name,
        input,
        output,
    } in all
    {
        let done = if name == "evidence: from no folder" {
            read_evidence(given_in(input.get("given")), &[], &Captures::new())
                .map_or_else(refused, |_| Json::Null)
        } else if name.starts_with("evidence: ") {
            evidence(&store, &input).await
        } else if name.starts_with("shown: ") {
            shown(&store, &input).await
        } else if name.starts_with("for a reviewer: ") {
            for_a_reviewer(&store, &input).await
        } else if name == "unverified" {
            let each = list(Some(&input)).iter();
            Json::List(each.map(|one| unverified_of(Some(one)).into()).collect())
        } else {
            vec![built_ask(false), built_ask(true)].into()
        };
        assert_eq!(done.text(), output.text(), "{name}");
    }
}
