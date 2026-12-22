//! `files/Media`: a picture, whole in the room there is at first and nearer as the person zooms (`PictureView`), and a
//! film or a sound (`PlayerView`).

use althar_kit::{
    css::{El, Module, el},
    foundations::picture::Picture,
    primitives::Skeleton,
};
use gpui_kit::{
    App, ElementId, Entity, InteractiveElement as _, IntoElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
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
    while at < bytes.len() {
        if bytes[at] == b'%'
            && at + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&text[at + 1..at + 3], 16)
        {
            out.push(byte);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn attribute(svg: &str, name: &str) -> Option<f32> {
    let at = svg.find(&format!("{name}=\""))? + name.len() + 2;
    let end = svg[at..].find('"')?;
    svg[at..at + end].trim_end_matches("px").parse().ok()
}

impl Drawing {
    /// What an address says, where it carries a drawing: the web reads any address; this reads the ones that carry
    /// their own.
    pub fn of(url: &str) -> Option<Drawing> {
        let body = url.strip_prefix("data:image/svg+xml,")?;
        let svg = unescaped(body);
        // A drawing that names no size of its own has the one a browser gives it.
        let width = attribute(&svg, "width").unwrap_or(300.);
        let height = attribute(&svg, "height").unwrap_or(150.);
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
        let room: Entity<(f32, f32)> =
            window.use_keyed_state((self.id.clone(), "room"), cx, |_, _| (0., 0.));
        let zoom: Entity<Option<f32>> =
            window.use_keyed_state((self.id.clone(), "zoom"), cx, |_, _| None);
        let drawing = Drawing::of(&self.url);
        let size = drawing
            .as_ref()
            .map(|drawing| (drawing.width, drawing.height));
        let scale = picture_scale(size, *room.read(cx), *zoom.read(cx));
        let zoomed = *zoom.read(cx);
        let start = size.map(|(width, height)| {
            el(&STYLES, "size")
                .tag("span")
                .text(format!("{width} × {height}"))
                .into_any_element()
        });
        let zoom_to = zoom.clone();
        let fit = zoom.clone();
        let control = Zoom::new((self.id.clone(), "zoom"), scale, move |to, window, cx| {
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
            .id((self.id.clone(), "room"))
            .element(measure);
        match drawing {
            Some(drawing) => {
                body = body.child(
                    El::new()
                        .class(&STYLES, "picture")
                        .tag("img")
                        .attr("src", self.url.clone())
                        .on(div()
                            .id((self.id.clone(), "picture"))
                            .role(Role::Image)
                            .aria_label(self.name.clone()))
                        .observed()
                        .style("width", format!("{}px", drawing.width * scale))
                        .style("height", format!("{}px", drawing.height * scale))
                        .element(Picture::new(drawing.svg)),
                );
            }
            None => {
                body = body.child(
                    el(&STYLES, "waiting").styling(
                        Skeleton::new((self.id.clone(), "waiting"))
                            .shape(althar_kit::primitives::SkeletonShape::Block),
                    ),
                );
            }
        }
        Viewed {
            start: start.into_iter().collect(),
            end: vec![control.into_any_element()],
            body: body.into_any_element(),
            tail: Vec::new(),
        }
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
