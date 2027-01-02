//! `background-image`: gradients of every kind CSS writes, laid over each other, each with its place, its size and
//! how it repeats. GPUI fills a box with one gradient between two colours; these are worked out pixel by pixel here
//! ([`Layer::at`]) and painted as a picture (`css::gradient`), so every platform draws the same.

use std::hash::{Hash, Hasher};

use gpui_kit::Hsla;

use super::{Reading, Term, colour_of, expand, fade::Place, terms};
use crate::control::Premultiplied;

/// One layer of a background: a gradient, and where its tiles go.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub image: Gradient,
    pub place: [Place; 2],
    /// How large a tile is, across and down: the box's own size where it says nothing (`auto`).
    pub size: [Option<Place>; 2],
    pub repeat: [bool; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub line: Line,
    pub repeating: bool,
    /// Its colours in order, and where each is along the line; one with no place is spread between its neighbours.
    pub stops: Vec<(Hsla, Option<Place>)>,
}

/// What a gradient's colours run along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Line {
    /// Along an angle, in degrees clockwise from upwards.
    Angle(f32),
    /// Towards a corner: right or left, and down or up, each 1 or -1.
    Corner(f32, f32),
    /// Out from a centre, to an edge or a corner or as far as it says.
    Radial {
        circle: bool,
        extent: Extent,
        centre: [Place; 2],
    },
    /// Round a centre, from an angle in degrees.
    Conic { from: f32, centre: [Place; 2] },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Extent {
    ClosestSide,
    FarthestSide,
    ClosestCorner,
    FarthestCorner,
    Radii(Place, Place),
}

const MIDDLE: Place = Place::share(0.5);

fn word(term: &Term) -> Option<&str> {
    match term {
        Term::Ident(word) => Some(word),
        _ => None,
    }
}

/// A token's gradient, over the whole box.
pub fn of_token(gradient: &althar_tokens::Gradient) -> Layer {
    let stop = |stop: &althar_tokens::GradientStop| {
        (
            crate::theme::colour(stop.colour),
            Some(Place::share(stop.at)),
        )
    };
    Layer {
        image: Gradient {
            line: Line::Angle(gradient.angle),
            repeating: false,
            stops: vec![stop(&gradient.from), stop(&gradient.to)],
        },
        place: [Place::START; 2],
        size: [None; 2],
        repeat: [true; 2],
    }
}

/// An angle in degrees.
fn angle(term: &Term) -> Option<f32> {
    match term {
        Term::Number(zero) if *zero == 0. => Some(0.),
        Term::Dimension(size, unit) => Some(match unit.as_str() {
            "deg" => *size,
            "turn" => size * 360.,
            "rad" => size.to_degrees(),
            "grad" => size * 0.9,
            _ => return None,
        }),
        _ => None,
    }
}

/// `50% 30%`, `left`, `top 4px`: a place across and one down.
fn place(terms: &[Term], reading: &Reading) -> Option<[Place; 2]> {
    let side = |term: &Term| {
        Some(match word(term) {
            Some("left" | "top") => Place::START,
            Some("right" | "bottom") => Place::END,
            Some("center") => MIDDLE,
            Some(_) => return None,
            None => Place::read(term, reading)?,
        })
    };
    let down = |term: &Term| matches!(word(term), Some("top" | "bottom"));
    let across = |term: &Term| matches!(word(term), Some("left" | "right"));
    match terms {
        [one] if down(one) => Some([MIDDLE, side(one)?]),
        [one] => Some([side(one)?, MIDDLE]),
        [y, x] if down(y) || across(x) => Some([side(x)?, side(y)?]),
        [x, y] => Some([side(x)?, side(y)?]),
        _ => None,
    }
}

fn radial(terms: &[Term], reading: &Reading) -> Option<Line> {
    let (shape, at) = match terms.iter().position(|term| word(term) == Some("at")) {
        Some(at) => (&terms[..at], place(&terms[at + 1..], reading)?),
        None => (terms, [MIDDLE, MIDDLE]),
    };
    let (mut circle, mut extent, mut radii) = (None, Extent::FarthestCorner, Vec::new());
    for term in shape {
        match word(term) {
            Some("circle") => circle = Some(true),
            Some("ellipse") => circle = Some(false),
            Some("closest-side") => extent = Extent::ClosestSide,
            Some("farthest-side") => extent = Extent::FarthestSide,
            Some("closest-corner") => extent = Extent::ClosestCorner,
            Some("farthest-corner") => extent = Extent::FarthestCorner,
            Some(_) => return None,
            None => radii.push(Place::read(term, reading)?),
        }
    }
    match radii.as_slice() {
        [] => {}
        [radius] => {
            circle = Some(true);
            extent = Extent::Radii(*radius, *radius);
        }
        [across, down] => extent = Extent::Radii(*across, *down),
        _ => return None,
    }
    Some(Line::Radial {
        circle: circle.unwrap_or(false),
        extent,
        centre: at,
    })
}

fn conic(terms: &[Term], reading: &Reading) -> Option<Line> {
    let (turn, centre) = match terms.iter().position(|term| word(term) == Some("at")) {
        Some(at) => (&terms[..at], place(&terms[at + 1..], reading)?),
        None => (terms, [MIDDLE, MIDDLE]),
    };
    let from = match turn {
        [] => 0.,
        [from, by] if word(from) == Some("from") => angle(by)?,
        _ => return None,
    };
    Some(Line::Conic { from, centre })
}

fn linear(terms: &[Term]) -> Option<Line> {
    let side = |term: &Term| {
        Some(match word(term)? {
            "right" => (1., 0.),
            "left" => (-1., 0.),
            "bottom" => (0., 1.),
            "top" => (0., -1.),
            _ => return None,
        })
    };
    match terms {
        [to, one] if word(to) == Some("to") => Some(Line::Angle(match side(one)? {
            (1., _) => 90.,
            (-1., _) => 270.,
            (_, 1.) => 180.,
            _ => 0.,
        })),
        [to, one, two] if word(to) == Some("to") => {
            let (one, two) = (side(one)?, side(two)?);
            Some(Line::Corner(one.0 + two.0, one.1 + two.1))
        }
        [one] => angle(one).map(Line::Angle),
        _ => None,
    }
}

impl Gradient {
    /// `linear-gradient(…)` and the others, plain or repeating.
    fn read(term: &Term, reading: &Reading) -> Option<Gradient> {
        let Term::Function(name, inner) = term else {
            return None;
        };
        let (kind, repeating) = match name.strip_prefix("repeating-") {
            Some(kind) => (kind, true),
            None => (name.as_str(), false),
        };
        if !matches!(
            kind,
            "linear-gradient" | "radial-gradient" | "conic-gradient"
        ) {
            return None;
        }
        let inner = expand(terms(inner), reading, 0)?;
        let mut parts: Vec<&[Term]> = inner.split(|term| *term == Term::Comma).collect();
        // The first part says the line unless it is a colour already.
        let first = *parts.first()?;
        let line = match first.first().and_then(|term| colour_of(term, reading)) {
            Some(_) => None,
            None => {
                parts.remove(0);
                Some(first)
            }
        };
        let line = match kind {
            "linear-gradient" => line.map_or(Some(Line::Angle(180.)), linear)?,
            "radial-gradient" => radial(line.unwrap_or_default(), reading)?,
            _ => conic(line.unwrap_or_default(), reading)?,
        };
        let turning = matches!(line, Line::Conic { .. });
        let mut stops = Vec::new();
        for part in parts {
            let (ink, places) = part.split_first()?;
            let ink = colour_of(ink, reading)?;
            if places.is_empty() {
                stops.push((ink, None));
            }
            for place in places {
                let place = match (turning, angle(place)) {
                    (true, Some(degrees)) => Place::share(degrees / 360.),
                    _ => Place::read(place, reading)?,
                };
                stops.push((ink, Some(place)));
            }
        }
        (stops.len() > 1).then_some(Gradient {
            line,
            repeating,
            stops,
        })
    }

    /// The gradient over a tile of `size` px, ready to be asked for its colour at a point.
    fn over(&self, size: [f32; 2], em: f32) -> Laid {
        let [width, height] = size;
        let centre = |at: [Place; 2]| [at[0].of(width, em) * width, at[1].of(height, em) * height];
        let (shape, length) = match self.line {
            Line::Angle(degrees) => {
                let (sin, cos) = degrees.to_radians().sin_cos();
                let length = (width * sin).abs() + (height * cos).abs();
                (Shape::Along([sin, -cos], [width / 2., height / 2.]), length)
            }
            Line::Corner(x, y) => {
                // The line across the middle joins the two corners beside it.
                let (dx, dy) = (x * height, y * width);
                let long = dx.hypot(dy).max(f32::EPSILON);
                let (dx, dy) = (dx / long, dy / long);
                let length = (width * dx).abs() + (height * dy).abs();
                (Shape::Along([dx, dy], [width / 2., height / 2.]), length)
            }
            Line::Radial {
                circle,
                extent,
                centre: at,
            } => {
                let at = centre(at);
                let near = [
                    at[0].abs().min((width - at[0]).abs()),
                    at[1].abs().min((height - at[1]).abs()),
                ];
                let far = [
                    at[0].abs().max((width - at[0]).abs()),
                    at[1].abs().max((height - at[1]).abs()),
                ];
                let to_corner = |side: [f32; 2]| match circle {
                    true => [side[0].hypot(side[1]); 2],
                    false => side.map(|side| side * std::f32::consts::SQRT_2),
                };
                let radii = match extent {
                    Extent::ClosestSide if circle => [near[0].min(near[1]); 2],
                    Extent::FarthestSide if circle => [far[0].max(far[1]); 2],
                    Extent::ClosestSide => near,
                    Extent::FarthestSide => far,
                    Extent::ClosestCorner => to_corner(near),
                    Extent::FarthestCorner => to_corner(far),
                    Extent::Radii(across, down) => [
                        across.of(width, em) * width,
                        down.of(if circle { width } else { height }, em)
                            * if circle { width } else { height },
                    ],
                };
                let radii = radii.map(|radius| radius.max(1e-4));
                (Shape::Out(at, radii), radii[0])
            }
            Line::Conic { from, centre: at } => (Shape::Round(centre(at), from / 360.), 1.),
        };
        Laid {
            shape,
            length: length.max(f32::EPSILON),
            repeating: self.repeating,
            stops: self.placed(length, em),
        }
    }

    /// Its stops as shares of the line, none before the one ahead of it.
    fn placed(&self, length: f32, em: f32) -> Vec<(f32, [f32; 4])> {
        let last = self.stops.len() - 1;
        let mut places: Vec<Option<f32>> = Vec::with_capacity(self.stops.len());
        let mut furthest = f32::MIN;
        for (at, (_, place)) in self.stops.iter().enumerate() {
            let place = match place {
                Some(place) => Some(place.of(length, em)),
                None if at == 0 => Some(0.),
                None if at == last => Some(1.),
                None => None,
            };
            places.push(place.map(|place| {
                furthest = furthest.max(place);
                furthest
            }));
        }
        let mut laid = Vec::with_capacity(places.len());
        for (at, (ink, _)) in self.stops.iter().enumerate() {
            let place = places[at].unwrap_or_else(|| {
                let before = places[..at].iter().rposition(Option::is_some).unwrap_or(0);
                let after = at + places[at..].iter().position(Option::is_some).unwrap_or(0);
                let (from, to) = (places[before].unwrap_or(0.), places[after].unwrap_or(1.));
                from + (to - from) * (at - before) as f32 / (after - before).max(1) as f32
            });
            laid.push((place, Premultiplied::from(*ink).0));
        }
        laid
    }
}

enum Shape {
    /// Along a direction, from the middle.
    Along([f32; 2], [f32; 2]),
    /// Out from a centre, at these radii.
    Out([f32; 2], [f32; 2]),
    /// Round a centre, from a share of a turn.
    Round([f32; 2], f32),
}

struct Laid {
    shape: Shape,
    length: f32,
    repeating: bool,
    stops: Vec<(f32, [f32; 4])>,
}

impl Laid {
    /// The colour at a point of the tile, its channels times its alpha.
    fn at(&self, [x, y]: [f32; 2]) -> [f32; 4] {
        let mut along = match self.shape {
            Shape::Along([dx, dy], [cx, cy]) => ((x - cx) * dx + (y - cy) * dy) / self.length + 0.5,
            Shape::Out([cx, cy], [rx, ry]) => ((x - cx) / rx).hypot((y - cy) / ry),
            Shape::Round([cx, cy], from) => {
                let turn = (x - cx).atan2(cy - y) / std::f32::consts::TAU;
                (turn - from).rem_euclid(1.)
            }
        };
        let (first, last) = (self.stops[0], self.stops[self.stops.len() - 1]);
        if self.repeating {
            let period = last.0 - first.0;
            if period <= 0. {
                return last.1;
            }
            along = first.0 + (along - first.0).rem_euclid(period);
        }
        let next = self.stops.partition_point(|(place, _)| *place <= along);
        if next == 0 {
            return first.1;
        }
        let Some((to, two)) = self.stops.get(next) else {
            return last.1;
        };
        let (from, one) = self.stops[next - 1];
        let part = (along - from) / (to - from);
        std::array::from_fn(|channel| one[channel] + (two[channel] - one[channel]) * part)
    }
}

/// A layer laid over a box: its gradient over one tile, and where the tiles are.
struct Tiled {
    image: Laid,
    tile: [f32; 2],
    place: [f32; 2],
    repeat: [bool; 2],
    /// Whether it says how long it is each way, or is the box's own size.
    sized: [bool; 2],
}

impl Tiled {
    /// Its colour at a point of the box, where one of its tiles is there.
    fn at(&self, point: [f32; 2]) -> Option<[f32; 4]> {
        let mut inside = true;
        let within = std::array::from_fn(|axis| {
            let (at, tile) = (point[axis] - self.place[axis], self.tile[axis]);
            match self.repeat[axis] && tile > 0. {
                true => at.rem_euclid(tile),
                false => {
                    inside &= at >= 0. && at < tile;
                    at
                }
            }
        });
        inside.then(|| self.image.at(within))
    }

    /// Its colour in the device pixel round `point`. A tile that isn't repeated starts on the whole pixel it is placed
    /// nearest and is as long as it is, cut at its length in whole ones: a line 1px thick is one pixel at a scale of 1.25,
    /// and one and a half at 1.5, as Chromium draws it. `border` is how far the box is in, where its pixels are counted from.
    fn shade(&self, point: [f32; 2], border: [f32; 2], per_px: f32) -> Option<[f32; 4]> {
        let mut covered = 1.;
        let point = std::array::from_fn(|axis| {
            if self.repeat[axis] || !self.sized[axis] {
                return point[axis];
            }
            let starts = ((self.place[axis] + border[axis]) * per_px + 0.5).floor();
            let long = self.tile[axis] * per_px;
            let ends = starts + long.min((long + 0.5).floor());
            let pixel = (point[axis] + border[axis]) * per_px - 0.5;
            covered *= (ends.min(pixel + 1.) - starts.max(pixel)).clamp(0., 1.);
            // Where it is in the tile, as laid from there.
            let within = (pixel + 0.5 - starts).clamp(0., (long - 0.001).max(0.));
            self.place[axis] + within / per_px
        });
        if covered <= 0. {
            return None;
        }
        // Premultiplied, as what a layer comes to is.
        Some(self.at(point)?.map(|channel| channel * covered))
    }
}

/// What a background's layers, cut by `masks`, come to over a box: straight BGRA, `per_px` device pixels to each CSS one, over an area
/// that reaches `border` (left, top) px past the box the layers are placed in, which is `size` px.
pub fn pixels(
    layers: &[Layer],
    masks: &[Layer],
    size: [f32; 2],
    border: [f32; 2],
    em: f32,
    per_px: f32,
    (width, height): (u32, u32),
) -> Vec<u8> {
    let lay = |layers: &[Layer]| -> Vec<Tiled> {
        layers
            .iter()
            .map(|layer| {
                let tile: [f32; 2] = std::array::from_fn(|axis| {
                    layer.size[axis].map_or(size[axis], |own| own.of(size[axis], em) * size[axis])
                });
                // A share of the room the tile leaves, as `background-position` counts one.
                let place: [f32; 2] = std::array::from_fn(|axis| {
                    let Place { px, em: ems, share } = layer.place[axis];
                    px + ems * em + share * (size[axis] - tile[axis])
                });
                Tiled {
                    image: layer.image.over(tile, em),
                    tile,
                    place,
                    repeat: layer.repeat,
                    sized: layer.size.map(|size| size.is_some()),
                }
            })
            .collect()
    };
    let (laid, masks) = (lay(layers), lay(masks));
    let mut found = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        for column in 0..width {
            let point = [
                (column as f32 + 0.5) / per_px - border[0],
                (row as f32 + 0.5) / per_px - border[1],
            ];
            // The first layer is the top one.
            let mut shade = [0.; 4];
            for layer in &laid {
                if let Some(under) = layer.shade(point, border, per_px) {
                    let left = 1. - shade[3];
                    for channel in 0..4 {
                        shade[channel] += under[channel] * left;
                    }
                }
                if shade[3] >= 0.999 {
                    break;
                }
            }
            for mask in &masks {
                let left = mask.shade(point, border, per_px).map_or(0., |mask| mask[3]);
                shade = shade.map(|channel| channel * left);
            }
            let [red, green, blue, alpha] = shade;
            let byte = |channel: f32| (channel.clamp(0., 1.) * 255. + 0.5) as u8;
            let straight = |channel: f32| byte(channel / alpha.max(f32::EPSILON));
            found.extend([straight(blue), straight(green), straight(red), byte(alpha)]);
        }
    }
    found
}

/// `background-image`: its layers, each placed at the box's start, as large as it, and repeated.
pub(super) fn images(value: &[Term], reading: &Reading) -> Option<Vec<Layer>> {
    if matches!(value, [Term::Ident(none)] if none == "none") {
        return Some(Vec::new());
    }
    value
        .split(|term| *term == Term::Comma)
        .map(|layer| match layer {
            [image] => Some(Layer {
                image: Gradient::read(image, reading)?,
                place: [Place::START; 2],
                size: [None; 2],
                repeat: [true; 2],
            }),
            _ => None,
        })
        .collect()
}

/// `repeat`, `no-repeat`, `repeat-x`, `repeat-y`.
fn repeated(word: &str) -> Option<[bool; 2]> {
    Some(match word {
        "repeat" => [true, true],
        "no-repeat" => [false, false],
        "repeat-x" => [true, false],
        "repeat-y" => [false, true],
        _ => return None,
    })
}

fn sized(value: &[Term], reading: &Reading) -> Option<[Option<Place>; 2]> {
    let side = |term: &Term| match word(term) {
        Some("auto") => Some(None),
        Some(_) => None,
        None => Place::read(term, reading).map(Some),
    };
    match value {
        [across] => Some([side(across)?, None]),
        [across, down] => Some([side(across)?, side(down)?]),
        _ => None,
    }
}

/// `background-size`, `background-position` or `background-repeat`, over the layers there are: a list shorter than
/// them starts again.
pub(super) fn lay(
    layers: &mut [Layer],
    name: &str,
    value: &[Term],
    reading: &Reading,
) -> Option<()> {
    let each: Vec<&[Term]> = value.split(|term| *term == Term::Comma).collect();
    for (layer, value) in layers.iter_mut().zip(each.iter().cycle()) {
        match name {
            "background-size" => layer.size = sized(value, reading)?,
            "background-position" => layer.place = place(value, reading)?,
            _ => match value {
                [one] => layer.repeat = repeated(word(one)?)?,
                [x, y] => {
                    layer.repeat = [repeated(word(x)?)?[0], repeated(word(y)?)?[1]];
                }
                _ => return None,
            },
        }
    }
    Some(())
}

/// A `background-position` alone, the first of its list: an animation's frames say it without the layers.
pub(super) fn first_place(value: &[Term], reading: &Reading) -> Option<[Place; 2]> {
    place(value.split(|term| *term == Term::Comma).next()?, reading)
}

/// The colours of layers across a box `width` px wide, where they all run across it: each stop's place as a share of
/// it, the tiles there are in it laid one after another. What fills words with `background-clip: text`.
pub fn across(layers: &[Layer], width: f32, em: f32) -> Option<Vec<(f32, Hsla)>> {
    let [layer] = layers else { return None };
    let back = match layer.image.line {
        Line::Angle(90.) => false,
        Line::Angle(270.) => true,
        _ => return None,
    };
    let tile = layer.size[0].map_or(width, |own| own.of(width, em) * width);
    if tile <= 0. || width <= 0. {
        return None;
    }
    let Place { px, em: ems, share } = layer.place[0];
    let place = px + ems * em + share * (width - tile);
    let mut stops = layer.image.placed(tile, em);
    if back {
        stops.reverse();
        stops.iter_mut().for_each(|(at, _)| *at = 1. - *at);
    }
    let first = match layer.repeat[0] {
        true => (-place / tile).floor() as i32,
        false => 0,
    };
    let last = match layer.repeat[0] {
        true => ((width - place) / tile).ceil() as i32,
        false => 1,
    };
    Some(
        (first..last)
            .flat_map(|turn| {
                let from = place + tile * turn as f32;
                stops
                    .iter()
                    .map(move |(at, ink)| ((from + at * tile) / width, Premultiplied(*ink).into()))
            })
            .collect(),
    )
}

/// The `background` shorthand with gradients in it: its layers, and the colour under them.
pub(super) fn shorthand(value: &[Term], reading: &Reading) -> Option<(Vec<Layer>, Option<Hsla>)> {
    let (mut layers, mut under) = (Vec::new(), None);
    for layer in value.split(|term| *term == Term::Comma) {
        let (mut image, mut repeat) = (None, [true; 2]);
        let (mut places, mut sizes, mut sizing) = (Vec::new(), Vec::new(), false);
        for term in layer {
            if let Some(gradient) = Gradient::read(term, reading) {
                image = Some(gradient);
            } else if let Some(read) = word(term).and_then(repeated) {
                repeat = read;
            } else if *term == Term::Slash {
                sizing = true;
            } else if let Some(ink) = colour_of(term, reading) {
                under = Some(ink);
            } else if sizing {
                sizes.push(term.clone());
            } else {
                places.push(term.clone());
            }
        }
        let placed = match places.is_empty() {
            true => [Place::START; 2],
            false => place(&places, reading)?,
        };
        let size = match sizes.is_empty() {
            true => [None; 2],
            false => sized(&sizes, reading)?,
        };
        if let Some(image) = image {
            layers.push(Layer {
                image,
                place: placed,
                size,
                repeat,
            });
        }
    }
    Some((layers, under))
}

fn feed(place: &Place, hasher: &mut impl Hasher) {
    (
        place.px.to_bits(),
        place.em.to_bits(),
        place.share.to_bits(),
    )
        .hash(hasher);
}

impl Hash for Layer {
    fn hash<H: Hasher>(&self, hasher: &mut H) {
        let Layer {
            image,
            place,
            size,
            repeat,
        } = self;
        (repeat, image.repeating).hash(hasher);
        for place in place.iter().chain(size.iter().flatten()) {
            feed(place, hasher);
        }
        size.map(|own| own.is_some()).hash(hasher);
        match image.line {
            Line::Angle(degrees) => (0u8, degrees.to_bits()).hash(hasher),
            Line::Corner(x, y) => (1u8, x.to_bits(), y.to_bits()).hash(hasher),
            Line::Radial {
                circle,
                extent,
                centre,
            } => {
                (2u8, circle).hash(hasher);
                centre.iter().for_each(|place| feed(place, hasher));
                std::mem::discriminant(&extent).hash(hasher);
                if let Extent::Radii(across, down) = extent {
                    feed(&across, hasher);
                    feed(&down, hasher);
                }
            }
            Line::Conic { from, centre } => {
                (3u8, from.to_bits()).hash(hasher);
                centre.iter().for_each(|place| feed(place, hasher));
            }
        }
        for (ink, place) in &image.stops {
            [ink.h, ink.s, ink.l, ink.a].map(f32::to_bits).hash(hasher);
            place.is_some().hash(hasher);
            if let Some(place) = place {
                feed(place, hasher);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::Rgba;

    use super::*;
    use crate::css::{Css, Paint};

    /// Points of a box 40 px by 24, in Chromium's colours.
    const POINTS: [(usize, usize); 6] = [(0, 0), (13, 7), (20, 3), (30, 19), (39, 23), (9, 9)];

    fn css(name: &str, value: &str) -> Css {
        let reading = Reading {
            theme: &althar_tokens::Theme::LIGHT,
            var: &|_| None,
            viewport: (800., 600.),
        };
        let mut css = Css::default();
        css.declare(name, value, &reading);
        css
    }

    /// A line across the middle of a box 20px tall, by how thick it is, as Chromium draws it at a scale of 1.25: how much
    /// of each pixel down it covers, in percent, from the first it is in.
    #[test]
    fn a_thin_layer_is_laid_from_a_whole_pixel() {
        for (thick, rows) in [
            (0.6, vec![75]),
            (1., vec![100]),
            (1.2, vec![100, 50]),
            (1.4, vec![100, 75]),
            (2., vec![100, 100, 50]),
            (2.6, vec![100, 100, 100]),
        ] {
            let mut css = css("background-image", "linear-gradient(#000, #000)");
            let reading = Reading {
                theme: &althar_tokens::Theme::LIGHT,
                var: &|_| None,
                viewport: (800., 600.),
            };
            css.declare("background-size", &format!("100% {thick}px"), &reading);
            css.declare("background-position", "0 50%", &reading);
            css.declare("background-repeat", "no-repeat", &reading);
            let layers = css.extra.layers.expect("the layers");
            let drawn = pixels(&layers, &[], [4., 20.], [0.; 2], 13., 1.25, (5, 25));
            let down = drawn.as_chunks::<4>().0.iter().step_by(5);
            let covered: Vec<i32> = down
                .map(|pixel| (f32::from(pixel[3]) / 2.55).round() as i32)
                .filter(|share| *share > 0)
                .collect();
            assert_eq!(covered, rows, "{thick}px");
        }
    }

    #[test]
    fn gradients_are_drawn_as_chromium_draws_them() {
        let cases = [
            (
                "linear-gradient(90deg, #ff0000, #0000ff)",
                [0xfb0003, 0xa90056, 0x7c0083, 0x3d00c3, 0x0300fc, 0xc2003c],
            ),
            (
                "linear-gradient(to top right, #ff0000 0%, #ffffff 50%, #0000ff)",
                [0xfffcfc, 0xf9f9ff, 0xa2a2ff, 0xfff2f2, 0xfdfdff, 0xffd6d6],
            ),
            (
                "linear-gradient(165deg, #000000, #ffffff)",
                [0x040404, 0x525252, 0x424242, 0xcbcbcb, 0xfafafa, 0x585858],
            ),
            (
                "repeating-linear-gradient(-45deg, #ff0000 0 3px, #0000ff 3px 6px)",
                [0xff0000, 0xff0000, 0x0000ff, 0x0000ff, 0xff0000, 0xff0000],
            ),
            (
                "radial-gradient(circle, #000000 2px, transparent 6px) 50% 50% / 14px 14px, #ffffff",
                [0xffffff, 0xffffff, 0xe1e1e1, 0xffffff, 0xffffff, 0x939393],
            ),
            (
                "radial-gradient(120% 110% at 50% 125%, #ffd2b0 0%, #4b5fd8 38%, #151a3d 82%)",
                [0x151a3d, 0x151a3d, 0x151a3d, 0x4254be, 0x3f50b6, 0x161c41],
            ),
            (
                "radial-gradient(ellipse at 100% 0, #000000 0%, transparent 70%), #ffffff",
                [0xfefefe, 0xbdbdbd, 0x838383, 0xdadada, 0xfcfcfc, 0xdddddd],
            ),
            (
                "repeating-conic-gradient(#e9e6e0 0 25%, #ffffff 0 50%) 0 0 / 16px 16px",
                [0xffffff, 0xe9e6e0, 0xffffff, 0xe9e6e0, 0xffffff, 0xffffff],
            ),
            (
                "linear-gradient(#ff0000, #ff0000) no-repeat 4px 0 / calc(100% - 8px) 1px, linear-gradient(#0000ff, #0000ff) 8px 8px / 10px 5px no-repeat, #ffffff",
                [0xffffff, 0xffffff, 0xffffff, 0xffffff, 0xffffff, 0x0000ff],
            ),
            (
                "radial-gradient(circle at 1px 1px, #000000 0.95px, transparent 1.25px) 0 0 / 2px 5px repeat-y, #ffffff",
                [0x000000, 0xffffff, 0xffffff, 0xffffff, 0xffffff, 0xffffff],
            ),
            (
                "conic-gradient(from 0turn, #ffffff 0turn 0.5turn, #ff0000 1turn)",
                [0xff5454, 0xff4e4e, 0xffffff, 0xffffff, 0xffffff, 0xff6c6c],
            ),
            (
                "radial-gradient(farthest-side at 25% 50%, #ff0000, #0000ff)",
                [0x0000ff, 0x9b0064, 0x3600ca, 0x1300ec, 0x0000ff, 0xc90035],
            ),
            (
                "radial-gradient(closest-corner circle at 25% 25%, #ff0000, #0000ff)",
                [0x0e00f0, 0xac0053, 0x1300ec, 0x0000ff, 0x0000ff, 0xb1004d],
            ),
        ];
        for (value, expected) in cases {
            let css = css("background", value);
            let layers = css
                .extra
                .layers
                .unwrap_or_else(|| panic!("{value} isn't read"));
            let under = match css.background {
                Some(Paint::Colour(colour)) => Rgba::from(colour),
                _ => Rgba {
                    r: 1.,
                    g: 1.,
                    b: 1.,
                    a: 1.,
                },
            };
            let drawn = pixels(&layers, &[], [40., 24.], [0.; 2], 13., 1., (40, 24));
            for ((x, y), expected) in POINTS.into_iter().zip(expected) {
                let at = (y * 40 + x) * 4;
                let alpha = f32::from(drawn[at + 3]) / 255.;
                for (channel, (below, shift)) in [(under.b, 0), (under.g, 8), (under.r, 16)]
                    .into_iter()
                    .enumerate()
                {
                    let ours = f32::from(drawn[at + channel]) * alpha + below * 255. * (1. - alpha);
                    let theirs = (expected >> shift & 0xff) as f32;
                    assert!(
                        (ours - theirs).abs() <= 3.,
                        "{value} at {x},{y}: {ours} for {theirs}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_mask_that_is_not_linear_cuts_the_layers() {
        let mut css = css("background-image", "linear-gradient(#000, #000)");
        assert_eq!(css.extra.layers.as_ref().map(Vec::len), Some(1));
        let mask = self::css(
            "mask-image",
            "radial-gradient(circle, #000 4px, transparent 4px)",
        );
        assert_eq!(mask.extra.fade, None);
        let masks = mask.extra.masks.expect("a radial mask");
        let layers = css.extra.layers.take().expect("the layers");
        let drawn = pixels(&layers, &masks, [20., 20.], [0.; 2], 13., 1., (20, 20));
        let alpha = |x: usize, y: usize| drawn[(y * 20 + x) * 4 + 3];
        assert_eq!((alpha(10, 10), alpha(10, 2), alpha(0, 0)), (255, 0, 0));
    }

    /// TaskFolders' `.pending`: a band of light crossing its words, from a background 2.5 times as wide.
    #[test]
    fn colours_across_a_box_follow_its_background_s_place() {
        let gradient = "linear-gradient(90deg, #000 40%, #fff 50%, #000 60%) 125% 0 / 250% 100%";
        let mut css = css("background", gradient);
        css.extra.filled = true;
        let layers = css.extra.layers.expect("the layers");
        let stops = across(&layers, 100., 13.).expect("they run across");
        // The tile starts at 125% of the 150 px it is wider than the box by, to the left: its band is outside.
        let lit = |stops: &[(f32, Hsla)]| -> Vec<i32> {
            let lit = stops.iter().filter(|(_, ink)| ink.l > 0.5);
            lit.map(|(at, _)| (at * 100.).round() as i32).collect()
        };
        assert_eq!(lit(&stops), [-63, 188]);
        assert!(stops.is_sorted_by(|one, two| one.0 <= two.0));
    }
}
