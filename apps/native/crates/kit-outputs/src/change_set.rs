//! `outputs/ChangeSet`: a task's change as a card in Outputs: its pull requests (each the one link to its host) or its
//! branch, where it stands, what merging it needs or its checks, its review, what can be done with it now, and the
//! files it touches, grouped by folder where there are many. Its merge's feel plays over it ([`MergeFeel`]).
//!
//! Its links open in the person's browser (`cx.open_url`), as the web's `target="_blank"` does. The web's `title` on
//! its cut lines (the whole line on hover) has no counterpart in GPUI.

use std::{collections::BTreeMap, rc::Rc};

use althar_kit::{
    css::{El, el},
    dom::safe_href::safe_href,
    forced::{self, Kind},
    foundations::{
        BrandMark, CodeHost, Icon, IconName,
        vocabulary::{ChangeState, CheckState},
    },
    primitives::{
        Button, ButtonSize, ButtonVariant, Caret, ChangeCheck, ChangedFile, Checks, Delta,
        Disclosure, DisclosureTrigger, FileChanges, Fold, LinkButton, LiveDot, MergeFeel,
        MergeFeelStage, MergeTarget, ModelInfo, ModelList, OpenWith, Opening, Pressable, Problem,
        ProblemSize, ProblemWords,
    },
    slot::Slotted,
};
use althar_words::{args::Went, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{ChecksWent, MergeNeed, MergeNeeds, MergeNeedsProps, merge_needs::SET};

/// A pull request of the change, or a repository's work on its branch.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    /// owner/name.
    pub repo: SharedString,
    /// None for a repository whose work stays on its branch.
    #[serde(default)]
    pub number: Option<u32>,
    /// For work on its branch: the host's page for a new pull request from it, and the host's name where known.
    #[serde(default)]
    pub new_pull_request: Option<NewPullRequest>,
    /// Where it lives on the code host; a link only when it is http or https.
    #[serde(default)]
    pub url: Option<SharedString>,
    pub files: Vec<ChangedFile>,
}

/// The host's page for a new pull request from a branch.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct NewPullRequest {
    pub url: SharedString,
    #[serde(default)]
    pub host: Option<SharedString>,
}

/// What its review said, and who reviewed it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ChangeReview {
    pub state: CheckState,
    pub by: Vec<ModelInfo>,
}

/// Work on its branch, as its remote has it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Remote {
    pub name: SharedString,
    pub pushed: bool,
    pub ahead: u32,
}

/// What a story's JSON gives a change set beside its slots and handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSetProps {
    pub state: ChangeState,
    #[serde(default)]
    pub host: Option<CodeHost>,
    #[serde(default)]
    pub prs: Vec<PullRequest>,
    #[serde(default)]
    pub branch: Option<SharedString>,
    #[serde(default)]
    pub remote: Option<Remote>,
    #[serde(default)]
    pub uncommitted: u32,
    #[serde(default)]
    pub checks: Option<Vec<ChangeCheck>>,
    #[serde(default)]
    pub went: Option<ChecksWent>,
    /// What it is called where it isn't "The change": the task's title.
    #[serde(default)]
    pub label: Option<SharedString>,
    #[serde(default)]
    pub needs: Option<Vec<MergeNeed>>,
    #[serde(default)]
    pub target: Option<SharedString>,
    #[serde(default)]
    pub review: Option<ChangeReview>,
    #[serde(default)]
    pub diff_key: Option<SharedString>,
    /// Past twenty files, how many folders show before the rest are a press away.
    #[serde(default = "default_folders")]
    pub folders: usize,
}

fn default_folders() -> usize {
    6
}

/// What a press does.
type Act = Rc<dyn Fn(&mut Window, &mut App)>;
/// What opens one file's diff.
pub type OpenFile = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// How its host says a pull request and its number, where that isn't `PR #12`: GitLab's `MR !12`.
#[derive(Clone)]
struct Numbered {
    short: SharedString,
    prefix: SharedString,
    /// The link to one on its host, by its name and the host's.
    link: fn(&str, &str) -> String,
}

/// A task's change, as a card.
#[derive(IntoElement)]
pub struct ChangeSet {
    id: ElementId,
    props: ChangeSetProps,
    push: Option<AnyElement>,
    note: Option<AnyElement>,
    actions: Vec<AnyElement>,
    error: Option<ProblemWords>,
    need_actions: Vec<(SharedString, AnyElement)>,
    on_review_diff: Option<Act>,
    on_open_file: Option<OpenFile>,
    numbered: Option<Numbered>,
    style: StyleRefinement,
}

impl ChangeSet {
    pub fn new(id: impl Into<ElementId>, props: ChangeSetProps) -> ChangeSet {
        ChangeSet {
            id: id.into(),
            props,
            push: None,
            note: None,
            actions: Vec::new(),
            error: None,
            need_actions: Vec::new(),
            on_review_diff: None,
            on_open_file: None,
            numbered: None,
            style: StyleRefinement::default(),
        }
    }

    /// What pushes the commits its remote doesn't have, beside them.
    pub fn push(mut self, push: impl IntoElement) -> ChangeSet {
        self.push = Some(push.into_any_element());
        self
    }

    /// A line under where it stands, where there is more to it.
    pub fn note(mut self, note: impl IntoElement) -> ChangeSet {
        self.note = Some(note.into_any_element());
        self
    }

    /// What can be done with it now: one button, or two where it's a choice.
    pub fn actions(mut self, actions: impl IntoIterator<Item = AnyElement>) -> ChangeSet {
        self.actions = actions.into_iter().collect();
        self
    }

    /// Why the last action did not go through, as a problem under the buttons.
    pub fn error(mut self, error: impl Into<ProblemWords>) -> ChangeSet {
        self.error = Some(error.into());
        self
    }

    /// What puts a crossed need of `kind` right, pressed on its line.
    pub fn need_action(
        mut self,
        kind: impl Into<SharedString>,
        action: impl IntoElement,
    ) -> ChangeSet {
        self.need_actions
            .push((kind.into(), action.into_any_element()));
        self
    }

    /// How its host says a pull request and its number, where that isn't `PR #12`.
    pub fn numbered(
        mut self,
        short: impl Into<SharedString>,
        prefix: impl Into<SharedString>,
        link: fn(&str, &str) -> String,
    ) -> ChangeSet {
        self.numbered = Some(Numbered {
            short: short.into(),
            prefix: prefix.into(),
            link,
        });
        self
    }

    /// Opens the whole diff.
    pub fn on_review_diff(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ChangeSet {
        self.on_review_diff = Some(Rc::new(on));
        self
    }

    /// Opens one file's diff. Without it, files are not links.
    pub fn on_open_file(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> ChangeSet {
        self.on_open_file = Some(Rc::new(on));
        self
    }
}

impl Styled for ChangeSet {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A repository by its name alone: `kestrel-api` for `stripe-internal/kestrel-api`.
fn name_of(repo: &str) -> &str {
    repo.rsplit('/').next().unwrap_or(repo)
}

fn state_word(state: ChangeState) -> &'static str {
    let t = &words().kit.outputs.change_set.state;
    match state {
        ChangeState::Draft => t.draft,
        ChangeState::Ready => t.ready,
        ChangeState::Merged => t.merged,
        ChangeState::Queued => t.queued,
        ChangeState::Branch => t.branch,
    }
}

/// A link out to the host, opening in the person's browser.
fn link(id: ElementId, url: String, name: Option<String>, classes: &'static str) -> El {
    el(&SET, classes)
        .tag("a")
        .attr("href", url.clone())
        .on(div()
            .id(id)
            .role(Role::Link)
            .tab_index(0)
            .when_some(name, |host, name| host.aria_label(name))
            .on_click(move |_, _, cx| althar_kit::links::open(&url, cx)))
        .observed()
}

/// Its pull requests, each the one link to its host, with where it stands where it isn't open; work with none: its
/// branch, what of it isn't pushed, and, where Althar can't open its pull request, the host's page for one.
fn head(
    id: &ElementId,
    props: &ChangeSetProps,
    push: Option<AnyElement>,
    own: Option<&Numbered>,
    feel: &MergeFeel,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let t = &words().kit.outputs.change_set;
    let state = props.state;
    let several = props.prs.len() > 1;
    let numbered: Vec<&PullRequest> = props.prs.iter().filter(|pr| pr.number.is_some()).collect();
    let said = matches!(
        state,
        ChangeState::Draft | ChangeState::Merged | ChangeState::Queued
    )
    .then(|| state_word(state));
    if !numbered.is_empty() {
        return el(&SET, "head").children(numbered.iter().enumerate().map(|(i, pr)| {
            let n = pr.number.unwrap_or(0);
            let name = match (own, several) {
                (Some(own), true) => format!("{} {}{n}", name_of(&pr.repo), own.prefix),
                (Some(own), false) => format!("{} {}{n}", own.short, own.prefix),
                (None, true) => t.named(&pr.repo, n as f64),
                (None, false) => t.pr(n as f64),
            };
            let at: ElementId = (
                id.clone(),
                SharedString::from(format!("pr-{}-{n}", pr.repo)),
            )
                .into();
            let href = props
                .host
                .as_ref()
                .and_then(|_| safe_href(pr.url.as_deref()));
            let brand = props.host.as_ref().and_then(|host| host.brand);
            let title = match (&href, &props.host) {
                (Some(href), Some(host)) => link(
                    at.clone(),
                    href.clone(),
                    Some(match own {
                        Some(own) => {
                            (own.link)(&format!("{} {}{n}", pr.repo, own.prefix), &host.name)
                        }
                        None => t.on_host_label(&pr.repo, n as f64, &host.name),
                    }),
                    "prLink",
                )
                .when_some(brand, |link, brand| {
                    link.glyph(BrandMark::new(brand).size(13.))
                })
                .child(El::new().tag("span").text(name))
                .glyph(Icon::new(IconName::External).size(10.)),
                _ => el(&SET, "prName")
                    .tag("span")
                    .when_some(brand, |name, brand| {
                        name.glyph(BrandMark::new(brand).size(13.))
                    })
                    .text(name),
            };
            el(&SET, "pr")
                .tag("p")
                .child(title)
                .when_some(said.filter(|_| i == 0), |line, said| {
                    // Where a merge goes once pressed, and what fills as it lands.
                    let words = el(&SET, "state")
                        .tag("span")
                        .attr("data-merge-target", "words")
                        .text(said)
                        .when(state == ChangeState::Merged, |words| {
                            words.child(
                                el(&SET, "merged")
                                    .tag("svg")
                                    .styling(Icon::new(IconName::Check).size(11.)),
                            )
                        });
                    line.element(feel.target(MergeTarget::Words, words, window, cx))
                })
        }));
    }
    // On its branch: what its remote doesn't have, if anything; all of it pushed and committed, nothing to say.
    let ahead = match state {
        ChangeState::Branch => props.remote.as_ref().map_or(0, |remote| remote.ahead),
        _ => 0,
    };
    let pages: Vec<(SharedString, String, Option<SharedString>)> = props
        .prs
        .iter()
        .filter_map(|pr| {
            let page = pr.new_pull_request.as_ref()?;
            Some((
                pr.repo.clone(),
                safe_href(Some(&page.url))?,
                page.host.clone(),
            ))
        })
        .collect();
    let page_link = |key: &str, url: &String, host: &Option<SharedString>| {
        let said = t.new_pull_request(host.as_deref());
        link(
            (id.clone(), SharedString::from(format!("page-{key}"))).into(),
            url.clone(),
            Some(said.clone()),
            "page",
        )
        .text(said)
        .glyph(Icon::new(IconName::External).size(10.))
    };
    let title = match (&props.branch, state) {
        (Some(branch), ChangeState::Branch) => el(&SET, "branch")
            .tag("span")
            .attr("title", branch.clone())
            .glyph(Icon::new(IconName::Branch).size(13.))
            .child(el(&SET, "branchName").tag("span").text(branch.clone())),
        _ => el(&SET, "prName").tag("span").text(state_word(state)),
    };
    el(&SET, "head")
        .child(el(&SET, "pr").tag("p").child(title))
        .when(ahead > 0, |head| {
            head.child(
                el(&SET, "standing")
                    .tag("p")
                    .child(El::new().tag("span").text(t.unpushed(ahead as f64)))
                    .when_some(push, |line, push| line.element(push)),
            )
        })
        .when(
            state == ChangeState::Branch && props.uncommitted > 0,
            |head| {
                head.child(
                    el(&SET, "standing")
                        .tag("p")
                        .text(t.uncommitted(props.uncommitted as f64)),
                )
            },
        )
        .when(!several, |head| match pages.first() {
            Some((repo, url, host)) => head.child(
                el(&SET, "standing")
                    .tag("p")
                    .child(page_link(repo, url, host)),
            ),
            None => head,
        })
        .when(several, |head| {
            head.children(props.prs.iter().map(|pr| {
                el(&SET, "repo")
                    .tag("p")
                    .child(el(&SET, "repoName").tag("span").text(pr.repo.clone()))
                    .when_some(
                        pages.iter().find(|(repo, ..)| *repo == pr.repo),
                        |line, (repo, url, host)| line.child(page_link(repo, url, host)),
                    )
            }))
        })
}

/// A line of the card that opens what it folds: a button, taking what its trigger gives it.
#[derive(IntoElement)]
struct OpensLine {
    id: ElementId,
    name: SharedString,
    classes: &'static str,
    tone: &'static str,
    parts: Vec<El>,
    caret_first: bool,
    open: bool,
    opening: Opening,
}

impl RenderOnce for OpensLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            slot: Slotted::from(&self.opening),
            ..Pressable::new(self.id, self.name, forced::take(Kind::new("button")))
        }
        .build(window, cx);
        let button = el(&SET, self.classes)
            .when(!self.tone.is_empty(), |button| {
                button.maybe_class(&SET, self.tone)
            })
            .tag("button")
            .attr("type", "button")
            .pointer(pointer)
            .on(root)
            .observed();
        match self.caret_first {
            true => button
                .element(Caret::new().open(self.open))
                .children(self.parts),
            false => button
                .children(self.parts)
                .element(Caret::new().open(self.open)),
        }
    }
}

/// A disclosure whose trigger is an [`OpensLine`].
fn opening_fold(
    id: ElementId,
    name: SharedString,
    classes: &'static str,
    tone: &'static str,
    parts: Vec<El>,
    caret_first: bool,
    inside: El,
) -> Disclosure {
    let trigger_id: ElementId = (id.clone(), "opens").into();
    let opener = OpenWith(Box::new(move |opening| {
        let open = opening.expanded.unwrap_or(false);
        let line = OpensLine {
            id: trigger_id,
            name,
            classes,
            tone,
            parts,
            caret_first,
            open,
            opening,
        };
        (line.into_any_element(), true)
    }));
    Disclosure::new(id)
        .child(DisclosureTrigger::new(opener))
        .child(Fold::new().bleed(false).child(inside))
}

/// Its checks, as one line opening to them: failed, held for the person, running, or passed, and how they went.
pub fn checks_line(id: &ElementId, checks: &[ChangeCheck], went: Option<ChecksWent>) -> El {
    checks_line_of(id, checks, went, ChecksWords::Set)
}

/// Whose words a checks line says: a change set's, or a track's, which names each repository's checks.
#[derive(Clone, Copy)]
pub enum ChecksWords<'a> {
    Set,
    Track(&'a str),
}

/// [`checks_line`], in a track's words where it is a track's.
pub fn checks_line_of(
    id: &ElementId,
    checks: &[ChangeCheck],
    went: Option<ChecksWent>,
    whose: ChecksWords<'_>,
) -> El {
    let set = &words().kit.outputs.change_set;
    let track = &words().kit.outputs.change_track;
    let is_track = matches!(whose, ChecksWords::Track(_));
    let checks_word: String = match whose {
        ChecksWords::Set => set.checks.to_owned(),
        ChecksWords::Track(name) => track.checks_of(name),
    };
    let no_checks = if is_track {
        track.no_checks
    } else {
        set.no_checks
    };
    let failed_words = |names: &[&str]| {
        if is_track {
            track.checks_failed(names)
        } else {
            set.checks_failed(names)
        }
    };
    let held_words = |name: &str| {
        if is_track {
            track.checks_held(name)
        } else {
            set.checks_held(name)
        }
    };
    let running_words = |passed: f64, total: f64| {
        if is_track {
            track.checks_running(passed, total)
        } else {
            set.checks_running(passed, total)
        }
    };
    let passed_words = |n: f64, skipped: Option<f64>| {
        if is_track {
            track.checks_passed(n, skipped)
        } else {
            set.checks_passed(n, skipped)
        }
    };
    let went_words = |went: &Went| {
        if is_track {
            track.went(went)
        } else {
            set.went(went)
        }
    };
    let whole_words = |said: &str, how: &str| {
        if is_track {
            track.checks_whole(said, how)
        } else {
            set.checks_whole(said, how)
        }
    };
    let label_words = |checks: &str, said: &str| {
        if is_track {
            track.checks_label(checks, said)
        } else {
            set.checks_label(checks, said)
        }
    };
    if checks.is_empty() {
        return el(&SET, "line quiet").tag("p").text(no_checks);
    }
    let failed: Vec<&str> = checks
        .iter()
        .filter(|c| c.state == CheckState::Failed)
        .map(|c| c.name.as_ref())
        .collect();
    let held = checks.iter().find(|c| c.state == CheckState::Held);
    let skipped = checks
        .iter()
        .filter(|c| c.state == CheckState::Skipped)
        .count();
    let passed = checks
        .iter()
        .filter(|c| c.state == CheckState::Passed)
        .count()
        + skipped;
    // The glyph itself is the mark's flex item: in a box of its own it would stand on a line, taller than it.
    let mark = || el(&SET, "mark").tag("span");
    let (mark, said, tone) = if !failed.is_empty() {
        (
            mark().element(Icon::new(IconName::Close).size(12.)),
            failed_words(&failed),
            "bad",
        )
    } else if let Some(held) = held {
        (
            mark().child(el(&SET, "you").tag("span")),
            held_words(&held.name),
            "held",
        )
    } else if passed < checks.len() {
        (
            mark().element(LiveDot::new((id.clone(), "live")).ping(true)),
            running_words(passed as f64, checks.len() as f64),
            "running",
        )
    } else {
        (
            mark().element(Icon::new(IconName::Check).size(12.)),
            passed_words(checks.len() as f64, Some(skipped as f64)),
            "good",
        )
    };
    // Said only beside checks that all passed: never beside a failure, or checks still to finish.
    let how = (failed.is_empty() && held.is_none() && passed == checks.len())
        .then_some(went)
        .flatten()
        .map(|went| {
            went_words(&Went {
                pushes: went.pushes as f64,
                fixes: went.fixes as f64,
            })
        });
    let whole = match &how {
        None => said.clone(),
        Some(how) => whole_words(&said, how),
    };
    let parts = vec![
        mark,
        el(&SET, "said")
            .tag("span")
            .attr("title", whole.clone())
            .text(said)
            .when_some(how, |said, how| {
                said.child(el(&SET, "went").tag("span").text(how))
            }),
    ];
    let inside = el(&SET, "list").element(Checks::new((id.clone(), "checks"), checks.to_vec()));
    El::new().element(opening_fold(
        (id.clone(), "checks-line").into(),
        label_words(&checks_word, &whole).into(),
        "line opens",
        tone,
        parts,
        false,
        inside,
    ))
}

/// What its review said, and who reviewed it.
pub fn review_line(id: &ElementId, review: &ChangeReview) -> El {
    let t = &words().kit.outputs.change_set.reviewed;
    let mark = || el(&SET, "mark").tag("span");
    let (mark, said, tone) = match review.state {
        CheckState::Failed => (
            mark().element(Icon::new(IconName::Close).size(12.)),
            t.failed,
            "bad",
        ),
        CheckState::Passed => (
            mark().element(Icon::new(IconName::Check).size(12.)),
            t.passed,
            "good",
        ),
        _ => (
            mark().element(LiveDot::new((id.clone(), "review-live")).ping(true)),
            t.running,
            "running",
        ),
    };
    el(&SET, "line review")
        .maybe_class(&SET, tone)
        .tag("p")
        .child(mark)
        .child(
            // `{said} <ModelList className={s.model} />`: its models among the line's own words.
            el(&SET, "said reviewSaid")
                .tag("span")
                .text(format!("{said} "))
                .child(
                    ModelList::new((id.clone(), "reviewers"), review.by.clone())
                        .among(&SET, "model"),
                ),
        )
}

/// A folder of the change's files.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub path: String,
    pub files: Vec<ChangedFile>,
}

fn dir_of(path: &str) -> &str {
    &path[..path.rfind('/').unwrap_or(0)]
}

fn parent_of(path: &str, depth: usize) -> String {
    path.split('/').take(depth).collect::<Vec<_>>().join("/")
}

/// In place: by folder, the top of the repository first, then by path within each.
fn by_place(a: &ChangedFile, b: &ChangedFile) -> std::cmp::Ordering {
    let (here, there) = (dir_of(&a.path), dir_of(&b.path));
    if here == there {
        return a.path.cmp(&b.path);
    }
    match (here.is_empty(), there.is_empty()) {
        (true, _) => std::cmp::Ordering::Less,
        (_, true) => std::cmp::Ordering::Greater,
        _ => here.cmp(there),
    }
}

/// A few files by the folders they are in, where that groups them: none where most folders would hold one file.
pub fn groups_of(files: &[ChangedFile]) -> Option<Vec<Folder>> {
    let mut sorted = files.to_vec();
    sorted.sort_by(by_place);
    let mut groups: Vec<Folder> = Vec::new();
    for file in sorted {
        let dir = dir_of(&file.path).to_owned();
        match groups.iter_mut().find(|group| group.path == dir) {
            Some(group) => group.files.push(file),
            None => groups.push(Folder {
                path: dir,
                files: vec![file],
            }),
        }
    }
    (groups.len() as f32 <= files.len() as f32 / 2.).then_some(groups)
}

/// The folders all of `files` are in.
fn common_of(files: &[ChangedFile]) -> Vec<String> {
    let mut common: Option<Vec<String>> = None;
    for file in files {
        let dirs: Vec<String> = file.path.split('/').map(str::to_owned).collect::<Vec<_>>();
        let dirs = dirs[..dirs.len().saturating_sub(1)].to_vec();
        common = Some(match common {
            None => dirs,
            Some(common) => {
                let at = common.iter().zip(&dirs).take_while(|(a, b)| a == b).count();
                common[..at.min(common.len())].to_vec()
            }
        });
    }
    common.unwrap_or_default()
}

/// Many files by the folders that say where they are: two folders deep at most, the busiest first.
pub fn folders_of(files: &[ChangedFile]) -> Vec<Folder> {
    let mut groups: BTreeMap<String, Vec<ChangedFile>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let add = |groups: &mut BTreeMap<String, Vec<ChangedFile>>,
               order: &mut Vec<String>,
               key: String,
               file: ChangedFile| {
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(file);
    };
    for file in files {
        let key = match file.path.contains('/') {
            true => parent_of(&file.path, 1),
            false => String::new(),
        };
        add(&mut groups, &mut order, key, file.clone());
    }
    for _ in 0..3 {
        for key in order.clone() {
            let Some(list) = groups.get(&key).cloned() else {
                continue;
            };
            let depth = key.split('/').count();
            // Two folders deep says where; deeper says how the code is laid out.
            if key.is_empty() || depth >= 2 {
                continue;
            }
            let inside: Vec<&ChangedFile> = list
                .iter()
                .filter(|file| file.path.split('/').count() > depth + 1)
                .collect();
            let mut children: Vec<String> = inside
                .iter()
                .map(|file| parent_of(&file.path, depth + 1))
                .collect();
            children.sort();
            children.dedup();
            let only = inside.len() == list.len();
            let most = list.len() as f32 > files.len() as f32 / 2. && groups.len() < 3;
            if children.len() < 2 || !(only || most) {
                continue;
            }
            groups.remove(&key);
            order.retain(|one| *one != key);
            for file in &list {
                let deeper = file.path.split('/').count() > depth + 1;
                let to = if deeper {
                    parent_of(&file.path, depth + 1)
                } else {
                    key.clone()
                };
                add(&mut groups, &mut order, to, file.clone());
            }
        }
    }
    let mut folders: Vec<Folder> = order
        .iter()
        .filter_map(|key| {
            let list = groups.get(key)?.clone();
            if key.is_empty() {
                return Some(Folder {
                    path: String::new(),
                    files: list,
                });
            }
            let common = common_of(&list);
            let keep = key.split('/').count().max(common.len().min(2));
            Some(Folder {
                path: common[..keep.min(common.len())].join("/"),
                files: list,
            })
        })
        .collect();
    folders.sort_by(|a, b| {
        b.files
            .len()
            .cmp(&a.files.len())
            .then_with(|| a.path.cmp(&b.path))
    });
    folders
}

/// The most files listed before they go into folders.
const LISTED: usize = 20;

/// A folder's files, their paths from it, each its button to its diff named by its whole path.
fn files_in(
    id: ElementId,
    folder: &Folder,
    most: u32,
    on_open: Option<OpenFile>,
    prefix: Option<SharedString>,
) -> El {
    let t = &words().kit.outputs.change_set;
    let base = folder.path.clone();
    let whole = move |path: &str| match base.is_empty() {
        true => path.to_owned(),
        false => format!("{base}/{path}"),
    };
    let files: Vec<ChangedFile> = folder
        .files
        .iter()
        .map(|file| ChangedFile {
            path: match folder.path.is_empty() {
                true => file.path.clone(),
                false => file.path[folder.path.len() + 1..].to_owned().into(),
            },
            ..file.clone()
        })
        .collect();
    let mut changes = FileChanges::new(id, files).most(most);
    let words_whole = whole.clone();
    changes = changes.open_words(move |path| match &prefix {
        Some(prefix) => t.open_file(&format!("{prefix}/{}", words_whole(path))),
        None => t.open_file(&words_whole(path)),
    });
    if let Some(open) = on_open {
        changes = changes.on_open(move |path, window, cx| open(&whole(&path), window, cx));
    }
    El::new().element(changes)
}

/// The change's files: listed, grouped by folder where that helps, or past twenty, by folders each opening to its
/// files, the first few shown.
#[derive(IntoElement)]
pub struct ChangeFiles {
    id: ElementId,
    files: Vec<ChangedFile>,
    root: SharedString,
    folders: usize,
    most: Option<u32>,
    on_open: Option<OpenFile>,
    prefix: Option<SharedString>,
}

impl ChangeFiles {
    pub fn new(
        id: impl Into<ElementId>,
        files: Vec<ChangedFile>,
        root: impl Into<SharedString>,
    ) -> ChangeFiles {
        ChangeFiles {
            id: id.into(),
            files,
            root: root.into(),
            folders: 6,
            most: None,
            on_open: None,
            prefix: None,
        }
    }

    /// What each file's button names before its path: its repository, on a track of several.
    pub fn prefix(mut self, prefix: impl Into<SharedString>) -> ChangeFiles {
        self.prefix = Some(prefix.into());
        self
    }

    pub fn folders(mut self, folders: usize) -> ChangeFiles {
        self.folders = folders;
        self
    }

    pub fn most(mut self, most: u32) -> ChangeFiles {
        self.most = Some(most);
        self
    }

    pub fn on_open(mut self, on_open: Option<OpenFile>) -> ChangeFiles {
        self.on_open = on_open;
        self
    }
}

impl RenderOnce for ChangeFiles {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.outputs.change_set;
        let id = self.id;
        let scale = self.most.unwrap_or_else(|| {
            self.files
                .iter()
                .map(|file| file.add + file.del)
                .max()
                .unwrap_or(1)
                .max(1)
        });
        if self.files.len() <= LISTED {
            return match groups_of(&self.files) {
                None => {
                    let mut sorted = self.files.clone();
                    sorted.sort_by(by_place);
                    files_in(
                        (id, "files").into(),
                        &Folder {
                            path: String::new(),
                            files: sorted,
                        },
                        scale,
                        self.on_open,
                        self.prefix,
                    )
                }
                Some(groups) => el(&SET, "groups").children(groups.iter().map(|folder| {
                    let heading = if folder.path.is_empty() {
                        self.root.to_string()
                    } else {
                        folder.path.clone()
                    };
                    El::new()
                        .maybe_class(&SET, "group")
                        .child(el(&SET, "heading").tag("p").text(heading))
                        .child(files_in(
                            (
                                id.clone(),
                                SharedString::from(format!("group-{}", folder.path)),
                            )
                                .into(),
                            folder,
                            scale,
                            self.on_open.clone(),
                            self.prefix.clone(),
                        ))
                })),
            };
        }
        let folders = folders_of(&self.files);
        // Folding away one or two folders saves nothing: they show.
        let cut = if folders.len().saturating_sub(self.folders) <= 2 {
            folders.len()
        } else {
            self.folders
        };
        let left = folders.len() - cut;
        let all = window.use_keyed_state((id.clone(), "all"), cx, |_, _| false);
        let showing_all = *all.read(cx);
        let shown = if showing_all { folders.len() } else { cut };
        el(&SET, "folders")
            .children(folders.iter().take(shown).map(|folder| {
                let key: ElementId = (
                    id.clone(),
                    SharedString::from(format!("folder-{}", folder.path)),
                )
                    .into();
                let path = if folder.path.is_empty() {
                    self.root.to_string()
                } else {
                    folder.path.clone()
                };
                let (add, del) = folder
                    .files
                    .iter()
                    .fold((0, 0), |(add, del), file| (add + file.add, del + file.del));
                let count = t.files(folder.files.len() as f64);
                let parts = vec![
                    el(&SET, "path").tag("span").text(path.clone()),
                    El::new().element(Delta::new().added(add).removed(del)),
                    el(&SET, "n").tag("span").text(count.clone()),
                ];
                let name = format!("{path} +{add} −{del} {count}");
                let inside = el(&SET, "in").child(files_in(
                    (key.clone(), "files").into(),
                    folder,
                    scale,
                    self.on_open.clone(),
                    self.prefix.clone(),
                ));
                El::new().element(opening_fold(
                    key,
                    name.into(),
                    "folder",
                    "",
                    parts,
                    true,
                    inside,
                ))
            }))
            .when(left > 0, |list| {
                let all = all.clone();
                list.child(
                    el(&SET, "more").styling(
                        LinkButton::new(
                            (id.clone(), "more"),
                            if showing_all {
                                t.fewer.to_owned()
                            } else {
                                t.more(left as f64)
                            },
                        )
                        .expanded(showing_all)
                        .on_click(move |_, window, cx| {
                            all.update(cx, |all, _| *all = !*all);
                            window.refresh();
                        }),
                    ),
                )
            })
    }
}

/// Where its merge stands, as its feel plays it: Merging shows on its button, in its actions.
fn feel_of(state: ChangeState) -> Option<MergeFeelStage> {
    match state {
        ChangeState::Ready => Some(MergeFeelStage::Ready),
        ChangeState::Queued => Some(MergeFeelStage::Queued),
        ChangeState::Merged => Some(MergeFeelStage::Merged),
        _ => None,
    }
}

impl RenderOnce for ChangeSet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.outputs.change_set;
        let id = self.id;
        let props = self.props;
        let files: Vec<ChangedFile> = props.prs.iter().flat_map(|pr| pr.files.clone()).collect();
        let acting = !self.actions.is_empty();
        // Wide, one or two buttons sit beside what they act on; more get a row of their own under it.
        let many = self.actions.len() > 2;
        // Merged with no checks, none will run: nothing to say of them.
        let checked = props
            .checks
            .as_ref()
            .is_some_and(|checks| !checks.is_empty() || props.state != ChangeState::Merged);
        let checks_among = props
            .needs
            .as_ref()
            .is_some_and(|needs| needs.iter().any(|need| &*need.kind == "checks"));
        let root = name_of(props.prs.first().map_or("", |pr| &pr.repo)).to_owned();
        let feel = MergeFeel::new((id.clone(), "feel"), feel_of(props.state));
        let head = head(
            &id,
            &props,
            self.push,
            self.numbered.as_ref(),
            &feel,
            window,
            cx,
        );
        let needs = props
            .needs
            .clone()
            .filter(|needs| !needs.is_empty())
            .map(|needs| {
                let mut merge = MergeNeeds::new(
                    (id.clone(), "needs"),
                    MergeNeedsProps {
                        needs,
                        host: props
                            .host
                            .as_ref()
                            .map(|host| host.name.clone())
                            .unwrap_or_default(),
                        target: props.target.clone().unwrap_or("main".into()),
                        checks: props.checks.clone().unwrap_or_default(),
                        went: props.went,
                    },
                );
                for (kind, action) in self.need_actions {
                    merge = merge.action(kind, action);
                }
                El::new().style("display", "contents").element(merge)
            });
        let lines = ((checked && !checks_among) || props.review.is_some()).then(|| {
            el(&SET, "lines")
                .when(checked && !checks_among, |lines| {
                    lines.child(checks_line(
                        &id,
                        props.checks.as_deref().unwrap_or(&[]),
                        props.went,
                    ))
                })
                .when_some(props.review.as_ref(), |lines, review| {
                    lines.child(review_line(&id, review))
                })
        });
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
                .child(head)
                .when_some(self.note, |facts, note| {
                    facts.child(el(&SET, "note").tag("p").element(note))
                })
                .child(
                    el(&SET, "rows")
                        .when_some(needs, |rows, needs| rows.child(needs))
                        .when_some(lines, |rows, lines| rows.child(lines)),
                ),
        )
        .when(acting, |decide| {
            decide.child(
                self.actions
                    .into_iter()
                    .fold(el(&SET, "actions"), |actions, action| {
                        actions.element(action)
                    }),
            )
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
        let files_part = (!files.is_empty()).then(|| {
            el(&SET, "files")
                .child(
                    el(&SET, "size")
                        .child(
                            el(&SET, "count")
                                .tag("span")
                                .text(t.files(files.len() as f64)),
                        )
                        .element(Delta::new().added(add).removed(del))
                        .when_some(self.on_review_diff, |size, on| {
                            let mut button = Button::new((id.clone(), "diff"), t.diff)
                                .variant(ButtonVariant::Quiet)
                                .size(ButtonSize::Small)
                                .on_click(move |_, window, cx| on(window, cx));
                            if let Some(key) = &props.diff_key {
                                button = button.kbd(key.clone());
                            }
                            size.child(el(&SET, "diff").styling(button))
                        }),
                )
                .element(
                    ChangeFiles::new((id.clone(), "change-files"), files.clone(), root)
                        .folders(props.folders)
                        .on_open(self.on_open_file),
                )
        });
        let label = props.label.clone().unwrap_or_else(|| t.label.into());
        let card = el(&SET, "change")
            .tag("article")
            // Its own id: a container is measured by it, for its queries.
            .id(id.clone())
            .on(div().id(id.clone()).role(Role::Article).aria_label(label))
            .observed()
            .refine(&self.style)
            .child(decide)
            .when_some(files_part, |card, files| card.child(files))
            .element(feel.clone());
        feel.felt("change", card, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;
    use serde_json::json;

    use super::*;
    use crate::harness::{app, frame, open};

    /// Pressed, its Merge goes up as a dot into the words that say where it stands, and the card dips as it lands: the
    /// feel finds the Merge among its actions, which the card's consumer makes.
    #[test]
    fn its_merge_goes_into_its_words_and_the_card_dips_as_it_lands() {
        use althar_kit::primitives::{MergeButton, MergeStanding};
        let mut app = app();
        let state = std::rc::Rc::new(std::cell::Cell::new("ready"));
        let now = state.clone();
        let cx = open(&mut app, move |_, _| {
            let said = now.get();
            let props: ChangeSetProps = serde_json::from_value(json!({
                "state": if said == "merging" { "ready" } else { said },
                "host": { "name": "GitHub", "brand": "github" },
                "prs": [{ "repo": "kestrel/api", "number": 1, "url": "https://github.test/kestrel/api/pull/1", "files": [] }],
            }))
            .expect("props");
            let mut card = ChangeSet::new("change", props);
            if matches!(said, "ready" | "merging") {
                let merge = MergeButton::new("merge")
                    .standing((said == "merging").then_some(MergeStanding::Merging))
                    .on_merge(|_, _| {});
                card = card.actions([merge.into_any_element()]);
            }
            div().w(px(420.)).child(card).into_any_element()
        });
        let part = |name: &str, cx: &mut gpui_kit::VisualTestContext| {
            let parts = cx.update(|window, _| althar_kit::observe::parts(window));
            (parts.into_iter().find(|part| part.name == name)).map(|part| part.bounds)
        };
        frame(cx);
        state.set("merging");
        frame(cx);
        state.set("queued");
        let mut dot = Vec::new();
        for _ in 0..60 {
            crate::harness::after(std::time::Duration::from_millis(16), cx);
            dot.extend(part("dot", cx).map(|at| f32::from(at.center().y)));
        }
        let (from, to) = (dot.first().copied(), dot.last().copied());
        assert!(
            from.zip(to).is_some_and(|(from, to)| to < from - 5.),
            "{dot:?}"
        );
        let rests = part("change", cx).expect("the card").origin.y;
        state.set("merged");
        let mut lowest = rests;
        for _ in 0..20 {
            crate::harness::after(std::time::Duration::from_millis(16), cx);
            lowest = lowest.max(part("change", cx).expect("the card").origin.y);
        }
        assert!(lowest > rests + px(0.5), "{lowest} {rests}");
    }

    /// Its pull request, a link on the web, is where Tab goes first.
    #[test]
    fn tab_goes_to_its_pull_request() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let props: ChangeSetProps = serde_json::from_value(json!({
                "state": "draft",
                "host": { "name": "GitHub", "brand": "github" },
                "prs": [{ "repo": "kestrel/api", "number": 1, "url": "https://github.test/kestrel/api/pull/1", "files": [] }],
            }))
            .expect("props");
            ChangeSet::new("change", props).into_any_element()
        });
        let link = crate::harness::nodes(cx);
        assert!(link.iter().any(|node| node.node.role() == Role::Link));
        cx.update(|window, cx| window.focus_next(cx));
        frame(cx);
        assert!(cx.update(|window, cx| window.focused(cx)).is_some());
    }

    /// Wide, Ship is as wide as its column, half the card, and what stands beside it wraps under it.
    #[test]
    fn wide_ship_fills_its_column_over_what_else_can_be_done() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let props: ChangeSetProps = serde_json::from_value(json!({
                "state": "draft",
                "host": { "name": "GitHub", "brand": "github" },
                "prs": [{ "repo": "kestrel/api", "number": 1, "url": "https://github.test/kestrel/api/pull/1", "files": [] }],
            }))
            .expect("props");
            let ship = crate::ship_button::ShipButton::new(
                "ship",
                crate::ship_button::ShipButtonProps::default(),
            );
            let ready = Button::new("ready", "Mark ready for review");
            gpui_kit::div()
                .w(px(800.))
                .child(
                    ChangeSet::new("change", props)
                        .actions([ship.into_any_element(), ready.into_any_element()]),
                )
                .into_any_element()
        });
        let nodes = crate::harness::nodes(cx);
        let at = |name: &str| {
            (nodes.iter())
                .find(|one| {
                    one.node
                        .label()
                        .is_some_and(|label| label.starts_with(name))
                })
                .unwrap_or_else(|| panic!("{name}"))
                .bounds
        };
        let (ship, ready) = (at("Ship"), at("Mark ready"));
        assert!(ready.top() >= ship.bottom(), "{ship:?} {ready:?}");
        // Half the card, less its chevron.
        assert!(ship.size.width > px(300.), "{ship:?}");
    }

    #[test]
    fn a_pull_request_is_named_as_its_host_names_it() {
        let named = |several: bool| {
            let pr = |repo: &str, n: u32| json!({ "repo": repo, "number": n, "url": format!("https://gitlab.test/{repo}/{n}"), "files": [] });
            let mut prs = vec![pr("group/api", 12)];
            if several {
                prs.push(pr("group/web", 7));
            }
            let props: ChangeSetProps = serde_json::from_value(json!({
                "state": "ready", "host": { "name": "GitLab", "brand": "gitlab" }, "prs": prs,
            }))
            .expect("props");
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let card =
                    ChangeSet::new("change", props.clone())
                        .numbered("MR", "!", |name, host| format!("Open {name} on {host}"));
                div().w(px(420.)).child(card).into_any_element()
            });
            crate::harness::read(cx);
            let links: Vec<String> = crate::harness::nodes(cx)
                .iter()
                .filter(|one| one.node.role() == Role::Link)
                .filter_map(|one| one.node.label().map(str::to_owned))
                .collect();
            let said: Vec<String> = cx.update(|window, _| {
                let lines = althar_kit::observe::painted_text(window).into_iter();
                lines.map(|line| line.text.to_string()).collect()
            });
            let said = said.join("\n");
            (links, said)
        };
        let (links, said) = named(false);
        assert_eq!(links, ["Open group/api !12 on GitLab"]);
        assert!(said.contains("MR !12") && !said.contains('#'), "{said}");
        let (links, said) = named(true);
        assert_eq!(
            links,
            [
                "Open group/api !12 on GitLab",
                "Open group/web !7 on GitLab"
            ]
        );
        assert!(
            said.contains("api !12") && said.contains("web !7"),
            "{said}"
        );
    }
}
