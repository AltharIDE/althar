//! Althar's own page, a tab like a project's (the renderer's `features/news/AltharPage.tsx`): its bar, saying whether this
//! is the newest Althar, and its two views. What's new, this release on the light, from the version the person updated
//! from; Coming next, the roadmap for them to shape. Opening it is looking at the update.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    foundations::{IconName, Logo, TaskStatus},
    primitives::SegmentedOption,
};
use althar_kit_chrome::{
    task_header::TaskHeader,
    title_bar::{Lights, TitleBar, TitleBarProps},
};
use althar_kit_screens::{
    ComingNext, FeatureArt, FeatureWay, FollowKind, FollowLink, ReleaseNotes, RoadmapItem,
    RoadmapPicture, RoadmapStage, WhatsNew, WhatsNewFeature, WhatsNewLead, YourWorkers,
    whats_new::{ChangeKind as KitChange, ReleaseChange},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};

use super::News;
use super::notes::{self, Art, ChangeKind, Feature, Release, Stage};
use crate::host::Hosted;
use crate::styles;
use crate::views::{Goes, Going};

static STYLES: Module = styles::module("renderer/features/news/AltharPage.module.css");

/// The releases listed at the page's foot; the site has the rest.
const LISTED: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    New,
    Coming,
}

pub struct NewsScreen {
    news: Rc<News>,
    host: Hosted,
    goes: Goes,
    view: View,
}

impl NewsScreen {
    pub fn new(news: Rc<News>, host: Hosted, goes: Goes) -> NewsScreen {
        NewsScreen {
            news,
            host,
            goes,
            view: View::New,
        }
    }

    /// Shown, it is looked at.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<NewsScreen>) {
        if shown {
            self.news.look();
        }
        cx.notify();
    }

    fn bar(&self, cx: &mut Context<NewsScreen>) -> TitleBar {
        let t = &words().app.projects.althar_page;
        let me = cx.entity().downgrade();
        let ready = self.host.update().and_then(|update| update.ready);
        let state = match ready {
            Some(version) => t.ready(&version).into(),
            None => SharedString::from(t.up_to_date),
        };
        let face = |value: &'static str, label: &'static str| SegmentedOption {
            value: value.into(),
            label: label.into(),
            icon: None,
            disabled: false,
            kbd: None,
            tooltip: None,
            dot: None,
            dot_label: None,
        };
        let faces = vec![face("new", t.whats_new), face("coming", t.coming_next)];
        let on = match self.view {
            View::New => "new",
            View::Coming => "coming",
        };
        let header = TaskHeader::new("althar-header", t.name, TaskStatus::Done)
            .state(state)
            .faces(faces, on)
            .faces_label(t.views)
            .on_face(move |face, _, cx| {
                let view = match face.as_ref() {
                    "coming" => View::Coming,
                    _ => View::New,
                };
                let _ = me.update(cx, |this, cx| this.set_view(view, cx));
            });
        let name = el(&STYLES, "crumb")
            .tag("h1")
            .on(div()
                .id("althar-name")
                .role(Role::Heading)
                .aria_level(1)
                .aria_label(t.name))
            .observed()
            .child(
                el(&STYLES, "crumbName")
                    .tag("span")
                    .element(Logo::new().size(18.))
                    .text(t.name),
            );
        let props = TitleBarProps {
            lights: Lights::None,
            ..TitleBarProps::default()
        };
        TitleBar::new("althar-bar", props).child(name).end(header)
    }

    fn set_view(&mut self, view: View, cx: &mut Context<NewsScreen>) {
        self.view = view;
        cx.notify();
    }

    fn whats_new(&self, release: &Release, cx: &mut Context<NewsScreen>) -> WhatsNew {
        let lead = notes::lead_of(release);
        let pictures = &words().app.projects.althar_page.pictures;
        // What the app draws for a release's lead, by the site's name for its picture.
        let picture = (lead.picture.as_deref())
            .filter(|name| *name == "home")
            .and_then(|name| pictures.get(name))
            .map(|title| {
                let drawing = YourWorkers::new("your-workers").into_any_element();
                (SharedString::from(title), drawing)
            });
        let features = notes::features_of(release, &lead.covers);
        let also = match features.is_empty() {
            true => notes::also_of(release, &lead.covers),
            false => Vec::new(),
        };
        let features = features.into_iter().map(|one| self.tile(one)).collect();
        let releases = notes::releases();
        let at = (releases.iter())
            .position(|one| one.version == release.version)
            .unwrap_or(0);
        let me = cx.entity().downgrade();
        let texts = |lines: Vec<String>| lines.into_iter().map(SharedString::from).collect();
        let mut page = WhatsNew::new(
            "whats-new",
            notes_of(release),
            WhatsNewLead {
                title: lead.title.into(),
                why: lead.why.into(),
                picture,
            },
        )
        .from(self.news.from().map(SharedString::from))
        .features(features)
        .also(texts(also))
        .better(texts(notes::better_of(release)))
        .follow(follow())
        .releases(
            releases
                .iter()
                .skip(at)
                .take(LISTED)
                .map(notes_of)
                .collect(),
        )
        .on_coming(move |_, cx| {
            let _ = me.update(cx, |this, cx| this.set_view(View::Coming, cx));
        });
        if let Some(rest) = releases.get(at + LISTED) {
            page = page.more(notes::links().changelog.clone(), rest.version.clone());
        }
        page
    }

    fn tile(&self, one: Feature) -> WhatsNewFeature {
        let drawn = one.art.map(|art| match art {
            Art::ComputerUse => (IconName::Viewport, FeatureArt::ComputerUse),
            Art::Artifacts => (IconName::Canvas, FeatureArt::Artifacts),
            Art::Goals => (IconName::Pin, FeatureArt::Goals),
            Art::Agents => (IconName::Agents, FeatureArt::Agents),
            Art::Terminals => (IconName::Terminal, FeatureArt::Terminals),
            Art::BringIn => (IconName::Download, FeatureArt::BringIn),
        });
        let way = one.way.map(|(label, section)| {
            let goes = self.goes.clone();
            FeatureWay {
                label: label.into(),
                on_press: Rc::new(move |_: &mut Window, cx: &mut App| {
                    goes.tell(Going::OpenSettings(Some(section.to_owned())), cx);
                }),
            }
        });
        WhatsNewFeature {
            name: one.name.into(),
            line: one.line.into(),
            whole: one.whole.into(),
            icon: drawn.map(|(icon, _)| icon),
            art: drawn.map(|(_, art)| art),
            way,
        }
    }
}

fn notes_of(release: &Release) -> ReleaseNotes {
    let change = |one: &notes::Change| ReleaseChange {
        kind: match one.kind {
            ChangeKind::New => KitChange::New,
            ChangeKind::Improved => KitChange::Improved,
            ChangeKind::Fixed => KitChange::Fixed,
        },
        text: one.text.clone().into(),
    };
    ReleaseNotes {
        version: release.version.clone().into(),
        date: release.date.clone().into(),
        title: release.title.clone().into(),
        changes: release.changes.iter().map(change).collect(),
    }
}

/// Where Althar is followed.
fn follow() -> Vec<FollowLink> {
    let links = notes::links();
    let one = |kind, href: &str, handle: &'static str| FollowLink {
        kind,
        href: href.to_owned().into(),
        handle: handle.into(),
    };
    let server = words().app.projects.release_notes.server;
    vec![
        one(FollowKind::Github, &links.repository, "AltharIDE/althar"),
        one(FollowKind::Discord, &links.community, server),
        one(FollowKind::X, &links.x, "@GetAlthar"),
        one(FollowKind::Linkedin, &links.linkedin, "althar-ai"),
    ]
}

fn coming() -> ComingNext {
    let items = notes::roadmap().into_iter().map(|one| RoadmapItem {
        title: one.title.into(),
        detail: one.detail.into(),
        stage: match one.stage {
            Stage::Now => RoadmapStage::Now,
            Stage::Next => RoadmapStage::Next,
            Stage::Later => RoadmapStage::Later,
        },
        picture: one.picture.and_then(|name| match name {
            "phone" => Some(RoadmapPicture::Phone),
            "trigger" => Some(RoadmapPicture::Trigger),
            "simulator" => Some(RoadmapPicture::Simulator),
            "knowledge" => Some(RoadmapPicture::Knowledge),
            "installer" => Some(RoadmapPicture::Installer),
            "team" => Some(RoadmapPicture::Team),
            _ => None,
        }),
        say: one.say.into(),
    });
    let links = notes::links();
    let (suggest, talk) = (links.issues.clone(), links.community.clone());
    ComingNext::new("coming-next", items.collect(), suggest, talk)
}

impl Render for NewsScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<NewsScreen>) -> impl IntoElement {
        let bar = self.bar(cx);
        // Each view has a scroll of its own, by its page's id.
        let shown: Option<AnyElement> = match self.view {
            View::Coming => Some(coming().size_full().into_any_element()),
            View::New => (self.news.release())
                .map(|release| self.whats_new(release, cx).size_full().into_any_element()),
        };
        let mut view = el(&STYLES, "view");
        if let Some(shown) = shown {
            view = view.element(shown);
        }
        el(&STYLES, "page")
            .child(el(&STYLES, "bar").styling(bar))
            .child(view)
    }
}
