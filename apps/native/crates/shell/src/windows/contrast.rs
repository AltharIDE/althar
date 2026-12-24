//! The person's contrast theme, which Windows alone has: whether one is on, and the colours it gives everything, read where
//! Chromium reads them for a page's forced colours (`SPI_GETHIGHCONTRAST`, `GetSysColor`), now and as they change it.

use super::desktop::Rgb;

/// A contrast theme's colours, by what each is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContrastTheme {
    /// Behind everything.
    pub window: Rgb,
    pub text: Rgb,
    pub link: Rgb,
    /// What is disabled.
    pub gray: Rgb,
    /// What is chosen, and the words on it.
    pub highlight: Rgb,
    pub highlight_text: Rgb,
}

/// Tells `changed` of the contrast theme that is on, now and each time another is, or none is: nothing is said while none
/// has been, which is how an app starts.
pub fn follow_contrast(changed: impl Fn(Option<ContrastTheme>) + Send + 'static) {
    #[cfg(windows)]
    win::follow(changed);
    #[cfg(not(windows))]
    drop(changed);
}

#[cfg(windows)]
mod win {
    use std::time::Duration;

    use windows_sys::Win32::Graphics::Gdi::{
        COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW,
        COLOR_WINDOWTEXT, GetSysColor,
    };
    use windows_sys::Win32::System::Registry::{
        REG_NOTIFY_CHANGE_LAST_SET, RegNotifyChangeKeyValue,
    };
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};

    use super::super::desktop::Rgb;
    use super::ContrastTheme;

    /// Where Windows keeps its colours and whether a contrast theme is on (`Colors`, `Accessibility\HighContrast`), written
    /// as one goes on or off.
    const KEPT: &str = "Control Panel";

    /// How long the rest of a theme may come after the first of it is written: read again once it has.
    const COMES: Duration = Duration::from_millis(700);

    pub(super) fn on() -> Option<ContrastTheme> {
        let size = size_of::<HIGHCONTRASTW>() as u32;
        let mut asked = HIGHCONTRASTW {
            cbSize: size,
            dwFlags: 0,
            lpszDefaultScheme: std::ptr::null_mut(),
        };
        // SAFETY: this one writes the structure it is given, whose size it is told.
        let read = unsafe {
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                size,
                std::ptr::from_mut(&mut asked).cast(),
                0,
            )
        };
        if read == 0 || asked.dwFlags & HCF_HIGHCONTRASTON == 0 {
            return None;
        }
        let colour = |of| {
            // SAFETY: it takes a number, and gives one: a colour's channels, the red lowest.
            let [r, g, b, _] = unsafe { GetSysColor(of) }.to_le_bytes();
            Rgb { r, g, b }
        };
        Some(ContrastTheme {
            window: colour(COLOR_WINDOW),
            text: colour(COLOR_WINDOWTEXT),
            link: colour(COLOR_HOTLIGHT),
            gray: colour(COLOR_GRAYTEXT),
            highlight: colour(COLOR_HIGHLIGHT),
            highlight_text: colour(COLOR_HIGHLIGHTTEXT),
        })
    }

    pub fn follow(changed: impl Fn(Option<ContrastTheme>) + Send + 'static) {
        let mut last = None;
        let mut say = move || {
            let now = on();
            if std::mem::replace(&mut last, now) != now {
                changed(now);
            }
        };
        // Said before the first window draws.
        say();
        let _ = std::thread::Builder::new()
            .name("althar-contrast".into())
            .spawn(move || {
                let Ok(key) = windows_registry::CURRENT_USER.open(KEPT) else {
                    return;
                };
                // SAFETY: the key is open for as long as the thread runs; without an event, the call returns once a
                // value of it, or of a key under it, changed.
                while unsafe {
                    RegNotifyChangeKeyValue(
                        key.as_raw().cast(),
                        1,
                        REG_NOTIFY_CHANGE_LAST_SET,
                        std::ptr::null_mut(),
                        0,
                    )
                } == 0
                {
                    std::thread::sleep(COMES);
                    say();
                }
            });
    }
}
