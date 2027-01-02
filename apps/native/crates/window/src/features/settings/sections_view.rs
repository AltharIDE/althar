//! The settings' own sections, each drawn with the kit's rows (the renderer's `SettingsPage.tsx`, `TasksSection.tsx`,
//! `AppearanceSection.tsx`, `EditorSection.tsx`, `BrowserSection.tsx` and `AboutSection.tsx`).

use std::rc::Rc;

use althar_contract::{
    AgentsAtOnceMachine, AppSettingsRunOutside, AppSettingsSendMidTurn, PlansAndReviewsRoundsOut,
};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::picture::of_address;
use althar_kit::foundations::{Icon, IconName, picture::Picture};
use althar_kit::primitives::{AppPicture, Problem, Segmented, SegmentedOption};
use althar_kit::seal::SealFacts;
use althar_kit_chrome::update_ready::UpdateReady;
use althar_kit_setup::new_project_defaults::{NewProjectDefaults, account_strategies};
use althar_kit_setup::task_folder_place::{
    Earlier, PlaceFrom, PlaceProblem, TaskFolderPlace, TaskFolderPlaceProps,
};
use althar_kit_setup::task_folders::TaskFolders;
use althar_kit_setup::task_previews::{DifferingProject, DiffersLine, DiffersLineProps};
use althar_kit_setup::{
    AboutHeader, AgentsAtOnce, AgentsAtOnceProps, AtOnceMachine, BrowserPreferences, CoAuthor,
    CoAuthorCommit, CoAuthorFace, CookieKeep, EditorOption, FewerForNow, HelpImprove, KeepAwake,
    LinksOpen, NotificationPermission, NotificationSettings, NotificationSound, NotificationWords,
    NotifyChoices, NotifyPermission, OpenFilesIn, PlansAndReviews, PlansAndReviewsValue,
    ReviewSeal, ReviewSealSample, RoundsOut, SettingGroup, SettingList, SettingRow, SettingSwitch,
    Storage, StorageFigure, StoragePlaceRow, editor_letter,
};
use althar_words::args::Machine;
use althar_words::words;
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement, SharedString, Window};
use serde_json::Value;

use super::cards::SYSTEM_SOUND;
use super::choices::{Choices, alike};
use super::differing::DifferingProjects;
use super::storage::StorageModel;
use super::task_folder_place::TaskFolderPlaceModel;
use crate::features::report::words::About;
use crate::host::{Hosted, NotificationsShown, PlaceTrouble, PlacedBy, Platform, StoragePlace};
use crate::shared::code::open_in::EditorList;
use crate::shared::window::accent::{SystemAccentState, system_accent_state};
use crate::shared::window::preferences::PreferencesModel;
use crate::shared::window::update::UpdateModel;
use crate::shared::words::{device, short_folder};
use crate::views::{Bar, Goes, Going};

static STYLES: Module = Module::new("renderer/features/settings/setting/Settings.module.css");

const WEBSITE: &str = "https://althar.ai";
const CHANGELOG: &str = "https://althar.ai/changelog";
const COMMUNITY: &str = "https://discord.gg/QA2g8MwKda";

/// The most agents the person can have work at once (the contract's `MOST_AT_ONCE`).
pub(super) const MOST_AT_ONCE: u32 = 16;

/// Althar's face on a code host: the AltharAi account's picture, dark by day and by night.
fn althar_face() -> El {
    El::new()
        .tag("img")
        .style("display", "block")
        .style("width", "100%")
        .style("height", "100%")
        .element(
            Picture::new(include_str!(
                "../../../../../../desktop/resources/faces/althar-ai.svg"
            ))
            .image(),
        )
}

/// Whether what every page beside a conversation kept is being cleared, or was, from here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clearing {
    #[default]
    No,
    Clearing,
    Cleared,
}

fn glyph(name: IconName) -> Icon {
    Icon::new(name).size(15.)
}

/// What couldn't be kept, said where it was made.
pub fn failed(id: &'static str, when: bool, says: &str) -> Option<AnyElement> {
    when.then(|| Problem::new(id, says.to_owned()).into_any_element())
}

/// A row with a choice of a few at its end.
fn choosing(
    id: &'static str,
    title: String,
    options: Vec<(&'static str, String)>,
    value: String,
    on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
) -> SettingRow {
    let label = title.clone();
    SettingRow::new(id, title, move |_, _, _| {
        Segmented::new(
            (ElementId::from(id), "choice"),
            options
                .into_iter()
                .map(|(value, label)| SegmentedOption::new(value, label))
                .collect(),
            Some(value.into()),
        )
        .label(label)
        .on_change(on)
        .into_any_element()
    })
}

/// A preference's change, from a switch.
fn sets(
    model: &PreferencesModel,
    key: &'static str,
) -> impl Fn(bool, &mut Window, &mut App) + 'static {
    let model = model.clone();
    move |on, _, _| model.set(key, on)
}

/* ---- appearance ---- */

/// The theme, whose accent, and the language; what is under them is `appearance_view`'s.
pub fn appearance(model: &PreferencesModel, host: &Hosted) -> Vec<AnyElement> {
    let t = &words().app.settings.setting;
    let own = &words().app.settings.appearance;
    let now = model.now();
    let (theme, accent, language) = (model.clone(), model.clone(), model.clone());
    // Whose accent, saying where the system's can't be used.
    let mut whose = choosing(
        "accent",
        t.accent.to_owned(),
        vec![
            ("althar", t.accent_althar.to_owned()),
            ("system", t.accent_system(device().the)),
        ],
        now.accent.clone(),
        move |value, _, _| accent.set("accent", value.to_string()),
    );
    if now.accent == "system" {
        whose = match system_accent_state(host.system_accent()) {
            SystemAccentState::Used => whose,
            SystemAccentState::None => whose.note(t.accent_none(device().the)),
            SystemAccentState::Illegible => whose.note(t.accent_illegible(device().the)),
        };
    }
    let mut list = SettingList::new()
        .rows(choosing(
            "theme",
            t.theme.to_owned(),
            vec![
                ("light", t.theme_light.to_owned()),
                ("dark", t.theme_dark.to_owned()),
                ("system", t.theme_system(device().the)),
            ],
            now.appearance.clone(),
            move |value, _, _| theme.set("appearance", value.to_string()),
        ))
        .rows(whose);
    let offered = host.languages();
    if offered.len() > 1 {
        let mut options = vec![(SharedString::from("system"), own.language_system.to_owned())];
        options.extend(
            offered
                .iter()
                .map(|tag| (tag.clone().into(), language_name(tag))),
        );
        let value = now.language.clone();
        list = list.rows(SettingRow::new("language", own.language, move |_, _, _| {
            Segmented::new(
                "language-choice",
                options
                    .into_iter()
                    .map(|(value, label)| SegmentedOption::new(value, label))
                    .collect(),
                Some(value.into()),
            )
            .label(own.language)
            .on_change(move |value, _, _| language.set("language", value.to_string()))
            .into_any_element()
        }));
    }
    let mut group = SettingGroup::new("appearance-theme", own.theme).child(list);
    group = group.children(failed("appearance-failed", model.failed(), t.failed));
    vec![group.into_any_element()]
}

/// A locale by the name its own speakers call it.
fn language_name(tag: &str) -> String {
    match tag.split('-').next().unwrap_or(tag) {
        "en" => "English".to_owned(),
        "zh" => "中文".to_owned(),
        _ => tag.to_owned(),
    }
}

/* ---- notifications ---- */

/// `sent` says a test was sent from here, and `untested` that the last couldn't be.
pub fn notifications(
    model: &PreferencesModel,
    host: &Hosted,
    sent: bool,
    untested: bool,
    on_test: impl Fn(&mut Window, &mut App) + 'static,
) -> Vec<AnyElement> {
    let t = &words().app.settings.setting;
    let now = model.now();
    let platform = host.platform();
    let choosing = model.clone();
    let mut list = SettingList::new().rows(
        NotificationSettings::new(
            "notify",
            NotifyChoices {
                calls: now.notify_calls,
                ready: now.notify_ready,
                stopped: now.notify_stopped,
                badge: now.badge,
            },
        )
        .count(device().count.is_some())
        .badge(words().app.settings.setting.badge(device().count))
        .on_change(move |key, on, _, _| {
            let key = match key {
                "calls" => "notifyCalls",
                "ready" => "notifyReady",
                "stopped" => "notifyStopped",
                _ => "badge",
            };
            choosing.set(key, on);
        }),
    );
    // A Mac offers its alert sounds by name; Windows and Linux, their own sound or none.
    let sounds = host.sounds();
    if !sounds.is_empty() || platform != Platform::Mac {
        let (picking, playing) = (model.clone(), host.clone());
        let mut sound = NotificationSound::new(
            "sound",
            sounds.into_iter().map(SharedString::from).collect(),
            now.sound.clone().map(Into::into),
        )
        .on_change(move |sound, _, _| {
            let sound = sound.map(|sound| sound.to_string());
            // The one chosen is the one Sound's card puts back, after it silences them.
            if let Some(sound) = &sound {
                picking.set("lastSound", sound.clone());
            }
            picking.set("sound", sound.map_or(Value::Null, Value::from));
        })
        .on_play(move |sound, _, _| playing.play_sound(sound));
        if platform != Platform::Mac {
            sound = sound.system(SYSTEM_SOUND);
        }
        list = list.child(sound);
    }
    if let Some(shown) = host.notifications() {
        let settings = host.clone();
        let mut permission = NotificationPermission::new(
            "permission",
            match shown {
                NotificationsShown::Allowed => NotifyPermission::Allowed,
                NotificationsShown::Refused => NotifyPermission::Denied,
                NotificationsShown::Unknown => NotifyPermission::Unknown,
            },
        )
        .sent(sent)
        .on_open_settings(move |_, _| settings.open_notification_settings())
        .on_test(on_test);
        if platform == Platform::Windows {
            let own = &words().app.settings.setting.notify_windows;
            permission = permission.words(NotificationWords {
                denied: own.denied,
                unknown: own.unknown,
                open_settings: own.open_settings,
            });
        }
        list = list.child(permission);
    }
    let mut parts = vec![list.into_any_element()];
    parts.extend(failed("notify-failed", model.failed(), t.failed));
    parts.extend(failed("notify-untested", untested, t.test_failed));
    parts
}

/* ---- the editor, and the pages beside conversations ---- */

pub fn editor_and_browser(
    model: &PreferencesModel,
    editors: &Rc<EditorList>,
    home: Option<&str>,
    picture_of: impl Fn(&str) -> Option<String>,
    clearing: Clearing,
    on_clear: impl Fn(&mut Window, &mut App) + 'static,
) -> Vec<AnyElement> {
    let t = &words().app.settings.setting;
    let now = model.now();
    let mut parts = Vec::new();
    // Until they are read, none isn't known: nothing yet, not an empty state that gives way.
    if !editors.loading() {
        let (picking, again) = (model.clone(), editors.clone());
        let found = editors.editors();
        let value = found
            .iter()
            .find(|one| Some(&one.id) == now.editor.as_ref())
            .or(found.first())
            .map(|one| one.id.clone().into());
        parts.push(
            OpenFilesIn::new(
                "editor",
                found
                    .into_iter()
                    .map(|one| EditorOption {
                        picture: picture_of(&one.id).map(|address| {
                            // `.editors img`.
                            AppPicture::new(44., move |window, cx| of_address(&address, window, cx))
                                .before(editor_letter(&one.name))
                                .into_any_element()
                        }),
                        value: one.id.into(),
                        label: one.name.into(),
                    })
                    .collect(),
                value,
            )
            .looking(editors.looking())
            .away(home.map(|home| {
                let away = words().app.settings.editor.on_home(home, device().this);
                [away.none, away.none_line, away.note].map(Into::into)
            }))
            .on_look_again(move |_, _| again.again())
            .on_change(move |editor, _, _| picking.set("editor", editor.to_string()))
            .into_any_element(),
        );
    }
    let (links, keep) = (model.clone(), model.clone());
    let browser = BrowserPreferences::new(
        "browser",
        alike(&now.browser_links).unwrap_or(LinksOpen::Local),
        alike(&now.browser_cookies).unwrap_or(CookieKeep::Task),
    )
    .on_links(move |value, _, _| links.set("browserLinks", value.name()))
    .on_keep(move |value, _, _| keep.set("browserCookies", value.name()))
    .clearing(clearing == Clearing::Clearing)
    .cleared(clearing == Clearing::Cleared)
    .on_clear(on_clear);
    parts.push(
        SettingGroup::new("browser-group", t.page_beside_conversations)
            .child(browser)
            .into_any_element(),
    );
    parts.extend(failed("editor-failed", model.failed(), t.failed));
    parts
}

/* ---- work on this computer ---- */

/// What a number of agents at once is to the machine named `place`, as the slider's line says it.
pub(super) fn at_once_note(
    place: &str,
    machine: &AgentsAtOnceMachine,
) -> impl Fn(u32) -> String + 'static {
    let said = words().app.settings.setting.at_once(place);
    let machine = Machine {
        count: f64::from(alike::<_, u32>(&machine.count).unwrap_or(1)),
        memory: machine.memory as f64,
        cores: machine.cores as f64,
    };
    move |count| said.note(f64::from(count), &machine)
}

/// What of this computer its section reads for itself, where the window is on its own workspace.
#[derive(Default)]
pub struct OnThisComputer<'a> {
    /// How many agents may start now, where that is fewer than the setting.
    pub fewer: Option<FewerForNow>,
    /// Where new tasks' folders go.
    pub place: Option<&'a Rc<TaskFolderPlaceModel>>,
    /// When finished tasks' folders go, and what of its disk they take.
    pub folders: Option<TaskFolders>,
}

/// How Althar works on this computer; in a window on another's workspace, only what is this computer's own.
pub fn this_mac(
    model: &PreferencesModel,
    choices: &Rc<Choices>,
    host: &Hosted,
    remote: bool,
    workspace: &str,
    here: OnThisComputer<'_>,
) -> Vec<AnyElement> {
    let t = &words().app.settings.setting;
    let now = model.now();
    let settings = choices.settings().filter(|_| !remote);
    // Its two rows are the list's own, so the rule between rows falls between them.
    let mut working = SettingList::new().rows(
        KeepAwake::new("awake", now.keep_awake, now.awake_on_battery)
            .refused(host.awake_refused())
            .on_change(sets(model, "keepAwake"))
            .on_battery_change(sets(model, "awakeOnBattery")),
    );
    if let Some(settings) = &settings {
        let at_once = &settings.agents_at_once;
        let counted = choices.clone();
        let count = |count| -> u32 { alike(&count).unwrap_or(1) };
        working = working.child(
            AgentsAtOnce::new(
                "at-once",
                AgentsAtOnceProps {
                    count: count(at_once.count),
                    own: Some(at_once.own.is_some()),
                    machine: AtOnceMachine {
                        count: count(at_once.machine.count),
                        memory: at_once.machine.memory as f64,
                        cores: at_once.machine.cores as f64,
                    },
                    most: MOST_AT_ONCE,
                    fewer: here.fewer,
                    compact: false,
                    disabled: false,
                },
            )
            .note(at_once_note(device().this, &at_once.machine))
            .on_change(move |count, _, _| counted.set_at_once(count)),
        );
    }
    working = working.rows(
        SettingSwitch::new(
            "load",
            t.load_title(workspace),
            now.show_load,
            sets(model, "showLoad"),
        )
        .glyph(glyph(IconName::Load)),
    );
    let mut behind = SettingList::new();
    let mut any = false;
    // The system lets Althar open at login: a Mac, and Windows.
    if host.platform() != Platform::Linux {
        any = true;
        behind = behind.rows(
            SettingSwitch::new(
                "at-login",
                t.at_login_title,
                now.open_at_login,
                sets(model, "openAtLogin"),
            )
            .note(t.at_login_note)
            .glyph(glyph(IconName::Automation)),
        );
    }
    // The command line reaches this computer's own runtime, so the switch is in its own window.
    if !remote {
        any = true;
        behind = behind.rows(
            SettingSwitch::new(
                "command-line",
                t.command_line_title,
                now.command_line,
                sets(model, "commandLine"),
            )
            .note(t.command_line_note)
            .glyph(glyph(IconName::Terminal)),
        );
    }
    if let Some(settings) = &settings {
        behind = behind.rows(pausing(choices, settings.automations_paused));
    }
    let mut parts = vec![
        SettingGroup::new("while-work", t.while_work)
            .child(working)
            .into_any_element(),
    ];
    if any {
        parts.push(
            SettingGroup::new("in-background", t.in_background)
                .child(behind)
                .into_any_element(),
        );
    }
    // Where new tasks' folders go on this computer (DEV-145), then when finished ones go, and what of its disk they take
    // (ADR-056).
    let (place, folders) = (here.place.and_then(folder_place), here.folders);
    if place.is_some() || folders.is_some() {
        let mut list = SettingList::new();
        if let Some(place) = place {
            list = list.child(place);
        }
        if let Some(folders) = folders {
            list = list.child(folders);
        }
        parts.push(
            SettingGroup::new("task-folders-group", t.task_folders)
                .child(list)
                .into_any_element(),
        );
    }
    let unkept =
        model.failed() || (!remote && (choices.at_once.failed() || choices.paused.failed()));
    parts.extend(failed("computer-failed", unkept, t.failed));
    parts
}

/// Where new tasks' folders go; none until it is read.
fn folder_place(model: &Rc<TaskFolderPlaceModel>) -> Option<TaskFolderPlace> {
    let now = model.now()?;
    let (chooses, resets, shows) = (model.clone(), model.clone(), model.clone());
    Some(
        TaskFolderPlace::new(
            "task-folder-place",
            TaskFolderPlaceProps {
                crumbs: now.crumbs,
                path: now.shown,
                default_path: now.default_folder,
                in_use: now.in_use,
                from: match now.from {
                    PlacedBy::Environment => PlaceFrom::Environment,
                    PlacedBy::Setting => PlaceFrom::Setting,
                    PlacedBy::Default => PlaceFrom::Default,
                    PlacedBy::Sandboxed => PlaceFrom::Sandboxed,
                },
                problem: now.trouble.map(|trouble| match trouble {
                    PlaceTrouble::Missing => PlaceProblem::Missing,
                    PlaceTrouble::Unwritable => PlaceProblem::Unwritable,
                }),
                free: now.free.map(|free| free as f64),
                earlier: (now.earlier.into_iter())
                    .map(|(folder, count)| Earlier {
                        folder,
                        count: count as f64,
                    })
                    .collect(),
                error: model.error(),
            },
        )
        .on_choose(move |_, _| chooses.choose())
        .on_default(move |_, _| resets.use_default())
        .on_show(move |_, _| shows.show()),
    )
}

/// Whether every automation is paused.
fn pausing(choices: &Rc<Choices>, paused: bool) -> SettingSwitch {
    let t = &words().app.settings.setting;
    let pauses = choices.clone();
    SettingSwitch::new("paused", t.pause_all_title, paused, move |on, _, _| {
        pauses.set_paused(on)
    })
    .note(t.pause_all_note)
    .glyph(glyph(IconName::Hold))
}

/* ---- tasks ---- */

/// How every task goes, and what a new project starts with. `chord` is the keys that send the other way.
/// `differing` says the projects whose own rules are another than the template's.
pub fn tasks(
    choices: &Rc<Choices>,
    differing: Option<&Rc<DifferingProjects>>,
    remote: bool,
    chord: &str,
) -> Vec<AnyElement> {
    let t = &words().app.settings.setting;
    let Some(settings) = choices.settings() else {
        return Vec::new();
    };
    let (planning, sending, starting) = (choices.clone(), choices.clone(), choices.clone());
    let plans = &settings.plans_and_reviews;
    let to = settings
        .send_mid_turn
        .unwrap_or(AppSettingsSendMidTurn::Queue);
    let mut parts = vec![
        SettingGroup::new("every-task", t.every_task)
            .child(
                PlansAndReviews::new(
                    "plans",
                    PlansAndReviewsValue {
                        countdown: plans.countdown.max(0) as u32,
                        rounds: plans.rounds.max(0) as u32,
                        rounds_out: match plans.rounds_out {
                            PlansAndReviewsRoundsOut::Ask => RoundsOut::Ask,
                            _ => RoundsOut::Settled,
                        },
                    },
                )
                .on_change(move |change, _, _| planning.set_plans(&change)),
            )
            .into_any_element(),
        SettingGroup::new("conversations", t.conversations)
            .child(
                SettingList::new().rows(
                    choosing(
                        "mid-turn",
                        t.send_mid_turn_title.to_owned(),
                        vec![
                            ("queue", t.send_mid_turn_queue.to_owned()),
                            ("steer", t.send_mid_turn_steer.to_owned()),
                        ],
                        to.as_str().to_owned(),
                        move |value, _, _| {
                            if let Some(to) = alike(&value.as_ref()) {
                                sending.set_sending(to);
                            }
                        },
                    )
                    .note(t.send_mid_turn_note(chord))
                    .glyph(glyph(IconName::Up)),
                ),
            )
            .into_any_element(),
        SettingGroup::new("new-projects", t.new_projects)
            .note(t.new_projects_note)
            .child(
                with_differing(
                    NewProjectDefaults::new(
                        "defaults",
                        alike(&settings.new_projects).unwrap_or_default(),
                    ),
                    differing,
                    &settings.new_projects,
                )
                .on_change(move |change, _, _| starting.set_defaults(&change)),
            )
            .into_any_element(),
    ];
    let unkept = choices.plans.failed() || choices.defaults.failed() || choices.sending.failed();
    parts.extend(failed("tasks-failed", unkept, t.failed));
    // A workspace's automations are its own: paused here, with how its tasks go, rather than with this computer's.
    if remote {
        parts.push(
            SettingList::new()
                .rows(pausing(choices, settings.automations_paused))
                .into_any_element(),
        );
        parts.extend(failed("paused-failed", choices.paused.failed(), t.failed));
    }
    parts
}

/// A project's value for a row, in the words the row's choices use.
fn worded(key: &str, value: &Value) -> String {
    let t = &words().app.settings.setting;
    let kit = words().kit.setup.new_project_defaults(device().this);
    let value = match value {
        Value::Bool(on) => return if *on { t.on } else { t.off }.to_owned(),
        value => value.as_str().unwrap_or_default(),
    };
    let (end, review, usage) = (
        &kit.end.options,
        &kit.after_merge_review.options,
        &kit.usage_limit.options,
    );
    match (key, value) {
        ("end", "draft") => end.draft.label.clone(),
        ("end", "ready") => end.ready.label.clone(),
        ("end", "none") => end.none.label.clone(),
        ("end", "here") => end.here.label.clone(),
        ("afterMergeReview", "major") => review.major.label.clone(),
        ("afterMergeReview", "all") => review.all.label.clone(),
        ("afterMergeReview", "none") => review.none.label.clone(),
        ("usageLimit", "move") => usage.r#move.label.clone(),
        ("usageLimit", "wait") => usage.wait.label.clone(),
        ("usageLimit", "ask") => usage.ask.label.clone(),
        ("accountStrategy", value) => (account_strategies().into_iter())
            .find(|(strategy, _, _)| alike::<_, String>(strategy).as_deref() == Some(value))
            .map_or(value, |(_, label, _)| label)
            .to_owned(),
        // A choice a newer workspace has that this window doesn't know.
        (_, value) => value.to_owned(),
    }
}

/// The template, each row saying which projects have another value, with the way to bring them in line.
fn with_differing(
    defaults: NewProjectDefaults,
    differing: Option<&Rc<DifferingProjects>>,
    value: &althar_contract::NewProjectDefaults,
) -> NewProjectDefaults {
    let Some(model) = differing else {
        return defaults;
    };
    let failed = model.failed();
    (model.differing(value).into_iter()).fold(defaults, |defaults, (key, projects)| {
        let (brings, to) = (model.clone(), value.clone());
        let line = DiffersLine::new(
            (ElementId::from("differs"), key),
            DiffersLineProps {
                projects: (projects.into_iter())
                    .map(|one| DifferingProject {
                        value: worded(key, &one.value).into(),
                        id: one.id.into(),
                        name: one.name.into(),
                    })
                    .collect(),
                busy: model.busy() == Some(key),
                error: failed.clone().map(Into::into),
            },
        )
        .on_use_everywhere(move |_, _, _| brings.in_every_project(key, &to));
        let said = line.said();
        defaults.differs(key, line).differs_said(key, said)
    })
}

/* ---- reviews and pull requests ---- */

/// `author` is the person, on the commit co-author is shown on, as the code host names them.
pub fn pull_requests(choices: &Rc<Choices>, author: Option<String>) -> Vec<AnyElement> {
    let t = &words().app.settings.setting;
    let Some(settings) = choices.settings() else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    // Letting reviews post themselves, and trusting outside code, are the person's own word: another computer's workspace
    // keeps them from its window, which shows none.
    let posts = choices.takes::<althar_contract::calls::SetPostTeamReviews>();
    let runs = choices.takes::<althar_contract::calls::SetRunOutside>();
    if posts || runs {
        let mut list = SettingList::new();
        if posts {
            let posting = choices.clone();
            list = list.rows(
                SettingSwitch::new(
                    "post-team",
                    t.post_team_title,
                    settings.post_team_reviews,
                    move |on, _, _| posting.set_post_team(on),
                )
                .note(t.post_team_note)
                .glyph(glyph(IconName::Pr)),
            );
        }
        if runs {
            let running = choices.clone();
            let to = settings.run_outside.unwrap_or(AppSettingsRunOutside::Ask);
            list = list.rows(
                choosing(
                    "run-outside",
                    t.run_outside_title.to_owned(),
                    vec![
                        ("ask", t.run_outside_ask.to_owned()),
                        ("safe", t.run_outside_safe.to_owned()),
                        ("full", t.run_outside_full.to_owned()),
                    ],
                    to.as_str().to_owned(),
                    move |value, _, _| {
                        if let Some(to) = alike(&value.as_ref()) {
                            running.set_run_outside(to);
                        }
                    },
                )
                .note(t.run_outside_note)
                .glyph(glyph(IconName::Lock)),
            );
        }
        parts.push(
            SettingGroup::new("from-team", t.from_team)
                .child(list)
                .into_any_element(),
        );
    }
    let on = settings.co_author.on;
    let (switching, pressing) = (choices.clone(), choices.clone());
    parts.push(
        SettingGroup::new("commits", t.commits)
            .child(
                SettingList::new().rows(
                    SettingSwitch::new("co-author", t.co_author_title, on, move |on, _, _| {
                        switching.set_co_author(on)
                    })
                    .glyph(CoAuthorFace::new().picture(althar_face()).size(30.)),
                ),
            )
            .child(
                el(&STYLES, "coAuthor").element(
                    CoAuthor::new(
                        "co-author-shown",
                        on,
                        settings.co_author.line.clone(),
                        author.unwrap_or_else(|| t.you.to_owned()),
                        CoAuthorCommit {
                            subject: t.commit.subject.into(),
                            body: Some(t.commit.body.into()),
                            sha: "4e1c07a".into(),
                            when: t.commit.when.into(),
                        },
                    )
                    .picture(althar_face())
                    .on_change(move |on, _, _| pressing.set_co_author(on)),
                ),
            )
            .into_any_element(),
    );
    let seal = &settings.review_seal;
    let (sealing, styling) = (choices.clone(), choices.clone());
    let sample = ReviewSealSample {
        title: t.pull_request.title.into(),
        number: "#212".into(),
        text: t.pull_request.text.into(),
        facts: sample_seal(),
    };
    parts.push(
        SettingGroup::new("reviews", t.reviews)
            .child(
                SettingList::new().rows(
                    SettingSwitch::new("seal", t.review_seal_title, seal.on, move |on, _, _| {
                        sealing.set_seal(on)
                    })
                    .note(t.review_seal_note),
                ),
            )
            .child(
                el(&STYLES, "coAuthor").element(
                    ReviewSeal::new(
                        "seal-shown",
                        seal.on,
                        alike(&seal.style).unwrap_or(althar_kit::seal::SealStyle::Ring),
                        sample,
                    )
                    .on_style(move |style, _, _| {
                        if let Some(style) = alike(&style) {
                            styling.set_seal_style(style);
                        }
                    }),
                ),
            )
            .into_any_element(),
    );
    let unkept = choices.post_team.failed()
        || choices.run_outside.failed()
        || choices.co_author.failed()
        || choices.seal.failed();
    parts.extend(failed("reviews-failed", unkept, t.failed));
    parts
}

/// The review a sample pull request's seal says.
pub fn sample_seal() -> SealFacts {
    SealFacts {
        model: SAMPLE_REVIEWER.into(),
        sha: "4e1c07a".into(),
        passes: 2,
        date: "2026-10-31".into(),
    }
}

/// The reviewer named on the sample pull request, as the web's settings name it (`setting/text.ts`).
const SAMPLE_REVIEWER: &str = "GPT-6.1 Sol";

/* ---- about ---- */

/// Althar's own update, ready to install: a quiet line beside its version.
fn update_line(model: &Rc<UpdateModel>) -> Option<UpdateReady> {
    let ready = model.ready()?;
    let mut line = UpdateReady::new("about-update", ready.version).restarting(ready.restarting);
    if let Some(error) = ready.error {
        line = line.error(error);
    }
    if ready.restarts {
        let restarts = model.clone();
        line = line.on_restart(move |_, _| restarts.restart());
    }
    Some(line)
}

pub fn about(
    model: &PreferencesModel,
    update: &Rc<UpdateModel>,
    goes: &Goes,
    host: &Hosted,
    storage: Option<&Rc<StorageModel>>,
    on_free_up: impl Fn(&mut Window, &mut App) + 'static,
) -> Vec<AnyElement> {
    let t = &words().app.settings.setting;
    let now = model.now();
    let mut head = AboutHeader::new("about")
        .website(WEBSITE)
        .notes(CHANGELOG)
        .community(COMMUNITY)
        .checking(update.checking())
        .on_report({
            let goes = goes.clone();
            move |_, cx| goes.tell(Going::Report(About::Asked), cx)
        })
        // What's new is Althar's own page, in the window.
        .on_notes({
            let goes = goes.clone();
            move |_, cx| goes.tell(Going::Bar(Bar::Althar), cx)
        });
    if let Some(line) = update_line(update) {
        head = head.update(line);
    }
    if update.checks() {
        let checks = update.clone();
        head = head.on_check(move |_, _| checks.check());
    }
    if let Some(version) = host.app_version() {
        head = head.version(version);
    }
    if let Some(licences) = host.licences() {
        head = head.on_licences(move |_, _| licences());
    }
    let mut parts = vec![head.into_any_element()];
    if let Some(storage) = storage {
        let (showing, again) = (storage.clone(), storage.clone());
        let rows = storage
            .places()
            .into_iter()
            .map(|(place, path, figure, problem)| StoragePlaceRow {
                id: place.as_str().into(),
                title: match place {
                    StoragePlace::Profile => t.storage.profile,
                    StoragePlace::Logs => t.storage.logs,
                    StoragePlace::Worktrees => t.storage.worktrees,
                }
                .into(),
                icon: Some(match place {
                    StoragePlace::Profile => IconName::Person,
                    StoragePlace::Logs => IconName::List,
                    StoragePlace::Worktrees => IconName::Folder,
                }),
                shown: Some(short_folder(&path).into()),
                path: path.into(),
                figure: match figure {
                    None => StorageFigure::Measuring,
                    Some(Ok(size)) => alike(&size).unwrap_or(StorageFigure::Failed),
                    Some(Err(())) => StorageFigure::Failed,
                },
                problem: problem.map(Into::into),
            })
            .collect();
        parts.push(
            Storage::new("storage", rows)
                .show_words(match host.platform() {
                    Platform::Mac => t.storage.show_finder,
                    Platform::Windows => t.storage.show_explorer,
                    Platform::Linux => t.storage.show_files,
                })
                .free_up(StoragePlace::Worktrees.as_str(), on_free_up)
                .on_show(move |id, _, _| {
                    if let Some(place) = StoragePlace::ALL
                        .into_iter()
                        .find(|place| place.as_str() == id.as_ref())
                    {
                        showing.show(place);
                    }
                })
                .on_measure_again(move |_, _| again.measure_again())
                .into_any_element(),
        );
    }
    parts.push(
        HelpImprove::new("help-improve", now.usage_data, now.crash_reports)
            .do_not_track(host.do_not_track())
            .on_usage(sets(model, "usageData"))
            .on_crashes(sets(model, "crashReports"))
            .into_any_element(),
    );
    parts.extend(failed("about-failed", model.failed(), t.failed));
    parts
}
