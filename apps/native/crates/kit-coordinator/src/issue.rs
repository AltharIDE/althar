//! `coordinator/Issue`: an issue, unfurled where its link was pasted. It reads as coming from outside: the tracker's
//! mark and name above the title, its own status and priority below. Linear's card is the one place Linear's colour is
//! used, with a field of squares on its right that moves while the card is pointed at or focused.
//! [`IssueUnread`] is a link the tracker would not let us read; [`IssuePart`] is a task's issue with whether the task
//! does all of it; [`IssueRef`] is the short reference a task's card carries.

use std::rc::Rc;

use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    dom::safe_href,
    foundations::{
        Brand, BrandMark, Icon, IconName,
        vocabulary::{IssuePriority, IssueStatus},
    },
    primitives::{Button, Segmented, SegmentedOption, VisuallyHidden},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    issue_glyphs::{PriorityGlyph, StatusGlyph},
    issue_pixels::Pixels,
};

static STYLES: Module = Module::new("coordinator/Issue/Issue.module.css");

/// A reference to one issue.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueRefProps {
    #[serde(default)]
    pub mark: Option<Brand>,
    pub id: SharedString,
    #[serde(default)]
    pub linear: Option<bool>,
    #[serde(default)]
    pub also: Vec<IssueRefProps>,
}

/// A task's issue, short: its mark and id, and any others it works from too.
#[derive(IntoElement)]
pub struct IssueRef {
    props: IssueRefProps,
}

impl IssueRef {
    pub fn new(props: IssueRefProps) -> IssueRef {
        IssueRef { props }
    }

    /// As an element of the consumer's tree, so its selectors reach it.
    pub fn el(self) -> El {
        let props = self.props;
        let one = |issue: &IssueRefProps| {
            el(&STYLES, "from")
                .tag("span")
                .when_some(issue.mark, |from, mark| {
                    from.child(
                        El::new()
                            .tag("svg")
                            .when(issue.linear == Some(true), |mark| {
                                mark.class(&STYLES, "fromLinear")
                            })
                            .styling(BrandMark::new(mark).size(11.)),
                    )
                })
                .child(el(&STYLES, "fromId").tag("span").text(issue.id.clone()))
        };
        let first = one(&props);
        if props.also.is_empty() {
            return first;
        }
        el(&STYLES, "froms")
            .tag("span")
            .child(first)
            .children(props.also.iter().map(one))
    }
}

impl RenderOnce for IssueRef {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.el()
    }
}

/// Linear's colours and a field of squares, or ink, for any other tracker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IssueTone {
    Linear,
    #[default]
    Plain,
}

/// Its workflow state, in the tracker's words.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct IssueState {
    pub state: IssueStatus,
    pub label: SharedString,
}

/// Its priority, in the tracker's words.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct IssueRank {
    pub level: IssuePriority,
    pub label: SharedString,
}

/// What a story's JSON gives an issue's card.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueProps {
    /// The tracker's mark.
    pub mark: Brand,
    /// The tracker's name: Linear.
    pub source: SharedString,
    /// The issue's key: KES-231.
    pub id: SharedString,
    #[serde(default)]
    pub tone: IssueTone,
    pub title: SharedString,
    /// The issue in the tracker; a link only when it is http or https.
    pub href: String,
    #[serde(default)]
    pub status: Option<IssueState>,
    #[serde(default)]
    pub priority: Option<IssueRank>,
    /// Anything else in a line: due date, team.
    #[serde(default)]
    pub meta: Option<SharedString>,
}

/// The tracker's mark on its tile, and the line naming it and the issue.
fn head(mark: Brand, source: &SharedString, id: &SharedString) -> (El, El) {
    let logo = el(&STYLES, "logo")
        .tag("span")
        .child(El::new().tag("svg").styling(BrandMark::new(mark).size(16.)));
    let top = el(&STYLES, "top")
        .tag("span")
        .child(El::new().tag("b").text(source.clone()))
        .child(el(&STYLES, "id").tag("span").text(id.clone()));
    (logo, top)
}

/// An issue, unfurled.
#[derive(IntoElement)]
pub struct Issue {
    id: ElementId,
    props: IssueProps,
}

impl Issue {
    pub fn new(id: impl Into<ElementId>, props: IssueProps) -> Issue {
        Issue {
            id: id.into(),
            props,
        }
    }

    /// As an element of the consumer's tree, so its selectors reach it (`.tray > .issue`).
    pub fn el(self, window: &mut Window, cx: &mut App) -> El {
        let Issue { id, props } = self;
        let text = &words().kit.coordinator.issue;
        let link = safe_href(Some(&props.href));
        let tone = match props.tone {
            IssueTone::Linear => "linear",
            IssueTone::Plain => "plain",
        };
        let focus = focus_handle(&id, window, cx);
        let (logo, top) = head(props.mark, &props.source, &props.id);
        let mut title = el(&STYLES, "title")
            .attr("dir", "auto")
            .tag("span")
            .text(props.title.clone());
        let opens = text.opens_in(&props.source);
        let opens_said = SharedString::from(opens.clone());
        if link.is_some() {
            title = title.element(VisuallyHidden::new(opens.clone()));
        }
        let mut main = el(&STYLES, "main").tag("span").child(top).child(title);
        if props.status.is_some() || props.priority.is_some() || props.meta.is_some() {
            let glyphed = |glyph: AnyElement, label: SharedString| {
                el(&STYLES, "glyphed")
                    .tag("span")
                    .child(El::new().tag("svg").element(glyph))
                    .text(label)
            };
            main = main.child(
                el(&STYLES, "meta")
                    .tag("span")
                    .when_some(props.status.clone(), |meta, status| {
                        meta.child(glyphed(
                            StatusGlyph::new(status.state).into_any_element(),
                            status.label,
                        ))
                    })
                    .when_some(props.priority.clone(), |meta, priority| {
                        meta.child(glyphed(
                            PriorityGlyph::new(priority.level).into_any_element(),
                            priority.label,
                        ))
                    })
                    .when_some(props.meta.clone(), |meta, said| {
                        meta.child(El::new().tag("span").text(said))
                    }),
            );
        }
        let mut card = el(&STYLES, "issue").maybe_class(&STYLES, tone);
        if props.tone == IssueTone::Linear {
            card = card.child(
                Pixels::new(
                    (id.clone(), "pixels"),
                    link.is_some().then(|| focus.clone()),
                )
                .el(),
            );
        }
        card = card.child(logo).child(main);
        match link {
            None => card.tag("span").class(&STYLES, "still"),
            Some(href) => {
                // Its words, as a link's name is what it holds.
                let said = [
                    Some(&props.source),
                    Some(&props.id),
                    Some(&props.title),
                    Some(&opens_said),
                    props.status.as_ref().map(|status| &status.label),
                    props.priority.as_ref().map(|priority| &priority.label),
                    props.meta.as_ref(),
                ];
                let name = SharedString::from(
                    said.into_iter()
                        .flatten()
                        .map(SharedString::as_ref)
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                card.child(
                    El::new()
                        .tag("svg")
                        .class(&STYLES, "go")
                        .styling(Icon::new(IconName::External).size(12.)),
                )
                .tag("a")
                .id(id.clone())
                .on(div()
                    .id(id)
                    .role(Role::Link)
                    .track_focus(&focus.tab_stop(true))
                    .cursor_pointer()
                    .aria_label(name)
                    .on_click(move |_, _, cx| althar_kit::links::open(&href, cx)))
                .observed()
            }
        }
    }
}

impl RenderOnce for Issue {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.el(window, cx)
    }
}

/// What a story's JSON gives a link the tracker would not let us read.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct IssueUnreadProps {
    pub mark: Brand,
    pub source: SharedString,
    pub id: SharedString,
    /// Why it could not be read.
    pub reason: SharedString,
}

type OnConnect = Rc<dyn Fn(&mut Window, &mut App)>;

/// A link to an issue the tracker would not let us read: what went wrong, and how to fix it.
#[derive(IntoElement)]
pub struct IssueUnread {
    id: ElementId,
    props: IssueUnreadProps,
    on_connect: Option<OnConnect>,
}

impl IssueUnread {
    pub fn new(id: impl Into<ElementId>, props: IssueUnreadProps) -> IssueUnread {
        IssueUnread {
            id: id.into(),
            props,
            on_connect: None,
        }
    }

    /// Connect the tracker. Without it, no button.
    pub fn on_connect(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> IssueUnread {
        self.on_connect = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for IssueUnread {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = &words().kit.coordinator.issue;
        let IssueUnread {
            id,
            props,
            on_connect,
        } = self;
        let (logo, top) = head(props.mark, &props.source, &props.id);
        let main = el(&STYLES, "main")
            .tag("span")
            .child(top)
            .child(el(&STYLES, "title").tag("span").text(text.unread))
            .child(
                el(&STYLES, "meta")
                    .tag("span")
                    .child(El::new().tag("span").text(props.reason)),
            );
        el(&STYLES, "issue unread")
            .tag("span")
            .child(logo)
            .child(main)
            .when_some(on_connect, |card, connect| {
                card.element(
                    Button::new((id, "connect"), text.connect(&props.source))
                        .class(&STYLES, "fix")
                        .on_click(move |_, window, cx| connect(window, cx)),
                )
            })
    }
}

type OnPart = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A task's issue with its foot: whether the task does all of it, so its merge closes it, or only part, so its merge
/// says what landed and leaves it open. The issue's card is drawn in the same frame above the choice.
#[derive(IntoElement)]
pub struct IssuePart {
    id: ElementId,
    issue: SharedString,
    part_of: bool,
    on_change: OnPart,
    card: AnyElement,
}

impl IssuePart {
    pub fn new(
        id: impl Into<ElementId>,
        issue: impl Into<SharedString>,
        part_of: bool,
        on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
        card: impl IntoElement,
    ) -> IssuePart {
        IssuePart {
            id: id.into(),
            issue: issue.into(),
            part_of,
            on_change: Rc::new(on_change),
            card: card.into_any_element(),
        }
    }
}

impl RenderOnce for IssuePart {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = &words().kit.coordinator.issue_part;
        let change = self.on_change;
        let choice = Segmented::new(
            (self.id.clone(), "choice"),
            vec![
                SegmentedOption::new("closes", text.closes),
                SegmentedOption::new("part", text.part),
            ],
            Some(if self.part_of { "part" } else { "closes" }.into()),
        )
        .label(text.label(&self.issue))
        .on_change(move |value, window, cx| change(value.as_ref() == "part", window, cx));
        el(&STYLES, "tray")
            .element(self.card)
            .child(el(&STYLES, "foot").element(choice))
    }
}

#[cfg(test)]
mod tests {
    use althar_kit::{Appearance, Theme};
    use gpui_kit::{AppContext as _, Context, Render, TestAppContext, TestDispatcher};
    use serde_json::json;

    use super::*;

    struct Shown;

    impl Render for Shown {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let props: IssueProps = serde_json::from_value(json!({
                "mark": "github",
                "source": "GitHub",
                "id": "PR #1",
                "title": "Add a retry",
                "href": "https://github.test/kestrel/api/pull/1",
            }))
            .expect("props");
            Issue::new("issue", props)
        }
    }

    /// A link: Tab stops at it, as at any other.
    #[test]
    fn tab_stops_at_it() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        app.update(|cx| {
            gpui_kit::base::init(cx);
            Theme::set(Appearance::Light, cx);
        });
        let (_, cx) = app.add_window_view(|window, cx| {
            let view = cx.new(|_| Shown);
            gpui_kit::base::Root::new(view, window, cx)
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.focus_next(cx));
        assert!(cx.update(|window, cx| window.focused(cx)).is_some());
    }
}
