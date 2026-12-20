//! `foundations/ProjectMark/drawing.ts`: how a project's mark is drawn: a composition of four cells, generated from a
//! seed, in two depths of the project's ink on a tint of it. Each cell holds a quarter circle, a half circle, a
//! triangle, a circle or a square, turned to one of four sides. The same seed always draws the same mark, so a project
//! keeps its mark without anyone choosing one.
//!
//! The cells are drawn on a 40 grid, each 20 square, in the top-left cell and turned about that cell's centre.

use althar_tokens as tokens;

/// The inks a project can be drawn in. Each is a `--mark-*` token, the same in every theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectInk {
    Clay,
    Ochre,
    Sand,
    Olive,
    Moss,
    Teal,
    Slate,
    Indigo,
    Plum,
    Rose,
    Brick,
    Umber,
}

impl ProjectInk {
    /// Every ink, in the order `Object.values` gives them.
    pub const ALL: [ProjectInk; 12] = [
        ProjectInk::Clay,
        ProjectInk::Ochre,
        ProjectInk::Sand,
        ProjectInk::Olive,
        ProjectInk::Moss,
        ProjectInk::Teal,
        ProjectInk::Slate,
        ProjectInk::Indigo,
        ProjectInk::Plum,
        ProjectInk::Rose,
        ProjectInk::Brick,
        ProjectInk::Umber,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            ProjectInk::Clay => "clay",
            ProjectInk::Ochre => "ochre",
            ProjectInk::Sand => "sand",
            ProjectInk::Olive => "olive",
            ProjectInk::Moss => "moss",
            ProjectInk::Teal => "teal",
            ProjectInk::Slate => "slate",
            ProjectInk::Indigo => "indigo",
            ProjectInk::Plum => "plum",
            ProjectInk::Rose => "rose",
            ProjectInk::Brick => "brick",
            ProjectInk::Umber => "umber",
        }
    }

    /// Its mark's ink: `--mark-<ink>`.
    pub fn mark(self) -> tokens::Rgba {
        match self {
            ProjectInk::Clay => tokens::MARK_CLAY,
            ProjectInk::Ochre => tokens::MARK_OCHRE,
            ProjectInk::Sand => tokens::MARK_SAND,
            ProjectInk::Olive => tokens::MARK_OLIVE,
            ProjectInk::Moss => tokens::MARK_MOSS,
            ProjectInk::Teal => tokens::MARK_TEAL,
            ProjectInk::Slate => tokens::MARK_SLATE,
            ProjectInk::Indigo => tokens::MARK_INDIGO,
            ProjectInk::Plum => tokens::MARK_PLUM,
            ProjectInk::Rose => tokens::MARK_ROSE,
            ProjectInk::Brick => tokens::MARK_BRICK,
            ProjectInk::Umber => tokens::MARK_UMBER,
        }
    }
}

/// What a cell holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CellShape {
    Quarter,
    Half,
    Triangle,
    Circle,
    Square,
}

/// `Ink`: the project's ink; `Deep`: the ink darkened; `Paper`: the page's near-white.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CellFill {
    Ink,
    Deep,
    Paper,
}

/// One cell of a mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MarkCell {
    pub shape: CellShape,
    pub fill: CellFill,
    /// Quarter turns clockwise, 0 to 3.
    pub turn: u8,
}

impl CellShape {
    /// Its outline in the top-left cell; the circle is drawn as a circle.
    pub fn path(self) -> Option<&'static str> {
        match self {
            CellShape::Quarter => Some("M0 0H20A20 20 0 0 1 0 20Z"),
            CellShape::Half => Some("M0 0H20A10 10 0 0 1 0 0Z"),
            CellShape::Triangle => Some("M0 0H20L0 20Z"),
            CellShape::Square => Some("M0 0H20V20H0Z"),
            CellShape::Circle => None,
        }
    }
}

/// What a cell is drawn from. Quarter circles come up most often: they make the composition read as one drawing rather
/// than four tiles.
const SHAPES: [CellShape; 7] = [
    CellShape::Quarter,
    CellShape::Quarter,
    CellShape::Half,
    CellShape::Triangle,
    CellShape::Circle,
    CellShape::Quarter,
    CellShape::Square,
];
const FILLS: [CellFill; 4] = [
    CellFill::Ink,
    CellFill::Deep,
    CellFill::Ink,
    CellFill::Paper,
];

/// FNV-1a: a seed's 32-bit hash, over its UTF-16 code units as JavaScript's `charCodeAt` reads them.
fn hash(seed: &str) -> u32 {
    seed.encode_utf16().fold(2166136261, |h, unit| {
        (h ^ u32::from(unit)).wrapping_mul(16777619)
    })
}

/// Murmur3's finaliser: every bit of the hash stirred into every other, so its low bits are as good as its high.
fn mix(h: u32) -> u32 {
    let h = (h ^ (h >> 16)).wrapping_mul(0x85ebca6b);
    let h = (h ^ (h >> 13)).wrapping_mul(0xc2b2ae35);
    h ^ (h >> 16)
}

/// Mulberry32: numbers from 0 to 1, the same run for the same start.
struct Random(u32);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let state = self.0;
        let t = (state ^ (state >> 15)).wrapping_mul(1 | state);
        let t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4294967296.
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[(self.next() * items.len() as f64).floor() as usize]
    }
}

/// The four cells for a seed, left to right and top to bottom. At most one cell is a full square and at most one is
/// paper, so no mark is a block or a blank.
pub fn composition(seed: &str) -> [MarkCell; 4] {
    let mut next = Random(hash(seed));
    let mut cells: Vec<MarkCell> = Vec::with_capacity(4);
    for _ in 0..4 {
        let shape = next.pick(&SHAPES);
        let fill = next.pick(&FILLS);
        let turn = (next.next() * 4.).floor() as u8;
        let squared =
            shape == CellShape::Square && cells.iter().any(|cell| cell.shape == CellShape::Square);
        let papered =
            fill == CellFill::Paper && cells.iter().any(|cell| cell.fill == CellFill::Paper);
        cells.push(MarkCell {
            shape: if squared { CellShape::Quarter } else { shape },
            fill: if papered { CellFill::Deep } else { fill },
            turn,
        });
    }
    [cells[0], cells[1], cells[2], cells[3]]
}

/// An ink for a project nobody has given one. The seed chooses where to start, so the same seed gets the same ink; an
/// ink in `taken`, such as the other projects' inks, is passed over while a free one is left.
///
/// Keep what this returns. Choose the ink once, when the project is made, with the inks of the projects that exist
/// then, and store it with the project; after that, read it, never work it out again. Worked out on every render, it
/// would change whenever another project is added, removed or listed in a different order, and differ between devices:
/// the opposite of a mark you learn by sight.
pub fn project_ink(seed: &str, taken: &[ProjectInk]) -> ProjectInk {
    let inks = ProjectInk::ALL;
    let start = mix(hash(seed)) as usize % inks.len();
    (0..inks.len())
        .map(|i| inks[(start + i) % inks.len()])
        .find(|ink| !taken.contains(ink))
        .unwrap_or(inks[start])
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::{CellFill, CellShape, MarkCell, ProjectInk, composition, project_ink};

    fn seeds() -> Vec<String> {
        (0..400).map(|i| format!("project-{i}")).collect()
    }

    fn cell(shape: CellShape, fill: CellFill, turn: u8) -> MarkCell {
        MarkCell { shape, fill, turn }
    }

    /// What the web kit draws for the same seeds (`composition`, `projectInk` run in Bun), so the two give a project the
    /// same mark.
    #[test]
    fn draws_what_the_web_draws() {
        use CellFill::*;
        use CellShape::*;
        assert_eq!(
            composition("kestrel"),
            [
                cell(Quarter, Ink, 1),
                cell(Quarter, Paper, 3),
                cell(Square, Ink, 2),
                cell(Quarter, Ink, 3)
            ]
        );
        assert_eq!(
            composition("a"),
            [
                cell(Circle, Deep, 1),
                cell(Circle, Paper, 2),
                cell(Triangle, Ink, 3),
                cell(Circle, Deep, 1)
            ]
        );
        assert_eq!(
            composition("é😀x"),
            [
                cell(Quarter, Ink, 2),
                cell(Quarter, Ink, 2),
                cell(Quarter, Paper, 1),
                cell(Square, Deep, 1)
            ]
        );
        for (seed, ink) in [
            ("kestrel", ProjectInk::Olive),
            ("halyard", ProjectInk::Plum),
            ("tessera", ProjectInk::Slate),
            ("b", ProjectInk::Slate),
            ("project-7", ProjectInk::Brick),
            ("é😀x", ProjectInk::Indigo),
        ] {
            assert_eq!(project_ink(seed, &[]), ink, "{seed}");
        }
    }

    #[test]
    fn draws_the_same_four_cells_for_the_same_seed() {
        assert_eq!(composition("kestrel"), composition("kestrel"));
    }

    #[test]
    fn draws_different_marks_for_different_seeds() {
        let seeds = seeds();
        let drawn: HashSet<[MarkCell; 4]> = seeds.iter().map(|seed| composition(seed)).collect();
        assert!(drawn.len() as f64 > seeds.len() as f64 * 0.95);
    }

    #[test]
    fn never_draws_more_than_one_square_or_more_than_one_paper_cell() {
        for seed in seeds() {
            let cells = composition(&seed);
            assert!(
                cells
                    .iter()
                    .filter(|c| c.shape == CellShape::Square)
                    .count()
                    <= 1
            );
            assert!(cells.iter().filter(|c| c.fill == CellFill::Paper).count() <= 1);
            assert!(cells.iter().all(|c| c.turn <= 3));
        }
    }

    #[test]
    fn gives_the_same_seed_the_same_ink_and_spreads_seeds_evenly() {
        assert_eq!(project_ink("kestrel", &[]), project_ink("kestrel", &[]));
        let seeds = seeds();
        let mut counts: HashMap<ProjectInk, usize> = HashMap::new();
        for seed in &seeds {
            *counts.entry(project_ink(seed, &[])).or_default() += 1;
        }
        let even = seeds.len() as f64 / ProjectInk::ALL.len() as f64;
        for ink in ProjectInk::ALL {
            let count = *counts.get(&ink).unwrap_or(&0) as f64;
            assert!(count > even * 0.4 && count < even * 1.6, "{ink:?}: {count}");
        }
    }

    #[test]
    fn passes_over_inks_already_taken_while_one_is_free() {
        let own = project_ink("kestrel", &[]);
        assert_ne!(project_ink("kestrel", &[own]), own);
        let all_but: Vec<ProjectInk> = ProjectInk::ALL
            .into_iter()
            .filter(|ink| *ink != ProjectInk::Rose)
            .collect();
        assert_eq!(project_ink("kestrel", &all_but), ProjectInk::Rose);
        assert_eq!(project_ink("kestrel", &ProjectInk::ALL), own);
    }
}
