//! `setup/RepositoryMap`: where a project's repositories are, and where their work goes, as modules: the folders on
//! this device down the left, each a card with a round picture that opens the repository's own page, fanning into
//! the code hosts their work is pushed to on the right, each host at the middle of its own. Folders are grouped by
//! their host, so no two wires cross; those whose work stays here come last, with no wire. A host Althar isn't
//! connected to has its wires dashed and the way to connect it, or to sign in again, on its card. A folder being read
//! waits at the foot until its repositories are known. The cards are all one height, so the wires are drawn from
//! where they are, not measured.
//!
//! The wires are the web's `<svg>`, drawn as pictures ([`Picture`]): the paths, each wire's light over them, which
//! eases in, and the circles at their ends. A wire's fade as its folder arrives (`.fresh`) isn't drawn: it is there
//! at once.

use std::{cell::Cell, collections::HashSet, rc::Rc};

use althar_kit::{
    ActiveTheme,
    control::focus_handle,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{
        BrandMark, Icon, IconName,
        brands::Brand,
        device::device,
        picture::{Picture, css},
        vocabulary::{ChangeTarget, HostReach},
    },
    observe::ObservePart as _,
    primitives::{
        Button, ButtonSize, ButtonVariant, Path, Pressable, Spinner, SpinnerSize, SpinnerTone,
        VisuallyHidden, spoken_path,
    },
    slot::Slotted,
    theme::colour,
};
use althar_words::{types::RepositoryMapText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/RepositoryMap/RepositoryMap.module.css");

/// Where a repository's work goes: the host, by its id among the hosts, and its path there.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MapRemote {
    pub host: SharedString,
    pub path: SharedString,
}

/// The fork a repository is: the repository it forks, on the same host, by its path there, where its changes go, and
/// whether its host says the person can push to the repository it forks.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapFork {
    pub upstream: SharedString,
    pub target: ChangeTarget,
    #[serde(default)]
    pub can_push: Option<bool>,
}

/// One of the project's repositories, as this device has it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapRepository {
    pub id: SharedString,
    pub name: SharedString,
    /// Where it is on this device, as the person reads it: ~/code/kestrel-app. Without it, it isn't on this device.
    #[serde(default, rename = "where")]
    pub place: Option<SharedString>,
    /// Without it, the work stays here.
    #[serde(default)]
    pub remote: Option<MapRemote>,
    #[serde(default)]
    pub fork: Option<MapFork>,
}

/// A code host the repositories' work goes to.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapHost {
    pub id: SharedString,
    /// GitHub; or a host Althar doesn't know, by its address.
    pub name: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
    /// A company's own server, by its address, where the name alone would say the hosted service.
    #[serde(default)]
    pub instance: Option<SharedString>,
    pub reach: HostReach,
    /// Who Althar is signed in as there.
    #[serde(default)]
    pub account: Option<SharedString>,
}

/// A folder being read, before the repositories in it are known.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReadingFolder {
    pub id: SharedString,
    pub name: SharedString,
    #[serde(rename = "where")]
    pub place: SharedString,
}

/// What a story's JSON gives the map beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepositoryMapProps {
    pub repositories: Vec<MapRepository>,
    pub hosts: Vec<MapHost>,
    /// Folders being read, waiting under the repositories.
    pub reading: Vec<ReadingFolder>,
    /// A repository whose card takes the focus as the map is drawn: the one whose page the person came back from.
    pub focused: Option<SharedString>,
}

/// A folder's card, and the gap under it.
const MODULE: f32 = 54.;
const GAP: f32 = 8.;
const ROW: f32 = MODULE + GAP;
/// A host's card, a little taller than a folder's.
const HOST: f32 = 64.;
/// The wires' width, between the two columns.
const WIRES: f32 = 104.;
/// How far in from the wires' ends their ends are drawn, so a dot isn't cut in half.
const END: f32 = 4.;

/// The kit's words, with this device named.
pub fn repository_map_text() -> RepositoryMapText {
    words().kit.setup.repository_map(device().this)
}

/// A host's words under its name: who Althar is there, or that it isn't.
fn reach_words(host: &MapHost, t: &RepositoryMapText) -> String {
    match host.reach {
        HostReach::Connected => t.reach.connected(host.account.as_deref()),
        HostReach::NotConnected => t.reach.not_connected.clone(),
        HostReach::SignInAgain => t.reach.sign_in_again.clone(),
        HostReach::Unknown => t.reach.unknown.clone(),
    }
}

/// Where a repository's work goes, in words, for those who can't see the wires.
pub fn goes_words(repository: &MapRepository, hosts: &[MapHost], t: &RepositoryMapText) -> String {
    let Some(remote) = &repository.remote else {
        return t.stays_here.clone();
    };
    let host = hosts
        .iter()
        .find(|host| host.id == remote.host)
        .map_or(remote.host.as_ref(), |host| host.name.as_ref());
    let Some(fork) = &repository.fork else {
        return t.goes(&remote.path, host);
    };
    let upstream_branches =
        fork.target == ChangeTarget::UpstreamBranch && fork.can_push != Some(false);
    t.fork_goes(
        if upstream_branches {
            &fork.upstream
        } else {
            &remote.path
        },
        if fork.target == ChangeTarget::Fork {
            &remote.path
        } else {
            &fork.upstream
        },
        host,
    )
}

/// Where each host's card sits: at the middle of its folders, and never over the one above it.
pub fn host_tops(wanted: &[f32]) -> Vec<f32> {
    let mut floor = 0.;
    wanted
        .iter()
        .map(|want| {
            let top = want.max(0.).max(floor);
            floor = top + HOST + GAP;
            top
        })
        .collect()
}

/// The middle of the card at `index`, from the map's top.
fn middle(index: usize) -> f32 {
    index as f32 * ROW + MODULE / 2.
}

/// How the map is laid out: its folders in the order drawn, each host that has some with where its card sits, and
/// the map's height.
pub struct Layout<'a> {
    pub ordered: Vec<&'a MapRepository>,
    pub groups: Vec<(&'a MapHost, Vec<&'a MapRepository>, f32)>,
    pub height: f32,
}

/// By the host each goes to, in the order the hosts come, so their wires don't cross; those that stay here last.
pub fn layout<'a>(
    repositories: &'a [MapRepository],
    hosts: &'a [MapHost],
    reading: usize,
) -> Layout<'a> {
    let groups: Vec<(&MapHost, Vec<&MapRepository>)> = hosts
        .iter()
        .filter_map(|host| {
            let theirs: Vec<&MapRepository> = repositories
                .iter()
                .filter(|repository| {
                    repository
                        .remote
                        .as_ref()
                        .is_some_and(|remote| remote.host == host.id)
                })
                .collect();
            (!theirs.is_empty()).then_some((host, theirs))
        })
        .collect();
    let placed: HashSet<&SharedString> = groups
        .iter()
        .flat_map(|(_, theirs)| theirs.iter().map(|one| &one.id))
        .collect();
    let ordered: Vec<&MapRepository> = groups
        .iter()
        .flat_map(|(_, theirs)| theirs.iter().copied())
        .chain(repositories.iter().filter(|one| !placed.contains(&one.id)))
        .collect();
    let at = |repository: &MapRepository| {
        ordered
            .iter()
            .position(|one| std::ptr::eq(*one, repository))
            .unwrap_or(0)
    };
    let wanted: Vec<f32> = groups
        .iter()
        .map(|(_, theirs)| {
            let sum: f32 = theirs.iter().map(|one| middle(at(one))).sum();
            sum / theirs.len() as f32 - HOST / 2.
        })
        .collect();
    let tops = host_tops(&wanted);
    let cards = ordered.len() + reading;
    let height = tops
        .iter()
        .map(|top| top + HOST)
        .fold((cards as f32 * ROW - GAP).max(0.), f32::max);
    let groups = groups
        .into_iter()
        .zip(tops)
        .map(|((host, theirs), top)| (host, theirs, top))
        .collect();
    Layout {
        ordered,
        groups,
        height,
    }
}

type Named = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The cards on the map, and those that weren't on it before they last changed: they arrive, as a clone or a folder
/// added does.
#[derive(Default)]
struct OnMap {
    key: String,
    ids: HashSet<SharedString>,
    arrived: HashSet<SharedString>,
}

/// Where a project's repositories are, and where their work goes.
#[derive(IntoElement)]
pub struct RepositoryMap {
    id: ElementId,
    props: RepositoryMapProps,
    on_open: Option<Named>,
    on_connect: Option<Named>,
    place: Option<SharedString>,
    style: StyleRefinement,
}

impl RepositoryMap {
    pub fn new(id: impl Into<ElementId>, props: RepositoryMapProps) -> RepositoryMap {
        RepositoryMap {
            id: id.into(),
            props,
            on_open: None,
            on_connect: None,
            place: None,
            style: StyleRefinement::default(),
        }
    }

    /// Where the folders are, inside a sentence, where that isn't this device: the workspace's own name.
    pub fn place(mut self, place: impl Into<SharedString>) -> RepositoryMap {
        self.place = Some(place.into());
        self
    }

    /// Opens a repository's own page. Without it, a folder's card is only said.
    pub fn on_open(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RepositoryMap {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Connects a host, or signs in to it again. Without it, there is no way to here.
    pub fn on_connect(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> RepositoryMap {
        self.on_connect = Some(Rc::new(on));
        self
    }
}

impl Styled for RepositoryMap {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// A number as a document writes it.
fn n(value: f32) -> String {
    format!("{value}")
}

/// A wire's light, over its path, as the web's `.litPath` is: a part of its own, so its opacity eases.
fn lit_wire(
    id: &ElementId,
    repository: &SharedString,
    lit: bool,
    (from, to): (f32, f32),
    d: &str,
    ink: &str,
) -> El {
    // The path's own box, the picture a little larger, so its stroke isn't cut.
    const MARGIN: f32 = 2.;
    let (left, top) = (END, from.min(to));
    let (width, height) = (WIRES - 2. * END, (to - from).abs());
    let light = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="{x} {y} {w} {h}"><path d="{d}" fill="none" stroke="{ink}" stroke-width="1.25"/></svg>"#,
        x = n(left - MARGIN),
        y = n(top - MARGIN),
        w = n(width + 2. * MARGIN),
        h = n(height + 2. * MARGIN),
    );
    el(&STYLES, "wire")
        .tag("g")
        .when(lit, |wire| wire.attr("data-lit", repository.clone()))
        .style("position", "absolute")
        .style("left", format!("{}px", n(left)))
        .style("top", format!("{}px", n(top)))
        .style("width", format!("{}px", n(width)))
        .style("height", format!("{}px", n(height)))
        .child(
            el(&STYLES, "litPath")
                .tag("path")
                .style("position", "relative")
                .style("width", format!("{}px", n(width)))
                .style("height", format!("{}px", n(height)))
                .on(div().id(sub(id, format!("light-{repository}"))))
                .finish(|light| light.part("litPath").into_any_element())
                .element(
                    div()
                        .absolute()
                        .left(px(-MARGIN))
                        .top(px(-MARGIN))
                        .w(px(width + 2. * MARGIN))
                        .h(px(height + 2. * MARGIN))
                        .child(Picture::new(light)),
                ),
        )
}

impl RenderOnce for RepositoryMap {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = match &self.place {
            Some(place) => words().kit.setup.repository_map(place),
            None => repository_map_text(),
        };
        let id = self.id;
        let RepositoryMapProps {
            repositories,
            hosts,
            reading,
            focused,
        } = &self.props;
        let Layout {
            ordered,
            groups,
            height,
        } = layout(repositories, hosts, reading.len());

        // The folder pointed at or focused, where it opens: its wire is lit, to its host.
        let lit = window.use_keyed_state((id.clone(), "lit"), cx, |_, _| None::<SharedString>);
        // As the web keeps it: the last of the pointer's and the focus's comings and goings says.
        let held = window.use_keyed_state((id.clone(), "held"), cx, |_, _| None::<SharedString>);
        let mut holds = None;

        let shown: Vec<SharedString> = repositories
            .iter()
            .map(|one| one.id.clone())
            .chain(reading.iter().map(|one| one.id.clone()))
            .collect();
        let key = shown.join("\n");
        let on_map = window.use_keyed_state((id.clone(), "on-map"), cx, |_, _| OnMap {
            key: key.clone(),
            ids: shown.iter().cloned().collect(),
            arrived: HashSet::new(),
        });
        if on_map.read(cx).key != key {
            on_map.update(cx, |on_map, _| {
                let arrived = shown
                    .iter()
                    .filter(|id| !on_map.ids.contains(*id))
                    .cloned()
                    .collect();
                *on_map = OnMap {
                    key: key.clone(),
                    ids: shown.iter().cloned().collect(),
                    arrived,
                };
            });
        }
        let arrived = on_map.read(cx).arrived.clone();

        // Back from a repository's page, its card has the focus again.
        let was_focused =
            window.use_keyed_state((id.clone(), "focused"), cx, |_, _| None::<SharedString>);
        if *was_focused.read(cx) != *focused {
            was_focused.update(cx, |was, _| *was = focused.clone());
            if let Some(focused) = focused
                && self.on_open.is_some()
            {
                focus_handle(&sub(&id, format!("open-{focused}")), window, cx).focus(window, cx);
            }
        }

        let theme = cx.theme().tokens;
        let slots: Vec<_> = ordered
            .iter()
            .map(|repository| {
                let goes = goes_words(repository, hosts, &t);
                // How many of its path's folders gave way, which its name says as the web's does.
                let out = window
                    .use_keyed_state(sub(&id, format!("out-{}", repository.id)), cx, |_, _| {
                        Rc::new(Cell::new(0_usize))
                    })
                    .read(cx)
                    .clone();
                let line = match &repository.place {
                    None => el(&STYLES, "line away")
                        .tag("span")
                        .text(t.elsewhere.clone()),
                    Some(place) => el(&STYLES, "line").tag("span").element(
                        Path::new(sub(&id, format!("path-{}", repository.id)), place.clone())
                            .telling(out.clone()),
                    ),
                };
                let inner = |module: El| {
                    module
                        .child(
                            el(&STYLES, "disc")
                                .tag("span")
                                .glyph(Icon::new(IconName::Folder).size(14.)),
                        )
                        .child(
                            el(&STYLES, "words")
                                .tag("span")
                                .child(
                                    el(&STYLES, "name")
                                        .tag("span")
                                        .text(repository.name.clone()),
                                )
                                .child(line),
                        )
                };
                let module = match &self.on_open {
                    None => inner(el(&STYLES, "module")),
                    Some(on_open) => {
                        let open_id = sub(&id, format!("open-{}", repository.id));
                        let name = format!(
                            "{} {}",
                            repository.name,
                            match &repository.place {
                                None => t.elsewhere.clone(),
                                Some(place) => spoken_path(place, out.get()),
                            }
                        );
                        let focus = focus_handle(&open_id, window, cx);
                        let (on_open, opened) = (on_open.clone(), repository.id.clone());
                        let (lit, hovered) = (lit.clone(), repository.id.clone());
                        if focus.is_focused(window) {
                            holds = Some(repository.id.clone());
                        }
                        let (root, pointer) = Pressable {
                            on_click: Some(Rc::new(move |_, window, cx| {
                                on_open(&opened, window, cx)
                            })),
                            description: Some(goes.clone().into()),
                            focus: Some(focus),
                            slot: Slotted {
                                on_hover: Some(Rc::new(move |over: &bool, window, cx| {
                                    let to = over.then(|| hovered.clone());
                                    lit.update(cx, |lit, _| {
                                        if *over || lit.as_ref() == Some(&hovered) {
                                            *lit = to;
                                        }
                                    });
                                    window.refresh();
                                })),
                                ..Slotted::default()
                            },
                            ..Pressable::new(
                                open_id.clone(),
                                name.into(),
                                forced::take(Kind::new("button")),
                            )
                        }
                        .build(window, cx);
                        inner(
                            el(&STYLES, "module opens")
                                .tag("button")
                                .attr("data-repository", repository.id.clone())
                                .id(open_id)
                                .pointer(pointer)
                                .on(root)
                                .observed(),
                        )
                        .child(
                            el(&STYLES, "go")
                                .tag("svg")
                                .styling(Icon::new(IconName::Chevron).size(12.)),
                        )
                    }
                };
                el(
                    &STYLES,
                    if arrived.contains(&repository.id) {
                        "slot arrives"
                    } else {
                        "slot"
                    },
                )
                .tag("li")
                .on(div()
                    .id(sub(&id, format!("slot-{}", repository.id)))
                    .role(Role::ListItem))
                .observed()
                .child(module)
                // What the wires draw, said: where its work goes.
                .element(VisuallyHidden::new(goes))
            })
            .collect();
        if *held.read(cx) != holds {
            held.update(cx, |held, _| *held = holds.clone());
            lit.update(cx, |lit, _| *lit = holds);
        }
        let lit_now = lit.read(cx).clone();
        let waiting = reading.iter().map(|folder| {
            el(
                &STYLES,
                if arrived.contains(&folder.id) {
                    "slot arrives"
                } else {
                    "slot"
                },
            )
            .tag("li")
            .attr("aria-busy", "true")
            .on(div()
                .id(sub(&id, format!("slot-{}", folder.id)))
                .role(Role::ListItem))
            .observed()
            .child(
                el(&STYLES, "module reading")
                    .child(
                        el(&STYLES, "disc").tag("span").element(
                            Spinner::new(sub(&id, format!("reading-{}", folder.id)))
                                .size(SpinnerSize::Small)
                                .tone(SpinnerTone::OnFill),
                        ),
                    )
                    .child(
                        el(&STYLES, "words")
                            .tag("span")
                            .child(el(&STYLES, "name").tag("span").text(folder.name.clone()))
                            .child(el(&STYLES, "line").tag("span").element(Path::new(
                                sub(&id, format!("path-{}", folder.id)),
                                folder.place.clone(),
                            ))),
                    )
                    .child(
                        el(&STYLES, "readingNote")
                            .tag("span")
                            .text(t.reading.clone()),
                    ),
            )
        });

        // The wires, as the web's `<svg>` draws them.
        let wires = (!groups.is_empty()).then(|| {
            let (live, faint) = (css(colour(theme.wire_live)), css(colour(theme.wire)));
            let (paper, ink) = (css(colour(theme.paper)), css(colour(theme.t_2)));
            let open = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#,
                w = n(WIRES),
                h = n(height),
            );
            // Under each wire's light its path, and over it the circles at its ends.
            let (mut paths, mut ends) = (open.clone(), open);
            let mut lights = Vec::new();
            for (host, theirs, top) in &groups {
                let to = top + HOST / 2.;
                let dashed = host.reach != HostReach::Connected;
                let stroke = if dashed { &faint } else { &live };
                for repository in theirs {
                    let index = ordered
                        .iter()
                        .position(|one| std::ptr::eq(*one, *repository))
                        .unwrap_or(0);
                    let from = middle(index);
                    let d = format!(
                        "M {} {} C {} {}, {} {}, {} {}",
                        n(END),
                        n(from),
                        n(WIRES / 2.),
                        n(from),
                        n(WIRES / 2.),
                        n(to),
                        n(WIRES - END),
                        n(to)
                    );
                    paths.push_str(&format!(
                        r#"<path d="{d}" fill="none" stroke="{stroke}" stroke-width="1.25"{dash}/>"#,
                        dash = if dashed { r#" stroke-dasharray="4 4""# } else { "" },
                    ));
                    ends.push_str(&format!(
                        r#"<circle cx="{}" cy="{}" r="3" fill="{paper}" stroke="{stroke}" stroke-width="1.5"/>"#,
                        n(END),
                        n(from),
                    ));
                    lights.push(lit_wire(
                        &id,
                        &repository.id,
                        lit_now.as_ref() == Some(&repository.id),
                        (from, to),
                        &d,
                        &ink,
                    ));
                }
            }
            for (host, _, top) in &groups {
                let stroke = if host.reach != HostReach::Connected {
                    &faint
                } else {
                    &live
                };
                ends.push_str(&format!(
                    r#"<circle cx="{}" cy="{}" r="3" fill="{stroke}" stroke="{stroke}" stroke-width="1.5"/>"#,
                    n(WIRES - END),
                    n(top + HOST / 2.),
                ));
            }
            paths.push_str("</svg>");
            ends.push_str("</svg>");
            el(&STYLES, "wires")
                .tag("svg")
                .style("width", format!("{}px", n(WIRES)))
                .style("height", format!("{}px", n(height)))
                .element(Picture::new(paths))
                .children(lights)
                .child(
                    El::new()
                        .style("position", "absolute")
                        .style("left", "0")
                        .style("top", "0")
                        .style("width", format!("{}px", n(WIRES)))
                        .style("height", format!("{}px", n(height)))
                        .element(Picture::new(ends)),
                )
        });
        let there = (!groups.is_empty()).then(|| {
            el(&STYLES, "there").children(groups.iter().map(|(host, _, top)| {
                let away = matches!(host.reach, HostReach::NotConnected | HostReach::SignInAgain);
                let again = host.reach == HostReach::SignInAgain;
                let host_id = sub(&id, format!("host-{}", host.id));
                el(&STYLES, "host")
                    .tag("section")
                    .style("top", format!("{}px", n(*top)))
                    .on(div()
                        .id(host_id.clone())
                        .role(Role::Region)
                        .aria_label(host.name.clone()))
                    .observed()
                    .child(
                        el(&STYLES, "hostDisc")
                            .tag("span")
                            .element(match host.brand {
                                None => Icon::new(IconName::Globe).size(16.).into_any_element(),
                                Some(brand) => BrandMark::new(brand).size(18.).into_any_element(),
                            }),
                    )
                    .child(
                        el(&STYLES, "words")
                            .tag("span")
                            .child(
                                el(&STYLES, "name")
                                    .tag("span")
                                    .child(El::new().tag("span").text(host.name.clone()))
                                    .when_some(host.instance.clone(), |name, instance| {
                                        name.child(
                                            el(&STYLES, "instance").tag("span").text(instance),
                                        )
                                    }),
                            )
                            .child(
                                el(&STYLES, if again { "reach yours" } else { "reach" })
                                    .tag("span")
                                    .text(reach_words(host, &t)),
                            ),
                    )
                    .when_some(
                        self.on_connect.clone().filter(|_| away),
                        |card, on_connect| {
                            let connected = host.id.clone();
                            // Signing in again waits on the person, in violet, as it does everywhere; connecting one is
                            // theirs to choose.
                            card.element(
                                Button::new(
                                    sub(&host_id, "connect"),
                                    if again {
                                        t.sign_in_again.clone()
                                    } else {
                                        t.connect.clone()
                                    },
                                )
                                .size(ButtonSize::Small)
                                .variant(if again {
                                    ButtonVariant::Signal
                                } else {
                                    ButtonVariant::Quiet
                                })
                                .aria_label(if again {
                                    t.sign_in_again_label(&host.name)
                                } else {
                                    t.connect_label(&host.name)
                                })
                                .on_click(move |_, window, cx| on_connect(&connected, window, cx)),
                            )
                        },
                    )
            }))
        });

        el(
            &STYLES,
            if groups.is_empty() {
                "map alone"
            } else {
                "map"
            },
        )
        .style("height", format!("{}px", n(height)))
        .on(div().id(id.clone()))
        .refine(&self.style)
        .child(
            el(&STYLES, "here")
                .tag("ul")
                .on(div()
                    .id(sub(&id, "here"))
                    .role(Role::List)
                    .aria_label(t.here.clone()))
                .observed()
                .children(slots)
                .children(waiting),
        )
        .children(wires)
        .children(there)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::observe::{Dom, Node};
    use gpui_kit::{IntoElement as _, Role, TestAppContext, VisualTestContext};
    use serde_json::{Value, json};

    use super::{
        MapHost, MapRepository, RepositoryMap, RepositoryMapProps, device, goes_words, layout,
        reach_words, repository_map_text,
    };
    use crate::harness::{app, click, frame, nodes, open};

    fn hosts() -> Value {
        json!([
            { "id": "github", "name": "GitHub", "brand": "github", "reach": "connected", "account": "balazs" },
            { "id": "gitlab", "name": "GitLab", "brand": "gitlab", "reach": "not-connected" },
        ])
    }

    fn kestrel() -> Value {
        json!([
            { "id": "app", "name": "kestrel-app", "where": "~/code/kestrel-app", "remote": { "host": "github", "path": "kestrel/app" } },
            { "id": "api", "name": "kestrel-api", "where": "~/code/kestrel-api", "remote": { "host": "github", "path": "kestrel/api" } },
            { "id": "infra", "name": "kestrel-infra", "where": "~/code/kestrel-infra", "remote": { "host": "gitlab", "path": "kestrel-ops/infra" } },
        ])
    }

    fn halyard(fork: Value) -> Value {
        json!([{
            "id": "halyard",
            "name": "halyard-api",
            "where": "~/code/halyard-api",
            "remote": { "host": "github", "path": "balazs/halyard-api" },
            "fork": fork,
        }])
    }

    /// The map's props: Kestrel's repositories and the two hosts, and what a test changes.
    fn props(change: Value) -> RepositoryMapProps {
        let mut given = json!({ "repositories": kestrel(), "hosts": hosts() });
        given
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        serde_json::from_value(given).expect("the props read")
    }

    fn repositories(of: Value) -> Vec<MapRepository> {
        serde_json::from_value(of).expect("the repositories read")
    }

    fn the_hosts(of: Value) -> Vec<MapHost> {
        serde_json::from_value(of).expect("the hosts read")
    }

    type Shown = Rc<RefCell<RepositoryMapProps>>;
    type Log = Rc<RefCell<Vec<String>>>;

    /// The map drawn, opening and connecting where a test gives a log for them.
    fn map<'a>(
        app: &'a mut TestAppContext,
        shown: &Shown,
        opened: Option<&Log>,
        connected: Option<&Log>,
    ) -> &'a mut VisualTestContext {
        let (shown, opened, connected) = (shown.clone(), opened.cloned(), connected.cloned());
        open(app, move |_, _| {
            let mut map = RepositoryMap::new("map", shown.borrow().clone());
            if let Some(opened) = opened.clone() {
                map = map.on_open(move |id, _, _| opened.borrow_mut().push(id.to_string()));
            }
            if let Some(connected) = connected.clone() {
                map = map.on_connect(move |id, _, _| connected.borrow_mut().push(id.to_string()));
            }
            map.into_any_element()
        })
    }

    fn shown(change: Value) -> Shown {
        Rc::new(RefCell::new(props(change)))
    }

    /// The window's lines, kept and read after one more frame.
    fn lines(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        })
    }

    fn words_in(node: &Node, lines: &[String]) -> String {
        lines[node.lines.clone()].join(" ")
    }

    fn of_role(cx: &mut VisualTestContext, role: Role) -> Vec<Node> {
        nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == role)
            .collect()
    }

    fn named(cx: &mut VisualTestContext, role: Role, name: &str) -> Node {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("no {role:?} named {name:?}"))
    }

    fn button_starting(cx: &mut VisualTestContext, name: &str) -> Node {
        nodes(cx)
            .into_iter()
            .find(|node| {
                node.node.role() == Role::Button
                    && node.node.label().is_some_and(|said| said.starts_with(name))
            })
            .unwrap_or_else(|| panic!("no button whose name starts {name:?}"))
    }

    fn dom(cx: &mut VisualTestContext) -> Vec<Dom> {
        cx.update(|window, _| althar_kit::observe::dom(window))
    }

    fn has_class(one: &Dom, class: &str) -> bool {
        one.classes.iter().any(|has| has.as_ref() == class)
    }

    // Where each repository's work goes.

    #[test]
    fn groups_the_folders_by_their_host_so_no_wires_cross_those_staying_here_last_with_none() {
        let kestrel = kestrel();
        let given = json!([
            { "id": "notes", "name": "kestrel-notes", "where": "~/code/kestrel-notes" },
            kestrel[2],
            kestrel[0],
            kestrel[1],
        ]);
        let (repositories, hosts) = (repositories(given.clone()), the_hosts(hosts()));
        let laid = layout(&repositories, &hosts, 0);
        let order: Vec<&str> = laid.ordered.iter().map(|one| one.name.as_ref()).collect();
        assert_eq!(
            order,
            [
                "kestrel-app",
                "kestrel-api",
                "kestrel-infra",
                "kestrel-notes"
            ]
        );
        // A wire for each that goes to a host.
        let wires: usize = laid.groups.iter().map(|(_, theirs, _)| theirs.len()).sum();
        assert_eq!(wires, 3);
        let this = device().this;
        assert_eq!(
            goes_words(laid.ordered[3], &hosts, &repository_map_text()),
            format!("Its work stays on {this}.")
        );
        let mut app = app();
        let cx = map(
            &mut app,
            &shown(json!({ "repositories": given })),
            None,
            None,
        );
        let here = named(cx, Role::List, &format!("On {this}"));
        assert!(here.visible);
        let cards = of_role(cx, Role::ListItem);
        assert_eq!(cards.len(), 4);
        let lines = lines(cx);
        let cards = of_role(cx, Role::ListItem);
        let said: Vec<String> = cards.iter().map(|card| words_in(card, &lines)).collect();
        for (said, name) in said.iter().zip(order) {
            assert!(said.starts_with(name), "{said}");
        }
    }

    #[test]
    fn sets_each_host_at_the_middle_of_its_folders_its_wires_ending_there() {
        let (repositories, hosts) = (repositories(kestrel()), the_hosts(hosts()));
        let laid = layout(&repositories, &hosts, 0);
        // kestrel-app and kestrel-api on GitHub, at 27 and 89: GitHub's card is centred on 58.
        assert_eq!(laid.groups[0].0.name, "GitHub");
        assert_eq!(laid.groups[0].2 + 32., 58.);
        let mut app = app();
        let cx = map(&mut app, &shown(json!({})), None, None);
        let (github, gitlab) = (
            named(cx, Role::Region, "GitHub"),
            named(cx, Role::Region, "GitLab"),
        );
        let top = of_role(cx, Role::List)[0].bounds.top();
        assert_eq!(f32::from(github.bounds.center().y - top), 58.);
        assert_eq!(
            f32::from(gitlab.bounds.center().y - top),
            laid.groups[1].2 + 32.
        );
    }

    #[test]
    fn keeps_each_host_clear_of_the_one_above_however_their_folders_fall() {
        let repositories = repositories(json!([
            { "id": "a", "name": "a", "where": "~/a", "remote": { "host": "github", "path": "k/a" } },
            { "id": "b", "name": "b", "where": "~/b", "remote": { "host": "gitlab", "path": "k/b" } },
        ]));
        let hosts = the_hosts(hosts());
        let laid = layout(&repositories, &hosts, 0);
        let tops: Vec<(&str, f32)> = laid
            .groups
            .iter()
            .map(|(host, _, top)| (host.name.as_ref(), *top))
            .collect();
        assert_eq!(tops, [("GitHub", 0.), ("GitLab", 64. + 8.)]);
    }

    #[test]
    fn says_a_host_is_connected_without_naming_whose_account_where_it_doesnt_know() {
        let mut given = hosts();
        given[0].as_object_mut().unwrap().remove("account");
        let hosts = the_hosts(given.clone());
        assert_eq!(reach_words(&hosts[0], &repository_map_text()), "Connected");
        let mut app = app();
        let cx = map(&mut app, &shown(json!({ "hosts": given })), None, None);
        let lines = lines(cx);
        let github = named(cx, Role::Region, "GitHub");
        assert_eq!(words_in(&github, &lines), "GitHub Connected");
    }

    #[test]
    fn says_a_forks_pushes_and_pull_requests_as_the_person_set_them_for_a_screen_reader() {
        let (hosts, t) = (the_hosts(hosts()), repository_map_text());
        let said = |fork: Value| goes_words(&repositories(halyard(fork))[0], &hosts, &t);
        assert_eq!(
            said(json!({ "upstream": "halyard/api", "target": "upstream" })),
            "It pushes to balazs/halyard-api on GitHub, and its pull requests open on halyard/api."
        );
        assert!(
            said(json!({ "upstream": "halyard/api", "target": "fork" }))
                .ends_with("and its pull requests open on balazs/halyard-api.")
        );
        assert_eq!(
            said(
                json!({ "upstream": "halyard/api", "target": "upstream_branch", "canPush": true })
            ),
            "It pushes to halyard/api on GitHub, and its pull requests open on halyard/api."
        );
        // The host has said since that the person can't: its branches stay on the fork.
        assert!(
            said(
                json!({ "upstream": "halyard/api", "target": "upstream_branch", "canPush": false })
            )
            .starts_with("It pushes to balazs/halyard-api")
        );
    }

    #[test]
    fn names_a_host_it_has_no_details_of_by_how_the_remote_names_it() {
        let mut one = kestrel()[0].clone();
        one["remote"] = json!({ "host": "git.kestrel.dev", "path": "kestrel/app" });
        assert_eq!(
            goes_words(
                &repositories(json!([one]))[0],
                &the_hosts(hosts()),
                &repository_map_text()
            ),
            "Its work goes to kestrel/app on git.kestrel.dev."
        );
    }

    // Its cards.

    #[test]
    fn open_a_repositorys_page_and_say_where_one_isnt_on_this_device() {
        let opened = Log::default();
        let mut app = app();
        let cx = map(
            &mut app,
            &shown(json!({
                "repositories": [kestrel()[0], { "id": "away", "name": "kestrel-away" }],
                "hosts": [hosts()[0]],
            })),
            Some(&opened),
            None,
        );
        let card = button_starting(cx, "kestrel-app");
        click(card.bounds.center(), cx);
        assert_eq!(*opened.borrow(), ["app"]);
        let lines = lines(cx);
        let away = button_starting(cx, "kestrel-away");
        let said = words_in(&away, &lines);
        assert!(
            said.contains(&format!("Not on {}", device().this)),
            "{said}"
        );
    }

    #[test]
    fn are_only_said_with_nothing_to_press_where_the_page_cant_open_them() {
        let mut app = app();
        let cx = map(&mut app, &shown(json!({})), None, None);
        assert!(of_role(cx, Role::Button).is_empty());
    }

    #[test]
    fn wait_at_the_foot_while_a_folder_is_read() {
        let mut app = app();
        let cx = map(
            &mut app,
            &shown(json!({
                "repositories": [kestrel()[0]],
                "reading": [{ "id": "docs", "name": "kestrel-docs", "where": "~/code/kestrel-docs" }],
            })),
            None,
            None,
        );
        let lines = lines(cx);
        let reading = of_role(cx, Role::ListItem).pop().expect("the last card");
        assert!(words_in(&reading, &lines).contains("Reading…"));
        let slots: Vec<Dom> = dom(cx)
            .into_iter()
            .filter(|one| one.tag.as_ref() == "li")
            .collect();
        let busy = |one: &Dom| {
            one.attrs
                .iter()
                .any(|(name, value)| name.as_ref() == "aria-busy" && value.as_ref() == "true")
        };
        assert_eq!(slots.len(), 2);
        assert!(!busy(&slots[0]));
        assert!(busy(&slots[1]));
    }

    #[test]
    fn arrive_once_they_are_on_the_map_those_already_there_staying_still() {
        let kestrel = kestrel();
        let shown = shown(json!({ "repositories": [kestrel[0], kestrel[1]] }));
        let mut app = app();
        let cx = map(&mut app, &shown, None, None);
        assert!(!dom(cx).iter().any(|one| has_class(one, "arrives")));
        *shown.borrow_mut() = props(json!({}));
        frame(cx);
        frame(cx);
        let arrived: Vec<bool> = dom(cx)
            .iter()
            .filter(|one| one.tag.as_ref() == "li")
            .map(|one| has_class(one, "arrives"))
            .collect();
        assert_eq!(arrived, [false, false, true]);
    }

    // A host.

    #[test]
    fn offers_to_connect_it_or_in_violet_to_sign_in_again_named_for_the_host() {
        let connected = Log::default();
        let mut given = hosts();
        given[0]["reach"] = json!("sign-in-again");
        let mut app = app();
        let cx = map(
            &mut app,
            &shown(json!({ "hosts": given })),
            None,
            Some(&connected),
        );
        let lines = lines(cx);
        let github = named(cx, Role::Region, "GitHub");
        let said = words_in(&github, &lines);
        assert!(said.contains("Its sign-in stopped working"), "{said}");
        let again = named(cx, Role::Button, "Sign in to GitHub again");
        click(again.bounds.center(), cx);
        let connect = named(cx, Role::Button, "Connect GitLab");
        click(connect.bounds.center(), cx);
        assert_eq!(*connected.borrow(), ["github", "gitlab"]);
    }

    #[test]
    fn it_doesnt_connect_to_says_so_with_nothing_to_press() {
        let mut one = kestrel()[0].clone();
        one["remote"] = json!({ "host": "git.northwind.io", "path": "ops/infra" });
        let hosts =
            json!([{ "id": "git.northwind.io", "name": "git.northwind.io", "reach": "unknown" }]);
        // Its card is too narrow here to paint the words whole: they are read as its card is given them.
        assert_eq!(
            reach_words(&the_hosts(hosts.clone())[0], &repository_map_text()),
            "Not a host Althar connects to"
        );
        let connected = Log::default();
        let mut app = app();
        let cx = map(
            &mut app,
            &shown(json!({ "repositories": [one], "hosts": hosts })),
            None,
            Some(&connected),
        );
        assert!(named(cx, Role::Region, "git.northwind.io").visible);
        assert!(of_role(cx, Role::Button).is_empty());
    }

    #[test]
    fn isnt_drawn_where_nothing_goes_to_it_nor_the_wires_where_nothing_goes_anywhere() {
        let given =
            json!([{ "id": "notes", "name": "kestrel-notes", "where": "~/code/kestrel-notes" }]);
        let mut app = app();
        let cx = map(
            &mut app,
            &shown(json!({ "repositories": given })),
            None,
            None,
        );
        assert!(of_role(cx, Role::Region).is_empty());
        assert!(!dom(cx).iter().any(|one| has_class(one, "wires")));
    }

    /// The repository whose wire is lit.
    fn lit(cx: &mut VisualTestContext) -> Option<String> {
        frame(cx);
        dom(cx).iter().find_map(|one| {
            one.attrs
                .iter()
                .find(|(name, _)| name == "data-lit")
                .map(|(_, value)| value.to_string())
        })
    }

    #[test]
    fn light_the_wire_of_the_one_pointed_at_or_focused_to_its_host() {
        let mut app = app();
        app.update(gpui_kit::base::init);
        let cx = map(&mut app, &shown(json!({})), Some(&Log::default()), None);
        let card = button_starting(cx, "kestrel-api").bounds.center();
        let plain = gpui_kit::Modifiers::none();
        cx.simulate_mouse_move(card, None, plain);
        frame(cx);
        assert_eq!(lit(cx).as_deref(), Some("api"));
        let away = gpui_kit::point(gpui_kit::px(1500.), gpui_kit::px(900.));
        cx.simulate_mouse_move(away, None, plain);
        frame(cx);
        assert_eq!(lit(cx), None);
        // By the keys: the second stop.
        cx.update(|window, cx| {
            window.focus_next(cx);
            window.focus_next(cx);
        });
        frame(cx);
        assert_eq!(lit(cx).as_deref(), Some("api"));
        cx.update(|window, cx| window.blur(cx));
        frame(cx);
        assert_eq!(lit(cx), None);
    }

    #[test]
    fn give_the_focus_back_to_the_one_the_person_came_back_from() {
        let opened = Log::default();
        let mut app = app();
        app.update(gpui_kit::base::init);
        let cx = map(
            &mut app,
            &shown(json!({ "focused": "infra" })),
            Some(&opened),
            None,
        );
        frame(cx);
        crate::harness::keys("enter", cx);
        assert_eq!(*opened.borrow(), ["infra"]);
    }
}
