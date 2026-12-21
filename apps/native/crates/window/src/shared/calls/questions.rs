//! An agent's question (DEV-13) between the runtime's terms and the kit's (`shared/calls/questions.ts`): its fields as
//! the parts the kit asks, the person's picks as the answers the runtime takes, and the question in a line for the
//! places that list it.

use althar_contract::{AttentionRequestQuestion, FieldAnswer, QuestionField, QuestionFieldType};
use althar_words::words;
use indexmap::IndexMap;

pub fn question_text() -> althar_words::types::AppConversationQuestions {
    words().app.conversation.questions
}

/// Whether a field takes an answer in the person's own words.
fn takes_words(field: &QuestionField) -> bool {
    matches!(
        field.r#type,
        QuestionFieldType::Text | QuestionFieldType::Number
    ) || field.words_field.is_some()
}

/// An option of a question the kit asks (`QuestionPart.options`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionOption {
    pub id: String,
    pub label: String,
    pub note: Option<String>,
}

/// A field as the kit asks it.
// kit: thread/QuestionPart once ported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionPart {
    pub id: String,
    pub question: String,
    pub header: Option<String>,
    pub options: Vec<QuestionOption>,
    pub multiple: bool,
    pub words: bool,
}

/// The fields an agent asks, as the kit's parts: its options by the values the agent wants back.
pub fn parts_of(fields: &[QuestionField]) -> Vec<QuestionPart> {
    fields
        .iter()
        .map(|field| QuestionPart {
            id: field.id.clone(),
            question: field.question.clone(),
            header: field.header.clone(),
            options: field
                .options
                .iter()
                .map(|option| QuestionOption {
                    id: option.value.clone(),
                    label: option.label.clone(),
                    note: option.note.clone(),
                })
                .collect(),
            multiple: field.multiple,
            words: takes_words(field),
        })
        .collect()
}

/// What the person picked in one field of the kit's question.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct QuestionPick {
    pub option_ids: Vec<String>,
    pub words: Option<String>,
}

/// What the person picked in the kit, by field.
pub type QuestionAnswer = IndexMap<String, QuestionPick>;

/// What the person picked in the kit, as the runtime takes it.
pub fn answers_of(answer: &QuestionAnswer) -> IndexMap<String, FieldAnswer> {
    answer
        .iter()
        .map(|(id, pick)| {
            let said = pick
                .words
                .as_deref()
                .map(str::trim)
                .filter(|said| !said.is_empty())
                .map(str::to_string);
            (
                id.clone(),
                FieldAnswer {
                    values: pick.option_ids.clone(),
                    words: said,
                    ..FieldAnswer::default()
                },
            )
        })
        .collect()
}

/// What the person said, as the runtime kept it, for the kit's answered question.
pub fn picked_of(answers: &IndexMap<String, FieldAnswer>) -> QuestionAnswer {
    answers
        .iter()
        .map(|(id, said)| {
            (
                id.clone(),
                QuestionPick {
                    option_ids: said.values.clone(),
                    words: said.words.clone(),
                },
            )
        })
        .collect()
}

/// Under a question's line in a list, where it asks several at once: how many more wait with the first.
pub fn more_of(fields: &[QuestionField]) -> Option<String> {
    (fields.len() > 1).then(|| question_text().more((fields.len() - 1) as f64))
}

/// The line under a question in a list: why the agent asks, in what it said just before; else who asks and where; else
/// how many more it asks with it.
pub fn brief_of(
    task_title: Option<&str>,
    question: Option<&AttentionRequestQuestion>,
    model_name: &dyn Fn(&str, Option<&str>) -> String,
) -> Option<String> {
    let question = question?;
    if let Some(why) = &question.why {
        return Some(why.clone());
    }
    if let Some(asked_by) = &question.asked_by {
        return Some(question_text().asks(
            &model_name(&asked_by.agent_id, asked_by.model.as_deref()),
            task_title,
        ));
    }
    more_of(&question.fields)
}
