//! The screens of an X11 desktop, by RandR: how many are lit, and when they change. GPUI counts X's own screens, of which
//! a desktop has one however many monitors stand on it, and says nothing as they change (Electron's `screen` said both,
//! `display-added`, `-removed` and `-metrics-changed`). On Wayland GPUI hears both itself.

use x11rb::connection::Connection as _;
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::randr::{ConnectionExt as _, NotifyMask};
use x11rb::rust_connection::RustConnection;

/// Where each monitor lit stands, and how large it is, in the display's own pixels.
type Layout = Vec<(i16, i16, u16, u16)>;

/// Whether this is an X11 session: with a Wayland compositor's name said, GPUI's windows are its.
fn on_x11() -> bool {
    let said = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    said("DISPLAY") && !said("WAYLAND_DISPLAY")
}

fn layout(connection: &RustConnection, root: u32) -> Result<Layout, ReplyOrIdError> {
    let monitors = connection.randr_get_monitors(root, true)?.reply()?.monitors;
    let mut layout: Layout = monitors
        .iter()
        .map(|one| (one.x, one.y, one.width, one.height))
        .collect();
    layout.sort_unstable();
    Ok(layout)
}

/// How many monitors are lit; none where this isn't X11, or RandR doesn't say.
pub fn lit() -> Option<usize> {
    if !on_x11() {
        return None;
    }
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    layout(&connection, root).ok().map(|layout| layout.len())
}

/// Tells each time a monitor comes, goes, moves or changes its size, on a thread of its own for as long as the app runs.
pub fn follow(changed: impl Fn() + Send + 'static) {
    if !on_x11() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("althar-screens".into())
        .spawn(move || {
            if let Err(error) = hear(&changed) {
                eprintln!("the display's monitors aren't followed: {error}");
            }
        });
}

fn hear(changed: &impl Fn()) -> Result<(), Box<dyn std::error::Error>> {
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    connection
        .randr_select_input(root, NotifyMask::SCREEN_CHANGE | NotifyMask::CRTC_CHANGE)?
        .check()?;
    let mut last = layout(&connection, root)?;
    loop {
        connection.wait_for_event()?;
        // One change is said in several events.
        while connection.poll_for_event()?.is_some() {}
        let now = layout(&connection, root)?;
        if now != last {
            last = now;
            changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use x11rb::protocol::randr::{MonitorInfo, Rotation};
    use x11rb::protocol::xproto::ConnectionExt as _;

    /// Asks an X server: `DISPLAY=:99 cargo test -p althar-native a_monitor -- --ignored`, with Xvfb on :99.
    #[test]
    #[ignore = "needs an X server of its own, whose monitors it changes"]
    fn a_monitor_that_comes_is_counted_and_told_of() {
        let (connection, screen) = x11rb::connect(None).unwrap();
        let root = connection.setup().roots[screen].root;
        let before = lit().unwrap();
        let (tell, told) = std::sync::mpsc::channel();
        follow(move || {
            let _ = tell.send(());
        });
        std::thread::sleep(Duration::from_millis(300));

        // A second monitor, half of the screen, as `xrandr --setmonitor` makes one, then the screen's own change.
        let name = connection.intern_atom(false, b"althar-test").unwrap();
        let name = name.reply().unwrap().atom;
        let monitor = MonitorInfo {
            name,
            primary: false,
            automatic: false,
            x: 0,
            y: 0,
            width: 640,
            height: 480,
            width_in_millimeters: 160,
            height_in_millimeters: 120,
            outputs: Vec::new(),
        };
        connection
            .randr_set_monitor(root, monitor)
            .unwrap()
            .check()
            .unwrap();
        let resources = connection
            .randr_get_screen_resources(root)
            .unwrap()
            .reply()
            .unwrap();
        let crtc = resources.crtcs[0];
        let lit_now = connection
            .randr_get_crtc_info(crtc, resources.config_timestamp)
            .unwrap()
            .reply()
            .unwrap();
        let set = |mode, outputs: &[u32]| {
            connection
                .randr_set_crtc_config(
                    crtc,
                    0,
                    resources.config_timestamp,
                    0,
                    0,
                    mode,
                    Rotation::ROTATE0,
                    outputs,
                )
                .unwrap()
                .reply()
                .unwrap()
        };
        set(0, &[]);
        set(lit_now.mode, &lit_now.outputs);
        let heard = told.recv_timeout(Duration::from_secs(5));
        let after = lit();
        connection
            .randr_delete_monitor(root, name)
            .unwrap()
            .check()
            .unwrap();
        assert_eq!(after, Some(before + 1));
        assert!(heard.is_ok(), "nothing said the monitors changed");
    }
}
