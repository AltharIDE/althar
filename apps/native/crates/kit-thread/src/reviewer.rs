//! `thread/Reviewer/Reviewer`: a reviewer in its own voice, in a task's thread: its verdict in a sentence, then each
//! finding as how much it matters, what in a line, and where. Where the code can show them, each is that line alone,
//! opening the finding there; else its full words follow. Its finding's note in the code is `althar_kit_reads`'
//! `FindingNote`, which the reading parts own.

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, el},
    foundations::vocabulary::Verdict,
    primitives::Pressable,
};
use althar_kit_reads::{
    finding_note::{FindingWeight, finding_head, heavy_weight},
    markdown::Markdown,
};
use althar_words::{types::ReviewerText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/Reviewer/Reviewer.module.css");

/// Something a review found: how much it matters, where, and what.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewerFinding {
    pub id: SharedString,
    pub weight: FindingWeight,
    /// The file and line, where it says: `packages/runtime/src/Runs.ts:770`.
    #[serde(default)]
    pub at: Option<String>,
    /// What is wrong in a line, as the reviewer titled it.
    #[serde(default)]
    pub title: Option<String>,
    /// What is wrong, as markdown.
    pub claim: String,
}

/// What a story's JSON gives a reviewer.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewerProps {
    pub verdict: Verdict,
    pub findings: Vec<ReviewerFinding>,
    /// Its verdict in a sentence first; off where a line over it says it already.
    #[serde(default = "yes")]
    pub said: bool,
}

fn yes() -> bool {
    true
}

/// A file's name without its folders, and its line: `Runs.ts`, `:770`.
pub fn short_at(at: &str) -> (&str, &str) {
    let name = &at[at.rfind('/').map_or(0, |slash| slash + 1)..];
    let line = name
        .rfind(':')
        .filter(|&colon| {
            colon + 1 < name.len() && name[colon + 1..].bytes().all(|b| b.is_ascii_digit())
        })
        .map_or("", |colon| &name[colon..]);
    (&name[..name.len() - line.len()], line)
}

fn weight_of(weight: FindingWeight, t: &ReviewerText) -> &'static str {
    match weight {
        FindingWeight::Blocking => t.weight.blocking,
        FindingWeight::Major => t.weight.major,
        FindingWeight::Minor => t.weight.minor,
        FindingWeight::Nit => t.weight.nit,
    }
}

/// Opens a finding where it is in the code, by where it is in the list.
pub type OnOpen = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A reviewer in its own voice.
#[derive(IntoElement)]
pub struct Reviewer {
    id: ElementId,
    props: ReviewerProps,
    on_open: Option<OnOpen>,
    text: ReviewerText,
}

impl Reviewer {
    pub fn new(id: impl Into<ElementId>, props: ReviewerProps) -> Reviewer {
        Reviewer {
            id: id.into(),
            props,
            on_open: None,
            text: words().kit.thread.reviewer,
        }
    }

    /// Each finding is then a line, its words in the code.
    pub fn on_open(mut self, on: impl Fn(usize, &mut Window, &mut App) + 'static) -> Reviewer {
        self.on_open = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Reviewer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Reviewer {
            id,
            props,
            on_open,
            text: t,
        } = self;
        let child = |what: String| ElementId::NamedChild(Arc::new(id.clone()), what.into());
        let n = props.findings.len();
        let mut root = el(&STYLES, "verdict");
        if props.said {
            let said = match (props.verdict, n) {
                (Verdict::Pass, 0) => t.pass.to_owned(),
                (Verdict::Pass, _) => t.pass_with(n as f64),
                _ => t.changes(n as f64),
            };
            root = root.child(el(&STYLES, "said").tag("p").text(said));
        }
        if n == 0 {
            return root;
        }
        let list = |class: &'static str, what: &str| {
            el(&STYLES, class)
                .tag("ol")
                .on(div().id(child(what.to_owned())).role(Role::List))
                .observed()
        };
        let item = |at: usize| {
            El::new()
                .tag("li")
                .on(div().id(child(format!("item-{at}"))).role(Role::ListItem))
                .observed()
        };
        let weight_class = |weight: FindingWeight| {
            if heavy_weight(weight) {
                "heavy"
            } else {
                "weight"
            }
        };
        match on_open {
            Some(on_open) => {
                let mut lines = list("lines", "lines");
                for (at, finding) in props.findings.iter().enumerate() {
                    let weight = weight_of(finding.weight, &t);
                    let (head, _) = finding_head(finding.title.as_deref(), &finding.claim);
                    let place = finding
                        .at
                        .as_deref()
                        .filter(|place| !place.is_empty())
                        .map(short_at);
                    let name = match place {
                        Some((file, line)) => format!("{weight} {head} {file} {line}"),
                        None => format!("{weight} {head}"),
                    };
                    let press = child(format!("row-{at}"));
                    let on_open = on_open.clone();
                    let (host, pointer) = Pressable {
                        on_click: Some(Rc::new(move |_, window, cx| on_open(at, window, cx))),
                        ..Pressable::new(
                            press.clone(),
                            name.into(),
                            althar_kit::forced::take(althar_kit::forced::Kind::new("button")),
                        )
                    }
                    .build(window, cx);
                    let mut row = el(&STYLES, "row")
                        .tag("button")
                        .id(press)
                        .pointer(pointer)
                        .on(host)
                        .observed()
                        .child(
                            el(&STYLES, weight_class(finding.weight))
                                .tag("span")
                                .text(weight),
                        )
                        .child(el(&STYLES, "head").tag("span").text(head));
                    if let Some((file, line)) = place {
                        row = row.child(
                            el(&STYLES, "short")
                                .tag("code")
                                .attr("title", finding.at.clone().unwrap_or_default())
                                .child(el(&STYLES, "name").tag("span").text(file.to_owned()))
                                .text(line.to_owned()),
                        );
                    }
                    lines = lines.child(item(at).child(row));
                }
                root.child(lines)
            }
            None => {
                let mut findings = list("findings", "findings");
                for (at, finding) in props.findings.iter().enumerate() {
                    let mut place = el(&STYLES, "where").tag("span").child(
                        el(
                            &STYLES,
                            match finding.weight {
                                FindingWeight::Blocking | FindingWeight::Major => "heavy",
                                _ => "weight",
                            },
                        )
                        .tag("span")
                        .text(weight_of(finding.weight, &t)),
                    );
                    if let Some(where_) = finding.at.clone().filter(|place| !place.is_empty()) {
                        place = place.child(el(&STYLES, "at").tag("code").text(where_));
                    }
                    let mut one = item(at).class(&STYLES, "finding").child(place);
                    if let Some(title) = finding.title.clone() {
                        one = one.child(el(&STYLES, "title").tag("p").text(title));
                    }
                    one = one.child(el(&STYLES, "claim").element(Markdown::new(
                        child(format!("claim-{at}")),
                        finding.claim.clone(),
                    )));
                    findings = findings.child(one);
                }
                root.child(findings)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_a_place_to_its_file_and_line() {
        assert_eq!(
            short_at("packages/runtime/src/Runs.ts:770"),
            ("Runs.ts", ":770")
        );
        assert_eq!(short_at("Runs.ts"), ("Runs.ts", ""));
        assert_eq!(short_at("src/a:b.ts"), ("a:b.ts", ""));
    }
}
