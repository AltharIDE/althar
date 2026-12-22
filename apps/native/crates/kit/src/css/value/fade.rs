//! `mask-image: linear-gradient(…)`: how opaque what an element paints is along its box.
use super::{Len, Reading, Term, colour_of, expand, length, terms};

/// A linear mask along a side of the box: GPUI fades what is painted in it (vendor patch 39). A mask at an angle, a
/// radial one, and several laid over each other aren't read, so nothing fades.
#[derive(Clone, Debug, PartialEq)]
pub struct Fade {
    /// Down the box, else across it.
    pub down: bool,
    /// Each stop in order, from the top or the left: where it is, and how opaque what is painted there is.
    pub stops: Vec<(Place, f32)>,
}

/// A place along a side: so much px, and a share of the side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub px: f32,
    pub em: f32,
    pub share: f32,
}

impl Place {
    pub(super) const START: Place = Place::share(0.);
    pub(super) const END: Place = Place::share(1.);

    pub(super) const fn share(share: f32) -> Place {
        Place {
            px: 0.,
            em: 0.,
            share,
        }
    }

    pub(super) fn read(term: &Term, reading: &Reading) -> Option<Place> {
        let (px, em, share) = match length(term, reading)? {
            Len::Px(px) => (px, 0., 0.),
            Len::Em(em) => (0., em, 0.),
            Len::Percent(share) => (0., 0., share),
            Len::Calc { px, share } => (px, 0., share),
            _ => return None,
        };
        Some(Place { px, em, share })
    }

    /// The same place from the other end.
    fn back(self) -> Place {
        Place {
            px: -self.px,
            em: -self.em,
            share: 1. - self.share,
        }
    }

    /// The place `part` of the way to another.
    pub(crate) fn mix(self, to: Place, part: f32) -> Place {
        let mix = |from: f32, to: f32| from + (to - from) * part;
        Place {
            px: mix(self.px, to.px),
            em: mix(self.em, to.em),
            share: mix(self.share, to.share),
        }
    }

    /// As a share of a side `length` px long.
    pub fn of(self, length: f32, em: f32) -> f32 {
        self.share + (self.px + self.em * em) / length.max(f32::EPSILON)
    }
}

impl Fade {
    pub(super) fn read(value: &[Term], reading: &Reading) -> Option<Fade> {
        let [Term::Function(name, inner)] = value else {
            return None;
        };
        if name != "linear-gradient" {
            return None;
        }
        let inner = expand(terms(inner), reading, 0)?;
        let mut parts: Vec<&[Term]> = inner.split(|term| matches!(term, Term::Comma)).collect();
        let ident = |term: &Term, is: &str| matches!(term, Term::Ident(name) if name == is);
        // Down the box and forward unless it says otherwise.
        let (down, back) = match parts.first()? {
            [to, side] if ident(to, "to") => match side {
                Term::Ident(side) => match side.as_str() {
                    "bottom" => (true, false),
                    "top" => (true, true),
                    "right" => (false, false),
                    "left" => (false, true),
                    _ => return None,
                },
                _ => return None,
            },
            [Term::Dimension(degrees, unit)] if unit == "deg" => {
                let quarters = degrees.rem_euclid(360.) / 90.;
                if quarters.fract() != 0. {
                    return None;
                }
                match quarters as u8 {
                    0 => (true, true),
                    1 => (false, false),
                    2 => (true, false),
                    _ => (false, true),
                }
            }
            _ => {
                parts.insert(0, &[]);
                (true, false)
            }
        };
        let last = parts.len().checked_sub(2).filter(|last| *last > 0)?;
        let mut stops: Vec<(Option<Place>, f32)> = Vec::new();
        for (at, part) in parts[1..].iter().enumerate() {
            let (colour, places) = part.split_first()?;
            let opacity = colour_of(colour, reading)?.a;
            let places: Option<Vec<Place>> = places
                .iter()
                .map(|place| Place::read(place, reading))
                .collect();
            match places?.as_slice() {
                [] if at == 0 => stops.push((Some(Place::START), opacity)),
                [] if at == last => stops.push((Some(Place::END), opacity)),
                [] => stops.push((None, opacity)),
                places => stops.extend(places.iter().map(|place| (Some(*place), opacity))),
            }
        }
        // One with no place of its own is as far between those that have one as its turn among them.
        let mut placed = Vec::with_capacity(stops.len());
        for (at, (place, opacity)) in stops.iter().enumerate() {
            let place = match place {
                Some(place) => *place,
                None => {
                    let before = stops[..at].iter().rposition(|(place, _)| place.is_some())?;
                    let after = at + stops[at..].iter().position(|(place, _)| place.is_some())?;
                    let (from, to) = (stops[before].0?, stops[after].0?);
                    let part = (at - before) as f32 / (after - before) as f32;
                    from.mix(to, part)
                }
            };
            placed.push((place, *opacity));
        }
        if back {
            placed.reverse();
            for (place, _) in &mut placed {
                *place = place.back();
            }
        }
        Some(Fade {
            down,
            stops: placed,
        })
    }

    /// The stops as shares of a side `length` px long, none before the one ahead of it.
    pub fn along(&self, length: f32, em: f32) -> Vec<(f32, f32)> {
        let mut furthest = f32::MIN;
        self.stops
            .iter()
            .map(|(place, opacity)| {
                furthest = furthest.max(place.of(length, em));
                (furthest, *opacity)
            })
            .collect()
    }
}
