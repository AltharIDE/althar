//! What a thread's items keep (packages/runtime/tests/store/threads/itemVectors.test.ts): each kind read and written back
//! as the TypeScript does, whatever an older release kept in a field's place.

mod support;

use althar_domain::ThreadItemKind;
use althar_record::json::{Json, sha256_hex};
use althar_rt_store::items::Content;
use support::{Vector, vectors};

/// What the TypeScript says of a content it read: its fields, it as the store keeps it, and what is kept beside it.
fn read(kind: ThreadItemKind, json: &str) -> Json {
    let Some(content) = Content::read(kind, json) else {
        return Json::Null;
    };
    althar_record::fields! {
        "read" => content.json().text(),
        "stored" => content.stored(),
        "subject" => content.subject(),
        "step" => content.step(),
    }
}

fn texts(value: &Json) -> Vec<String> {
    let Json::List(texts) = value else {
        panic!("not a list");
    };
    let text = |one: &Json| match one {
        Json::Text(text) => text.clone(),
        other => panic!("{other:?} isn't text"),
    };
    texts.iter().map(text).collect()
}

fn kind_of(name: &str) -> ThreadItemKind {
    ThreadItemKind::from_word(name.split(' ').next().unwrap()).unwrap()
}

#[test]
fn each_kind_reads_as_it_is_kept() {
    let mut kinds = 0;
    for Vector {
        name,
        input,
        output,
    } in vectors("items.json")
    {
        if name.ends_with("as kept") {
            let all = texts(&input)
                .into_iter()
                .map(|json| read(kind_of(&name), &json));
            assert_eq!(Json::List(all.collect()), output, "{name}");
            kinds += 1;
        } else if name.ends_with("with odd fields") {
            let sample = Json::parse(input.text_of("sample").unwrap()).unwrap();
            let odd = texts(input.get("odd").unwrap());
            for (field, digests) in output.fields().unwrap() {
                let odd = odd.iter().map(|value| Some(Json::parse(value).unwrap()));
                for (value, digest) in odd.chain([None]).zip(texts(digests)) {
                    let mut content = sample.clone();
                    match value {
                        Some(value) => content.set_before(field, value, &[]),
                        None => drop(content.remove(field)),
                    }
                    let read = read(kind_of(&name), &content.text());
                    assert_eq!(
                        sha256_hex(&read.text()),
                        digest,
                        "{name}: {field} in {} reads as {read:?}",
                        content.text()
                    );
                }
            }
        }
    }
    assert_eq!(kinds, ThreadItemKind::ALL.len());
}

#[test]
fn what_its_writer_leaves_is_written_as_it_was_kept() {
    let all = vectors("items.json");
    let Vector { input, output, .. } = all.iter().find(|one| one.name == "changed").unwrap();
    let Json::Text(json) = input else {
        panic!("not text");
    };
    let content = Content::read(ThreadItemKind::ToolCall, json).unwrap();
    let mut set = content.clone();
    set.set("status", "completed");
    set.set("exit", 2_i64);
    set.set("kind", "execute");
    assert_eq!(Some(set.stored().as_str()), output.text_of("set"));
    let mut without = content.clone();
    without.remove("mcp");
    without.remove("exit");
    assert_eq!(Some(without.stored().as_str()), output.text_of("without"));
    let mut added = content.clone();
    let Some(Json::List(mut calls)) = content.as_kept("althar").cloned() else {
        panic!("not a list");
    };
    calls.push(althar_record::fields! { "tool" => "u" });
    added.set("althar", Json::List(calls));
    assert_eq!(Some(added.stored().as_str()), output.text_of("added"));
}

#[test]
fn a_content_is_made_of_the_fields_its_kind_names() {
    let details: Option<String> = None;
    let content = althar_rt_store::content!(Notice; "source" => "runtime", "title" => "A line", "details" if details);
    assert_eq!(content.stored(), r#"{"source":"runtime","title":"A line"}"#);
}
