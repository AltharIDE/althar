//! A tab that isn't a project's: the home's, the settings', Althar's own and a page's. None of them moves.

use althar_kit::{
    css::{El, el},
    forced::{self, Kind},
    primitives::ClickHandler,
};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, Role, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div,
};

use crate::OnPress;

use super::{
    STYLES,
    tab::{Select, close_button, heard_hover, pointed, select},
};

/// The tab, whose class is `project` as a project's is, or `home`.
pub(super) struct Fixed<Glyph> {
    pub id: ElementId,
    pub class: &'static str,
    pub glyph: Glyph,
    pub name: SharedString,
    /// What its button is named: its name, and what waits there.
    pub said: SharedString,
    pub current: bool,
    /// The dot after its name, while something waits there.
    pub dot: Option<El>,
    pub on_click: Option<ClickHandler>,
    pub on_preview: Option<OnPress>,
    /// Its ×: what it is called and does.
    pub close: Option<(SharedString, Option<OnPress>)>,
}

impl<Glyph: IntoElement + Styled + 'static> Fixed<Glyph> {
    /// `dragged`, while a project's tab is.
    pub(super) fn draw(self, dragged: bool, window: &mut Window, cx: &mut App) -> El {
        let part = |what: &'static str| -> ElementId { (self.id.clone(), what).into() };
        let waits = self.dot.is_some();
        let mut button = select(
            Select {
                id: part("select"),
                name: self.said,
                current: self.current,
                on_click: self.on_click,
                on_preview: self.on_preview,
                on_key: None,
                on_down: None,
            },
            window,
            cx,
        )
        .child(el(&STYLES, "logo").tag("svg").styling(self.glyph))
        .child(
            el(&STYLES, "name")
                .attr("dir", "auto")
                .tag("span")
                .text(self.name),
        );
        if let Some(dot) = self.dot {
            button = button.child(dot);
        }
        let (over, hears) = pointed(&self.id, window, cx);
        let forced = forced::take(Kind::new("li")).or(forced::on_control(&self.id));
        let mut tab = el(&STYLES, "tab")
            .class(&STYLES, self.class)
            .tag("li")
            .id(self.id.clone())
            .on(div()
                .id(self.id.clone())
                .role(Role::ListItem)
                .on_hover(hears))
            .observed()
            .child(button);
        if self.current {
            tab = tab.class(&STYLES, "current");
        }
        if let Some((label, on_close)) = self.close {
            tab = tab.child(close_button(
                part("close"),
                label,
                on_close,
                waits.then_some(over || forced.hover),
                dragged,
                window,
                cx,
            ));
        }
        heard_hover(tab, over, forced)
    }
}
