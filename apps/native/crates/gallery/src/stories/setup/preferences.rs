//! `setup/Preferences`: the app's own preferences, as sections of rows.

use std::rc::Rc;

use althar_kit_setup::{
    CrashReports, CrashReportsLine, KeepAwake, NotificationPermission, NotificationSettings,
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
}

/// A setting of this module as rows of the list or the section it is in, where `node` is one: each of its rows an
/// element of the list's own tree, as the web's are its children, so the rules between rows see both.
pub(super) fn rows_of(
    node: &Node,
    window: &mut Window,
    cx: &mut App,
) -> Option<Box<dyn SettingRows>> {
    let props = node.props()?;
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
