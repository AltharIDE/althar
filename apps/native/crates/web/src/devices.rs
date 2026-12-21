//! The sizes a page beside the conversation can be drawn at: the panel's own, the default, or a device's, laid out at
//! the device's size and drawn whole, scaled to fit the panel. A tablet and a phone are also touch screens with a
//! mobile browser's user agent. Pure. Ports `apps/desktop/src/main/browser/devices.ts`.

use serde_json::Value;

use crate::picked::js_round;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Viewport {
    #[default]
    Fit,
    Desktop,
    Laptop,
    Tablet,
    Phone,
}

impl Viewport {
    /// The name the window and the agent say it by.
    pub const fn as_str(self) -> &'static str {
        match self {
            Viewport::Fit => "fit",
            Viewport::Desktop => "desktop",
            Viewport::Laptop => "laptop",
            Viewport::Tablet => "tablet",
            Viewport::Phone => "phone",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Device {
    pub width: f64,
    pub height: f64,
    /// A touch screen, with a mobile browser's user agent.
    pub mobile: bool,
}

pub const VIEWPORTS: [Viewport; 5] = [
    Viewport::Fit,
    Viewport::Desktop,
    Viewport::Laptop,
    Viewport::Tablet,
    Viewport::Phone,
];

pub const DESKTOP: Device = Device {
    width: 1440.0,
    height: 900.0,
    mobile: false,
};
pub const LAPTOP: Device = Device {
    width: 1280.0,
    height: 800.0,
    mobile: false,
};
pub const TABLET: Device = Device {
    width: 820.0,
    height: 1180.0,
    mobile: true,
};
pub const PHONE: Device = Device {
    width: 390.0,
    height: 844.0,
    mobile: true,
};

/// Whether a value is the name of a viewport.
pub fn is_viewport(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|s| VIEWPORTS.iter().any(|v| v.as_str() == s))
}

/// A device's size, or `None` for the panel's own.
pub fn device_of(viewport: Viewport) -> Option<Device> {
    match viewport {
        Viewport::Fit => None,
        Viewport::Desktop => Some(DESKTOP),
        Viewport::Laptop => Some(LAPTOP),
        Viewport::Tablet => Some(TABLET),
        Viewport::Phone => Some(PHONE),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Room left round a device's page inside the panel, so it reads as drawn in a well, not cut off at the panel's edge.
pub const WELL: f64 = 16.0;

/// Where the page goes in the panel, and how much smaller it is drawn: the panel itself for its own size; else the
/// device's size, scaled down to fit inside the panel's well (never up), centred across and at the top.
pub fn placed(panel: Rect, viewport: Viewport) -> (Rect, f64) {
    let Some(device) = device_of(viewport) else {
        return (panel, 1.0);
    };
    let room_width = (panel.width - WELL * 2.0).max(1.0);
    let room_height = (panel.height - WELL * 2.0).max(1.0);
    let scale = 1f64
        .min(room_width / device.width)
        .min(room_height / device.height);
    let width = js_round(device.width * scale).max(1.0);
    let height = js_round(device.height * scale).max(1.0);
    (
        Rect {
            x: panel.x + js_round((panel.width - width) / 2.0),
            y: panel.y + WELL,
            width,
            height,
        },
        scale,
    )
}

/// A mobile browser's user agent on this Chromium: Chrome on Android, a phone with "Mobile" in it and a tablet
/// without, as Chrome itself says them, so a site serves what it serves those, on the engine that really draws it.
pub fn mobile_agent(chrome: &str, device: Device) -> String {
    let phone = device.width < 600.0;
    format!(
        "Mozilla/5.0 (Linux; Android 14; {}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{chrome}{} Safari/537.36",
        if phone { "Pixel 8" } else { "Pixel Tablet" },
        if phone { " Mobile" } else { "" }
    )
}

/// Electron's own user agent, as Chrome's: without Electron's and the app's names, which some sites refuse to serve.
/// (The TS replaces `\s(?:Electron|althar|Althar|@althar\/desktop)\/\S+`, then `\s{2,}` with one space, and trims.)
pub fn browser_agent(fallback: &str) -> String {
    const NAMES: [&str; 4] = ["Electron", "althar", "Althar", "@althar/desktop"];
    let chars: Vec<char> = fallback.chars().collect();
    let mut stripped = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            let rest: String = chars[i + 1..].iter().collect();
            let hit = NAMES.iter().find_map(|name| {
                let after = rest.strip_prefix(name)?.strip_prefix('/')?;
                let run = after.chars().take_while(|c| !c.is_whitespace()).count();
                (run > 0).then(|| name.chars().count() + 1 + run)
            });
            if let Some(length) = hit {
                i += 1 + length;
                continue;
            }
        }
        stripped.push(chars[i]);
        i += 1;
    }
    let mut out = String::new();
    let mut run = 0;
    let mut first = ' ';
    for c in stripped.chars() {
        if c.is_whitespace() {
            if run == 0 {
                first = c;
            }
            run += 1;
        } else {
            if run == 1 {
                out.push(first);
            } else if run > 1 {
                out.push(' ');
            }
            run = 0;
            out.push(c);
        }
    }
    if run == 1 {
        out.push(first);
    } else if run > 1 {
        out.push(' ');
    }
    out.trim().to_string()
}
