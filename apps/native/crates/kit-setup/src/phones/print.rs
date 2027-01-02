//! `setup/Phones/print.ts`: a workspace's print and its three words, as the phone draws them: copied from
//! althar-mobile's `src/ui/geometry.ts` (`starsOf`, `printDots`, `wordsOf`, `printSeed`), unchanged, so the print
//! beside the code is the one the phone shows when it reads that code. Pure, the same on every client given the same
//! seed.
//!
//! The 32-bit arithmetic is JavaScript's (`Math.imul`, `>>> 0`) as `u32`'s wrapping arithmetic; `Math.sin` is the
//! platform's.

fn clamp(x: f64) -> f64 {
    x.clamp(0., 1.)
}

fn fract(x: f64) -> f64 {
    x - x.floor()
}

fn jitter_of(i: usize, n: f64) -> f64 {
    fract((i as f64 * 12.9898 + n * 78.233 + 4.1).sin() * 43758.5453)
}

fn fnv(seed: &str) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for unit in seed.encode_utf16() {
        h = (h ^ u32::from(unit)).wrapping_mul(16_777_619);
    }
    h
}

/// `mulberry32`, started at `start`: each call gives the next number in [0, 1).
fn mulberry(start: u32) -> impl FnMut() -> f64 {
    let mut s = start;
    move || {
        s = s.wrapping_add(0x6d2b_79f5);
        let mut t = (s ^ (s >> 15)).wrapping_mul(1 | s);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.
    }
}

fn rng_of(seed: &str, salt: &str) -> impl FnMut() -> f64 + use<> {
    mulberry(fnv(&format!("{seed}:{salt}")))
}

/// One dot of the print, in a 60-unit box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    /// When it lights as the print ripples out from the bore, in milliseconds.
    pub at: f64,
}

#[derive(Clone, Copy)]
struct Star {
    x: f64,
    y: f64,
    s: f64,
}

fn seg_dist(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let denominator = dx * dx + dy * dy;
    let t =
        clamp(((px - ax) * dx + (py - ay) * dy) / if denominator == 0. { 1. } else { denominator });
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

/// Five stars round the workspace at the centre, joined by the shortest lines between them (Prim).
fn stars_of(seed: &str) -> (Vec<Star>, Vec<(usize, usize)>) {
    let mut n = rng_of(seed, "stars");
    let off = n() * std::f64::consts::PI * 2.;
    let mut nodes = vec![Star {
        x: 30.,
        y: 30.,
        s: 0.,
    }];
    for i in 0..5 {
        let a = off + (i as f64 / 5.) * std::f64::consts::PI * 2. + (n() - 0.5) * 0.95;
        let d = 12. + n() * 13.5;
        nodes.push(Star {
            x: 30. + d * a.cos(),
            y: 30. + d * a.sin(),
            s: 2.3 + n() * 2.4,
        });
    }
    let mut edges = Vec::new();
    let mut in_tree = vec![0usize];
    while in_tree.len() < nodes.len() {
        let mut best: Option<(usize, usize, f64)> = None;
        for &i in &in_tree {
            for j in 0..nodes.len() {
                if !in_tree.contains(&j) {
                    let d = (nodes[i].x - nodes[j].x).hypot(nodes[i].y - nodes[j].y);
                    if best.is_none_or(|b| d < b.2) {
                        best = Some((i, j, d));
                    }
                }
            }
        }
        let (a, b, _) = best.expect("a star outside the tree");
        edges.push((a, b));
        in_tree.push(b);
    }
    (nodes, edges)
}

/// The print's dots, in a 60-unit box, on the mark's 15° lattice, lit from the upper left; they ripple out from the
/// bore.
pub fn print_dots(seed: &str, pitch: f64) -> Vec<Dot> {
    let (nodes, edges) = stars_of(seed);
    let tone = |x: f64, y: f64| {
        for node in &nodes[1..] {
            let d = (x - node.x).hypot(y - node.y);
            let r = node.s * 1.3;
            if d < r {
                return clamp(1. - (d / r).powi(2) * 0.78);
            }
        }
        for &(a, b) in &edges {
            if seg_dist(x, y, nodes[a].x, nodes[a].y, nodes[b].x, nodes[b].y) < 1.35 {
                return 0.6;
            }
        }
        0.
    };
    let a15 = 15f64.to_radians();
    let (ca, sa) = (a15.cos(), a15.sin());
    let reach = (46. / pitch).ceil() as i32;
    let mut dots: Vec<Dot> = Vec::new();
    for a in -reach..=reach {
        for b in -reach..=reach {
            let (a, b) = (f64::from(a), f64::from(b));
            let x = 30. + (a * ca - b * sa) * pitch;
            let y = 30. + (a * sa + b * ca) * pitch;
            let dc = (x - 30.).hypot(y - 30.);
            if dc > 29. || dc < 4.4 {
                continue;
            }
            let mut t = if dc < 7. { 0.9 } else { tone(x, y).max(0.05) };
            t = (t * (0.58 + 0.42 * ((x + y) / 120.))).min(1.);
            dots.push(Dot {
                x,
                y,
                r: (pitch / 2.) * t.sqrt() * 1.12,
                at: (dc / 29.) * 560. + jitter_of(dots.len(), 3.) * 180.,
            });
        }
    }
    dots
}

const WORDS: &str = "acorn alder amber anchor apple arch aspen badge basil bay beacon birch bloom bolt bramble brook canyon cedar chalk cinder cliff cloud clover comet copper coral cove crane creek dawn delta dove dune elm ember fern fig finch fjord flint frost gale garnet glacier glade granite grove harbor hawk hazel heath heron hollow holly iris island ivory jade jasper juniper kelp kite lagoon lantern larch lark ledge lemon lily linen lotus lynx maple marble marsh meadow mesa mint moon moss nectar north oak ochre olive onyx opal orbit otter pearl pebble pine plume prairie quartz quill raven reed ridge river robin rowan saffron sage salt sand shore slate sparrow spruce stone summit swift thistle thyme tide timber topaz tulip tundra umber valley velvet walnut wave willow wren yarrow zephyr";

/// Three words for the print, for checking it by voice or with a screen reader.
pub fn words_of(seed: &str) -> String {
    let words: Vec<&str> = WORDS.split(' ').collect();
    let mut n = rng_of(&format!("{seed}stars"), "words");
    (0..3)
        .map(|_| words[(n() * words.len() as f64).floor() as usize])
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A workspace's print is drawn from its id and its key, so a changed key draws a different print.
pub fn print_seed(workspace_id: &str, tls_key_pin: &str) -> String {
    format!("{workspace_id}:{tls_key_pin}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_draws_the_same_print_and_words_every_time() {
        let seed = print_seed("home_5c1e0a7d", "3f2a9c4d");
        assert_eq!(print_dots(&seed, 1.5), print_dots(&seed, 1.5));
        assert_eq!(words_of(&seed), words_of(&seed));
        assert_ne!(
            words_of(&seed),
            words_of(&print_seed("home_5c1e0a7d", "other"))
        );
    }

    #[test]
    fn the_words_are_three_of_the_list() {
        let words = words_of("home:pin");
        let parts: Vec<&str> = words.split(" · ").collect();
        assert_eq!(parts.len(), 3);
        assert!(
            parts
                .iter()
                .all(|word| WORDS.split(' ').any(|w| w == *word))
        );
    }

    #[test]
    fn the_dots_lie_in_the_ring_about_the_bore() {
        for dot in print_dots("home:pin", 1.4) {
            let d = (dot.x - 30.).hypot(dot.y - 30.);
            assert!((4.4..=29.).contains(&d) && dot.r > 0.);
        }
    }

    #[test]
    fn the_hash_is_javascripts() {
        // fnv("") is its basis; "a" is (basis ^ 97) * 16777619 mod 2^32.
        assert_eq!(fnv(""), 2_166_136_261);
        assert_eq!(fnv("a"), 0xe40c_292c);
    }
}
