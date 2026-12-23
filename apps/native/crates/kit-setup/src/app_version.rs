//! `setup/AppVersion`: which Althar this is, at the foot of Settings, and the way to what changed in it: in the
//! window where the app shows it there, else its release notes in the browser. Without either, the version alone.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::safe_href,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{LinkButton, Pressable},
};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/AppVersion/AppVersion.module.css");

/// What a story's JSON gives it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppVersionProps {
    /// As words: 0.1.0.
    pub version: SharedString,
    /// Where its release notes are, in the browser.
    pub notes: Option<SharedString>,
}

type OnNotes = Rc<dyn Fn(&mut Window, &mut App)>;

/// The version, and the way to what is new in it.
#[derive(IntoElement)]
pub struct AppVersion {
    id: ElementId,
    props: AppVersionProps,
    on_notes: Option<OnNotes>,
    style: StyleRefinement,
}

impl AppVersion {
    pub fn new(id: impl Into<ElementId>, props: AppVersionProps) -> AppVersion {
        AppVersion {
            id: id.into(),
            props,
            on_notes: None,
            style: StyleRefinement::default(),
        }
    }

    /// What's new, in the window: where given, it opens there rather than the notes in the browser.
    pub fn on_notes(mut self, on_notes: impl Fn(&mut Window, &mut App) + 'static) -> AppVersion {
        self.on_notes = Some(Rc::new(on_notes));
        self
    }
}

impl Styled for AppVersion {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for AppVersion {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.setup.app_version;
        let AppVersionProps { version, notes } = self.props;
        let id = self.id;
        let href = safe_href(notes.as_deref());
        let tail = if let Some(on_notes) = self.on_notes {
            Some(
                LinkButton::new((id.clone(), "notes"), text.notes)
                    .class(&STYLES, "notes")
                    .on_click(move |_: &ClickEvent, window, cx| on_notes(window, cx))
                    .into_any_element(),
            )
        } else {
            href.map(|href| {
                let (root, pointer) = Pressable {
                    on_click: Some(Rc::new({
                        let href = href.clone();
                        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                            althar_kit::links::open(&href, cx)
                        }
                    })),
                    ..Pressable::new(
                        (id.clone(), "notes").into(),
                        text.notes.into(),
                        forced::take(Kind::new("a")),
                    )
                }
                .build(window, cx);
                el(&STYLES, "notes")
                    .tag("a")
                    .attr("href", href)
                    .attr("target", "_blank")
                    .attr("rel", "noreferrer")
                    .id((id.clone(), "notes"))
                    .pointer(pointer)
                    .on(root)
                    .finish(|link| link.role(Role::Link).observe().into_any_element())
                    .text(text.notes)
                    .glyph(Icon::new(IconName::External).size(11.))
                    .into_any_element()
            })
        };
        el(&STYLES, "version")
            .tag("span")
            .id(id)
            .refine(&self.style)
            .child(El::new().tag("span").text(text.name(&version)))
            .when_some(tail, |version, tail| version.element(tail))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{IntoElement as _, Modifiers, Role};

    use super::{AppVersion, AppVersionProps};
    use crate::harness::{after, app, named, open, painted};

    /// The way to what is new darkens under the pointer, as its class's `:hover` says.
    #[test]
    fn whats_new_darkens_under_the_pointer() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let props = AppVersionProps {
                version: "0.12.0".into(),
                notes: None,
            };
            (AppVersion::new("version", props).on_notes(|_, _| {})).into_any_element()
        });
        let name = althar_words::words().kit.setup.app_version.notes;
        let link = named(cx, Role::Button, name).expect("the way to it");
        let ink = |cx: &mut gpui_kit::VisualTestContext| {
            painted(cx);
            cx.update(|window, _| {
                (althar_kit::observe::painted_text(window).into_iter())
                    .find(|line| line.text == name)
                    .map(|line| line.color)
            })
            .expect("its words")
        };
        let rest = ink(cx);
        cx.simulate_mouse_move(link.bounds.center(), None, Modifiers::none());
        after(Duration::from_secs(1), cx);
        after(Duration::from_secs(1), cx);
        let over = ink(cx);
        assert!(over.l < rest.l, "{over:?} {rest:?}");
    }
}
