//! `thread/Reviewer/FindingNote`: a review's finding where it points, under its line: what is wrong in a line, the
//! reviewer's words under it, and what the lead did.
//!
//! The one you're on comes into view on the web as it is drawn; here the code's scroller brings it (`scrollerOf`
//! has no counterpart in GPUI's tree yet), and a long claim kept shut is cut to its first lines as a block, where the
//! web clamps the lines of its words.

use std::{rc::Rc, sync::LazyLock};

use althar_kit::{
    aria::{Aria, AriaCurrent, AriaExt as _},
    css::{El, Module, el},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::LinkButton,
};
use althar_words::{types::FindingNoteText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use regex::Regex;
use serde::Deserialize;

use crate::markdown::Markdown;

static STYLES: Module = Module::new("thread/Reviewer/FindingNote.module.css");

/// How much a finding matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FindingWeight {
    Blocking,
    Major,
    Minor,
    Nit,
}

/// What became of a finding: open still, fixed by the lead, or kept as it is with the lead's reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotedFindingState {
    Open,
    Fixed,
    SetAside,
}

impl NotedFindingState {
    fn attr(self) -> &'static str {
        match self {
            NotedFindingState::Open => "open",
            NotedFindingState::Fixed => "fixed",
            NotedFindingState::SetAside => "set_aside",
        }
    }
}

/// A review's finding, as a note in the code: how much it matters, what, and what the lead did about it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotedFinding {
    pub id: SharedString,
    pub weight: FindingWeight,
    /// What is wrong in a line, as the reviewer titled it; none from a reviewer that gave none.
    pub title: Option<String>,
    /// What is wrong, in full, as markdown.
    pub claim: String,
    pub state: NotedFindingState,
    /// The lead's words on it: what changed, or why it stays.
    pub reason: Option<String>,
    /// The commit the lead said fixed it.
    pub commit: Option<String>,
}

/// Past this, a claim shows its first lines until opened.
const LONG: usize = 280;

/// A finding's head and body: its title over the whole claim; with none, the claim's first sentence over the rest, so
/// nothing is said twice.
pub fn finding_head(title: Option<&str>, claim: &str) -> (String, String) {
    if let Some(title) = title.filter(|title| !title.trim().is_empty()) {
        return (title.to_owned(), claim.to_owned());
    }
    static SENTENCE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[^\n]*?[.!?](\s|$)").expect("a sentence's pattern"));
    let claim = claim.trim();
    let end = match SENTENCE.captures(claim) {
        Some(found) => &claim[..found.get(0).map_or(0, |m| m.end()) - found[1].len()],
        None => claim.split('\n').next().unwrap_or(claim),
    };
    (end.to_owned(), claim[end.len()..].trim().to_owned())
}

pub fn heavy_weight(weight: FindingWeight) -> bool {
    matches!(weight, FindingWeight::Blocking | FindingWeight::Major)
}

/// What a story's JSON gives a note.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindingNoteProps {
    pub finding: NotedFinding,
    /// The one you're on: shown whole, marked.
    #[serde(default)]
    pub current: bool,
}

/// Makes the finding with this id the one you're on.
pub type OnPick = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// A review's finding where it points, under its line.
#[derive(IntoElement)]
pub struct FindingNote {
    id: ElementId,
    props: FindingNoteProps,
    on_pick: Option<OnPick>,
    text: FindingNoteText,
}

impl FindingNote {
    pub fn new(id: impl Into<ElementId>, props: FindingNoteProps) -> FindingNote {
        FindingNote {
            id: id.into(),
            props,
            on_pick: None,
            text: words().kit.thread.finding_note,
        }
    }

    /// Makes it the one you're on.
    pub fn on_pick(
        mut self,
        on_pick: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> FindingNote {
        self.on_pick = Some(Rc::new(on_pick));
        self
    }

    pub fn text(mut self, text: FindingNoteText) -> FindingNote {
        self.text = text;
        self
    }
}

impl RenderOnce for FindingNote {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let FindingNote {
            id,
            props,
            on_pick,
            text: t,
        } = self;
        let FindingNoteProps { finding, current } = props;
        let (head, body) = finding_head(finding.title.as_deref(), &finding.claim);
        let long = body.encode_utf16().count() > LONG;
        let opened = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), "opened".into()),
            cx,
            |_, _| false,
        );
        let is_open = *opened.read(cx);
        let whole = is_open || current || !long;
        let weight = match finding.weight {
            FindingWeight::Blocking => t.weight.blocking,
            FindingWeight::Major => t.weight.major,
            FindingWeight::Minor => t.weight.minor,
            FindingWeight::Nit => t.weight.nit,
        };
        let child_id = |what: &str| {
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.to_owned().into())
        };
        let mut header = el(&STYLES, "head").tag("header").child(
            el(
                &STYLES,
                if heavy_weight(finding.weight) && finding.state == NotedFindingState::Open {
                    "heavy"
                } else {
                    "weight"
                },
            )
            .tag("span")
            .text(weight),
        );
        header = match (on_pick, current) {
            (Some(on_pick), false) => {
                let picked = finding.id.clone();
                header.child(
                    el(&STYLES, "title pick")
                        .tag("button")
                        .id(child_id("pick"))
                        .on(div()
                            .id(child_id("pick"))
                            .role(Role::Button)
                            .aria_label(SharedString::from(head.clone()))
                            .on_click(move |_, window, cx| on_pick(&picked, window, cx)))
                        .observed()
                        .text(head),
                )
            }
            _ => header.child(el(&STYLES, "title").tag("span").text(head)),
        };
        header = match finding.state {
            NotedFindingState::Fixed => header.child(
                el(&STYLES, "state")
                    .tag("span")
                    .inline(Icon::new(IconName::Check).size(12.))
                    .text(t.fixed),
            ),
            NotedFindingState::SetAside => {
                header.child(el(&STYLES, "state").tag("span").text(t.kept))
            }
            NotedFindingState::Open => header,
        };
        let mut note = el(&STYLES, "note")
            .tag("article")
            .attr("data-current", if current { "true" } else { "false" })
            .attr("data-state", finding.state.attr())
            .when(current, |note| note.attr("aria-current", "true"))
            .on(div().id(id.clone()).role(Role::Article));
        note = if current {
            note.finish(|note| {
                note.aria(Aria {
                    current: Some(AriaCurrent::True),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
        } else {
            note.observed()
        };
        note = note.child(header);
        if !body.is_empty() {
            note = note.child(
                el(&STYLES, if whole { "body" } else { "shut" })
                    // Shut, its first three lines (Markdown's 13 px at 1.6), cut as Chromium's clamp cuts a box of
                    // blocks: at the line, with no "…", where GPUI's clamp would put one in a run of words.
                    .when(!whole, |shut| {
                        shut.style("display", "block")
                            .style("max-height", format!("{}px", 3. * 13. * 1.6))
                    })
                    .element(Markdown::new(child_id("claim"), body)),
            );
        }
        if long && !current {
            let opened = opened.clone();
            // A button sits in its line as wide as its words; a flex row keeps it so where GPUI would stretch it.
            // The line is the note's, which reaches further under its baseline than the button's smaller words do.
            note = note.child(
                El::new()
                    .style("display", "flex")
                    .style("padding-bottom", format!("{}px", under_the_button()))
                    .child(
                        el(&STYLES, "more").styling(
                            LinkButton::new(
                                child_id("more"),
                                if is_open { t.less } else { t.more },
                            )
                            .on_click(move |_, window, cx| {
                                opened.update(cx, |opened, _| *opened = !*opened);
                                window.refresh();
                            }),
                        ),
                    ),
            );
        }
        if finding.state != NotedFindingState::Open
            && (finding.reason.is_some() || finding.commit.is_some())
        {
            let mut answer = el(&STYLES, "answer").tag("p");
            if let Some(reason) = finding.reason {
                answer = answer.text(reason);
            }
            if let Some(commit) = finding.commit {
                let short: String = commit.chars().take(7).collect();
                answer = answer.child(el(&STYLES, "commit").tag("code").text(short));
            }
            note = note.child(answer);
        }
        note
    }
}

/// How much further under the baseline the note's line reaches than the More button in it: the line's strut is the
/// note's 13 px at 1.45, the button's words 12 px at 1.45, and Chromium gives a line's ascent the whole pixels of
/// its half-leading, its descent the rest.
fn under_the_button() -> f32 {
    // Inter's ascent and descent at each size, as Chromium rounds them to pixels.
    let under = |size: f32, ascent: f32, descent: f32| {
        let line = size * 1.45;
        line - (ascent + ((line - (ascent + descent)) / 2.).floor())
    };
    under(13., 13., 3.) - under(12., 12., 3.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_heads_the_whole_claim() {
        let (head, body) = finding_head(Some("Budget spent twice"), "The key is checked late.");
        assert_eq!(head, "Budget spent twice");
        assert_eq!(body, "The key is checked late.");
    }

    #[test]
    fn without_one_the_first_sentence_heads_the_rest() {
        let (head, body) = finding_head(
            None,
            "The key is checked late. So a repeat spends it twice.",
        );
        assert_eq!(head, "The key is checked late.");
        assert_eq!(body, "So a repeat spends it twice.");
        let (head, body) = finding_head(Some("  "), "No stop here\nthen more");
        assert_eq!(
            (head.as_str(), body.as_str()),
            ("No stop here", "then more")
        );
        // a dot inside a word ends nothing
        let (head, _) = finding_head(None, "Uses v1.2 still. Fine.");
        assert_eq!(head, "Uses v1.2 still.");
    }

    #[test]
    fn reads_a_finding_as_the_web_writes_it() {
        let props: FindingNoteProps = serde_json::from_str(
            r#"{ "finding": { "id": "f1", "weight": "major", "title": null, "claim": "x.", "state": "set_aside",
                 "reason": "kept", "commit": null } }"#,
        )
        .unwrap();
        assert_eq!(props.finding.state, NotedFindingState::SetAside);
        assert!(heavy_weight(props.finding.weight));
        assert!(!props.current);
    }
}
