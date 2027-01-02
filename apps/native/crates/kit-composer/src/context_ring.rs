//! `composer/ContextRing`: how full the model's context is, as a ring you can read at a glance and ignore otherwise.
//!
//! Its detail, as you point at it or press it, is one large figure with what can be done about it beside it (Clear
//! chat…, which ends the conversation, and Compact, which has the agent sum up what it holds), the bar and the tokens
//! under it, and, quieter still, a line for each account the task or the day used.
//!
//! The ring itself is an SVG circle's stroke on the web, which the CSS engine doesn't draw (`fill`, `stroke`): it is
//! painted here as [`althar_kit::primitives::ring::arc`] does, in the module's colours (`.track`'s `--ring-track`,
//! `.fill`'s `--t-3`), 2.2 px wide on a radius of 6, its ends round.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    aria::{Aria, AriaExt as _, HasPopup},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{
        BrandMark, IconName,
        usage::{UsageLine, usage_figure, usage_text, usage_what},
    },
    observe::Observe as _,
    primitives::{
        ActionButton, ActionSize, Align, ModelInfo, OpenWith, Placement, Popover, Pressable,
        VisuallyHidden, ring,
    },
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled, Window, canvas_again, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

static STYLES: Module = Module::new("composer/ContextRing/ContextRing.module.css");

/// The ring's circle: its radius and its stroke's width, in the 16 px box its SVG draws in.
const R: f32 = 6.;
const STROKE: f32 = 2.2;
const SIDE: f32 = 16.;

/// What the task, or the day, used of each account (ADR-084), for the ring to say under the context.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    /// Whose: Today, This task.
    pub heading: SharedString,
    pub lines: Vec<UsageLine>,
}

/// What a story's JSON gives a ring, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ContextRingProps {
    /// Tokens used, in thousands.
    pub used: f64,
    /// The window, in thousands of tokens.
    pub total: f64,
    /// The model whose window it is: kept out of what the usage lines say ran, as the picker beside the ring names it.
    pub model: Option<ModelInfo>,
    /// Why it is as full as it is, or what happens when it fills.
    pub note: Option<SharedString>,
    pub usage: Option<ContextUsage>,
    /// Whether the detail shows, when the consumer holds it.
    pub open: Option<bool>,
    /// Show the detail from the start, as for a screenshot.
    pub default_open: bool,
    /// A compaction asked for and not yet done: Compact is off, and says so.
    pub compacting: bool,
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// How full the model's context is ([module docs](self)).
#[derive(IntoElement)]
pub struct ContextRing {
    id: ElementId,
    props: ContextRingProps,
    note: Option<AnyElement>,
    on_open_change: Option<OnOpenChange>,
    on_compact: Option<Handler>,
    on_clear: Option<Handler>,
    /// The ring's states as a `States` cell forces them, taken as it is made.
    forced: althar_kit::forced::Forced,
}

impl ContextRing {
    pub fn new(id: impl Into<ElementId>, used: f64, total: f64) -> ContextRing {
        let label = words()
            .kit
            .composer
            .context_ring
            .label((share(used, total) * 100.).round());
        ContextRing {
            id: id.into(),
            forced: forced::take(Kind::new("button").attr("aria-label", &label)),
            props: ContextRingProps {
                used,
                total,
                ..ContextRingProps::default()
            },
            note: None,
            on_open_change: None,
            on_compact: None,
            on_clear: None,
        }
    }

    pub fn props(mut self, props: ContextRingProps) -> ContextRing {
        self.props = props;
        self
    }

    /// A note drawn as the host makes it, in place of the props' words.
    pub fn note(mut self, note: impl IntoElement) -> ContextRing {
        self.note = Some(note.into_any_element());
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> ContextRing {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// Compacts the context: given, Compact is beside the figure, last.
    pub fn on_compact(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ContextRing {
        self.on_compact = Some(Rc::new(on));
        self
    }

    /// Clears the chat: given, Clear chat… is beside the figure, before Compact.
    pub fn on_clear(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ContextRing {
        self.on_clear = Some(Rc::new(on));
        self
    }
}

/// The share of the window used, from 0 to 1.
pub fn share(used: f64, total: f64) -> f64 {
    if total > 0. {
        (used / total).clamp(0., 1.)
    } else {
        0.
    }
}

impl RenderOnce for ContextRing {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.context_ring;
        let p = self.props;
        let pct = share(p.used, p.total);
        let percent = (pct * 100.).round();
        let label: SharedString = t.label(percent).into();
        let theme = cx.theme().tokens;
        let (track, ink) = (colour(theme.ring_track), colour(theme.t_3));
        let id = self.id.clone();

        let trigger = OpenWith(Box::new({
            let id = id.clone();
            let label = label.clone();
            let forced = self.forced;
            move |opening| {
                let expanded = opening.expanded.unwrap_or(false);
                (
                    RingButton {
                        id: (id, "ring").into(),
                        label,
                        expanded,
                        opening_focus: opening.focus,
                        popup: opening.popup,
                        forced,
                        share: pct as f32,
                        track,
                        ink,
                    }
                    .into_any_element(),
                    true,
                )
            }
        }));

        let acts = (self.on_clear.is_some() || self.on_compact.is_some()).then(|| {
            el(&STYLES, "acts")
                .tag("span")
                .when_some(self.on_clear.clone(), |acts, on| {
                    acts.element(
                        ActionButton::new((id.clone(), "clear"), t.clear)
                            .size(ActionSize::Small)
                            .on_click(move |_, window, cx| on(window, cx)),
                    )
                })
                .when_some(self.on_compact.clone(), |acts, on| {
                    acts.element(
                        ActionButton::new(
                            (id.clone(), "compact"),
                            if p.compacting {
                                t.compacting
                            } else {
                                t.compact
                            },
                        )
                        .size(ActionSize::Small)
                        .icon(IconName::Compress)
                        .disabled(p.compacting)
                        .on_click(move |_, window, cx| on(window, cx)),
                    )
                })
        });

        let note = self
            .note
            .or_else(|| p.note.clone().map(|note| note.into_any_element()));
        let known: Vec<&str> = p.model.iter().map(|model| model.name.as_ref()).collect();
        let usage = p
            .usage
            .as_ref()
            .filter(|usage| !usage.lines.is_empty())
            .map(|usage| {
                let text = usage_text();
                el(&STYLES, "usage")
                    .child(el(&STYLES, "whose").tag("span").text(usage.heading.clone()))
                    .child(
                        el(&STYLES, "lines")
                            .tag("ul")
                            .on(div().id((id.clone(), "lines")).role(Role::List))
                            .observed()
                            .children(usage.lines.iter().map(|line| {
                                let more = line
                                    .why
                                    .clone()
                                    .unwrap_or_else(|| usage_what(line, &known, text).into());
                                let said = line
                                    .why
                                    .clone()
                                    .unwrap_or_else(|| t.usage_title(&line.name, &more).into());
                                El::new()
                                    .tag("li")
                                    .attr("title", said.clone())
                                    .on(div()
                                        .id((id.clone(), line.id.clone()))
                                        .role(Role::ListItem)
                                        .aria_label(said))
                                    .observed()
                                    .when_some(line.mark, |li, mark| {
                                        li.child(
                                            El::new()
                                                .tag("svg")
                                                .styling(BrandMark::new(mark).size(12.)),
                                        )
                                    })
                                    .child(
                                        el(&STYLES, "account").tag("span").text(line.name.clone()),
                                    )
                                    .child(
                                        el(&STYLES, "figure")
                                            .tag("b")
                                            .text(usage_figure(line, text)),
                                    )
                                    .element(VisuallyHidden::new(more))
                            })),
                    )
            });

        let card = el(&STYLES, "card")
            .child(
                el(&STYLES, "head")
                    .child(el(&STYLES, "share").tag("span").text(t.share(percent)))
                    .when_some(acts, |head, acts| head.child(acts)),
            )
            .child(
                el(&STYLES, "bar")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .child(
                        El::new()
                            .tag("i")
                            .style("width", format!("{}%", pct * 100.)),
                    ),
            )
            .child(el(&STYLES, "n").tag("span").text(t.amount(p.used, p.total)))
            .when_some(note, |card, note| {
                card.child(el(&STYLES, "note").tag("span").element(note))
            })
            .when_some(usage, |card, usage| card.child(usage));

        let mut popover = Popover::new(id, trigger, t.panel)
            .hover(true)
            .placement(Placement::Above)
            .align(Align::End)
            .width(288.)
            .default_open(p.default_open)
            .child(card);
        if let Some(open) = p.open {
            popover = popover.open(open);
        }
        if let Some(on) = self.on_open_change {
            popover = popover.on_open_change(move |open, window, cx| on(open, window, cx));
        }
        popover
    }
}

/// The ring's own button: `.ring`, with the circle drawn in it.
#[derive(IntoElement)]
struct RingButton {
    id: ElementId,
    label: SharedString,
    expanded: bool,
    opening_focus: gpui_kit::FocusHandle,
    popup: Option<HasPopup>,
    forced: althar_kit::forced::Forced,
    share: f32,
    track: gpui_kit::Hsla,
    ink: gpui_kit::Hsla,
}

impl RenderOnce for RingButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            focus: Some(self.opening_focus),
            expanded: Some(self.expanded),
            ..Pressable::new(self.id.clone(), self.label, self.forced)
        }
        .build(window, cx);
        let popup = self.popup;
        let (share, track, ink) = (self.share, self.track, self.ink);
        el(&STYLES, "ring")
            .tag("button")
            .attr("type", "button")
            .attr(
                "aria-expanded",
                if self.expanded { "true" } else { "false" },
            )
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(move |button| {
                button
                    .aria(Aria {
                        has_popup: popup,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .child(
                El::new().tag("svg").attr("aria-hidden", "true").element(
                    div().size(px(SIDE)).child(
                        canvas_again(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                let centre = ring::middle(bounds, window);
                                ring::arc(centre, R, STROKE, 1., false, track, window);
                                ring::arc(centre, R, STROKE, share, true, ink, window);
                            },
                        )
                        .size_full(),
                    ),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    //! `packages/ui/tests/composer/ContextRing/ContextRing.test.tsx`: the detail leads with the share, its actions
    //! beside it, and a quiet line per account under whose usage it is.

    use althar_kit::foundations::{Brand, usage::UsageLine};
    use gpui_kit::{IntoElement, accesskit::Role};

    use super::*;
    use crate::harness::{app, lines, open, with_role};

    fn opus() -> ModelInfo {
        serde_json::from_value(serde_json::json!({
            "id": "opus", "name": "Claude Opus 5.5", "short": "Opus 5.5", "runtime": "claude-code", "efforts": []
        }))
        .unwrap()
    }

    fn claude(took: f64) -> UsageLine {
        UsageLine {
            id: "cc".into(),
            name: "Claude Code".into(),
            mark: Some(Brand::ClaudeCode),
            took: Some(Some(took)),
            estimated: true,
            models: vec!["Claude Opus 5.5".into()],
            tokens: 2_600_000.,
            ..UsageLine::default()
        }
    }

    fn opened(props: ContextRingProps) -> ContextRingProps {
        ContextRingProps {
            default_open: true,
            ..props
        }
    }

    #[test]
    fn it_leads_with_the_share_and_says_the_tokens_without_the_model() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ContextRing::new("ring", 97.4, 1000.)
                .props(opened(ContextRingProps {
                    used: 97.4,
                    total: 1000.,
                    model: Some(opus()),
                    ..ContextRingProps::default()
                }))
                .into_any_element()
        });
        let painted = lines(cx);
        assert!(painted.iter().any(|line| line == "10%"));
        assert!(painted.iter().any(|line| line == "97.4k of 1M tokens"));
        assert!(!painted.iter().any(|line| line.contains("Opus")));
    }

    #[test]
    fn clear_and_compact_are_beside_the_figure_compact_last_and_off_while_it_compacts() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ContextRing::new("ring", 372., 400.)
                .props(opened(ContextRingProps {
                    used: 372.,
                    total: 400.,
                    compacting: true,
                    ..ContextRingProps::default()
                }))
                .on_clear(|_, _| {})
                .on_compact(|_, _| {})
                .into_any_element()
        });
        let buttons = with_role(Role::Button, cx);
        let names: Vec<_> = buttons
            .iter()
            .filter(|node| node.layer == 1)
            .map(|node| node.node.label().unwrap_or_default().to_string())
            .collect();
        assert_eq!(names, ["Clear chat…", "Compacting…"]);
        assert!(
            buttons
                .iter()
                .find(|node| node.node.label() == Some("Compacting…"))
                .unwrap()
                .node
                .is_disabled()
        );
    }

    #[test]
    fn each_account_is_a_line_under_whose_it_is_named_by_what_ran_on_it() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let zen = UsageLine {
                id: "zen".into(),
                name: "OpenCode".into(),
                mark: Some(Brand::OpenCode),
                spent: Some(1.24),
                models: vec!["Kimi K2.5".into()],
                tokens: 2_100_000.,
                ..UsageLine::default()
            };
            ContextRing::new("ring", 97.4, 1000.)
                .props(opened(ContextRingProps {
                    used: 97.4,
                    total: 1000.,
                    model: Some(opus()),
                    usage: Some(ContextUsage {
                        heading: "Today".into(),
                        lines: vec![claude(0.04), zen],
                    }),
                    ..ContextRingProps::default()
                }))
                .into_any_element()
        });
        assert!(lines(cx).iter().any(|line| line == "Today"));
        assert_eq!(with_role(Role::List, cx).len(), 1);
        let items: Vec<_> = with_role(Role::ListItem, cx)
            .iter()
            .map(|node| node.node.label().unwrap_or_default().to_string())
            .collect();
        assert_eq!(items[0], "Claude Code: 2.6M tokens");
        let painted = lines(cx);
        for words in ["Claude Code", "< 0.1% of week", "OpenCode", "$1.24"] {
            assert!(
                painted.iter().any(|line| line == words),
                "{words} in {painted:?}"
            );
        }
    }

    #[test]
    fn a_figure_that_cant_be_known_says_why() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let go = UsageLine {
                id: "go".into(),
                name: "OpenCode Go".into(),
                took: Some(None),
                why: Some("It doesn’t report its usage.".into()),
                ..UsageLine::default()
            };
            ContextRing::new("ring", 10., 200.)
                .props(opened(ContextRingProps {
                    used: 10.,
                    total: 200.,
                    usage: Some(ContextUsage {
                        heading: "Today".into(),
                        lines: vec![go],
                    }),
                    ..ContextRingProps::default()
                }))
                .into_any_element()
        });
        let item = &with_role(Role::ListItem, cx)[0];
        assert_eq!(item.node.label(), Some("It doesn’t report its usage."));
        assert!(lines(cx).iter().any(|line| line == "—"));
    }

    #[test]
    fn no_usage_part_where_no_account_was_used() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            ContextRing::new("ring", 10., 200.)
                .props(opened(ContextRingProps {
                    used: 10.,
                    total: 200.,
                    usage: Some(ContextUsage {
                        heading: "Today".into(),
                        lines: Vec::new(),
                    }),
                    ..ContextRingProps::default()
                }))
                .into_any_element()
        });
        assert!(!lines(cx).iter().any(|line| line == "Today"));
    }

    #[test]
    fn the_share_is_held_between_none_and_all() {
        assert_eq!(share(500., 400.), 1.);
        assert_eq!(share(-3., 400.), 0.);
        assert_eq!(share(10., 0.), 0.);
    }

    #[test]
    fn a_usage_figure_takes_one_qualifier_at_most() {
        use althar_kit::foundations::usage::{usage_figure, usage_text};
        let t = usage_text();
        assert_eq!(usage_figure(&claude(0.04), t), "< 0.1% of week");
        assert_eq!(usage_figure(&claude(0.4), t), "~0.4% of week");
        assert_eq!(usage_figure(&claude(8.2), t), "~8% of week");
        let exact = UsageLine {
            estimated: false,
            ..claude(0.04)
        };
        assert_eq!(usage_figure(&exact, t), "< 0.1% of week");
    }

    #[test]
    fn a_usage_figure_leaves_out_of_what_ran_the_models_already_said_nearby() {
        use althar_kit::foundations::usage::{usage_text, usage_what};
        let t = usage_text();
        assert_eq!(
            usage_what(&claude(1.), &["Claude Opus 5.5"], t),
            "2.6M tokens"
        );
        assert_eq!(
            usage_what(&claude(1.), &[], t),
            "Claude Opus 5.5 · 2.6M tokens"
        );
    }
}
