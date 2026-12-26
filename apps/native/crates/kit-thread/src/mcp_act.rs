//! `thread/McpAct`: a call to one of the person's MCP servers that acted on the outside world (ADR-097): a review
//! posted, an issue moved, a message sent. It stands out of the folded work as a card of its own, naming the server,
//! what it did, the words it posted, and Open, where its result says where to see it. Reads stay rows of the work, each
//! naming its server too ([`McpServer`]).

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    foundations::{Brand, BrandMark, Icon, IconName},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};

use crate::part::IntoEl;

static STYLES: Module = Module::new("thread/McpAct/McpAct.module.css");

/// A server, as a call names it: its mark where it is a host's or tracker's, else the plug, and its name.
#[derive(IntoElement)]
pub struct McpServer {
    name: SharedString,
    brand: Option<Brand>,
}

impl McpServer {
    pub fn new(name: impl Into<SharedString>) -> McpServer {
        McpServer {
            name: name.into(),
            brand: None,
        }
    }

    pub fn brand(mut self, brand: Brand) -> McpServer {
        self.brand = Some(brand);
        self
    }
}

impl RenderOnce for McpServer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for McpServer {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let mark = match self.brand {
            None => El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Plug).size(11.)),
            Some(brand) => El::new()
                .tag("svg")
                .styling(BrandMark::new(brand).size(11.)),
        };
        el(&STYLES, "server")
            .tag("span")
            .child(mark)
            .text(self.name)
    }
}

/// A call that acted outside.
#[derive(IntoElement)]
pub struct McpAct {
    id: ElementId,
    server: SharedString,
    brand: Option<Brand>,
    did: SharedString,
    words: Option<SharedString>,
    link: Option<SharedString>,
    open: Option<SharedString>,
}

impl McpAct {
    /// `server` did `did`, in a few words: Posted on #612.
    pub fn new(
        id: impl Into<ElementId>,
        server: impl Into<SharedString>,
        did: impl Into<SharedString>,
    ) -> McpAct {
        McpAct {
            id: id.into(),
            server: server.into(),
            brand: None,
            did: did.into(),
            words: None,
            link: None,
            open: None,
        }
    }

    pub fn brand(mut self, brand: Brand) -> McpAct {
        self.brand = Some(brand);
        self
    }

    /// The words it posted, where it posted some.
    pub fn words(mut self, words: impl Into<SharedString>) -> McpAct {
        self.words = Some(words.into());
        self
    }

    /// Where to see what it did.
    pub fn link(mut self, link: impl Into<SharedString>) -> McpAct {
        self.link = Some(link.into());
        self
    }

    /// Open's words.
    pub fn open(mut self, open: impl Into<SharedString>) -> McpAct {
        self.open = Some(open.into());
        self
    }
}

impl RenderOnce for McpAct {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for McpAct {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let open = self
            .open
            .unwrap_or_else(|| words().kit.thread.mcp_act.open.into());
        let mut server = McpServer::new(self.server);
        if let Some(brand) = self.brand {
            server = server.brand(brand);
        }
        let mut head = el(&STYLES, "head")
            .tag("p")
            .child(server.into_el(window, cx))
            .child(el(&STYLES, "did").tag("span").text(self.did));
        if let Some(link) = self.link {
            let link_id: ElementId = (self.id.clone(), "open").into();
            head = head.child(
                el(&STYLES, "open")
                    .tag("a")
                    .attr("href", link.clone())
                    .id(link_id.clone())
                    .on(div()
                        .id(link_id)
                        .role(Role::Link)
                        .tab_index(0)
                        .aria_label(open.clone())
                        .on_click(move |_, _, cx| althar_kit::links::open(&link, cx)))
                    .observed()
                    .text(open),
            );
        }
        let mut card = el(&STYLES, "card")
            .attr("data-rhythm", Rhythm::Card.name())
            .child(head);
        if let Some(words) = self.words {
            card = card.child(el(&STYLES, "words").tag("p").text(words));
        }
        card
    }
}
