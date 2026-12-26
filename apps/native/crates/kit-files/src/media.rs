//! `files/Media`: a picture, whole in the room there is at first and nearer as the person zooms (`PictureView`), and a
//! film or a sound (`PlayerView`).

use std::sync::Arc;

use althar_kit::{
    css::{El, Module, el},
    foundations::picture::Picture,
    primitives::{Problem, Skeleton},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, Image, ImageFormat, InteractiveElement as _,
    IntoElement as _, ObjectFit, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, canvas, div, img, prelude::FluentBuilder as _,
};

use crate::bar::{Viewed, Zoom};

static STYLES: Module = Module::new("files/Media/Media.module.css");

/// A picture the kit can draw: an SVG document in an address of its own (`data:image/svg+xml,…`), and its size.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub svg: String,
    pub width: f32,
    pub height: f32,
}

fn unescaped(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    let hex = |at: usize| (*bytes.get(at)? as char).to_digit(16);
    while at < bytes.len() {
        if bytes[at] == b'%'
            && let (Some(high), Some(low)) = (hex(at + 1), hex(at + 2))
        {
            out.push((high * 16 + low) as u8);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The size a drawing says on its root; one that names none of its own has the one a browser gives it.
fn size_of(svg: &str) -> (f32, f32) {
    let root = svg.find("<svg").map_or("", |at| &svg[at + 4..]);
    let root = &root[..root.find('>').unwrap_or(root.len())];
    let attribute = |name: &str| -> Option<f32> {
        root.match_indices(name).find_map(|(at, _)| {
            let after = root[at + name.len()..].trim_start().strip_prefix('=')?;
            let mut rest = after.trim_start().chars();
            let quote = rest.next().filter(|quote| matches!(quote, '"' | '\''))?;
            let own = root[..at].ends_with(char::is_whitespace);
            let value = rest.as_str().split(quote).next().filter(|_| own)?;
            value.trim().trim_end_matches("px").parse().ok()
        })
    };
    (
        attribute("width").unwrap_or(300.),
        attribute("height").unwrap_or(150.),
    )
}

impl Drawing {
    /// What an address says, where it carries a drawing: the web reads any address; this reads the ones that carry
    /// their own.
    pub fn of(url: &str) -> Option<Drawing> {
        let body = url.strip_prefix("data:image/svg+xml,")?;
        let svg = unescaped(body);
        let (width, height) = size_of(&svg);
        Some(Drawing { svg, width, height })
    }
}

/// How a picture is shown: whole in the room, or at the scale the person chose.
pub fn picture_scale(size: Option<(f32, f32)>, room: (f32, f32), zoom: Option<f32>) -> f32 {
    let fit = match size {
        Some((width, height)) if room.0 > 0. => 1_f32
            .min((room.0 - 40.) / width)
            .min((room.1 - 40.) / height),
        _ => 1.,
    };
    zoom.unwrap_or_else(|| fit.max(0.01))
}

/// A picture, whole in the room there is at first, and nearer as the person zooms.
pub struct PictureView {
    pub id: ElementId,
    pub url: String,
    pub name: String,
}

impl PictureView {
    pub fn view(self, window: &mut Window, cx: &mut App) -> Viewed {
        let drawing = Drawing::of(&self.url);
        let size = drawing
            .as_ref()
            .map(|drawing| (drawing.width, drawing.height));
        let waiting = el(&STYLES, "waiting").styling(
            Skeleton::new((self.id.clone(), "waiting"))
                .shape(althar_kit::primitives::SkeletonShape::Block),
        );
        let drawn = drawing.map(|drawing| Picture::new(drawing.svg).image().into_any_element());
        framed(
            self.id,
            self.name,
            Some(self.url),
            size,
            drawn,
            waiting,
            window,
            cx,
        )
    }
}

/// A picture the host has read, as [`PictureView`] shows one by its address.
pub struct ImageView {
    pub id: ElementId,
    pub image: Arc<Image>,
    pub name: String,
}

impl ImageView {
    pub fn view(self, window: &mut Window, cx: &mut App) -> Viewed {
        let size = match self.image.format() {
            // A drawing is decoded at a size of the engine's choosing: its own is what it says.
            ImageFormat::Svg => {
                let shown = self.image.clone().use_render_image(window, cx);
                shown.map(|_| size_of(&String::from_utf8_lossy(self.image.bytes())))
            }
            _ => self
                .image
                .clone()
                .use_render_image(window, cx)
                .map(|shown| {
                    let size = shown.size(0);
                    (size.width.0 as f32, size.height.0 as f32)
                }),
        };
        let shown = |fit| img(self.image.clone()).size_full().object_fit(fit);
        let waiting = (self.id.clone(), "waiting");
        // Until its size is known it is being read, or it doesn't read as a picture.
        let read = El::new()
            .on(div().id((self.id.clone(), "read")).size_full())
            .element(
                shown(ObjectFit::ScaleDown)
                    .with_fallback(|| {
                        let said = words().kit.files.file_viewer.trouble.damaged;
                        Problem::new("damaged", SharedString::from(said)).into_any_element()
                    })
                    .with_loading(move || {
                        el(&STYLES, "waiting")
                            .styling(
                                Skeleton::new(waiting.clone())
                                    .shape(althar_kit::primitives::SkeletonShape::Block),
                            )
                            .into_any_element()
                    }),
            );
        let drawn = shown(ObjectFit::Fill).into_any_element();
        framed(
            self.id,
            self.name,
            None,
            size,
            Some(drawn),
            read,
            window,
            cx,
        )
    }
}

/// A picture in its room: its size and its zoom for the bar, and `waiting` in its place until its size is known.
#[allow(clippy::too_many_arguments)]
fn framed(
    id: ElementId,
    name: String,
    src: Option<String>,
    size: Option<(f32, f32)>,
    drawn: Option<AnyElement>,
    waiting: El,
    window: &mut Window,
    cx: &mut App,
) -> Viewed {
    let room: Entity<(f32, f32)> =
        window.use_keyed_state((id.clone(), "room"), cx, |_, _| (0., 0.));
    let zoom: Entity<Option<f32>> = window.use_keyed_state((id.clone(), "zoom"), cx, |_, _| None);
    let scale = picture_scale(size, *room.read(cx), *zoom.read(cx));
    let zoomed = *zoom.read(cx);
    let start = size.map(|(width, height)| {
        el(&STYLES, "size")
            .tag("span")
            .observed()
            .text(format!("{width} × {height}"))
            .into_any_element()
    });
    let zoom_to = zoom.clone();
    let fit = zoom.clone();
    let control = Zoom::new((id.clone(), "zoom"), scale, move |to, window, cx| {
        zoom_to.update(cx, |zoom, _| *zoom = Some(to));
        window.refresh();
    })
    .fit(zoomed.is_none(), move |window, cx| {
        fit.update(cx, |zoom, _| *zoom = None);
        window.refresh();
    });
    let measure = {
        let room = room.clone();
        canvas(
            move |bounds, _, cx| {
                let now = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                if *room.read(cx) != now {
                    room.update(cx, |room, _| *room = now);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    };
    let mut body = el(&STYLES, "room")
        .id((id.clone(), "room"))
        .element(measure);
    body = match size.zip(drawn) {
        Some(((width, height), drawn)) => body.child(
            El::new()
                .class(&STYLES, "picture")
                .tag("img")
                .when_some(src, |picture, src| picture.attr("src", src))
                .on(div().id((id, "picture")).role(Role::Image).aria_label(name))
                .observed()
                .style("width", format!("{}px", width * scale))
                .style("height", format!("{}px", height * scale))
                .element(drawn),
        ),
        None => body.child(waiting),
    };
    Viewed {
        start: start.into_iter().collect(),
        end: vec![control.into_any_element()],
        body: body.into_any_element(),
        tail: Vec::new(),
    }
}

/// A film or a sound: it plays where the host has a player for it, and is there, named, where it has none.
pub struct PlayerView {
    pub id: ElementId,
    pub video: bool,
    pub name: String,
}

impl PlayerView {
    pub fn view(self) -> Viewed {
        let kind = if self.video { "video" } else { "audio" };
        Viewed {
            start: Vec::new(),
            end: Vec::new(),
            tail: Vec::new(),
            body: el(&STYLES, "room")
                .attr("data-kind", kind)
                .on(div()
                    .id((self.id, "player"))
                    .role(Role::Group)
                    .aria_label(self.name))
                .observed()
                .into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::unescaped;

    #[test]
    fn a_percent_before_a_letter_of_several_bytes_is_itself() {
        assert_eq!(unescaped("50%aé%20%é%3C%"), "50%aé %é<%");
    }
}
