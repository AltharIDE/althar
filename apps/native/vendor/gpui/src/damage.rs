//! What changed from one frame to the next, told from the two scenes alone, for a renderer that keeps its last frame and
//! draws only that.
//!
//! The window is cut into squares. All that is drawn in a square is folded into one number, in the order it is drawn, so a
//! square whose number is what it was is drawn as it was: whatever moved, came, went, changed colour or changed places in
//! it changes the number. No one that paints has to say what they changed.

use gpui_util::collections::FxHashMap;
use smallvec::SmallVec;

use crate::{
    AtlasTile, Backdrop, BackdropKind, Bounds, ContentMask, DevicePixels, MonochromeSprite,
    PaintedPath, PolychromeSprite, PrimitiveBatch, Quad, Rounding, ScaledPixels, Scene, Shadow,
    Size, SubpixelSprite, TransformationMatrix, Underline, point, size,
};

/// The side of a square, in device pixels: that of the tiles a software renderer draws in, so what is around a change
/// costs it nothing.
const SIDE: i32 = 64;

/// How many rectangles a change is drawn in: with more, they are drawn as the one that holds them all.
const MOST: usize = 12;

/// How much of the window may change before all of it is drawn: past that, keeping the rest saves less than it costs.
const NEARLY_ALL: f32 = 0.85;

/// How much of it changes before it is worth looking for what moved.
const WORTH_MOVING: f32 = 0.08;

/// How many places the same thing is looked for in.
const FEW: usize = 6;

/// What a renderer has to draw again of the frame it kept.
#[derive(Clone, Debug, PartialEq)]
pub enum Damage {
    /// Nothing: the frame is as it was.
    Nothing,
    /// Some of it.
    Parts {
        /// What of the frame kept is moved first.
        moved: Option<Moved>,
        /// Then what is in these is drawn, which don't overlap, each `[x, y, width, height]` in device pixels.
        parts: Vec<[u32; 4]>,
    },
    /// All of it.
    All,
}

/// A part of the frame kept that shows somewhere else, as what scrolls does, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moved {
    /// Its corner.
    pub from: [u32; 2],
    /// Where its corner goes.
    pub to: [u32; 2],
    /// How large it is.
    pub size: [u32; 2],
}

impl Damage {
    /// How much of a window this large is drawn again.
    pub fn share(&self, window: Size<DevicePixels>) -> f32 {
        match self {
            Damage::Nothing => 0.,
            Damage::All => 1.,
            Damage::Parts { parts, .. } => {
                let drawn: f32 = parts.iter().map(|part| (part[2] * part[3]) as f32).sum();
                drawn / (window.width.0 * window.height.0) as f32
            }
        }
    }
}

/// The squares of the last frame drawn, to tell the next from.
#[derive(Default)]
pub struct Squares {
    window: Size<DevicePixels>,
    /// Whether the last frame is kept.
    kept: bool,
    last: Frame,
    now: Frame,
    /// The last frame with a part of it moved.
    moved: Vec<u64>,
    /// Those drawn again, whatever their numbers say.
    forced: Vec<bool>,
    search: Search,
}

/// What [`Squares::moved`] looks through, kept for its room: while something scrolls, every frame looks.
#[derive(Default)]
struct Search {
    /// Which items of the last frame, and of this one, are in squares that changed.
    last: Vec<u32>,
    now: Vec<u32>,
    /// Where each was in the last frame, along the way looked in, and what it was cut to.
    places: FxHashMap<u64, SmallVec<[(f32, Bounds<ScaledPixels>); FEW]>>,
    /// How many moved by how much, in which mask.
    votes: FxHashMap<(i32, [u32; 4]), usize>,
}

/// What a frame draws, in order, and what that comes to in each square.
#[derive(Default)]
struct Frame {
    items: Vec<Item>,
    squares: Vec<u64>,
}

/// A primitive, as far as it is told from another.
#[derive(Clone, Copy)]
struct Item {
    /// All a renderer is told of it, but where it is, its mask and its rounding.
    number: u64,
    at: [f32; 2],
    /// Where it may put ink.
    drawn: Bounds<ScaledPixels>,
    mask: Bounds<ScaledPixels>,
    rounding: Rounding,
    /// Where it is one opaque colour, which hides what is under it, and which as a number.
    plain: Option<(Bounds<ScaledPixels>, u64)>,
}

/// The grid of squares over a window.
#[derive(Clone, Copy)]
struct Grid {
    columns: i32,
    rows: i32,
    window: Size<DevicePixels>,
}

impl Squares {
    /// Forgets the frame kept: the next is drawn whole.
    pub fn forget(&mut self) {
        self.kept = false;
    }

    /// What `scene` changes of the frame before it, in a window this large, which is then the frame kept. `uploaded` says
    /// whether what a tile of the atlas holds came since that frame was drawn.
    pub fn next(
        &mut self,
        scene: &Scene,
        window: Size<DevicePixels>,
        uploaded: impl Fn(&AtlasTile) -> bool,
    ) -> Damage {
        let grid = Grid {
            columns: squares(window.width),
            rows: squares(window.height),
            window,
        };
        let count = (grid.columns * grid.rows) as usize;
        self.kept &= self.window == window;
        self.window = window;

        // What a renderer shows of these isn't in the scene.
        let unknown = !scene.surfaces.is_empty() || !scene.native_views.is_empty();
        if unknown {
            self.kept = false;
            return Damage::All;
        }
        std::mem::swap(&mut self.last, &mut self.now);
        self.now.items.clear();
        self.forced.clear();
        self.forced.resize(count, false);
        let forced = &mut self.forced;
        items_of(scene, uploaded, &mut self.now.items, |drawn| {
            grid.each(drawn, |square| forced[square] = true);
        });
        grid.fold(&self.now.items, &mut self.now.squares);
        if !std::mem::replace(&mut self.kept, true) {
            return Damage::All;
        }

        let mut changed = self.changed(&self.last.squares);
        let mut moved = None;
        let of = |changed: &[bool]| changed.iter().filter(|changed| **changed).count();
        if of(&changed) as f32 > count as f32 * WORTH_MOVING
            && let Some(found) = self.look_for_moved(&changed, grid)
        {
            grid.fold_moved(&self.last, &found, &mut self.moved);
            let after = self.changed(&self.moved);
            // The copy has its own cost: a quarter less to draw pays for it.
            if of(&after) * 4 < of(&changed) * 3 {
                changed = after;
                moved = Some(found);
            }
        }
        whole_groups(&mut changed, scene, window, grid);
        let squares = of(&changed);
        if squares == 0 && moved.is_none() {
            return Damage::Nothing;
        }
        if squares as f32 > count as f32 * NEARLY_ALL {
            return Damage::All;
        }
        Damage::Parts {
            moved,
            parts: rectangles(&changed, grid),
        }
    }

    fn changed(&self, last: &[u64]) -> Vec<bool> {
        (self.now.squares.iter().zip(last).zip(&self.forced))
            .map(|((now, last), forced)| now != last || *forced)
            .collect()
    }

    /// The part of the last frame that shows in this one somewhere else, as what scrolls does: by how much most of what is
    /// drawn in the squares that changed has moved, up or down or else sideways, and in what it is cut to.
    fn look_for_moved(&mut self, changed: &[bool], grid: Grid) -> Option<Moved> {
        let mut search = std::mem::take(&mut self.search);
        let found = self.moved(&mut search, changed, grid);
        self.search = search;
        found
    }

    fn moved(&self, search: &mut Search, changed: &[bool], grid: Grid) -> Option<Moved> {
        let Search {
            last,
            now,
            places,
            votes,
        } = search;
        let within = |items: &[Item], found: &mut Vec<u32>| {
            found.clear();
            found.extend((0..).zip(items).filter_map(|(index, item)| {
                let mut some = false;
                grid.each(item.drawn, |square| some |= changed[square]);
                some.then_some(index)
            }));
        };
        within(&self.last.items, last);
        within(&self.now.items, now);
        [1, 0].into_iter().find_map(|along| {
            let across = 1 - along;
            let key = |item: &Item| mix(item.number, u64::from(item.at[across].to_bits()));
            places.clear();
            for index in last.iter() {
                let item = &self.last.items[*index as usize];
                let those = places.entry(key(item)).or_default();
                // A letter is in many lines: a few of them say as much as all.
                if those.len() < FEW {
                    those.push((item.at[along], item.mask));
                }
            }
            votes.clear();
            for index in now.iter() {
                let item = &self.now.items[*index as usize];
                for (was, mask) in places.get(&key(item)).into_iter().flatten() {
                    let by = item.at[along] - was;
                    if by != 0. && by.fract() == 0. && *mask == item.mask {
                        *votes
                            .entry((by as i32, sides(mask).map(f32::to_bits)))
                            .or_default() += 1;
                    }
                }
            }
            let ((by, mask), votes) = (votes.drain())
                .max_by_key(|((by, _), votes)| (*votes, std::cmp::Reverse(by.abs())))?;
            if votes < 4 {
                return None;
            }
            let by = if along == 1 { [0, by] } else { [by, 0] };
            grid.moved(mask.map(f32::from_bits), by)
        })
    }
}

/// Where a primitive's sides are: its left, top, right and bottom.
fn sides(bounds: &Bounds<ScaledPixels>) -> [f32; 4] {
    [
        bounds.left().0,
        bounds.top().0,
        bounds.right().0,
        bounds.bottom().0,
    ]
}

/// What `scene` draws, in order; `came` hears where a picture that came since the last frame is.
fn items_of(
    scene: &Scene,
    uploaded: impl Fn(&AtlasTile) -> bool,
    items: &mut Vec<Item>,
    mut came: impl FnMut(Bounds<ScaledPixels>),
) {
    let place = |bounds: Bounds<ScaledPixels>| [bounds.origin.x.0, bounds.origin.y.0];
    // From where the primitive is, so that it is the same wherever that is.
    let from = |mut bounds: Bounds<ScaledPixels>, at: [f32; 2]| {
        bounds.origin.x.0 -= at[0];
        bounds.origin.y.0 -= at[1];
        bounds
    };
    let nowhere = ContentMask::default;
    // How many groups that fade as one what comes next is in: what is under them shows through all of it.
    let mut groups = 0usize;
    // Whether a blur came before: what is over one hides none of what is under it, which shows in the rest of its box.
    let mut blurs = false;
    for batch in scene.batches() {
        match batch {
            PrimitiveBatch::Shadows(range) => items.extend(scene.shadows[range].iter().map(|it| {
                let at = place(it.bounds);
                let alone = Shadow {
                    bounds: from(it.bounds, at),
                    shape_bounds: from(it.shape_bounds, at),
                    element_bounds: from(it.element_bounds, at),
                    content_mask: nowhere(),
                    rounding: Rounding::default(),
                    ..*it
                };
                Item::new(
                    1,
                    number_of(&alone),
                    at,
                    it.drawn(),
                    &it.content_mask,
                    it.rounding,
                )
            })),
            PrimitiveBatch::Quads(range) => items.extend(scene.quads[range].iter().map(|it| {
                let at = place(it.bounds);
                let alone = Quad {
                    bounds: from(it.bounds, at),
                    content_mask: nowhere(),
                    rounding: Rounding::default(),
                    ..*it
                };
                let mut item = Item::new(
                    2,
                    number_of(&alone),
                    at,
                    it.drawn(),
                    &it.content_mask,
                    it.rounding,
                );
                item.plain =
                    (it.plain().filter(|_| groups == 0 && !blurs)).map(|(inside, colour)| {
                        // The pixels all of which are.
                        let [left, top, right, bottom] = sides(&inside);
                        let corner = |x, y| point(ScaledPixels(x), ScaledPixels(y));
                        let inside = Bounds::from_corners(
                            corner(left.ceil(), top.ceil()),
                            corner(right.floor(), bottom.floor()),
                        );
                        (inside, mix(9, bytes_of(&colour, 0)))
                    });
                item
            })),
            PrimitiveBatch::Paths(range) => items.extend(scene.paths[range].iter().map(|it| {
                // Its curves are where they are in the window: it is told by them, and as another wherever else.
                Item::new(
                    3,
                    it.number(),
                    [0.; 2],
                    it.drawn(),
                    &it.paint.content_mask,
                    it.paint.rounding,
                )
            })),
            PrimitiveBatch::Underlines(range) => {
                items.extend(scene.underlines[range].iter().map(|it| {
                    let at = place(it.bounds);
                    let alone = Underline {
                        bounds: from(it.bounds, at),
                        content_mask: nowhere(),
                        rounding: Rounding::default(),
                        ..*it
                    };
                    Item::new(
                        4,
                        number_of(&alone),
                        at,
                        it.drawn(),
                        &it.content_mask,
                        it.rounding,
                    )
                }))
            }
            PrimitiveBatch::MonochromeSprites { range, .. } => {
                items.extend(scene.monochrome_sprites[range].iter().map(|it| {
                    let at = placed(it.bounds, &it.transformation);
                    let alone = MonochromeSprite {
                        bounds: from(it.bounds, at),
                        content_mask: nowhere(),
                        rounding: Rounding::default(),
                        // Which animation moves it is for the scene alone, which has moved it.
                        animation: it.animation.unmoved(),
                        ..*it
                    };
                    let drawn = it.drawn();
                    if uploaded(&it.tile) {
                        came(drawn);
                    }
                    Item::new(
                        5,
                        number_of(&alone),
                        at,
                        drawn,
                        &it.content_mask,
                        it.rounding,
                    )
                }))
            }
            PrimitiveBatch::SubpixelSprites { range, .. } => {
                items.extend(scene.subpixel_sprites[range].iter().map(|it| {
                    let at = placed(it.bounds, &it.transformation);
                    let alone = SubpixelSprite {
                        bounds: from(it.bounds, at),
                        content_mask: nowhere(),
                        rounding: Rounding::default(),
                        ..*it
                    };
                    let drawn = it.drawn();
                    if uploaded(&it.tile) {
                        came(drawn);
                    }
                    Item::new(
                        6,
                        number_of(&alone),
                        at,
                        drawn,
                        &it.content_mask,
                        it.rounding,
                    )
                }))
            }
            PrimitiveBatch::PolychromeSprites { range, .. } => {
                items.extend(scene.polychrome_sprites[range].iter().map(|it| {
                    let at = place(it.bounds);
                    let alone = PolychromeSprite {
                        bounds: from(it.bounds, at),
                        content_mask: nowhere(),
                        rounding: Rounding::default(),
                        ..*it
                    };
                    let drawn = it.drawn();
                    if uploaded(&it.tile) {
                        came(drawn);
                    }
                    Item::new(
                        7,
                        number_of(&alone),
                        at,
                        drawn,
                        &it.content_mask,
                        it.rounding,
                    )
                }))
            }
            PrimitiveBatch::Backdrop(index) => {
                let backdrop = &scene.backdrops[index];
                match backdrop.kind {
                    BackdropKind::Blur => blurs = true,
                    BackdropKind::Keep(_) => groups += 1,
                    BackdropKind::LayBack { .. } => groups = groups.saturating_sub(1),
                }
                let mut number = match backdrop.kind {
                    BackdropKind::Blur => {
                        let cut = mix(
                            bytes_of(&backdrop.content_mask, 0),
                            bytes_of(&backdrop.rounding, 0),
                        );
                        let how = [
                            backdrop.blur_radius.0,
                            backdrop.saturation,
                            backdrop.opacity,
                        ];
                        mix(
                            mix(cut, bytes_of(&how, 0)),
                            bytes_of(&backdrop.corner_radii, 0),
                        )
                    }
                    BackdropKind::Keep(_) => 1,
                    BackdropKind::LayBack { .. } => 2,
                };
                for strip in scene.strips_of(backdrop) {
                    number = mix(number, bytes_of(strip, 0));
                }
                let number = mix(number, bytes_of(&backdrop.bounds, 0));
                let mask = ContentMask {
                    bounds: backdrop.bounds,
                };
                items.push(Item::new(
                    8,
                    number,
                    [0.; 2],
                    backdrop.bounds,
                    &mask,
                    Rounding::default(),
                ));
            }
            PrimitiveBatch::Surfaces(_) | PrimitiveBatch::NativeViews(_) => {}
        }
    }
}

/// Where a glyph is: one that is turned is told by its turn, which is about a point of the window, so it is as another
/// wherever else.
fn placed(bounds: Bounds<ScaledPixels>, turn: &TransformationMatrix) -> [f32; 2] {
    match *turn == TransformationMatrix::unit() {
        true => [bounds.origin.x.0, bounds.origin.y.0],
        false => [0.; 2],
    }
}

impl Item {
    fn new(
        kind: u64,
        number: u64,
        at: [f32; 2],
        drawn: Bounds<ScaledPixels>,
        mask: &ContentMask<ScaledPixels>,
        rounding: Rounding,
    ) -> Item {
        Item {
            number: mix(kind, number),
            at,
            drawn,
            mask: mask.bounds,
            rounding,
            plain: None,
        }
    }

    /// As it shows with the pixels it was drawn in moved.
    fn moved(mut self, by: [i32; 2]) -> Item {
        let by = by.map(|by| by as f32);
        let move_ = |bounds: &mut Bounds<ScaledPixels>| {
            bounds.origin.x.0 += by[0];
            bounds.origin.y.0 += by[1];
        };
        // One that is told by where it is isn't told by where it went: its number is made another's.
        match self.at == [0.; 2] {
            true => self.number = mix(self.number, 1),
            false => self.at = [self.at[0] + by[0], self.at[1] + by[1]],
        }
        move_(&mut self.drawn);
        move_(&mut self.mask);
        move_(&mut self.rounding.bounds);
        if let Some((bounds, _)) = &mut self.plain {
            move_(bounds);
        }
        self
    }

    /// Adds what it shows in the square whose sides these are to `square`, what is drawn there before it.
    fn show(&self, square: &mut u64, sides_of: [f32; 4]) {
        let holds = |bounds: &Bounds<ScaledPixels>| {
            let [left, top, right, bottom] = sides(bounds);
            left <= sides_of[0]
                && top <= sides_of[1]
                && right >= sides_of[2]
                && bottom >= sides_of[3]
        };
        if let Some((bounds, colour)) = &self.plain
            && holds(bounds)
        {
            *square = *colour;
            return;
        }
        let mut number = mix(self.number, pair(self.at[0], self.at[1]));
        // Where it is cut, as far as that shows here.
        if !holds(&self.mask) {
            let [left, top, right, bottom] = sides(&self.mask);
            number = mix(number, pair(left.max(sides_of[0]), top.max(sides_of[1])));
            number = mix(
                number,
                pair(right.min(sides_of[2]), bottom.min(sides_of[3])),
            );
        }
        let radii = &self.rounding.corner_radii;
        let round =
            (radii.top_left.max(radii.top_right)).max(radii.bottom_right.max(radii.bottom_left));
        if round.0 > 0. && !holds(&self.rounding.bounds.dilate(ScaledPixels(-1. - round.0))) {
            number = mix(number, bytes_of(&self.rounding, 0));
        }
        *square = mix(*square, number);
    }
}

impl Grid {
    /// The squares `bounds` is in.
    fn each(self, bounds: Bounds<ScaledPixels>, mut hears: impl FnMut(usize)) {
        let Some([left, top, right, bottom]) = covers(bounds, self) else {
            return;
        };
        for row in top..=bottom {
            for column in left..=right {
                hears((row * self.columns + column) as usize);
            }
        }
    }

    /// Has `item` show in each square of `squares` it is in and that `takes` it.
    fn show(self, item: &Item, squares: &mut [u64], takes: impl Fn(i32, i32) -> bool) {
        let Some([left, top, right, bottom]) = covers(item.drawn, self) else {
            return;
        };
        for row in top..=bottom {
            for column in left..=right {
                if takes(row, column) {
                    let square = &mut squares[(row * self.columns + column) as usize];
                    item.show(square, self.sides_of(row, column));
                }
            }
        }
    }

    fn sides_of(self, row: i32, column: i32) -> [f32; 4] {
        let (right, bottom) = ((column + 1) * SIDE, (row + 1) * SIDE);
        // Those along the window's far sides are cut short by them.
        let (right, bottom) = (
            right.min(self.window.width.0),
            bottom.min(self.window.height.0),
        );
        [column * SIDE, row * SIDE, right, bottom].map(|side| side as f32)
    }

    fn fold(self, items: &[Item], squares: &mut Vec<u64>) {
        squares.clear();
        squares.resize((self.columns * self.rows) as usize, 0);
        for item in items {
            self.show(item, squares, |_, _| true);
        }
    }

    /// The part of a frame cut to `mask` that is still in it moved `by`, in whole squares of where it goes.
    fn moved(self, mask: [f32; 4], by: [i32; 2]) -> Option<Moved> {
        let [left, top, right, bottom] = mask;
        let most = [self.window.width.0, self.window.height.0];
        let (mut to, mut end) = ([0; 2], [0; 2]);
        for (side, (from, till)) in [(left, right), (top, bottom)].into_iter().enumerate() {
            let from = (from.ceil() as i32).clamp(0, most[side]);
            let till = (till.floor() as i32).clamp(0, most[side]);
            let from = from.max(from + by[side]);
            let till = till.min(till + by[side]);
            to[side] = (from + SIDE - 1).div_euclid(SIDE) * SIDE;
            // The last square of a side may be cut short by the window's.
            end[side] = if till >= most[side] {
                most[side]
            } else {
                till.div_euclid(SIDE) * SIDE
            };
            if end[side] <= to[side] {
                return None;
            }
        }
        Some(Moved {
            from: [(to[0] - by[0]) as u32, (to[1] - by[1]) as u32],
            to: to.map(|side| side as u32),
            size: [(end[0] - to[0]) as u32, (end[1] - to[1]) as u32],
        })
    }

    /// The squares of `frame` with a part of its pixels moved: those it is moved to alone are others'.
    fn fold_moved(self, frame: &Frame, moved: &Moved, squares: &mut Vec<u64>) {
        squares.clear();
        squares.extend_from_slice(&frame.squares);
        let by = [0, 1].map(|side| moved.to[side] as i32 - moved.from[side] as i32);
        let [left, top] = moved.to.map(|side| side as i32 / SIDE);
        let right = (moved.to[0] + moved.size[0]).div_ceil(SIDE as u32) as i32;
        let bottom = (moved.to[1] + moved.size[1]).div_ceil(SIDE as u32) as i32;
        let within =
            |row: i32, column: i32| (left..right).contains(&column) && (top..bottom).contains(&row);
        for row in top..bottom {
            squares[(row * self.columns + left) as usize..(row * self.columns + right) as usize]
                .fill(0);
        }
        for item in &frame.items {
            self.show(&item.moved(by), squares, within);
        }
    }
}

impl Scene {
    /// Puts in `part` what this scene draws in any of `parts`, in the order it draws it: a group that fades as one, whole.
    pub fn part(&self, parts: &[[u32; 4]], part: &mut Scene) {
        part.clear();
        part.kept = self.kept;
        let within = |bounds: Bounds<ScaledPixels>| parts.iter().any(|part| touches(bounds, part));
        fn take<T: Drawn + Clone>(
            from: &[T],
            to: &mut Vec<T>,
            within: impl Fn(Bounds<ScaledPixels>) -> bool,
        ) {
            to.extend(from.iter().filter(|it| within(it.drawn())).cloned());
        }
        take(&self.shadows, &mut part.shadows, within);
        take(&self.quads, &mut part.quads, within);
        take(&self.paths, &mut part.paths, within);
        take(&self.underlines, &mut part.underlines, within);
        take(
            &self.monochrome_sprites,
            &mut part.monochrome_sprites,
            within,
        );
        take(&self.subpixel_sprites, &mut part.subpixel_sprites, within);
        take(
            &self.polychrome_sprites,
            &mut part.polychrome_sprites,
            within,
        );
        let backdrops = self.backdrops.iter();
        (part.backdrops).extend(backdrops.filter(|backdrop| within(backdrop.bounds)));
        if !part.backdrops.is_empty() {
            part.strips.extend_from_slice(&self.strips);
        }
    }
}

/// Where a primitive may put ink: no less than the pixels a renderer draws of it.
trait Drawn {
    fn drawn(&self) -> Bounds<ScaledPixels>;
}

/// A pixel more on every side than its bounds say, as a renderer puts some on whole pixels and softens edges, but no pixel
/// that none of what it is cut to is in.
fn round_about(
    bounds: Bounds<ScaledPixels>,
    mask: &ContentMask<ScaledPixels>,
) -> Bounds<ScaledPixels> {
    let [left, top, right, bottom] = sides(&mask.bounds);
    let corner = |x, y| point(ScaledPixels(x), ScaledPixels(y));
    bounds
        .dilate(ScaledPixels(1.))
        .intersect(&Bounds::from_corners(
            corner(left.floor(), top.floor()),
            corner(right.ceil(), bottom.ceil()),
        ))
}

fn turned(
    bounds: Bounds<ScaledPixels>,
    by: &TransformationMatrix,
    mask: &ContentMask<ScaledPixels>,
) -> Bounds<ScaledPixels> {
    // One that leans is drawn a pixel larger, before it is turned.
    round_about(by.transform_bounds(bounds.dilate(ScaledPixels(1.))), mask)
}

impl Drawn for Shadow {
    fn drawn(&self) -> Bounds<ScaledPixels> {
        round_about(self.bounds, &self.content_mask)
    }
}

impl Drawn for Quad {
    fn drawn(&self) -> Bounds<ScaledPixels> {
        round_about(self.bounds, &self.content_mask)
    }
}

impl Drawn for PaintedPath {
    fn drawn(&self) -> Bounds<ScaledPixels> {
        round_about(self.painted(), &self.paint.content_mask)
    }
}

impl Drawn for Underline {
    fn drawn(&self) -> Bounds<ScaledPixels> {
        round_about(self.bounds, &self.content_mask)
    }
}

impl Drawn for MonochromeSprite {
    fn drawn(&self) -> Bounds<ScaledPixels> {
        turned(self.bounds, &self.transformation, &self.content_mask)
    }
}

impl Drawn for SubpixelSprite {
    fn drawn(&self) -> Bounds<ScaledPixels> {
        turned(self.bounds, &self.transformation, &self.content_mask)
    }
}

impl Drawn for PolychromeSprite {
    fn drawn(&self) -> Bounds<ScaledPixels> {
        round_about(self.bounds, &self.content_mask)
    }
}

fn squares(side: DevicePixels) -> i32 {
    (side.0.max(0) as u32).div_ceil(SIDE as u32) as i32
}

/// The squares `bounds` is in, the first and the last of each way: `None` where it is in none.
fn covers(bounds: Bounds<ScaledPixels>, Grid { columns, rows, .. }: Grid) -> Option<[i32; 4]> {
    // What isn't a number is nowhere it could be told of: it is taken to be everywhere.
    let known = |at: f32, else_at: f32| if at.is_nan() { else_at } else { at };
    let (left, top) = (known(bounds.left().0, 0.), known(bounds.top().0, 0.));
    let right = known(bounds.right().0, f32::MAX);
    let bottom = known(bounds.bottom().0, f32::MAX);
    if right <= left || bottom <= top || right <= 0. || bottom <= 0. {
        return None;
    }
    let first = |at: f32| (at.max(0.) / SIDE as f32) as i32;
    let last = |at: f32, most: i32| (((at.ceil() - 1.).max(0.) / SIDE as f32) as i32).min(most - 1);
    let (left, top) = (first(left), first(top));
    let (right, bottom) = (last(right, columns), last(bottom, rows));
    (left <= right && top <= bottom).then_some([left, top, right, bottom])
}

fn touches(bounds: Bounds<ScaledPixels>, part: &[u32; 4]) -> bool {
    let [x, y, width, height] = part.map(|side| side as f32);
    // Told as it is folded: what isn't a number is everywhere.
    !(bounds.left().0 >= x + width
        || bounds.right().0 <= x
        || bounds.top().0 >= y + height
        || bounds.bottom().0 <= y)
}

/// A group that fades as one is drawn from a copy of what is under it, which is made as the frame is drawn, and a blur from
/// all that is under its box: where any of it changes, all of it is drawn again.
fn whole_groups(changed: &mut [bool], scene: &Scene, window: Size<DevicePixels>, grid: Grid) {
    let groups: Vec<[i32; 4]> = (scene.backdrops.iter())
        .filter_map(|backdrop: &Backdrop| {
            let [x, y, width, height] = backdrop.region(window)?;
            let at = point(ScaledPixels(x), ScaledPixels(y));
            let region = Bounds::new(at, size(ScaledPixels(width), ScaledPixels(height)));
            covers(region, grid)
        })
        .collect();
    loop {
        let mut more = false;
        for [left, top, right, bottom] in &groups {
            let squares = (*top..=*bottom).flat_map(|row| {
                (*left..=*right).map(move |column| (row * grid.columns + column) as usize)
            });
            let some = squares.clone().any(|square| changed[square]);
            if some && !squares.clone().all(|square| changed[square]) {
                squares.for_each(|square| changed[square] = true);
                more = true;
            }
        }
        if !more {
            return;
        }
    }
}

/// The squares that changed, as rectangles: the runs of each row, one with those as wide right above it.
fn rectangles(
    changed: &[bool],
    Grid {
        columns,
        rows,
        window,
    }: Grid,
) -> Vec<[u32; 4]> {
    // Each `[left, top, right, bottom]`, in squares, the last left out.
    let mut found: Vec<[i32; 4]> = Vec::new();
    for row in 0..rows {
        let mut column = 0;
        while column < columns {
            let at = |column: i32| changed[(row * columns + column) as usize];
            if !at(column) {
                column += 1;
                continue;
            }
            let start = column;
            while column < columns && at(column) {
                column += 1;
            }
            let above = (found.iter_mut())
                .find(|above| above[0] == start && above[2] == column && above[3] == row);
            match above {
                Some(above) => above[3] = row + 1,
                None => found.push([start, row, column, row + 1]),
            }
        }
    }
    if found.len() > MOST {
        let all = found.iter().fold([columns, rows, 0, 0], |all, one| {
            [
                all[0].min(one[0]),
                all[1].min(one[1]),
                all[2].max(one[2]),
                all[3].max(one[3]),
            ]
        });
        found = vec![all];
    }
    found
        .into_iter()
        .map(|[left, top, right, bottom]| {
            let (x, y) = (left * SIDE, top * SIDE);
            let right = (right * SIDE).min(window.width.0);
            let bottom = (bottom * SIDE).min(window.height.0);
            [x, y, right - x, bottom - y].map(|side| side as u32)
        })
        .collect()
}

const ODD: u64 = 0x9e37_79b9_7f4a_7c15;

/// Two sides as one number.
fn pair(one: f32, two: f32) -> u64 {
    u64::from(one.to_bits()) << 32 | u64::from(two.to_bits())
}

/// Two numbers as one, which way round they are told.
#[inline]
fn mix(one: u64, two: u64) -> u64 {
    let mixed = (one.rotate_left(23) ^ two).wrapping_mul(ODD);
    mixed ^ (mixed >> 29)
}

/// A primitive as a number: all a renderer is told of it but its place in the order, which its first four bytes are.
#[inline]
fn number_of<T: Copy>(primitive: &T) -> u64 {
    bytes_of(primitive, 4)
}

/// The bytes of `it` past the first `skip`, as a number. What it is given is what a renderer uploads as bytes too: made of
/// fields of four bytes alone, with none between them.
#[inline]
fn bytes_of<T: Copy>(it: &T, skip: usize) -> u64 {
    // SAFETY: `it` is that many bytes, and all of them are set, as above.
    let bytes =
        unsafe { std::slice::from_raw_parts(std::ptr::from_ref(it).cast::<u8>(), size_of::<T>()) };
    number_of_bytes(&bytes[skip..])
}

/// Every byte of a frame goes through here each time one is drawn: in four chains side by side, which a processor does at
/// once, where each step of one waits for the step before it.
fn number_of_bytes(bytes: &[u8]) -> u64 {
    let word = |word: &[u8; 8]| u64::from_ne_bytes(*word);
    let (blocks, rest) = bytes.as_chunks::<32>();
    let mut chains = [1, 2, 3, 4].map(|chain| bytes.len() as u64 * 8 + chain);
    for block in blocks {
        let (words, _) = block.as_chunks::<8>();
        for (chain, next) in chains.iter_mut().zip(words) {
            *chain = mix(*chain, word(next));
        }
    }
    let [one, two, three, four] = chains;
    let mut number = mix(mix(one, two), mix(three, four));
    let (words, rest) = rest.as_chunks::<8>();
    for next in words {
        number = mix(number, word(next));
    }
    rest.iter()
        .fold(number, |number, byte| mix(number, u64::from(*byte)))
}

impl PaintedPath {
    fn number(&self) -> u64 {
        fn all<T: Copy>(those: &[T]) -> u64 {
            // SAFETY: as in `bytes_of`.
            number_of_bytes(unsafe {
                std::slice::from_raw_parts(those.as_ptr().cast::<u8>(), size_of_val(those))
            })
        }
        // The shape is shared by the frames that show it, and as large as the path is: it is read once.
        let shape = self.shape_number(|(tiles, curves)| mix(all(tiles), all(curves)));
        mix(bytes_of(&self.paint, 0), shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Hsla, Primitive, black, white};

    const WINDOW: Size<DevicePixels> = Size {
        width: DevicePixels(640),
        height: DevicePixels(480),
    };

    fn boxed(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
        let at = point(ScaledPixels(x), ScaledPixels(y));
        Bounds::new(at, size(ScaledPixels(width), ScaledPixels(height)))
    }

    fn quad(bounds: Bounds<ScaledPixels>, color: Hsla) -> Primitive {
        Primitive::Quad(Quad {
            bounds,
            content_mask: ContentMask { bounds },
            background: color.into(),
            ..Quad::default()
        })
    }

    fn scene(primitives: Vec<Primitive>) -> Scene {
        let mut scene = Scene::default();
        scene.insert_primitive(quad(boxed(0., 0., 640., 480.), white()));
        for primitive in primitives {
            scene.insert_primitive(primitive);
        }
        scene.finish();
        scene
    }

    fn parts(parts: &[[u32; 4]]) -> Damage {
        Damage::Parts {
            moved: None,
            parts: parts.to_vec(),
        }
    }

    fn after(first: Vec<Primitive>, then: Vec<Primitive>) -> Damage {
        let mut squares = Squares::default();
        assert_eq!(squares.next(&scene(first), WINDOW, |_| false), Damage::All);
        squares.next(&scene(then), WINDOW, |_| false)
    }

    #[test]
    fn a_frame_as_it_was_draws_nothing() {
        let one = || vec![quad(boxed(100., 100., 20., 20.), black())];
        assert_eq!(after(one(), one()), Damage::Nothing);
    }

    #[test]
    fn what_moves_is_drawn_where_it_was_and_where_it_is() {
        let at = |x| vec![quad(boxed(x, 70., 20., 20.), black())];
        assert_eq!(
            after(at(70.), at(330.)),
            parts(&[[64, 64, 64, 64], [320, 64, 64, 64]])
        );
    }

    /// The same two boxes, the other over: nothing of either changed but which is seen where they meet.
    #[test]
    fn what_changes_places_with_what_it_is_over_is_drawn_again() {
        let (one, two) = (boxed(70., 70., 40., 40.), boxed(80., 80., 40., 40.));
        let first = vec![quad(one, black()), quad(two, crate::red())];
        let then = vec![quad(two, crate::red()), quad(one, black())];
        assert_eq!(after(first, then), parts(&[[64, 64, 64, 64]]));
    }

    #[test]
    fn a_window_of_another_size_is_drawn_whole() {
        let mut squares = Squares::default();
        squares.next(&scene(vec![]), WINDOW, |_| false);
        let wider = Size {
            width: DevicePixels(641),
            ..WINDOW
        };
        assert_eq!(squares.next(&scene(vec![]), wider, |_| false), Damage::All);
        assert_eq!(
            squares.next(&scene(vec![]), wider, |_| false),
            Damage::Nothing
        );
        squares.forget();
        assert_eq!(squares.next(&scene(vec![]), wider, |_| false), Damage::All);
    }

    /// A picture put in the atlas where another was looks the same in the scene.
    #[test]
    fn a_tile_that_holds_something_else_is_drawn_again() {
        let sprite = || {
            let bounds = boxed(200., 200., 30., 30.);
            let mut sprite = MonochromeSprite {
                order: 0,
                animation: Default::default(),
                tile: AtlasTile {
                    texture_id: crate::AtlasTextureId {
                        index: 0,
                        kind: crate::AtlasTextureKind::Monochrome,
                    },
                    tile_id: crate::TileId(3),
                    padding: 0,
                    bounds: Bounds::default(),
                },
                bounds,
                content_mask: ContentMask { bounds },
                color: black(),
                transformation: TransformationMatrix::unit(),
                rounding: crate::Rounding::default(),
            };
            sprite.tile.bounds.size = size(DevicePixels(30), DevicePixels(30));
            scene(vec![Primitive::MonochromeSprite(sprite)])
        };
        let mut squares = Squares::default();
        squares.next(&sprite(), WINDOW, |_| false);
        assert_eq!(
            squares.next(&sprite(), WINDOW, |tile| tile.tile_id.0 == 3),
            parts(&[[192, 192, 64, 64]])
        );
        assert_eq!(squares.next(&sprite(), WINDOW, |_| false), Damage::Nothing);
    }

    /// A group that fades as one is drawn from a copy of all that is under it.
    #[test]
    fn a_group_that_fades_as_one_is_drawn_again_whole() {
        let region = boxed(64., 64., 256., 128.);
        let group = |kind| {
            Primitive::Backdrop(Backdrop {
                kind,
                bounds: region,
                content_mask: ContentMask { bounds: region },
                ..Backdrop::default()
            })
        };
        let with = |color| {
            vec![
                quad(boxed(70., 70., 10., 10.), color),
                group(BackdropKind::Keep(0)),
                group(BackdropKind::LayBack {
                    group: 0,
                    from: 0,
                    to: 0,
                }),
            ]
        };
        assert_eq!(
            after(with(black()), with(crate::red())),
            parts(&[[64, 64, 256, 128]])
        );
    }

    /// A blur shows what is under all of its box, and nothing round it: a change there has all of the box drawn again, though
    /// something opaque over it hides where it was; one beside it, only itself.
    #[test]
    fn a_blur_is_drawn_again_whole_for_what_is_under_it_alone() {
        let region = boxed(64., 64., 256., 128.);
        let with = |under, beside| {
            vec![
                quad(boxed(70., 70., 10., 10.), under),
                quad(boxed(400., 300., 10., 10.), beside),
                Primitive::Backdrop(Backdrop {
                    blur_radius: 8f32.into(),
                    bounds: region,
                    content_mask: ContentMask { bounds: region },
                    ..Backdrop::default()
                }),
                quad(boxed(64., 64., 64., 64.), crate::blue()),
            ]
        };
        assert_eq!(
            after(with(black(), black()), with(crate::red(), black())),
            parts(&[[64, 64, 256, 128]])
        );
        assert_eq!(
            after(with(black(), black()), with(black(), crate::red())),
            parts(&[[384, 256, 64, 64]])
        );
    }

    /// What is under a group shows through it, an opaque box in it too: as opaque as the group is.
    #[test]
    fn what_changes_under_an_opaque_box_of_a_group_is_drawn_again() {
        let region = boxed(64., 64., 128., 128.);
        let group = |kind| {
            Primitive::Backdrop(Backdrop {
                kind,
                bounds: region,
                content_mask: ContentMask { bounds: region },
                ..Backdrop::default()
            })
        };
        let with = |color| {
            vec![
                quad(boxed(80., 80., 10., 10.), color),
                group(BackdropKind::Keep(0)),
                quad(region, crate::blue()),
                group(BackdropKind::LayBack {
                    group: 0,
                    from: 0,
                    to: 0,
                }),
            ]
        };
        assert_eq!(
            after(with(black()), with(crate::red())),
            parts(&[[64, 64, 128, 128]])
        );
    }

    #[test]
    fn a_part_of_a_scene_is_what_touches_it() {
        let whole = scene(vec![
            quad(boxed(70., 70., 20., 20.), black()),
            quad(boxed(400., 300., 20., 20.), black()),
        ]);
        let mut part = Scene::default();
        whole.part(&[[64, 64, 64, 64]], &mut part);
        assert_eq!(part.quads.len(), 2, "what is behind it all, and the one");
    }

    /// A list in the middle of the window, `by` px down: its lines go with it, and what is round it doesn't.
    #[test]
    fn what_scrolls_is_moved_and_what_comes_with_it_drawn() {
        let pane = boxed(128., 64., 384., 384.);
        let list = |by: f32| {
            let lines = (0..60).map(|line| {
                let bounds = boxed(150., line as f32 * 30. - 600. + by, 40. + line as f32, 12.);
                Primitive::Quad(Quad {
                    bounds,
                    content_mask: ContentMask { bounds: pane },
                    background: black().into(),
                    corner_radii: crate::Corners::all(ScaledPixels(3.)),
                    ..Quad::default()
                })
            });
            let mut all = vec![
                quad(boxed(10., 10., 30., 30.), black()),
                quad(pane, crate::red()),
            ];
            all.extend(lines);
            all
        };
        let Damage::Parts { moved, parts } = after(list(0.), list(-40.)) else {
            panic!("only some of it is drawn");
        };
        assert_eq!(
            moved,
            Some(Moved {
                from: [128, 104],
                to: [128, 64],
                size: [384, 320],
            })
        );
        assert_eq!(parts, [[128, 384, 128, 64]], "the row that came");
    }
}
