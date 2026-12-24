//! A window's own icon (xdg-toplevel-icon), for a desktop that draws a program with no desktop entry otherwise with none.

use std::ffi::CString;
use std::fs::File;
use std::io::Write as _;
use std::os::fd::{AsFd as _, FromRawFd as _};

use image::RgbaImage;
use wayland_client::protocol::wl_shm;
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;

use super::client::Globals;

/// The picture as Wayland's Argb8888 has it: little-endian, its colours multiplied by how opaque they are.
fn premultiplied(picture: &RgbaImage) -> Vec<u8> {
    (picture.pixels())
        .flat_map(|pixel| {
            let [red, green, blue, alpha] = pixel.0;
            let by = |colour: u8| ((u16::from(colour) * u16::from(alpha) + 127) / 255) as u8;
            [by(blue), by(green), by(red), alpha]
        })
        .collect()
}

/// A file of memory alone holding `bytes`.
fn in_memory(bytes: &[u8]) -> std::io::Result<File> {
    let name = CString::new("window-icon")?;
    let fd = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut file = unsafe { File::from_raw_fd(fd) };
    file.write_all(bytes)?;
    Ok(file)
}

/// Gives the window its icon, where the compositor takes one: only a square, by the protocol.
pub(super) fn wear(globals: &Globals, toplevel: &XdgToplevel, picture: &RgbaImage) {
    let Some(manager) = &globals.icon_manager else {
        return;
    };
    let side = picture.width() as i32;
    if side == 0 || picture.height() != picture.width() {
        return;
    }
    let bytes = premultiplied(picture);
    let file = match in_memory(&bytes) {
        Ok(file) => file,
        Err(error) => return log::warn!("The window's icon has no memory: {error}"),
    };
    let pool = (globals.shm).create_pool(file.as_fd(), bytes.len() as i32, &globals.qh, ());
    let format = wl_shm::Format::Argb8888;
    let buffer = pool.create_buffer(0, side, side, side * 4, format, &globals.qh, ());
    let icon = manager.create_icon(&globals.qh, ());
    icon.add_buffer(&buffer, 1);
    manager.set_icon(toplevel, Some(&icon));
    // The compositor keeps what it was given; the icon goes before the buffer it is made of.
    icon.destroy();
    buffer.destroy();
    pool.destroy();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_given_with_its_colours_multiplied_and_the_blue_first() {
        let picture = RgbaImage::from_raw(2, 1, vec![255, 128, 0, 255, 200, 100, 50, 128]);
        assert_eq!(
            premultiplied(&picture.unwrap()),
            [0, 128, 255, 255, 25, 50, 100, 128]
        );
    }
}
