//! Althar's mark in the system tray, as Electron's main puts it there (apps/desktop/src/main/edge/edgeWindows.ts): its
//! picture, light on a dark panel and dark on a light one, with a dot while something waits; "Althar" as its tooltip; a
//! click that opens or closes the edge's sheet; and off a Mac a menu (Open Althar, what waits, Quit), since a click on
//! the mark itself may not reach the app there.
//!
//! - **Linux**: the mark goes to the session bus's StatusNotifierWatcher, as Electron hands it there, through `ksni`
//!   (the StatusNotifierItem and its dbusmenu, on zbus, with no GTK). The plan named `tray-icon`, but on Linux it needs
//!   GTK and libappindicator and a GTK loop of their own, which GPUI doesn't run. Whether a tray shows what it holds is
//!   asked first ([`althar_shell::edge::find_tray`]), so a desktop with none (stock GNOME) gets no mark.
//! - **macOS and Windows** (realEdge.spec.ts): `tray-icon`, built without its Linux default, made on the window's
//!   thread, whose run loop (AppKit's, Win32's) GPUI pumps. A Mac's mark is a template the menu bar tints; it has no
//!   menu, as Electron's has none there.
//!
//! Whatever the platform, what the mark is told comes from the window's thread, and what it hears goes back there as a
//! [`Heard`] on a channel.

use althar_shell::edge::{Rect, TrayItem, mark_file};

/// What the person did with the mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    /// The mark is pressed, its click still to come: a Mac and Windows say it.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    Pressed,
    /// A click on the mark: the sheet opens or closes, beside where the mark is in the screens' own pixels, where the
    /// system says it ([`in_points`]); a StatusNotifierItem never does.
    Clicked(Option<Rect>),
    /// Open Althar, from its menu.
    Open,
    /// Quit, from its menu.
    Quit,
}

/// The mark's picture: which of resources/tray, and its pixels at twice the size, as a PNG.
pub fn picture(platform: &str, dark_panel: bool, yours: bool) -> (&'static str, &'static [u8]) {
    macro_rules! tray {
        ($name:literal) => {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../desktop/resources/tray/",
                $name
            ))
            .as_slice()
        };
    }
    let name = mark_file(platform, dark_panel, yours);
    let bytes = match name.as_str() {
        "markDark.png" => tray!("markDark@2x.png"),
        "markLight.png" => tray!("markLight@2x.png"),
        "markYoursDark.png" => tray!("markYoursDark@2x.png"),
        "markYoursLight.png" => tray!("markYoursLight@2x.png"),
        "markYoursTemplate.png" => tray!("markYoursTemplate@2x.png"),
        _ => tray!("markTemplate@2x.png"),
    };
    (if yours { "markYours" } else { "mark" }, bytes)
}

/// A PNG's pixels, straight RGBA, with its size.
pub fn rgba(png_bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    let pixels = &buffer[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    Some((info.width, info.height, rgba))
}

/// What the mark shows: its picture and, off a Mac, its menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub picture: &'static [u8],
    pub menu: Vec<TrayItem>,
}

/// The mark in the system's tray, while it is there; dropped, it goes.
pub trait Mark {
    /// Shows `shown` in place of what it showed.
    fn show(&mut self, shown: Shown);
}

/// Puts the mark in the tray, its clicks and menu heard on `heard`; none where the platform's tray can't take it.
pub fn put(shown: Shown, heard: async_channel::Sender<Heard>) -> Option<Box<dyn Mark>> {
    #[cfg(feature = "test-hooks")]
    if std::env::var("ALTHAR_FAKE_TRAY").is_ok_and(|asked| asked == "1") {
        // A desktop's tray stood in for, where the display the specs run on has none to take the mark.
        return Some(platform::put(shown, heard).unwrap_or_else(|| Box::new(StandIn)));
    }
    platform::put(shown, heard)
}

/// The mark in a tray that isn't there, for the specs.
#[cfg(feature = "test-hooks")]
struct StandIn;

#[cfg(feature = "test-hooks")]
impl Mark for StandIn {
    fn show(&mut self, _: Shown) {}
}

/// A place the tray gave in the screens' own pixels, in the points GPUI places windows in: a screen's scale divides it,
/// which only the system says of the screen it is on.
pub fn in_points(place: Rect) -> Rect {
    let scale = platform::scale_at(&place);
    Rect {
        x: place.x / scale,
        y: place.y / scale,
        width: place.width / scale,
        height: place.height / scale,
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use ksni::blocking::TrayMethods as _;
    use ksni::menu::{MenuItem, StandardItem};

    use super::{Heard, Mark, Rect, Shown, rgba};
    use althar_shell::edge::TrayItem;

    /// The StatusNotifierItem: what it shows, and where what it hears goes.
    struct Item {
        shown: Shown,
        heard: async_channel::Sender<Heard>,
    }

    impl ksni::Tray for Item {
        fn id(&self) -> String {
            "althar".into()
        }
        fn title(&self) -> String {
            "Althar".into()
        }
        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: "Althar".into(),
                ..Default::default()
            }
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            let Some((width, height, pixels)) = rgba(self.shown.picture) else {
                return Vec::new();
            };
            // ARGB32 in network order, as the specification has it.
            let data = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|&[red, green, blue, alpha]| match alpha {
                    // Nothing, as Chromium sends it: some trays (Sway's) draw what colour is under it.
                    0 => [0; 4],
                    _ => [alpha, red, green, blue],
                })
                .collect();
            vec![ksni::Icon {
                width: width as i32,
                height: height as i32,
                data,
            }]
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            let _ = self.heard.try_send(Heard::Clicked(None));
        }
        fn menu(&self) -> Vec<MenuItem<Self>> {
            self.shown
                .menu
                .iter()
                .map(|item| match item {
                    TrayItem::Separator => MenuItem::Separator,
                    TrayItem::Item { label, action } => {
                        let heard = match action {
                            althar_shell::edge::TrayAction::Open => Heard::Open,
                            althar_shell::edge::TrayAction::Quit => Heard::Quit,
                        };
                        StandardItem {
                            label: label.replace('_', "__"),
                            activate: Box::new(move |item: &mut Item| {
                                let _ = item.heard.try_send(heard);
                            }),
                            ..Default::default()
                        }
                        .into()
                    }
                })
                .collect()
        }
    }

    struct Sni(ksni::blocking::Handle<Item>);

    impl Mark for Sni {
        fn show(&mut self, shown: Shown) {
            self.0.update(|item| item.shown = shown);
        }
    }

    impl Drop for Sni {
        fn drop(&mut self) {
            let _ = self.0.shutdown();
        }
    }

    /// Never asked: no place is given here.
    pub fn scale_at(_place: &Rect) -> f64 {
        1.0
    }

    pub fn put(shown: Shown, heard: async_channel::Sender<Heard>) -> Option<Box<dyn Mark>> {
        // Inside Flatpak's sandbox a well-known name can't be owned (ksni's note, as Chromium found).
        let sandboxed = std::path::Path::new("/.flatpak-info").exists();
        // Whether a tray shows it was asked already (`find_tray`): the mark goes there however the watcher stands now,
        // and comes back to one that restarts.
        let item = Item { shown, heard }
            .disable_dbus_name(sandboxed)
            .assume_sni_available(true);
        match item.spawn() {
            Ok(handle) => Some(Box::new(Sni(handle))),
            Err(error) => {
                eprintln!("Althar's mark couldn't go in the tray: {error}");
                None
            }
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod platform {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    use super::{Heard, Mark, Rect, Shown, rgba};
    use althar_shell::edge::{TrayAction, TrayItem};

    struct Native {
        icon: TrayIcon,
    }

    /// The scale of the screen the menu bar's mark is on: the one whose frame holds it, once its pixels are divided by that
    /// screen's own scale. AppKit counts a frame up from the primary's foot; the mark is placed down from its top.
    #[cfg(target_os = "macos")]
    pub fn scale_at(place: &Rect) -> f64 {
        use objc2::MainThreadMarker;
        use objc2_app_kit::NSScreen;

        let Some(main) = MainThreadMarker::new() else {
            return 1.0;
        };
        let screens = NSScreen::screens(main);
        // The primary is the first.
        let Some(primary) = screens.iter().next() else {
            return 1.0;
        };
        let height = primary.frame().size.height;
        screens
            .iter()
            .find(|screen| {
                let (scale, frame) = (screen.backingScaleFactor(), screen.frame());
                let across = (place.x + place.width / 2.0) / scale;
                let down = (place.y + place.height / 2.0) / scale;
                let top = height - frame.origin.y - frame.size.height;
                across >= frame.origin.x
                    && across < frame.origin.x + frame.size.width
                    && down >= top
                    && down < top + frame.size.height
            })
            .unwrap_or(primary)
            .backingScaleFactor()
    }

    /// The scale of the monitor the taskbar's mark is on, as GPUI reads it: its dots per inch against 96.
    #[cfg(target_os = "windows")]
    pub fn scale_at(place: &Rect) -> f64 {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
        use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

        let at = POINT {
            x: (place.x + place.width / 2.0) as i32,
            y: (place.y + place.height / 2.0) as i32,
        };
        let (mut across, mut down) = (96, 96);
        // SAFETY: a monitor the system names for the point, and two numbers for it to write.
        unsafe {
            let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down);
        }
        f64::from(across.max(1)) / 96.0
    }

    fn icon(shown: &Shown) -> Option<Icon> {
        let (width, height, pixels) = rgba(shown.picture)?;
        Icon::from_rgba(pixels, width, height).ok()
    }

    /// Off a Mac, its menu; each item's id is what it does.
    fn menu(shown: &Shown) -> Option<Menu> {
        if cfg!(target_os = "macos") {
            return None;
        }
        let menu = Menu::new();
        for item in &shown.menu {
            let _ = match item {
                TrayItem::Separator => menu.append(&PredefinedMenuItem::separator()),
                TrayItem::Item { label, action } => {
                    let id = match action {
                        TrayAction::Open => "open",
                        TrayAction::Quit => "quit",
                    };
                    menu.append(&MenuItem::with_id(id, label, true, None))
                }
            };
        }
        Some(menu)
    }

    impl Mark for Native {
        fn show(&mut self, shown: Shown) {
            // A Mac's mark stays a template the menu bar tints.
            #[cfg(target_os = "macos")]
            let _ = self.icon.set_icon_templated(icon(&shown));
            #[cfg(not(target_os = "macos"))]
            let _ = self.icon.set_icon(icon(&shown));
            if let Some(menu) = menu(&shown) {
                self.icon.set_menu(Some(Box::new(menu)));
            }
        }
    }

    pub fn put(shown: Shown, heard: async_channel::Sender<Heard>) -> Option<Box<dyn Mark>> {
        let clicks = heard.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            let heard = match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    rect,
                    ..
                } => Heard::Clicked(Some(Rect {
                    x: rect.position.x,
                    y: rect.position.y,
                    width: f64::from(rect.size.width),
                    height: f64::from(rect.size.height),
                })),
                // The second press of two in a row is said as a double click alone.
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => Heard::Pressed,
                _ => return,
            };
            let _ = clicks.try_send(heard);
        }));
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            let _ = heard.try_send(match event.id.0.as_str() {
                "quit" => Heard::Quit,
                _ => Heard::Open,
            });
        })));
        let mut builder = TrayIconBuilder::new()
            .with_tooltip("Althar")
            // A click opens the sheet, never a menu.
            .with_menu_on_left_click(false);
        if let Some(icon) = icon(&shown) {
            // A Mac's mark is a template the menu bar tints.
            #[cfg(target_os = "macos")]
            {
                builder = builder.with_icon_templated(icon);
            }
            #[cfg(not(target_os = "macos"))]
            {
                builder = builder.with_icon(icon);
            }
        }
        if let Some(menu) = menu(&shown) {
            builder = builder.with_menu(Box::new(menu));
        }
        match builder.build() {
            Ok(icon) => Some(Box::new(Native { icon })),
            Err(error) => {
                eprintln!("Althar's mark couldn't go in the tray: {error}");
                None
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod platform {
    use super::{Heard, Mark, Rect, Shown};

    pub fn scale_at(_place: &Rect) -> f64 {
        1.0
    }

    pub fn put(_shown: Shown, _heard: async_channel::Sender<Heard>) -> Option<Box<dyn Mark>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_the_mark_light_on_a_dark_panel_and_its_dot_while_something_waits() {
        let (name, bytes) = picture("linux", true, true);
        assert_eq!(name, "markYours");
        let (width, height, pixels) = rgba(bytes).expect("a picture");
        assert!(width > 0 && height > 0);
        assert_eq!(pixels.len(), (width * height * 4) as usize);
        assert_ne!(
            picture("linux", true, false).1,
            picture("linux", false, false).1
        );
        assert_ne!(
            picture("darwin", false, false).1,
            picture("linux", false, false).1
        );
    }
}
