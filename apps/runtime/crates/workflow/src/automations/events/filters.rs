//! What narrows an automation's event, read against what a look found (packages/runtime/src/workflow/tasks/
//! automationFilters.ts): a pull request's title, who opened it and its branches; the checks that failed; a comment and who
//! wrote it; an issue's title and labels. A look asks it as soon as it knows a field, so what the filters leave out costs no
//! more calls to the host.
//!
//! A pattern is the person's, and what it reads is anyone's, so a title could be written to make a careless pattern go back
//! over itself for hours: each gives up after so many steps, which fails the look, saying so.

use althar_connectors::model::ListedChange;
use althar_kit::js;
use althar_kit::js::given::Given;
use serde_json::Value;

/// How much of a text a pattern reads.
const PATTERN_READS: usize = 10_000;

/// A pattern took too long to match.
#[derive(Debug)]
pub(super) struct PatternTooSlow(String);

impl PatternTooSlow {
    pub(super) fn words(&self) -> String {
        format!(
            "The pattern /{}/ takes too long to match. Make it simpler, or use “contains” instead.",
            self.0
        )
    }
}

/// How a value is compared.
#[derive(Debug)]
enum Match {
    Contains,
    Excludes,
    Is,
    IsNot,
    Matches(Given),
}

/// A value, and how it is compared: in any case, whatever is around it.
#[derive(Debug)]
pub(super) struct Compared {
    how: Match,
    value: String,
}

impl Compared {
    pub(super) fn of(how: Option<&str>, value: &str) -> Self {
        let value = js::trim(value);
        let how = match how.unwrap_or("is") {
            "contains" => Match::Contains,
            "excludes" => Match::Excludes,
            "isNot" => Match::IsNot,
            "matches" => Match::Matches(Given::any_case(value)),
            _ => Match::Is,
        };
        let value = match how {
            Match::Matches(_) => value.to_owned(),
            _ => value.to_lowercase(),
        };
        Self { how, value }
    }

    /// Whether it is the value itself, which a search can ask for.
    pub(super) fn is_exact(&self) -> bool {
        matches!(self.how, Match::Is)
    }

    /// Whether it holds of a field's values. A look can match hundreds, so what the person asks is answered between patterns.
    pub(super) async fn holds(&self, values: &[&str]) -> Result<bool, PatternTooSlow> {
        let wanted = self.value.as_str();
        let any_has = || values.iter().any(|one| one.to_lowercase().contains(wanted));
        let any_is = || {
            let mut trimmed = values.iter().map(|one| js::trim(one).to_lowercase());
            trimmed.any(|one| one == wanted)
        };
        Ok(match &self.how {
            Match::Contains => any_has(),
            Match::Excludes => !any_has(),
            Match::Is => any_is(),
            Match::IsNot => !any_is(),
            Match::Matches(pattern) => {
                for value in values {
                    tokio::task::yield_now().await;
                    let slow = |_| PatternTooSlow(self.value.clone());
                    if pattern.test(value, PATTERN_READS).map_err(slow)? {
                        return Ok(true);
                    }
                }
                false
            }
        })
    }
}

/// What a look knows of one thing, by field: what it doesn't say yet is asked again once it does.
pub(super) type Known<'a> = Vec<(&'static str, Vec<&'a str>)>;

/// An event's filters, each by the field it reads.
#[derive(Debug, Default)]
pub(super) struct Filters(Vec<(String, Compared)>);

impl Filters {
    pub(super) fn of(schedule: &Value) -> Self {
        let given = schedule["only"].as_array().into_iter().flatten();
        let read = given.map(|one| {
            let text = |name: &str| one[name].as_str().unwrap_or_default();
            let compared = Compared::of(one["match"].as_str(), text("value"));
            (text("field").to_owned(), compared)
        });
        Self(read.collect())
    }

    /// Those of a listing that pass, as it says them.
    pub(super) async fn passing<'a>(
        &self,
        all: impl Iterator<Item = &'a ListedChange>,
    ) -> Result<Vec<&'a ListedChange>, PatternTooSlow> {
        let mut passed = Vec::new();
        for one in all {
            if self.passes(&of_change(one)).await? {
                passed.push(one);
            }
        }
        Ok(passed)
    }

    /// Whether they read a field, so a look reads it only where they do.
    pub(super) fn reads(&self, field: &str) -> bool {
        self.0.iter().any(|(one, _)| one == field)
    }

    /// Whether what is known of one thing passes every one that reads it.
    pub(super) async fn passes(&self, known: &Known<'_>) -> Result<bool, PatternTooSlow> {
        for (field, compared) in &self.0 {
            let Some((_, values)) = known.iter().find(|(one, _)| one == field) else {
                continue;
            };
            if !compared.holds(values).await? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// What a listing says of a pull request, for the filters.
fn of_change(one: &ListedChange) -> Known<'_> {
    let change = &one.change;
    let author = change.author.iter().map(|author| author.login.as_str());
    vec![
        ("title", vec![change.title.as_str()]),
        ("author", author.collect()),
        ("source", vec![change.source.as_str()]),
        ("target", vec![change.target.as_str()]),
    ]
}
