//! `althar-gallery capture`: each case drawn twice on one text system, so both draw the same glyphs at the same
//! places. Once in GPUI's test app, where a screen reader can be simulated, for the accessibility tree, the boxes and
//! the lines of text; once in its headless app, which renders the frame's pixels offscreen (wgpu, lavapipe on a
//! machine with no GPU). Both run on a clock the gallery steps, so animations are stepped to their end.

use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use althar_kit::{Appearance, Theme, clock, observe};
use anyhow::{Context as _, Result, anyhow, bail};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, HeadlessAppContext, TestAppContext,
    TestDispatcher, VisualTestContext, Window, px, size,
};

use crate::{
    Options,
    case::{self, Case, Rect, Size},
    data::{Data, Story},
    frame::{StoryView, frame_width},
    stories,
    tree::Frame,
};

/// How long a case may take to settle, and the frames it is stepped in: a 60 Hz display's.
const SETTLE_WITHIN: Duration = Duration::from_secs(2);
const FRAME: Duration = Duration::from_millis(16);

pub fn run(options: Options) -> Result<()> {
    let data = Data::new();
    let selected = stories::select(&data, &options.stories)?;
    if selected.is_empty() {
        bail!("no story matches {}", options.stories.join(", "));
    }
    // Dates and relative times read as they did when the stories were made: at the export's instant, in UTC.
    if let Some(story) = selected.first() {
        let now = &data.area(&story.area)?.now;
        let now: jiff::Timestamp = now
            .parse()
            .with_context(|| format!("the export's now, {now}"))?;
        clock::fix(now, jiff::tz::TimeZone::UTC);
    }
    // As the web's capture draws: on a Mac, as Storybook is anywhere without the preload, with every loop (a running
    // project's arc, the light's drift) held at its start.
    althar_kit::foundations::device::pretend(althar_kit::foundations::device::Platform::Mac);
    althar_kit::foundations::loops::hold(true);

    let text_system = gpui_kit::platform::current_platform(true).text_system();
    let mut pixels = HeadlessAppContext::with_platform(
        text_system.clone(),
        Arc::new(()),
        gpui_kit::platform::current_headless_renderer,
    );
    // Loads the fonts into the text system both apps share.
    pixels.update(althar_kit::init);
    let tree = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, text_system);

    let (mut captured, mut skipped, mut failed) = (0, 0, 0);
    for story in selected {
        let lacks = stories::lacks(&data, &story);
        if !lacks.is_empty() {
            let lacks: Vec<String> = lacks.iter().map(ToString::to_string).collect();
            println!(
                "{}: skipped, not ported: it lacks {}",
                story.id,
                lacks.join("; ")
            );
            skipped += 1;
            continue;
        }
        for &theme in &options.themes {
            for &scale in &options.scales {
                let key = format!("{}/{}@{}", story.id, theme.name(), scale);
                let dir = options.out.join(&key);
                // A story that fails to draw (a builder that can't read its props) is a case of its own that failed,
                // as the web side writes one, and the rest go on.
                let drawn = catch_unwind(AssertUnwindSafe(|| {
                    capture(
                        &data,
                        &story,
                        theme,
                        scale,
                        &options,
                        &mut pixels,
                        &tree,
                        &dir,
                    )
                }))
                .unwrap_or_else(|panic| {
                    Err(anyhow!(
                        "{}",
                        panic
                            .downcast_ref::<String>()
                            .map(String::as_str)
                            .or_else(|| panic.downcast_ref::<&str>().copied())
                            .unwrap_or("the drawing panicked")
                    ))
                });
                match drawn {
                    Ok(()) => {
                        println!("{key}");
                        captured += 1;
                    }
                    Err(error) => {
                        std::fs::create_dir_all(&dir)?;
                        let _ = std::fs::remove_file(dir.join("case.json"));
                        let _ = std::fs::remove_file(dir.join("shot.png"));
                        std::fs::write(dir.join("error.txt"), format!("{error:#}\n"))?;
                        println!("{key}: failed: {error:#}");
                        failed += 1;
                    }
                }
            }
        }
    }
    tree.quit();
    println!(
        "capture: {captured} cases captured, {failed} failed; {skipped} stories skipped, not ported"
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn capture(
    data: &Data,
    story: &Story,
    theme: Appearance,
    scale: f32,
    options: &Options,
    pixels: &mut HeadlessAppContext,
    tree: &TestAppContext,
    dir: &Path,
) -> Result<()> {
    let viewport = size(px(options.viewport.0), px(options.viewport.1));
    // A story that sets the theme itself shows it whichever the toolbar asks for, as Storybook's story globals win.
    let shown = if story.dark { Appearance::Dark } else { theme };
    let frame = Frame {
        width: frame_width(story.layout, viewport.width),
        viewport,
    };
    let drawing = || -> Result<_> { Ok(Rc::new(stories::drawing(data, story, frame, shown)?)) };

    // The tree, the boxes and the text.
    tree.update(|cx| Theme::set(shown, cx));
    let root = Rc::new(Cell::new(None));
    let window: AnyWindowHandle = tree
        .clone()
        .open_window(viewport, {
            let root = root.clone();
            let drawing = drawing()?;
            let layout = story.layout;
            move |_, _| StoryView::new(drawing, layout, root)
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
    // A story that draws nothing has an empty root, as on the web.
    let root = root.get().unwrap_or_default();
    let a11y =
        a11y.context("GPUI built no accessibility tree: the screen reader didn't connect")?;

    // The pixels.
    pixels.update(|cx| Theme::set(shown, cx));
    let drawn = drawing()?;
    let window: AnyWindowHandle = pixels
        .open_window(viewport, |_, cx| {
            cx.new(|_| StoryView::new(drawn, story.layout, Rc::new(Cell::new(None))))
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
        story: &story.id,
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
