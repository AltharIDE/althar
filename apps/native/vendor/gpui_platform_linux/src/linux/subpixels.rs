//! Whether text is smoothed by the screen's red, green and blue, as the person's system says, and which way they lie.
//!
//! As Chromium has it on Linux: what the desktop says (`Xft.rgba`), else what fontconfig comes to, and grey where neither
//! names an order. Most systems name none, as their screens are dense or lie either way.

use std::{
    ffi::{CStr, c_char, c_int, c_void},
    sync::OnceLock,
};

/// Which way a pixel's colours lie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Subpixels {
    Rgb,
    Bgr,
}

impl Subpixels {
    /// What `said` (`Xft.rgba`) comes to, or fontconfig where the desktop says nothing.
    pub(crate) fn said(said: Option<&str>) -> Option<Self> {
        match said.map(str::trim) {
            Some(order) if order.eq_ignore_ascii_case("rgb") => Some(Self::Rgb),
            Some(order) if order.eq_ignore_ascii_case("bgr") => Some(Self::Bgr),
            // `none`, or one above another, which GPUI doesn't draw.
            Some(order) if !order.is_empty() => None,
            _ => Self::of_fontconfig(),
        }
    }

    /// What fontconfig says of the default font, asked once.
    pub(crate) fn of_fontconfig() -> Option<Self> {
        static ORDER: OnceLock<Option<Subpixels>> = OnceLock::new();
        *ORDER.get_or_init(|| match fontconfig_rgba()? {
            1 => Some(Self::Rgb),
            2 => Some(Self::Bgr),
            _ => None,
        })
    }
}

/// `rgba` of the font fontconfig matches where none is asked for: 0 where it isn't known, 1 and 2 across, 3 and 4 down, 5
/// for none. `None` where the system has no fontconfig. It is opened as it is asked, so nothing links to it.
fn fontconfig_rgba() -> Option<c_int> {
    type Pattern = *mut c_void;

    fn symbol(library: *mut c_void, name: &CStr) -> Option<*mut c_void> {
        // SAFETY: `library` is an open one, and `name` ends in a nul.
        let found = unsafe { libc::dlsym(library, name.as_ptr()) };
        (!found.is_null()).then_some(found)
    }

    // SAFETY: fontconfig's own library, which may be opened from any thread, and stays open.
    let library = unsafe { libc::dlopen(c"libfontconfig.so.1".as_ptr(), libc::RTLD_LAZY) };
    if library.is_null() {
        return None;
    }
    // SAFETY: each is the function of that name as `fontconfig.h` declares it, called as it says: a pattern made here is
    // destroyed here, and a null configuration is the current one.
    unsafe {
        let create: unsafe extern "C" fn() -> Pattern =
            std::mem::transmute(symbol(library, c"FcPatternCreate")?);
        let substitute: unsafe extern "C" fn(*mut c_void, Pattern, c_int) -> c_int =
            std::mem::transmute(symbol(library, c"FcConfigSubstitute")?);
        let default: unsafe extern "C" fn(Pattern) =
            std::mem::transmute(symbol(library, c"FcDefaultSubstitute")?);
        let matched: unsafe extern "C" fn(*mut c_void, Pattern, *mut c_int) -> Pattern =
            std::mem::transmute(symbol(library, c"FcFontMatch")?);
        let integer: unsafe extern "C" fn(Pattern, *const c_char, c_int, *mut c_int) -> c_int =
            std::mem::transmute(symbol(library, c"FcPatternGetInteger")?);
        let destroy: unsafe extern "C" fn(Pattern) =
            std::mem::transmute(symbol(library, c"FcPatternDestroy")?);

        let asked = create();
        if asked.is_null() {
            return None;
        }
        substitute(std::ptr::null_mut(), asked, 0);
        default(asked);
        let mut result = 0;
        let font = matched(std::ptr::null_mut(), asked, &mut result);
        destroy(asked);
        if font.is_null() {
            return None;
        }
        let mut rgba = 0;
        let found = integer(font, c"rgba".as_ptr(), 0, &mut rgba) == 0;
        destroy(font);
        found.then_some(rgba)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_s_word_goes_before_fontconfig_s() {
        assert_eq!(Subpixels::said(Some("rgb")), Some(Subpixels::Rgb));
        assert_eq!(Subpixels::said(Some("BGR")), Some(Subpixels::Bgr));
        assert_eq!(Subpixels::said(Some("none")), None);
        assert_eq!(Subpixels::said(Some("vrgb")), None);
        assert_eq!(Subpixels::said(None), Subpixels::of_fontconfig());
        assert_eq!(Subpixels::said(Some("")), Subpixels::of_fontconfig());
    }
}
