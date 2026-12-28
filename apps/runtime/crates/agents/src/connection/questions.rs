//! A question an agent asks the person, read from the form it sends (ACP elicitation) into Althar's own terms, and the
//! person's answer put back into the form's. Agents shape their forms differently (docs/architecture/03):
//!
//! - Claude Code's AskUserQuestion sends one field per question, titled by a short header with the question as its
//!   description, its options as `oneOf` (or an array for several picks), and a `<field>_custom` field for an answer in
//!   the person's own words.
//! - Codex's request_user_input titles each field by its question with the header as its description, and adds
//!   `<field>_note` for the words.
//! - Other forms (an MCP server's, say) have plain strings, numbers, yes or no, and choices given as `enum`.
//!
//! A header is a short name (both agents cap it at a few words), so of a field's title and description the question is the
//! one that asks, or else the longer.

use std::collections::BTreeMap;

use althar_kit::js;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

use crate::json::{Fields, entries, fields, words};

/// One option of a choice, by the value the agent wants back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionChoice {
    /// The value.
    pub value: String,
    /// What the person picks it by.
    pub label: String,
    /// What the agent says it implies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What a field takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    /// Of the agent's options.
    Choice,
    /// Words.
    Text,
    /// A number.
    Number,
    /// Yes or no.
    Boolean,
}

/// One thing the agent asks, as a field of its form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionField {
    /// The form's key for it.
    pub id: String,
    /// What it asks.
    pub question: String,
    /// A short name the agent gave it: "Database".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// The form needs it.
    pub required: bool,
    /// The form's field for an answer in the person's own words, beside a choice, where the agent gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words_field: Option<String>,
    /// What it takes.
    #[serde(rename = "type")]
    pub kind: QuestionKind,
    /// The options of a choice; Yes and No for yes or no.
    pub options: Vec<QuestionChoice>,
    /// Several options may be picked.
    pub multiple: bool,
}

/// A question the agent asks the person, such as Claude's AskUserQuestion, with what it asks field by field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    /// The session it is asked in, where the agent said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The agent's tool call the question stands for, where it said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// What the agent said with it.
    pub message: String,
    /// What it asks.
    pub fields: Vec<QuestionField>,
    /// What the agent said in its turn just before it asked, as it said it: often why it asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

/// The form's content for the person's answers.
pub type QuestionContent = Fields;

/// What the person made of a question.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum QuestionAnswer {
    /// They answered.
    Accept {
        /// The form's content (`question_content`).
        content: QuestionContent,
    },
    /// They won't.
    Decline,
    /// It is no longer asked.
    Cancel,
}

/// What the person said to one field: the options picked, by value, and any words of their own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldAnswer {
    /// The options.
    pub values: Vec<String>,
    /// The words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
}

impl FieldAnswer {
    fn words(&self) -> &str {
        js::trim(self.words.as_deref().unwrap_or_default())
    }
}

/// Options given as `oneOf` / `anyOf` (titled) or `enum` (bare values).
fn choices_of(schema: &Fields) -> Option<Vec<QuestionChoice>> {
    let list = |key: &str| schema.get(key).and_then(Value::as_array);
    if let Some(titled) = list("oneOf").or_else(|| list("anyOf")) {
        let choice = |option: &Value| {
            let value = option.get("const")?.as_str()?;
            Some(QuestionChoice {
                value: value.to_owned(),
                label: words(option.get("title")).unwrap_or(value).to_owned(),
                note: words(option.get("description")).map(str::to_owned),
            })
        };
        return Some(titled.iter().filter_map(choice).collect());
    }
    let bare = list("enum")?.iter().filter_map(Value::as_str);
    let choice = |value: &str| QuestionChoice {
        value: value.to_owned(),
        label: value.to_owned(),
        note: None,
    };
    Some(bare.map(choice).collect())
}

fn asks(text: &str) -> bool {
    text.trim_end_matches(js::is_space).ends_with('?')
}

/// The question and its short name, from a field's title and description.
fn wording_of(id: &str, schema: &Fields, message: &str, alone: bool) -> (String, Option<String>) {
    let title = words(schema.get("title"));
    let description = words(schema.get("description"));
    let (question, header) = match (title, description) {
        (Some(title), Some(description)) => {
            let longer = js::length(title) > js::length(description);
            if !asks(description) && (asks(title) || longer) {
                (title, Some(description))
            } else {
                (description, Some(title))
            }
        }
        // A lone field with no question of its own asks what the message asks.
        (Some(only), None) | (None, Some(only)) => {
            if alone && !asks(only) && asks(message) {
                (message, Some(only))
            } else {
                (only, None)
            }
        }
        (None, None) => (if alone { message } else { id }, None),
    };
    (question.to_owned(), header.map(str::to_owned))
}

/// The field a `<field>_custom` (Claude) or `<field>_note` (Codex) is the words of, by its name.
fn owner_of(key: &str) -> Option<&str> {
    let owner = key
        .strip_suffix("_custom")
        .or_else(|| key.strip_suffix("_note"))?;
    // A name on one line, as the pattern the TypeScript reads it by has it.
    let plain = !owner.is_empty() && !owner.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
    plain.then_some(owner)
}

/// The fields a form asks for, in its order, each word field beside the choice it belongs to.
pub fn question_fields(requested: Option<&Value>, message: &str) -> Vec<QuestionField> {
    let schema = fields(requested);
    let Some(properties) = schema.and_then(|schema| fields(schema.get("properties"))) else {
        return Vec::new();
    };
    let required: Vec<&str> = schema
        .and_then(|schema| schema.get("required")?.as_array())
        .map(|all| all.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let each: Vec<(&str, &Fields)> = entries(properties)
        .into_iter()
        .filter_map(|(key, property)| Some((key, property.as_object()?)))
        .collect();
    let is =
        |property: &Fields, kind: &str| property.get("type").and_then(Value::as_str) == Some(kind);
    // Each choice's own words, by the choice's name.
    let mut words_for: BTreeMap<&str, &str> = BTreeMap::new();
    for (key, property) in &each {
        let Some(owner) = owner_of(key) else { continue };
        if !is(property, "string") || choices_of(property).is_some() {
            continue;
        }
        let of = fields(properties.get(owner));
        if of.is_some_and(|of| choices_of(of).is_some() || fields(of.get("items")).is_some()) {
            words_for.insert(owner, key);
        }
    }
    let asked: Vec<&(&str, &Fields)> = each
        .iter()
        .filter(|(key, _)| !words_for.values().any(|words| words == key))
        .collect();
    let alone = asked.len() == 1;
    asked
        .into_iter()
        .filter_map(|(id, property)| {
            let (kind, options, multiple) = kind_of(property)?;
            let (question, header) = wording_of(id, property, message, alone);
            Some(QuestionField {
                id: (*id).to_owned(),
                question,
                header,
                required: required.contains(id),
                words_field: words_for.get(id).map(|words| (*words).to_owned()),
                kind,
                options,
                multiple,
            })
        })
        .collect()
}

/// What a field takes, its options, and whether several may be picked: none for a kind Althar can't ask, which the agent
/// gets nothing for.
fn kind_of(property: &Fields) -> Option<(QuestionKind, Vec<QuestionChoice>, bool)> {
    let yes_or_no = |value: &str, label: &str| QuestionChoice {
        value: value.to_owned(),
        label: label.to_owned(),
        note: None,
    };
    Some(match property.get("type")?.as_str()? {
        "array" => {
            let options = fields(property.get("items")).and_then(choices_of);
            (QuestionKind::Choice, options.unwrap_or_default(), true)
        }
        "boolean" => {
            let options = vec![yes_or_no("true", "Yes"), yes_or_no("false", "No")];
            (QuestionKind::Boolean, options, false)
        }
        "number" | "integer" => (QuestionKind::Number, Vec::new(), false),
        "string" => match choices_of(property) {
            None => (QuestionKind::Text, Vec::new(), false),
            Some(options) => (QuestionKind::Choice, options, false),
        },
        _ => return None,
    })
}

/// Whether the person may answer a field in their own words.
pub fn takes_words(field: &QuestionField) -> bool {
    matches!(field.kind, QuestionKind::Text | QuestionKind::Number) || field.words_field.is_some()
}

/// `Number(text)`, of a text with something in it, where that is a number a form can hold.
fn number_in(text: &str) -> Option<Number> {
    let digits = |prefix: [&str; 2], radix| {
        let digits = text
            .strip_prefix(prefix[0])
            .or_else(|| text.strip_prefix(prefix[1]))?;
        let plain = digits.chars().all(|digit| digit.is_digit(radix));
        (plain && !digits.is_empty()).then(|| {
            let add = |sum: f64, digit: char| {
                sum * f64::from(radix) + f64::from(digit.to_digit(radix).unwrap_or_default())
            };
            digits.chars().fold(0.0, add)
        })
    };
    // Rust reads `inf`, `nan` and `infinity` too, which a form can't hold.
    let written = text
        .chars()
        .all(|c| matches!(c, '0'..='9' | '.' | '+' | '-' | 'e' | 'E'));
    let double = digits(["0x", "0X"], 16)
        .or_else(|| digits(["0o", "0O"], 8))
        .or_else(|| digits(["0b", "0B"], 2))
        .or_else(|| written.then(|| text.parse().ok()).flatten())
        .filter(|double: &f64| double.is_finite())?;
    if double.fract() == 0.0 && double.abs() < 9_007_199_254_740_992.0 {
        return Some(Number::from(double as i64));
    }
    Number::from_f64(double)
}

/// The form's content for the person's answers, by field: the options picked by their values, the words in the field for
/// them, a number as a number, yes or no as true or false. A field with nothing said is left out.
pub fn question_content(
    question: &Question,
    answers: &BTreeMap<String, FieldAnswer>,
) -> QuestionContent {
    let mut content = Map::new();
    let mut put = |key: &str, value: Value| {
        content.insert(key.to_owned(), value);
    };
    for field in &question.fields {
        let Some(said) = answers.get(&field.id) else {
            continue;
        };
        let offered = |value: &&String| field.options.iter().any(|option| option.value == **value);
        let values: Vec<&String> = said.values.iter().filter(offered).collect();
        let first = values.first().copied();
        let words = said.words();
        match field.kind {
            QuestionKind::Boolean => {
                if let Some(first) = first {
                    put(&field.id, Value::Bool(first == "true"));
                }
            }
            QuestionKind::Number => {
                if let Some(number) = number_in(words) {
                    put(&field.id, Value::Number(number));
                }
            }
            QuestionKind::Text => {
                if !words.is_empty() {
                    put(&field.id, Value::from(words));
                }
            }
            QuestionKind::Choice => {
                if let Some(first) = first {
                    let picked = if field.multiple {
                        Value::from_iter(values.iter().map(|value| value.as_str()))
                    } else {
                        Value::from(first.as_str())
                    };
                    put(&field.id, picked);
                }
                if let Some(own) = field.words_field.as_deref().filter(|_| !words.is_empty()) {
                    put(own, Value::from(words));
                }
            }
        }
    }
    content
}

/// What the person said, in words, field by field: for the thread, and for an agent told afterwards.
pub fn said_of(field: &QuestionField, said: &FieldAnswer) -> String {
    let label = |value: &String| {
        let option = field.options.iter().find(|option| option.value == *value)?;
        Some(option.label.as_str())
    };
    let words = Some(said.words()).filter(|words| !words.is_empty());
    let labels = said.values.iter().filter_map(label);
    labels.chain(words).collect::<Vec<_>>().join(", ")
}

/// What the person said, question by question: for an agent told afterwards, and one that takes the thread over.
pub fn answer_words(
    fields: &[QuestionField],
    answers: &BTreeMap<String, FieldAnswer>,
) -> Vec<String> {
    fields
        .iter()
        .map(|field| {
            let words = answers.get(&field.id).map(|said| said_of(field, said));
            match words.filter(|words| !words.is_empty()) {
                Some(words) => format!("{} {words}", field.question),
                None => format!("{} (no answer)", field.question),
            }
        })
        .collect()
}
