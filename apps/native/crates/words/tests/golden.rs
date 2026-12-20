//! Holds the Rust words to what Bun says for the same: every key English has, with its words, and every case of every
//! sentence, from golden.json, which apps/native/scripts/words.ts writes from packages/words. A case is data, its
//! sentence's path and the arguments Bun called it with: golden/calls.rs, written beside it, calls each sentence by its
//! path on them, read as its parameters' types say, so a case more costs no Rust. The two sentences manual.rs says the
//! signatures of are called here.

// Generated: one call per sentence, written as the generator finds simplest to write, not as clippy would.
#[allow(clippy::all)]
#[rustfmt::skip]
#[path = "golden/calls.rs"]
mod calls;

use std::collections::BTreeMap;
use std::sync::LazyLock;

use althar_words::{Dict, EN_GB, NumOrStr, Part, Plural, Words, words_in};
use serde_json::Value;

/// golden.json, read once and kept: what a case's arguments are read into borrows from it.
static GOLDEN: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("golden.json")).expect("golden.json reads"));

/// What a sentence gives back, written down as golden.json has Bun's: a piece that is an element is `{ "item": … }`.
pub trait Golden {
    fn golden(self) -> Value;
}

impl Golden for String {
    fn golden(self) -> Value {
        Value::String(self)
    }
}

impl Golden for &str {
    fn golden(self) -> Value {
        Value::String(self.to_string())
    }
}

impl Golden for f64 {
    fn golden(self) -> Value {
        // What JSON can't hold, as golden.json writes it (`special` in wordsGolden.ts).
        if !self.is_finite() || (self == 0.0 && self.is_sign_negative()) {
            let name = if self.is_nan() {
                "NaN"
            } else if self == 0.0 {
                "-0"
            } else if self > 0.0 {
                "Infinity"
            } else {
                "-Infinity"
            };
            return serde_json::json!({ "$n": name });
        }
        Value::from(self)
    }
}

impl Golden for bool {
    fn golden(self) -> Value {
        Value::Bool(self)
    }
}

impl<T: Golden> Golden for Option<T> {
    fn golden(self) -> Value {
        self.map_or(Value::Null, Golden::golden)
    }
}

impl<T: Golden> Golden for Vec<T> {
    fn golden(self) -> Value {
        Value::Array(self.into_iter().map(Golden::golden).collect())
    }
}

impl<A: Golden, B: Golden> Golden for (A, B) {
    fn golden(self) -> Value {
        Value::Array(vec![self.0.golden(), self.1.golden()])
    }
}

impl Golden for Part<String> {
    fn golden(self) -> Value {
        match self {
            Part::Words(words) => Value::String(words.into_owned()),
            Part::Item(item) => serde_json::json!({ "item": item }),
        }
    }
}

pub fn each<G: Golden>(value: G) -> Value {
    value.golden()
}

/// A list of words, as Bun's JSON has it.
pub trait ToJson {
    fn json(&self) -> Value;
}

impl ToJson for &str {
    fn json(&self) -> Value {
        Value::String(self.to_string())
    }
}

impl<T: ToJson> ToJson for Option<T> {
    fn json(&self) -> Value {
        self.as_ref().map_or(Value::Null, ToJson::json)
    }
}

impl<T: ToJson, const N: usize> ToJson for [T; N] {
    fn json(&self) -> Value {
        Value::Array(self.iter().map(ToJson::json).collect())
    }
}

impl<T: ToJson> ToJson for &[T] {
    fn json(&self) -> Value {
        Value::Array(self.iter().map(ToJson::json).collect())
    }
}

pub fn json_of<L: ToJson>(list: &L) -> Value {
    list.json()
}

/// A field the locale leaves without a word: none, where Bun has null or nothing.
pub fn none(path: &str, is_none: bool) -> Value {
    assert!(is_none, "{path} has a word where English has none");
    Value::Null
}

/// A table by key: each of its words as a key of its own, as Bun walks it.
pub fn dict(
    path: &str,
    dict: &Dict<&'static str>,
    more: &mut Vec<(String, &'static str, Value)>,
) -> Value {
    for (key, value) in dict.iter() {
        more.push((format!("{path}.{key}"), "text", Value::from(value)));
    }
    Value::Null
}

// A case's arguments, read as the parameters they are given to take them: what golden.json holds is what Bun was
// given, so a value of another shape is a fault of the generator's, and fails the case where it is read.

pub fn s(v: &'static Value) -> &'static str {
    v.as_str().unwrap_or_else(|| panic!("a string, not {v}"))
}

/// A number, or one JSON can't hold as golden.json writes it: `{ "$n": "-0" }`, NaN and the infinities by name.
pub fn n(v: &'static Value) -> f64 {
    match v["$n"].as_str() {
        Some("-0") => -0.0,
        Some("NaN") => f64::NAN,
        Some("Infinity") => f64::INFINITY,
        Some("-Infinity") => f64::NEG_INFINITY,
        _ => v.as_f64().unwrap_or_else(|| panic!("a number, not {v}")),
    }
}

pub fn b(v: &'static Value) -> bool {
    v.as_bool().unwrap_or_else(|| panic!("a boolean, not {v}"))
}

/// Null, which is also what Bun's undefined is written as, or what is there.
pub fn opt<T>(v: &'static Value, read: impl Fn(&'static Value) -> T) -> Option<T> {
    if v.is_null() { None } else { Some(read(v)) }
}

pub fn list<T>(v: &'static Value, read: impl Fn(&'static Value) -> T) -> Vec<T> {
    v.as_array()
        .unwrap_or_else(|| panic!("a list, not {v}"))
        .iter()
        .map(read)
        .collect()
}

/// A list kept for as long as the test runs, as a sentence's `&[T]` borrows it.
pub fn leak<T>(list: Vec<T>) -> &'static [T] {
    Box::leak(list.into_boxed_slice())
}

/// An object kept for as long as the test runs, as a sentence's `&T` borrows it.
pub fn kept<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

/// An element a sentence places: its name, as Bun's `{ slot }` has it.
pub fn slot(v: &'static Value) -> String {
    s(&v["slot"]).to_string()
}

pub fn num_or_str(v: &'static Value) -> NumOrStr<'static> {
    match v.as_str() {
        Some(text) => NumOrStr::Str(text),
        None => NumOrStr::Num(n(v)),
    }
}

/// The first step into a table: its key, and the arguments of the sentence there, if it is one.
pub fn step(at: &'static [Value]) -> (&'static str, &'static [Value]) {
    let first = at.first().expect("a step into the table");
    (s(&first[0]), first[1].as_array().map_or(&[], Vec::as_slice))
}

/// The sentences whose signatures manual.rs says, on wordsGolden.ts's inputs for them (`BY_HAND`).
pub fn by_hand(w: &Words, path: &str, a: &'static [Value]) -> Value {
    use althar_words::types::{Cut, Instructed};
    match path {
        "app.projects.setup.putsOn" => {
            let doing = w.app.projects.setup.puts_on(opt(&a[0], s));
            each((doing.kind.to_string(), doing.host.map(str::to_string)))
        }
        "app.task.reports.reviewedWith" => {
            let instructed = |v: &'static Value| Instructed {
                whose: opt(&v["whose"], s),
                files: list(&v["files"], slot),
                branch: slot(&v["branch"]),
            };
            let cut = |v: &'static Value| Cut {
                whose: opt(&v["whose"], s),
                path: slot(&v["path"]),
            };
            each(
                w.app
                    .task
                    .reports
                    .reviewed_with(list(&a[0], instructed), opt(&a[1], cut)),
            )
        }
        _ => panic!("no call by hand for {path}: read BY_HAND's inputs for it in wordsGolden.ts"),
    }
}

/// A case's call, as a failure names it: `kit.thread.you.view("A")`, and the steps into a table where it gave one.
fn called(case: &Value) -> String {
    let listed = |args: &Value| {
        args.as_array().map_or(String::new(), |args| {
            args.iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        })
    };
    let mut call = format!(
        "{}({})",
        case["path"].as_str().unwrap_or_default(),
        listed(&case["args"])
    );
    for step in case["at"].as_array().into_iter().flatten() {
        let args = step[1].as_array().map_or(0, Vec::len);
        call += &format!(
            ".{}{}",
            step[0].as_str().unwrap_or_default(),
            if args == 0 {
                String::new()
            } else {
                format!("({})", listed(&step[1]))
            }
        );
    }
    call
}

fn golden() -> &'static Value {
    &GOLDEN
}

#[test]
fn every_key_english_has_is_here_with_its_words() {
    let golden = golden();
    let english: BTreeMap<String, (String, Value)> = golden["keys"]
        .as_array()
        .expect("keys")
        .iter()
        .map(|key| {
            (
                key[0].as_str().unwrap_or_default().to_string(),
                (
                    key[1].as_str().unwrap_or_default().to_string(),
                    key[2].clone(),
                ),
            )
        })
        .collect();
    let rust: BTreeMap<String, (String, Value)> = calls::keys(words_in("en"))
        .into_iter()
        .map(|(path, kind, value)| (path, (kind.to_string(), value)))
        .collect();
    let missing: Vec<&String> = english
        .keys()
        .filter(|path| !rust.contains_key(*path))
        .collect();
    let extra: Vec<&String> = rust
        .keys()
        .filter(|path| !english.contains_key(*path))
        .collect();
    assert!(
        missing.is_empty(),
        "keys English has that Rust hasn't: {missing:?}"
    );
    assert!(
        extra.is_empty(),
        "keys Rust has that English hasn't: {extra:?}"
    );
    let mut differ = Vec::new();
    for (path, (kind, value)) in &english {
        let (theirs, said) = &rust[path];
        if kind != theirs || (kind != "fn" && value != said) {
            differ.push(format!(
                "{path}: English {kind} {value}, Rust {theirs} {said}"
            ));
        }
    }
    assert!(
        differ.is_empty(),
        "{} keys differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
    println!("{} keys, the same in English and Rust", english.len());
}

#[test]
fn every_sentence_says_what_bun_says() {
    let cases = golden()["cases"].as_array().expect("cases");
    let w = words_in("en");
    let differ: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let args = case["args"].as_array().map_or(&[][..], Vec::as_slice);
            let at = case["at"].as_array().map_or(&[][..], Vec::as_slice);
            let out = calls::call(w, s(&case["path"]), args, at);
            (case["out"] != out)
                .then(|| format!("{}\n  Bun:  {}\n  Rust: {}", called(case), case["out"], out))
        })
        .collect();
    assert!(
        differ.is_empty(),
        "{} of {} cases differ:\n{}",
        differ.len(),
        cases.len(),
        differ
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    println!("{} cases, the same in Bun and Rust", cases.len());
}

/// Numbers as Bun's Intl writes them for en-GB, each by its every bit, and the form a count of each takes.
#[test]
fn numbers_are_written_as_intl_writes_them() {
    let numbers = golden()["numbers"].as_array().expect("numbers");
    assert!(numbers.len() > 3_000, "{} numbers", numbers.len());
    let differ: Vec<String> = numbers
        .iter()
        .filter_map(|one| {
            let bits = u64::from_str_radix(s(&one[0]), 16).expect("a number's bits");
            let value = f64::from_bits(bits);
            let form = match EN_GB.plural(value) {
                Plural::Zero => "zero",
                Plural::One => "one",
                Plural::Two => "two",
                Plural::Few => "few",
                Plural::Many => "many",
                Plural::Other => "other",
            };
            let written = EN_GB.number(value);
            (written != s(&one[1]) || form != s(&one[2])).then(|| {
                format!(
                    "{value:e} ({bits:016x}): Bun {} {}, Rust {written} {form}",
                    one[1], one[2]
                )
            })
        })
        .collect();
    assert!(
        differ.is_empty(),
        "{} of {} numbers differ:\n{}",
        differ.len(),
        numbers.len(),
        differ.join("\n")
    );
}
