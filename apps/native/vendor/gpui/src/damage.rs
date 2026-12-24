//! What changed from one frame to the next, told from the two scenes alone, for a renderer that keeps its last frame and
//! draws only that.
//!
//! The window is cut into squares. All that is drawn in a square is folded into one number, in the order it is drawn, so a
//! square whose number is what it was is drawn as it was: whatever moved, came, went, changed colour or changed places in
//! it changes the number. No one that paints has to say what they changed.

use crate::{
    AtlasTile, Backdrop, BackdropKind, Bounds, ContentMask, DevicePixels, MonochromeSprite,
    PaintedPath, PolychromeSprite, PrimitiveBatch, Quad, ScaledPixels, Scene, Shadow, Size,
    SubpixelSprite, TransformationMatrix, Underline, point, size,
};

/// The side of a square, in device pixels: that of the tiles a software renderer draws in, so what is around a change
/// costs it nothing.
const SIDE: i32 = 64;

/// How many rectangles a change is drawn in: with more, they are drawn as the one that holds them all.
const MOST: usize = 12;

/// How much of the window may change before all of it is drawn: past that, keeping the rest saves less than it costs.
const NEARLY_ALL: f32 = 0.85;

/// What a renderer has to draw again of the frame it kept.
#[derive(Clone, Debug, PartialEq)]
pub enum Damage {
    /// Nothing: the frame is as it was.
    Nothing,
    /// What is in these, which don't overlap, each `[x, y, width, height]` in device pixels.
    Parts(Vec<[u32; 4]>),
    /// All of it.
    All,
}

impl Damage {
    /// How much of a window this large is drawn again.
    pub fn share(&self, window: Size<DevicePixels>) -> f32 {
        match self {
            Damage::Nothing => 0.,
            Damage::All => 1.,
            Damage::Parts(parts) => {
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
    /// Whether `last` is of a frame that is kept.
    kept: bool,
    last: Vec<u64>,
    now: Vec<u64>,
    /// Those drawn again, whatever their numbers say.
    forced: Vec<bool>,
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
        let (columns, rows) = (squares(window.width), squares(window.height));
        let count = (columns * rows) as usize;
        self.kept &= self.window == window;
        self.window = window;
        std::mem::swap(&mut self.last, &mut self.now);
        self.now.clear();
        self.now.resize(count, 0);
        self.forced.clear();
        self.forced.resize(count, false);

        // What a renderer shows of these isn't in the scene; and a blur shows what is round it.
        let unknown = !scene.surfaces.is_empty()
            || !scene.native_views.is_empty()
            || (scene.backdrops.iter()).any(|backdrop| backdrop.kind == BackdropKind::Blur);
        if unknown {
            self.kept = false;
            return Damage::All;
        }
        self.fold(scene, columns, rows, uploaded);
        if !std::mem::replace(&mut self.kept, true) || self.last.len() != count {
            return Damage::All;
        }
        let mut changed: Vec<bool> = (self.now.iter().zip(&self.last).zip(&self.forced))
            .map(|((now, last), forced)| now != last || *forced)
            .collect();
        whole_groups(&mut changed, scene, window, columns, rows);
        let squares = changed.iter().filter(|changed| **changed).count();
        if squares == 0 {
            return Damage::Nothing;
        }
        if squares as f32 > count as f32 * NEARLY_ALL {
            return Damage::All;
        }
        Damage::Parts(rectangles(&changed, columns, rows, window))
    }

    fn fold(
        &mut self,
        scene: &Scene,
        columns: i32,
        rows: i32,
        uploaded: impl Fn(&AtlasTile) -> bool,
    ) {
        let Squares { now, forced, .. } = self;
        let mut put = |kind: u64, bounds: Bounds<ScaledPixels>, number: u64, force: bool| {
            let Some([left, top, right, bottom]) = covers(bounds, columns, rows) else {
                return;
            };
            let number = mix(kind, number);
            for row in top..=bottom {
                let first = (row * columns) as usize;
                let row = first + left as usize..=first + right as usize;
                for square in &mut now[row.clone()] {
                    *square = mix(*square, number);
                }
                if force {
                    forced[row].fill(true);
                }
            }
        };
        for batch in scene.batches() {
            match batch {
                PrimitiveBatch::Shadows(range) => {
                    for it in &scene.shadows[range] {
                        put(1, it.drawn(), number_of(it), false);
                    }
                }
                PrimitiveBatch::Quads(range) => {
                    for it in &scene.quads[range] {
                        put(2, it.drawn(), number_of(it), false);
                    }
                }
                PrimitiveBatch::Paths(range) => {
                    for it in &scene.paths[range] {
                        put(3, it.drawn(), it.number(), false);
                    }
                }
                PrimitiveBatch::Underlines(range) => {
                    for it in &scene.underlines[range] {
                        put(4, it.drawn(), number_of(it), false);
                    }
                }
                PrimitiveBatch::MonochromeSprites { range, .. } => {
                    for it in &scene.monochrome_sprites[range] {
                        // Which animation moves it is for the scene alone, which has moved it.
                        let mut it = *it;
                        it.animation = it.animation.unmoved();
                        put(5, it.drawn(), number_of(&it), uploaded(&it.tile));
                    }
                }
                PrimitiveBatch::SubpixelSprites { range, .. } => {
                    for it in &scene.subpixel_sprites[range] {
                        put(6, it.drawn(), number_of(it), uploaded(&it.tile));
                    }
                }
                PrimitiveBatch::PolychromeSprites { range, .. } => {
                    for it in &scene.polychrome_sprites[range] {
                        put(7, it.drawn(), number_of(it), uploaded(&it.tile));
                    }
                }
                PrimitiveBatch::Backdrop(index) => {
                    let backdrop = &scene.backdrops[index];
                    let mut number = match backdrop.kind {
                        BackdropKind::Blur => 0,
                        BackdropKind::Keep(_) => 1,
                        BackdropKind::LayBack { .. } => 2,
                    };
                    for strip in scene.strips_of(backdrop) {
                        number = mix(number, bytes_of(strip, 0));
                    }
                    put(
                        8,
                        backdrop.bounds,
                        mix(number, bytes_of(&backdrop.bounds, 0)),
                        false,
                    );
                }
                PrimitiveBatch::Surfaces(_) | PrimitiveBatch::NativeViews(_) => {}
            }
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

/// A pixel more on every side than its bounds say, as a renderer puts some on whole pixels and softens edges, but nothing
/// past what it is cut to.
fn round_about(
    bounds: Bounds<ScaledPixels>,
    mask: &ContentMask<ScaledPixels>,
) -> Bounds<ScaledPixels> {
    bounds
        .dilate(ScaledPixels(1.))
        .intersect(&mask.bounds.dilate(ScaledPixels(1.)))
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
fn covers(bounds: Bounds<ScaledPixels>, columns: i32, rows: i32) -> Option<[i32; 4]> {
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

/// A group that fades as one is drawn from a copy of what is under it, which is made as the frame is drawn: where any of it
/// changes, all of it is drawn again.
fn whole_groups(
    changed: &mut [bool],
    scene: &Scene,
    window: Size<DevicePixels>,
    columns: i32,
    rows: i32,
) {
    let groups: Vec<[i32; 4]> = (scene.backdrops.iter())
        .filter_map(|backdrop: &Backdrop| {
            let [x, y, width, height] = backdrop.region(window)?;
            let at = point(ScaledPixels(x), ScaledPixels(y));
            let region = Bounds::new(at, size(ScaledPixels(width), ScaledPixels(height)));
            covers(region, columns, rows)
        })
        .collect();
    loop {
        let mut more = false;
        for [left, top, right, bottom] in &groups {
            let squares = (*top..=*bottom).flat_map(|row| {
                (*left..=*right).map(move |column| (row * columns + column) as usize)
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
    columns: i32,
    rows: i32,
    window: Size<DevicePixels>,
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

fn number_of_bytes(bytes: &[u8]) -> u64 {
    let (words, rest) = bytes.as_chunks::<8>();
    let mut number = bytes.len() as u64;
    for word in words {
        number = mix(number, u64::from_ne_bytes(*word));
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
        let (tiles, curves) = self.shape();
        mix(mix(bytes_of(&self.paint, 0), all(tiles)), all(curves))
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
            Damage::Parts(vec![[64, 64, 64, 64], [320, 64, 64, 64]])
        );
    }

    /// The same two boxes, the other over: nothing of either changed but which is seen where they meet.
    #[test]
    fn what_changes_places_with_what_it_is_over_is_drawn_again() {
        let (one, two) = (boxed(70., 70., 40., 40.), boxed(80., 80., 40., 40.));
        let first = vec![quad(one, black()), quad(two, crate::red())];
        let then = vec![quad(two, crate::red()), quad(one, black())];
        assert_eq!(after(first, then), Damage::Parts(vec![[64, 64, 64, 64]]));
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
            Damage::Parts(vec![[192, 192, 64, 64]])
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
            Damage::Parts(vec![[64, 64, 256, 128]])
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
}
