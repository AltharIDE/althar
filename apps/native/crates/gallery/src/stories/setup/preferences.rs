//! `setup/Preferences`: the app's own preferences, as sections of rows.

use std::rc::Rc;

use althar_kit_setup::{
    AgentsAtOnce, AgentsAtOnceProps, CrashReports, CrashReportsLine, EdgeHere, EdgePlaceOption,
    EdgePlaces, EdgeScene, KeepAwake, NotificationPermission, NotificationSettings,
    NotificationSound, NotifyChoices, NotifyPermission, SettingGroup, SettingList, SettingRows,
    SettingSwitch, UsageData,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window, prelude::*};

use super::{kept, said, setting_parts::heading_level};
use crate::tree::{Node, Props, Registry};

const MODULE: &str = "src/setup/Preferences/Preferences.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "SettingList", setting_list);
    registry.component(MODULE, "SettingGroup", setting_group);
    registry.component(MODULE, "SettingSwitch", |props, _, _| {
        setting_switch(props).into_any_element()
    });
    registry.component(MODULE, "KeepAwake", |props, window, cx| {
        keep_awake(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "NotificationSettings", |props, window, cx| {
        notification_settings(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "NotificationPermission", |props, _, _| {
        notification_permission(props).into_any_element()
    });
    registry.component(MODULE, "NotificationSound", |props, window, cx| {
        notification_sound(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "UsageData", |props, window, cx| {
        usage_data(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "CrashReports", |props, window, cx| {
        crash_reports(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "CrashReportsLine", crash_reports_line);
    registry.component(MODULE, "EdgeScene", edge_scene);
    registry.component(MODULE, "EdgePlaces", edge_places);
    registry.component(MODULE, "EdgeHere", edge_here);
    {
        registry.local(
            "src/setup/Preferences/SystemPermissions.stories.tsx",
            "Notifications",
            notifications,
        );
        registry.component(MODULE, "AgentsAtOnce", |props, window, cx| {
            agents_at_once(props, window, cx).into_any_element()
        });
        // The Control Center's sheet, which two of these stories stand the compact setting on: a stand-in from its
        // module's class, until the Control Center is ported with the rest of its area and registers its own.
        registry.component(
            "src/setup/ControlCenter/ControlCenter.tsx",
            "ControlSheet",
            |props, _, _| {
                static CONTROL: althar_kit::css::Module =
                    althar_kit::css::Module::new("setup/ControlCenter/ControlCenter.module.css");
                let mut sheet = althar_kit::css::el(&CONTROL, "sheet");
                for child in props.children() {
                    sheet = sheet.element(child);
                }
                sheet.into_any_element()
            },
        );
        registry.local(
            "src/setup/Preferences/Preferences.stories.tsx",
            "General",
            general,
        );
        registry.story("setup-preferences--groups", groups);
        registry.component(MODULE, "OpenFilesIn", sections::open_files_in);
        registry.component(MODULE, "DictationSettings", sections::dictation_settings);
        registry.component(MODULE, "BrowserPreferences", sections::browser_preferences);
    }
}

/// `<EdgeScene notch? top? menuItem? sheet? time? width? height? />`.
fn edge_scene(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut scene = EdgeScene::new(props.id()).notch(props.bool("notch"));
    if let Some(top) = props.node("top") {
        scene = scene.top(top);
    }
    // The mark and its count, each a thing of the item's own row.
    for node in props.nodes("menuItem") {
        scene = match node.text() {
            Some(words) => scene.menu_item_words(words),
            None => scene.menu_item(node),
        };
    }
    if let Some(sheet) = props.node("sheet") {
        scene = scene.sheet(sheet);
    }
    if let Some(time) = props.str("time") {
        scene = scene.time(time.to_owned());
    }
    if let Some(width) = props.f32("width") {
        scene = scene.width(width);
    }
    if let Some(height) = props.f32("height") {
        scene = scene.height(height);
    }
    scene.into_any_element()
}

/// `<EdgePlaces label options value onChange />`: what the story's own `Places` keeps, kept here.
fn edge_places(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let options = props
        .list("options")
        .into_iter()
        .filter_map(|option| {
            let mut place = EdgePlaceOption::new(
                option.text("value"),
                option.text("title"),
                option.node("picture")?,
            );
            if let Some(note) = option.str("note") {
                place = place.note(note.to_owned());
            }
            Some(place)
        })
        .collect();
    let given = props.get::<Option<SharedString>>("value").flatten();
    let (value, set) = kept(props, "value", "onChange", given, window, cx);
    let mut places = EdgePlaces::new(props.id(), props.text("label"), options, value);
    if let Some(heard) = props.handler("onChange") {
        places = places.on_change(move |place, _, cx| {
            set(Some(place.clone()), cx);
            heard.call(place.to_string())
        });
    }
    places.into_any_element()
}

/// `<EdgeHere title note? why? picture />`.
fn edge_here(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let picture = props
        .node("picture")
        .unwrap_or_else(|| gpui_kit::div().into_any_element());
    let mut here = EdgeHere::new(props.text("title"), picture);
    if let Some(note) = props.str("note") {
        here = here.note(note.to_owned());
    }
    if let Some(why) = props.str("why") {
        here = here.why(why.to_owned());
    }
    here.into_any_element()
}

/// The sections with a control of their own kind.
mod sections {
    use althar_kit_setup::{
        BrowserPreferences, CookieKeep, DictationSettings, DictationSettingsProps, EditorOption,
        LinksOpen, OpenFilesIn,
    };
    use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

    use super::super::{kept, setting_parts::heading_level};
    use crate::tree::Props;

    pub fn open_files_in(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
        let editors = props
            .list("editors")
            .into_iter()
            .map(|editor| EditorOption {
                value: editor.text("value"),
                label: editor.text("label"),
                picture: editor.node("picture"),
            })
            .collect();
        let given = props.get::<Option<SharedString>>("value").flatten();
        let (value, set) = kept(props, "value", "onChange", given, window, cx);
        let mut open = OpenFilesIn::new(props.id(), editors, value).looking(props.bool("looking"));
        if let Some(level) = props.get::<u8>("headingLevel") {
            open = open.heading_level(heading_level(level));
        }
        if let Some(heard) = props.handler("onChange") {
            open = open.on_change(move |editor, _, cx| {
                set(Some(editor.clone()), cx);
                heard.call(editor.to_string())
            });
        }
        if let Some(heard) = props.handler("onLookAgain") {
            open = open.on_look_again(move |_, _| heard.call(()));
        }
        open.into_any_element()
    }

    pub fn dictation_settings(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
        let mut given = props.de::<DictationSettingsProps>();
        let (microphone, set) = kept(
            props,
            "microphone",
            "onMicrophone",
            given.microphone.clone(),
            window,
            cx,
        );
        given.microphone = microphone;
        let mut dictation = DictationSettings::new(props.id(), given);
        if let Some(heard) = props.handler("onMicrophone") {
            dictation = dictation.on_microphone(move |id, _, cx| {
                set(id.clone(), cx);
                heard.call(id.map(|id| id.to_string()))
            });
        }
        if let Some(heard) = props.handler("onOpenSettings") {
            dictation = dictation.on_open_settings(move |_, _| heard.call(()));
        }
        if let Some(heard) = props.handler("onRemove") {
            dictation = dictation.on_remove(move |_, _| heard.call(()));
        }
        dictation.into_any_element()
    }

    pub fn browser_preferences(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
        let links = props.get::<LinksOpen>("links").unwrap_or(LinksOpen::Local);
        let keep = props.get::<CookieKeep>("keep").unwrap_or(CookieKeep::Task);
        let (links, set_links) = kept(props, "links", "onLinks", links, window, cx);
        let (keep, set_keep) = kept(props, "keep", "onKeep", keep, window, cx);
        // The story's own `onClear` says they were cleared.
        let (cleared, set_cleared) = kept(
            props,
            "cleared",
            "onClear",
            props.bool("cleared"),
            window,
            cx,
        );
        let mut browser = BrowserPreferences::new(props.id(), links, keep)
            .clearing(props.bool("clearing"))
            .cleared(cleared);
        if let Some(heard) = props.handler("onLinks") {
            browser = browser.on_links(move |links, _, cx| {
                set_links(links, cx);
                heard.call(links.name())
            });
        }
        if let Some(heard) = props.handler("onKeep") {
            browser = browser.on_keep(move |keep, _, cx| {
                set_keep(keep, cx);
                heard.call(keep.name())
            });
        }
        if let Some(heard) = props.handler("onClear") {
            browser = browser.on_clear(move |_, cx| {
                set_cleared(true, cx);
                heard.call(())
            });
        }
        browser.into_any_element()
    }
}

/// A setting of this module as rows of the list or the section it is in, where `node` is one: each of its rows an
/// element of the list's own tree, as the web's are its children, so the rules between rows see both.
pub(super) fn rows_of(
    node: &Node,
    window: &mut Window,
    cx: &mut App,
) -> Option<Box<dyn SettingRows>> {
    let props = node.props()?;
    if let Some(rows) = super::tracker_binding::rows_of(node, &props, window, cx) {
        return Some(rows);
    }
    if let Some(rows) = super::task_previews::rows_of(node, &props, window, cx) {
        return Some(rows);
    }
    let is = |export: &str| node.is(MODULE, export);
    Some(if is("SettingSwitch") {
        Box::new(setting_switch(&props))
    } else if is("KeepAwake") {
        Box::new(keep_awake(&props, window, cx))
    } else if is("NotificationSettings") {
        Box::new(notification_settings(&props, window, cx))
    } else if is("NotificationPermission") {
        Box::new(notification_permission(&props))
    } else if is("NotificationSound") {
        Box::new(notification_sound(&props, window, cx))
    } else if is("UsageData") {
        Box::new(usage_data(&props, window, cx))
    } else if is("CrashReports") {
        Box::new(crash_reports(&props, window, cx))
    } else if is("AgentsAtOnce") {
        Box::new(agents_at_once(&props, window, cx))
    } else {
        return None;
    })
}

fn setting_list(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut list = SettingList::new();
    for node in props.nodes("children") {
        list = match rows_of(&node, window, cx) {
            Some(rows) => list.rows_boxed(rows),
            None => list.child(node),
        };
    }
    list.into_any_element()
}

fn setting_group(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut group = SettingGroup::new(props.id(), props.text("title"));
    for node in props.nodes("children") {
        group = match rows_of(&node, window, cx) {
            Some(rows) => group.rows_boxed(rows),
            None => group.child(node),
        };
    }
    if let Some(note) = said(props, "note") {
        group = group.note(note);
    }
    if let Some(action) = props.node("action") {
        group = group.action(action);
    }
    if let Some(level) = props.get::<u8>("headingLevel") {
        group = group.heading_level(heading_level(level));
    }
    if super::task_previews::after_the_first(props) {
        use gpui_kit::Styled as _;
        group = group
            .mt(gpui_kit::px(12.))
            .pt(gpui_kit::px(28.))
            .border_t_1()
            .border_color(althar_kit::theme::colour(props.theme().line));
    }
    group.into_any_element()
}

fn setting_switch(props: &Props) -> SettingSwitch {
    let on = props.handler("onChange");
    let mut switch = SettingSwitch::build(
        props.id(),
        props.text("title"),
        props.bool("checked"),
        props.bool("disabled"),
        on.map(|on| {
            Rc::new(move |checked: bool, _: &mut Window, _: &mut App| on.call(checked)) as _
        }),
    )
    .indent(props.bool("indent"));
    if let Some(note) = said(props, "note") {
        switch = switch.note(note);
    }
    if let Some(more) = said(props, "more") {
        switch = switch.more(more);
    }
    if let Some(glyph) = props.node("glyph") {
        switch = switch.glyph(glyph);
    }
    if let Some(mark) = props.node("mark") {
        switch = switch.mark(mark);
    }
    if let Some(under) = props.node("under") {
        switch = switch.under(under);
    }
    switch
}

fn keep_awake(props: &Props, window: &mut Window, cx: &mut App) -> KeepAwake {
    let (on, set_on) = kept(props, "on", "onChange", props.bool("on"), window, cx);
    let (battery, set_battery) = kept(
        props,
        "onBattery",
        "onBatteryChange",
        props.bool("onBattery"),
        window,
        cx,
    );
    let mut awake = KeepAwake::new(props.id(), on, battery).refused(props.bool("refused"));
    if let Some(heard) = props.handler("onChange") {
        awake = awake.on_change(move |next, _, cx| {
            set_on(next, cx);
            heard.call(next)
        });
    }
    if let Some(heard) = props.handler("onBatteryChange") {
        awake = awake.on_battery_change(move |next, _, cx| {
            set_battery(next, cx);
            heard.call(next)
        });
    }
    awake
}

fn notification_settings(props: &Props, window: &mut Window, cx: &mut App) -> NotificationSettings {
    let given = props.get::<NotifyChoices>("value").unwrap_or_default();
    let (value, set) = kept(props, "value", "onChange", given, window, cx);
    let mut settings = NotificationSettings::new(props.id(), value)
        .count(props.get::<bool>("count").unwrap_or(true));
    if let Some(heard) = props.handler("onChange") {
        settings = settings.on_change(move |key, next, _, cx| {
            let mut value = value;
            match key {
                "calls" => value.calls = next,
                "ready" => value.ready = next,
                "stopped" => value.stopped = next,
                _ => value.badge = next,
            }
            set(value, cx);
            heard.call((key, next))
        });
    }
    settings
}

fn notification_permission(props: &Props) -> NotificationPermission {
    let mut permission = NotificationPermission::new(
        props.id(),
        props
            .get::<NotifyPermission>("permission")
            .unwrap_or_default(),
    )
    .sent(props.bool("sent"));
    if let Some(on) = props.handler("onOpenSettings") {
        permission = permission.on_open_settings(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onTest") {
        permission = permission.on_test(move |_, _| on.call(()));
    }
    permission
}

fn notification_sound(props: &Props, window: &mut Window, cx: &mut App) -> NotificationSound {
    let given = props.get::<Option<SharedString>>("value").flatten();
    let (value, set) = kept(props, "value", "onChange", given, window, cx);
    let mut sound = NotificationSound::new(
        props.id(),
        props.get::<Vec<SharedString>>("sounds").unwrap_or_default(),
        value,
    );
    if let Some(system) = props.get::<SharedString>("system") {
        sound = sound.system(system);
    }
    if let Some(on) = props.handler("onChange") {
        sound = sound.on_change(move |next, _, cx| {
            set(next.clone(), cx);
            on.call(next.map(|next| next.to_string()))
        });
    }
    if let Some(on) = props.handler("onPlay") {
        sound = sound.on_play(move |played, _, _| on.call(played.to_string()));
    }
    sound
}

fn usage_data(props: &Props, window: &mut Window, cx: &mut App) -> UsageData {
    let (on, set) = kept(props, "on", "onChange", props.bool("on"), window, cx);
    let mut usage = UsageData::new(props.id(), on).do_not_track(props.bool("doNotTrack"));
    if let Some(heard) = props.handler("onChange") {
        usage = usage.on_change(move |next, _, cx| {
            set(next, cx);
            heard.call(next)
        });
    }
    usage
}

fn crash_reports(props: &Props, window: &mut Window, cx: &mut App) -> CrashReports {
    let (on, set) = kept(props, "on", "onChange", props.bool("on"), window, cx);
    let mut crashes = CrashReports::new(props.id(), on).do_not_track(props.bool("doNotTrack"));
    if let Some(heard) = props.handler("onChange") {
        crashes = crashes.on_change(move |next, _, cx| {
            set(next, cx);
            heard.call(next)
        });
    }
    crashes
}

fn crash_reports_line(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let (on, set) = kept(props, "on", "onChange", props.bool("on"), window, cx);
    let mut crashes = CrashReportsLine::new(props.id(), on).do_not_track(props.bool("doNotTrack"));
    if let Some(heard) = props.handler("onChange") {
        crashes = crashes.on_change(move |next, _, cx| {
            set(next, cx);
            heard.call(next)
        });
    }
    crashes.into_any_element()
}

/// `Notifications` (SystemPermissions.stories.tsx): the Notifications page of Althar's settings, as the Settings tab
/// lays it out, with notifications as the person keeps them and the permission as the system last said it; a test,
/// sent, offers another.
fn notifications(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    use althar_kit_setup::{SettingsLayout, SettingsNav, SettingsNavProps};
    use gpui_kit::div;

    let id = props.id();
    let first = props.bool("sent");
    let sent = window.use_keyed_state((id.clone(), "sent"), cx, |_, _| first);
    let was_sent = *sent.read(cx);
    let side: SettingsNavProps = serde_json::from_value(serde_json::json!({
        "label": "Settings",
        "groups": [[
            { "id": "this-mac", "title": "Work on this Mac", "icon": "load" },
            { "id": "notifications", "title": "Notifications", "icon": "bell" },
        ]],
        "value": "notifications",
    }))
    .expect("the page's sections read as SettingsNav's props");
    let sounds = ["Basso", "Blow", "Glass", "Ping", "Pop", "Purr", "Tink"]
        .into_iter()
        .map(SharedString::from)
        .collect();
    let (opened, tested) = (props.mock("onOpenSettings"), props.mock("onTest"));
    let body = SettingList::new()
        .rows(NotificationSettings::new(
            (id.clone(), "choices"),
            NotifyChoices {
                calls: true,
                ready: true,
                stopped: false,
                badge: true,
            },
        ))
        .rows(
            NotificationSound::new((id.clone(), "sound"), sounds, Some("Glass".into()))
                .on_play(|_, _, _| {}),
        )
        .rows(
            NotificationPermission::new(
                (id.clone(), "permission"),
                props
                    .get::<NotifyPermission>("permission")
                    .unwrap_or_default(),
            )
            .sent(was_sent)
            .on_open_settings(move |_, _| opened.call(()))
            .on_test(move |_, cx| {
                tested.call(());
                sent.update(cx, |sent, cx| {
                    *sent = true;
                    cx.notify();
                });
            }),
        );
    div()
        .h(window.viewport_size().height)
        .child(SettingsLayout::new(
            id.clone(),
            "notifications",
            "Notifications",
            SettingsNav::new((id, "nav"), side),
            body,
        ))
        .into_any_element()
}

fn agents_at_once(props: &Props, window: &mut Window, cx: &mut App) -> AgentsAtOnce {
    let mut given = props.de::<AgentsAtOnceProps>();
    // The story keeps the person's own number, and shows the default's where there is none.
    let (count, set) = kept(props, "count", "onChange", given.count, window, cx);
    given.count = count;
    let default = given.machine.count;
    let mut at_once = AgentsAtOnce::new(props.id(), given);
    if let Some(heard) = props.handler("onChange") {
        at_once = at_once.on_change(move |next, _, cx| {
            set(next.unwrap_or(default), cx);
            // One argument, `null` for the default, not none.
            heard.call((next,))
        });
    }
    at_once
}

/// `General` (Preferences.stories.tsx): the sections as a consumer keeps them, each change showing at once: keeping
/// awake and how many agents work at once in one list, and under it, a section of its own, the editor files open in.
/// Its two parts are blocks one under the other, as a fragment's are in the story's root.
fn general(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    use althar_kit_setup::{AgentsAtOnceProps, AtOnceMachine, EditorOption, OpenFilesIn};

    let id = props.id();
    let state = window.use_keyed_state((id.clone(), "general"), cx, |_, _| {
        (true, false, SharedString::from("cursor"), 4_u32)
    });
    let (awake, battery, editor, count) = state.read(cx).clone();
    let (on_awake, on_battery, on_editor, on_count) =
        (state.clone(), state.clone(), state.clone(), state);
    let editors = [
        ("cursor", "Cursor"),
        ("vscode", "VS Code"),
        ("zed", "Zed"),
        ("xcode", "Xcode"),
        ("finder", "Finder"),
    ]
    .into_iter()
    .map(|(value, label)| EditorOption {
        value: value.into(),
        label: label.into(),
        picture: None,
    })
    .collect();
    let machine = AtOnceMachine {
        count: 4,
        memory: 16.,
        cores: 10.,
    };
    // An element of the kit's CSS, so the section knows the list stands before it (`.group:not(:first-child)`).
    althar_kit::css::El::new()
        .element(
            SettingList::new()
                .rows(
                    KeepAwake::new((id.clone(), "awake"), awake, battery)
                        .on_change(move |on, _, cx| {
                            on_awake.update(cx, |kept, cx| {
                                kept.0 = on;
                                cx.notify();
                            })
                        })
                        .on_battery_change(move |on, _, cx| {
                            on_battery.update(cx, |kept, cx| {
                                kept.1 = on;
                                cx.notify();
                            })
                        }),
                )
                .rows(
                    AgentsAtOnce::new(
                        (id.clone(), "at-once"),
                        AgentsAtOnceProps {
                            count,
                            own: None,
                            machine,
                            most: 16,
                            fewer: None,
                            compact: false,
                            disabled: false,
                        },
                    )
                    .on_change(move |next, _, cx| {
                        on_count.update(cx, |kept, cx| {
                            kept.3 = next.unwrap_or(machine.count);
                            cx.notify();
                        })
                    }),
                ),
        )
        .element(
            OpenFilesIn::new((id, "editors"), editors, Some(editor)).on_change(
                move |editor, _, cx| {
                    on_editor.update(cx, |kept, cx| {
                        kept.2 = editor;
                        cx.notify();
                    })
                },
            ),
        )
        .into_any_element()
}

/// `Groups`: a page's parts by their names, each its rows under its heading: trackers, one connected, one to
/// connect, one to sign in to again with a link beside it; and how the project's tasks work. A row's control is a
/// function of the story's, which the export doesn't follow, so the story is drawn here.
fn groups(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    use althar_kit::{
        css::El,
        foundations::{Brand, BrandMark, IconName},
        primitives::{Button, ButtonSize, ButtonVariant, LinkButton},
    };
    use althar_kit_setup::SettingRow;

    let id = props.id();
    let tracker = |key: &'static str,
                   title: &'static str,
                   note: &'static str,
                   brand: Brand,
                   control: Box<dyn FnOnce() -> AnyElement>| {
        SettingRow::new((id.clone(), key), title, move |_, _, _| control())
            .note(note)
            .mark(BrandMark::new(brand).size(18.))
    };
    let (jira, fnt, open) = (
        (id.clone(), "connect"),
        (id.clone(), "sign-in"),
        (id.clone(), "open"),
    );
    El::new()
        .element(
            SettingGroup::new((id.clone(), "trackers"), "Trackers")
                .note("Where its tasks’ issues are.")
                .action(
                    Button::new((id.clone(), "connect-a-tracker"), "Connect a tracker")
                        .size(ButtonSize::Small)
                        .icon(IconName::Plug),
                )
                .child(
                    SettingList::new()
                        .rows(tracker(
                            "kes",
                            "Linear · KES issues",
                            "Connected as balazs",
                            Brand::Linear,
                            Box::new(|| El::new().into_any_element()),
                        ))
                        .rows(tracker(
                            "ops",
                            "Jira · OPS issues",
                            "Not connected",
                            Brand::Jira,
                            Box::new(move || {
                                Button::new(jira, "Connect")
                                    .size(ButtonSize::Small)
                                    .variant(ButtonVariant::Signal)
                                    .into_any_element()
                            }),
                        ))
                        .rows(
                            tracker(
                                "fnt",
                                "Linear · FNT issues",
                                "Signed out as mate",
                                Brand::Linear,
                                Box::new(move || {
                                    Button::new(fnt, "Sign in again")
                                        .size(ButtonSize::Small)
                                        .variant(ButtonVariant::Signal)
                                        .into_any_element()
                                }),
                            )
                            // A fragment: both are the control's own children.
                            .beside(LinkButton::new(open, "Open on Linear")),
                        ),
                ),
        )
        .element(
            SettingGroup::new((id.clone(), "tasks"), "How its tasks work").child(
                SettingList::new().rows(
                    SettingSwitch::build(
                        (id.clone(), "conflicts"),
                        "Resolve merge conflicts automatically",
                        true,
                        false,
                        Some(Rc::new(|_, _: &mut Window, _: &mut App| {})),
                    )
                    .note("The lead fixes them and says what it did."),
                ),
            ),
        )
        .into_any_element()
}
