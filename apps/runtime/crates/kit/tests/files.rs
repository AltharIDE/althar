//! The person's files: their names and a CSV or TSV read a row at a time, held to the TypeScript's
//! (packages/runtime/tests/kit/files/fileVectors.test.ts); and measuring and copying what was dropped on a message
//! (packages/runtime/tests/kit/files/attachments.test.ts, ported case for case).

use std::fs::{self, File};
use std::path::Path;

use althar_kit::attachments::{
    Budget, EMBEDDED_BYTES, FILE_BYTES, FOLDER_ENTRIES, Measured, Unsent, attachments_in,
    copy_name, copy_to, measure, media_type_of, words_of,
};
use althar_kit::delimited::{Reading, mark_of, rows_in, separator_of};
use serde_json::{Value, json};
use tempfile::TempDir;

const VECTORS: &str = include_str!("vectors/files.json");

/// A vector's words, with each `‹x×n›` said out: x, n times.
fn placed(words: &str) -> String {
    let mut said = String::new();
    let mut left = words;
    while let Some((before, rest)) = left.split_once('‹') {
        let (repeated, after) = rest.split_once('›').unwrap();
        let (one, times) = repeated.split_once('×').unwrap();
        said += before;
        said += &one.repeat(times.parse().unwrap());
        left = after;
    }
    said + left
}

fn rows(input: &Value) -> Value {
    let bytes: Vec<u8> = match &input["given"] {
        Value::String(text) => placed(text).into_bytes(),
        given => serde_json::from_value(given.clone()).unwrap(),
    };
    let number = |name: &str| input[name].as_u64();
    let reading = Reading {
        separator: u8::try_from(number("separator").unwrap()).unwrap(),
        most: number("most").map_or(usize::MAX, |most| usize::try_from(most).unwrap()),
        last: input["last"].as_bool().unwrap(),
        keep: input["keep"].as_bool().unwrap(),
    };
    let line = usize::try_from(number("line").unwrap()).unwrap();
    let read = rows_in(&bytes, line, reading);
    json!({
        "mark": mark_of(&bytes), "rows": read.rows, "count": read.count, "used": read.used, "line": read.line,
        "broken": read.broken,
    })
}

#[test]
fn names_and_tables_read_as_the_typescript_reads_them() {
    let cases: Vec<Value> = serde_json::from_str(VECTORS).unwrap();
    assert!(cases.len() > 90, "only {} cases", cases.len());
    for case in cases {
        let (name, input) = (&case["name"], &case["input"]);
        let words = |name: &str| placed(input[name].as_str().unwrap());
        let mine = match input["does"].as_str().unwrap() {
            "copy" => json!(copy_name(&words("name"))),
            "kind" => json!(media_type_of(&words("name"))),
            "separator" => json!(separator_of(&words("path"))),
            _ => rows(input),
        };
        assert_eq!(mine, case["output"], "{name}");
    }
}

fn folder() -> TempDir {
    tempfile::tempdir().unwrap()
}

/// A file as big as asked, holding nothing: the system keeps it sparse.
fn sized(path: &Path, bytes: u64) {
    File::create(path).unwrap().set_len(bytes).unwrap();
}

/// A link, where the system lets a test make one (Windows may not).
fn linked(target: &Path, path: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, path).unwrap();
    #[cfg(windows)]
    let _ = std::os::windows::fs::symlink_dir(target, path);
}

#[test]
fn a_file_or_a_folder_is_measured_at_every_depth_its_links_left_out() {
    let root = folder();
    let root = root.path();
    fs::write(root.join("a.txt"), "abc").unwrap();
    fs::create_dir_all(root.join("deep").join("er")).unwrap();
    fs::write(root.join("deep").join("er").join("b.txt"), "de").unwrap();
    linked(&root.join("deep"), &root.join("link"));
    assert_eq!(
        measure(&root.join("a.txt")),
        Ok(Measured::File { bytes: 3 })
    );
    let whole = Measured::Folder {
        bytes: 5,
        entries: 2,
    };
    assert_eq!(measure(root), Ok(whole));
    assert_eq!(measure(&root.join("gone")), Err(Unsent::Unreadable));
}

#[test]
fn a_file_or_a_folder_over_its_budget_is_refused_by_its_bytes_or_its_files() {
    let big = folder();
    let huge = big.path().join("huge.bin");
    sized(&huge, FILE_BYTES + 1);
    assert_eq!(measure(&huge), Err(Unsent::TooLarge));
    assert_eq!(measure(big.path()), Err(Unsent::TooLarge));
    let many = folder();
    for n in 0..=FOLDER_ENTRIES {
        fs::write(many.path().join(format!("{n}.txt")), "").unwrap();
    }
    assert_eq!(measure(many.path()), Err(Unsent::TooManyFiles));
}

#[test]
fn a_file_or_a_folder_is_copied_within_its_budget_its_links_left_out() {
    let (from, to) = (folder(), folder());
    let (from, to) = (from.path(), to.path());
    fs::write(from.join("a.txt"), "abc").unwrap();
    fs::create_dir(from.join("sub")).unwrap();
    fs::write(from.join("sub").join("b.txt"), "de").unwrap();
    linked(&from.join("sub"), &from.join("sublink"));
    let one = to.join("one").join("a.txt");
    let copied = copy_to(&from.join("a.txt"), &one, Budget::default()).unwrap();
    assert_eq!(copied, Ok(Measured::File { bytes: 3 }));
    assert_eq!(fs::read_to_string(one).unwrap(), "abc");
    let whole = Measured::Folder {
        bytes: 5,
        entries: 2,
    };
    assert_eq!(
        copy_to(from, &to.join("all"), Budget::default()).unwrap(),
        Ok(whole)
    );
    assert!(to.join("all").join("sub").join("b.txt").exists());
    assert!(!to.join("all").join("sublink").exists());
    assert!(copy_to(&from.join("gone"), &to.join("gone"), Budget::default()).is_err());
}

#[test]
fn a_copy_over_its_budget_stops_and_leaves_nothing_of_it() {
    let (from, to) = (folder(), folder());
    let (from, to) = (from.path(), to.path());
    fs::write(from.join("a.txt"), "abc").unwrap();
    fs::write(from.join("b.txt"), "de").unwrap();
    let copy = |source: &Path, name: &str, bytes: u64, entries: u64| {
        copy_to(source, &to.join(name), Budget { bytes, entries }).unwrap()
    };
    assert_eq!(
        copy(&from.join("a.txt"), "a.txt", 2, 10),
        Err(Unsent::TooLarge)
    );
    assert_eq!(copy(from, "bytes", 4, 10), Err(Unsent::TooLarge));
    assert_eq!(copy(from, "files", 100, 1), Err(Unsent::TooManyFiles));
    assert_eq!(fs::read_dir(to).unwrap().count(), 0);
}

#[test]
fn a_copy_never_takes_the_place_of_what_is_there_nor_takes_it_away() {
    let root = folder();
    let (source, target) = (root.path().join("a.txt"), root.path().join("b.txt"));
    fs::write(&source, "new").unwrap();
    fs::write(&target, "mine").unwrap();
    assert!(copy_to(&source, &target, Budget::default()).is_err());
    assert_eq!(fs::read_to_string(target).unwrap(), "mine");
}

#[test]
fn the_folder_of_the_copies_keeps_itself_out_of_git() {
    let root = folder();
    let made = attachments_in(root.path()).unwrap();
    assert_eq!(made, root.path().join(".althar").join("attachments"));
    let ignore = made.join(".gitignore");
    assert_eq!(fs::read_to_string(&ignore).unwrap(), "*\n");
    fs::write(&ignore, "mine").unwrap();
    attachments_in(root.path()).unwrap();
    assert_eq!(fs::read_to_string(ignore).unwrap(), "mine");
}

#[test]
fn a_small_files_words_are_read_and_nothing_of_one_too_big_binary_or_gone() {
    let root = folder();
    let made = |name: &str, bytes: &[u8]| {
        let path = root.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    };
    let hello = made("a.txt", b"hello");
    assert_eq!(words_of(&hello, 5).as_deref(), Some("hello"));
    assert_eq!(words_of(&hello, EMBEDDED_BYTES + 1), None);
    let marked = made("marked.txt", b"\xEF\xBB\xBFhello");
    assert_eq!(words_of(&marked, 8).as_deref(), Some("hello"));
    assert_eq!(words_of(&made("nul.bin", b"a\0b"), 3), None);
    assert_eq!(words_of(&made("latin.txt", b"caf\xE9"), 4), None);
    assert_eq!(words_of(&root.path().join("gone.txt"), 4), None);
    let grown = root.path().join("grown.txt");
    sized(&grown, EMBEDDED_BYTES + 10);
    assert_eq!(words_of(&grown, EMBEDDED_BYTES), None);
}
