//! `althar-gallery capture`: each case drawn twice on one text system, so both draw the same glyphs at the same
//! places. Once in GPUI's test app, where a screen reader can be simulated, for the accessibility tree, the boxes and
//! the lines of text; once in its headless app, which renders the frame's pixels offscreen (wgpu, lavapipe on a
//! machine with no GPU). Both run on a clock the gallery steps, so animations are stepped to their end.

use std::{cell::Cell, path::Path, rc::Rc, sync::Arc, time::Duration};

use althar_kit::{Appearance, Theme, observe};
use anyhow::{Context as _, Result, bail};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, HeadlessAppContext, TestAppContext,
    TestDispatcher, VisualTestContext, Window, px, size,
};

use crate::{
    Options,
    case::{self, Case, Rect, Size},
    frame::StoryView,
    stories::{self, Story},
};

/// How long a case may take to settle, and the frames it is stepped in: a 60 Hz display's.
const SETTLE_WITHIN: Duration = Duration::from_secs(2);
const FRAME: Duration = Duration::from_millis(16);

pub fn run(options: Options) -> Result<()> {
    let selected: Vec<&'static Story> = stories::all()
        .filter(|story| {
            options
                .stories
                .iter()
                .any(|pattern| stories::matches(pattern, story.id))
        })
        .collect();
    if selected.is_empty() {
        bail!("no story matches {}", options.stories.join(", "));
    }

    let text_system = gpui_kit::platform::current_platform(true).text_system();
    let mut pixels = HeadlessAppContext::with_platform(
        text_system.clone(),
        Arc::new(()),
        gpui_kit::platform::current_headless_renderer,
    );
    // Loads the fonts into the text system both apps share.
    pixels.update(althar_kit::init);
    let tree = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, text_system);

    for story in selected {
        for &theme in &options.themes {
            for &scale in &options.scales {
                let key = format!("{}/{}@{}", story.id, theme.name(), scale);
                let dir = options.out.join(&key);
                capture(story, theme, scale, &options, &mut pixels, &tree, &dir)
                    .with_context(|| key.clone())?;
                println!("{key}");
            }
        }
    }
    tree.quit();
    Ok(())
}

fn capture(
    story: &'static Story,
    theme: Appearance,
    scale: f32,
    options: &Options,
    pixels: &mut HeadlessAppContext,
    tree: &TestAppContext,
    dir: &Path,
) -> Result<()> {
    let viewport = size(px(options.viewport.0), px(options.viewport.1));

    // The tree, the boxes and the text.
    tree.update(|cx| Theme::set(theme, cx));
    let root = Rc::new(Cell::new(None));
    let window: AnyWindowHandle = tree
        .clone()
        .open_window(viewport, {
            let root = root.clone();
            move |_, _| StoryView::new(story, root)
        })
        .into();
    let mut screen_reader = VisualTestContext::from_window(window, tree);
    screen_reader.simulate_scale_factor_change(scale);
    screen_reader.simulate_accessibility_activation();
    let settled = settle(&mut InTree { cx: tree, window })?;
    let (a11y, recorded, lines) = tree.clone().update_window(window, |_, window, cx| {
        observe::begin_frame(window);
        window.keep_painted_text(true);
        window.refresh();
        window.draw(cx).clear(cx);
        let viewport = Bounds::new(Default::default(), window.viewport_size());
        (
            window.debug_a11y_tree_json(),
            observe::nodes(window),
            case::painted(window.take_painted_text(), viewport),
        )
    })?;
    tree.clone()
        .update_window(window, |_, window, _| window.remove_window())?;
    tree.run_until_parked();
    let root = root.get().context("the story's root was laid out")?;
    let a11y =
        a11y.context("GPUI built no accessibility tree: the screen reader didn't connect")?;

    // The pixels.
    pixels.update(|cx| Theme::set(theme, cx));
    let window: AnyWindowHandle = pixels
        .open_window(viewport, |_, cx| {
            cx.new(|_| StoryView::new(story, Rc::new(Cell::new(None))))
        })?
        .into();
    pixels.simulate_window_scale_factor_change(window, scale);
    pixels.run_until_parked();
    settle(&mut InPixels { cx: pixels, window })?;
    pixels.update_window(window, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })?;
    let shot = pixels
        .capture_screenshot(window)
        .context("GPUI's offscreen renderer drew no picture")?;
    pixels.update_window(window, |_, window, _| window.remove_window())?;
    pixels.run_until_parked();

    let case = Case {
        story: story.id,
        theme: theme.name(),
        scale,
        viewport: Size {
            width: options.viewport.0 as f64,
            height: options.viewport.1 as f64,
        },
        layout: story.layout.name(),
        root: Rect::absolute(root),
        settled,
        nodes: case::nodes(&a11y, &recorded, root)?,
        texts: case::texts(&lines, root),
    };
    write(dir, &case, shot)
}

/// A window in one of the two apps, for [`settle`].
trait Drive {
    fn draw(&mut self) -> Result<usize>;
    fn tick(&mut self, by: Duration);
}

/// Runs what the window asked to do on its next frame and draws it; how many things asked.
fn next_frame(window: &mut Window, cx: &mut App) -> usize {
    let asked = window.simulate_next_frame(cx);
    window.refresh();
    window.draw(cx).clear(cx);
    asked
}

struct InTree<'a> {
    cx: &'a TestAppContext,
    window: AnyWindowHandle,
}

impl Drive for InTree<'_> {
    fn draw(&mut self) -> Result<usize> {
        self.cx
            .clone()
            .update_window(self.window, |_, window, cx| next_frame(window, cx))
    }

    fn tick(&mut self, by: Duration) {
        self.cx.executor().advance_clock(by);
        self.cx.run_until_parked();
    }
}

struct InPixels<'a> {
    cx: &'a mut HeadlessAppContext,
    window: AnyWindowHandle,
}

impl Drive for InPixels<'_> {
    fn draw(&mut self) -> Result<usize> {
        self.cx
            .update_window(self.window, |_, window, cx| next_frame(window, cx))
    }

    fn tick(&mut self, by: Duration) {
        self.cx.advance_clock(by);
        self.cx.run_until_parked();
    }
}

/// Draws the window until nothing asks for another frame, stepping the clock a frame at a time; whether it got there
/// within [`SETTLE_WITHIN`].
fn settle(window: &mut impl Drive) -> Result<bool> {
    window.draw()?;
    let mut waited = Duration::ZERO;
    while waited < SETTLE_WITHIN {
        window.tick(FRAME);
        waited += FRAME;
        if window.draw()? == 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Writes `case.json` and `shot.png`: the frame opaque, in sRGB, as the README asks.
fn write(dir: &Path, case: &Case, shot: image::RgbaImage) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        dir.join("case.json"),
        serde_json::to_string_pretty(case)? + "\n",
    )?;
    image::DynamicImage::ImageRgba8(shot)
        .to_rgb8()
        .save(dir.join("shot.png"))?;
    Ok(())
}
