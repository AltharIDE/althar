//! What a line of usage says (`outputs/Usage/Usage.tsx`'s `usageFigure` and `usageWhat`), moved down from the outputs
//! area so the composer's context ring says how full a window is as the plan's windows do (`layers.js`): what a task,
//! or the coordinator's day, used of each account its agents ran on (ADR-084), a line each. On a plan, the figure is
//! the share of its week; paid per use, the dollars. A figure that can't be known stays a quiet "—".

use althar_words::{args::KitOutputsUsageByModelModelsItem, types::UsageText, words};
use gpui_kit::SharedString;
use serde::{Deserialize, Deserializer};

use super::brands::Brand;

/// One account's line.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLine {
    pub id: SharedString,
    /// The account as the person knows it: Claude Code Max.
    pub name: SharedString,
    #[serde(default)]
    pub mark: Option<Brand>,
    /// On a plan, the points of its week it took: `Some(None)` where none was read. `None` where it is paid per use.
    #[serde(default, deserialize_with = "present")]
    pub took: Option<Option<f64>>,
    /// Paid per use, the dollars spent; none where neither the agent nor a price said.
    #[serde(default)]
    pub spent: Option<f64>,
    /// Whether the figure is an estimate: a plan's share, or dollars at list prices.
    #[serde(default)]
    pub estimated: bool,
    /// The models that ran on it, by name.
    #[serde(default)]
    pub models: Vec<SharedString>,
    pub tokens: f64,
    /// Its tokens by model, where several ran on it: each model's share said beside its name.
    #[serde(default)]
    pub by_model: Option<Vec<ModelTokens>>,
    /// Why there is no figure, where it can't be known: said on the "—".
    #[serde(default)]
    pub why: Option<SharedString>,
}

/// One model's tokens on an account.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct ModelTokens {
    pub name: SharedString,
    pub tokens: f64,
}

/// A field that is there, even as `null`: `Some(None)`, apart from one left out, `None`.
fn present<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Option<f64>>, D::Error> {
    Option::<f64>::deserialize(from).map(Some)
}

/// The words a line is said in, unless a consumer gives its own.
pub fn usage_text() -> &'static UsageText {
    &words().kit.outputs.usage
}

/// Under a tenth of a point, the figure is a bound already ("< 0.1%"), so it takes no "~" as well.
fn bounded(line: &UsageLine) -> bool {
    matches!(line.took, Some(Some(took)) if took < 0.1)
}

/// A known figure, said as an estimate where it is one: one qualifier at most.
fn said(line: &UsageLine, figure: String, t: &UsageText) -> String {
    if figure != t.unknown && line.estimated && !bounded(line) {
        t.estimate(&figure)
    } else {
        figure
    }
}

fn whole_of(line: &UsageLine, t: &UsageText) -> String {
    match (line.took, line.spent) {
        (Some(None), _) | (None, None) => t.unknown.to_string(),
        (Some(Some(took)), _) => t.of_week(took),
        (None, Some(spent)) => t.dollars(spent),
    }
}

fn brief_of(line: &UsageLine, t: &UsageText) -> String {
    match (line.took, line.spent) {
        (Some(None), _) | (None, None) => t.unknown.to_string(),
        (Some(Some(took)), _) => t.share(took),
        (None, Some(spent)) => t.dollars(spent),
    }
}

/// A line's figure, said whole, for a consumer that lays its lines out itself (the composer's context ring): ~8% of
/// week, or $21.59.
pub fn usage_figure(line: &UsageLine, t: &UsageText) -> String {
    said(line, whole_of(line, t), t)
}

/// The figure alone, for a glance: ~8%, or $21.59.
pub fn usage_glance(line: &UsageLine, t: &UsageText) -> String {
    said(line, brief_of(line, t), t)
}

/// What ran on a line, and its tokens, as its second line says it; the models in `known` left out, as already said
/// nearby.
pub fn usage_what(line: &UsageLine, known: &[&str], t: &UsageText) -> String {
    if let Some(by_model) = line.by_model.as_ref().filter(|by_model| by_model.len() > 1) {
        let models: Vec<KitOutputsUsageByModelModelsItem<'_>> = by_model
            .iter()
            .map(|model| KitOutputsUsageByModelModelsItem {
                name: &model.name,
                tokens: model.tokens,
            })
            .collect();
        return t.by_model(&models);
    }
    let models: Vec<&str> = line
        .models
        .iter()
        .map(|model| model.as_ref())
        .filter(|model| !known.contains(model))
        .collect();
    t.what(&models, line.tokens)
}

#[cfg(test)]
mod tests {
    use super::{UsageLine, usage_figure, usage_glance, usage_text, usage_what};

    fn line(json: &str) -> UsageLine {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn says_a_plan_s_share_of_its_week_and_dollars_paid_per_use() {
        let t = usage_text();
        let plan = line(
            r#"{"id":"a","name":"Max","took":8,"estimated":true,"models":["Opus 5"],"tokens":2400}"#,
        );
        assert_eq!(usage_figure(&plan, t), "~8% of week");
        assert_eq!(usage_glance(&plan, t), "~8%");
        let paid = line(r#"{"id":"b","name":"API","spent":21.587,"models":[],"tokens":0}"#);
        assert_eq!(usage_figure(&paid, t), "$21.59");
    }

    #[test]
    fn a_figure_it_can_t_know_stays_a_dash_with_no_qualifier() {
        let t = usage_text();
        let unread =
            line(r#"{"id":"a","name":"Max","took":null,"estimated":true,"models":[],"tokens":0}"#);
        assert_eq!(usage_figure(&unread, t), t.unknown);
        let unpriced = line(r#"{"id":"b","name":"API","spent":null,"models":[],"tokens":0}"#);
        assert_eq!(usage_figure(&unpriced, t), t.unknown);
    }

    #[test]
    fn a_share_under_a_tenth_of_a_point_is_a_bound_already() {
        let t = usage_text();
        let small =
            line(r#"{"id":"a","name":"Max","took":0.04,"estimated":true,"models":[],"tokens":0}"#);
        assert!(!usage_figure(&small, t).starts_with('~'));
    }

    #[test]
    fn says_what_ran_leaving_out_what_was_said_nearby() {
        let t = usage_text();
        let one = line(r#"{"id":"a","name":"Max","models":["Opus 5","Sonnet 5"],"tokens":2400}"#);
        assert_eq!(
            usage_what(&one, &["Opus 5"], t),
            t.what(&["Sonnet 5"], 2400.)
        );
        let several = line(
            r#"{"id":"a","name":"Max","models":["A","B"],"tokens":3,"byModel":[{"name":"A","tokens":1},{"name":"B","tokens":2}]}"#,
        );
        assert!(usage_what(&several, &[], t).starts_with("A "));
    }
}
