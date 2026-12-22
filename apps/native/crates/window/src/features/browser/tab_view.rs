//! A page in a tab of its own, after the projects' (ADR-100; the renderer's `features/browser/route.tsx`): docked there
//! from beside its conversation, with its history and its session, and back beside it when the person says. Once the page is
//! no longer in its tab, closed or back beside, the window goes back to the conversation it came from.
//!
//! Not ported: its comments at the tab's foot, with the comments on a page.

use althar_kit::css::{Module, el};
use gpui_kit::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div};

use super::host::host;
use super::pages::{Origin, Pages, Where};
use crate::navigation::{At, Place, ProjectSearch};
use crate::styles;
use crate::views::Goes;

static STYLES: Module = styles::module("renderer/features/browser/PageTab.module.css");

pub struct PageTabScreen {
    owner: String,
    workspace: String,
    pages: Pages,
    goes: Goes,
    shown: bool,
}

impl PageTabScreen {
    pub fn new(owner: &str, workspace: &str, pages: Pages, goes: Goes) -> PageTabScreen {
        PageTabScreen {
            owner: owner.to_owned(),
            workspace: workspace.to_owned(),
            pages,
            goes,
            shown: false,
        }
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<PageTabScreen>) {
        self.shown = shown;
        self.leaves(cx);
        cx.notify();
    }

    /// Goes back to where the page came from, once it is no longer in its tab; to the home, where that isn't known.
    pub fn leaves(&self, cx: &mut Context<PageTabScreen>) {
        if !self.shown || self.pages.place_of(&self.owner) == Some(Where::Tab) {
            return;
        }
        let at = match self.pages.origin_of(&self.owner) {
            Some(Origin::Task { thread_id, .. }) => At::Thread { thread_id },
            Some(Origin::Project { project_id, .. }) => At::Project {
                project_id,
                search: ProjectSearch {
                    room: Some("talk".into()),
                    section: None,
                    automation: None,
                },
            },
            None => At::Home { chat: None },
        };
        self.goes.go(Place::on(self.workspace.clone(), at), cx);
    }
}

impl Render for PageTabScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<PageTabScreen>) -> impl IntoElement {
        let tabbed = self.pages.place_of(&self.owner) == Some(Where::Tab);
        let pane = host(cx).filter(|_| tabbed);
        let mut page = el(&STYLES, "page");
        if let Some(pane) = pane.and_then(|host| host.tab(&self.owner, cx)) {
            page = page.element(div().size_full().child(pane));
        }
        el(&STYLES, "tab").child(page)
    }
}
