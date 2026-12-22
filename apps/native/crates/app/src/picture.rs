//! What a window shows, as a picture: what a report of a problem goes with (`reports.ts`, `capturePage`). A Mac's renderer
//! draws the frame again and reads it back; Windows and X11 are asked for the window's own pixels. None where the system
//! gives none: Wayland gives an app no picture of its window without asking the person, and X11 with nothing compositing
//! the screen would give what lies over the window with it, another app's words among it.

use gpui_kit::{AnyWindowHandle, AsyncApp};
use image::RgbaImage;

/// What `window` shows now.
#[cfg(target_os = "macos")]
pub async fn of(window: AnyWindowHandle, cx: &mut AsyncApp) -> Option<RgbaImage> {
    let taken = window.update(cx, |_, window, _| window.render_to_image());
    match taken.ok()? {
        Ok(picture) => Some(picture),
        Err(error) => {
            eprintln!("The window's picture couldn't be read back: {error}");
            None
        }
    }
}

/// What `window` shows now, asked of the system off the window's thread: it answers what the system asks it for this.
#[cfg(any(target_os = "linux", windows))]
pub async fn of(window: AnyWindowHandle, cx: &mut AsyncApp) -> Option<RgbaImage> {
    let handle = window.update(cx, |_, window, _| system::handle(window));
    let handle = handle.ok()??;
    let taken = cx
        .background_executor()
        .spawn(async move { system::picture(handle) });
    match taken.await {
        Ok(picture) => picture,
        Err(error) => {
            eprintln!("The window's picture couldn't be taken: {error}");
            None
        }
    }
}

/// What `window` shows now, for a spec: read off the display whether or not something composites it, as the specs'
/// Xvfb has nothing over the app's window.
#[cfg(all(feature = "test-hooks", target_os = "linux"))]
pub async fn on_screen(window: AnyWindowHandle, cx: &mut AsyncApp) -> Option<RgbaImage> {
    let handle = window.update(cx, |_, window, _| system::handle(window));
    let handle = handle.ok()??;
    let taken = cx
        .background_executor()
        .spawn(async move { system::pixels(handle, false) });
    taken.await.ok().flatten()
}

#[cfg(all(feature = "test-hooks", not(target_os = "linux")))]
pub use of as on_screen;

/// The system's pixels, blue first and a byte unused, as a picture's.
#[cfg(any(target_os = "linux", windows, test))]
fn picture(width: u32, height: u32, mut pixels: Vec<u8>) -> Option<RgbaImage> {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    RgbaImage::from_raw(width, height, pixels)
}

#[cfg(target_os = "linux")]
mod system {
    use gpui_kit::Window;
    use image::RgbaImage;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat, ImageOrder};

    pub fn handle(window: &Window) -> Option<u32> {
        match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Xcb(handle)) => Some(handle.window.get()),
            _ => None,
        }
    }

    pub fn picture(
        window: u32,
    ) -> Result<Option<RgbaImage>, Box<dyn std::error::Error + Send + Sync>> {
        pixels(window, true)
    }

    /// The window's pixels; none where `composited_only` and nothing composites the screen.
    pub fn pixels(
        window: u32,
        composited_only: bool,
    ) -> Result<Option<RgbaImage>, Box<dyn std::error::Error + Send + Sync>> {
        let (connection, screen) = x11rb::connect(None)?;
        let compositor = connection
            .intern_atom(false, format!("_NET_WM_CM_S{screen}").as_bytes())?
            .reply()?
            .atom;
        let owner = connection.get_selection_owner(compositor)?.reply()?.owner;
        // Each window has pixels of its own only where a compositor keeps them.
        if (composited_only && owner == x11rb::NONE)
            || connection.setup().image_byte_order != ImageOrder::LSB_FIRST
        {
            return Ok(None);
        }
        let size = connection.get_geometry(window)?.reply()?;
        let taken = connection
            .get_image(
                ImageFormat::Z_PIXMAP,
                window,
                0,
                0,
                size.width,
                size.height,
                !0,
            )?
            .reply()?;
        if !matches!(taken.depth, 24 | 32) {
            return Ok(None);
        }
        Ok(super::picture(
            size.width.into(),
            size.height.into(),
            taken.data,
        ))
    }
}

#[cfg(windows)]
mod system {
    use std::io::Error;
    use std::ptr::null_mut;

    use gpui_kit::Window;
    use image::RgbaImage;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, SelectObject,
    };
    use windows_sys::Win32::Storage::Xps::{PW_CLIENTONLY, PrintWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, PW_RENDERFULLCONTENT};

    /// The window's handle, as a number that crosses threads.
    pub fn handle(window: &Window) -> Option<isize> {
        match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => Some(handle.hwnd.get()),
            _ => None,
        }
    }

    pub fn picture(window: isize) -> Result<Option<RgbaImage>, Error> {
        let window = window as HWND;
        let mut rect = RECT::default();
        // SAFETY: `rect` is written whole; a window gone since fails the call.
        if unsafe { GetClientRect(window, &mut rect) } == 0 {
            return Err(Error::last_os_error());
        }
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        if width <= 0 || height <= 0 {
            // Put away: it shows nothing.
            return Ok(None);
        }
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Top row first.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        };
        let info = BITMAPINFO {
            bmiHeader: header,
            ..Default::default()
        };
        // SAFETY: the device context and the bitmap are this thread's own, let go of below; the bitmap's bytes are
        // `width * height * 4`, four a pixel with no padding, and are read only once GDI is done with them.
        unsafe {
            let device = CreateCompatibleDC(null_mut());
            if device.is_null() {
                return Err(Error::last_os_error());
            }
            let mut bytes = null_mut();
            let bitmap = CreateDIBSection(device, &info, DIB_RGB_COLORS, &mut bytes, null_mut(), 0);
            if bitmap.is_null() || bytes.is_null() {
                let error = Error::last_os_error();
                DeleteDC(device);
                return Err(error);
            }
            let before = SelectObject(device, bitmap);
            // With what the compositor has of it, which is all of a window drawn by Direct3D.
            let taken = PrintWindow(window, device, PW_CLIENTONLY | PW_RENDERFULLCONTENT) != 0;
            let error = Error::last_os_error();
            GdiFlush();
            let pixels = taken.then(|| {
                let length = width as usize * height as usize * 4;
                std::slice::from_raw_parts(bytes.cast_const().cast::<u8>(), length).to_vec()
            });
            SelectObject(device, before);
            DeleteObject(bitmap);
            DeleteDC(device);
            match pixels {
                Some(pixels) => Ok(super::picture(width as u32, height as u32, pixels)),
                None => Err(error),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_systems_pixels_are_turned_round_and_see_through_nothing() {
        let picture = super::picture(2, 1, vec![1, 2, 3, 0, 4, 5, 6, 9]).unwrap();
        assert_eq!(picture.into_raw(), [3, 2, 1, 255, 6, 5, 4, 255]);
        assert!(super::picture(2, 2, vec![0; 4]).is_none());
    }
}
