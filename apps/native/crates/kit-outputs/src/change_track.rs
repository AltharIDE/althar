//! `outputs/ChangeSet/ChangeTrack`: a change across several repositories, merged in an order, as a track of stops:
//! each repository's pull request, its node (its place, a spinner while it merges, a check once merged), and one line
//! of where it stands; then its review, what can be done with it, and its files, one repository's at a time or all.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::safe_href::safe_href,
    foundations::{BrandMark, CodeHost, Icon, IconName, vocabulary::CheckState},
    primitives::{
        Button, ButtonSize, ButtonVariant, ChangeCheck, ChangedFile, Delta, Problem, ProblemSize,
        ProblemWords, Segmented, SegmentedOption, Spinner, SpinnerSize,
    },
};
use althar_words::{args::Went, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    ChangeFiles, ChangeReview, ChecksWent, OpenFile,
    change_set::{ChecksWords, checks_line_of},
    merge_needs::SET,
    review_line,
};

static STYLES: Module = Module::new("outputs/ChangeSet/ChangeTrack.module.css");

/// The tab of every repository's files.
const ALL: &str = " all";

/// Which it is among them: two repositories of different owners may have one name.
fn key_of(stop: &TrackStop) -> SharedString {
    format!("{}{}", stop.name, stop.number).into()
}

/// Where a stop of the track stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackStanding {
    Draft,
    Open,
    Queued,
    Merging,
    Waiting,
    Merged,
    Refused,
}

/// One repository's pull request on the track.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TrackStop {
    pub name: SharedString,
    pub number: SharedString,
    #[serde(default)]
    pub url: Option<SharedString>,
    #[serde(default)]
    pub host: Option<CodeHost>,
    pub standing: TrackStanding,
    #[serde(default)]
    pub target: Option<SharedString>,
    #[serde(default)]
    pub checks: Option<Vec<ChangeCheck>>,
    #[serde(default)]
    pub went: Option<ChecksWent>,
    #[serde(default)]
    pub conflicts: bool,
    #[serde(default)]
    pub refused: Option<SharedString>,
    pub files: Vec<ChangedFile>,
    #[serde(default)]
    pub folder: Option<SharedString>,
}

/// What a story's JSON gives a track beside its slots and handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeTrackProps {
    pub stops: Vec<TrackStop>,
    #[serde(default)]
    pub review: Option<ChangeReview>,
    #[serde(default)]
    pub diff_key: Option<SharedString>,
    #[serde(default = "six")]
    pub folders: usize,
}

fn six() -> usize {
    6
}

/// What a press does.
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// A change across several repositories, as a track.
#[derive(IntoElement)]
pub struct ChangeTrack {
    id: ElementId,
    props: ChangeTrackProps,
    parted: Vec<Option<AnyElement>>,
    actions: Vec<AnyElement>,
    error: Option<ProblemWords>,
    on_review_diff: Option<Act>,
    on_open_file: Option<OpenFile>,
    label: Option<SharedString>,
    style: StyleRefinement,
}

impl ChangeTrack {
    pub fn new(id: impl Into<ElementId>, props: ChangeTrackProps) -> ChangeTrack {
        let parted = props.stops.iter().map(|_| None).collect();
        ChangeTrack {
            id: id.into(),
            props,
            parted,
            actions: Vec::new(),
            error: None,
            on_review_diff: None,
            on_open_file: None,
            label: None,
            style: StyleRefinement::default(),
        }
    }

    /// What a stop's line says puts its parting right (`parted`), by its place on the track.
    pub fn parted(mut self, at: usize, parted: impl IntoElement) -> ChangeTrack {
        if let Some(slot) = self.parted.get_mut(at) {
            *slot = Some(parted.into_any_element());
        }
        self
    }

    /// What the change is, by which its card is known: the task's title.
    pub fn label(mut self, label: impl Into<SharedString>) -> ChangeTrack {
        self.label = Some(label.into());
        self
    }

    pub fn actions(mut self, actions: impl IntoIterator<Item = AnyElement>) -> ChangeTrack {
        self.actions = actions.into_iter().collect();
        self
    }

    pub fn error(mut self, error: impl Into<ProblemWords>) -> ChangeTrack {
        self.error = Some(error.into());
        self
    }

    pub fn on_review_diff(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ChangeTrack {
        self.on_review_diff = Some(Rc::new(on));
        self
    }

    pub fn on_open_file(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> ChangeTrack {
        self.on_open_file = Some(Rc::new(on));
        self
    }
}

impl Styled for ChangeTrack {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Stopped: refused, or, not merged, parted, in conflict or failing a check.
fn stopped(stop: &TrackStop, parted: bool) -> bool {
    stop.standing == TrackStanding::Refused
        || (stop.standing != TrackStanding::Merged
            && (parted
                || stop.conflicts
                || stop
                    .checks
                    .iter()
                    .flatten()
                    .any(|check| check.state == CheckState::Failed)))
}

/// A stop's node's class.
fn node_of(stop: &TrackStop, parted: bool) -> &'static str {
    match stop.standing {
        TrackStanding::Merged => "stop merged",
        TrackStanding::Merging => "stop merging",
        _ if stopped(stop, parted) => "stop stopped",
        TrackStanding::Draft => "stop draft",
        TrackStanding::Waiting => "stop waiting",
        _ => "stop",
    }
}

/// A stop's one line of where it stands.
fn line(
    id: &ElementId,
    stop: &TrackStop,
    before: Option<&TrackStop>,
    parted: Option<AnyElement>,
) -> Option<El> {
    let w = &words().kit.outputs.change_track;
    let target = stop.target.as_deref().unwrap_or("main");
    let said = |tone: &'static str, mark: El, said: String, how: Option<El>| {
        el(&SET, "line")
            .class(&STYLES, "sentence")
            .class(&SET, tone)
            .tag("p")
            .child(el(&SET, "mark").tag("span").child(mark))
            .child(
                el(&STYLES, "said")
                    .tag("span")
                    .text(said)
                    .when_some(how, |said, how| {
                        said.child(how.class(&SET, "went").tag("span"))
                    }),
            )
    };
    let icon = |name: IconName| El::new().glyph(Icon::new(name).size(12.));
    let dash = || el(&STYLES, "dash").tag("span");
    let parted_el = parted.map(|parted| El::new().element(parted));
    Some(match stop.standing {
        TrackStanding::Merged => said(
            "good",
            icon(IconName::Check),
            w.merged(target),
            stop.went.map(|went| {
                El::new().text(w.went(&Went {
                    pushes: went.pushes as f64,
                    fixes: went.fixes as f64,
                }))
            }),
        ),
        TrackStanding::Merging => said("quiet", dash(), w.merging(target), None),
        TrackStanding::Waiting => said(
            "quiet",
            dash(),
            match before {
                None => w.merging(target),
                Some(before) => w.after(&before.name),
            },
            None,
        ),
        TrackStanding::Refused => said(
            "bad",
            icon(IconName::Close),
            w.refused(stop.refused.as_deref()),
            parted_el,
        ),
        _ if parted_el.is_some() => {
            said("bad", icon(IconName::Close), w.parted.to_owned(), parted_el)
        }
        _ if stop.conflicts => said("bad", icon(IconName::Close), w.conflicts(target), None),
        _ => checks_line_of(
            &(
                id.clone(),
                SharedString::from(format!("stop-{}", key_of(stop))),
            )
                .into(),
            stop.checks.as_deref()?,
            stop.went,
            ChecksWords::Track(&stop.name),
        ),
    })
}

impl RenderOnce for ChangeTrack {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let w = &words().kit.outputs.change_track;
        let id = self.id;
        let props = self.props;
        let chosen =
            window.use_keyed_state((id.clone(), "chosen"), cx, |_, _| SharedString::from(ALL));
        let chose = chosen.read(cx).clone();
        let with_files: Vec<&TrackStop> = props
            .stops
            .iter()
            .filter(|stop| !stop.files.is_empty())
            .collect();
        // One repository's files, while it still has some; else every repository's.
        let one = with_files
            .iter()
            .find(|stop| key_of(stop) == chose)
            .copied();
        // By its name, and its pull request too where another has the same.
        let labelled = |stop: &TrackStop| -> SharedString {
            let named = with_files.iter().filter(|other| other.name == stop.name);
            match named.count() > 1 {
                true => w.named(&stop.name, &stop.number).into(),
                false => stop.name.clone(),
            }
        };
        let shown: Vec<&TrackStop> = match one {
            Some(one) => vec![one],
            None => with_files.clone(),
        };
        let files: Vec<ChangedFile> = shown.iter().flat_map(|stop| stop.files.clone()).collect();
        // Every bar on one scale, whichever is shown.
        let most = with_files
            .iter()
            .flat_map(|stop| stop.files.iter().map(|file| file.add + file.del))
            .max()
            .unwrap_or(1)
            .max(1);
        let acting = !self.actions.is_empty();
        let many = self.actions.len() > 2;
        let open = self.on_open_file.clone();
        let whole = move |stop: &TrackStop| -> Option<OpenFile> {
            let open = open.clone()?;
            let folder = stop.folder.clone();
            Some(Rc::new(
                move |path: &str, window: &mut Window, cx: &mut App| {
                    let path = match &folder {
                        Some(folder) => format!("{folder}/{path}"),
                        None => path.to_owned(),
                    };
                    open(&path, window, cx)
                },
            ))
        };
        // Into one repository's diff, from its first file; into the whole diff from them all.
        let to_diff: Option<Act> = match one {
            None => self.on_review_diff.clone(),
            Some(one) => {
                let mut sorted = one.files.clone();
                sorted.sort_by(|a, b| a.path.cmp(&b.path));
                match (sorted.first(), whole(one)) {
                    (Some(first), Some(open)) => {
                        let path = first.path.clone();
                        Some(Rc::new(move |window: &mut Window, cx: &mut App| {
                            open(&path, window, cx)
                        }))
                    }
                    _ => None,
                }
            }
        };
        let mut parted = self.parted;
        let stops: Vec<El> = props
            .stops
            .iter()
            .enumerate()
            .map(|(at, stop)| {
                let parted_here = parted.get_mut(at).and_then(Option::take);
                let has_parted = parted_here.is_some();
                let word = match stop.standing {
                    TrackStanding::Draft => Some(w.draft),
                    TrackStanding::Queued => Some(w.queued),
                    _ => None,
                };
                let node = el(&STYLES, "node")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .map(|node| match stop.standing {
                        TrackStanding::Merged => node.glyph(Icon::new(IconName::Check).size(10.)),
                        TrackStanding::Merging => node.element(
                            Spinner::new((id.clone(), SharedString::from(format!("spin-{at}"))))
                                .size(SpinnerSize::Small),
                        ),
                        _ => node.text((at + 1).to_string()),
                    });
                let name = w.named(&stop.name, &stop.number);
                let brand = stop.host.as_ref().and_then(|host| host.brand);
                let href = stop
                    .host
                    .as_ref()
                    .and_then(|_| safe_href(stop.url.as_deref()));
                let title = match (href, &stop.host) {
                    (Some(href), Some(host)) => el(&SET, "prLink")
                        .tag("a")
                        .on(div()
                            .id((id.clone(), SharedString::from(format!("link-{at}"))))
                            .role(Role::Link)
                            .tab_index(0)
                            .aria_label(w.on_host_label(&stop.name, &stop.number, &host.name))
                            .on_click(move |_, _, cx| althar_kit::links::open(&href, cx)))
                        .observed()
                        .when_some(brand, |link, brand| {
                            link.glyph(BrandMark::new(brand).size(13.))
                        })
                        .child(el(&STYLES, "name").tag("span").text(name))
                        .glyph(Icon::new(IconName::External).size(10.)),
                    _ => el(&SET, "prName")
                        .tag("span")
                        .when_some(brand, |title, brand| {
                            title.glyph(BrandMark::new(brand).size(13.))
                        })
                        .child(el(&STYLES, "name").tag("span").text(name)),
                };
                let before = at.checked_sub(1).and_then(|before| props.stops.get(before));
                el(&STYLES, node_of(stop, has_parted))
                    .tag("li")
                    .on(div()
                        .id((id.clone(), SharedString::from(format!("stop-{at}"))))
                        .role(Role::ListItem))
                    .observed()
                    .child(node)
                    .child(
                        el(&STYLES, "body")
                            .child(
                                el(&SET, "pr")
                                    .class(&STYLES, "pr")
                                    .tag("p")
                                    .child(title)
                                    .when_some(word, |line, word| {
                                        line.child(el(&SET, "state").tag("span").text(word))
                                    }),
                            )
                            .when_some(line(&id, stop, before, parted_here), |body, line| {
                                body.child(line)
                            }),
                    )
            })
            .collect();
        let decide = el(
            &SET,
            if acting && !many {
                "decide acting"
            } else {
                "decide"
            },
        )
        .child(
            el(&SET, "facts")
                .child(
                    el(&STYLES, "track")
                        .tag("ol")
                        .on(div()
                            .id((id.clone(), "track"))
                            .role(Role::List)
                            .aria_label(w.order))
                        .observed()
                        .children(stops),
                )
                .when_some(props.review.as_ref(), |facts, review| {
                    facts.child(el(&SET, "lines").child(review_line(&id, review)))
                }),
        )
        .when(acting, |decide| {
            decide.child(self.actions.into_iter().fold(
                el(&SET, "actions").class(&STYLES, "acts"),
                |actions, action| actions.element(action),
            ))
        })
        .when_some(self.error, |decide, error| {
            decide.child(
                el(&SET, "problem")
                    .element(Problem::new((id.clone(), "error"), error).size(ProblemSize::Small)),
            )
        });
        let (add, del) = files
            .iter()
            .fold((0, 0), |(add, del), file| (add + file.add, del + file.del));
        let files_part = (!with_files.is_empty()).then(|| {
            let tabs = (with_files.len() > 1).then(|| {
                let options = std::iter::once(SegmentedOption::new(ALL, w.all))
                    .chain(
                        with_files
                            .iter()
                            .map(|stop| SegmentedOption::new(key_of(stop), labelled(stop))),
                    )
                    .collect();
                let choosing = chosen.clone();
                El::new().style("display", "contents").element(
                    Segmented::new(
                        (id.clone(), "tabs"),
                        options,
                        Some(if one.is_some() {
                            chose.clone()
                        } else {
                            ALL.into()
                        }),
                    )
                    .class(&STYLES, "tabs")
                    .label(w.files_of)
                    .on_change(move |value, window, cx| {
                        choosing.update(cx, |chosen, _| *chosen = value);
                        window.refresh();
                    }),
                )
            });
            let size = el(&SET, "size")
                .child(
                    el(&SET, "count")
                        .tag("span")
                        .text(w.files(files.len() as f64)),
                )
                .element(Delta::new().added(add).removed(del))
                .when_some(to_diff, |size, on| {
                    let mut button = Button::new((id.clone(), "diff"), w.diff)
                        .variant(ButtonVariant::Quiet)
                        .size(ButtonSize::Small)
                        .on_click(move |_, window, cx| on(window, cx));
                    if one.is_none()
                        && let Some(key) = &props.diff_key
                    {
                        button = button.kbd(key.clone());
                    }
                    size.child(el(&SET, "diff").styling(button))
                });
            let listing = match shown.as_slice() {
                [only] => El::new().element(
                    ChangeFiles::new(
                        (
                            id.clone(),
                            SharedString::from(format!("files-{}", key_of(only))),
                        ),
                        only.files.clone(),
                        only.name.clone(),
                    )
                    .folders(props.folders)
                    .most(most)
                    .prefix(only.name.clone())
                    .on_open(whole(only)),
                ),
                _ => el(&STYLES, "repositories").children(shown.iter().map(|stop| {
                    el(&STYLES, "repository")
                        .tag("section")
                        .on(div()
                            .id((
                                id.clone(),
                                SharedString::from(format!("repo-{}", key_of(stop))),
                            ))
                            .role(Role::Region)
                            .aria_label(labelled(stop)))
                        .observed()
                        .child(
                            el(&STYLES, "repositoryName")
                                .tag("h3")
                                .on(div()
                                    .id((
                                        id.clone(),
                                        SharedString::from(format!("repo-name-{}", key_of(stop))),
                                    ))
                                    .role(Role::Heading)
                                    .aria_level(3)
                                    .aria_label(labelled(stop)))
                                .observed()
                                .text(labelled(stop)),
                        )
                        .element(
                            ChangeFiles::new(
                                (
                                    id.clone(),
                                    SharedString::from(format!("files-{}", key_of(stop))),
                                ),
                                stop.files.clone(),
                                stop.name.clone(),
                            )
                            .folders(props.folders)
                            .most(most)
                            .prefix(stop.name.clone())
                            .on_open(whole(stop)),
                        )
                })),
            };
            el(&SET, "files")
                .when_some(tabs, |part, tabs| part.child(tabs))
                .child(size)
                .child(listing)
        });
        let label = self.label.unwrap_or_else(|| w.label.into());
        el(&SET, "change")
            .tag("article")
            .id(id.clone())
            .on(div().id(id.clone()).role(Role::Article).aria_label(label))
            .observed()
            .refine(&self.style)
            .child(decide)
            .when_some(files_part, |card, files| card.child(files))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{ParentElement as _, accesskit};
    use serde_json::json;

    use super::*;
    use crate::harness::{after, app, click, nodes, open};

    #[test]
    fn two_repositories_of_one_name_are_told_apart_by_their_pull_requests() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let stop = |number: &str, paths: &[&str]| {
                let files: Vec<_> = (paths.iter())
                    .map(|path| json!({ "path": path, "add": 1, "del": 0 }))
                    .collect();
                json!({ "name": "api", "number": number, "standing": "open", "files": files })
            };
            let stops = json!([stop("#1", &["a.rs"]), stop("#2", &["b.rs", "c.rs"])]);
            let props = serde_json::from_value(json!({ "stops": stops })).expect("props");
            div()
                .id("page")
                .w(gpui_kit::px(600.))
                .child(ChangeTrack::new("track", props))
                .into_any_element()
        });
        after(std::time::Duration::from_secs(1), cx);
        let ways = |cx: &mut gpui_kit::VisualTestContext| -> Vec<(String, bool)> {
            (nodes(cx).into_iter())
                .filter(|one| one.node.role() == Role::RadioButton)
                .map(|one| {
                    let on = one.node.toggled() == Some(accesskit::Toggled::True);
                    (one.node.label().unwrap_or_default().to_owned(), on)
                })
                .collect()
        };
        assert_eq!(
            ways(cx),
            [("All", true), ("api #1", false), ("api #2", false)].map(|(a, b)| (a.to_owned(), b))
        );
        let second = (nodes(cx).into_iter())
            .find(|one| one.node.label() == Some("api #2") && one.node.role() == Role::RadioButton)
            .expect("the second");
        click(second.bounds.center(), cx);
        after(std::time::Duration::from_secs(1), cx);
        assert_eq!(
            ways(cx).into_iter().map(|(_, on)| on).collect::<Vec<_>>(),
            [false, false, true]
        );
        let has = |path: &str, cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| window.keep_painted_text(true));
            crate::harness::frame(cx);
            cx.update(|window, _| {
                (althar_kit::observe::painted_text(window).iter())
                    .any(|line| line.text.contains(path))
            })
        };
        assert!(has("b.rs", cx) && !has("a.rs", cx));
    }
}
