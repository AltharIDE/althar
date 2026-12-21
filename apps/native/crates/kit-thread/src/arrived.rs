//! `thread/Arrived`: something the agent was listening for, arrived from outside: a comment on its pull request, a
//! change to its issue. Written by someone else, so it reads as a quoted note, not as either side of the conversation.

use althar_kit::{
    css::{El, Module, el},
    foundations::{Brand, BrandMark, Icon, IconName},
    observe::ObservePart as _,
};
use althar_words::{Part, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};

use crate::part::IntoEl;

static STYLES: Module = Module::new("thread/Arrived/Arrived.module.css");

/// Fills an element with what the web passes as `children`: its words, and what sits among them.
type Fill = Box<dyn FnOnce(El) -> El>;

#[derive(IntoElement)]
pub struct Arrived {
    id: ElementId,
    from: Option<SharedString>,
    verb: Option<SharedString>,
    place: SharedString,
    at: Option<SharedString>,
    count: Option<u32>,
    mark: Option<Brand>,
    body: Option<Fill>,
    foot: Option<Fill>,
    item: Option<SharedString>,
}

impl Arrived {
    /// `place` says where: PR 1206.
    pub fn new(id: impl Into<ElementId>, place: impl Into<SharedString>) -> Arrived {
        Arrived {
            id: id.into(),
            from: None,
            verb: None,
            place: place.into(),
            at: None,
            count: None,
            mark: None,
            body: None,
            foot: None,
            item: None,
        }
    }

    /// Who wrote it.
    pub fn from(mut self, from: Option<impl Into<SharedString>>) -> Arrived {
        self.from = from.map(Into::into).filter(|from| !from.is_empty());
        self
    }

    /// What they did: commented on, moved, approved.
    pub fn verb(mut self, verb: Option<impl Into<SharedString>>) -> Arrived {
        self.verb = verb.map(Into::into);
        self
    }

    pub fn at(mut self, at: Option<impl Into<SharedString>>) -> Arrived {
        self.at = at.map(Into::into).filter(|at| !at.is_empty());
        self
    }

    /// How many like it this one stands for, where it folds several: 2 shows 2×.
    pub fn count(mut self, count: Option<u32>) -> Arrived {
        self.count = count;
        self
    }

    /// The service it came from. Without one, a generic glyph.
    pub fn mark(mut self, mark: Option<Brand>) -> Arrived {
        self.mark = mark;
        self
    }

    /// What they wrote, as the quote's own children. Without it there is no quote.
    pub fn body(mut self, body: impl FnOnce(El) -> El + 'static) -> Arrived {
        self.body = Some(Box::new(body));
        self
    }

    /// A quiet line under it: what became of it, and what the person can do.
    pub fn foot(mut self, foot: impl FnOnce(El) -> El + 'static) -> Arrived {
        self.foot = Some(Box::new(foot));
        self
    }

    /// The id of the item it shows, which a place in the conversation is found by.
    pub fn item(mut self, item: impl Into<SharedString>) -> Arrived {
        self.item = Some(item.into());
        self
    }
}

impl RenderOnce for Arrived {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for Arrived {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.arrived;
        let did: SharedString = self.verb.unwrap_or_else(|| t.verb.into());
        let label = t.label(self.from.as_deref(), &did, &self.place);
        let line: String = t
            .line(did.to_string(), self.place.to_string())
            .into_iter()
            .map(|part| match part {
                Part::Words(words) => words.to_string(),
                Part::Item(item) => item,
            })
            .collect();
        let glyph = match self.mark {
            Some(brand) => el(&STYLES, "glyph")
                .tag("span")
                .element(BrandMark::new(brand).size(12.)),
            None => el(&STYLES, "glyph")
                .tag("span")
                .element(Icon::new(IconName::Globe).size(12.)),
        };
        let mut head = el(&STYLES, "head").child(glyph);
        if let Some(from) = self.from {
            head = head.child(El::new().tag("b").text(from));
        }
        head = head.child(El::new().tag("span").text(line));
        if let Some(at) = self.at {
            head = head.child(el(&STYLES, "at").tag("span").text(at));
        }
        if let Some(count) = self.count.filter(|count| *count > 1) {
            head = head.child(el(&STYLES, "at").tag("span").text(format!("{count}×")));
        }
        let mut arrived = El::new()
            .tag("article")
            .on(div().id(self.id).role(Role::Article).aria_label(label))
            .observed()
            .child(head);
        if let Some(item) = self.item {
            arrived = arrived.attr("data-item", item);
        }
        if let Some(body) = self.body {
            arrived = arrived.child(body(el(&STYLES, "body").tag("blockquote")));
        }
        if let Some(foot) = self.foot {
            arrived = arrived.child(foot(el(&STYLES, "foot")));
        }
        arrived
    }
}
