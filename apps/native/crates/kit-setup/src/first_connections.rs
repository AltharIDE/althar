//! `setup/FirstConnections`: a new project's first word, in its empty conversation, while what its tasks will need
//! later isn't connected: a code host, for pull requests, and a tracker, for issues. Tasks start without either.
//!
//! Where the project's code is, read from its repositories, its host is one row with its place on it and Connect.
//! Where the code names no host, every host waits behind one Connect, in a menu with their marks; the trackers always
//! do, however many there are, so the card stays two rows. With a host connected, it asks only for a tracker. A walk
//! in opens in the card, in place of its rows, from the same left edge as its head, and × puts the card away. As it
//! goes from its rows to a walk, and from one step of the walk to the next, the card's height glides to what it holds
//! ([`size_motion`]).

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    foundations::{Brand, BrandMark, Icon, IconName},
    motion::size_motion::size_motion,
    observe::ObservePart as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, Heading, HeadingLevel, IconButton,
        IconButtonSize, Menu, MenuItem, Path,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::said::Said;

static STYLES: Module = Module::new("setup/FirstConnections/FirstConnections.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Chosen = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// A code host or a tracker, as the card offers it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirstConnectionsService {
    /// The service: github, linear.
    pub id: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
}

/// Where the project's code is, on a host not connected yet: the host, and the place there.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirstConnectionsHost {
    pub service: FirstConnectionsService,
    #[serde(default, rename = "where")]
    pub place: Option<SharedString>,
}

/// A host, connected, whose sign-in may not push to these of its repositories.
pub struct FirstConnectionsCantPush {
    /// Which row it is: a connection and its repositories with one remedy.
    pub id: SharedString,
    pub service: FirstConnectionsService,
    pub names: Vec<SharedString>,
    pub why: SharedString,
    /// Connect again, for this row's own connection.
    pub on_connect_again: Option<Then>,
}

/// A row of its own, before the services: what the project needs that isn't a service, such as git.
pub struct FirstConnectionsRow {
    pub id: SharedString,
    /// In the marks' column.
    pub mark: AnyElement,
    pub name: SharedString,
    /// Where it stands: Not a repository yet; main, 1 commit.
    pub note: Option<Said>,
    /// Its press, or a tick once it's done.
    pub end: Option<AnyElement>,
}

/// What a new project's tasks will need later, to connect now or not: its code host, and a tracker.
#[derive(IntoElement)]
pub struct FirstConnections {
    id: ElementId,
    cant_push: Vec<FirstConnectionsCantPush>,
    host: Option<FirstConnectionsHost>,
    hosts: Vec<FirstConnectionsService>,
    trackers: Vec<FirstConnectionsService>,
    rows: Vec<FirstConnectionsRow>,
    on_connect: Option<Chosen>,
    on_hide: Option<Then>,
    walk: Option<AnyElement>,
    style: StyleRefinement,
}

impl FirstConnections {
    pub fn new(id: impl Into<ElementId>) -> FirstConnections {
        FirstConnections {
            id: id.into(),
            cant_push: Vec::new(),
            host: None,
            hosts: Vec::new(),
            trackers: Vec::new(),
            rows: Vec::new(),
            on_connect: None,
            on_hide: None,
            walk: None,
            style: StyleRefinement::default(),
        }
    }

    /// Its hosts, connected, but whose sign-ins may not push to these of its repositories: a row for each connection
    /// and remedy, with why in a line, and Connect again for that connection.
    pub fn cant_push(mut self, cant_push: Vec<FirstConnectionsCantPush>) -> FirstConnections {
        self.cant_push = cant_push;
        self
    }

    pub fn host(mut self, host: FirstConnectionsHost) -> FirstConnections {
        self.host = Some(host);
        self
    }

    /// The code hosts to choose from, where the project's code names none and none is connected.
    pub fn hosts(mut self, hosts: Vec<FirstConnectionsService>) -> FirstConnections {
        self.hosts = hosts;
        self
    }

    /// The trackers, while none is connected.
    pub fn trackers(mut self, trackers: Vec<FirstConnectionsService>) -> FirstConnections {
        self.trackers = trackers;
        self
    }

    /// Rows of its own, first.
    pub fn rows(mut self, rows: Vec<FirstConnectionsRow>) -> FirstConnections {
        self.rows = rows;
        self
    }

    /// Opens a service's walk in.
    pub fn on_connect(
        mut self,
        on_connect: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> FirstConnections {
        self.on_connect = Some(Rc::new(on_connect));
        self
    }

    /// Puts the card away.
    pub fn on_hide(
        mut self,
        on_hide: impl Fn(&mut Window, &mut App) + 'static,
    ) -> FirstConnections {
        self.on_hide = Some(Rc::new(on_hide));
        self
    }

    /// A walk in, open: it takes the rows' place, from the card's left edge (`ConnectCard`'s `align: Start`).
    pub fn walk(mut self, walk: impl IntoElement) -> FirstConnections {
        self.walk = Some(walk.into_any_element());
        self
    }
}

impl Styled for FirstConnections {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn sub(id: &ElementId, name: impl Into<SharedString>) -> ElementId {
    (id.clone(), name.into()).into()
}

/// `<Mark>`: the service's mark, or a plug.
fn mark(service: &FirstConnectionsService, size: f32) -> El {
    match service.brand {
        Some(brand) => El::new()
            .tag("svg")
            .styling(BrandMark::new(brand).size(size)),
        None => El::new()
            .tag("svg")
            .styling(Icon::new(IconName::Plug).size(size)),
    }
}

/// A kind of service as one row: their marks side by side, its name, their names, and Connect opening a menu of
/// them.
fn behind(
    id: &ElementId,
    label: &'static str,
    name: &'static str,
    services: &[FirstConnectionsService],
    on_connect: &Option<Chosen>,
    quiet: bool,
) -> El {
    let t = &words().kit.setup.first_connections;
    let names: Vec<&str> = services.iter().map(|service| &*service.name).collect();
    let mut menu = Menu::new(
        sub(id, "menu"),
        Button::new(sub(id, "connect"), t.connect)
            .size(ButtonSize::Small)
            .variant(if quiet {
                ButtonVariant::Quiet
            } else {
                ButtonVariant::Default
            })
            .trailing_icon(IconName::Down),
        label,
    )
    .align(Align::End);
    for service in services {
        let (on_connect, service_id) = (on_connect.clone(), service.id.clone());
        let mut item = MenuItem::new(service.name.clone()).lead(mark(service, 14.));
        if let Some(on_connect) = on_connect {
            item = item.on_select(move |_, window, cx| on_connect(&service_id, window, cx));
        }
        menu = menu.child(item);
    }
    let mut marks = el(&STYLES, "marks").tag("span").attr("aria-hidden", "true");
    for service in services {
        marks = marks.child(mark(service, 16.));
    }
    El::new()
        .tag("li")
        .class(&STYLES, "row")
        .on(div().id(id.clone()).role(Role::ListItem))
        .observed()
        .child(marks)
        .child(el(&STYLES, "name").tag("span").text(name))
        .child(
            el(&STYLES, "note")
                .tag("span")
                .child(el(&STYLES, "names").tag("span").text(t.either(&names))),
        )
        .child(el(&STYLES, "end").tag("span").element(menu))
}

impl RenderOnce for FirstConnections {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.first_connections;
        let code = self.host.is_some() || !self.hosts.is_empty() || !self.cant_push.is_empty();
        if !code && self.trackers.is_empty() && self.rows.is_empty() {
            return div().into_any_element();
        }
        let id = self.id;
        let title = if code { t.title } else { t.issues_title };
        let mut close =
            IconButton::new(sub(&id, "hide"), IconName::Close, t.hide).size(IconButtonSize::Small);
        if let Some(on_hide) = self.on_hide {
            close = close.on_click(move |_, window, cx| on_hide(window, cx));
        }
        let head = el(&STYLES, "head")
            .child(
                el(&STYLES, "words")
                    .child(el(&STYLES, "title").tag("h2").styling(Heading::new(
                        sub(&id, "title"),
                        HeadingLevel::H2,
                        title,
                    )))
                    .child(el(&STYLES, "line").tag("p").text(if code {
                        t.line
                    } else {
                        t.issues_line
                    })),
            )
            .element(close);

        let step = if self.walk.is_none() { "rows" } else { "walk" };
        let shown: AnyElement = match self.walk {
            Some(walk) => walk,
            None => {
                let mut rows = el(&STYLES, "rows")
                    .tag("ul")
                    .on(div().id(sub(&id, "rows")).role(Role::List))
                    .observed();
                for row in self.rows {
                    rows = rows.child(
                        el(&STYLES, "row")
                            .tag("li")
                            .on(div()
                                .id(sub(&id, format!("row-{}", row.id)))
                                .role(Role::ListItem))
                            .observed()
                            .child(
                                el(&STYLES, "marks")
                                    .tag("span")
                                    .attr("aria-hidden", "true")
                                    .element(row.mark),
                            )
                            .child(el(&STYLES, "name").tag("span").text(row.name))
                            .when_some(row.note, |li, note| {
                                li.child(note.into(el(&STYLES, "note").tag("span")))
                            })
                            .when_some(row.end, |li, end| {
                                li.child(el(&STYLES, "end").tag("span").element(end))
                            }),
                    );
                }
                for one in self.cant_push {
                    let names: Vec<&str> = one.names.iter().map(|name| &**name).collect();
                    let mut again =
                        Button::new(sub(&id, format!("again-{}", one.id)), t.connect_again)
                            .size(ButtonSize::Small);
                    if let Some(on) = one.on_connect_again.clone() {
                        again = again.on_click(move |_, window, cx| on(window, cx));
                    }
                    rows = rows.child(
                        el(&STYLES, "row problem")
                            .tag("li")
                            .on(div()
                                .id(sub(&id, format!("problem-{}", one.id)))
                                .role(Role::ListItem))
                            .observed()
                            .child(
                                el(&STYLES, "marks")
                                    .tag("span")
                                    .child(mark(&one.service, 16.)),
                            )
                            .child(
                                el(&STYLES, "said")
                                    .tag("span")
                                    .child(
                                        el(&STYLES, "name").tag("span").text(t.cant_push(&names)),
                                    )
                                    .child(el(&STYLES, "why").tag("span").text(one.why)),
                            )
                            .child(el(&STYLES, "end").tag("span").element(again)),
                    );
                }
                if let Some(host) = &self.host {
                    let service_id = host.service.id.clone();
                    let on_connect = self.on_connect.clone();
                    let mut connect =
                        Button::new(sub(&id, "connect-host"), t.connect).size(ButtonSize::Small);
                    if let Some(on_connect) = on_connect {
                        connect = connect
                            .on_click(move |_, window, cx| on_connect(&service_id, window, cx));
                    }
                    rows = rows.child(
                        el(&STYLES, "row")
                            .tag("li")
                            .on(div().id(sub(&id, "host")).role(Role::ListItem))
                            .observed()
                            .child(
                                el(&STYLES, "marks")
                                    .tag("span")
                                    .child(mark(&host.service, 16.)),
                            )
                            .child(
                                el(&STYLES, "name")
                                    .tag("span")
                                    .text(host.service.name.clone()),
                            )
                            .when_some(host.place.clone(), |li, place| {
                                li.child(
                                    el(&STYLES, "note")
                                        .tag("span")
                                        .element(Path::new(sub(&id, "where"), place)),
                                )
                            })
                            .child(el(&STYLES, "end").tag("span").element(connect)),
                    );
                }
                if self.host.is_none() && !self.hosts.is_empty() {
                    rows = rows.child(behind(
                        &sub(&id, "hosts"),
                        t.hosts_label,
                        t.code,
                        &self.hosts,
                        &self.on_connect,
                        false,
                    ));
                }
                if !self.trackers.is_empty() {
                    rows = rows.child(behind(
                        &sub(&id, "trackers"),
                        t.trackers_label,
                        t.issues,
                        &self.trackers,
                        &self.on_connect,
                        code,
                    ));
                }
                rows.into_any_element()
            }
        };
        el(&STYLES, "card")
            .tag("section")
            .on(div().id(id.clone()).role(Role::Region).aria_label(title))
            .observed()
            .refine(&self.style)
            .child(head)
            // Named as the web's motion names them, by their place in the card: the holder whose height glides,
            // said to be whole so it isn't read as faded with the step inside it.
            .element(
                div()
                    .opacity(1.)
                    .child(
                        size_motion(sub(&id, "size"))
                            .step(step)
                            .content_part("card div")
                            .child(shown),
                    )
                    .sized_part("card div"),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::{foundations::Brand, observe::Node};
    use althar_words::words;
    use gpui_kit::{IntoElement, ParentElement as _, Role};

    use super::{
        FirstConnections, FirstConnectionsCantPush, FirstConnectionsHost, FirstConnectionsService,
    };
    use crate::harness::{app, click, nodes, open};

    fn service(id: &str, name: &str, brand: Option<Brand>) -> FirstConnectionsService {
        FirstConnectionsService {
            id: id.to_owned().into(),
            name: name.to_owned().into(),
            brand,
        }
    }

    fn named<'a>(nodes: &'a [Node], role: Role, name: &str) -> &'a Node {
        nodes
            .iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("no {role:?} named {name}"))
    }

    fn all<'a>(nodes: &'a [Node], role: Role, name: &str) -> Vec<&'a Node> {
        nodes
            .iter()
            .filter(|node| node.node.role() == role && node.node.label() == Some(name))
            .collect()
    }

    type Heard = Rc<RefCell<Vec<String>>>;

    fn listening(card: FirstConnections, heard: &Heard) -> FirstConnections {
        let heard = heard.clone();
        card.on_connect(move |id, _, _| heard.borrow_mut().push(id.to_string()))
            .on_hide(|_, _| {})
    }

    #[test]
    fn names_the_host_the_code_is_on_connects_it_and_offers_the_trackers_behind_one_menu() {
        let heard = Heard::default();
        let mut app = app();
        let said = heard.clone();
        let cx = open(&mut app, move |_, _| {
            let card = FirstConnections::new("card")
                .host(FirstConnectionsHost {
                    service: service("github", "GitHub", Some(Brand::GitHub)),
                    place: Some("northwind/kestrel".into()),
                })
                .trackers(vec![
                    service("linear", "Linear", Some(Brand::Linear)),
                    service("jira", "Jira", Some(Brand::Jira)),
                ]);
            listening(card, &said).into_any_element()
        });
        let found = nodes(cx);
        named(&found, Role::Region, "Before the first pull request");
        let connects = all(&found, Role::Button, "Connect");
        assert_eq!(connects.len(), 2);
        click(connects[0].bounds.center(), cx);
        assert_eq!(*heard.borrow(), ["github"]);
        click(connects[1].bounds.center(), cx);
        let jira = named(&nodes(cx), Role::MenuItem, "Jira").bounds.center();
        click(jira, cx);
        assert_eq!(*heard.borrow(), ["github", "jira"]);
        assert_eq!(
            words()
                .kit
                .setup
                .first_connections
                .either(&["Linear", "Jira"]),
            "Linear or Jira"
        );
    }

    #[test]
    fn offers_every_host_behind_one_menu_where_the_code_names_none() {
        let heard = Heard::default();
        let mut app = app();
        let said = heard.clone();
        let cx = open(&mut app, move |_, _| {
            let card = FirstConnections::new("card").hosts(vec![
                service("github", "GitHub", Some(Brand::GitHub)),
                service("gitlab", "GitLab", Some(Brand::GitLab)),
                service("bitbucket", "Bitbucket", None),
            ]);
            listening(card, &said).into_any_element()
        });
        let connect = named(&nodes(cx), Role::Button, "Connect").bounds.center();
        click(connect, cx);
        let found = nodes(cx);
        named(&found, Role::Menu, "Code hosts");
        click(
            named(&found, Role::MenuItem, "Bitbucket").bounds.center(),
            cx,
        );
        assert_eq!(*heard.borrow(), ["bitbucket"]);
    }

    #[test]
    fn asks_only_for_a_tracker_once_a_host_is_connected_and_is_put_away_with_the_cross() {
        let hidden = Rc::new(RefCell::new(0));
        let mut app = app();
        let said = hidden.clone();
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            FirstConnections::new("card")
                .trackers(vec![service("linear", "Linear", Some(Brand::Linear))])
                .on_connect(|_, _, _| {})
                .on_hide(move |_, _| *said.borrow_mut() += 1)
                .into_any_element()
        });
        let found = nodes(cx);
        named(&found, Role::Heading, "Bring in your issues");
        click(named(&found, Role::Button, "Not now").bounds.center(), cx);
        assert_eq!(*hidden.borrow(), 1);
    }

    #[test]
    fn shows_a_walk_in_in_place_of_its_rows_and_nothing_once_everything_is_connected() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            FirstConnections::new("card")
                .host(FirstConnectionsHost {
                    service: service("github", "GitHub", Some(Brand::GitHub)),
                    place: None,
                })
                .walk(gpui_kit::div().child("The walk"))
                .into_any_element()
        });
        let found = nodes(cx);
        assert!(all(&found, Role::Button, "Connect").is_empty());
        let mut app = crate::harness::app();
        let cx = open(&mut app, |_, _| {
            FirstConnections::new("card").into_any_element()
        });
        assert!(
            nodes(cx)
                .iter()
                .all(|node| node.node.role() != Role::Region)
        );
    }

    #[test]
    fn says_where_its_connected_host_cant_push_and_connects_again_in_place() {
        let heard = Rc::new(RefCell::new(0));
        let mut app = app();
        let said = heard.clone();
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            let one = |id: &str, name: &str, names: &[&str], again: bool| {
                let said = said.clone();
                FirstConnectionsCantPush {
                    id: id.to_owned().into(),
                    service: service(id, name, None),
                    names: names.iter().map(|name| (*name).to_owned().into()).collect(),
                    why: "Read only there.".into(),
                    on_connect_again: again
                        .then(|| Rc::new(move |_: &mut _, _: &mut _| *said.borrow_mut() += 1) as _),
                }
            };
            FirstConnections::new("card")
                .cant_push(vec![
                    one("gh", "GitHub", &["a/one", "a/two"], true),
                    one("gl", "GitLab", &["b/one"], false),
                ])
                .on_connect(|_, _, _| {})
                .on_hide(|_, _| {})
                .into_any_element()
        });
        let found = nodes(cx);
        // Its code isn't ready for a pull request: the card is the code's, though its host is connected.
        named(&found, Role::Region, "Before the first pull request");
        let again = all(&found, Role::Button, "Connect again");
        assert_eq!(again.len(), 2);
        click(again[0].bounds.center(), cx);
        assert_eq!(*heard.borrow(), 1);
        // Several are named two at a time and the rest counted; two hosts are two rows.
        let t = &words().kit.setup.first_connections;
        assert_eq!(
            t.cant_push(&["a/one", "a/two"]),
            "Can’t push to a/one or a/two"
        );
        assert_eq!(
            t.cant_push(&["a/one", "a/two", "a/three", "a/four"]),
            "Can’t push to a/one, a/two and 2 more"
        );
    }
}
