//! Sections with a control of their own kind: which editor opens files, dictation's microphone and model, and how the
//! built-in browser opens links and keeps what sites store.

use std::rc::Rc;

use althar_kit::{
    css::{El, el},
    foundations::{Icon, IconName, device::device},
    primitives::{
        Button, ButtonSize, ButtonVariant, ChoiceOption, Choices, ChoicesLayout, HeadingLevel,
        LinkButton, Segmented, SegmentedOption, Select, SelectOption, SelectVariant,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Window,
};
use serde::Deserialize;

use super::{
    STYLES,
    rows::{SettingGroup, SettingList, SettingRow},
};
use crate::{
    empty_state::EmptyState,
    said::{Bit, Said},
};

type Pick = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type Do = Rc<dyn Fn(&mut Window, &mut App)>;

/// An editor files can open in: its id, its name and, where it has one, its own icon.
pub struct EditorOption {
    pub value: SharedString,
    pub label: SharedString,
    pub picture: Option<AnyElement>,
}

/// An editor by its first letter: where it has no icon, or until that is read.
pub fn editor_letter(label: &str) -> AnyElement {
    el(&STYLES, "letter")
        .tag("span")
        .text(label.chars().take(1).collect::<String>())
        .into_any_element()
}

/// Which editor a file opens in, by the editors' own icons; where none was found, said so, with a way to look again.
#[derive(IntoElement)]
pub struct OpenFilesIn {
    id: ElementId,
    editors: Vec<EditorOption>,
    value: Option<SharedString>,
    looking: bool,
    /// None found, the line under it, and the note, where the files opened are another computer's.
    away: Option<[SharedString; 3]>,
    heading_level: HeadingLevel,
    on_change: Option<Pick>,
    on_look_again: Option<Do>,
}

impl OpenFilesIn {
    pub fn new(
        id: impl Into<ElementId>,
        editors: Vec<EditorOption>,
        value: Option<SharedString>,
    ) -> OpenFilesIn {
        OpenFilesIn {
            id: id.into(),
            editors,
            value,
            looking: false,
            away: None,
            heading_level: HeadingLevel::H2,
            on_change: None,
            on_look_again: None,
        }
    }

    pub fn looking(mut self, looking: bool) -> OpenFilesIn {
        self.looking = looking;
        self
    }

    /// The words where the files opened are another computer's: with none found, the line under that, and the note.
    pub fn away(mut self, words: Option<[SharedString; 3]>) -> OpenFilesIn {
        self.away = words;
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> OpenFilesIn {
        self.heading_level = level;
        self
    }

    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> OpenFilesIn {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// Looks for editors again, where none was found.
    pub fn on_look_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> OpenFilesIn {
        self.on_look_again = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for OpenFilesIn {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = words().kit.setup.open_files_in(device().files);
        let id = self.id;
        let [none, none_line, note] =
            (self.away).unwrap_or_else(|| [t.none.into(), t.none_line.into(), t.note.into()]);
        let group = SettingGroup::new(id.clone(), t.title.clone())
            .note(note)
            .heading_level(self.heading_level);
        if self.editors.is_empty() {
            let mut none = EmptyState::new((id.clone(), "none"), none, none_line)
                .icon(IconName::File)
                .heading_level(self.heading_level.below());
            if let Some(look) = self.on_look_again {
                none = none.actions([Button::new((id, "look"), t.look_again)
                    .size(ButtonSize::Small)
                    .icon(IconName::Reload)
                    .busy(self.looking)
                    .on_click(move |_, window, cx| look(window, cx))
                    .into_any_element()]);
            }
            return group.child(none);
        }
        let options = self
            .editors
            .into_iter()
            .map(|editor| {
                let option = ChoiceOption::new(editor.value, editor.label.clone());
                match editor.picture {
                    Some(picture) => option.picture(picture),
                    None => option.picture(editor_letter(&editor.label)),
                }
            })
            .collect();
        let mut choices = Choices::new((id, "editors"), options, self.value)
            .label(t.title)
            .layout(ChoicesLayout::Tiles)
            .class(&STYLES, "editors");
        if let Some(on_change) = self.on_change {
            choices = choices.on_change(move |value, window, cx| on_change(value, window, cx));
        }
        group.child(
            SettingList::new()
                .class(&STYLES, "editorsPanel")
                .child(choices),
        )
    }
}

/// Whether the system lets Althar hear the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DictationPermission {
    Allowed,
    Denied,
    Ask,
}

/// How much of the speech model is on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelState {
    Present,
    Partial,
    Absent,
    Downloading,
}

/// The speech model: its name, how much of it is here, and its sizes as words.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationModel {
    pub name: SharedString,
    pub state: ModelState,
    /// What it takes on disk, as words: 670 MB.
    pub on_disk: SharedString,
    /// What the whole model is, as words.
    pub size: SharedString,
    /// What has come down so far, as words, while it downloads.
    #[serde(default)]
    pub got: Option<SharedString>,
}

/// A microphone: its id and its name.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Microphone {
    pub id: SharedString,
    pub label: SharedString,
}

/// What the screen says in its own words for the system it is on, in place of the kit's.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DictationSettingsText {
    /// The model isn't on this computer.
    pub absent: Option<SharedString>,
    /// Only part of it is.
    pub partial: Option<SharedString>,
    pub denied: Option<SharedString>,
    pub open_settings: Option<SharedString>,
}

/// What a story's JSON gives dictation's settings, beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationSettingsProps {
    pub microphones: Vec<Microphone>,
    /// The one chosen; `None` for the system's default.
    #[serde(default)]
    pub microphone: Option<SharedString>,
    #[serde(default)]
    pub permission: Option<DictationPermission>,
    pub model: DictationModel,
    #[serde(default)]
    pub removing: bool,
    /// The words for this system.
    #[serde(skip)]
    pub text: DictationSettingsText,
}

type Mic = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;

/// The select's value for the system's default input.
const DEFAULT_INPUT: &str = "default";

/// The microphone dictation hears, whether the system lets it, and its speech model, with a way to remove it.
#[derive(IntoElement)]
pub struct DictationSettings {
    id: ElementId,
    props: DictationSettingsProps,
    on_microphone: Option<Mic>,
    on_open_settings: Option<Do>,
    on_remove: Option<Do>,
}

impl DictationSettings {
    pub fn new(id: impl Into<ElementId>, props: DictationSettingsProps) -> DictationSettings {
        DictationSettings {
            id: id.into(),
            props,
            on_microphone: None,
            on_open_settings: None,
            on_remove: None,
        }
    }

    pub fn on_microphone(
        mut self,
        on: impl Fn(Option<SharedString>, &mut Window, &mut App) + 'static,
    ) -> DictationSettings {
        self.on_microphone = Some(Rc::new(on));
        self
    }

    pub fn on_open_settings(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> DictationSettings {
        self.on_open_settings = Some(Rc::new(on));
        self
    }

    pub fn on_remove(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> DictationSettings {
        self.on_remove = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for DictationSettings {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.dictation_settings;
        let id = self.id;
        let DictationSettingsProps {
            microphones,
            microphone,
            permission,
            model,
            removing,
            text,
        } = self.props;
        let there = microphone
            .as_ref()
            .is_some_and(|chosen| microphones.iter().any(|one| &one.id == chosen));
        let model_note = match model.state {
            ModelState::Present => t.present(&model.name, &model.on_disk),
            ModelState::Partial => match text.partial {
                Some(said) => said.to_string(),
                None => t.partial(&model.name, &model.on_disk, &model.size),
            },
            ModelState::Downloading => t.downloading(
                &model.name,
                model.got.as_ref().unwrap_or(&model.on_disk),
                &model.size,
            ),
            ModelState::Absent => match text.absent {
                Some(said) => said.to_string(),
                None => t.absent(&model.name, &model.size),
            },
        };
        let kept = matches!(model.state, ModelState::Present | ModelState::Partial);

        let (mic_id, on_microphone) = (id.clone(), self.on_microphone);
        let mut list = SettingList::new().rows(
            SettingRow::new((id.clone(), "microphone"), t.microphone, move |_, _, _| {
                let mut options = vec![SelectOption {
                    value: DEFAULT_INPUT.into(),
                    label: t.system_default.into(),
                    disabled: false,
                }];
                options.extend(microphones.into_iter().map(|one| SelectOption {
                    value: one.id,
                    label: one.label,
                    disabled: false,
                }));
                let value = match there {
                    true => microphone.unwrap_or(DEFAULT_INPUT.into()),
                    false => DEFAULT_INPUT.into(),
                };
                let mut select = Select::new((mic_id, "select"), options, Some(value))
                    .variant(SelectVariant::Filled)
                    .width(200.)
                    .label(t.microphone);
                if let Some(on) = on_microphone {
                    select = select.on_change(move |id, window, cx| {
                        on((id.as_ref() != DEFAULT_INPUT).then_some(id), window, cx)
                    });
                }
                select.into_any_element()
            })
            .note(t.microphone_note)
            .glyph(Icon::new(IconName::Mic).size(15.)),
        );
        if let Some(permission) = permission {
            let denied = text.denied.unwrap_or(t.denied.into());
            let open_label = text.open_settings.unwrap_or(t.open_settings.into());
            let (said, state, name): (SharedString, _, _) = match permission {
                DictationPermission::Allowed => (t.allowed.into(), t.states.allowed, "allowed"),
                DictationPermission::Denied => (denied, t.states.denied, "denied"),
                DictationPermission::Ask => (t.ask.into(), t.states.ask, "ask"),
            };
            let note = match (permission, self.on_open_settings) {
                (DictationPermission::Denied, Some(open)) => Said::Line(vec![
                    Bit::Words(format!("{said} ").into()),
                    Bit::Inline(
                        LinkButton::new((id.clone(), "settings"), open_label)
                            .on_click(move |_, window, cx| open(window, cx))
                            .into_any_element(),
                    ),
                ]),
                _ => Said::from(said),
            };
            list = list.rows(
                SettingRow::new((id.clone(), "permission"), t.permission, move |_, _, _| {
                    el(&STYLES, "state")
                        .tag("span")
                        .attr("data-state", name)
                        .text(state)
                        .into_any_element()
                })
                .note(note),
            );
        }
        let (remove_id, on_remove) = (id.clone(), self.on_remove);
        list.rows(
            SettingRow::new((id, "model"), t.model, move |_, _, _| match kept {
                true => {
                    let mut remove = Button::new((remove_id, "remove"), t.remove)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Danger)
                        .busy(removing);
                    if let Some(on) = on_remove {
                        remove = remove.on_click(move |_, window, cx| on(window, cx));
                    }
                    remove.into_any_element()
                }
                false => El::new().into_any_element(),
            })
            .note(match kept {
                true => t.with_remove_note(&model_note, t.remove_note),
                false => model_note,
            }),
        )
    }
}

/// Where a link in the built-in browser opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LinksOpen {
    Local,
    Beside,
    Outside,
}

/// How long the built-in browser keeps what sites store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CookieKeep {
    Page,
    Quit,
    Task,
    Site,
}

impl LinksOpen {
    pub fn name(self) -> &'static str {
        match self {
            LinksOpen::Local => "local",
            LinksOpen::Beside => "beside",
            LinksOpen::Outside => "outside",
        }
    }

    fn of(name: &str) -> LinksOpen {
        match name {
            "beside" => LinksOpen::Beside,
            "outside" => LinksOpen::Outside,
            _ => LinksOpen::Local,
        }
    }
}

impl CookieKeep {
    pub fn name(self) -> &'static str {
        match self {
            CookieKeep::Page => "page",
            CookieKeep::Quit => "quit",
            CookieKeep::Task => "task",
            CookieKeep::Site => "site",
        }
    }

    fn of(name: &str) -> CookieKeep {
        match name {
            "quit" => CookieKeep::Quit,
            "task" => CookieKeep::Task,
            "site" => CookieKeep::Site,
            _ => CookieKeep::Page,
        }
    }
}

type Links = Rc<dyn Fn(LinksOpen, &mut Window, &mut App)>;
type Keep = Rc<dyn Fn(CookieKeep, &mut Window, &mut App)>;

/// How the built-in browser opens links, how long it keeps what sites store, and a way to clear it.
#[derive(IntoElement)]
pub struct BrowserPreferences {
    id: ElementId,
    links: LinksOpen,
    keep: CookieKeep,
    clearing: bool,
    cleared: bool,
    on_links: Option<Links>,
    on_keep: Option<Keep>,
    on_clear: Option<Do>,
}

impl BrowserPreferences {
    pub fn new(id: impl Into<ElementId>, links: LinksOpen, keep: CookieKeep) -> BrowserPreferences {
        BrowserPreferences {
            id: id.into(),
            links,
            keep,
            clearing: false,
            cleared: false,
            on_links: None,
            on_keep: None,
            on_clear: None,
        }
    }

    pub fn clearing(mut self, clearing: bool) -> BrowserPreferences {
        self.clearing = clearing;
        self
    }

    pub fn cleared(mut self, cleared: bool) -> BrowserPreferences {
        self.cleared = cleared;
        self
    }

    pub fn on_links(
        mut self,
        on: impl Fn(LinksOpen, &mut Window, &mut App) + 'static,
    ) -> BrowserPreferences {
        self.on_links = Some(Rc::new(on));
        self
    }

    pub fn on_keep(
        mut self,
        on: impl Fn(CookieKeep, &mut Window, &mut App) + 'static,
    ) -> BrowserPreferences {
        self.on_keep = Some(Rc::new(on));
        self
    }

    pub fn on_clear(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> BrowserPreferences {
        self.on_clear = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for BrowserPreferences {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.browser_preferences;
        let id = self.id;
        let (links, keep, clearing) = (self.links, self.keep, self.clearing);
        let (on_links, on_keep, on_clear) = (self.on_links, self.on_keep, self.on_clear);
        let (links_id, keep_id, clear_id) = (id.clone(), id.clone(), id.clone());
        SettingList::new()
            .rows(
                SettingRow::new((id.clone(), "links"), t.links, move |_, _, _| {
                    let mut segmented = Segmented::new(
                        (links_id, "segmented"),
                        vec![
                            SegmentedOption::new("local", t.local),
                            SegmentedOption::new("beside", t.beside),
                            SegmentedOption::new("outside", t.outside),
                        ],
                        Some(links.name().into()),
                    )
                    .label(t.links);
                    if let Some(on) = on_links {
                        segmented = segmented.on_change(move |value, window, cx| {
                            on(LinksOpen::of(&value), window, cx)
                        });
                    }
                    segmented.into_any_element()
                })
                .note(match links {
                    LinksOpen::Beside => t.links_note_beside,
                    LinksOpen::Outside => t.links_note_outside,
                    LinksOpen::Local => t.links_note,
                })
                .glyph(Icon::new(IconName::Globe).size(15.)),
            )
            .rows(
                SettingRow::new((id.clone(), "keep"), t.keep, move |_, _, _| {
                    let option = |keep: CookieKeep, label: &'static str| SelectOption {
                        value: keep.name().into(),
                        label: label.into(),
                        disabled: false,
                    };
                    let mut select = Select::new(
                        (keep_id, "select"),
                        vec![
                            option(CookieKeep::Page, t.keeps.page),
                            option(CookieKeep::Quit, t.keeps.quit),
                            option(CookieKeep::Task, t.keeps.task),
                            option(CookieKeep::Site, t.keeps.site),
                        ],
                        Some(keep.name().into()),
                    )
                    .label(t.keep)
                    .width(230.);
                    if let Some(on) = on_keep {
                        select = select.on_change(move |value, window, cx| {
                            on(CookieKeep::of(&value), window, cx)
                        });
                    }
                    select.into_any_element()
                })
                .note(t.keep_note)
                .glyph(Icon::new(IconName::Cookie).size(15.)),
            )
            .rows(
                SettingRow::new((id, "stored"), t.stored, move |_, _, _| {
                    let mut clear = Button::new((clear_id, "clear"), t.clear)
                        .size(ButtonSize::Small)
                        .busy(clearing);
                    if let Some(on) = on_clear {
                        clear = clear.on_click(move |_, window, cx| on(window, cx));
                    }
                    clear.into_any_element()
                })
                .note(if self.cleared {
                    t.cleared
                } else {
                    t.stored_note
                })
                .glyph(Icon::new(IconName::Remove).size(15.)),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::IntoElement as _;

    use super::OpenFilesIn;
    use crate::harness::{app, open, painted};

    /// `EditorSection.tsx`' `editorText`: on another computer's workspace, whose files open here over SSH.
    #[test]
    fn says_whose_files_open_where_they_are_another_computers() {
        let shown = |away: bool| {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let words = ["No editor opens runner-1’s", "Install one", "Over SSH"];
                OpenFilesIn::new("editor", Vec::new(), None)
                    .away(away.then(|| words.map(Into::into)))
                    .into_any_element()
            });
            painted(cx)
        };
        let said = shown(true);
        assert!(said.contains("No editor opens runner-1’s"), "{said}");
        assert!(
            said.contains("Install one") && said.contains("Over SSH"),
            "{said}"
        );
        let here = shown(false);
        assert!(
            here.contains("No editor found") && !here.contains("SSH"),
            "{here}"
        );
    }
}
