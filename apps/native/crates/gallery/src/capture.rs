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

use althar_kit::{Appearance, Theme, clock, foundations::loops, observe};
use anyhow::{Context as _, Result, anyhow, bail};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, HeadlessAppContext, Modifiers, MouseMoveEvent,
    Pixels, PlatformInput, ScrollbarLook, TestAppContext, TestDispatcher, VisualTestContext,
    Window, point, px, size,
};

use crate::{
    Options,
    case::{self, Case, Rect, Size},
    data::{Data, Story},
    frame::{StoryView, frame_width},
    motion,
    plays::{self, Played},
    stories,
    tree::{Drawing, Frame},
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
        // The browser the web's stories are drawn in writes its dates so.
        althar_words::dates::write_in("en-US");
    }
    // As the web's capture draws: on a Mac, as Storybook is anywhere without the preload, with every loop (a running
    // project's arc, the light's drift) held at its start.
    althar_kit::foundations::device::pretend(althar_kit::foundations::device::Platform::Mac);
    althar_kit::foundations::loops::hold(true);
    // A browser shows an element's `title` outside its page, which the web's captures don't have.
    althar_kit::css::titled::leave_out(true);

    let text_system = gpui_kit::platform::current_platform(true).text_system();
    let mut pixels = HeadlessAppContext::with_platform(
        text_system.clone(),
        Arc::new(()),
        gpui_kit::platform::current_headless_renderer,
    );
    // Loads the fonts into the text system both apps share.
    pixels.update(althar_kit::init);
    let tree = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, text_system);
    // What gpui-base sets up as the app does (a field's keys: Backspace, Ctrl-A, Home, End), for a play's keys.
    pixels.update(gpui_kit::base::init);
    tree.update(gpui_kit::base::init);
    pixels.update(stories::prepare);
    tree.update(stories::prepare);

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
        // A script plays the stories, on the web as here: focus shows wherever it puts it, but in one that asks.
        althar_kit::control::scripted_focus(!plays::asks_how_focus_shows(&story)?);
        for &theme in &options.themes {
            for (&scale, &reduced) in options
                .scales
                .iter()
                .flat_map(|scale| options.reduced.iter().map(move |reduced| (scale, reduced)))
            {
                let variant = if reduced { "+reduced" } else { "" };
                let key = format!("{}/{}@{}{variant}", story.id, theme.name(), scale);
                // As the web's page is with `prefers-reduced-motion: reduce`: the kit reads it as it draws.
                pixels.update(|cx| cx.set_reduce_motion(reduced));
                tree.update(|cx| cx.set_reduce_motion(reduced));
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
                        // what an earlier capture of the case left when it failed is not this one's
                        let _ = std::fs::remove_file(dir.join("error.txt"));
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

/// Closes a story's window. What a play left held is let go: a drag is the app's, not the window's, and would take the
/// next story's first press for its drop.
pub(crate) fn close(window: &mut Window, cx: &mut App) {
    cx.stop_active_drag(window);
    window.remove_window();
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

    // Hidden, as headless Chromium hides them, but in the stories that are about them.
    let look = match story
        .id
        .starts_with(stories::foundations::scrollbars::SHOWN)
        || options.scrollbars
    {
        true => ScrollbarLook::Classic,
        false => ScrollbarLook::Hidden,
    };
    tree.update(|cx| althar_kit::show_scrollbars(Some(look), cx));
    pixels.update(|cx| althar_kit::show_scrollbars(Some(look), cx));

    // The tree, the boxes and the text, where the story's play leaves them.
    let Read {
        a11y,
        recorded,
        lines,
        root,
        settled,
        played,
        tape,
    } = read_tree(tree, drawing()?, story, shown, viewport, scale)?;

    // The pixels, where the same input leaves them.
    new_page();
    pixels.update(|cx| Theme::set(shown, cx));
    let drawn = drawing()?;
    let held = held(&story.id);
    let running = held.map(|_| Running::new());
    let window: AnyWindowHandle = pixels
        .open_window(viewport, |_, cx| {
            cx.new(|_| StoryView::new(drawn, story.layout, Rc::new(Cell::new(None))))
        })?
        .into();
    pixels.simulate_window_scale_factor_change(window, scale);
    pixels.update_window(window, |_, window, _| window.activate_window())?;
    pixels.run_until_parked();
    pixels.update_window(window, |_, window, cx| off_the_page(window, cx))?;
    let diverged = match held {
        Some(at) => {
            loops::unseen(true);
            InPixels { cx: pixels, window }.draw()?;
            loops::unseen(false);
            let diverged = plays::replay(&tape, pixels, window)?;
            run_on(&mut InPixels { cx: pixels, window }, lasted(&tape), at)?;
            diverged
        }
        None => {
            settle(&mut InPixels { cx: pixels, window })?;
            clock::restart();
            let diverged = plays::replay(&tape, pixels, window)?;
            settle(&mut InPixels { cx: pixels, window })?;
            diverged
        }
    };
    pixels.update_window(window, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })?;
    let shot = pixels
        .capture_screenshot(window)
        .context("GPUI's offscreen renderer drew no picture")?;
    drop(running);
    pixels.update_window(window, |_, window, cx| close(window, cx))?;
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
        play: played.map(|played| Played { diverged, ..played }),
    };
    write(dir, &case, shot)?;
    // What moves, from the story's first frame through its play, on the clock the capture steps.
    let stopped = (case.play.as_ref()).and_then(|played| played.failed.as_ref().map(|at| at.step));
    let moved = motion::capture(
        tree,
        drawing()?,
        story,
        shown,
        viewport,
        scale,
        &case.nodes,
        root,
        stopped,
    )?;
    let file = dir.join("motion.json");
    match moved {
        Some(moved) => {
            std::fs::write(file, format!("{}\n", serde_json::to_string_pretty(&moved)?))?
        }
        None => {
            let _ = std::fs::remove_file(file);
        }
    }
    Ok(())
}

/// What the test app reads of a story: the accessibility tree, the parts the kit recorded, the lines of text painted,
/// the story's root, and whether it settled; how its play went, and the tape of what the play did to the window.
struct Read {
    a11y: String,
    recorded: Vec<observe::Node>,
    lines: Vec<case::Line>,
    root: Bounds<Pixels>,
    settled: bool,
    played: Option<Played>,
    tape: Vec<plays::Op>,
}

/// The story drawn in the test app, with a screen reader, until it settles; its play run, and settled again; then a
/// frame read.
fn read_tree(
    tree: &TestAppContext,
    drawing: Rc<Drawing>,
    story: &Story,
    shown: Appearance,
    viewport: gpui_kit::Size<Pixels>,
    scale: f32,
) -> Result<Read> {
    let held = held(&story.id);
    let running = held.map(|_| Running::new());
    let (window, root) = open_in_tree(tree, drawing.clone(), story, shown, viewport, scale)?;
    let (mut played, tape, settled) = match held {
        Some(at) => {
            loops::unseen(true);
            InTree { cx: tree, window }.draw()?;
            loops::unseen(false);
            let (played, tape) =
                plays::play(story, &drawing, root.clone(), tree, window, viewport)?;
            run_on(&mut InTree { cx: tree, window }, lasted(&tape), at)?;
            (played, tape, true)
        }
        None => {
            settle(&mut InTree { cx: tree, window })?;
            // What a story counts down to is as far from its play as from its first frame, however long it took to
            // settle.
            clock::restart();
            let (played, tape) =
                plays::play(story, &drawing, root.clone(), tree, window, viewport)?;
            let settled = settle(&mut InTree { cx: tree, window })?;
            (played, tape, settled)
        }
    };
    let (a11y, recorded, lines) = tree.clone().update_window(window, |_, window, cx| {
        observe::begin_frame(window);
        window.keep_painted_text(true);
        window.refresh();
        window.draw(cx).clear(cx);
        let viewport = Bounds::new(Default::default(), window.viewport_size());
        (
            window.debug_a11y_tree_json(),
            observe::nodes(window),
            // Each part takes the lines painted inside it as it paints: the frame's lines are all of them, in order,
            // of which the page's text is what the web reads (a list's markers are none of it).
            case::painted(observe::page_text(window), viewport, window.scale_factor()),
        )
    })?;
    tree.clone()
        .update_window(window, |_, window, cx| close(window, cx))?;
    tree.run_until_parked();
    drop(running);
    // Its play stopped, played from its first frame as the held clock has it, where the web's settles first (a width
    // read while what holds it still comes in): it is judged settled, as any other is.
    if held.is_some()
        && played
            .as_ref()
            .is_some_and(|played| played.failed.is_some())
    {
        let (window, root) = open_in_tree(tree, drawing.clone(), story, shown, viewport, scale)?;
        settle(&mut InTree { cx: tree, window })?;
        clock::restart();
        played = plays::play(story, &drawing, root, tree, window, viewport)?.0;
        tree.clone()
            .update_window(window, |_, window, cx| close(window, cx))?;
        tree.run_until_parked();
    }
    Ok(Read {
        a11y: a11y.context("GPUI built no accessibility tree: the screen reader didn't connect")?,
        recorded,
        lines,
        // A story that draws nothing has an empty root, as on the web.
        root: root.get().unwrap_or_default(),
        settled,
        played,
        tape,
    })
}

/// Where a story's root is drawn, once it is.
pub type Root = Rc<Cell<Option<Bounds<Pixels>>>>;

/// Starts as a page opened anew does: its clock at its start, and none of its pictures there yet.
pub fn new_page() {
    clock::restart();
    althar_kit_reads::lightbox::forget_pictures();
}

/// The story's window in the test app, with a screen reader, not yet drawn; and where its root will be.
pub fn open_in_tree(
    tree: &TestAppContext,
    drawing: Rc<Drawing>,
    story: &Story,
    shown: Appearance,
    viewport: gpui_kit::Size<Pixels>,
    scale: f32,
) -> Result<(AnyWindowHandle, Root)> {
    new_page();
    // One held at its time, and one its play ran, are read as they are drawn.
    loops::draws_each();
    tree.update(|cx| Theme::set(shown, cx));
    let root = Rc::new(Cell::new(None));
    let window: AnyWindowHandle = tree
        .clone()
        .open_window(viewport, {
            let (root, layout) = (root.clone(), story.layout);
            move |_, _| StoryView::new(drawing, layout, root)
        })
        .into();
    let mut screen_reader = VisualTestContext::from_window(window, tree);
    screen_reader.simulate_scale_factor_change(scale);
    screen_reader.simulate_accessibility_activation();
    // The window has the system's focus, as the browser's page has: what moving focus sets going is heard.
    tree.clone()
        .update_window(window, |_, window, _| window.activate_window())?;
    tree.run_until_parked();
    tree.clone()
        .update_window(window, |_, window, cx| off_the_page(window, cx))?;
    Ok((window, root))
}

/// Takes the pointer off the page, where the web's capture has it: a window opens with it at its first corner, over
/// what is there.
fn off_the_page(window: &mut Window, cx: &mut App) {
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(-1.), px(-1.)),
            pressed_button: None,
            modifiers: Modifiers::default(),
        }),
        cx,
    );
}

/// A window in one of the two apps, for [`settle`].
trait Drive {
    fn draw(&mut self) -> Result<usize>;
    fn tick(&mut self, by: Duration);
}

/// Runs what the window asked to do on its next frame and draws it; how many things asked.
fn next_frame(window: &mut Window, cx: &mut App) -> usize {
    let asked = window.simulate_next_frame(cx);
    crate::frame::frame_asked(asked);
    window.refresh();
    window.draw(cx).clear(cx);
    crate::frame::check_kept(window);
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
        clock::pass(by);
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
        clock::pass(by);
        self.cx.advance_clock(by);
        self.cx.run_until_parked();
    }
}

/// When a story that never settles is read, from its first frame (`conformance/held.json`): the clock stops there on both
/// sides.
pub fn held(story: &str) -> Option<Duration> {
    #[derive(serde::Deserialize)]
    struct Held {
        story: String,
        at: u64,
    }
    static HELD: std::sync::LazyLock<Vec<Held>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../conformance/held.json"))
            .expect("conformance/held.json lists stories")
    });
    (HELD.iter())
        .find(|held| held.story == story)
        .map(|held| Duration::from_millis(held.at))
}

/// Loops let go while a story is read at its time, and held at their start again after.
struct Running;

impl Running {
    fn new() -> Running {
        loops::hold(false);
        loops::unseen(true);
        Running
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        loops::unseen(false);
        loops::hold(true);
    }
}

/// How long a play took, by its tape.
fn lasted(tape: &[plays::Op]) -> Duration {
    (tape.iter())
        .map(|op| match op {
            plays::Op::Tick(by) => *by,
            _ => Duration::ZERO,
        })
        .sum()
}

/// Draws the window on from `now` after its first frame to `at`, a frame every 1/60 s on the way, as the motion capture
/// has it.
fn run_on(window: &mut impl Drive, mut now: Duration, at: Duration) -> Result<()> {
    if now > at {
        bail!("its play is done {now:?} after its first frame, past {at:?}, where it is held");
    }
    for count in 1.. {
        let next = motion::frame_time(count).min(at);
        if next > now {
            window.tick(next - now);
            window.draw()?;
            now = next;
        }
        if now == at {
            break;
        }
    }
    Ok(())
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
    // What an earlier capture of the case failed with is no longer so.
    let _ = std::fs::remove_file(dir.join("error.txt"));
    std::fs::write(
        dir.join("case.json"),
        serde_json::to_string_pretty(case)? + "\n",
    )?;
    image::DynamicImage::ImageRgba8(shot)
        .to_rgb8()
        .save(dir.join("shot.png"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use althar_kit::Appearance;
    use gpui_kit::{TestAppContext, TestDispatcher, accesskit, px, size};

    use super::{InTree, observe, open_in_tree, read_tree, settle};
    use crate::{case, data::Data, frame::frame_width, stories, tree::Frame};

    /// A story whose states are forced knows what its own window drew in the frame before, whoever draws it: what takes
    /// its picture begins no frames, and picked the parts another app's window of the same id had drawn.
    #[test]
    fn a_story_with_forced_states_reads_its_own_frame_before() {
        let data = Data::new();
        let story = stories::select(&data, &["setup-settingsnav--all-states".into()])
            .unwrap()
            .remove(0);
        let text_system = gpui_kit::platform::current_platform(true).text_system();
        let tree =
            TestAppContext::build_with_text_system(TestDispatcher::new(0), None, text_system);
        tree.update(althar_kit::init);
        let viewport = size(px(900.), px(900.));
        let frame = Frame {
            width: frame_width(story.layout, viewport.width),
            viewport,
        };
        let drawing = stories::drawing(&data, &story, frame, Appearance::Light).unwrap();
        let (window, _) = open_in_tree(
            &tree,
            Rc::new(drawing),
            &story,
            Appearance::Light,
            viewport,
            1.,
        )
        .unwrap();
        settle(&mut InTree { cx: &tree, window }).unwrap();
        let before = window
            .update(&mut tree.clone(), |_, window, _| observe::last_dom(window))
            .unwrap();
        tree.quit();
        assert!(before.iter().any(|one| one.tag.as_ref() == "nav"));
    }

    /// Each part with a role takes the lines painted inside it as it paints, so a case reads the frame's lines from
    /// the kit's record of them: each heading's words are among its texts.
    #[test]
    fn a_case_has_the_words_painted_inside_a_part_with_a_role() {
        let data = Data::new();
        let story = stories::select(&data, &["primitives-heading--all-states".into()])
            .unwrap()
            .remove(0);
        let text_system = gpui_kit::platform::current_platform(true).text_system();
        let tree =
            TestAppContext::build_with_text_system(TestDispatcher::new(0), None, text_system);
        tree.update(althar_kit::init);
        let viewport = size(px(900.), px(900.));
        let frame = Frame {
            width: frame_width(story.layout, viewport.width),
            viewport,
        };
        let drawing = stories::drawing(&data, &story, frame, Appearance::Light).unwrap();
        let read = read_tree(
            &tree,
            Rc::new(drawing),
            &story,
            Appearance::Light,
            viewport,
            1.,
        )
        .unwrap();
        tree.quit();

        let headings: Vec<_> = read
            .recorded
            .iter()
            .filter(|node| node.node.role() == accesskit::Role::Heading)
            .collect();
        assert_eq!(headings.len(), 4);
        assert!(headings.iter().all(|heading| !heading.lines.is_empty()));
        // Each heading's words, on one line or wrapped onto two.
        let said = case::texts(&read.lines, read.root)
            .into_iter()
            .filter(|text| text.text.starts_with("Checkout"))
            .count();
        assert_eq!(said, 4);
    }
}
