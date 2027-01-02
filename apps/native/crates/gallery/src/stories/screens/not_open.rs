//! `screens/OpenFailed`, `ProfileInUse`, `ApiVersionMismatch` and `DataNotMoved`: what shows instead of the window.

use althar_kit_chrome::title_bar::TitleBarProps;
use althar_kit_screens::not_open::{
    ApiVersionMismatch, DataNotMoved, OpenFailed, ProfileInUse, StoppedAt,
};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::stories::chrome::title_bar::window_of;
use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/screens/OpenFailed/OpenFailed.tsx",
        "OpenFailed",
        open_failed,
    );
    registry.component(
        "src/screens/ProfileInUse/ProfileInUse.tsx",
        "ProfileInUse",
        profile_in_use,
    );
    registry.component(
        "src/screens/ApiVersionMismatch/ApiVersionMismatch.tsx",
        "ApiVersionMismatch",
        api_version_mismatch,
    );
    registry.component(
        "src/screens/DataNotMoved/DataNotMoved.tsx",
        "DataNotMoved",
        data_not_moved,
    );
}

fn bar(props: &Props) -> TitleBarProps {
    TitleBarProps {
        lights: props.get("lights").unwrap_or_default(),
        controls: props.get("controls"),
    }
}

fn reason(props: &Props) -> SharedString {
    props.get("reason").unwrap_or_default()
}

/// A story's handler `$name` on the component's `$on`, and its window's.
macro_rules! wired {
    ($props:ident, $screen:expr, $($on:ident $name:literal),+) => {{
        let mut screen = $screen.bar(bar($props));
        if let Some(window) = window_of($props) {
            screen = screen.window(window);
        }
        $(if let Some(handler) = $props.handler($name) {
            screen = screen.$on(move |_, _| handler.call(()));
        })+
        screen
    }};
}

fn open_failed(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let screen = OpenFailed::new(props.id(), reason(props));
    wired!(props, screen, on_retry "onRetry").into_any_element()
}

fn profile_in_use(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let screen = ProfileInUse::new(props.id(), reason(props));
    wired!(props, screen, on_try_again "onTryAgain").into_any_element()
}

fn api_version_mismatch(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let runtime = props.get("runtimeVersion").unwrap_or_default();
    let screen = ApiVersionMismatch::new(props.id(), props.get("windowVersion"), runtime);
    wired!(props, screen, on_try_again "onTryAgain", on_quit "onQuit").into_any_element()
}

fn data_not_moved(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let stopped = props.get("stopped").unwrap_or(StoppedAt::Moving);
    let mut screen = DataNotMoved::new(props.id(), stopped, props.get("backup"), reason(props));
    if let Some(show) = props
        .at("text")
        .and_then(|text| text.get::<SharedString>("show"))
    {
        screen = screen.show(show);
    }
    screen = screen.version(props.get("version"));
    wired!(props, screen, on_get "onGet", on_show_backup "onShowBackup", on_report "onReport")
        .into_any_element()
}
