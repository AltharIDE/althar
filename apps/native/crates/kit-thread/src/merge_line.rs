//! `thread/MergeLine`: the merge line for a branch, as one card in the thread that stays one card: each pull request
//! in order, its number and title a link, and where it stands. It is drawn again as things change, never posted again.
//! A pull request that needs someone says what is wrong and who settles it under its title. Once every one has merged
//! it folds to a single line.
//!
//! A link out is an `<a>` that opens its address (http or https only, [`safe_href`]) and is read as a link; the
//! web's `text` override (`Partial<MergeLineText>`) is not carried: a consumer that words it differently builds the
//! card from its own words when one needs to.

use althar_kit::{
    css::{El, Module, el},
    dom::{Rhythm, safe_href},
    foundations::{Icon, IconName, merge_line::MergeLineState},
    primitives::LiveDot,
};
use althar_words::{Part, types::MergeLineText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/MergeLine/MergeLine.module.css");

/// One pull request of the line.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeLineRow {
    pub number: u64,
    pub title: SharedString,
    /// Where its pull request is, on its host.
    pub url: SharedString,
    pub state: MergeLineState,
    /// For one that needs someone: what is wrong, and who settles it.
    #[serde(default)]
    pub reason: Option<SharedString>,
}

/// What a story's JSON gives a merge line.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MergeLineProps {
    pub rows: Vec<MergeLineRow>,
    /// The branch they merge into, where it isn't the repository's default.
    pub branch: Option<SharedString>,
    /// What the card is, for a screen reader.
    pub label: Option<SharedString>,
}

/// The merge line of a branch.
#[derive(IntoElement)]
pub struct MergeLine {
    id: ElementId,
    props: MergeLineProps,
    text: MergeLineText,
}

impl MergeLine {
    pub fn new(id: impl Into<ElementId>, props: MergeLineProps) -> MergeLine {
        MergeLine {
            id: id.into(),
            props,
            text: words().kit.thread.merge_line,
        }
    }
}

/// Whether every pull request has merged, which folds the card (an empty line shows nothing).
pub fn all_merged(rows: &[MergeLineRow]) -> bool {
    !rows.is_empty() && rows.iter().all(|row| row.state == MergeLineState::Merged)
}

/// A sentence's parts laid in an element, its words as text and its elements where they fall.
fn parts(into: El, parts: Vec<Part<El>>) -> El {
    parts.into_iter().fold(into, |into, part| match part {
        Part::Words(words) => into.text(words.into_owned()),
        Part::Item(item) => into.child(item),
    })
}

/// The class the row's state adds (`s[row.state]`): only the states the module styles have one.
fn state_class(state: MergeLineState) -> Option<&'static str> {
    match state {
        MergeLineState::Checks => Some("checks"),
        MergeLineState::Merging => Some("merging"),
        MergeLineState::Merged => Some("merged"),
        MergeLineState::SentBack => Some("sentBack"),
        MergeLineState::Conflict => Some("conflict"),
        MergeLineState::Waiting | MergeLineState::Queued => None,
    }
}

impl RenderOnce for MergeLine {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let MergeLine { id, props, text: t } = self;
        let child =
            |what: String| ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.into());
        let section = |class: &'static str| {
            el(&STYLES, class)
                .tag("section")
                .attr("data-rhythm", Rhythm::Card.name())
                .on(div()
                    .id(child("card".to_owned()))
                    .role(Role::Region)
                    .aria_label(props.label.clone().unwrap_or(t.label.into())))
                .observed()
        };
        // A pull request's number, as a link out where its address is http or https.
        // What it holds stands in the link itself (`fill`), as the web's children do.
        let pull = |name: String,
                    url: &SharedString,
                    label: String,
                    fill: Box<dyn FnOnce(El) -> El + '_>| {
            match safe_href(Some(url)) {
                None => fill(El::new().tag("span")),
                Some(href) => el(&STYLES, "link")
                    .tag("a")
                    .attr("href", href.clone())
                    .on(div()
                        .id(child(name))
                        .role(Role::Link)
                        .tab_index(0)
                        .aria_label(format!("{label} {}", t.new_tab))
                        .on_click(move |_, _, cx| althar_kit::links::open(&href, cx)))
                    .observed()
                    // The web's hidden " (opens in a new tab)" is in the name its host says: a link among words
                    // holds words alone, so its words are set in their line.
                    .map(fill),
            }
        };
        let list = |class: &'static str, tag: &'static str, role: Role, name: String| {
            el(&STYLES, class)
                .tag(tag)
                .on(div().id(child(name)).role(role))
                .observed()
        };
        let mono = |branch: &SharedString| el(&STYLES, "mono").tag("span").text(branch.clone());
        if props.rows.is_empty() {
            return El::new();
        }
        if all_merged(&props.rows) {
            let numbers = props.rows.iter().enumerate().fold(
                El::new().tag("span"),
                |numbers, (index, row)| {
                    let number = format!("#{}", row.number);
                    let link = pull(
                        format!("pull-{}", row.number),
                        &row.url,
                        number.clone(),
                        Box::new(|link| link.text(number.clone())),
                    );
                    numbers.child(
                        El::new()
                            .tag("span")
                            .when(index > 0, |span| span.text(t.separator))
                            .child(link),
                    )
                },
            );
            let mut said = parts(el(&STYLES, "foldedText").tag("span"), t.merged(numbers));
            if let Some(branch) = &props.branch {
                said = said.child(parts(
                    el(&STYLES, "branch").tag("span").text(" "),
                    t.into(mono(branch)),
                ));
            }
            return section("folded")
                .child(
                    el(&STYLES, "doneMark").tag("span").child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Check).size(11.)),
                    ),
                )
                .child(said);
        }
        let rows = props.rows.iter().fold(
            list("rows", "ol", Role::List, "rows".to_owned()),
            |rows, row| {
                let mark = match row.state {
                    MergeLineState::Merged => El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Check).size(11.)),
                    MergeLineState::Checks | MergeLineState::Merging => El::new()
                        .element(LiveDot::new(child(format!("dot-{}", row.number))).ping(true)),
                    MergeLineState::SentBack | MergeLineState::Conflict => El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Close).size(11.)),
                    MergeLineState::Waiting | MergeLineState::Queued => {
                        el(&STYLES, "ring").tag("span").attr("aria-hidden", "true")
                    }
                };
                let name = format!(
                    "#{}{}",
                    row.number,
                    match row.title.is_empty() {
                        true => String::new(),
                        false => format!(" {}", row.title),
                    }
                );
                let label = el(&STYLES, "number")
                    .tag("span")
                    .text(format!("#{}", row.number));
                let inside = |link: El| {
                    link.child(label).when(!row.title.is_empty(), |inside| {
                        inside.child(
                            el(&STYLES, "title")
                                .tag("span")
                                .text(format!(" {}", row.title)),
                        )
                    })
                };
                let main = el(&STYLES, "main")
                    .tag("span")
                    .child(pull(
                        format!("pull-{}", row.number),
                        &row.url,
                        name,
                        Box::new(inside),
                    ))
                    .when_some(
                        row.reason.clone().filter(|reason| !reason.is_empty()),
                        |main, reason| main.child(el(&STYLES, "reason").tag("span").text(reason)),
                    );
                let mut item = list("row", "li", Role::ListItem, format!("row-{}", row.number));
                if let Some(class) = state_class(row.state) {
                    item = item.class(&STYLES, class);
                }
                rows.child(
                    item.attr("data-move", row.number.to_string())
                        .child(el(&STYLES, "mark").tag("span").child(mark))
                        .child(main)
                        .child(el(&STYLES, "state").tag("span").text(row.state.text(&t))),
                )
            },
        );
        section("card")
            .when_some(props.branch.clone(), |card, branch| {
                card.child(parts(el(&STYLES, "head").tag("p"), t.into(mono(&branch))))
            })
            .child(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(json: &str) -> Vec<MergeLineRow> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn reads_a_row_as_a_story_gives_it() {
        let rows = rows(
            r#"[{ "number": 773, "title": "T", "state": "sent_back",
                  "url": "https://github.com/kestrel/api/pull/773", "reason": "Checks failed." }]"#,
        );
        assert_eq!(rows[0].state, MergeLineState::SentBack);
        assert_eq!(rows[0].reason.as_deref(), Some("Checks failed."));
    }

    #[test]
    fn folds_only_once_every_one_has_merged() {
        let url = r#""url": "https://x.test/1""#;
        let merged = rows(&format!(
            r#"[{{ "number": 1, "title": "", "state": "merged", {url} }},
                {{ "number": 2, "title": "", "state": "merged", {url} }}]"#
        ));
        assert!(all_merged(&merged));
        let some = rows(&format!(
            r#"[{{ "number": 1, "title": "", "state": "merged", {url} }},
                {{ "number": 2, "title": "", "state": "queued", {url} }}]"#
        ));
        assert!(!all_merged(&some));
        assert!(!all_merged(&[]));
    }

    #[test]
    fn only_the_styled_states_add_a_class() {
        assert_eq!(state_class(MergeLineState::SentBack), Some("sentBack"));
        assert_eq!(state_class(MergeLineState::Queued), None);
        assert_eq!(state_class(MergeLineState::Waiting), None);
    }

    #[test]
    fn the_folded_line_says_merged_around_the_numbers() {
        let t = words().kit.thread.merge_line;
        let said = t.merged("#1, #2");
        assert!(matches!(said.first(), Some(Part::Words(w)) if w.starts_with("Merged")));
        assert!(said.iter().any(|part| matches!(part, Part::Item("#1, #2"))));
    }
}
