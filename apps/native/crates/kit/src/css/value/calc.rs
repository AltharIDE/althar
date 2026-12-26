//! `calc()`, as CSS works one out: sums, differences, products and quotients of lengths and numbers, bracketed as
//! written, kept as so much px, so many em, so many line heights and so much of the containing block until what
//! they come to can be one [`Len`].

use althar_tokens::Value as Token;

use super::{Len, Reading, Term, expand, length, number_in, terms};

/// A sum of a number and lengths in each unit a `calc()` keeps apart.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sum {
    number: f32,
    px: f32,
    em: f32,
    lh: f32,
    share: f32,
}

impl Sum {
    fn each(self, other: Sum, with: impl Fn(f32, f32) -> f32) -> Sum {
        Sum {
            number: with(self.number, other.number),
            px: with(self.px, other.px),
            em: with(self.em, other.em),
            lh: with(self.lh, other.lh),
            share: with(self.share, other.share),
        }
    }

    fn times(self, by: f32) -> Sum {
        self.each(Sum::default(), |own, _| own * by)
    }

    /// Whether it is a number alone, and which.
    fn unitless(self) -> Option<f32> {
        (self.px == 0. && self.em == 0. && self.lh == 0. && self.share == 0.).then_some(self.number)
    }

    fn len(self) -> Option<Len> {
        if self.number != 0. {
            // CSS takes a bare 0 for a length, and nothing else.
            return None;
        }
        match (
            self.px != 0.,
            self.em != 0.,
            self.lh != 0.,
            self.share != 0.,
        ) {
            (_, false, false, false) => Some(Len::Px(self.px)),
            (false, true, false, false) => Some(Len::Em(self.em)),
            (false, false, false, true) => Some(Len::Percent(self.share)),
            (true, false, false, true) => Some(Len::Calc {
                px: self.px,
                share: self.share,
            }),
            (_, false, true, false) => Some(Len::Lh {
                px: self.px,
                lh: self.lh,
            }),
            _ => None,
        }
    }
}

fn unit(term: &Term, reading: &Reading) -> Option<Sum> {
    if let Some(number) = number_in(term, reading) {
        return Some(Sum {
            number,
            ..Sum::default()
        });
    }
    Some(match term {
        Term::Dimension(lines, unit) if unit == "lh" => Sum {
            lh: *lines,
            ..Sum::default()
        },
        // A bracket, or a `calc()` inside one.
        Term::Function(name, inner) if name.is_empty() || name == "calc" => {
            sum(&expand(terms(inner), reading, 0)?, reading)?
        }
        term => match length(term, reading)? {
            Len::Px(px) => Sum {
                px,
                ..Sum::default()
            },
            Len::Em(em) => Sum {
                em,
                ..Sum::default()
            },
            Len::Percent(share) => Sum {
                share,
                ..Sum::default()
            },
            Len::Lh { px, lh } => Sum {
                px,
                lh,
                ..Sum::default()
            },
            _ => return None,
        },
    })
}

fn product(terms: &[Term], reading: &Reading) -> Option<Sum> {
    let mut parts = terms.split_inclusive(|term| is_op(term, "*") || *term == Term::Slash);
    let mut found: Option<Sum> = None;
    let mut divide = false;
    for part in &mut parts {
        let (value, op) = match part {
            [value, op] if is_op(op, "*") || *op == Term::Slash => (value, Some(op)),
            [value] => (value, None),
            _ => return None,
        };
        let value = unit(value, reading)?;
        found = Some(match found {
            None => value,
            Some(so_far) if divide => so_far.times(1. / value.unitless().filter(|by| *by != 0.)?),
            Some(so_far) => match (so_far.unitless(), value.unitless()) {
                (_, Some(by)) => so_far.times(by),
                (Some(by), None) => value.times(by),
                (None, None) => return None,
            },
        });
        divide = op.is_some_and(|op| *op == Term::Slash);
    }
    found
}

fn is_op(term: &Term, op: &str) -> bool {
    matches!(term, Term::Ident(own) if own == op)
}

fn sum(terms: &[Term], reading: &Reading) -> Option<Sum> {
    let mut total = Sum::default();
    let mut sign = 1.;
    let mut start = 0;
    for at in 0..=terms.len() {
        let op = terms.get(at);
        if at < terms.len() && !op.is_some_and(|op| is_op(op, "+") || is_op(op, "-")) {
            continue;
        }
        let value = product(&terms[start..at], reading)?;
        total = total.each(value, |own, other| own + sign * other);
        sign = if op.is_some_and(|op| is_op(op, "-")) {
            -1.
        } else {
            1.
        };
        start = at + 1;
    }
    Some(total)
}

/// What a `calc()` of `inner` comes to, where that is one length.
pub(super) fn calc(inner: &str, reading: &Reading) -> Option<Len> {
    sum(&expand(terms(inner), reading, 0)?, reading)?.len()
}

/// What a `calc()` of `inner` comes to, where that is a number.
pub(super) fn calc_number(inner: &str, reading: &Reading) -> Option<f32> {
    sum(&expand(terms(inner), reading, 0)?, reading)?.unitless()
}

/// The level a `calc()` of a `z-index` comes to, a token's level by another's or a number.
pub(super) fn calc_level(inner: &str, reading: &Reading) -> Option<i32> {
    let terms: Vec<Term> = expand(terms(inner), reading, 0)?
        .into_iter()
        .map(|term| match term {
            Term::Token(Token::Z(level)) => Term::Number(level as f32),
            other => other,
        })
        .collect();
    Some(sum(&terms, reading)?.unitless()?.round() as i32)
}

/// What a `calc()` of times comes to, in ms: its numbers of `var()`s by its times, as `calc(var(--i) * 90ms + 80ms)`.
pub(super) fn calc_ms(inner: &str, reading: &Reading) -> Option<f32> {
    let terms: Vec<Term> = expand(terms(inner), reading, 0)?
        .into_iter()
        .map(|term| match term {
            Term::Dimension(ms, unit) if unit == "ms" => Term::Number(ms),
            Term::Dimension(seconds, unit) if unit == "s" => Term::Number(seconds * 1000.),
            other => other,
        })
        .collect();
    sum(&terms, reading)?.unitless()
}
