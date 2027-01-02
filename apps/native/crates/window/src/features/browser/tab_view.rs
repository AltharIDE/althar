//! A page in a tab of its own, after the projects' (ADR-100; the renderer's `features/browser/route.tsx`): docked there
//! from beside its conversation, with its history and its session, and back beside it when the person says. Once the page is
//! no longer in its tab, closed or back beside, the window goes back to the conversation it came from. The comments on it
//! that wait in that conversation show at the tab's foot, each opening again on the page.

use althar_kit::css::{El, Module, el};
use althar_words::words;
use gpui_kit::{
    Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, Role,
    StatefulInteractiveElement as _, Styled as _, Task, Window, div,
};

use super::host::{host, reopen};
use super::pages::{Origin, Pages, Where};
use crate::navigation::{At, Place, ProjectSearch};
use crate::shared::composer::comments::{CommentOn, Comments, Hearing};
use crate::shared::composer::kit;
use crate::shared::conversation::live_thread::Composing;
use crate::state::Saved;
use crate::styles;
use crate::views::Goes;
use crate::views::live::{Live, scope};

static STYLES: Module = styles::module("renderer/features/browser/PageTab.module.css");

pub struct PageTabScreen {
    owner: String,
    workspace: String,
    pages: Pages,
    goes: Goes,
    shown: bool,
    comments: Comments,
    /// The draft the comments on it wait in; none where the page came from nowhere known.
    draft: Option<String>,
    _hearing: Option<Hearing>,
    _telling: Task<()>,
}

impl PageTabScreen {
    pub fn new(
        owner: &str,
        workspace: &str,
        live: &Entity<Live>,
        saved: &Saved,
        goes: Goes,
        cx: &mut Context<PageTabScreen>,
    ) -> PageTabScreen {
        let (scope, telling) = {
            let live = live.read(cx).workspace().clone();
            scope(&live, cx)
        };
        let comments = Composing::of(saved, &scope).comments;
        let pages = Pages::of(saved);
        let draft = pages.origin_of(owner).map(|origin| match origin {
            Origin::Task { draft, .. } | Origin::Project { draft, .. } => draft,
        });
        let hearing =
            (draft.as_ref()).map(|draft| comments.subscribe(draft, move || scope.changed()));
        PageTabScreen {
            owner: owner.to_owned(),
            workspace: workspace.to_owned(),
            pages,
            goes,
            shown: false,
            comments,
            draft,
            _hearing: hearing,
            _telling: telling,
        }
    }

    /// Whose page it is.
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// The comments on the page, each by its number among all its conversation's: none, and no foot.
    fn foot(&self) -> Option<El> {
        let draft = self.draft.as_ref()?;
        let all = self.comments.comments_of(draft);
        let on_page = all.iter().enumerate();
        let chips: Vec<_> = on_page
            .filter(|(_, comment)| matches!(comment.on, CommentOn::Page(_)))
            .map(|(at, comment)| {
                let (owner, reopened) = (self.owner.clone(), comment.id.clone());
                let (comments, draft, id) =
                    (self.comments.clone(), draft.clone(), comment.id.clone());
                kit::comment(comment, at + 1)
                    .on_open(move |_, cx| reopen(&owner, &reopened, cx))
                    .on_remove(move |_, _| comments.drop_comment(&draft, &id))
            })
            .collect();
        if chips.is_empty() {
            return None;
        }
        let list = div()
            .id("page-comments")
            .role(Role::List)
            .aria_label(words().app.projects.page_tab.comments);
        let foot = el(&STYLES, "comments").on(list);
        Some((chips.into_iter()).fold(foot, |foot, chip| foot.element(chip)))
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
        el(&STYLES, "tab").child(page).children(self.foot())
    }
}
