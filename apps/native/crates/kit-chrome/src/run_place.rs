//! `chrome/RunPlace`: where the project's Run runs (ADR-090), beside it, as a branch switcher is: the default branch, a
//! task's worktree, or a pull request or branch the remote has, which Althar fetches as it runs (ADR-066). Picked, it
//! stays until another is. It opens on a field: what the remote has is asked as it opens, so it's fresh; a pull
//! request's number typed that the list doesn't have is still offered, and, where the consumer can make one, a
//! branch's name that no branch has; the arrows move, Enter picks, Escape closes. Each place says, quietly, what runs
//! there, and a failure there in red, so a run left going is found where it runs.
//!
//! In a project of several repositories each one has its own branch (the one its Run copies), so the list is grouped
//! by repository: its default first, its pull requests, its branches, and the group says where that repository is now.
//! The first row sums them up, and a repository moved off its default stands out. A host Althar has no connection to
//! is named in a band above the places, with a way to connect it.
//!
//! The field is a combobox naming the row the keys are on, as the web's is; GPUI gives a node no active descendant, so
//! the row the keys are on is the one selected, as `aria-selected` says it on the web too. The host's whole name, which
//! the web shows on hover (`title`), has no native tooltip of that kind in GPUI.

use std::rc::Rc;

use althar_kit::primitives::{Reveal, Revealed};

use althar_kit::{
    ActiveTheme,
    aria::{Aria, AriaExt as _, HasPopup},
    control::focus_as_drawn,
    css::{El, Module, el},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, HoverCard, IconButton, IconButtonSize, LineInput,
        Placement, Popover, Problem, ProblemSize, Spinner, SpinnerSize, VisuallyHidden,
        branch_nameable,
    },
    theme::colour,
};
use althar_words::{types::RunPlaceText, words};
use gpui_kit::{
    App, ElementId, Entity, Focusable as _, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window,
    base::input::{InputEditorStyle, InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
    px,
};
use serde::{Deserialize, Serialize};

static STYLES: Module = Module::new("chrome/RunPlace/RunPlace.module.css");

/// Something to run on from the remote: an open pull request, or a branch.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BranchChoice {
    #[serde(rename_all = "camelCase")]
    Pull {
        number: u64,
        /// As its host writes it: PR #12, MR !12.
        name: String,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        draft: Option<bool>,
        /// Its branch is on a fork.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fork: Option<bool>,
        /// Its repository, where the project has several.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Branch {
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
}

impl BranchChoice {
    pub fn repository(&self) -> Option<&str> {
        match self {
            BranchChoice::Pull { repository, .. } | BranchChoice::Branch { repository, .. } => {
                repository.as_deref()
            }
        }
    }

    /// One choice's key, among the rest: the key of the place it becomes.
    pub fn key(&self) -> String {
        let repository = self.repository().unwrap_or_default();
        match self {
            BranchChoice::Pull { number, .. } => format!("{repository}:#{number}"),
            BranchChoice::Branch { branch, .. } => format!("{repository}:{branch}"),
        }
    }

    /// What it is found by: its number, title, branch, author and repository.
    fn words(&self) -> String {
        let repository = self.repository().unwrap_or_default().to_lowercase();
        let own = match self {
            BranchChoice::Pull {
                number,
                name,
                title,
                branch,
                author,
                ..
            } => format!(
                "{name} {number} {title} {} {}",
                branch.as_deref().unwrap_or_default(),
                author.as_deref().unwrap_or_default()
            ),
            BranchChoice::Branch { branch, .. } => branch.clone(),
        };
        format!("{} {repository}", own.to_lowercase())
    }
}

/// What a place is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaceKind {
    Main,
    Task,
    Pull,
    Branch,
}

/// Where Run runs.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunPlace {
    /// `main`, `task:<id>`, or a choice's key.
    pub key: String,
    pub kind: PlaceKind,
    /// The default branch's name, a task's title, a pull request's number (PR #12), a branch.
    pub label: String,
    /// Quieter, after it: a pull request's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What runs there now, by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<Vec<String>>,
    /// What failed there, in a few words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
    /// The choice it is, for a pull request or branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<BranchChoice>,
    /// Its label sums up several repositories' branches, not one branch's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub several: Option<bool>,
}

impl RunPlace {
    fn several(&self) -> bool {
        self.several == Some(true)
    }

    /// Its label is a branch's name, set in mono.
    fn mono(&self) -> bool {
        matches!(self.kind, PlaceKind::Main | PlaceKind::Branch) && !self.several()
    }
}

/// One of a project's several repositories, and the branch its Run copies now.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRepository {
    pub name: String,
    pub default_branch: String,
    /// What Run copies of it: the branch new tasks work toward, else its default.
    pub branch: String,
}

/// A choice as a place to run on.
pub fn place_of(choice: &BranchChoice) -> RunPlace {
    let (kind, label, detail) = match choice {
        BranchChoice::Pull { name, title, .. } => {
            (PlaceKind::Pull, name.clone(), Some(title.clone()))
        }
        BranchChoice::Branch { branch, .. } => (PlaceKind::Branch, branch.clone(), None),
    };
    RunPlace {
        key: choice.key(),
        kind,
        label,
        detail,
        running: None,
        failed: None,
        choice: Some(choice.clone()),
        several: None,
    }
}

/// The words typed, each found in it; a leading # or ! is the number's.
fn matches(words: &str, haystack: &str) -> bool {
    words.to_lowercase().split_whitespace().all(|word| {
        let mut chars = word.chars();
        let word = match (chars.next(), chars.next()) {
            (Some('#' | '!'), Some(digit)) if digit.is_ascii_digit() => &word[1..],
            _ => word,
        };
        haystack.contains(word)
    })
}

/// A number typed alone, with a # or ! before it or none.
fn number_typed(query: &str) -> Option<u64> {
    let query = query.trim();
    let digits = query.strip_prefix(['#', '!']).unwrap_or(query);
    (!digits.is_empty() && digits.chars().all(|char| char.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

/// The choices the words find, in their order; a pull request's number typed that none has comes first.
pub fn found(choices: &[BranchChoice], query: &str, text: &RunPlaceText) -> Vec<BranchChoice> {
    let matched: Vec<BranchChoice> = choices
        .iter()
        .filter(|choice| matches(query, &choice.words()))
        .cloned()
        .collect();
    let Some(number) = number_typed(query) else {
        return matched;
    };
    if choices
        .iter()
        .any(|choice| matches!(choice, BranchChoice::Pull { number: n, .. } if *n == number))
    {
        return matched;
    }
    let typed = BranchChoice::Pull {
        number,
        name: format!("#{number}"),
        title: text.typed(number as f64),
        branch: None,
        author: None,
        draft: None,
        fork: None,
        repository: None,
    };
    std::iter::once(typed).chain(matched).collect()
}

/// A pull request or branch, whatever its repository says: what a run on it was fetched as.
fn same_ref(one: &RunPlace, other: &RunPlace) -> bool {
    let (Some(a), Some(b)) = (&one.choice, &other.choice) else {
        return false;
    };
    let same = match (a, b) {
        (BranchChoice::Pull { number: x, .. }, BranchChoice::Pull { number: y, .. }) => x == y,
        (BranchChoice::Branch { branch: x, .. }, BranchChoice::Branch { branch: y, .. }) => x == y,
        _ => false,
    };
    one.kind == other.kind
        && same
        && match (a.repository(), b.repository()) {
            (Some(x), Some(y)) => x == y,
            _ => true,
        }
}

/// Within a repository's group: its default branch, then pull requests, then its other branches.
fn rank(place: &RunPlace, repository: &RunRepository) -> u8 {
    match &place.choice {
        Some(BranchChoice::Branch { branch, .. }) if *branch == repository.default_branch => 0,
        _ if place.kind == PlaceKind::Pull => 1,
        _ => 2,
    }
}

fn glyph_of(kind: PlaceKind) -> IconName {
    match kind {
        PlaceKind::Pull => IconName::Pr,
        PlaceKind::Task => IconName::Agents,
        _ => IconName::Branch,
    }
}

/// The rows that make a branch, among the places: keyed apart, so none is ever a place Run runs.
const MADE: &str = "new:";

/// The branch a row makes, and in which repository, where it is one.
fn made_of(place: &RunPlace) -> Option<(String, Option<String>)> {
    match &place.choice {
        Some(BranchChoice::Branch { branch, repository }) if place.key.starts_with(MADE) => {
            Some((branch.clone(), repository.clone()))
        }
        _ => None,
    }
}

/// A group of the list: the default branch, the tasks, a repository's, the pull requests, the branches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub key: String,
    /// Its heading, and its name; none for the default branch's.
    pub label: Option<String>,
    pub repository: Option<RunRepository>,
    pub places: Vec<RunPlace>,
}

/// What the list shows for what is typed: its groups, each with its places, the empty ones left out.
pub struct Listing<'a> {
    pub current: &'a RunPlace,
    pub places: &'a [RunPlace],
    pub remote: Option<&'a [BranchChoice]>,
    /// Set where the project has several: the list is grouped by them.
    pub repositories: Option<&'a [RunRepository]>,
    /// Each repository a typed name is offered to be made in; `None` for the project's one.
    pub creates: &'a [Option<String>],
    pub words: &'a str,
    pub text: &'a RunPlaceText,
}

impl Listing<'_> {
    pub fn groups(&self) -> Vec<Group> {
        let t = self.text;
        let words = self.words;
        let fits = |place: &RunPlace| match &place.choice {
            None => matches(
                words,
                &format!(
                    "{} {}",
                    place.label,
                    place.detail.as_deref().unwrap_or_default()
                )
                .to_lowercase(),
            ),
            Some(choice) => matches(words, &choice.words()),
        };
        let known: Vec<RunPlace> = self.places.iter().filter(|p| fits(p)).cloned().collect();
        // What the remote has, past what is listed already.
        let fresh: Vec<RunPlace> = self
            .remote
            .map(|remote| found(remote, words, t))
            .unwrap_or_default()
            .iter()
            .map(place_of)
            .filter(|place| !self.places.iter().any(|one| same_ref(one, place)))
            .collect();
        // Several repositories: each has its own group, and its default branch is always there to go back to.
        let defaults: Vec<RunPlace> = self
            .repositories
            .unwrap_or_default()
            .iter()
            .map(|one| {
                place_of(&BranchChoice::Branch {
                    branch: one.default_branch.clone(),
                    repository: Some(one.name.clone()),
                })
            })
            .filter(|place| {
                fits(place) && !known.iter().chain(&fresh).any(|one| same_ref(one, place))
            })
            .collect();
        // A name typed that no branch has, where git takes it: offered to be made, last.
        let name = words.trim();
        let named = |place: &RunPlace| matches!(&place.choice, Some(BranchChoice::Branch { branch, .. }) if branch == name);
        let made: Vec<RunPlace> = if self.remote.is_none()
            || !branch_nameable(name)
            || self.places.iter().chain(&fresh).chain(&defaults).any(named)
        {
            Vec::new()
        } else {
            self.creates
                .iter()
                .map(|repository| RunPlace {
                    key: format!("{MADE}{}:{name}", repository.as_deref().unwrap_or_default()),
                    kind: PlaceKind::Branch,
                    label: name.to_owned(),
                    detail: None,
                    running: None,
                    failed: None,
                    choice: Some(BranchChoice::Branch {
                        branch: name.to_owned(),
                        repository: repository.clone(),
                    }),
                    several: None,
                })
                .collect()
        };
        let refs: Vec<RunPlace> = known
            .iter()
            .chain(&fresh)
            .chain(&defaults)
            .filter(|place| matches!(place.kind, PlaceKind::Pull | PlaceKind::Branch))
            .cloned()
            .collect();
        let of_kind = |places: &[RunPlace], kind: PlaceKind| -> Vec<RunPlace> {
            places.iter().filter(|p| p.kind == kind).cloned().collect()
        };
        let group = |key: &str, label: Option<&str>, places: Vec<RunPlace>| Group {
            key: key.to_owned(),
            label: label.map(str::to_owned),
            repository: None,
            places,
        };
        let mut groups = vec![
            group("main", None, of_kind(&known, PlaceKind::Main)),
            group("tasks", Some(t.tasks), of_kind(&known, PlaceKind::Task)),
        ];
        match self.repositories {
            Some(repositories) => {
                for one in repositories {
                    let mut places: Vec<RunPlace> = refs
                        .iter()
                        .filter(|p| {
                            p.choice.as_ref().and_then(BranchChoice::repository)
                                == Some(one.name.as_str())
                        })
                        .cloned()
                        .collect();
                    places.sort_by_key(|place| rank(place, one));
                    groups.push(Group {
                        key: format!("in:{}", one.name),
                        label: Some(one.name.clone()),
                        repository: Some(one.clone()),
                        places,
                    });
                }
                let loose: Vec<RunPlace> = refs
                    .iter()
                    .filter(|p| {
                        let of = p
                            .choice
                            .as_ref()
                            .and_then(BranchChoice::repository)
                            .unwrap_or_default();
                        !repositories.iter().any(|one| one.name == of)
                    })
                    .cloned()
                    .collect();
                groups.push(group(
                    "pulls",
                    Some(t.pulls),
                    of_kind(&loose, PlaceKind::Pull),
                ));
                let mut branches = of_kind(&loose, PlaceKind::Branch);
                branches.extend(made);
                groups.push(group("branches", Some(t.branches), branches));
            }
            None => {
                let listed: Vec<RunPlace> = known.iter().chain(&fresh).cloned().collect();
                groups.push(group(
                    "pulls",
                    Some(t.pulls),
                    of_kind(&listed, PlaceKind::Pull),
                ));
                let mut branches = of_kind(&listed, PlaceKind::Branch);
                branches.extend(made);
                groups.push(group("branches", Some(t.branches), branches));
            }
        }
        groups.retain(|group| !group.places.is_empty());
        groups
    }
}

/// What a story's JSON gives the picker, beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunPlaceProps {
    /// Where Run runs now.
    pub current: RunPlace,
    /// The default branch, the tasks it can run in, and the pull requests and branches something runs or failed on:
    /// those are listed whatever the remote says.
    #[serde(default)]
    pub places: Vec<RunPlace>,
    /// What the remote has to run on, pull requests first; `None` while Althar asks it.
    #[serde(default)]
    pub remote: Option<Vec<BranchChoice>>,
    /// A line at its foot, where something is worth saying.
    #[serde(default)]
    pub note: Option<SharedString>,
    /// Why it lists less than it might, as the remote out of reach: at its foot, said as a problem, in place of the note.
    #[serde(default)]
    pub problem: Option<SharedString>,
    #[serde(default)]
    pub create_from: Option<String>,
    #[serde(default)]
    pub repositories: Option<Vec<RunRepository>>,
    /// Hosts of its repositories' remotes that Althar has no connection to, by name.
    #[serde(default)]
    pub hosts: Vec<String>,
    /// What is typed is being searched on the host, past the pull requests listed.
    #[serde(default)]
    pub searching: bool,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub default_query: String,
    #[serde(default)]
    pub open: Option<bool>,
    #[serde(default)]
    pub default_open: bool,
}

type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// What the picker keeps across frames.
struct Finding {
    /// Open, where the consumer doesn't hold it.
    open: bool,
    /// Which opening it is: each opens on a field of its own, holding what `defaultQuery` says.
    opening: usize,
    /// The row the keys are on.
    active: usize,
    /// That row, by its key, once moved to: it stays on it where the list changes under it, as the remote answers.
    on: Option<String>,
    /// Brings the row the keys moved to into sight.
    reveal: Reveal,
    /// What its field's changes are told to.
    on_query: Option<On<SharedString>>,
    subscription: Option<(usize, Subscription)>,
    /// The opening whose field has been given focus, as Radix's auto focus gives it once the panel mounts.
    focused: Option<usize>,
}

/// The chip beside Run, and the places it opens on: `RunPlacePicker::new("place", props).on_pick(…)`.
#[derive(IntoElement)]
pub struct RunPlacePicker {
    id: ElementId,
    props: RunPlaceProps,
    on_pick: Option<On<RunPlace>>,
    on_create: Option<On<(String, Option<String>)>>,
    on_connect: Option<On<String>>,
    on_query_change: Option<On<String>>,
    on_open_change: Option<On<bool>>,
    text: RunPlaceText,
}

impl RunPlacePicker {
    pub fn new(id: impl Into<ElementId>, props: RunPlaceProps) -> RunPlacePicker {
        RunPlacePicker {
            id: id.into(),
            props,
            on_pick: None,
            on_create: None,
            on_connect: None,
            on_query_change: None,
            on_open_change: None,
            text: words().kit.chrome.run_place,
        }
    }

    /// Picks where Run runs.
    pub fn on_pick(mut self, on: impl Fn(RunPlace, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(on));
        self
    }

    /// Makes a branch the remote doesn't have, from `createFrom`, in a repository where the project has several: a row,
    /// last, for a name typed that no branch has.
    pub fn on_create(
        mut self,
        on: impl Fn(String, Option<String>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_create = Some(Rc::new(move |(branch, repository), window, cx| {
            on(branch, repository, window, cx)
        }));
        self
    }

    /// Connects a host: opens where it is done. Without it, the host is named only.
    pub fn on_connect(mut self, on: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_connect = Some(Rc::new(on));
        self
    }

    pub fn on_query_change(mut self, on: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_query_change = Some(Rc::new(on));
        self
    }

    /// It opens: the consumer asks the remote then.
    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// The words, where the consumer's differ.
    pub fn text(mut self, text: RunPlaceText) -> Self {
        self.text = text;
        self
    }
}

impl RenderOnce for RunPlacePicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let props = self.props;
        let t = self.text;
        let finding = window.use_keyed_state((id.clone(), "finding"), cx, |_, _| Finding {
            open: props.default_open,
            opening: 0,
            active: 0,
            on: None,
            reveal: Reveal::default(),
            on_query: None,
            subscription: None,
            focused: None,
        });
        let opened = props.open.unwrap_or(finding.read(cx).open);
        let set_open: On<bool> = {
            let (finding, on) = (finding.clone(), self.on_open_change.clone());
            Rc::new(move |next, window, cx| {
                finding.update(cx, |finding, _| {
                    if next && !finding.open {
                        // Each opening is a fresh field, on the first row, as the web's mounts anew.
                        finding.opening += 1;
                        (finding.active, finding.on) = (0, None);
                    }
                    finding.open = next;
                });
                if let Some(on) = &on {
                    on(next, window, cx);
                }
                window.refresh();
            })
        };

        let current = props.current.clone();
        let trigger = Button::new((id.clone(), "chip"), current.label.clone())
            .size(ButtonSize::Small)
            .variant(ButtonVariant::Quiet)
            .icon(glyph_of(current.kind))
            .trailing_icon(IconName::ChevronD)
            // `title`, which names nothing where its words do: read as its description.
            .description(t.label)
            // `className={s.chip}`, and in the button's own `<span>` (`.chip > span`) the label, cut short.
            .class(&STYLES, "chip")
            .content(
                El::new().tag("span").child(
                    el(&STYLES, "chipLabel")
                        .tag("span")
                        .when(current.mono(), |label| label.class(&STYLES, "mono"))
                        .text(current.label.clone()),
                ),
            );

        let popover = Popover::new(id.clone(), trigger, t.label)
            .placement(Placement::Below)
            .align(Align::End)
            .width(520.)
            .padded(false)
            .open(opened)
            .on_open_change({
                let set = set_open.clone();
                move |next, window, cx| set(next, window, cx)
            });
        // Given whether it is open or not: the popover draws it while it is open and as it leaves, so the panel keeps
        // what it held as it closes, and the focus it gives back was still inside it.
        let reveal = finding.read(cx).reveal.clone();
        popover.child(Places {
            id: (id.clone(), "places").into(),
            finding: finding.clone(),
            reveal,
            props,
            creates_with: self.on_create.is_some(),
            on_pick: self.on_pick.clone(),
            on_create: self.on_create.clone(),
            on_connect: self.on_connect.clone(),
            on_query_change: self.on_query_change.clone(),
            set_open,
            text: t,
        })
    }
}

/// The open picker: a field, then the places it finds, grouped.
#[derive(IntoElement)]
struct Places {
    id: ElementId,
    finding: Entity<Finding>,
    reveal: Reveal,
    props: RunPlaceProps,
    creates_with: bool,
    on_pick: Option<On<RunPlace>>,
    on_create: Option<On<(String, Option<String>)>>,
    on_connect: Option<On<String>>,
    on_query_change: Option<On<String>>,
    set_open: On<bool>,
    text: RunPlaceText,
}

impl RenderOnce for Places {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let t = self.text;
        let id = self.id.clone();
        let props = &self.props;
        let opening = self.finding.read(cx).opening;

        // The field, a fresh one each opening, holding what is typed.
        let input = window.use_keyed_state(
            (id.clone(), format!("field-{opening}")),
            cx,
            |window, cx| {
                InputState::new(window, cx)
                    .placeholder(t.find)
                    .default_value(props.default_query.clone())
            },
        );
        if self.finding.read(cx).focused != Some(opening) {
            self.finding
                .update(cx, |finding, _| finding.focused = Some(opening));
            let field = input.read(cx).focus_handle(cx);
            focus_as_drawn(&field, window, cx);
        }
        if let Some(query) = &props.query
            && input.read(cx).value().as_ref() != query.as_str()
        {
            let query = query.clone();
            input.update(cx, |input, cx| input.set_value(query, window, cx));
        }
        input.update(cx, |input, _| {
            input.set_editor_style(InputEditorStyle {
                foreground: colour(theme.t_1),
                muted_foreground: colour(theme.t_3),
                caret: colour(theme.t_1),
                selection: colour(theme.selection),
                ..InputEditorStyle::default()
            })
        });
        // What its changes are told to, as this frame gives it, heard by the one subscription each field has.
        {
            let (finding, on) = (self.finding.clone(), self.on_query_change.clone());
            let on_query: On<SharedString> = Rc::new(move |value, window, cx| {
                finding.update(cx, |finding, _| (finding.active, finding.on) = (0, None));
                if let Some(on) = &on {
                    on(value.to_string(), window, cx);
                }
                window.refresh();
            });
            self.finding
                .update(cx, |finding, _| finding.on_query = Some(on_query));
        }
        if self
            .finding
            .read(cx)
            .subscription
            .as_ref()
            .is_none_or(|(of, _)| *of != opening)
        {
            let finding = self.finding.downgrade();
            let subscription = window.subscribe(&input, cx, move |state, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let on = finding
                        .upgrade()
                        .and_then(|finding| finding.read(cx).on_query.clone());
                    if let Some(on) = on {
                        on(state.read(cx).value(), window, cx);
                    }
                }
            });
            self.finding.update(cx, |finding, _| {
                finding.subscription = Some((opening, subscription))
            });
        }
        let words = match &props.query {
            Some(query) => query.clone(),
            None => input.read(cx).value().to_string(),
        };
        let typed = !words.trim().is_empty();

        let several = props
            .repositories
            .as_deref()
            .filter(|repositories| repositories.len() >= 2);
        let creates: Vec<Option<String>> = match (self.creates_with, &props.repositories) {
            (false, _) => Vec::new(),
            (true, Some(repositories)) => repositories
                .iter()
                .map(|one| Some(one.name.clone()))
                .collect(),
            (true, None) => vec![None],
        };
        let groups = Listing {
            current: &props.current,
            places: &props.places,
            remote: props.remote.as_deref(),
            repositories: several,
            creates: &creates,
            words: &words,
            text: &t,
        }
        .groups();
        let rows: Rc<Vec<RunPlace>> = Rc::new(
            groups
                .iter()
                .flat_map(|group| group.places.iter().cloned())
                .collect(),
        );
        let at = self.finding.update(cx, |finding, _| {
            let moved =
                (finding.on.as_ref()).and_then(|on| rows.iter().position(|row| row.key == *on));
            if moved.is_none() {
                finding.on = None;
            }
            finding.active = (moved.unwrap_or(finding.active)).min(rows.len().saturating_sub(1));
            finding.active
        });

        // A row picked: one that makes a branch makes it; any other picks where Run runs. Either way it closes.
        let pick: On<usize> = {
            let rows = rows.clone();
            let (on_pick, on_create, set_open) = (
                self.on_pick.clone(),
                self.on_create.clone(),
                self.set_open.clone(),
            );
            Rc::new(move |index, window, cx| {
                let Some(place) = rows.get(index) else {
                    return;
                };
                match made_of(place) {
                    Some(made) => {
                        if let Some(on) = &on_create {
                            on(made, window, cx);
                        }
                    }
                    None => {
                        if let Some(on) = &on_pick {
                            on(place.clone(), window, cx);
                        }
                    }
                }
                set_open(false, window, cx);
            })
        };

        // `<div className={s.field}>`, on a `div` that hears the arrows and Enter before the field does.
        let field = {
            let (keys, listed, pick) = (self.finding.clone(), rows.clone(), pick.clone());
            el(&STYLES, "field")
                .on_div(
                    div().capture_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        if key.modifiers.modified() {
                            return;
                        }
                        let last = listed.len().saturating_sub(1);
                        let at = keys.read(cx).active.min(last);
                        if matches!(key.key.as_str(), "down" | "up") {
                            keys.read(cx).reveal.ask();
                        }
                        match key.key.as_str() {
                            "down" | "up" => {
                                let to = match key.key.as_str() {
                                    "down" => (at + 1).min(last),
                                    _ => at.saturating_sub(1),
                                };
                                let on = listed.get(to).map(|row| row.key.clone());
                                keys.update(cx, |finding, _| {
                                    (finding.active, finding.on) = (to, on);
                                });
                            }
                            "enter" => {
                                if !listed.is_empty() {
                                    pick(at, window, cx);
                                }
                            }
                            _ => return,
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                        window.refresh();
                    }),
                )
                .child(glyph(IconName::Search))
                .element(
                    // `.field input`: the kit's Input is no element of this module's tree, so it is told here what
                    // the selector says (`flex: 1; min-width: 0; font-size: 13px; color: var(--t-1)`).
                    div()
                        .id((id.clone(), "find"))
                        // The field's focus is the combobox's, as the web's `<input role="combobox">` is one element.
                        .track_focus(&input.read(cx).focus_handle(cx))
                        .role(Role::EditableComboBox)
                        .aria_label(t.find)
                        .aria_placeholder(t.find)
                        .aria_expanded(!rows.is_empty())
                        .aria(Aria {
                            has_popup: Some(HasPopup::Listbox),
                            ..Aria::default()
                        })
                        .when(!words.is_empty(), |field| field.aria_value(words.clone()))
                        .flex()
                        .items_center()
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(13.))
                        .text_color(colour(theme.t_1))
                        .cursor_text()
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .child(LineInput::new(&input).spell_check(false)),
                        )
                        .observe(),
                )
                .element(
                    HoverCard::new(
                        (id.clone(), "picking"),
                        // `className={s.info}`, which the kit's IconButton takes through `Styled` (it is the card's
                        // opener, so no `El` can stand around it): `flex: none; margin: -4px -6px -4px 0;
                        // color: var(--t-4)`.
                        IconButton::new((id.clone(), "info"), IconName::Info, t.picking_label)
                            .size(IconButtonSize::Small)
                            .tooltip(None)
                            .flex_none()
                            .mt(px(-4.))
                            .mb(px(-4.))
                            .mr(px(-6.))
                            .text_color(colour(theme.t_4)),
                        div().child(t.picking),
                        t.picking,
                    )
                    .placement(Placement::Below)
                    .align(Align::End)
                    .width(260.),
                )
        };

        // `<div className={s.host}>`: its glyph, its name over what that costs, and the way to connect it.
        let hosts: Vec<El> = props
            .hosts
            .iter()
            .enumerate()
            .map(|(n, host)| {
                let on = self.on_connect.clone();
                let host = host.clone();
                el(&STYLES, "host")
                    .child(glyph(IconName::Plug))
                    .child(
                        el(&STYLES, "hostWords")
                            .tag("span")
                            .child(
                                el(&STYLES, "hostName")
                                    .tag("span")
                                    .attr("title", host.clone())
                                    .text(host.clone()),
                            )
                            .child(el(&STYLES, "hostWhat").tag("span").text(t.needs_connection)),
                    )
                    .when_some(on, |band, on| {
                        band.element(
                            Button::new((id.clone(), format!("connect-{n}")), t.connect)
                                .size(ButtonSize::Small)
                                .aria_label(t.connect_host(&host))
                                .on_click(move |_, window, cx| on(host.clone(), window, cx)),
                        )
                    })
            })
            .collect();

        let is_current = |place: &RunPlace| {
            place.key == props.current.key
                || (props.current.kind == PlaceKind::Main
                    && match &place.choice {
                        Some(BranchChoice::Branch { branch, repository }) => {
                            props.repositories.as_deref().is_some_and(|all| {
                                all.iter().any(|one| {
                                    Some(&one.name) == repository.as_ref() && one.branch == *branch
                                })
                            })
                        }
                        _ => false,
                    })
        };

        let mut index = 0;
        let mut listed: Vec<El> = Vec::new();
        for (n, group) in groups.iter().enumerate() {
            let grouped = group.repository.is_some();
            let head: Option<El> = match (&group.repository, &group.label) {
                // `<div className={s.repositoryHead}>`: its name, its default, and where it is now if elsewhere.
                (Some(repository), _) => Some(
                    el(&STYLES, "repositoryHead")
                        .child(
                            el(&STYLES, "repositoryName")
                                .tag("span")
                                .text(repository.name.clone()),
                        )
                        .child(
                            el(&STYLES, "repositoryDefault")
                                .tag("span")
                                .text(format!("{} ", t.default_is))
                                .child(
                                    el(&STYLES, "mono")
                                        .tag("span")
                                        .text(repository.default_branch.clone()),
                                ),
                        )
                        .when(repository.branch != repository.default_branch, |head| {
                            head.child(
                                el(&STYLES, "repositoryNow mono")
                                    .tag("span")
                                    .text(repository.branch.clone()),
                            )
                        }),
                ),
                (None, Some(label)) => Some(el(&STYLES, "label").text(label.clone())),
                (None, None) => None,
            };
            let mut rows_of: Vec<El> = Vec::new();
            for place in &group.places {
                rows_of.push(self.row(
                    place,
                    index,
                    index == at,
                    grouped,
                    is_current(place),
                    pick.clone(),
                ));
                index += 1;
            }
            // `<div role="group">`, a repository's with `.repository`: `.repository + .repository` rules them apart.
            listed.push(
                El::new()
                    .when(grouped, |group| group.class(&STYLES, "repository"))
                    .on(div()
                        .id((id.clone(), format!("group-{n}")))
                        .when_some(group.label.clone(), |group, label| {
                            group.role(Role::Group).aria_label(label)
                        }))
                    .finish(|group| group.observe().into_any_element())
                    .children(head)
                    .children(rows_of),
            );
        }

        // `<p className={s.quiet}>`: a spinner, where it waits, and its words.
        let quiet = |words: SharedString, spinning: bool, key: &'static str| {
            el(&STYLES, "quiet")
                .tag("p")
                .when(spinning, |line| {
                    line.element(Spinner::new((id.clone(), key)).size(SpinnerSize::Small))
                })
                .text(words)
        };
        // `.results`: GPUI's scroll host (`overflow-y: auto` is its wheel), under an id to keep its offset by.
        let results = el(&STYLES, "results")
            .on(div()
                .id((id.clone(), "results"))
                .overflow_y_scroll()
                .track_scroll(self.reveal.scroll()))
            .when(!rows.is_empty(), |results| {
                results.child(
                    El::new()
                        .on(div()
                            .id((id.clone(), "list"))
                            .role(Role::ListBox)
                            .aria_label(t.find))
                        .finish(|list| list.observe().into_any_element())
                        .children(listed),
                )
            })
            .when(props.remote.is_none(), |results| {
                results.child(quiet(t.loading.into(), true, "loading"))
            })
            .when(
                typed && props.remote.is_some() && props.searching,
                |results| results.child(quiet(t.searching.into(), true, "searching")),
            )
            .when(
                typed && props.remote.is_some() && !props.searching && rows.is_empty(),
                |results| results.child(quiet(t.none(words.trim()).into(), false, "none")),
            );

        let foot: Option<El> = match (&props.problem, &props.note) {
            (Some(problem), _) => Some(el(&STYLES, "note").element(
                Problem::new((id.clone(), "problem"), problem.clone()).size(ProblemSize::Small),
            )),
            (None, Some(note)) => Some(el(&STYLES, "note").tag("p").text(note.clone())),
            (None, None) => None,
        };

        // What it found, said as it changes: nothing, before anything is typed.
        let found: SharedString = match (typed, rows.is_empty()) {
            (false, _) => SharedString::default(),
            (true, true) => t.none(words.trim()).into(),
            (true, false) => t.count(rows.len() as f64).into(),
        };

        // `.picker { height: min(460px, 66vh) }`: its height stays as it is typed in.
        el(&STYLES, "picker")
            .id(id.clone())
            .child(field)
            // `<span aria-live="polite">`: what it found, said as it changes.
            .child(
                El::new()
                    .tag("span")
                    .live((id.clone(), "found"))
                    .when(typed, |live| live.element(VisuallyHidden::new(found))),
            )
            .children(hosts)
            .child(results)
            .children(foot)
    }
}

impl Places {
    /// One place: checked where Run runs; its name, and quieter, what it is; what runs there, at its end.
    fn row(
        &self,
        place: &RunPlace,
        index: usize,
        selected: bool,
        grouped: bool,
        current: bool,
        pick: On<usize>,
    ) -> El {
        let t = &self.text;
        let props = &self.props;
        let reveal = self.reveal.clone();
        let made = made_of(place).is_some();
        let choice = place.choice.as_ref();
        let several = props
            .repositories
            .as_deref()
            .filter(|repositories| repositories.len() >= 2);
        let repository = several.and_then(|all| {
            all.iter()
                .find(|one| Some(one.name.as_str()) == choice.and_then(BranchChoice::repository))
        });
        // Quieter, under a pull request's title: its branch, its author, a draft or a fork's; and the repository, of
        // several.
        let mut meta: Vec<(String, bool)> = Vec::new();
        if let Some(choice) = choice {
            if let BranchChoice::Pull {
                branch,
                author,
                draft,
                fork,
                ..
            } = choice
            {
                meta.extend(branch.clone().map(|branch| (branch, true)));
                meta.extend(author.clone().map(|author| (author, false)));
                if *draft == Some(true) {
                    meta.push((t.draft.to_owned(), false));
                }
                if *fork == Some(true) {
                    meta.push((t.fork.to_owned(), false));
                }
            }
            if made && let Some(from) = &props.create_from {
                meta.push((t.from(from), false));
            }
            if !(grouped && !made)
                && let Some(repository) = choice.repository()
            {
                meta.push((repository.to_owned(), false));
            }
        }
        meta.retain(|(text, _)| !text.is_empty());
        // Of several repositories, what each runs: the first row says them all, the default branch says so.
        let parts: Vec<(String, bool)> = match (place.kind, place.several(), several) {
            (PlaceKind::Main, true, Some(all)) => all
                .iter()
                .map(|one| (format!("{} {}", one.name, one.branch), false))
                .collect(),
            _ => match (repository, choice) {
                (Some(repository), Some(BranchChoice::Branch { branch, .. }))
                    if *branch == repository.default_branch =>
                {
                    std::iter::once((t.is_default.to_owned(), false))
                        .chain(meta)
                        .collect()
                }
                _ => meta,
            },
        };
        let there: Option<(String, bool)> = match (&place.failed, &place.running) {
            (Some(failed), _) => Some((failed.clone(), true)),
            (None, Some(running)) if !running.is_empty() => {
                let running: Vec<&str> = running.iter().map(String::as_str).collect();
                Some((t.running(&running), false))
            }
            _ => None,
        };

        // `<span className={s.head}>`: a pull request's title and its number; a branch to make; or the place's name.
        let (head, head_words): (El, String) = match (place.kind, made) {
            (PlaceKind::Pull, _) => {
                let name = place.detail.clone().unwrap_or_else(|| place.label.clone());
                (
                    el(&STYLES, "head")
                        .tag("span")
                        .child(el(&STYLES, "title").tag("span").text(name.clone()))
                        .child(el(&STYLES, "number").tag("span").text(place.label.clone())),
                    format!("{name} {}", place.label),
                )
            }
            (_, true) => (
                el(&STYLES, "head").tag("span").child(
                    el(&STYLES, "title")
                        .tag("span")
                        .text(format!("{} ", t.create))
                        .child(el(&STYLES, "mono").tag("span").text(place.label.clone())),
                ),
                format!("{} {}", t.create, place.label),
            ),
            _ => (
                el(&STYLES, "head").tag("span").child(
                    el(&STYLES, "title")
                        .tag("span")
                        .when(place.mono(), |title| title.class(&STYLES, "mono"))
                        .text(place.label.clone()),
                ),
                place.label.clone(),
            ),
        };
        let pieces: Vec<(String, bool)> = parts
            .iter()
            .enumerate()
            .map(|(n, (text, mono))| match n {
                0 => (text.clone(), *mono),
                _ => (format!(" · {text}"), *mono),
            })
            .collect();
        let meta_words: String = pieces.iter().map(|(text, _)| text.as_str()).collect();
        // Named by its words, as Chromium names an option by what it holds: a space between its blocks.
        let name = [
            Some(head_words),
            Some(meta_words),
            there.as_ref().map(|(text, _)| text.clone()),
        ]
        .into_iter()
        .flatten()
        .filter(|words| !words.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        let main = el(&STYLES, "main")
            .tag("span")
            .child(head)
            .when(!pieces.is_empty(), |main| {
                // `<span className={s.meta}>`: each part a span of its line, a branch's in mono.
                main.child(
                    el(&STYLES, "meta")
                        .tag("span")
                        .children(pieces.into_iter().map(|(text, mono)| {
                            El::new()
                                .tag("span")
                                .when(mono, |part| part.class(&STYLES, "mono"))
                                .text(text)
                        })),
                )
            });

        let (hover, press) = (self.finding.clone(), pick);
        let pointed = place.key.clone();
        let row = (self.id.clone(), format!("row-{index}"));
        // `<div role="option" className={s.row}>`: `[aria-selected='true']` washes it, and `:active`, which the engine
        // follows by its id.
        el(&STYLES, "row")
            .id(row.clone())
            .attr("aria-selected", if selected { "true" } else { "false" })
            .on(div()
                .id(row)
                .role(Role::ListBoxOption)
                .aria_label(name)
                .aria_selected(selected)
                .on_mouse_move(move |_, window, cx| {
                    if hover.read(cx).active != index {
                        hover.update(cx, |finding, _| {
                            (finding.active, finding.on) = (index, Some(pointed.clone()));
                        });
                        window.refresh();
                    }
                })
                // A press picks it; focus stays in the field, which owns the keys.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |_, window, cx| press(index, window, cx)))
            .finish(move |row| {
                let row = row
                    .aria(Aria {
                        active: selected,
                        ..Aria::default()
                    })
                    .observe();
                Revealed::new(row, selected, &reveal).into_any_element()
            })
            .child(el(&STYLES, "check").tag("span").when(current, |check| {
                check.glyph(Icon::new(IconName::Check).size(12.))
            }))
            .child(glyph(if made {
                IconName::Plus
            } else {
                glyph_of(place.kind)
            }))
            .child(main)
            .when_some(there, |row, (text, bad)| {
                row.child(
                    el(&STYLES, "there")
                        .tag("span")
                        .when(bad, |there| there.class(&STYLES, "bad"))
                        .text(text),
                )
            })
    }
}

/// `<Icon size={13} className={s.glyph} />`.
fn glyph(name: IconName) -> El {
    el(&STYLES, "glyph")
        .tag("svg")
        .styling(Icon::new(name).size(13.))
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use althar_words::words;

    use super::*;

    fn pr() -> BranchChoice {
        BranchChoice::Pull {
            number: 12,
            name: "PR #12".into(),
            title: "Batch payouts".into(),
            branch: Some("feature/batch".into()),
            author: None,
            draft: None,
            fork: None,
            repository: None,
        }
    }

    fn branch() -> BranchChoice {
        BranchChoice::Branch {
            branch: "release/2.4".into(),
            repository: None,
        }
    }

    fn main_place() -> RunPlace {
        RunPlace {
            key: "main".into(),
            kind: PlaceKind::Main,
            label: "main".into(),
            detail: None,
            running: None,
            failed: None,
            choice: None,
            several: None,
        }
    }

    /// What the remote offers is found by number, title, branch and author.
    #[test]
    fn what_the_remote_offers_is_found() {
        let t = words().kit.chrome.run_place;
        assert_eq!(found(&[pr(), branch()], "batch", &t), [pr()]);
        assert_eq!(found(&[pr(), branch()], "#12", &t), [pr()]);
        assert_eq!(found(&[pr(), branch()], "release", &t), [branch()]);
    }

    /// It offers a pull request's number nobody listed.
    #[test]
    fn it_offers_a_number_nobody_listed() {
        let t = words().kit.chrome.run_place;
        let first = found(&[pr()], "40", &t).remove(0);
        assert!(matches!(
            first,
            BranchChoice::Pull { number: 40, ref name, .. } if name == "#40"
        ));
    }

    /// A choice becomes a place keyed as the choice is.
    #[test]
    fn a_choice_becomes_a_place_keyed_as_it_is() {
        let place = place_of(&pr());
        assert_eq!(place.key, pr().key());
        assert_eq!(
            (place.kind, place.label.as_str(), place.detail.as_deref()),
            (PlaceKind::Pull, "PR #12", Some("Batch payouts"))
        );
        let place = place_of(&branch());
        assert_eq!(
            (place.key.as_str(), place.kind, place.label.as_str()),
            (":release/2.4", PlaceKind::Branch, "release/2.4")
        );
    }

    /// The places listed, a known pull request once, in their order.
    #[test]
    fn it_lists_the_places_a_known_pull_request_once() {
        let t = words().kit.chrome.run_place;
        let known = RunPlace {
            failed: Some("Dashboard exited 1".into()),
            ..place_of(&pr())
        };
        let task = RunPlace {
            key: "task:t1".into(),
            kind: PlaceKind::Task,
            label: "Refunds".into(),
            running: Some(vec!["Storybook".into()]),
            ..main_place()
        };
        let places = [main_place(), task, known];
        let remote = [pr(), branch()];
        let groups = Listing {
            current: &places[0],
            places: &places,
            remote: Some(&remote),
            repositories: None,
            creates: &[],
            words: "",
            text: &t,
        }
        .groups();
        let labels: Vec<&str> = groups
            .iter()
            .flat_map(|group| group.places.iter().map(|place| place.label.as_str()))
            .collect();
        assert_eq!(labels, ["main", "Refunds", "PR #12", "release/2.4"]);
        assert_eq!(
            groups.iter().map(|g| g.key.as_str()).collect::<Vec<_>>(),
            ["main", "tasks", "pulls", "branches"]
        );
    }

    /// A name typed that no branch has is offered to be made, last, once per repository; a name a branch has, or one
    /// git wouldn't take, never.
    #[test]
    fn a_new_name_is_offered_to_be_made() {
        let t = words().kit.chrome.run_place;
        let places = [main_place()];
        let remote = [branch()];
        let listing = |words: &str, creates: &[Option<String>]| {
            Listing {
                current: &places[0],
                places: &places,
                remote: Some(&remote),
                repositories: None,
                creates,
                words,
                text: &t,
            }
            .groups()
            .into_iter()
            .flat_map(|group| group.places)
            .filter(|place| made_of(place).is_some())
            .count()
        };
        assert_eq!(listing("release/2.5", &[None]), 1);
        assert_eq!(
            listing("release/2.5", &[Some("api".into()), Some("web".into())]),
            2
        );
        assert_eq!(listing("release/2.4", &[None]), 0);
        assert_eq!(listing("two words", &[None]), 0);
        assert_eq!(listing("release/2.5", &[]), 0);
    }

    /// While the remote is asked, only what is known is listed, and nothing is offered to be made.
    #[test]
    fn asking_the_remote_lists_what_is_known() {
        let t = words().kit.chrome.run_place;
        let places = [main_place()];
        let groups = Listing {
            current: &places[0],
            places: &places,
            remote: None,
            repositories: None,
            creates: &[None],
            words: "",
            text: &t,
        }
        .groups();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].places[0].label, "main");
    }

    /// Moved to with the arrows, a row stays the one Enter picks as the remote's answer puts others before it.
    #[test]
    fn stays_on_the_row_moved_to_as_the_remote_answers() {
        use crate::harness;
        let (remote, picked) = (Rc::new(Cell::new(false)), Rc::new(RefCell::new(None)));
        let (answered, picks) = (remote.clone(), picked.clone());
        let mut app = harness::app();
        let cx = harness::open(&mut app, move |_, _| {
            let picks = picks.clone();
            let known = place_of(&branch());
            let props = RunPlaceProps {
                current: main_place(),
                places: vec![main_place(), known],
                remote: answered.get().then(|| vec![pr()]),
                note: None,
                problem: None,
                create_from: None,
                repositories: None,
                hosts: Vec::new(),
                searching: false,
                query: None,
                default_query: String::new(),
                open: None,
                default_open: true,
            };
            RunPlacePicker::new("place", props)
                .on_pick(move |place, _, _| *picks.borrow_mut() = Some(place.key))
                .into_any_element()
        });
        harness::frame(cx);
        harness::keys("down", cx);
        remote.set(true);
        harness::frame(cx);
        harness::keys("enter", cx);
        assert_eq!(picked.borrow().as_deref(), Some(":release/2.4"));
    }
}
