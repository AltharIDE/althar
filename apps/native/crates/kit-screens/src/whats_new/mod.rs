//! `screens/WhatsNew`: what's new, after an update: the release on Althar's own light, the one the launch and the
//! workspace at rest stand on, with the mark coming up in halftone, the version the person came from, and the release's
//! lead large over it; no buttons. Then the lead drawn, where it has a picture; the rest of what's new as tiles, each
//! with its small picture where it has one; what feels better; where to follow what's next, on the light again; and
//! every release, a fold away.
//!
//! What the engine doesn't draw is drawn here beside the tree: the large tiles' halftone, a `radial-gradient` tiled every
//! 9px under a radial mask (each dot as opaque as the mask is there), and the mask of the closing panel's light, which is
//! the panel's own ground laid over the light by as much as the mask lets go of.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    dom::safe_href,
    forced::{self, Kind},
    foundations::{
        Brand, BrandMark, HalftoneMark, Icon, IconName, Light, LightMotion, picture::Picture,
    },
    observe::Observe as _,
    primitives::{Heading, HeadingLevel, LinkButton, Pressable},
    theme::colour,
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, BorderStyle, Bounds, ClickEvent, ElementId, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, PathBuilder, RenderOnce, Rgba, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, canvas, div, fill, point, px,
    quad, size,
};
use serde::Deserialize;

mod feature_art;
pub mod notes;
mod releases;
mod your_workers;

pub use feature_art::FeatureArt;
pub use notes::{ChangeKind, ReleaseChange, ReleaseNotes};
pub use your_workers::YourWorkers;

use notes::{dated, named, stretches};

static STYLES: Module = Module::new("screens/WhatsNew/WhatsNew.module.css");
static CODE: Module = Module::new("primitives/Code/Code.module.css");

static BUTTON: Module = Module::new("primitives/Button/Button.module.css");

/// A picture of one of the kit's buttons: its look, with nothing to press and nothing said of it.
pub(crate) fn pictured_button(class: &'static str, label: &'static str) -> El {
    el(&BUTTON, class)
        .tag("button")
        .child(El::new().tag("span").text(label))
}

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

pub(crate) fn sub(id: &ElementId, name: &'static str) -> ElementId {
    (id.clone(), name).into()
}

/// `el` with a line's words, its `code` set as code.
fn set(el_: El, text: &str) -> El {
    stretches(text)
        .into_iter()
        .fold(el_, |line, (said, code)| match code {
            true => line.child(el(&CODE, "code").tag("code").text(said)),
            false => line.text(said),
        })
}

pub(crate) fn heading(
    styles: &'static Module,
    class: &'static str,
    id: ElementId,
    level: HeadingLevel,
    said: impl Into<SharedString>,
) -> El {
    let tag = ["h1", "h2", "h3", "h4", "h5", "h6"][level.rank() - 1];
    el(styles, class)
        .tag(tag)
        .styling(Heading::new(id, level, said))
}

/// A heading its module sets in capitals, which its name is in too, as a browser reads it.
fn capitals(
    styles: &'static Module,
    class: &'static str,
    id: ElementId,
    said: impl Into<SharedString>,
) -> El {
    let said = said.into();
    el(styles, class)
        .tag("h2")
        .on(div()
            .id(id)
            .role(Role::Heading)
            .aria_level(2)
            .aria_label(said.to_uppercase()))
        .observed()
        .text(said)
}

/// A section named by its heading (`aria-labelledby`).
pub(crate) fn region(
    styles: &'static Module,
    class: &'static str,
    id: ElementId,
    named: impl Into<SharedString>,
) -> El {
    el(styles, class)
        .tag("section")
        .on(div().id(id).role(Role::Region).aria_label(named.into()))
        .observed()
}

pub(crate) fn listed(el: El, id: ElementId, tag: &'static str) -> El {
    let role = match tag {
        "li" => Role::ListItem,
        _ => Role::List,
    };
    el.tag(tag).on(div().id(id).role(role)).observed()
}

/// A way out to the browser; nothing where its address isn't safe to open.
pub(crate) fn link(
    styles: &'static Module,
    class: &'static str,
    id: ElementId,
    href: &str,
    name: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    let href = safe_href(Some(href))?;
    let (root, pointer) = Pressable {
        on_click: Some(Rc::new({
            let href = href.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| althar_kit::links::open(&href, cx)
        })),
        ..Pressable::new(id.clone(), name, forced::take(Kind::new("a")))
    }
    .build(window, cx);
    Some(
        el(styles, class)
            .tag("a")
            .attr("href", href)
            .attr("target", "_blank")
            .attr("rel", "noreferrer")
            .id(id)
            .pointer(pointer)
            .on(root)
            .finish(|link| link.role(Role::Link).observe().into_any_element()),
    )
}

/// Where a feature is set up or tried in the app.
#[derive(Clone)]
pub struct FeatureWay {
    pub label: SharedString,
    pub on_press: Press,
}

/// A new feature, on its tile.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsNewFeature {
    pub name: SharedString,
    /// What it is, in a line.
    pub line: SharedString,
    /// All its line in the notes says, past its name: the large tiles show it.
    pub whole: SharedString,
    #[serde(default)]
    pub icon: Option<IconName>,
    #[serde(default)]
    pub art: Option<FeatureArt>,
    #[serde(skip)]
    pub way: Option<FeatureWay>,
}

/// The release's lead: what it's about, why it matters, and its picture where it has one, under a title of its own.
pub struct WhatsNewLead {
    pub title: SharedString,
    pub why: SharedString,
    pub picture: Option<(SharedString, AnyElement)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FollowKind {
    Github,
    Discord,
    X,
    Linkedin,
}

/// Where Althar is followed: its address, and the name it goes by there.
#[derive(Clone, Debug, Deserialize)]
pub struct FollowLink {
    pub kind: FollowKind,
    pub href: SharedString,
    pub handle: SharedString,
}

/// X's, LinkedIn's and Discord's marks (Simple Icons, CC0), drawn as the kit draws a brand's: in the ink around them.
const X: &str = "M18.901 1.153h3.68l-8.04 9.19L24 22.846h-7.406l-5.8-7.584-6.638 7.584H.474l8.6-9.83L0 1.154h7.594l5.243 6.932ZM17.61 20.644h2.039L6.486 3.24H4.298Z";
const LINKEDIN: &str = "M20.447 20.452h-3.554v-5.569c0-1.328-.027-3.037-1.852-3.037-1.853 0-2.136 1.445-2.136 2.939v5.667H9.351V9h3.414v1.561h.046c.477-.831 1.637-1.71 3.37-1.71 3.601 0 4.267 2.37 4.267 4.99v6.272ZM5.337 7.433a2.062 2.062 0 1 1 0-4.125 2.062 2.062 0 0 1 0 4.125Zm1.782 13.019H3.555V9h3.564v11.452ZM22.225 0H1.771C.792 0 0 .774 0 1.729v20.542C0 23.227.792 24 1.771 24h20.451C23.2 24 24 23.227 24 22.271V1.729C24 .774 23.2 0 22.222 0h.003Z";
const DISCORD: &str = "M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z";

fn follow_mark(kind: FollowKind) -> El {
    let path = match kind {
        FollowKind::Github => {
            return El::new()
                .tag("svg")
                .styling(BrandMark::new(Brand::GitHub).size(18.));
        }
        FollowKind::X => X,
        FollowKind::Linkedin => LINKEDIN,
        FollowKind::Discord => DISCORD,
    };
    El::new()
        .tag("svg")
        .style("width", "18px")
        .style("height", "18px")
        .element(Picture::new(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="18" height="18" fill="currentColor"><path d="{path}"/></svg>"#
        )))
}

/// A tile's size: the first two large; then rows of three, the last row's one or two widened to fill it.
fn size_of(i: usize, n: usize) -> &'static str {
    if i < 2 {
        return "big";
    }
    let (rest, k) = (n - 2, i - 2);
    match rest % 3 {
        1 if k == rest - 1 => "wide",
        2 if k >= rest - 2 => "big",
        _ => "small",
    }
}

/// How opaque a radial mask leaves what is `(dx, dy)` of its radii from its middle: whole to `whole` of the way out,
/// none past `gone`.
fn masked(dx: f32, dy: f32, whole: f32, gone: f32) -> f32 {
    ((gone - dx.hypot(dy)) / (gone - whole)).clamp(0., 1.)
}

/// A large tile's halftone: `radial-gradient(circle, var(--live) at 34% 1.1px, transparent 1.6px)` every 9px over the
/// corner's 62% by 78%, under `radial-gradient(ellipse at 100% 0, #000 0%, transparent 70%)`, whose ellipse reaches the
/// farthest corner (√2 of the box).
fn halftone(cx: &App) -> AnyElement {
    let live = colour(cx.theme().tokens.live);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let whole = bounds.size;
            let (width, height) = (
                f32::from(whole.width) * 0.62,
                f32::from(whole.height) * 0.78,
            );
            let left = f32::from(bounds.right()) - width;
            let top = f32::from(bounds.top());
            let reach = std::f32::consts::SQRT_2;
            let mut y = 4.5;
            while y < height {
                let mut x = 4.5;
                while x < width {
                    let share = masked((width - x) / width / reach, y / height / reach, 0., 0.7);
                    if share > 0. {
                        let at = point(px(left + x - 1.35), px(top + y - 1.35));
                        window.paint_quad(
                            fill(
                                Bounds::new(at, size(px(2.7), px(2.7))),
                                live.opacity(0.34 * share),
                            )
                            .corner_radii(px(1.35)),
                        );
                    }
                    x += 9.;
                }
                y += 9.;
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
    .into_any_element()
}

/// The panel's ground over its light, by what the light's mask lets go of:
/// `radial-gradient(ellipse 58% 92% at 50% 100%, #000 34%, transparent 100%)`, a dawn at the panel's foot.
fn dawn(cx: &App) -> AnyElement {
    let ground: Hsla = colour(cx.theme().tokens.n_1);
    let Rgba { r, g, b, .. } = ground.to_rgb();
    let byte = |channel: f32| (channel * 255.).round() as u8;
    let ink = format!("rgb({},{},{})", byte(r), byte(g), byte(b));
    let svg = format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 1 1" preserveAspectRatio="none">"#,
            r#"<defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" "#,
            r#"gradientTransform="translate(0.5 1) scale(0.58 0.92)">"#,
            r#"<stop offset="0.34" stop-color="{ink}" stop-opacity="0"/><stop offset="1" stop-color="{ink}"/>"#,
            r#"</radialGradient></defs><rect width="1" height="1" fill="url(#g)"/></svg>"#
        ),
        ink = ink,
    );
    div()
        .absolute()
        .inset_0()
        .child(Picture::new(svg))
        .into_any_element()
}

/// The closing panel's rounded corners and its line, over the light: GPUI cuts what a box holds to its rectangle, so the
/// page's ground is laid over what the light reaches past each corner, and the panel's inset line drawn over both.
fn corners(cx: &App) -> AnyElement {
    const RADIUS: f32 = 20.;
    let tokens = &cx.theme().tokens;
    let (ground, line) = (colour(tokens.n_2), colour(tokens.line));
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (r, reach) = (px(RADIUS), px(RADIUS * 0.552_284_8));
            let ends = [
                (bounds.origin, 1., 1.),
                (bounds.top_right(), -1., 1.),
                (bounds.bottom_left(), 1., -1.),
                (bounds.bottom_right(), -1., -1.),
            ];
            for (corner, across, down) in ends {
                let at = |x, y| corner + point(x * across, y * down);
                let mut path = PathBuilder::fill();
                path.move_to(corner);
                path.line_to(at(r, px(0.)));
                path.cubic_bezier_to(at(px(0.), r), at(r - reach, px(0.)), at(px(0.), r - reach));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, ground);
                }
            }
            window.paint_quad(quad(
                bounds,
                r,
                gpui_kit::transparent_black(),
                px(1.),
                line,
                BorderStyle::Solid,
            ));
        },
    )
    .absolute()
    .inset_0()
    .size_full()
    .into_any_element()
}

/// What's new.
#[derive(IntoElement)]
pub struct WhatsNew {
    id: ElementId,
    release: ReleaseNotes,
    lead: WhatsNewLead,
    from: Option<SharedString>,
    features: Vec<WhatsNewFeature>,
    also: Vec<SharedString>,
    better: Vec<SharedString>,
    follow: Vec<FollowLink>,
    releases: Vec<ReleaseNotes>,
    more: Option<(SharedString, SharedString)>,
    on_coming: Option<Press>,
    style: StyleRefinement,
}

impl WhatsNew {
    /// What's new in `release`, led by `lead`.
    pub fn new(id: impl Into<ElementId>, release: ReleaseNotes, lead: WhatsNewLead) -> WhatsNew {
        WhatsNew {
            id: id.into(),
            release,
            lead,
            from: None,
            features: Vec::new(),
            also: Vec::new(),
            better: Vec::new(),
            follow: Vec::new(),
            releases: Vec::new(),
            more: None,
            on_coming: None,
            style: StyleRefinement::default(),
        }
    }

    /// The version the person updated from, where they updated.
    pub fn from(mut self, from: Option<SharedString>) -> WhatsNew {
        self.from = from;
        self
    }

    /// The rest of what's new, the first two drawn large.
    pub fn features(mut self, features: Vec<WhatsNewFeature>) -> WhatsNew {
        self.features = features;
        self
    }

    /// Where there are no features to draw, the rest of what's new, a line each.
    pub fn also(mut self, also: Vec<SharedString>) -> WhatsNew {
        self.also = also;
        self
    }

    /// What feels better, a line each: the first few.
    pub fn better(mut self, better: Vec<SharedString>) -> WhatsNew {
        self.better = better;
        self
    }

    pub fn follow(mut self, follow: Vec<FollowLink>) -> WhatsNew {
        self.follow = follow;
        self
    }

    /// Every release, newest first, for the foot.
    pub fn releases(mut self, releases: Vec<ReleaseNotes>) -> WhatsNew {
        self.releases = releases;
        self
    }

    /// The changelog on the site, for the releases not listed, from this one back.
    pub fn more(
        mut self,
        href: impl Into<SharedString>,
        from: impl Into<SharedString>,
    ) -> WhatsNew {
        self.more = Some((href.into(), from.into()));
        self
    }

    /// To Coming next.
    pub fn on_coming(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> WhatsNew {
        self.on_coming = Some(Rc::new(on));
        self
    }
}

impl Styled for WhatsNew {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn tile(id: ElementId, one: WhatsNewFeature, size: &'static str, cx: &App) -> El {
    let big = size == "big";
    let line = if big { &one.whole } else { &one.line };
    listed(
        el(&STYLES, "tile").when(size != "small", |tile| tile.class(&STYLES, size)),
        id.clone(),
        "li",
    )
    .when(big, |tile| tile.element(halftone(cx)))
    .when_some(one.icon, |tile, name| {
        let icon = Icon::new(name).size(if big { 20. } else { 17. });
        tile.child(el(&STYLES, "tileIcon").tag("span").element(icon))
    })
    .child(heading(
        &STYLES,
        "tileName",
        sub(&id, "name"),
        HeadingLevel::H3,
        one.name,
    ))
    .child(set(el(&STYLES, "tileLine").tag("p"), line))
    .when_some(one.art, |tile, art| {
        tile.child(feature_art::feature_art(art, &id))
    })
    .when_some(one.way, |tile, way| {
        let press = way.on_press;
        tile.child(
            el(&STYLES, "way").tag("button").styling(
                LinkButton::new(sub(&id, "way"), way.label)
                    .on_click(move |_, window, cx| press(window, cx)),
            ),
        )
    })
}

fn hero(
    id: &ElementId,
    release: &ReleaseNotes,
    from: Option<&SharedString>,
    lead: &WhatsNewLead,
) -> El {
    let t = &words().kit.screens.whats_new;
    let version = el(&STYLES, "version")
        .tag("span")
        .text(release.version.clone());
    let jump = match from {
        None => el(&STYLES, "jump").tag("span").child(version),
        Some(from) => el(&STYLES, "jump")
            .tag("span")
            .on(div()
                .id(sub(id, "jump"))
                .role(Role::Label)
                .aria_label(t.jump(from, &release.version)))
            .observed()
            .child(
                el(&STYLES, "from")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .text(from.clone()),
            )
            .element(Icon::new(IconName::Arrow).size(12.))
            .child(version.attr("aria-hidden", "true")),
    };
    let title = match lead.title.split_once(", ") {
        // What follows the first comma is lit.
        Some((first, others)) => el(&STYLES, "title")
            .tag("h1")
            .on(div()
                .id(sub(id, "title"))
                .role(Role::Heading)
                .aria_level(1)
                .aria_label(lead.title.clone()))
            .observed()
            .text(format!("{first}, "))
            .child(el(&STYLES, "titleLit").tag("span").text(others.to_owned())),
        None => heading(
            &STYLES,
            "title",
            sub(id, "title"),
            HeadingLevel::H1,
            lead.title.clone(),
        ),
    };
    el(&STYLES, "hero")
        .tag("header")
        .on(div().id(sub(id, "hero")).role(Role::Banner))
        .observed()
        .child(
            el(&STYLES, "glow").element(
                Light::new(sub(id, "light"))
                    .height(0.8)
                    .motion(LightMotion::Drift),
            ),
        )
        .child(
            el(&STYLES, "heroIn")
                .element(HalftoneMark::new(sub(id, "mark")).size(58.))
                .child(
                    el(&STYLES, "eyebrow")
                        .tag("p")
                        .child(jump)
                        .child(El::new().tag("span").text(dated(&release.date))),
                )
                .child(title)
                .child(el(&STYLES, "why").tag("p").text(lead.why.clone())),
        )
}

fn follows(
    id: &ElementId,
    follow: &[FollowLink],
    on_coming: Option<Press>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let t = &words().kit.screens.whats_new;
    let links: Vec<El> = (follow.iter().enumerate())
        .filter_map(|(at, one)| {
            let says = match one.kind {
                FollowKind::Github => t.follows.github,
                FollowKind::Discord => t.follows.discord,
                FollowKind::X => t.follows.x,
                FollowKind::Linkedin => t.follows.linkedin,
            };
            let name = format!("{says} {}", one.handle).into();
            let way = ElementId::from((id.clone(), format!("follow-{at}")));
            let link = link(
                &STYLES,
                "social",
                sub(&way, "link"),
                &one.href,
                name,
                window,
                cx,
            )?;
            let link = link
                .child(
                    el(&STYLES, "socialMark")
                        .tag("span")
                        .child(follow_mark(one.kind)),
                )
                .child(
                    el(&STYLES, "socialWords")
                        .tag("span")
                        .child(El::new().tag("b").text(says))
                        .child(El::new().tag("span").text(one.handle.clone())),
                )
                .child(
                    el(&STYLES, "socialOut")
                        .tag("svg")
                        .styling(Icon::new(IconName::External).size(12.)),
                );
            Some(listed(El::new(), way, "li").child(link))
        })
        .collect();
    region(&STYLES, "follow", sub(id, "follow"), t.follow)
        .child(
            el(&STYLES, "followGlow")
                .element(
                    Light::new(sub(id, "dawn"))
                        .height(0.8)
                        .motion(LightMotion::Drift),
                )
                .element(dawn(cx))
                .element(corners(cx)),
        )
        .child(
            el(&STYLES, "followIn")
                .child(heading(
                    &STYLES,
                    "followTitle",
                    sub(id, "follow-title"),
                    HeadingLevel::H2,
                    t.follow,
                ))
                .child(el(&STYLES, "followLine").tag("p").text(t.follow_line))
                .child(listed(el(&STYLES, "socials"), sub(id, "socials"), "ul").children(links))
                .when_some(on_coming, |foot, coming| {
                    foot.child(
                        el(&STYLES, "coming").tag("button").styling(
                            LinkButton::new(sub(id, "coming"), t.coming)
                                .on_click(move |_, window, cx| coming(window, cx)),
                        ),
                    )
                }),
        )
}

impl RenderOnce for WhatsNew {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, id) = (&words().kit.screens.whats_new, self.id);
        let from = self.from.as_ref();
        let hero = hero(&id, &self.release, from, &self.lead);
        let picture = self.lead.picture.map(|(title, drawing)| {
            region(&STYLES, "band", sub(&id, "lead"), title.to_uppercase())
                .class(&STYLES, "where")
                .child(capitals(&STYLES, "kicker", sub(&id, "lead-title"), title))
                .element(drawing)
        });
        let count = self.features.len();
        let band = |name: &'static str, title: SharedString| {
            region(&STYLES, "band", sub(&id, name), title.clone()).child(heading(
                &STYLES,
                "sectionTitle",
                (sub(&id, name), "title").into(),
                HeadingLevel::H2,
                title,
            ))
        };
        let item = |list: &'static str, at: usize| (sub(&id, list), at.to_string()).into();
        let also = (count > 0 || !self.also.is_empty()).then(|| {
            let list = match count > 0 {
                true => {
                    let tiles: Vec<El> = (self.features.into_iter().enumerate())
                        .map(|(i, one)| tile(item("tiles", i), one, size_of(i, count), cx))
                        .collect();
                    listed(el(&STYLES, "tiles"), sub(&id, "tiles"), "ul").children(tiles)
                }
                false => {
                    let lines = self.also.iter().enumerate().map(|(i, line)| {
                        let (name, rest) = named(line);
                        let li = listed(El::new(), item("also", i), "li");
                        let li = match name {
                            Some(name) => li.child(El::new().tag("b").text(format!("{name}. "))),
                            None => li,
                        };
                        set(li, &rest)
                    });
                    listed(el(&STYLES, "alsoList"), sub(&id, "also"), "ul").children(lines)
                }
            };
            band("new", t.also(&self.release.version).into()).child(list)
        });
        let better = (!self.better.is_empty()).then(|| {
            let lines = self.better.iter().enumerate().map(|(i, line)| {
                listed(El::new(), item("felt", i), "li").child(set(El::new().tag("span"), line))
            });
            band("better", t.better.into())
                .child(listed(el(&STYLES, "felt"), sub(&id, "felt"), "ul").children(lines))
        });
        let follow = follows(&id, &self.follow, self.on_coming, window, cx);
        let more = self.more.as_ref().map(|(href, from)| (href, from));
        let releases = releases::releases(&id, &self.releases, from, more, window, cx);
        el(&STYLES, "page")
            .on(div().id(id.clone()).overflow_y_scroll())
            .refine(&self.style)
            .child(hero)
            .when_some(picture, El::child)
            .when_some(also, El::child)
            .when_some(better, El::child)
            .child(follow)
            .child(el(&STYLES, "foot").when_some(releases, El::child))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_row_of_tiles_is_filled() {
        let sizes = |n| (0..n).map(|i| size_of(i, n)).collect::<Vec<_>>();
        assert_eq!(sizes(2), ["big", "big"]);
        assert_eq!(sizes(3), ["big", "big", "wide"]);
        assert_eq!(sizes(4), ["big", "big", "big", "big"]);
        assert_eq!(sizes(5), ["big", "big", "small", "small", "small"]);
        assert_eq!(sizes(6), ["big", "big", "small", "small", "small", "wide"]);
    }

    #[test]
    fn a_mask_is_whole_at_its_middle_and_gone_past_its_edge() {
        assert_eq!(masked(0., 0., 0.34, 1.), 1.);
        assert_eq!(masked(1., 0., 0.34, 1.), 0.);
        assert_eq!(masked(0., 0.35, 0., 0.7), 0.5);
    }
}
