//! `outputs/PostScreenshots`: a task's screenshots, as they are now, in one comment on its pull request: a quiet line
//! at the end of What it looks like's heading that says where they stand there, and opens a sheet of them, each ticked
//! to go or left out, with the press that posts them or brings the comment up to date. What is left out is the
//! consumer's to keep, per pull request; the sheet only drafts it until it is posted.

use std::{collections::HashSet, rc::Rc};

use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    dom::safe_href,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    primitives::{
        Align, Button, ButtonProps, ButtonSize, InitialFocus, LinkButton, OpenWith, Opening,
        Placement, Popover, Pressable, Problem, ProblemSize, Tooltip, VisuallyHidden,
    },
};
use althar_kit_reads::{
    lightbox::{Fit, ImageView},
    shell::ImageRef,
};
use althar_words::{Part, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Toggled, Window,
    div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("outputs/PostScreenshots/PostScreenshots.module.css");

/// Where the pull request's comment stands against the screenshots shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PostStanding {
    #[default]
    Unposted,
    Posted,
    Changed,
    Synced,
}

const STANDINGS: [PostStanding; 4] = [
    PostStanding::Unposted,
    PostStanding::Posted,
    PostStanding::Changed,
    PostStanding::Synced,
];

/// One screenshot.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PostShot {
    /// The view's own key, which stays the same as its picture is taken again.
    pub key: SharedString,
    pub caption: SharedString,
    #[serde(flatten)]
    pub image: ImageRef,
}

/// What a story's JSON gives it, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PostScreenshotsProps {
    pub standing: PostStanding,
    /// The pull request, formatted: PR #142, MR !12.
    pub pull_request: SharedString,
    /// What Outputs shows under What it looks like, in its order.
    pub shots: Vec<PostShot>,
    /// The keys left out of this pull request.
    pub left_out: Vec<SharedString>,
    /// With `Changed`: how many screenshots differ from what the pull request shows.
    pub changed: Option<f64>,
    /// Where they go, formatted: a comment on acme/web #142.
    pub destination: SharedString,
    /// The comment on the host, once posted.
    pub comment_url: Option<SharedString>,
    /// The host, for the link's words: GitHub.
    pub host: Option<SharedString>,
    /// Posting is under way.
    pub posting: bool,
    /// Why the last post didn't go.
    pub error: Option<SharedString>,
    pub default_open: bool,
}

type OnPost = Rc<dyn Fn(Vec<SharedString>, &mut Window, &mut App)>;
type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// What it keeps across frames: whether the sheet is open, what it drafts left out, and on what that draft was made.
struct Kept {
    open: bool,
    draft: HashSet<SharedString>,
    missing: bool,
    basis: (bool, Vec<SharedString>),
}

/// The line, and the sheet it opens.
#[derive(IntoElement)]
pub struct PostScreenshots {
    id: ElementId,
    props: PostScreenshotsProps,
    open: Option<bool>,
    on_open_change: Option<OnOpenChange>,
    on_post: Option<OnPost>,
}

impl PostScreenshots {
    pub fn new(id: impl Into<ElementId>, props: PostScreenshotsProps) -> PostScreenshots {
        PostScreenshots {
            id: id.into(),
            props,
            open: None,
            on_open_change: None,
            on_post: None,
        }
    }

    pub fn open(mut self, open: bool) -> PostScreenshots {
        self.open = Some(open);
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> PostScreenshots {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// Posts them, or brings the comment up to date, with these keys left out (those among the shots, in their order).
    /// Without it, no press.
    pub fn on_post(
        mut self,
        on: impl Fn(Vec<SharedString>, &mut Window, &mut App) + 'static,
    ) -> PostScreenshots {
        self.on_post = Some(Rc::new(on));
        self
    }
}

/// What the line says of one standing.
fn line_of(standing: PostStanding, props: &PostScreenshotsProps, out: usize) -> String {
    let text = &words().kit.outputs.post_screenshots;
    let pr = props.pull_request.as_ref();
    let line = match standing {
        PostStanding::Unposted => text.post(pr),
        PostStanding::Posted => text.posted(pr),
        PostStanding::Changed => text.update(pr, props.changed),
        PostStanding::Synced => text.synced(pr),
    };
    match out {
        0 => line,
        out => text.with_left_out(&line, out as f64),
    }
}

impl RenderOnce for PostScreenshots {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.outputs.post_screenshots;
        let id = self.id;
        let props = self.props;
        let default_open = props.default_open;
        let left_out = props.left_out.clone();
        let kept = window.use_keyed_state((id.clone(), "post"), cx, |_, _| Kept {
            open: default_open,
            draft: left_out.iter().cloned().collect(),
            missing: false,
            basis: (false, Vec::new()),
        });
        let open = self.open.unwrap_or(kept.read(cx).open);
        // What the sheet drafts: the given ones left out, again each time it opens or they change.
        if kept.read(cx).basis != (open, left_out.clone()) {
            kept.update(cx, |kept, _| {
                kept.basis = (open, left_out.clone());
                if open {
                    kept.draft = left_out.iter().cloned().collect();
                    kept.missing = false;
                }
            });
        }
        let (draft, missing) = {
            let kept = kept.read(cx);
            (kept.draft.clone(), kept.missing)
        };

        let out_now = left_out
            .iter()
            .filter(|key| props.shots.iter().any(|shot| &shot.key == *key))
            .count();
        let going = props
            .shots
            .iter()
            .filter(|shot| !draft.contains(&shot.key))
            .count();

        // Every standing's words in one cell, the others unseen, so the heading keeps its width as it changes.
        let lines = el(&STYLES, "lines")
            .tag("span")
            .children(STANDINGS.into_iter().map(|one| {
                let shown = one == props.standing;
                let mut line = el(&STYLES, "line").tag("span");
                if !shown {
                    line = line.class(&STYLES, "unseen").attr("aria-hidden", "true");
                }
                if one == PostStanding::Posted {
                    line = line.child(
                        El::new()
                            .tag("svg")
                            .class(&STYLES, "tick")
                            .styling(Icon::new(IconName::Check).size(11.)),
                    );
                }
                line.text(line_of(one, &props, out_now))
            }));
        let trigger = LinkButton::new((id.clone(), "line"), "")
            .class(&STYLES, "trigger")
            .aria_label(line_of(props.standing, &props, out_now))
            .trailing(lines);

        // What goes where, the count set to keep its width.
        let digits = props.shots.len().to_string().len();
        let count = el(&STYLES, "n")
            .tag("span")
            .style("min-width", format!("{digits}ch"))
            .text(going.to_string());
        let goes = text
            .goes(count, going as f64, &props.destination)
            .into_iter()
            .fold(el(&STYLES, "goes").tag("p"), |goes, part| match part {
                Part::Words(words) => goes.text(words.into_owned()),
                Part::Item(count) => goes.child(count),
            });

        let grid = el(&STYLES, "grid")
            .id((id.clone(), "grid"))
            .on(div().id((id.clone(), "grid")))
            .finish(|grid| grid.into_any_element())
            .children(props.shots.iter().map(|shot| {
                let on = !draft.contains(&shot.key);
                El::new()
                    .style("display", "contents")
                    .element(thumb(&id, shot, on, &kept, window, cx))
            }));

        let href = safe_href(props.comment_url.as_deref());
        let on_post = self.on_post;
        let missing_said: SharedString = text.none.into();
        let foot = (on_post.is_some() || href.is_some()).then(|| {
            let mut foot = el(&STYLES, "foot");
            if let Some(href) = href {
                let link: ElementId = (id.clone(), "open").into();
                let said = text.open(props.host.as_deref());
                foot = foot.child(
                    el(&STYLES, "open")
                        .tag("a")
                        .id(link.clone())
                        .on(div()
                            .id(link)
                            .role(Role::Link)
                            .tab_index(0)
                            .cursor_pointer()
                            .aria_label(SharedString::from(format!("{said} {}", text.new_tab)))
                            .on_click(move |_, _, cx| althar_kit::links::open(&href, cx)))
                        .observed()
                        .text(said)
                        .element(VisuallyHidden::new(format!(" {}", text.new_tab))),
                );
            }
            if let Some(on_post) = on_post {
                let keys: Vec<SharedString> =
                    props.shots.iter().map(|shot| shot.key.clone()).collect();
                let kept = kept.clone();
                let mut button = Button::new(
                    (id.clone(), "confirm"),
                    if props.standing == PostStanding::Unposted {
                        text.confirm_post(going as f64, &props.pull_request)
                    } else {
                        text.confirm_update(&props.pull_request)
                    },
                )
                .props(ButtonProps {
                    size: ButtonSize::Small,
                    ..ButtonProps::default()
                })
                .busy(props.posting)
                .on_click(move |_, window, cx| {
                    let (out, none): (Vec<SharedString>, bool) = {
                        let draft = &kept.read(cx).draft;
                        (
                            keys.iter()
                                .filter(|key| draft.contains(*key))
                                .cloned()
                                .collect(),
                            keys.iter().all(|key| draft.contains(key)),
                        )
                    };
                    kept.update(cx, |kept, cx| {
                        kept.missing = none;
                        cx.notify();
                    });
                    if !none {
                        on_post(out, window, cx);
                    }
                });
                if missing {
                    button = button.description(missing_said.clone());
                }
                let mut end = el(&STYLES, "end").tag("span");
                if missing {
                    end = end.child(
                        el(&STYLES, "missing").tag("span").element(
                            Problem::new((id.clone(), "missing"), missing_said.clone())
                                .size(ProblemSize::Small),
                        ),
                    );
                }
                foot = foot.child(end.element(button));
            }
            foot
        });

        let sheet = el(&STYLES, "sheet")
            .child(goes)
            .child(grid)
            .when_some(props.error.clone(), |sheet, error| {
                sheet.element(Problem::new((id.clone(), "error"), error).size(ProblemSize::Small))
            })
            .when_some(foot, |sheet, foot| sheet.child(foot));

        let given = self.on_open_change;
        let state = kept.clone();
        Popover::new(
            (id.clone(), "popover"),
            trigger,
            text.sheet(&props.pull_request),
        )
        .placement(Placement::Below)
        .align(Align::End)
        .width(380.)
        .initial_focus(InitialFocus::Panel)
        .open(open)
        .on_open_change(move |next, window, cx| {
            state.update(cx, |kept, cx| {
                kept.open = next;
                cx.notify();
            });
            if let Some(given) = &given {
                given(next, window, cx);
            }
        })
        .child(sheet)
    }
}

/// One screenshot, small: a checkbox, its caption in a tooltip.
fn thumb(
    id: &ElementId,
    shot: &PostShot,
    on: bool,
    kept: &gpui_kit::Entity<Kept>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let text = &words().kit.outputs.post_screenshots;
    let box_id: ElementId = (id.clone(), shot.key.clone()).into();
    let name = SharedString::from(text.include(&shot.caption));
    let toggle = {
        let (kept, key) = (kept.clone(), shot.key.clone());
        move |cx: &mut App| {
            kept.update(cx, |kept, cx| {
                if !kept.draft.remove(&key) {
                    kept.draft.insert(key.clone());
                } else {
                    kept.missing = false;
                }
                cx.notify();
            })
        }
    };
    let forced = forced::take(Kind::new("button").role("checkbox"));
    let focus = focus_handle(&box_id, window, cx);
    let (checkbox, pointer) = Pressable {
        focus: Some(focus.clone()),
        on_click: Some(Rc::new(move |_, _, cx| toggle(cx))),
        ..Pressable::new(box_id.clone(), name, forced)
    }
    .build(window, cx);

    let mut frame = el(&STYLES, "frame").tag("span");
    if let (Some(width), Some(height)) = (shot.image.width, shot.image.height) {
        frame = frame.style("aspect-ratio", format!("{width} / {height}"));
    }
    let mut mark = el(&STYLES, "box").tag("span").attr("aria-hidden", "true");
    if on {
        mark = mark.child(
            el(&STYLES, "mark")
                .tag("span")
                .glyph(Icon::new(IconName::Check).size(9.)),
        );
    }
    let button = el(&STYLES, "thumb")
        .tag("button")
        .when(!on, |thumb| thumb.class(&STYLES, "out"))
        .attr("role", "checkbox")
        .attr("aria-checked", if on { "true" } else { "false" })
        .pointer(pointer)
        .on(checkbox.role(Role::CheckBox).aria_toggled(if on {
            Toggled::True
        } else {
            Toggled::False
        }))
        .observed()
        .child(
            frame.child(
                ImageView::new(shot.image.clone())
                    .of(box_id.clone())
                    .thumb(true)
                    .fit(Fit::Cover)
                    .el(),
            ),
        )
        .child(mark);
    Tooltip::new(
        (id.clone(), SharedString::from(format!("tip-{}", shot.key))),
        OpenWith(Box::new(move |_: Opening| {
            (button.into_any_element(), true)
        })),
        shot.caption.clone(),
    )
    .focus(&focus)
    .placement(Placement::Above)
    .into_any_element()
}
