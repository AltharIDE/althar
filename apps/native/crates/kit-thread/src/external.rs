//! `thread/External`: things from outside the repository sit in a light outline, one line each, so they read as a
//! different source from the file reads around them without standing up off the page. Several pages read in a row
//! fold into one. Four parts share the outline: [`WebFetch`] (a page), [`WebReads`] (several), [`WebSearch`] and
//! [`McpCall`].
//!
//! A link out is an `<a>` that opens its address where it is http or https ([`safe_href`]); any other address is the
//! same words, not a link. The web's `text` override (`Partial<ExternalText>`) is not carried.

use althar_kit::{
    css::{El, Module, State, el},
    dom::{Rhythm, safe_href},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    primitives::{Caret, Disclosure, DisclosureTrigger, Fold, KeyValues, OpenWith},
};
use althar_words::{types::ExternalText, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/External/External.module.css");

/// The host a reader recognises: no scheme, no www.
pub fn host_of(url: &str) -> String {
    match authority(url) {
        Some(host) => host.strip_prefix("www.").unwrap_or(&host).to_owned(),
        None => {
            let rest = match url.split_once("://") {
                Some((scheme, rest))
                    if !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphabetic()) =>
                {
                    rest
                }
                _ => url,
            };
            rest.split('/').next().unwrap_or(url).to_owned()
        }
    }
}

/// A URL's hostname, as `new URL(url).hostname` gives it (lower case, no user, no port); none where it isn't one.
fn authority(url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let mut chars = scheme.chars();
    if !chars.next()?.is_ascii_alphabetic()
        || !chars.all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next()?;
    let host = match host.strip_prefix('[') {
        Some(_) => host,
        None => host.split(':').next()?,
    };
    (!host.is_empty()).then(|| host.to_lowercase())
}

/// Where a page is on its host, for a page whose title isn't known.
pub fn path_of(url: &str) -> String {
    let Some((_, rest)) = url.trim().split_once("://") else {
        return url.to_owned();
    };
    if authority(url).is_none() {
        return url.to_owned();
    }
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    match rest.find('/') {
        None => host_of(url),
        Some(at) if &rest[at..] == "/" => host_of(url),
        Some(at) => decode_uri(&rest[at..]),
    }
}

/// `decodeURI`: `%XX` sequences that spell UTF-8, except those of the characters a URI reserves.
fn decode_uri(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |i: usize| {
            let pair = bytes.get(i + 1..i + 3)?;
            u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()
        };
        match (bytes[at], hex(at)) {
            (b'%', Some(byte)) if !b";/?:@&=+$,#".contains(&byte) => {
                out.push(byte);
                at += 3;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| path.to_owned())
}

/// The mark before a page: its host's first letter.
fn favicon(host: &str, small: bool) -> El {
    let mut fav = el(&STYLES, "fav").tag("span").attr("aria-hidden", "true");
    if small {
        fav = fav.class(&STYLES, "small");
    }
    fav.text(
        host.chars()
            .next()
            .map(|c| c.to_uppercase().collect::<String>())
            .unwrap_or_default(),
    )
}

/// What an outline is made of, until it is drawn.
struct Outline {
    id: ElementId,
    lead: El,
    kind: SharedString,
    title: El,
    /// What the title says, for the button's name (the web names it by what it holds).
    said: SharedString,
    aside: Option<SharedString>,
    /// What it opens to. Without it, the row is all there is, and doesn't open.
    children: Option<El>,
    default_open: bool,
}

impl Outline {
    /// The row's parts: lead, kind, title, aside.
    fn row(row: El, lead: El, kind: SharedString, title: El, aside: Option<SharedString>) -> El {
        row.child(lead)
            .child(el(&STYLES, "kind").tag("span").text(kind))
            .child(title)
            .when_some(aside, |row, aside| {
                row.child(el(&STYLES, "aside").tag("span").text(aside))
            })
    }

    fn draw(self) -> El {
        let Outline {
            id,
            lead,
            kind,
            title,
            said,
            aside,
            children,
            default_open,
        } = self;
        let name = [Some(kind.as_ref()), Some(said.as_ref()), aside.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let ext = el(&STYLES, "ext").attr("data-rhythm", Rhythm::External.name());
        let Some(children) = children else {
            return ext.child(Outline::row(
                el(&STYLES, "row plain"),
                lead,
                kind,
                title,
                aside,
            ));
        };
        let child = |what: &str| {
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.to_owned().into())
        };
        let press = child("press");
        // what a story forces on it, taken as it is made: its wash eases in as under the pointer
        let forced = forced::take(Kind::new("button"));
        let trigger = OpenWith(Box::new(move |opening| {
            let mut host = div()
                .id(press.clone())
                .role(Role::Button)
                .aria_label(SharedString::from(name))
                .track_focus(&opening.focus);
            if let Some(expanded) = opening.expanded {
                host = host.aria_expanded(expanded);
            }
            let row = Outline::row(el(&STYLES, "row").tag("button"), lead, kind, title, aside)
                .element(Caret::new());
            let row = row
                .when(forced.hover, |row| row.state(State::Hover, true))
                .when(forced.pressed, |row| row.state(State::Active, true))
                .when(forced.focus_visible, |row| {
                    row.state(State::FocusVisible, true)
                });
            (row.id(press).on(host).observed().into_any_element(), true)
        }));
        ext.element(
            Disclosure::new(child("disclosure"))
                .default_open(default_open)
                .child(div().flex().child(DisclosureTrigger::new(trigger)))
                .child(Fold::new().bleed(false).child(children)),
        )
    }
}

/// A link out, where the address is http or https; otherwise the same words, not a link.
fn new_tab(
    id: ElementId,
    href: Option<&str>,
    class: &'static str,
    label: String,
    inside: impl FnOnce(El) -> El,
    t: &ExternalText,
) -> El {
    let still = el(&STYLES, class).tag("span");
    // The web's hidden " (opens in a new tab)" is in the name the link's host says: the link holds its words alone, so
    // one among words is set in their line.
    match safe_href(href) {
        None => inside(still.class(&STYLES, "still")),
        Some(href) => inside(
            el(&STYLES, class)
                .tag("a")
                .on(div()
                    .id(id)
                    .role(Role::Link)
                    .tab_index(0)
                    .aria_label(format!("{label} {}", t.new_tab))
                    .on_click(move |_, _, cx| althar_kit::links::open(&href, cx)))
                .observed(),
        ),
    }
}

/// The list a body of results is.
fn list(id: &ElementId) -> El {
    el(&STYLES, "list")
        .tag("ul")
        .on(div().id(named(id, "list".into())).role(Role::List))
        .observed()
}

fn named(id: &ElementId, what: String) -> ElementId {
    ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.into())
}

/// A page read.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebFetchProps {
    /// The page's title. Without one, where it is: its address, without the host the row names beside it.
    pub title: Option<SharedString>,
    pub url: SharedString,
    /// The part of the page it used, where it is known.
    pub excerpt: Option<SharedString>,
    pub default_open: bool,
}

/// A page the agent read.
#[derive(IntoElement)]
pub struct WebFetch {
    id: ElementId,
    props: WebFetchProps,
    text: ExternalText,
}

impl WebFetch {
    pub fn new(id: impl Into<ElementId>, props: WebFetchProps) -> WebFetch {
        WebFetch {
            id: id.into(),
            props,
            text: words().kit.thread.external,
        }
    }
}

impl RenderOnce for WebFetch {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let WebFetch { id, props, text: t } = self;
        let host = host_of(&props.url);
        let mono = props.title.is_none();
        let title = props
            .title
            .clone()
            .unwrap_or_else(|| path_of(&props.url).into());
        let mut body = el(&STYLES, "body");
        if let Some(excerpt) = props.excerpt.clone() {
            body = body.child(el(&STYLES, "quote").tag("blockquote").text(excerpt));
        }
        let safe = safe_href(Some(&props.url)).is_some();
        let shown = props
            .url
            .strip_prefix("https://")
            .or_else(|| props.url.strip_prefix("http://"))
            .unwrap_or(&props.url)
            .to_owned();
        body = body.child(new_tab(
            named(&id, "link".into()),
            Some(&props.url),
            "link",
            shown.clone(),
            |link| {
                link.text(shown).when(safe, |link| {
                    link.child(El::new().tag("span").attr("aria-hidden", "true").text(" ↗"))
                })
            },
            &t,
        ));
        Outline {
            id,
            lead: favicon(&host, false),
            kind: t.read.into(),
            said: title.clone(),
            title: el(&STYLES, "title")
                .tag("span")
                .when(mono, |title| title.class(&STYLES, "mono"))
                .text(title),
            aside: Some(host.into()),
            children: Some(body),
            default_open: props.default_open,
        }
        .draw()
    }
}

/// A page of several.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct WebPage {
    pub title: SharedString,
    pub url: SharedString,
}

/// What a story's JSON gives several pages.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebReadsProps {
    pub pages: Vec<WebPage>,
    pub default_open: bool,
}

/// Several pages read in a row, folded into one.
#[derive(IntoElement)]
pub struct WebReads {
    id: ElementId,
    props: WebReadsProps,
    text: ExternalText,
}

impl WebReads {
    pub fn new(id: impl Into<ElementId>, props: WebReadsProps) -> WebReads {
        WebReads {
            id: id.into(),
            props,
            text: words().kit.thread.external,
        }
    }
}

/// The hosts of some pages, each once, in order.
fn hosts_of<'a>(urls: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for url in urls {
        let host = host_of(url);
        if !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    hosts
}

/// What a result line is: a link to where it is, its mark, its title and its host.
fn result(
    id: ElementId,
    url: Option<&str>,
    title: &SharedString,
    host: &str,
    t: &ExternalText,
) -> El {
    let item = El::new()
        .tag("li")
        .on(div().id((id.clone(), "item")).role(Role::ListItem))
        .observed();
    item.child(new_tab(
        id,
        url,
        "result",
        format!("{title} {host}"),
        |link| {
            link.child(favicon(host, true))
                .child(el(&STYLES, "resultTitle").tag("span").text(title.clone()))
                .child(el(&STYLES, "aside").tag("span").text(host.to_owned()))
        },
        t,
    ))
}

impl RenderOnce for WebReads {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let WebReads { id, props, text: t } = self;
        let hosts = hosts_of(props.pages.iter().map(|page| page.url.as_ref()));
        let mut aside = t.hosts(&hosts.iter().take(2).map(String::as_str).collect::<Vec<_>>());
        if hosts.len() > 2 {
            aside = format!("{aside} {}", t.more((hosts.len() - 2) as f64));
        }
        let list = props
            .pages
            .iter()
            .enumerate()
            .fold(list(&id), |list, (at, page)| {
                list.child(result(
                    named(&id, format!("page-{at}")),
                    Some(&page.url),
                    &page.title,
                    &host_of(&page.url),
                    &t,
                ))
            });
        Outline {
            id,
            lead: hosts
                .iter()
                .take(3)
                .fold(el(&STYLES, "stack").tag("span"), |stack, host| {
                    stack.child(favicon(host, false))
                }),
            kind: t.read.into(),
            said: t.pages(props.pages.len() as f64).into(),
            title: el(&STYLES, "title")
                .tag("span")
                .text(t.pages(props.pages.len() as f64)),
            aside: Some(aside.into()),
            children: Some(list),
            default_open: props.default_open,
        }
        .draw()
    }
}

/// One result of a search.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SearchResult {
    pub title: SharedString,
    pub host: SharedString,
    /// Where it is. Without one, the result is shown but does not open.
    pub url: Option<SharedString>,
}

/// What a story's JSON gives a search.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebSearchProps {
    pub query: SharedString,
    /// What it found, where it is known. Without them, the row says only what was searched for, and doesn't open.
    pub results: Option<Vec<SearchResult>>,
    pub default_open: bool,
}

/// A search of the web.
#[derive(IntoElement)]
pub struct WebSearch {
    id: ElementId,
    props: WebSearchProps,
    text: ExternalText,
}

impl WebSearch {
    pub fn new(id: impl Into<ElementId>, props: WebSearchProps) -> WebSearch {
        WebSearch {
            id: id.into(),
            props,
            text: words().kit.thread.external,
        }
    }
}

impl RenderOnce for WebSearch {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let WebSearch { id, props, text: t } = self;
        let list = props.results.as_ref().map(|results| {
            results
                .iter()
                .enumerate()
                .fold(list(&id), |list, (at, found)| {
                    list.child(result(
                        named(&id, format!("result-{at}")),
                        found.url.as_deref(),
                        &found.title,
                        &found.host,
                        &t,
                    ))
                })
        });
        Outline {
            aside: props
                .results
                .as_ref()
                .map(|results| t.results(results.len() as f64).into()),
            id,
            lead: el(&STYLES, "fav icon").tag("span").child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Search).size(11.)),
            ),
            kind: t.searched.into(),
            said: props.query.clone(),
            title: el(&STYLES, "title").tag("span").text(props.query.clone()),
            children: list,
            default_open: props.default_open,
        }
        .draw()
    }
}

/// What an MCP call brought back.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct McpResult {
    pub summary: SharedString,
    pub fields: Vec<(SharedString, SharedString)>,
}

/// What a story's JSON gives an MCP call.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct McpCallProps {
    pub server: SharedString,
    pub tool: SharedString,
    pub args: SharedString,
    pub result: McpResult,
    pub default_open: bool,
}

/// An MCP call names the server first, then the tool, in the same outline.
#[derive(IntoElement)]
pub struct McpCall {
    id: ElementId,
    props: McpCallProps,
}

impl McpCall {
    pub fn new(id: impl Into<ElementId>, props: McpCallProps) -> McpCall {
        McpCall {
            id: id.into(),
            props,
        }
    }
}

impl RenderOnce for McpCall {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let McpCall { id, props } = self;
        let fields: Vec<(SharedString, AnyElement)> = props
            .result
            .fields
            .iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    El::new().tag("span").text(value.clone()).into_any_element(),
                )
            })
            .collect();
        Outline {
            id,
            lead: el(&STYLES, "fav icon").tag("span").child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Plug).size(11.)),
            ),
            kind: props.server.clone(),
            said: format!("{}({})", props.tool, props.args).into(),
            title: el(&STYLES, "title mono")
                .tag("span")
                .text(props.tool.clone())
                .child(
                    el(&STYLES, "args")
                        .tag("span")
                        .text(format!("({})", props.args)),
                ),
            aside: Some(props.result.summary.clone()),
            children: Some(el(&STYLES, "body").element(KeyValues::new(fields))),
            default_open: props.default_open,
        }
        .draw()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_host_without_scheme_or_www() {
        assert_eq!(
            host_of("https://www.rfc-editor.org/rfc/rfc9110"),
            "rfc-editor.org"
        );
        assert_eq!(
            host_of("https://Docs.Stripe.com:8080/x?y#z"),
            "docs.stripe.com"
        );
        assert_eq!(host_of("not a url/with/path"), "not a url");
    }

    #[test]
    fn names_a_page_by_its_path_beside_its_host() {
        assert_eq!(
            path_of("https://effect.website/docs/schema"),
            "/docs/schema"
        );
        assert_eq!(path_of("https://effect.website"), "effect.website");
        assert_eq!(path_of("https://effect.website/"), "effect.website");
        assert_eq!(path_of("https://x.test/a%20b?q=1"), "/a b");
        assert_eq!(path_of("nowhere"), "nowhere");
    }

    #[test]
    fn counts_each_host_once() {
        let hosts = hosts_of([
            "https://a.test/1",
            "https://www.a.test/2",
            "https://b.test/3",
        ]);
        assert_eq!(hosts, ["a.test", "b.test"]);
    }

    #[test]
    fn says_how_many_a_search_found() {
        let t = words().kit.thread.external;
        assert_eq!(t.results(1.), "1 results");
    }

    #[test]
    fn a_search_is_known_by_its_results_or_not() {
        let bare: WebSearchProps = serde_json::from_str(r#"{ "query": "acp" }"#).unwrap();
        assert!(bare.results.is_none());
        let found: WebSearchProps = serde_json::from_str(
            r#"{ "query": "acp", "results": [{ "title": "T", "host": "h.test" }] }"#,
        )
        .unwrap();
        assert_eq!(found.results.unwrap().len(), 1);
    }

    #[test]
    fn reads_a_calls_fields_as_pairs() {
        let call: McpCallProps = serde_json::from_str(
            r#"{ "server": "Linear", "tool": "get_issue", "args": "\"KES-212\"",
                 "result": { "summary": "s", "fields": [["Status", "In progress"]] } }"#,
        )
        .unwrap();
        assert_eq!(call.result.fields[0].1, "In progress");
    }

    // `packages/ui/tests/thread/External/External.test.tsx`: what comes from outside, as far as it is known.
    mod drawn {
        use gpui_kit::{VisualTestContext, accesskit::Role};

        use super::*;
        use crate::flow_test::{after, app, names, open, says, texts};

        /// The row pressed, and opened.
        fn press_row(cx: &mut VisualTestContext) {
            let row = names(Role::Button, cx).remove(0);
            crate::flow_test::press(Role::Button, &row, cx);
            after(std::time::Duration::from_millis(400), cx);
        }

        #[test]
        fn a_search_says_what_was_searched_for_and_does_not_open() {
            let mut app = app();
            let cx = open(&mut app, |_, _| {
                let props = WebSearchProps {
                    query: "acp compaction".into(),
                    ..WebSearchProps::default()
                };
                WebSearch::new("search", props).into_any_element()
            });
            assert!(says("acp compaction", cx));
            assert!(names(Role::Button, cx).is_empty());
            assert!(!says("results", cx));
        }

        #[test]
        fn a_search_says_how_many_it_found_and_opens_to_them() {
            let mut app = app();
            let cx = open(&mut app, |_, _| {
                let props = WebSearchProps {
                    query: "acp".into(),
                    results: Some(vec![SearchResult {
                        title: "Agent Client Protocol".into(),
                        host: "agentclientprotocol.com".into(),
                        ..SearchResult::default()
                    }]),
                    ..WebSearchProps::default()
                };
                WebSearch::new("search", props).into_any_element()
            });
            assert!(says("1 results", cx));
            assert!(!says("Agent Client Protocol", cx));
            press_row(cx);
            assert!(says("Agent Client Protocol", cx));
        }

        fn page(url: &'static str) -> WebFetch {
            let props = WebFetchProps {
                url: url.into(),
                ..WebFetchProps::default()
            };
            WebFetch::new("page", props)
        }

        #[test]
        fn a_page_is_named_by_its_path_beside_its_host_and_opens_to_the_link_out() {
            let mut app = app();
            let cx = open(&mut app, |_, _| {
                page("https://effect.website/docs/schema").into_any_element()
            });
            assert!(says("/docs/schema", cx) && says("effect.website", cx));
            press_row(cx);
            assert_eq!(names(Role::Link, cx).len(), 1);
            assert!(says("effect.website/docs/schema", cx), "{:?}", texts(cx));
        }

        #[test]
        fn a_page_is_named_by_its_host_where_it_is_the_hosts_front_page() {
            let mut app = app();
            let cx = open(&mut app, |_, _| {
                page("https://effect.website").into_any_element()
            });
            let said = texts(cx);
            let hosts = said.iter().filter(|line| *line == "effect.website").count();
            assert_eq!(hosts, 2, "{said:?}");
        }

        #[test]
        fn a_sub_agent_without_its_model_shows_what_it_was_asked_and_how_far_it_is() {
            use althar_kit::foundations::vocabulary::ToolState;

            use crate::sub_agents::{SubAgent, SubAgents};

            let mut app = app();
            let cx = open(&mut app, |_, _| {
                let list = vec![SubAgent {
                    id: "a".into(),
                    label: "Find the readers".into(),
                    state: ToolState::Running,
                    meta: "Explore · 2 calls".into(),
                    model: None,
                    calls: Vec::new(),
                }];
                SubAgents::new("agents", list).into_any_element()
            });
            assert!(says("Explore · 2 calls", cx));
            // Said after its words, a box of its own, as Chromium names it.
            let names = names(Role::Button, cx);
            assert!(
                names
                    .iter()
                    .any(|name| name.starts_with("Find the readers , running")),
                "{names:?}"
            );
        }
    }
}
