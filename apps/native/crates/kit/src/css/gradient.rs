//! A background's gradients, painted under what the element holds and over its colour: worked out once for a box's
//! size ([`layers::pixels`]) and kept as a picture, for as long as something draws it.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    sync::Arc,
};

use gpui_kit::{
    App, Bounds, Corners, Element, ElementId, Global, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, RenderImage, Style, Window, point, px,
};

use super::{
    Len,
    value::layers::{self, Layer},
};

/// The layers of a box, laid in its padding box and painted to the edge of its border.
pub struct Layers {
    pub layers: Vec<Layer>,
    pub masks: Vec<Layer>,
    /// Its border's widths: top, right, bottom, left.
    pub border: [f32; 4],
    /// Its corners: top left, top right, bottom right, bottom left.
    pub radius: [Option<Len>; 4],
    pub em: f32,
}

/// The pictures worked out so far, by what they are and their size in device pixels, and when each was last drawn.
#[derive(Default)]
struct Drawn {
    pictures: HashMap<(u64, u32, u32), (Arc<RenderImage>, u64)>,
    bytes: usize,
    turn: u64,
}

impl Global for Drawn {}

/// How many bytes of pictures are kept: a few screens' worth, so a window resized lets the sizes it passed go.
const KEPT: usize = 48 << 20;

/// The picture for `key`, kept or worked out now.
fn drawn(
    key: (u64, u32, u32),
    work: impl FnOnce() -> Vec<u8>,
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    let kept = cx.default_global::<Drawn>();
    kept.turn += 1;
    let turn = kept.turn;
    if let Some((image, last)) = kept.pictures.get_mut(&key) {
        *last = turn;
        return Some(image.clone());
    }
    let (_, width, height) = key;
    let buffer = image::RgbaImage::from_raw(width, height, work())?;
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
    kept.pictures.insert(key, (image.clone(), turn));
    let size = |(_, width, height): &(u64, u32, u32)| *width as usize * *height as usize * 4;
    kept.bytes += size(&key);
    let mut gone = Vec::new();
    while kept.bytes > KEPT && kept.pictures.len() > 1 {
        let Some(oldest) = kept
            .pictures
            .iter()
            .min_by_key(|(_, (_, last))| *last)
            .map(|(key, _)| *key)
        else {
            break;
        };
        kept.bytes -= size(&oldest);
        gone.extend(kept.pictures.remove(&oldest));
    }
    for (image, _) in gone {
        cx.drop_image(image, None);
    }
    Some(image)
}

/// How many pictures are kept.
#[cfg(all(test, feature = "test-support"))]
pub(super) fn kept(cx: &mut App) -> usize {
    cx.default_global::<Drawn>().pictures.len()
}

impl Element for Layers {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style {
            position: gpui_kit::Position::Absolute,
            ..Style::default()
        };
        style.inset = gpui_kit::Edges::all(px(0.).into());
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let [top, right, bottom, left] = self.border.map(px);
        let scale = window.scale_factor();
        // The box as its colour is painted: on the device's pixels.
        let snap = |at: Pixels| (f32::from(at) * scale + 0.5).floor();
        let (x, y) = (snap(bounds.left() - left), snap(bounds.top() - top));
        let (width, height) = (
            (snap(bounds.right() + right) - x).max(0.) as u32,
            (snap(bounds.bottom() + bottom) - y).max(0.) as u32,
        );
        if width == 0 || height == 0 || self.layers.is_empty() {
            return;
        }
        let border = [f32::from(left), f32::from(top)];
        let size = [
            width as f32 / scale - border[0] - f32::from(right),
            height as f32 / scale - border[1] - f32::from(bottom),
        ];
        let mut hasher = DefaultHasher::new();
        (&self.layers, &self.masks).hash(&mut hasher);
        (border.map(f32::to_bits), self.em.to_bits(), scale.to_bits()).hash(&mut hasher);
        let work = || {
            let area = (width, height);
            layers::pixels(
                &self.layers,
                &self.masks,
                size,
                border,
                self.em,
                scale,
                area,
            )
        };
        let Some(image) = drawn((hasher.finish(), width, height), work, cx) else {
            return;
        };
        let at = Bounds::new(
            point(px(x / scale), px(y / scale)),
            gpui_kit::size(px(width as f32 / scale), px(height as f32 / scale)),
        );
        let side = at.size.width.min(at.size.height);
        let [top_left, top_right, bottom_right, bottom_left] = self.radius.map(|radius| {
            match radius {
                Some(Len::Percent(share)) => side * share,
                Some(len) => px(len.px(self.em).unwrap_or(0.)),
                None => px(0.),
            }
            .min(side / 2.)
        });
        let corners = Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        };
        let _ = window.paint_image(at, at, corners, image, 0, false);
    }
}
