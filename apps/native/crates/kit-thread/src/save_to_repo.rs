//! `thread/Canvas/SaveToRepo`: saving an artifact to a repository (ADR-104), from its panel's head: the project keeps
//! one place for its artifacts, so this opens on that place, with the artifact's folder named in place, and Save.
//! Somewhere else opens the repository's folders as a tree, to put it anywhere, and can make the folder picked the
//! place from now on. The first save in a project is Althar's pick, with why, and makes it the place. How it goes in
//! (a pull request of its own, or straight to the default branch) and when it is committed are the project's setting,
//! said in a line with Settings beside it. Saved, it opens where it is: to move it, commit its newest version, or stop
//! saving it.
//!
//! Drawn from `SaveToRepo.module.css`.
//!
//! Written in Rust beside its elements, as the engine draws neither:
//! - **the folder name's width.** The web's field is an `<input size={max(4, length)}>`, as wide as the browser makes
//!   a field of so many characters, which no declaration of the module says: [`name_width`] is Chromium's sum
//!   (`LayoutTextControlSingleLine::PreferredContentLogicalWidth`), from the average and the widest character of the
//!   face the web draws the name in;
//! - **the find field's placeholder** is in the browser's own ink for one (the module gives it none), the same in
//!   both appearances: [`PLACEHOLDER`].
//!
//! `min-width: 4ch` of the name's field isn't read (the engine has no `ch`); a field of four characters is wider than
//! that already.

use std::{collections::BTreeSet, rc::Rc, sync::Arc};

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _},
    css::{El, Module, State, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{
        Button, ButtonSize, ButtonVariant, ClickHandler, LinkButton, Pressable, Select,
        SelectOption, Switch,
    },
    theme::colour,
};
use althar_words::{types::SaveToRepoText, words};
use gpui_kit::{
    App, ClickEvent, ElementId, Entity, Focusable as _, Hsla, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Subscription, Window,
    base::input::{Input, InputEditorStyle, InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
    rgb,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/Canvas/SaveToRepo.module.css");

/// The ink Chromium gives a placeholder no style colours (`input::placeholder` in its own sheet), light or dark.
const PLACEHOLDER: u32 = 0x75_75_75;

/// The name field's type and padding, as `.nameInput` sets them (`font: 12.5px var(--mono)`, `padding: 1px 4px`),
/// and the average and the widest character of the face the web draws it in, in em: `OS/2.xAvgCharWidth` and the
/// width of the `head` box of JetBrains Mono's latin face (602 and 2905 of 1000 units).
const NAME_FONT_PX: f32 = 12.5;
const NAME_PAD_PX: f32 = 8.;
const NAME_AVERAGE_EM: f32 = 0.602;
const NAME_WIDEST_EM: f32 = 2.905;

/// One of the project's repositories.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveToRepoRepository {
    pub id: SharedString,
    pub name: SharedString,
}

/// A folder in one of the project's repositories, with a trailing slash; empty for its root.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveToRepoPlace {
    pub repository_id: SharedString,
    pub repository: SharedString,
    pub folder: SharedString,
    /// Before the project's first save: why Althar picked it.
    pub why: Option<SharedString>,
}

/// The pull request a save went in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveToRepoPullRequest {
    pub number: u32,
    pub url: SharedString,
}

/// How the last save went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveState {
    Saving,
    #[default]
    Saved,
    Failed,
}

/// Where the artifact is saved, and how its last save went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveToRepoSaved {
    pub repository_id: SharedString,
    pub repository: SharedString,
    /// Its own folder, with a trailing slash: `design/gift-a-class/`.
    pub path: SharedString,
    pub version: Option<u32>,
    pub commit: Option<SharedString>,
    pub pull_request: Option<SaveToRepoPullRequest>,
    pub state: SaveState,
    pub problem: Option<SharedString>,
}

/// What a story's JSON gives it, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveToRepoProps {
    /// The artifact's title, and the name its folder takes unless the person changes it.
    pub title: SharedString,
    pub name: SharedString,
    /// Its newest version.
    pub version: u32,
    pub repositories: Vec<SaveToRepoRepository>,
    /// Where it goes unless picked elsewhere: the project's place; or, before its first save, Althar's pick with why.
    pub place: Option<SaveToRepoPlace>,
    /// Whether the project has its place yet: the first save makes it.
    pub first: bool,
    /// How it goes in and when it is committed, as the project's setting says, in a few words.
    pub rule: SharedString,
    pub saved: Option<SaveToRepoSaved>,
    /// The folders of the repository the tree shows, or none while they are read.
    pub folders: Option<Vec<SharedString>>,
}

/// Where a save goes: what `onSave` is given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveTo {
    pub repository_id: SharedString,
    pub path: SharedString,
    pub make_home: bool,
}

/// The folder a path is in, with its trailing slash, and its own name.
fn split(path: &str) -> (&str, &str) {
    let trimmed = path.strip_suffix('/').unwrap_or(path);
    match trimmed.rfind('/') {
        None => ("", trimmed),
        Some(cut) => (&trimmed[..=cut], &trimmed[cut + 1..]),
    }
}

/// A name a folder can take on every OS: letters, digits, dots, dashes and underscores, not only dots.
pub fn is_folder_name(name: &str) -> bool {
    (1..=80).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && name.bytes().any(|byte| byte != b'.')
}

/// A folder's path without its last character, its trailing slash.
fn unslashed(path: &str) -> &str {
    path.char_indices()
        .next_back()
        .map_or(path, |(at, _)| &path[..at])
}

/// The folders right inside `folder`, in order.
fn inside<'a>(folders: &'a [SharedString], folder: &str) -> Vec<&'a SharedString> {
    folders
        .iter()
        .filter(|one| {
            one.starts_with(folder)
                && one.as_ref() != folder
                && !unslashed(&one[folder.len()..]).contains('/')
        })
        .collect()
}

/// Every folder a path is in, from the top: `a/b/` gives `a/`, `a/b/`.
fn above(folder: &str) -> Vec<String> {
    let parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    (1..=parts.len())
        .map(|upto| format!("{}/", parts[..upto].join("/")))
        .collect()
}

/// The place picked, and the name its folder takes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Chosen {
    repository_id: SharedString,
    repository: SharedString,
    folder: SharedString,
    name: SharedString,
}

/// What saving does to the folder named: said in a tag beside its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tag {
    New,
    Moves,
    Git,
}

impl Tag {
    /// `data-tag`.
    fn attr(self) -> &'static str {
        match self {
            Tag::New => "new",
            Tag::Moves => "moves",
            Tag::Git => "git",
        }
    }

    fn words(self, t: &SaveToRepoText) -> &'static str {
        match self {
            Tag::New => t.new_tag,
            Tag::Moves => t.moves_tag,
            Tag::Git => t.in_git_tag,
        }
    }
}

/// What its main button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Save,
    Move,
    Again,
    Commit,
}

/// What the person has made of it so far: where it goes, whether the tree is open, and whether the folder picked
/// becomes the project's place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Draft {
    chosen: Chosen,
    elsewhere: bool,
    /// The first save makes the project's place; somewhere else becomes it only when asked.
    make_home: bool,
}

impl Draft {
    /// Where it opens: where it is saved, else the project's place, else the first repository's root.
    fn start(props: &SaveToRepoProps) -> Chosen {
        if let Some(saved) = &props.saved {
            let (folder, name) = split(&saved.path);
            return Chosen {
                repository_id: saved.repository_id.clone(),
                repository: saved.repository.clone(),
                folder: folder.to_owned().into(),
                name: name.to_owned().into(),
            };
        }
        let first = props.repositories.first();
        Chosen {
            repository_id: props
                .place
                .as_ref()
                .map(|place| place.repository_id.clone())
                .or(first.map(|first| first.id.clone()))
                .unwrap_or_default(),
            repository: props
                .place
                .as_ref()
                .map(|place| place.repository.clone())
                .or(first.map(|first| first.name.clone()))
                .unwrap_or_default(),
            folder: props
                .place
                .as_ref()
                .map(|place| place.folder.clone())
                .unwrap_or_default(),
            name: props.name.clone(),
        }
    }

    fn new(props: &SaveToRepoProps) -> Draft {
        Draft {
            chosen: Draft::start(props),
            elsewhere: false,
            make_home: props.first,
        }
    }

    /// The artifact's own folder, with its trailing slash.
    fn path(&self) -> String {
        format!("{}{}/", self.chosen.folder, self.chosen.name)
    }

    fn at_place(&self, props: &SaveToRepoProps) -> bool {
        props.place.as_ref().is_some_and(|place| {
            place.repository_id == self.chosen.repository_id && place.folder == self.chosen.folder
        })
    }

    /// Saved somewhere other than where it would go now.
    fn moved(&self, props: &SaveToRepoProps) -> bool {
        props.saved.as_ref().is_some_and(|saved| {
            saved.repository_id != self.chosen.repository_id || *saved.path != *self.path()
        })
    }

    fn tag(&self, props: &SaveToRepoProps) -> Tag {
        match (&props.saved, self.moved(props)) {
            (None, _) => Tag::New,
            (Some(_), true) => Tag::Moves,
            (Some(_), false) => Tag::Git,
        }
    }

    /// Why there, under the path: the project's place, or Althar's pick with why.
    fn why(&self, props: &SaveToRepoProps, t: &SaveToRepoText) -> Option<SharedString> {
        let place = props.place.as_ref().filter(|_| self.at_place(props))?;
        match (props.first, &place.why) {
            (true, Some(why)) => Some(t.pick(why).into()),
            (true, None) => None,
            (false, _) => Some(t.home.into()),
        }
    }

    /// Whether it asks to make the folder the project's place from now on.
    fn asks(&self, props: &SaveToRepoProps) -> bool {
        props.first || (self.elsewhere && !self.at_place(props))
    }

    /// A save is under way where it stands.
    fn saving(&self, props: &SaveToRepoProps) -> bool {
        props
            .saved
            .as_ref()
            .is_some_and(|saved| saved.state == SaveState::Saving)
            && !self.moved(props)
    }

    /// The last save failed where it stands.
    fn failed(&self, props: &SaveToRepoProps) -> bool {
        props
            .saved
            .as_ref()
            .is_some_and(|saved| saved.state == SaveState::Failed)
            && !self.moved(props)
    }

    fn action(&self, props: &SaveToRepoProps) -> Option<Action> {
        let Some(saved) = &props.saved else {
            return Some(Action::Save);
        };
        if self.moved(props) {
            Some(Action::Move)
        } else if saved.state == SaveState::Failed {
            Some(Action::Again)
        } else if saved.version.is_some_and(|version| version < props.version) {
            Some(Action::Commit)
        } else {
            None
        }
    }

    /// Whether it can be saved as named: a folder every OS can make, in a repository.
    fn can_save(&self) -> bool {
        is_folder_name(&self.chosen.name) && !self.chosen.repository_id.is_empty()
    }

    /// What `onSave` is given.
    fn save_to(&self, props: &SaveToRepoProps) -> SaveTo {
        SaveTo {
            repository_id: self.chosen.repository_id.clone(),
            path: self.path().into(),
            make_home: self.asks(props) && self.make_home,
        }
    }

    /// The tree is to show another repository: at its root.
    fn repository(&mut self, props: &SaveToRepoProps, repository_id: &str) {
        self.chosen.repository = props
            .repositories
            .iter()
            .find(|one| one.id.as_ref() == repository_id)
            .map(|one| one.name.clone())
            .unwrap_or_default();
        self.chosen.repository_id = repository_id.to_owned().into();
        self.chosen.folder = SharedString::default();
    }

    /// Somewhere else opens the tree; Back from it is back where it was, with the name as typed.
    fn turn(&mut self, props: &SaveToRepoProps) {
        if self.elsewhere {
            self.chosen = Chosen {
                name: self.chosen.name.clone(),
                ..Draft::start(props)
            };
        }
        self.elsewhere = !self.elsewhere;
    }
}

/// A row of the tree under the repository's own.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    /// The artifact's own folder, where it would land.
    New { depth: usize },
    Folder {
        path: SharedString,
        label: SharedString,
        depth: usize,
        /// Has folders of its own: it opens.
        deeper: bool,
        open: bool,
        /// The folder picked.
        here: bool,
    },
}

/// The tree's rows: each folder that has the words looked for (or holds one that has), those open with theirs
/// under them, and the artifact's own folder first in the one picked.
fn rows(all: &[SharedString], chosen: &str, open: &BTreeSet<SharedString>, q: &str) -> Vec<Row> {
    fn walk(
        folder: &str,
        depth: usize,
        all: &[SharedString],
        chosen: &str,
        open: &BTreeSet<SharedString>,
        q: &str,
        out: &mut Vec<Row>,
    ) {
        if folder == chosen {
            out.push(Row::New { depth });
        }
        let shows = |path: &str| {
            q.is_empty()
                || all
                    .iter()
                    .any(|one| one.starts_with(path) && one.to_lowercase().contains(q))
        };
        for path in inside(all, folder) {
            if !shows(path) {
                continue;
            }
            let is_open = !q.is_empty() || open.contains(path) || chosen.starts_with(path.as_ref());
            out.push(Row::Folder {
                path: path.clone(),
                label: unslashed(&path[folder.len()..]).to_owned().into(),
                depth,
                deeper: !inside(all, path).is_empty(),
                open: is_open,
                here: path.as_ref() == chosen,
            });
            if is_open {
                walk(path, depth + 1, all, chosen, open, q, out);
            }
        }
    }
    let mut out = Vec::new();
    walk("", 1, all, chosen, open, q, &mut out);
    out
}

/// No folder has the words looked for.
fn none_found(all: &[SharedString], q: &str) -> bool {
    !q.is_empty() && !all.iter().any(|one| one.to_lowercase().contains(q))
}

/// The name field's width, as Chromium sizes an `<input size>`: so many average characters, and the widest one's
/// width over an average one's, as its `LayoutTextControlSingleLine` adds ("for text inputs, IE adds some extra
/// width"), each rounded as it rounds them; then its padding, the field being a border box.
fn name_width(name: &str) -> f32 {
    let size = name.encode_utf16().count().max(4) as f32;
    let average = (NAME_AVERAGE_EM * NAME_FONT_PX).round();
    let widest = (NAME_WIDEST_EM * NAME_FONT_PX).round();
    (average * size).ceil() + (widest - average) + NAME_PAD_PX
}

/// What it keeps across frames.
#[derive(Default)]
struct Kept {
    started: bool,
    draft: Draft,
    /// How many times the tree was opened: its open folders and what is looked for start anew each time.
    opening: u32,
    /// The folders opened in the tree.
    open: BTreeSet<SharedString>,
    /// The name field's and the find field's subscriptions, the find's with the opening it is of.
    heard_name: Option<Subscription>,
    heard_find: Option<(u32, Subscription)>,
}

type OnRepository = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnSave = Rc<dyn Fn(&SaveTo, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// Save to repo: the place it goes, named in place; the repository's folders as a tree for somewhere else; the
/// project's rule; Save.
#[derive(IntoElement)]
pub struct SaveToRepo {
    id: ElementId,
    props: SaveToRepoProps,
    on_repository: Option<OnRepository>,
    on_save: Option<OnSave>,
    on_stop: Option<Then>,
    on_settings: Option<Then>,
    text: SaveToRepoText,
}

impl SaveToRepo {
    pub fn new(id: impl Into<ElementId>, props: SaveToRepoProps) -> SaveToRepo {
        SaveToRepo {
            id: id.into(),
            props,
            on_repository: None,
            on_save: None,
            on_stop: None,
            on_settings: None,
            text: words().kit.thread.save_to_repo,
        }
    }

    /// The tree is to show another repository's folders.
    pub fn on_repository(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> SaveToRepo {
        self.on_repository = Some(Rc::new(on));
        self
    }

    pub fn on_save(mut self, on: impl Fn(&SaveTo, &mut Window, &mut App) + 'static) -> SaveToRepo {
        self.on_save = Some(Rc::new(on));
        self
    }

    pub fn on_stop(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SaveToRepo {
        self.on_stop = Some(Rc::new(on));
        self
    }

    pub fn on_settings(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SaveToRepo {
        self.on_settings = Some(Rc::new(on));
        self
    }

    /// Its own words, where the window says them differently.
    pub fn text(mut self, text: SaveToRepoText) -> SaveToRepo {
        self.text = text;
        self
    }
}

fn named(id: &ElementId, what: impl Into<String>) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), what.into().into())
}

fn glyph(icon: IconName, size: f32) -> El {
    El::new().tag("svg").styling(Icon::new(icon).size(size))
}

fn slash() -> El {
    el(&STYLES, "slash").tag("span").text("/")
}

/// A field's ink, its caret and its selection, with `placeholder` for what stands in while it is empty.
fn inked(field: &Entity<InputState>, placeholder: Hsla, cx: &mut App) {
    let theme = cx.theme().tokens;
    field.update(cx, |input, _| {
        input.set_editor_style(InputEditorStyle {
            foreground: colour(theme.t_1),
            muted_foreground: placeholder,
            caret: colour(theme.t_1),
            selection: colour(theme.selection),
            ..InputEditorStyle::default()
        })
    });
}

/// The artifact's own folder's name, typed in place, with what saving does to it.
fn name_field(
    id: &ElementId,
    field: &Entity<InputState>,
    tag: Tag,
    t: &SaveToRepoText,
    window: &Window,
    cx: &App,
) -> El {
    let value = field.read(cx).value();
    let wrong = !is_folder_name(&value);
    let field_id = named(id, "name");
    let name_focus = field.read(cx).focus_handle(cx);
    el(&STYLES, "name")
        .tag("span")
        .child(
            el(&STYLES, "nameInput")
                .when(wrong, |input| input.class(&STYLES, "nameWrong"))
                .tag("input")
                .attr("aria-invalid", if wrong { "true" } else { "false" })
                .style("width", format!("{}px", name_width(&value)))
                .state(
                    State::Focus,
                    field.read(cx).focus_handle(cx).is_focused(window),
                )
                .id(field_id.clone())
                .on(div()
                    .id(field_id)
                    .role(Role::TextInput)
                    .aria_label(t.name)
                    .when(!value.is_empty(), |host| host.aria_value(value.clone()))
                    // a press on its padding is a press on the field, as on an `<input>`
                    .on_mouse_down(MouseButton::Left, {
                        let field = field.clone();
                        move |_, window, cx| field.update(cx, |input, cx| input.focus(window, cx))
                    }))
                .finish(move |host| {
                    host.aria(Aria {
                        invalid: wrong,
                        ..Aria::default()
                    })
                    .focused_by(&name_focus)
                    .observe()
                    .into_any_element()
                })
                .element(Input::new(field)),
        )
        .child(slash())
        .child(
            el(&STYLES, "tag")
                .tag("span")
                .attr("data-tag", tag.attr())
                .text(tag.words(t)),
        )
}

impl RenderOnce for SaveToRepo {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let SaveToRepo {
            id,
            props,
            on_repository,
            on_save,
            on_stop,
            on_settings,
            text: t,
        } = self;
        let props = Rc::new(props);
        let kept = window.use_keyed_state(named(&id, "kept"), cx, |_, _| Kept::default());
        if !kept.read(cx).started {
            let draft = Draft::new(&props);
            kept.update(cx, |kept, _| {
                kept.started = true;
                kept.draft = draft;
            });
        }

        // The name's field is the same one in place and in the tree: what is typed is the name.
        let name = window.use_keyed_state(named(&id, "name-field"), cx, {
            let start = kept.read(cx).draft.chosen.name.clone();
            move |window, cx| InputState::new(window, cx).default_value(start)
        });
        inked(&name, colour(cx.theme().tokens.t_3), cx);
        if kept.read(cx).heard_name.is_none() {
            let heard = window.subscribe(&name, cx, |_, event, window, _| {
                if matches!(event, InputEvent::Change) {
                    window.refresh();
                }
            });
            kept.update(cx, |kept, _| kept.heard_name = Some(heard));
        }
        let typed = name.read(cx).value();
        if kept.read(cx).draft.chosen.name != typed {
            kept.update(cx, |kept, _| kept.draft.chosen.name = typed);
        }

        let draft = kept.read(cx).draft.clone();
        let chosen = &draft.chosen;
        let tag = draft.tag(&props);
        let click = |on: Then| -> ClickHandler {
            Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| on(window, cx))
        };

        // The head: what it is, where it is saved now, and Stop saving.
        let mut head_words =
            el(&STYLES, "headWords")
                .tag("span")
                .child(el(&STYLES, "title").tag("span").text(match &props.saved {
                    None => t.save_to(&props.title, &chosen.repository),
                    Some(_) => t.in_git(&props.title),
                }));
        if let Some(saved) = &props.saved
            && let (Some(version), Some(commit)) = (saved.version, &saved.commit)
        {
            let short: String = commit.chars().take(7).collect();
            let at = t.at(f64::from(version), &saved.repository, &short);
            let mut now = el(&STYLES, "now")
                .tag("span")
                .child(glyph(IconName::Commit, 12.));
            now = match &saved.pull_request {
                None => now.text(at),
                Some(pull) => {
                    let label = t.pull_request(f64::from(pull.number));
                    let url = pull.url.clone();
                    now.text(format!("{at} ·")).child(
                        el(&STYLES, "link")
                            .tag("a")
                            .on(div()
                                .id(named(&id, "pull-request"))
                                .role(Role::Link)
                                .tab_index(0)
                                .aria_label(label.clone())
                                .on_click(move |_, _, cx| althar_kit::links::open(&url, cx)))
                            .observed()
                            .text(label),
                    )
                }
            };
            head_words = head_words.child(now);
        }
        let mut head = el(&STYLES, "head").child(head_words);
        if props.saved.is_some() {
            let mut stop = LinkButton::new(named(&id, "stop"), t.stop).class(&STYLES, "stop");
            if let Some(on) = on_stop {
                stop = stop.on_click(move |_, window, cx| on(window, cx));
            }
            head = head.element(stop);
        }

        // The place, with the artifact's folder named in place; or the repository's folders.
        let body = if draft.elsewhere {
            let opening = kept.read(cx).opening;
            let find =
                window.use_keyed_state(named(&id, format!("find-{opening}")), cx, |window, cx| {
                    InputState::new(window, cx).placeholder(t.find)
                });
            inked(&find, rgb(PLACEHOLDER).into(), cx);
            if kept
                .read(cx)
                .heard_find
                .as_ref()
                .is_none_or(|(of, _)| *of != opening)
            {
                let heard = window.subscribe(&find, cx, |_, event, window, _| {
                    if matches!(event, InputEvent::Change) {
                        window.refresh();
                    }
                });
                kept.update(cx, |kept, _| kept.heard_find = Some((opening, heard)));
            }
            let looked = find.read(cx).value();
            let q = looked.trim().to_lowercase();
            let all: &[SharedString] = props.folders.as_deref().unwrap_or_default();

            let mut bar = el(&STYLES, "treeBar");
            if props.repositories.len() > 1 {
                let (kept_now, props_now, on) = (kept.clone(), props.clone(), on_repository);
                bar = bar.element(
                    Select::new(
                        named(&id, "repository"),
                        props
                            .repositories
                            .iter()
                            .map(|one| SelectOption {
                                value: one.id.clone(),
                                label: one.name.clone(),
                                disabled: false,
                            })
                            .collect(),
                        Some(chosen.repository_id.clone()),
                    )
                    .label(t.repository)
                    .width(140.)
                    .on_change(move |repository_id, window, cx| {
                        kept_now.update(cx, |kept, _| {
                            kept.draft.repository(&props_now, &repository_id);
                        });
                        if let Some(on) = &on {
                            on(&repository_id, window, cx);
                        }
                        window.refresh();
                    }),
                );
            }
            let find_focus = find.read(cx).focus_handle(cx);
            let find_now = find.clone();
            bar = bar.child(
                el(&STYLES, "find")
                    .tag("label")
                    .state(State::FocusWithin, find_focus.contains_focused(window, cx))
                    // a press on a label is a press on its field
                    .on_div(div().on_mouse_down(MouseButton::Left, {
                        let find = find.clone();
                        move |_, window, cx| find.update(cx, |input, cx| input.focus(window, cx))
                    }))
                    .child(glyph(IconName::Search, 13.))
                    .child(
                        El::new()
                            .tag("input")
                            .on(div()
                                .id(named(&id, "find"))
                                .role(Role::TextInput)
                                .aria_label(t.find)
                                .aria_placeholder(t.find)
                                .when(!looked.is_empty(), |host| host.aria_value(looked.clone()))
                                // Escape empties what is looked for, and goes no further while there was something.
                                .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                                    if event.keystroke.key == "escape"
                                        && !find_now.read(cx).value().is_empty()
                                    {
                                        find_now.update(cx, |input, cx| {
                                            input.set_value("", window, cx)
                                        });
                                        cx.stop_propagation();
                                        window.refresh();
                                    }
                                }))
                            .finish({
                                let focus = find.read(cx).focus_handle(cx);
                                move |host| {
                                    host.aria(Aria::default())
                                        .focused_by(&focus)
                                        .observe()
                                        .into_any_element()
                                }
                            })
                            .element(Input::new(&find)),
                    ),
            );

            let pick = {
                let kept = kept.clone();
                move |folder: SharedString| -> ClickHandler {
                    let kept = kept.clone();
                    Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        kept.update(cx, |kept, _| kept.draft.chosen.folder = folder.clone());
                        window.refresh();
                    })
                }
            };
            let folder_button = |key: String,
                                 label: SharedString,
                                 icon: IconName,
                                 here: bool,
                                 on: ClickHandler,
                                 window: &mut Window,
                                 cx: &mut App| {
                let button_id = named(&id, key);
                let (root, pointer) = Pressable {
                    on_click: Some(on),
                    ..Pressable::new(
                        button_id.clone(),
                        label.clone(),
                        forced::take(Kind::new("button").role("treeitem")),
                    )
                }
                .build(window, cx);
                el(&STYLES, "folder")
                    .tag("button")
                    .attr("type", "button")
                    .attr("role", "treeitem")
                    .attr("aria-selected", if here { "true" } else { "false" })
                    .id(button_id)
                    .pointer(pointer)
                    .on(root.role(Role::TreeItem).aria_selected(here))
                    .observed()
                    .child(glyph(icon, 13.))
                    .child(el(&STYLES, "folderName").tag("span").text(label))
            };
            let row = |here: bool, depth: usize| {
                el(&STYLES, "row")
                    .when(here, |row| row.class(&STYLES, "here"))
                    .style("padding-left", format!("{}px", 10 + depth * 14))
            };

            let tree_id = named(&id, "tree");
            let busy = props.folders.is_none();
            let mut tree = el(&STYLES, "tree")
                .id(tree_id.clone())
                .attr("role", "tree")
                .attr("aria-busy", if busy { "true" } else { "false" })
                .on(div()
                    .id(tree_id)
                    .role(Role::Tree)
                    .aria_label(t.folders(&chosen.repository)))
                .finish(move |host| {
                    host.aria(Aria {
                        busy,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
                })
                .child(
                    row(chosen.folder.is_empty(), 0)
                        .child(el(&STYLES, "twistSpace").tag("span"))
                        .child(folder_button(
                            "root".into(),
                            chosen.repository.clone(),
                            IconName::Branch,
                            chosen.folder.is_empty(),
                            pick(SharedString::default()),
                            window,
                            cx,
                        )),
                );
            if busy {
                tree = tree.child(el(&STYLES, "quiet").tag("p").text(t.loading));
            } else {
                let open = kept.read(cx).open.clone();
                for one in rows(all, &chosen.folder, &open, &q) {
                    tree = tree.child(match one {
                        Row::New { depth } => {
                            let new_id = named(&id, "new");
                            row(false, depth)
                                .attr("data-new", "")
                                .attr("role", "treeitem")
                                .attr("aria-selected", "true")
                                .on(div()
                                    .id(new_id)
                                    .role(Role::TreeItem)
                                    // its name is what it holds, as a browser names it: the folder's name, the
                                    // slash and what saving does to it
                                    .aria_label(format!("{} / {}", chosen.name, tag.words(&t)))
                                    .aria_selected(true))
                                .observed()
                                .child(glyph(IconName::Folder, 13.))
                                .child(name_field(&id, &name, tag, &t, window, cx))
                        }
                        Row::Folder {
                            path,
                            label,
                            depth,
                            deeper,
                            open,
                            here,
                        } => {
                            let twist = if deeper {
                                let twist_id = named(&id, format!("twist-{path}"));
                                let (kept, path) = (kept.clone(), path.clone());
                                let (root, pointer) = Pressable {
                                    on_click: Some(Rc::new(
                                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                                            kept.update(cx, |kept, _| {
                                                if !kept.open.remove(&path) {
                                                    kept.open.insert(path.clone());
                                                }
                                            });
                                            window.refresh();
                                        },
                                    )),
                                    ..Pressable::new(
                                        twist_id.clone(),
                                        match open {
                                            true => t.close_folder(&label),
                                            false => t.open_folder(&label),
                                        }
                                        .into(),
                                        forced::take(Kind::new("button")),
                                    )
                                }
                                .build(window, cx);
                                el(&STYLES, "twist")
                                    .tag("button")
                                    .attr("type", "button")
                                    .id(twist_id)
                                    .pointer(pointer)
                                    .on(root)
                                    .observed()
                                    .child(glyph(
                                        match open {
                                            true => IconName::ChevronD,
                                            false => IconName::Chevron,
                                        },
                                        10.,
                                    ))
                            } else {
                                el(&STYLES, "twistSpace").tag("span")
                            };
                            row(here, depth).child(twist).child(folder_button(
                                format!("folder-{path}"),
                                label,
                                IconName::Folder,
                                here,
                                pick(path),
                                window,
                                cx,
                            ))
                        }
                    });
                }
                if none_found(all, &q) {
                    tree = tree.child(el(&STYLES, "quiet").tag("p").text(t.none));
                }
            }
            el(&STYLES, "body").child(bar).child(tree)
        } else {
            let trail = above(&chosen.folder)
                .into_iter()
                .fold(
                    el(&STYLES, "trail")
                        .tag("span")
                        .text(chosen.repository.clone()),
                    |trail, one| {
                        let last = unslashed(&one).rsplit('/').next().unwrap_or_default();
                        trail.child(El::new().tag("span").child(slash()).text(last.to_owned()))
                    },
                )
                .child(slash());
            let mut spot_words = el(&STYLES, "spotWords").tag("span").child(
                el(&STYLES, "path")
                    .tag("span")
                    .child(trail)
                    .child(name_field(&id, &name, tag, &t, window, cx)),
            );
            if let Some(why) = draft.why(&props, &t) {
                spot_words = spot_words.child(el(&STYLES, "why").tag("span").text(why));
            }
            el(&STYLES, "body").child(
                el(&STYLES, "spot")
                    .child(
                        el(&STYLES, "spotGlyph")
                            .tag("span")
                            .child(glyph(IconName::Folder, 15.)),
                    )
                    .child(spot_words),
            )
        };

        // The project's rule, and making the folder picked its place.
        let mut rules = el(&STYLES, "rules");
        if draft.failed(&props)
            && let Some(problem) = props.saved.as_ref().and_then(|saved| saved.problem.clone())
        {
            rules = rules.child(el(&STYLES, "problem").tag("p").text(problem));
        }
        if draft.asks(&props) {
            let kept = kept.clone();
            rules = rules.child(
                el(&STYLES, "fromNow")
                    .tag("span")
                    .element(
                        Switch::new(named(&id, "from-now"), draft.make_home)
                            .label(t.from_now)
                            .on_change(move |on, window, cx| {
                                kept.update(cx, |kept, _| kept.draft.make_home = on);
                                window.refresh();
                            }),
                    )
                    .child(El::new().tag("span").text(t.from_now)),
            );
        }
        let mut settings = LinkButton::new(named(&id, "settings"), t.settings);
        if let Some(on) = on_settings {
            settings = settings.on_click(move |_, window, cx| on(window, cx));
        }
        rules = rules.child(
            el(&STYLES, "rule")
                .tag("span")
                .text(props.rule.clone())
                .child(el(&STYLES, "sep").tag("span").text("·"))
                .element(settings),
        );

        // Somewhere else, or back; and what saving does now.
        let turn = click(Rc::new({
            let (kept, props, name) = (kept.clone(), props.clone(), name.clone());
            move |window, cx| {
                // The tree's open folders and what is looked for start anew each time it opens.
                let typed = name.read(cx).value();
                kept.update(cx, |kept, _| {
                    kept.draft.chosen.name = typed;
                    kept.draft.turn(&props);
                    if kept.draft.elsewhere {
                        kept.opening += 1;
                        kept.open = above(&kept.draft.chosen.folder)
                            .into_iter()
                            .map(SharedString::from)
                            .collect();
                    }
                });
                window.refresh();
            }
        }));
        let mut foot = el(&STYLES, "foot")
            .element(
                Button::new(
                    named(&id, "elsewhere"),
                    match draft.elsewhere {
                        true => t.back,
                        false => t.elsewhere,
                    },
                )
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .icon(match draft.elsewhere {
                    true => IconName::ChevronL,
                    false => IconName::Folder,
                })
                .on_click(move |event, window, cx| turn(event, window, cx)),
            )
            .child(el(&STYLES, "gap").tag("span"));
        if draft.saving(&props) {
            foot = foot.element(
                Button::new(named(&id, "save"), t.saving)
                    .variant(ButtonVariant::Signal)
                    .size(ButtonSize::Small)
                    .busy(true)
                    .disabled(true),
            );
        } else if let Some(action) = draft.action(&props) {
            let label: SharedString = match action {
                Action::Save => t.save(&chosen.repository).into(),
                Action::Move => t.r#move.into(),
                Action::Again => t.again.into(),
                Action::Commit => t.commit(f64::from(props.version)).into(),
            };
            let (kept, props, name) = (kept.clone(), props.clone(), name.clone());
            foot = foot.element(
                Button::new(named(&id, "save"), label)
                    .variant(ButtonVariant::Signal)
                    .size(ButtonSize::Small)
                    .disabled(!draft.can_save())
                    .on_click(move |_, window, cx| {
                        let Some(on) = &on_save else {
                            return;
                        };
                        // as it stands when pressed: the name as typed
                        let mut draft = kept.read(cx).draft.clone();
                        draft.chosen.name = name.read(cx).value();
                        on(&draft.save_to(&props), window, cx);
                    }),
            );
        }

        el(&STYLES, "save")
            .id(id)
            .child(head)
            .child(body)
            .child(rules)
            .child(foot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> SaveToRepoText {
        words().kit.thread.save_to_repo
    }

    fn props(over: &str) -> SaveToRepoProps {
        let mut given: serde_json::Value = serde_json::from_str(
            r#"{
                "title": "Gift a class",
                "name": "gift-a-class",
                "version": 3,
                "repositories": [
                    { "id": "repo_kiln", "name": "kiln" },
                    { "id": "repo_design", "name": "kiln-design" }
                ],
                "place": { "repositoryId": "repo_kiln", "repository": "kiln", "folder": "design/", "why": null },
                "first": false,
                "rule": "A pull request of its own, a commit each version",
                "saved": null,
                "folders": ["apps/", "apps/web/", "design/", "design/calmer-checkout/", "docs/"]
            }"#,
        )
        .unwrap();
        let over: serde_json::Value = serde_json::from_str(over).unwrap();
        for (key, value) in over.as_object().unwrap() {
            given[key] = value.clone();
        }
        serde_json::from_value(given).unwrap()
    }

    fn saved(state: &str, version: &str, problem: &str) -> String {
        format!(
            r#"{{ "saved": {{
                "repositoryId": "repo_kiln", "repository": "kiln", "path": "design/gift-a-class/",
                "version": {version}, "commit": {commit},
                "pullRequest": {pull}, "state": "{state}", "problem": {problem}
            }} }}"#,
            commit = if version == "null" {
                "null"
            } else {
                r#""abc1234def""#
            },
            pull = if version == "null" {
                "null"
            } else {
                r#"{ "number": 12, "url": "https://github.com/kiln/kiln/pull/12" }"#
            },
        )
    }

    fn named_as(draft: &Draft, name: &str) -> Draft {
        let mut draft = draft.clone();
        draft.chosen.name = name.to_owned().into();
        draft
    }

    fn save_to(path: &str, make_home: bool) -> SaveTo {
        SaveTo {
            repository_id: "repo_kiln".into(),
            path: path.to_owned().into(),
            make_home,
        }
    }

    fn folder_labels(rows: &[Row]) -> Vec<&str> {
        rows.iter()
            .filter_map(|row| match row {
                Row::Folder { label, .. } => Some(label.as_ref()),
                Row::New { .. } => None,
            })
            .collect()
    }

    #[test]
    fn opens_on_the_projects_place_with_the_folder_named_in_place_and_saves_there() {
        let given = props("{}");
        let draft = Draft::new(&given);
        assert_eq!(
            t().save_to(&given.title, &draft.chosen.repository),
            "Save Gift a class to kiln"
        );
        assert_eq!(
            draft.why(&given, &t()).as_deref(),
            Some("The project’s place for artifacts")
        );
        assert_eq!(draft.tag(&given).words(&t()), "New");
        assert!(!draft.asks(&given));
        assert_eq!(draft.action(&given), Some(Action::Save));
        assert_eq!(t().save(&draft.chosen.repository), "Save to kiln");
        let gift = named_as(&draft, "gift");
        assert!(gift.can_save());
        assert_eq!(gift.save_to(&given), save_to("design/gift/", false));
        assert!(!named_as(&draft, "../up").can_save());
    }

    #[test]
    fn on_the_projects_first_save_is_althars_pick_with_why_and_makes_it_the_place() {
        let given = props(
            r#"{ "first": true, "place": {
                "repositoryId": "repo_kiln", "repository": "kiln", "folder": "design/",
                "why": "Where kiln keeps its designs"
            } }"#,
        );
        let draft = Draft::new(&given);
        assert_eq!(
            draft.why(&given, &t()).as_deref(),
            Some("Althar’s pick: where kiln keeps its designs")
        );
        assert!(draft.asks(&given) && draft.make_home);
        assert_eq!(draft.save_to(&given), save_to("design/gift-a-class/", true));
    }

    #[test]
    fn puts_it_somewhere_else_from_the_tree_the_place_only_where_asked_and_comes_back_where_it_was()
    {
        let given = props("{}");
        let all = given.folders.clone().unwrap();
        let mut draft = Draft::new(&given);
        draft.turn(&given);
        assert!(draft.elsewhere);
        assert_eq!(t().folders(&draft.chosen.repository), "Folders in kiln");
        draft.chosen.folder = "docs/".into();
        assert!(draft.asks(&given) && !draft.make_home);
        draft.make_home = true;
        // A folder found by its words, and nothing for words no folder has.
        let open = BTreeSet::new();
        let found = rows(&all, &draft.chosen.folder, &open, "calmer");
        assert!(folder_labels(&found).contains(&"calmer-checkout"));
        assert!(!folder_labels(&found).contains(&"apps"));
        assert!(none_found(&all, "zzz") && !none_found(&all, "calmer") && !none_found(&all, ""));
        // A folder opened and closed by its twist.
        let shut = rows(&all, &draft.chosen.folder, &open, "");
        assert!(shut.contains(&Row::Folder {
            path: "apps/".into(),
            label: "apps".into(),
            depth: 1,
            deeper: true,
            open: false,
            here: false,
        }));
        assert!(!folder_labels(&shut).contains(&"web"));
        let opened = rows(
            &all,
            &draft.chosen.folder,
            &BTreeSet::from(["apps/".into()]),
            "",
        );
        assert!(folder_labels(&opened).contains(&"web"));
        assert_eq!(draft.save_to(&given), save_to("docs/gift-a-class/", true));

        draft.turn(&given);
        assert!(!draft.elsewhere);
        assert_eq!(
            draft.why(&given, &t()).as_deref(),
            Some("The project’s place for artifacts")
        );
    }

    #[test]
    fn the_artifacts_own_folder_is_first_in_the_folder_picked_which_is_open() {
        let given = props("{}");
        let all = given.folders.clone().unwrap();
        // at the repository's root, it is the first row under the repository's own
        assert_eq!(
            rows(&all, "", &BTreeSet::new(), "").first(),
            Some(&Row::New { depth: 1 })
        );
        let at_docs = rows(&all, "docs/", &BTreeSet::new(), "");
        let docs = at_docs
            .iter()
            .position(|row| matches!(row, Row::Folder { here: true, .. }))
            .unwrap();
        assert_eq!(at_docs[docs + 1], Row::New { depth: 2 });
        // the folder picked, and those it is in, are open without their twist
        let deep = rows(&all, "apps/web/", &BTreeSet::new(), "");
        assert!(deep.contains(&Row::Folder {
            path: "apps/".into(),
            label: "apps".into(),
            depth: 1,
            deeper: true,
            open: true,
            here: false,
        }));
        assert!(deep.contains(&Row::New { depth: 3 }));
    }

    #[test]
    fn reads_another_repositorys_folders_in_the_tree_and_says_so_while_it_does() {
        let given = props(r#"{ "folders": null }"#);
        assert_eq!(given.folders, None);
        assert_eq!(t().loading, "Reading its folders…");
        let mut draft = Draft::new(&given);
        draft.turn(&given);
        draft.repository(&given, "repo_design");
        assert_eq!(draft.chosen.repository, "kiln-design");
        assert_eq!(draft.chosen.folder, "");
        assert!(draft.asks(&given));
    }

    #[test]
    fn saved_says_where_commits_a_newer_version_moves_it_and_stops_saving_it() {
        let given = props(&saved("saved", "2", "null"));
        let draft = Draft::new(&given);
        assert_eq!(t().in_git(&given.title), "Gift a class in git");
        assert_eq!(t().at(2., "kiln", "abc1234"), "v2 in kiln at abc1234");
        assert_eq!(t().pull_request(12.), "#12");
        assert_eq!(draft.tag(&given).words(&t()), "In git");
        assert_eq!(draft.action(&given), Some(Action::Commit));
        assert_eq!(t().commit(f64::from(given.version)), "Commit v3");
        assert_eq!(
            draft.save_to(&given),
            save_to("design/gift-a-class/", false)
        );

        let gift = named_as(&draft, "gift");
        assert_eq!(gift.tag(&given).words(&t()), "Moves here");
        assert_eq!(gift.action(&given), Some(Action::Move));
        assert_eq!(t().r#move, "Move it");
        assert_eq!(gift.save_to(&given), save_to("design/gift/", false));
        assert_eq!(t().stop, "Stop saving");

        // at its newest version, there is nothing to do
        let newest = props(&saved("saved", "3", "null"));
        assert_eq!(Draft::new(&newest).action(&newest), None);
    }

    #[test]
    fn says_what_went_wrong_with_the_last_save_and_tries_again_while_saving_waits() {
        let problem = r#""Couldn’t push to kiln: sign in to GitHub again.""#;
        let given = props(&saved("failed", "null", problem));
        let draft = Draft::new(&given);
        assert!(draft.failed(&given) && !draft.saving(&given));
        assert_eq!(draft.action(&given), Some(Action::Again));
        assert_eq!(t().again, "Try again");
        assert_eq!(
            draft.save_to(&given),
            save_to("design/gift-a-class/", false)
        );
        // moved, it is no longer the save that failed
        assert!(!named_as(&draft, "gift").failed(&given));

        let saving = props(&saved("saving", "null", "null"));
        let draft = Draft::new(&saving);
        assert!(draft.saving(&saving) && !draft.failed(&saving));
        assert!(t().saving.starts_with("Saving"));
    }

    #[test]
    fn takes_a_folder_name_every_os_can_make() {
        for good in ["gift-a-class", "v2.1", "A_b"] {
            assert!(is_folder_name(good), "{good}");
        }
        for bad in ["", "..", "a/b", "what?", &"x".repeat(81)] {
            assert!(!is_folder_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_path_splits_into_its_folder_and_its_name_and_a_folder_into_those_above_it() {
        assert_eq!(split("design/gift-a-class/"), ("design/", "gift-a-class"));
        assert_eq!(split("gift-a-class/"), ("", "gift-a-class"));
        assert_eq!(above("a/b/"), ["a/", "a/b/"]);
        assert!(above("").is_empty());
    }

    #[test]
    fn the_names_field_is_as_wide_as_chromium_makes_one_of_its_length() {
        // `gift-a-class`, twelve characters, is 132 px in the web's stories
        assert_eq!(name_width("gift-a-class"), 132.);
        // never fewer than four characters
        assert_eq!(name_width(""), name_width("gift"));
        assert_eq!(name_width("gift"), 4. * 8. + 28. + 8.);
    }

    /// The web's cases, pressed and typed as a person does, in GPUI's test window: the part drawn 16 px in, and what
    /// a frame drew read as the gallery reads it (`althar_kit::observe`).
    mod drawn {
        use std::cell::RefCell;

        use althar_kit::{Appearance, Theme, observe::Node, text::Typed as _};
        use gpui_kit::{
            AnyElement, AppContext as _, Context, KeyUpEvent, Keystroke, Modifiers,
            ParentElement as _, Pixels, Point, Render, Styled as _, TestAppContext, TestDispatcher,
            VisualTestContext, accesskit, point, px,
        };

        use super::{super::*, props, saved, t};

        type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;
        type Log = Rc<RefCell<Vec<String>>>;
        type Given = Rc<RefCell<SaveToRepoProps>>;

        struct Harness {
            draw: Draw,
        }

        impl Render for Harness {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let theme = *cx.theme();
                div()
                    .size_full()
                    .p(px(16.))
                    .root_type(&theme)
                    .flex()
                    .items_start()
                    .child((self.draw)(window, cx))
            }
        }

        fn app() -> TestAppContext {
            let app = TestAppContext::build(TestDispatcher::new(0), None);
            app.update(|cx| {
                gpui_kit::base::init(cx);
                althar_kit::fonts::load(cx);
                Theme::set(Appearance::Light, cx);
            });
            app
        }

        /// A window showing it as `given` has it, each handler writing its call in `log`.
        fn open<'a>(
            app: &'a mut TestAppContext,
            given: &Given,
            log: &Log,
        ) -> &'a mut VisualTestContext {
            let (given, log) = (given.clone(), log.clone());
            let draw = move |_: &mut Window, _: &mut App| {
                let said = |log: &Log, what: String| log.borrow_mut().push(what);
                let (repository, save, stop, settings) =
                    (log.clone(), log.clone(), log.clone(), log.clone());
                SaveToRepo::new("save", given.borrow().clone())
                    .on_repository(move |id, _, _| said(&repository, format!("repository {id}")))
                    .on_save(move |to, _, _| {
                        said(
                            &save,
                            format!("save {} {} {}", to.repository_id, to.path, to.make_home),
                        )
                    })
                    .on_stop(move |_, _| said(&stop, "stop".into()))
                    .on_settings(move |_, _| said(&settings, "settings".into()))
                    .into_any_element()
            };
            let (_, cx) = app.add_window_view(|window, cx| {
                let view = cx.new(|_| Harness {
                    draw: Box::new(draw),
                });
                gpui_kit::base::Root::new(view, window, cx)
            });
            frame(cx);
            cx
        }

        /// Draws the window's next frame, as the gallery does.
        fn frame(cx: &mut VisualTestContext) {
            cx.update(|window, cx| {
                althar_kit::observe::begin_frame(window);
                window.keep_painted_text(true);
                window.simulate_next_frame(cx);
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }

        /// Steps the test's clock, and draws the frame there.
        fn after(by: std::time::Duration, cx: &mut VisualTestContext) {
            cx.executor().advance_clock(by);
            cx.run_until_parked();
            frame(cx);
        }

        /// A press at `at`, down and up, and the frame after it.
        fn click(at: Point<Pixels>, cx: &mut VisualTestContext) {
            cx.simulate_click(at, Modifiers::none());
            frame(cx);
        }

        /// A press on the part with the role `role` named `name`.
        fn press(role: Role, name: &str, cx: &mut VisualTestContext) {
            let at = node(role, name, cx).bounds.center();
            click(at, cx);
        }

        /// Escape, pressed and let go.
        fn escape(cx: &mut VisualTestContext) {
            let keystroke = cx
                .update(|_, cx| Keystroke::parse_with_os("escape", cx.platform_info().os).unwrap());
            cx.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            cx.simulate_event(KeyUpEvent { keystroke });
            frame(cx);
        }

        /// Words typed after what the field named `name` holds: a press at its end, then a character at a time.
        fn typed(name: &str, words: &str, cx: &mut VisualTestContext) {
            let field = node(Role::TextInput, name, cx).bounds;
            click(point(field.right() - px(6.), field.center().y), cx);
            for letter in words.chars() {
                let key = match letter {
                    ' ' => "space".to_string(),
                    letter => letter.to_string(),
                };
                cx.simulate_keystrokes(&key);
                frame(cx);
            }
        }

        fn nodes(cx: &mut VisualTestContext) -> Vec<Node> {
            cx.update(|window, _| althar_kit::observe::nodes(window))
        }

        fn find(role: Role, name: &str, cx: &mut VisualTestContext) -> Option<Node> {
            nodes(cx)
                .into_iter()
                .find(|node| node.node.role() == role && node.node.label() == Some(name))
        }

        fn node(role: Role, name: &str, cx: &mut VisualTestContext) -> Node {
            find(role, name, cx).unwrap_or_else(|| panic!("no {role:?} named {name:?}"))
        }

        /// Whether the last frame painted a line that has `words`.
        fn says(words: &str, cx: &mut VisualTestContext) -> bool {
            cx.update(|window, _| {
                althar_kit::observe::painted_text(window)
                    .into_iter()
                    .any(|line| line.text.contains(words))
            })
        }

        fn given(over: &str) -> Given {
            Rc::new(RefCell::new(props(over)))
        }

        fn last(log: &Log) -> String {
            log.borrow().last().cloned().unwrap_or_default()
        }

        #[test]
        fn opens_on_the_projects_place_with_the_folder_named_in_place_and_saves_there() {
            let (log, mut app) = (Log::default(), app());
            let cx = open(&mut app, &given("{}"), &log);
            assert!(says("Save Gift a class to kiln", cx));
            assert!(says("The project’s place for artifacts", cx));
            assert!(says("New", cx));
            assert!(
                !nodes(cx)
                    .iter()
                    .any(|node| node.node.role() == Role::Switch)
            );
            press(Role::Button, "Settings", cx);
            assert_eq!(*log.borrow(), ["settings"]);
            typed("Its folder’s name", "2", cx);
            press(Role::Button, "Save to kiln", cx);
            assert_eq!(last(&log), "save repo_kiln design/gift-a-class2/ false");
            // a name no folder can take everywhere can't be saved
            typed("Its folder’s name", " ", cx);
            assert!(node(Role::Button, "Save to kiln", cx).node.is_disabled());
        }

        #[test]
        fn on_the_projects_first_save_is_althars_pick_with_why_and_makes_it_the_place() {
            let (log, mut app) = (Log::default(), app());
            let first = given(
                r#"{ "first": true, "place": {
                    "repositoryId": "repo_kiln", "repository": "kiln", "folder": "design/",
                    "why": "Where kiln keeps its designs"
                } }"#,
            );
            let cx = open(&mut app, &first, &log);
            assert!(says("Althar’s pick: where kiln keeps its designs", cx));
            assert_eq!(
                node(Role::Switch, t().from_now, cx).node.toggled(),
                Some(accesskit::Toggled::True)
            );
            press(Role::Button, "Save to kiln", cx);
            assert_eq!(last(&log), "save repo_kiln design/gift-a-class/ true");
        }

        #[test]
        fn puts_it_somewhere_else_from_the_tree_the_place_only_where_asked_and_comes_back_where_it_was()
         {
            let (log, mut app) = (Log::default(), app());
            let cx = open(&mut app, &given("{}"), &log);
            press(Role::Button, "Somewhere else", cx);
            assert!(find(Role::Tree, "Folders in kiln", cx).is_some());
            press(Role::TreeItem, "docs", cx);
            let from_now = t().from_now;
            assert_eq!(
                node(Role::Switch, from_now, cx).node.toggled(),
                Some(accesskit::Toggled::False)
            );
            press(Role::Switch, from_now, cx);
            // A folder found by its words, and nothing for words no folder has.
            typed("Find a folder", "calmer", cx);
            assert!(find(Role::TreeItem, "calmer-checkout", cx).is_some());
            assert!(find(Role::TreeItem, "apps", cx).is_none());
            // Escape empties what is looked for.
            escape(cx);
            assert!(find(Role::TreeItem, "apps", cx).is_some());
            typed("Find a folder", "zzz", cx);
            assert!(says("No folder has those words.", cx));
            escape(cx);
            // A folder opened and closed by its twist.
            press(Role::Button, "Open apps", cx);
            assert!(find(Role::TreeItem, "web", cx).is_some());
            press(Role::Button, "Close apps", cx);
            assert!(find(Role::TreeItem, "web", cx).is_none());
            press(Role::Button, "Save to kiln", cx);
            assert_eq!(last(&log), "save repo_kiln docs/gift-a-class/ true");

            press(Role::Button, "Back", cx);
            assert!(says("The project’s place for artifacts", cx));
        }

        #[test]
        fn reads_another_repositorys_folders_in_the_tree_and_says_so_while_it_does() {
            let (log, mut app) = (Log::default(), app());
            let cx = open(&mut app, &given(r#"{ "folders": null }"#), &log);
            press(Role::Button, "Somewhere else", cx);
            assert!(says("Reading its folders…", cx));
            assert!(node(Role::Tree, "Folders in kiln", cx).node.is_busy());
            // Another repository picked: the tree is to show its folders, from its root.
            press(Role::ComboBox, "Repository", cx);
            after(althar_tokens::ENTER, cx);
            press(Role::ListBoxOption, "kiln-design", cx);
            after(althar_tokens::EXIT, cx);
            assert_eq!(last(&log), "repository repo_design");
            assert!(find(Role::Tree, "Folders in kiln-design", cx).is_some());
            press(Role::Button, "Save to kiln-design", cx);
            assert_eq!(last(&log), "save repo_design gift-a-class/ false");
        }

        #[test]
        fn saved_says_where_commits_a_newer_version_moves_it_and_stops_saving_it() {
            let (log, mut app) = (Log::default(), app());
            let cx = open(&mut app, &given(&saved("saved", "2", "null")), &log);
            assert!(says("Gift a class in git", cx));
            assert!(says("v2 in kiln at abc1234", cx));
            assert!(find(Role::Link, "#12", cx).is_some());
            assert!(says("In git", cx));
            press(Role::Button, "Commit v3", cx);
            assert_eq!(last(&log), "save repo_kiln design/gift-a-class/ false");

            typed("Its folder’s name", "2", cx);
            assert!(says("Moves here", cx));
            press(Role::Button, "Move it", cx);
            assert_eq!(last(&log), "save repo_kiln design/gift-a-class2/ false");

            press(Role::Button, "Stop saving", cx);
            assert_eq!(last(&log), "stop");
        }

        #[test]
        fn says_what_went_wrong_with_the_last_save_and_tries_again_while_saving_waits() {
            let (log, mut app) = (Log::default(), app());
            let problem = r#""Couldn’t push to kiln: sign in to GitHub again.""#;
            let failed = given(&saved("failed", "null", problem));
            let cx = open(&mut app, &failed, &log);
            assert!(says("Couldn’t push to kiln: sign in to GitHub again.", cx));
            press(Role::Button, "Try again", cx);
            assert_eq!(last(&log), "save repo_kiln design/gift-a-class/ false");
            *failed.borrow_mut() = props(&saved("saving", "null", "null"));
            frame(cx);
            let waits = nodes(cx)
                .into_iter()
                .find(|node| {
                    node.node.role() == Role::Button
                        && node
                            .node
                            .label()
                            .is_some_and(|label| label.starts_with("Saving"))
                })
                .expect("Saving…");
            assert!(waits.node.is_disabled());
        }
    }
}
