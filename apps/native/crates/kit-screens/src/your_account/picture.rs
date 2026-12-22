//! `screens/YourAccount/PersonPicture` and `PictureEdit`: the person's picture, round, and large, to change by pressing it
//! or dropping one on it.
//!
//! A picture is a `data:` address, as the cloud's is given to the window; any other isn't loaded, and shows as none.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use althar_kit::{
    css::{El, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{Align, IconButton, IconButtonSize, Menu, MenuItem, MenuTone, Pressable},
};
use base64::Engine as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, ExternalPaths, Image, ImageFormat, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, SharedString, Styled as _, StyledImage as _, Window, div, img,
    px,
};

use super::{STYLES, text};
use crate::account_door::{Press, initials_of, pressed};
use crate::whats_new::sub;

/// Hears the pictures dropped on it.
pub type OnPictureDrop = Rc<dyn Fn(&[PathBuf], &mut Window, &mut App)>;

/// The picture a `data:` address holds.
fn image_of(address: &str) -> Option<Arc<Image>> {
    let (head, body) = address.strip_prefix("data:")?.split_once(',')?;
    let kind = head.split(';').next()?;
    let format = match kind {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::Webp,
        "image/svg+xml" => ImageFormat::Svg,
        _ => return None,
    };
    let bytes = match head.ends_with(";base64") {
        true => base64::engine::general_purpose::STANDARD
            .decode(body)
            .ok()?,
        false => percent_decoded(body),
    };
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

/// `%XX` escapes undone, as a URL's text is read.
fn percent_decoded(text: &str) -> Vec<u8> {
    let (bytes, mut out, mut at) = (text.as_bytes(), Vec::with_capacity(text.len()), 0);
    let hex = |at: usize| char::from(*bytes.get(at)?).to_digit(16);
    while at < bytes.len() {
        match (bytes[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, _, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

/// The person's picture, round: their initials on the page's warm fill until they have one. `faded`, quieter, for an
/// account signed out of without choosing to: plain whose it was.
pub(super) fn person_picture(
    id: &ElementId,
    name: &str,
    picture: Option<&SharedString>,
    size: f32,
    faded: bool,
    window: &mut Window,
    cx: &mut App,
) -> El {
    type Read = (Option<SharedString>, Option<Arc<Image>>);
    // Read once for each address: a photograph's is long.
    let read = window.use_keyed_state(sub(id, "read"), cx, |_, _| Read::default());
    if read.read(cx).0.as_ref() != picture {
        let next = (picture.cloned(), picture.and_then(|one| image_of(one)));
        read.update(cx, |read, _| *read = next);
    }
    let image = read.read(cx).1.clone();
    let face = el(&STYLES, "picture")
        .when(faded, |face| face.class(&STYLES, "faded"))
        .style("width", format!("{size}px"))
        .style("height", format!("{size}px"))
        .style("font-size", format!("{}px", (size * 0.38).round()));
    match image {
        Some(image) => face.tag("img").element(
            img(image)
                .size(px(size))
                .rounded(px(size / 2.))
                .object_fit(ObjectFit::Cover),
        ),
        None => face
            .tag("span")
            .attr("aria-hidden", "true")
            .text(initials_of(name)),
    }
}

/// What changing a picture does.
#[derive(Clone)]
pub(super) struct Changes {
    /// The system's chooser.
    pub choose: Press,
    pub drop: OnPictureDrop,
    pub remove: Press,
}

/// The person's picture, large, to change: pressed, the system's chooser; a picture dropped on it, that one. Hovered,
/// focused or with one held over it, it says it can be. With a picture, the round button at its edge changes or removes it.
pub(super) fn picture_edit(
    id: &ElementId,
    name: &str,
    picture: Option<&SharedString>,
    changes: Changes,
    window: &mut Window,
    cx: &mut App,
) -> El {
    const SIZE: f32 = 80.;
    let t = text();
    let over = window.use_keyed_state(sub(id, "over"), cx, |_, _| false);
    let held = *over.read(cx);
    let has = picture.is_some();
    let press = sub(id, "press");
    let says = if has { t.change_picture } else { t.add_picture };
    let (root, pointer) = Pressable {
        on_click: Some(Rc::new(pressed(changes.choose.clone()))),
        ..Pressable::new(
            press.clone(),
            says.into(),
            forced::take(Kind::new("button")),
        )
    }
    .build(window, cx);
    let (hears, drops) = (over.clone(), over);
    let dropped = changes.drop;
    let root = root
        .on_drag_move::<ExternalPaths>(move |event, _, cx| {
            let on = event.bounds.contains(&event.event.position);
            if *hears.read(cx) != on {
                hears.update(cx, |over, cx| {
                    *over = on;
                    cx.notify();
                });
            }
        })
        .on_drop::<ExternalPaths>(move |paths, window, cx| {
            drops.update(cx, |over, _| *over = false);
            dropped(paths.paths(), window, cx);
        });
    let face = person_picture(&sub(id, "face"), name, picture, SIZE, false, window, cx);
    let edit = el(&STYLES, "pictureEdit")
        .tag("span")
        .style("width", format!("{SIZE}px"))
        .style("height", format!("{SIZE}px"))
        .child(
            el(&STYLES, "picturePress")
                .tag("button")
                .when(held, |press| press.class(&STYLES, "pictureOver"))
                .id(press)
                .pointer(pointer)
                .on(root)
                .finish(|press| press.observe().into_any_element())
                .child(face)
                .child(
                    el(&STYLES, "pictureVeil")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .element(Icon::new(IconName::Image).size(16.))
                        .child(
                            El::new()
                                .tag("span")
                                .text(if has { t.change } else { t.add }),
                        ),
                ),
        );
    if !has {
        return edit;
    }
    let (choose, remove) = (changes.choose, changes.remove);
    let badge = IconButton::new(sub(id, "badge"), IconName::Pencil, t.picture_menu.clone())
        .size(IconButtonSize::Small);
    let menu = Menu::new(sub(id, "menu"), badge, t.picture_menu)
        .align(Align::Start)
        .child(
            MenuItem::new(t.choose_picture)
                .icon(IconName::Image)
                .on_select(move |_, window, cx| choose(window, cx)),
        )
        .child(
            MenuItem::new(t.remove_picture)
                .tone(MenuTone::Danger)
                .quiet(true)
                .on_select(move |_, window, cx| remove(window, cx)),
        );
    // The badge's place and its ground are the span's round it, which the menu's button fills.
    edit.child(
        el(&STYLES, "pictureBadge")
            .tag("span")
            .element(div().child(menu)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_read_from_its_data_address_alone() {
        let png = image_of("data:image/png;base64,iVBORw0KGgo=").expect("a PNG's bytes");
        assert_eq!(png.format(), ImageFormat::Png);
        let svg = image_of("data:image/svg+xml;utf8,%3Csvg%2F%3E").expect("an SVG's text");
        assert_eq!(svg.bytes(), b"<svg/>");
        assert!(image_of("https://example.com/me.png").is_none());
        assert!(image_of("data:text/html,hello").is_none());
        assert!(image_of("data:image/png;base64,***").is_none());
    }
}
