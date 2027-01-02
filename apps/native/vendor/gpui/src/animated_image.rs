//! A picture that moves, as a browser keeps one: its bytes as they came, the frame shown and the one after it.
//!
//! A GIF, a WebP or an APNG of a few megabytes is hundreds decoded, a frame at a time. Its frames are drawn one on
//! another, so they are decoded in order, off the window's thread, each as the one before it is shown, and again from the
//! bytes where the last round ends. What isn't in sight isn't decoded, and keeps only the frame it stands at.

use crate::{
    App, BackgroundExecutor, DevicePixels, EntityId, Size, Task, Window, WindowId,
    fitted_image::MOST, size,
};
use anyhow::{Context as _, Result};
use futures::{FutureExt as _, channel::oneshot, future::Shared};
use gpui_scheduler::Instant;
use image::{
    AnimationDecoder, Frame, Frames, ImageDecoder as _, ImageResult, Limits, Rgba,
    codecs::{
        gif::GifDecoder,
        png::{ApngDecoder, PngDecoder},
        webp::WebPDecoder,
    },
    metadata::LoopCount,
};
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    io::Cursor,
    sync::{Arc, Weak},
    time::Duration,
};

/// How long one that isn't seen keeps its place in its bytes, so one scrolled past and back goes on at once.
const LINGER: Duration = Duration::from_secs(1);

/// A frame that asks for less is shown this long, as browsers have it: such a delay was never meant.
const LEAST_DELAY: Duration = Duration::from_millis(10);
const UNSAID_DELAY: Duration = Duration::from_millis(100);

type Bytes = Arc<[u8]>;

/// A decoder part way through a round.
struct Walk(Frames<'static>);

// SAFETY: `open` alone makes one, of the decoders below reading `Bytes`. What `image` boxes of one is that decoder and the
// pixels it draws on, which may go from thread to thread as the decoder may; the box alone doesn't say so.
unsafe impl Send for Walk {}

const _: () = {
    const fn goes<T: Send>() {}
    goes::<GifDecoder<Cursor<Bytes>>>();
    goes::<WebPDecoder<Cursor<Bytes>>>();
    goes::<ApngDecoder<Cursor<Bytes>>>();
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AnimatedFormat {
    Gif,
    WebP,
    Png,
}

pub(crate) struct AnimatedImage {
    bytes: Bytes,
    format: AnimatedFormat,
    /// How many rounds it plays before it stays at its last frame: for ever where there is no number.
    rounds: Option<u32>,
    size: Size<DevicePixels>,
    state: Mutex<State>,
}

struct State {
    shown: Arc<Frame>,
    /// How many frames were shown before this one: what tells its tile in the atlas from the last one's.
    count: usize,
    /// When it was first shown, while it plays.
    since: Option<Instant>,
    /// When it was last drawn in sight.
    seen: Option<Instant>,
    next: Next,
    /// Where the frame to decode next stands, and the decoder that is there, unless it was let go.
    place: Place,
    frames: Option<Walk>,
    /// Who draws a view again when its next frame is due: one for each view that shows it.
    wakes: HashMap<(WindowId, EntityId), (Instant, Task<()>)>,
}

enum Next {
    /// To decode.
    Unread,
    Decoding(Shared<Task<()>>),
    /// Decoded, and where it stands.
    Ready(Arc<Frame>, Place),
    /// It has played all its rounds.
    Over,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Place {
    round: u32,
    /// How many frames of the round are before it.
    at: usize,
}

struct Decoded {
    frame: Option<Arc<Frame>>,
    /// Where the frame was, and where the one after it is.
    from: Place,
    place: Place,
    frames: Option<Walk>,
}

impl AnimatedImage {
    /// The picture of these bytes, or `None` where it has one frame alone.
    pub(crate) fn new(bytes: &[u8], format: AnimatedFormat) -> Result<Option<Arc<Self>>> {
        let bytes = Bytes::from(bytes);
        let Some((frames, rounds)) = open(&bytes, format)? else {
            return Ok(None);
        };
        let first = decode(&bytes, format, rounds, Some(frames), Place::default());
        let shown = first.frame.context("no frame could be decoded")?;
        // A round that ends after one frame has nothing to move.
        let second = decode(&bytes, format, Some(1), first.frames, first.place);
        if second.frame.is_none() {
            return Ok(None);
        }
        let (width, height) = shown.buffer().dimensions();
        Ok(Some(Arc::new(Self {
            bytes,
            format,
            rounds,
            size: size(width.into(), height.into()),
            state: Mutex::new(State {
                shown,
                count: 0,
                since: None,
                seen: None,
                // Not in sight yet, as one far down a page may never be: it keeps the frame it stands at alone.
                next: Next::Unread,
                place: second.from,
                frames: None,
                wakes: HashMap::default(),
            }),
        })))
    }

    pub(crate) fn size(&self) -> Size<DevicePixels> {
        self.size
    }

    /// The frame it stands at, and how many were shown before it.
    pub(crate) fn shown(&self) -> (Arc<Frame>, usize) {
        let state = self.state.lock();
        (state.shown.clone(), state.count)
    }

    /// Goes on to the next frame where it is due, as it is drawn in sight in the current view, and has that view drawn
    /// again for the one after.
    pub(crate) fn play(self: &Arc<Self>, window: &mut Window, cx: &mut App) {
        let executor = cx.background_executor().clone();
        let Some(due) = self.advance(executor.now(), &executor) else {
            return;
        };
        let view = window.current_view();
        let key = (window.window_handle().window_id(), view);
        let mut state = self.state.lock();
        if state.wakes.get(&key).is_some_and(|(at, _)| *at == due) {
            return;
        }
        let decoding = match &state.next {
            Next::Decoding(task) => Some(task.clone()),
            _ => None,
        };
        let this = Arc::downgrade(self);
        let task = window.spawn(cx, async move |cx| {
            if let Some(decoding) = decoding {
                decoding.await;
            }
            executor
                .timer(due.saturating_duration_since(executor.now()))
                .await;
            // A window no one sees draws nothing: it goes on once one does.
            let (shown, is_shown) = oneshot::channel();
            let mut shown = Some(shown);
            let waits = cx.update(|window, _| {
                (!window.is_visible()).then(|| {
                    window.observe_window_visibility(move |visibility, _, _| {
                        if visibility.is_visible()
                            && let Some(shown) = shown.take()
                        {
                            shown.send(()).ok();
                        }
                    })
                })
            });
            if let Ok(Some(_waits)) = waits {
                rest(&this, None);
                is_shown.await.ok();
            }
            if cx.update(|_, cx| cx.notify(view)).is_err() {
                return;
            }
            // Where it is still drawn in sight, that took this task's place: what is left is what no one sees.
            executor.timer(LINGER).await;
            rest(&this, Some(executor.now()));
        });
        state.wakes.insert(key, (due, task));
    }

    /// Leaves it at the frame it stands at.
    pub(crate) fn stay(&self) {
        let mut state = self.state.lock();
        state.since = None;
        state.wakes.clear();
    }

    /// Shows the next frame where this one's time is up and it is there, sees to the one after, and gives back when this
    /// one's time is up: `None` where it is the last there is.
    fn advance(self: &Arc<Self>, now: Instant, executor: &BackgroundExecutor) -> Option<Instant> {
        let mut state = self.state.lock();
        state.seen = Some(now);
        let mut since = *state.since.get_or_insert(now);
        let due = since + delay(&state.shown);
        if now >= due {
            match std::mem::replace(&mut state.next, Next::Unread) {
                Next::Ready(frame, _) => {
                    // Its time runs from when it was due, unless it is over already: then nothing is skipped.
                    since = if now < due + delay(&frame) { due } else { now };
                    state.shown = frame;
                    state.count = state.count.wrapping_add(1);
                    state.since = Some(since);
                }
                next => state.next = next,
            }
        }
        match state.next {
            Next::Unread => {
                let (bytes, format, rounds) = (self.bytes.clone(), self.format, self.rounds);
                let (frames, place) = (state.frames.take(), state.place);
                let this = Arc::downgrade(self);
                let task = executor.spawn(async move {
                    let decoded = decode(&bytes, format, rounds, frames, place);
                    if let Some(this) = this.upgrade() {
                        this.state.lock().take(decoded);
                    }
                });
                state.next = Next::Decoding(task.shared());
            }
            Next::Over => return None,
            Next::Decoding(_) | Next::Ready(..) => {}
        }
        Some(since + delay(&state.shown))
    }

    /// How many frames it holds decoded, but what its decoder draws them on.
    #[cfg(test)]
    fn held(&self) -> (usize, bool) {
        let state = self.state.lock();
        let next = matches!(state.next, Next::Ready(..));
        (1 + usize::from(next), state.frames.is_some())
    }
}

/// Lets go of all but the frame it stands at, where it was last seen before `LINGER` ago, or now.
fn rest(this: &Weak<AnimatedImage>, now: Option<Instant>) {
    let Some(this) = this.upgrade() else { return };
    let mut state = this.state.lock();
    let seen = state.seen.zip(now);
    if seen.is_some_and(|(seen, now)| now.saturating_duration_since(seen) < LINGER) {
        return;
    }
    match std::mem::replace(&mut state.next, Next::Unread) {
        Next::Ready(_, place) => state.place = place,
        next => {
            // What is being decoded comes back to it, and is shown once it is seen.
            state.next = next;
            return;
        }
    }
    state.frames = None;
    state.since = None;
}

impl State {
    fn take(&mut self, decoded: Decoded) {
        self.place = decoded.place;
        self.frames = decoded.frames;
        self.next = match decoded.frame {
            Some(frame) => Next::Ready(frame, decoded.from),
            None => Next::Over,
        };
    }
}

fn delay(frame: &Frame) -> Duration {
    match Duration::from(frame.delay()) {
        delay if delay <= LEAST_DELAY => UNSAID_DELAY,
        delay => delay,
    }
}

/// Its frames from the first, and how many rounds of them it plays; `None` for a picture its format says doesn't move.
fn open(bytes: &Bytes, format: AnimatedFormat) -> Result<Option<(Walk, Option<u32>)>> {
    fn of(decoder: impl AnimationDecoder<'static>) -> (Walk, Option<u32>) {
        let rounds = match decoder.loop_count() {
            LoopCount::Infinite => None,
            LoopCount::Finite(rounds) => Some(rounds.get()),
        };
        (Walk(decoder.into_frames()), rounds)
    }
    let source = Cursor::new(bytes.clone());
    // A frame says its own size, which no decoder but this holds to the picture's.
    let mut limits = Limits::no_limits();
    limits.max_alloc = Some(MOST);
    Ok(match format {
        AnimatedFormat::Gif => {
            let mut decoder = GifDecoder::new(source)?;
            decoder.set_limits(limits)?;
            let (frames, _) = of(decoder);
            Some((frames, gif_rounds(bytes)))
        }
        AnimatedFormat::WebP => {
            let mut decoder = WebPDecoder::new(source)?;
            if !decoder.has_animation() {
                return Ok(None);
            }
            let _ = decoder.set_background_color(Rgba([0, 0, 0, 0]));
            Some(of(decoder))
        }
        AnimatedFormat::Png => {
            let decoder = PngDecoder::with_limits(source, limits)?;
            // One of 16 bits a channel can't be read a frame at a time.
            if !decoder.is_apng()? || decoder.color_type().bytes_per_pixel() > 4 {
                return Ok(None);
            }
            Some(of(decoder.apng()?))
        }
    })
}

/// How many rounds a GIF plays: one where it doesn't say, and one more than it says, as browsers have it; 0 is for ever.
/// The decoder tells neither from the other.
fn gif_rounds(bytes: &[u8]) -> Option<u32> {
    const SAYS: &[u8] = b"\x21\xFF\x0BNETSCAPE2.0\x03\x01";
    let said = bytes
        .windows(SAYS.len() + 2)
        .find(|window| window.starts_with(SAYS))
        .map(|window| u16::from_le_bytes([window[SAYS.len()], window[SAYS.len() + 1]]));
    match said {
        None => Some(1),
        Some(0) => None,
        Some(again) => Some(u32::from(again) + 1),
    }
}

/// The frame at `place`, from a decoder that stands there or from the bytes; none where its rounds are over.
fn decode(
    bytes: &Bytes,
    format: AnimatedFormat,
    rounds: Option<u32>,
    mut frames: Option<Walk>,
    mut place: Place,
) -> Decoded {
    loop {
        let mut walk = match frames.take() {
            Some(walk) => walk,
            None => match open(bytes, format) {
                Ok(Some((mut walk, _))) => {
                    // Each is drawn on the ones before it.
                    walk.0.by_ref().take(place.at).for_each(drop);
                    walk
                }
                _ => return Decoded::over(place),
            },
        };
        match walk.0.next() {
            Some(Ok(mut frame)) => {
                // GPUI draws BGRA.
                for pixel in frame.buffer_mut().chunks_exact_mut(4) {
                    pixel.swap(0, 2);
                }
                return Decoded {
                    frame: Some(Arc::new(frame)),
                    from: place,
                    place: Place {
                        at: place.at + 1,
                        ..place
                    },
                    frames: Some(walk),
                };
            }
            // One cut short plays what there is of it.
            ended => {
                log_error(ended);
                if place.at == 0 || rounds.is_some_and(|rounds| place.round + 1 >= rounds) {
                    return Decoded::over(place);
                }
                place = Place {
                    round: place.round.wrapping_add(1),
                    at: 0,
                };
            }
        }
    }
}

fn log_error(ended: Option<ImageResult<Frame>>) {
    if let Some(Err(error)) = ended {
        log::debug!("a frame that can't be decoded ends its round: {error}");
    }
}

impl Decoded {
    fn over(place: Place) -> Self {
        Self {
            frame: None,
            from: place,
            place,
            frames: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AnyWindowHandle, AppContext as _, Context, IntoElement, ParentElement as _, Pixels, Render,
        RenderImage, Styled as _, TestAppContext, WindowVisibility, div, img, px,
    };
    use image::{
        ImageBuffer,
        codecs::gif::{GifEncoder, Repeat},
    };

    /// Three frames of one colour each, red, green and blue, 50 ms each, played twice.
    #[rustfmt::skip]
    const APNG: &[u8] = &[137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82,0,0,0,4,0,0,0,4,8,6,0,0,0,169,241,158,126,0,0,0,8,97,99,84,76,0,0,0,3,0,0,0,2,32,227,219,236,0,0,0,26,102,99,84,76,0,0,0,0,0,0,0,4,0,0,0,4,0,0,0,0,0,0,0,0,0,1,0,20,0,0,65,202,141,155,0,0,0,21,73,68,65,84,120,156,99,252,207,192,240,159,1,9,48,49,160,1,194,2,0,131,209,2,6,2,144,239,88,0,0,0,26,102,99,84,76,0,0,0,1,0,0,0,4,0,0,0,4,0,0,0,0,0,0,0,0,0,1,0,20,0,0,218,185,103,79,0,0,0,25,102,100,65,84,0,0,0,2,120,156,99,100,248,207,240,159,1,9,48,49,160,1,194,2,0,130,210,2,6,76,112,157,166,0,0,0,26,102,99,84,76,0,0,0,3,0,0,0,4,0,0,0,4,0,0,0,0,0,0,0,0,0,1,0,20,0,0,55,47,180,166,0,0,0,25,102,100,65,84,0,0,0,4,120,156,99,100,96,248,255,159,1,9,48,49,160,1,194,2,0,129,211,2,6,62,82,97,255,0,0,0,0,73,69,78,68,174,66,96,130];
    #[rustfmt::skip]
    const WEBP: &[u8] = &[82,73,70,70,180,0,0,0,87,69,66,80,86,80,56,88,10,0,0,0,2,0,0,0,3,0,0,3,0,0,65,78,73,77,6,0,0,0,0,0,0,0,2,0,65,78,77,70,40,0,0,0,0,0,0,0,0,0,3,0,0,3,0,0,50,0,0,2,86,80,56,76,15,0,0,0,47,3,192,0,0,7,16,253,143,254,7,34,162,255,1,0,65,78,77,70,40,0,0,0,0,0,0,0,0,0,3,0,0,3,0,0,50,0,0,0,86,80,56,76,15,0,0,0,47,3,192,0,0,7,208,255,136,254,7,34,162,255,1,0,65,78,77,70,40,0,0,0,0,0,0,0,0,0,3,0,0,3,0,0,50,0,0,0,86,80,56,76,15,0,0,0,47,3,192,0,0,7,16,209,255,254,7,34,162,255,1,0];

    const DELAY: Duration = Duration::from_millis(40);

    /// A GIF of a square crossing it on what is behind, clear at its edge.
    fn gif(count: u32, repeat: Option<Repeat>) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            if let Some(repeat) = repeat {
                encoder.set_repeat(repeat).unwrap();
            }
            for at in 0..count {
                let picture =
                    ImageBuffer::from_fn(20, 10, |x, y| match (x + y * 20) % count == at {
                        true => Rgba([255, 255, 255, 255]),
                        false if x == 0 => Rgba([0, 0, 0, 0]),
                        false => Rgba([(at * 2) as u8, 40, 90, 255]),
                    });
                let delay = image::Delay::from_saturating_duration(DELAY);
                encoder
                    .encode_frame(Frame::from_parts(picture, 0, 0, delay))
                    .unwrap();
            }
        }
        bytes
    }

    /// Every frame, decoded at once, as GPUI draws them.
    fn full(bytes: &[u8]) -> Vec<Vec<u8>> {
        let frames = GifDecoder::new(Cursor::new(bytes)).unwrap().into_frames();
        frames
            .map(|frame| {
                let mut pixels = frame.unwrap().into_buffer().into_raw();
                pixels
                    .chunks_exact_mut(4)
                    .for_each(|pixel| pixel.swap(0, 2));
                pixels
            })
            .collect()
    }

    struct Shows {
        image: Arc<RenderImage>,
        left: Pixels,
    }

    impl Render for Shows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .relative()
                .child(img(self.image.clone()).absolute().top_0().left(self.left))
        }
    }

    fn picture(bytes: &[u8], format: AnimatedFormat) -> Arc<AnimatedImage> {
        AnimatedImage::new(bytes, format)
            .unwrap()
            .expect("it moves")
    }

    fn open(
        animation: &Arc<AnimatedImage>,
        left: f32,
        cx: &mut TestAppContext,
    ) -> (crate::WindowHandle<Shows>, Arc<RenderImage>) {
        let image = Arc::new(RenderImage::animated(animation.clone()));
        let shows = image.clone();
        let window = cx.add_window(move |_, _| Shows {
            image: shows,
            left: px(left),
        });
        cx.run_until_parked();
        (window, image)
    }

    fn after(time: Duration, cx: &mut TestAppContext) {
        cx.executor().advance_clock(time);
        cx.run_until_parked();
    }

    fn drawn(window: AnyWindowHandle, image: &RenderImage, cx: &mut TestAppContext) -> Vec<usize> {
        let id = image.id;
        cx.update_window(window, |_, window, _| {
            (0..1000)
                .filter(|frame| window.has_image_frame_atlas_entry(id, *frame))
                .collect()
        })
        .unwrap()
    }

    /// A picture of a hundred frames holds two at most, and each it draws is what decoding them all gives, round after
    /// round; the atlas holds the one drawn alone.
    #[gpui::test]
    fn each_frame_is_a_full_decode_s_with_few_held(cx: &mut TestAppContext) {
        let bytes = gif(100, Some(Repeat::Infinite));
        let full = full(&bytes);
        assert_eq!(full.len(), 100);
        let animation = picture(&bytes, AnimatedFormat::Gif);
        // Until it is in sight, the one it stands at.
        assert_eq!(animation.held(), (1, false));
        let (window, image) = open(&animation, 0., cx);
        for step in 0..230 {
            let (shown, count) = animation.shown();
            assert_eq!(count, step);
            assert!(shown.buffer().as_raw() == &full[step % 100], "frame {step}");
            assert!(animation.held().0 <= 2);
            assert_eq!(drawn(window.into(), &image, cx), [step]);
            after(DELAY, cx);
        }
    }

    /// Its rounds are what it says: one more than a GIF's number, one where it has none, and then its last frame stays.
    #[gpui::test]
    fn it_plays_the_rounds_it_says(cx: &mut TestAppContext) {
        let gif = |repeat| (gif(3, repeat), AnimatedFormat::Gif);
        for ((bytes, format), rounds) in [
            (gif(None), 1),
            (gif(Some(Repeat::Finite(1))), 2),
            (gif(Some(Repeat::Finite(3))), 4),
            ((APNG.to_vec(), AnimatedFormat::Png), 2),
            ((WEBP.to_vec(), AnimatedFormat::WebP), 2),
        ] {
            let animation = picture(&bytes, format);
            assert_eq!(animation.rounds, Some(rounds), "{format:?}");
            open(&animation, 0., cx);
            for _ in 0..rounds * 3 + 5 {
                after(Duration::from_millis(60), cx);
            }
            assert_eq!(animation.shown().1 as u32, rounds * 3 - 1, "{format:?}");
            assert_eq!(animation.held(), (1, false));
        }
    }

    #[gpui::test]
    fn the_other_formats_frames_are_theirs(cx: &mut TestAppContext) {
        for (bytes, format) in [(APNG, AnimatedFormat::Png), (WEBP, AnimatedFormat::WebP)] {
            let animation = picture(bytes, format);
            open(&animation, 0., cx);
            for bgra in [
                [0, 0, 255, 255],
                [0, 255, 0, 255],
                [255, 0, 0, 255],
                [0, 0, 255, 255],
            ] {
                let (shown, _) = animation.shown();
                assert_eq!(shown.buffer().as_raw()[..4], bgra, "{format:?}");
                after(Duration::from_millis(50), cx);
            }
        }
    }

    /// Out of the window's sight nothing is decoded, and a moment later its decoder and the frame after are let go; back in
    /// it, it goes on from the frame it stood at.
    #[gpui::test]
    fn out_of_sight_it_stands_still_and_holds_one_frame(cx: &mut TestAppContext) {
        let bytes = gif(100, Some(Repeat::Infinite));
        let full = full(&bytes);
        let animation = picture(&bytes, AnimatedFormat::Gif);
        let (window, image) = open(&animation, 0., cx);
        for _ in 0..7 {
            after(DELAY, cx);
        }
        assert_eq!(animation.shown().1, 7);
        let put = |left: f32, cx: &mut TestAppContext| {
            window
                .update(cx, |shows, _, cx| {
                    shows.left = px(left);
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
        };
        put(-5000., cx);
        assert!(drawn(window.into(), &image, cx).is_empty());
        (0..60).for_each(|_| after(DELAY, cx));
        assert_eq!((animation.shown().1, animation.held()), (7, (1, false)));
        put(0., cx);
        assert_eq!(animation.shown().1, 7);
        for count in 8..12 {
            after(DELAY, cx);
            let (shown, at) = animation.shown();
            assert_eq!(at, count);
            assert!(shown.buffer().as_raw() == &full[count]);
        }
    }

    #[gpui::test]
    fn in_a_hidden_window_it_stands_still_until_it_shows(cx: &mut TestAppContext) {
        let animation = picture(&gif(100, Some(Repeat::Infinite)), AnimatedFormat::Gif);
        let (window, _) = open(&animation, 0., cx);
        after(DELAY, cx);
        assert_eq!(animation.shown().1, 1);
        cx.simulate_window_visibility_change(window.into(), WindowVisibility::Hidden);
        (0..60).for_each(|_| after(DELAY, cx));
        assert_eq!((animation.shown().1, animation.held()), (1, (1, false)));
        cx.simulate_window_visibility_change(window.into(), WindowVisibility::Visible);
        cx.run_until_parked();
        after(DELAY, cx);
        after(DELAY, cx);
        assert!(animation.shown().1 >= 2);
    }

    #[gpui::test]
    fn under_reduced_motion_it_stays_at_its_first(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let animation = picture(&gif(100, Some(Repeat::Infinite)), AnimatedFormat::Gif);
        open(&animation, 0., cx);
        (0..20).for_each(|_| after(DELAY, cx));
        assert_eq!(animation.shown().1, 0);
    }

    /// One cut short plays what there is of it, one of a single frame is still, and a delay no one meant is 100 ms.
    #[test]
    fn what_can_t_be_read_and_what_doesn_t_move() {
        let bytes = gif(30, Some(Repeat::Infinite));
        let cut = picture(&bytes[..bytes.len() / 2], AnimatedFormat::Gif);
        assert_eq!(cut.size(), size(DevicePixels(20), DevicePixels(10)));
        assert!(
            AnimatedImage::new(&gif(1, None), AnimatedFormat::Gif)
                .unwrap()
                .is_none()
        );
        assert!(AnimatedImage::new(b"GIF89a", AnimatedFormat::Gif).is_err());
        let timed = |ms: u32| {
            let still = ImageBuffer::from_pixel(1, 1, Rgba([0, 0, 0, 255]));
            let delay = image::Delay::from_numer_denom_ms(ms, 1);
            super::delay(&Frame::from_parts(still, 0, 0, delay)).as_millis()
        };
        assert_eq!((timed(0), timed(10), timed(20)), (100, 100, 20));
    }
}
