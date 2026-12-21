//! `chrome/ReachLine`: what a task's lead can reach, as one sentence under the task's header: Reads ninemate's branch
//! · runs nothing of it · no network · posts nothing until you do. Each phrase opens what it means, in a sentence or
//! two. The words are the consumer's, since they say what this task can reach.

use althar_kit::{
    ActiveTheme,
    fonts::Family,
    foundations::{Icon, IconName},
    primitives::{InitialFocus, LinkButton, OpenWith, Opening, Popover},
    text::{Line, Type, Typed as _},
    theme::colour,
};
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement, Refineable, RenderOnce, SharedString,
    StyleRefinement, Styled, Window, div, px,
};
use serde::Deserialize;

/// `.reach { font-size: 12.5px }`, which each phrase inherits.
const SIZE: f32 = 12.5;
/// `.phrase { text-underline-offset: 4px }`.
const UNDERLINE_OFFSET: f32 = 4.;
/// The popover's `width={320}`.
const WIDTH: f32 = 320.;

/// One phrase of the sentence, and what it means.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReachPhrase {
    pub id: SharedString,
    /// As the sentence says it: no network.
    pub words: SharedString,
    /// What it means, in a sentence or two.
    pub means: SharedString,
}

/// What a story's JSON gives a reach line.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReachLineProps {
    pub phrases: Vec<ReachPhrase>,
    /// The phrase whose meaning starts open.
    pub default_open: Option<SharedString>,
}

/// What a task's lead can reach, as one sentence, each phrase opening what it means:
/// `ReachLine::new("reach", phrases)`.
#[derive(IntoElement)]
pub struct ReachLine {
    id: ElementId,
    props: ReachLineProps,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl ReachLine {
    pub fn new(id: impl Into<ElementId>, phrases: Vec<ReachPhrase>) -> ReachLine {
        ReachLine {
            id: id.into(),
            props: ReachLineProps {
                phrases,
                default_open: None,
            },
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: ReachLineProps) -> ReachLine {
        self.props = props;
        self
    }

    pub fn default_open(mut self, id: impl Into<SharedString>) -> ReachLine {
        self.props.default_open = Some(id.into());
        self
    }
}

impl Styled for ReachLine {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ReachLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let mut line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(6.))
            .gap_y(px(2.))
            .text_size(px(SIZE))
            .text_color(colour(theme.t_2));
        line.style().refine(&self.style);
        let mut line = line.child(
            Icon::new(IconName::Lock)
                .size(12.)
                .flex_none()
                .mr(px(2.))
                .text_color(colour(theme.t_3)),
        );
        for (index, phrase) in self.props.phrases.into_iter().enumerate() {
            if index > 0 {
                line = line.child(div().text_color(colour(theme.t_4)).child("·"));
            }
            let open = self.props.default_open.as_ref() == Some(&phrase.id);
            line = line.child(self::phrase(
                (self.id.clone(), phrase.id.clone()),
                phrase,
                open,
                cx,
            ));
        }
        line
    }
}

/// A phrase of the sentence, which opens what it means.
fn phrase(id: (ElementId, SharedString), phrase: ReachPhrase, open: bool, cx: &App) -> Popover {
    let theme = cx.theme().tokens;
    let id: ElementId = ElementId::from(id);
    let link = {
        let (id, words) = ((id.clone(), "phrase"), phrase.words.clone());
        // Its own size and ink, underlined as something that opens; open, in the first ink, its line in its words'.
        let (rest, line, open_ink) = (colour(theme.t_2), colour(theme.line_3), colour(theme.t_1));
        OpenWith(Box::new(move |opening: Opening| {
            let shown = opening.expanded == Some(true);
            let mut link = LinkButton::new(id, words)
                .text_size(px(SIZE))
                .underline_offset(UNDERLINE_OFFSET)
                .rest(
                    if shown { open_ink } else { rest },
                    if shown { open_ink } else { line },
                )
                .track_focus(&opening.focus);
            if let Some(popup) = opening.popup {
                link = link.has_popup(popup);
            }
            if let Some(expanded) = opening.expanded {
                link = link.expanded(expanded);
            }
            (link.into_any_element(), true)
        }))
    };
    Popover::new(id, link, phrase.words.clone())
        .width(WIDTH)
        .initial_focus(InitialFocus::Panel)
        .default_open(open)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .type_style(Type::new(600., 13., Line::Times(1.45), Family::Sans))
                        .text_color(colour(theme.t_1))
                        .child(phrase.words),
                )
                .child(
                    div()
                        .type_style(Type::new(400., SIZE, Line::Times(1.5), Family::Sans))
                        .text_color(colour(theme.t_2))
                        .child(phrase.means),
                ),
        )
}

#[cfg(test)]
mod tests {
    use althar_tokens as tokens;
    use gpui_kit::{IntoElement, Role};

    use super::*;
    use crate::offline::harness;

    fn outside() -> Vec<ReachPhrase> {
        let phrase = |id: &str, words: &str, means: &str| ReachPhrase {
            id: id.to_string().into(),
            words: words.to_string().into(),
            means: means.to_string().into(),
        };
        vec![
            phrase(
                "reads",
                "Reads ninemate’s branch",
                "Althar fetched the pull request’s head.",
            ),
            phrase(
                "runs",
                "runs nothing of it",
                "Nothing the pull request brings runs.",
            ),
            phrase(
                "network",
                "no network",
                "The agent has no network, and Althar refuses its fetches.",
            ),
            phrase(
                "posts",
                "posts nothing until you do",
                "It writes a review draft.",
            ),
        ]
    }

    /// `Outside`: each phrase is a button named by its words.
    #[test]
    fn each_phrase_is_a_button() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            ReachLine::new("reach", outside()).into_any_element()
        });
        for phrase in outside() {
            let button = harness::node(cx, Role::Button, &phrase.words);
            assert_eq!(button.node.is_expanded(), Some(false));
        }
    }

    /// `OpensWhatItMeans`: a phrase opens what it means; Escape closes it, and focus goes back to the phrase.
    #[test]
    fn a_phrase_opens_what_it_means() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            ReachLine::new("reach", outside()).into_any_element()
        });
        let network = harness::node(cx, Role::Button, "no network");
        harness::click(harness::middle(&network), cx);
        harness::after(tokens::ENTER, cx);
        let dialog = harness::node(cx, Role::Dialog, "no network");
        assert_eq!(dialog.layer, 1);
        // Its words wrap within the popover's width: read as one.
        let said = harness::texts(cx).join(" ");
        assert!(
            said.contains("The agent has no network, and Althar refuses its fetches"),
            "{said}"
        );
        harness::keys("escape", cx);
        harness::after(tokens::EXIT, cx);
        assert!(
            harness::nodes(cx)
                .iter()
                .all(|node| node.node.role() != Role::Dialog)
        );
        // Focus is back on the phrase: Enter opens it again.
        harness::keys("enter", cx);
        harness::after(tokens::ENTER, cx);
        harness::node(cx, Role::Dialog, "no network");
    }

    /// `OneOpen`: one phrase's meaning open from the start.
    #[test]
    fn one_open_from_the_start() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            ReachLine::new("reach", outside())
                .default_open("runs")
                .into_any_element()
        });
        harness::after(tokens::ENTER, cx);
        let runs = harness::node(cx, Role::Button, "runs nothing of it");
        assert_eq!(runs.node.is_expanded(), Some(true));
        harness::node(cx, Role::Dialog, "runs nothing of it");
    }
}
