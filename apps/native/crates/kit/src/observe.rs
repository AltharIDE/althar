//! What the conformance gallery reads of a frame (apps/native/conformance/README.md) beside the accessibility tree a
//! screen reader gets and the lines of text GPUI painted (`Window::take_painted_text`): for each part with a role, the
//! box it was laid out in and its node, keyed by the node's id in that tree.
//!
//! The gallery reads the tree itself from GPUI (`Window::debug_a11y_tree_json`), which leaves out what it can't print:
//! a node's box, and the states GPUI's divs can't set but a part of its own may write (disabled, required, invalid,
//! busy, modal, live, has-popup, current). Those the gallery takes from this record of the same node, found by its id.
//!
//! While the window keeps the lines it paints (`Window::keep_painted_text`), each part also takes the lines painted
//! inside it, so a play finds a line's part and a part's words ([`painted_text`], `Node::lines`).
//!
//! A part with a role calls [`Observe::observe`] last, which also registers it with gpui-base's `.test_support()`, so
//! gpui-kit's test queries and its driver find it too.
//!
//! A part that moves but has no role (a segmented control's indicator, a card's halo) is named for the gallery's
//! motion capture with [`ObservePart::part`], as the web names it by its `data-part` or CSS module class: its box and
//! opacity are recorded each frame ([`parts`]). A part with a role has its opacity recorded too (`Node::opacity`).
//!
//! Everything here records only with the `test-support` feature; without it `.observe()` and `.part()` are the
//! element itself.

#[cfg(feature = "test-support")]
pub use recording::*;

/// Without the gallery reading, an overlay's layer is nothing to record.
#[cfg(not(feature = "test-support"))]
#[derive(Clone, Copy, Default)]
pub struct Layer;

#[cfg(not(feature = "test-support"))]
impl Layer {
    pub fn over() -> Layer {
        Layer
    }

    pub fn now() -> Layer {
        Layer
    }

    pub fn within<R>(self, f: impl FnOnce() -> R) -> R {
        f()
    }
}

use gpui_kit::base::TestSupportExt;

/// What the kit's CSS engine says of the part it observes next, as the web's element has it: the colours it is
/// painted in, eased (its background, and its words' where it sets them), which the motion capture samples as the
/// web's samples `background-color` and `color`; and the attributes it carries (`aria-busy`, `data-status`), which a
/// play's `toHaveAttribute` reads where the accessibility tree doesn't say them.
#[derive(Clone, Debug, Default)]
pub struct Said {
    pub background: Option<gpui_kit::Hsla>,
    pub color: Option<gpui_kit::Hsla>,
    pub attrs: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)>,
    /// The focus that is this part's where GPUI puts it on a part under it with no node (a field's input).
    pub focus: Option<gpui_kit::FocusHandle>,
    /// The part the web's motion capture names it by where it is gone by the end (an overlay's `panel`): its class.
    pub part: Option<&'static str>,
    /// It goes round for as long as it's shown, as an animation that runs for ever does: the part named after it
    /// ([`ObservePart::part`]) loops ([`Looped`]).
    pub looped: Option<Looped>,
    /// It is a modal dialog, which hides the page under it from assistive technology, as Radix's does with
    /// `aria-hidden` on everything outside it: the nodes in the layers under its own are not in the tree.
    pub modal: bool,
    /// What moves it of itself, where the engine draws it.
    pub moves: Option<Moves>,
}

/// What of an element's own style moves it, as the kit's CSS engine paints it, whatever moves what holds it: what the
/// web's motion capture says something moved by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moves {
    pub opacity: f32,
    pub scale: f32,
    /// Its move, across and down, in px and then in shares of its own size.
    pub shift: [f32; 4],
    /// In quarter turns.
    pub turns: f32,
    /// Its `left` while a transition eases it, and nothing while none does: a move made by where it is placed.
    pub left: f32,
    /// Whether an animation or a transition of its own runs, or has just ended: its size and its colours moved only
    /// where one did.
    pub ran: bool,
    /// Whether what ran eased its background or its words' colour, as the engine tells and a component is taken to: another
    /// colour it was given at once, as one it inherits, is painted anew, and moved nothing.
    pub inks: bool,
    /// Whether it is its component that sizes it, and nothing eases on it ([`say_sized`]): its colours turn at once.
    pub sized: bool,
    /// Whether a script's animation plays on it: the web lists it for that, though it stand still all the while.
    pub plays: bool,
    /// Whether it is an item its list has on its way ([`sliding`]).
    pub slides: bool,
    /// Whether its component places and sizes it by its style, as a script does on the web
    /// ([`El::scripted`](crate::css::El::scripted)): another place in what holds it is a move of its own, though it goes there at once.
    pub scripted: bool,
}

impl Default for Moves {
    fn default() -> Moves {
        Moves {
            opacity: 1.,
            scale: 1.,
            shift: [0.; 4],
            turns: 0.,
            left: 0.,
            ran: false,
            inks: true,
            sized: false,
            plays: false,
            slides: false,
            scripted: false,
        }
    }
}

#[cfg(feature = "test-support")]
/// The overlay layer of the lowest modal dialog among `nodes` ([`Said::modal`]): what is in a layer under it is
/// hidden from the tree, as the web hides the page under a modal dialog.
pub fn modal_layer<'a>(nodes: impl IntoIterator<Item = &'a recording::Node>) -> Option<usize> {
    nodes
        .into_iter()
        .filter(|node| node.said.as_ref().is_some_and(|said| said.modal))
        .map(|node| node.layer)
        .min()
}

/// Says what the part observed next is ([`Said`]).
pub fn say(said: Said) {
    #[cfg(feature = "test-support")]
    recording::SAID.set(Some(said));
    #[cfg(not(feature = "test-support"))]
    let _ = said;
}

/// Says that the focus a foreign element under the part observed next takes (gpui-base's input, which has no node
/// of its own) is the part's, beside whatever else is said of it: a play's `focus()` and `toHaveFocus` find it there,
/// as the web's find the `<textarea>` the part stands for.
pub fn say_focus(focus: gpui_kit::FocusHandle) {
    #[cfg(feature = "test-support")]
    {
        let mut said = recording::SAID.take().unwrap_or_default();
        said.focus = Some(focus);
        recording::SAID.set(Some(said));
    }
    #[cfg(not(feature = "test-support"))]
    let _ = focus;
}

/// Says that the part observed next covers the page, beside whatever else is said of it: what is under it is hidden from
/// assistive technology, and so from the tree the suite reads (`Aria::covers`).
pub(crate) fn say_modal() {
    #[cfg(feature = "test-support")]
    {
        let mut said = recording::SAID.take().unwrap_or_default();
        said.modal = true;
        recording::SAID.set(Some(said));
    }
}

/// Names the part observed next as the web's motion capture does where it is gone by the end ([`Said::part`]), beside
/// whatever else is said of it.
pub fn say_part(name: &'static str) {
    #[cfg(feature = "test-support")]
    {
        let mut said = recording::SAID.take().unwrap_or_default();
        said.part = Some(name);
        recording::SAID.set(Some(said));
    }
    #[cfg(not(feature = "test-support"))]
    let _ = name;
}

/// Says the colours the part observed next is painted in, of one that eases them itself, outside the CSS engine: the
/// web's motion capture lists what a transition recolours.
pub fn say_colours(background: Option<gpui_kit::Hsla>, ink: gpui_kit::Hsla) {
    #[cfg(feature = "test-support")]
    {
        let mut said = recording::SAID.take().unwrap_or_default();
        (said.background, said.color) = (background, Some(ink));
        said.moves = Some(Moves {
            ran: true,
            ..said.moves.unwrap_or_default()
        });
        recording::SAID.set(Some(said));
    }
    #[cfg(not(feature = "test-support"))]
    let _ = (background, ink);
}

/// Says that the part observed next is sized by its component as its words change (a field as tall as what is typed),
/// beside whatever else is said of it: the web's motion capture lists what a script sizes, where it changed.
pub fn say_sized() {
    #[cfg(feature = "test-support")]
    {
        let mut said = recording::SAID.take().unwrap_or_default();
        said.moves = Some(Moves {
            ran: true,
            sized: true,
            ..said.moves.unwrap_or_default()
        });
        recording::SAID.set(Some(said));
    }
}

#[cfg(feature = "test-support")]
thread_local! {
    static SAID_X: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

#[cfg(feature = "test-support")]
thread_local! {
    static MADE_UP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether what the pointer is on is under a person's. A press Testing Library makes on the web leaves nothing hovered
/// (`:hover`), so what waits for the pointer to leave doesn't wait there: nor does it in the gallery's plays, once one
/// has pressed ([`say_press_x`]).
pub fn pointer_is_real() -> bool {
    #[cfg(feature = "test-support")]
    {
        !MADE_UP.get()
    }
    #[cfg(not(feature = "test-support"))]
    {
        true
    }
}

/// Where a press the gallery's play makes says it is across the window (`clientX`), until said `None`: Testing
/// Library's `userEvent.click` presses the element but says 0, and a part that reads where it was pressed reads that.
pub fn say_press_x(x: Option<f32>) {
    #[cfg(feature = "test-support")]
    {
        SAID_X.set(x);
        MADE_UP.set(MADE_UP.get() || x.is_some());
    }
    #[cfg(not(feature = "test-support"))]
    let _ = x;
}

/// Where a press at `x` says it is: `x`, unless a play says otherwise ([`say_press_x`]).
pub fn press_x(x: f32) -> f32 {
    #[cfg(feature = "test-support")]
    return SAID_X.get().unwrap_or(x);
    #[cfg(not(feature = "test-support"))]
    x
}

/// Forgets what was said for a part that wasn't observed after all.
pub fn unsay() {
    #[cfg(feature = "test-support")]
    recording::SAID.set(None);
}

/// What `.observe()` makes of an element: itself, unless the gallery is reading.
#[cfg(feature = "test-support")]
pub type ObservedPart<E> = recording::Observed<gpui_kit::base::ObservedElement<E>>;
#[cfg(not(feature = "test-support"))]
pub type ObservedPart<E> = gpui_kit::base::ObservedElement<E>;

/// Marks a part with a role for the gallery and for gpui-kit's tests: call it last, on an element with an id.
pub trait Observe: TestSupportExt {
    fn observe(self) -> ObservedPart<Self> {
        #[cfg(feature = "test-support")]
        {
            recording::Observed {
                inner: self.test_support(),
                part: None,
                looping: None,
                kept: None,
                said: recording::SAID.take(),
                own: None,
                styled: false,
                dom: None,
            }
        }
        #[cfg(not(feature = "test-support"))]
        {
            self.test_support()
        }
    }
}

impl<E: TestSupportExt> Observe for E {}

/// Where a loop is in its round, as its keyframes have it, for the motion capture: what its CSS animation sets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Looped {
    /// How far it is turned, in degrees (`rotate`).
    pub rotate: Option<f32>,
    /// Its own scale (`transform: scale()`), where its keyframes scale it, against where its round starts.
    pub scale: Option<f32>,
    /// The scale its round starts at, where that isn't its whole size: one gone by the end is read by its own alone.
    pub starts: Option<f32>,
    /// Its own opacity, where its keyframes fade it.
    pub opacity: Option<f32>,
    /// Its own move across and down from where its round starts, in shares of its own size (`transform:
    /// translate(%)`), where its keyframes move it: what the web reads of a pseudo-element, which has no box.
    pub shift: Option<(f32, f32)>,
    /// Where its round starts, its own translate there, in shares of its size: what a change of its size moves it by,
    /// as the web reads it against where it settles (`translateX(-110%)` of a bar still widening).
    pub from: (f32, f32),
    /// Whether it is a pseudo-element on the web (`::after`), whose box the web's capture can't read.
    pub pseudo: bool,
    /// Whether it ends: a turn a transition makes (a chevron's quarter over `--fast`), not a round that goes on. The
    /// capture waits for one that ends, as it waits for anything else that moves.
    pub settles: bool,
}

/// Whether what is drawn is recorded for the gallery to read: what only it reads isn't worked out otherwise.
pub const READS: bool = cfg!(feature = "test-support");

/// Whether what is drawn now is recorded: an app that is read now and then is drawn whole for it, and until then is as one that
/// nothing reads.
pub fn reads() -> bool {
    #[cfg(feature = "test-support")]
    return recording::records();
    #[cfg(not(feature = "test-support"))]
    false
}

thread_local! {
    /// How far what is laid out now is moved to from the whole pixel it is drawn on ([`snapped`]).
    static SNAPPED: std::cell::Cell<gpui_kit::Point<gpui_kit::Pixels>> = Default::default();
}

/// Lays out, by `draw`, what is drawn on the whole pixel nearest where it is moved to, `short` of that: it is recorded
/// where it is moved to.
pub(crate) fn snapped<R>(short: gpui_kit::Point<gpui_kit::Pixels>, draw: impl FnOnce() -> R) -> R {
    if !READS {
        return draw();
    }
    let outer = SNAPPED.get();
    SNAPPED.set(outer + short);
    let drawn = draw();
    SNAPPED.set(outer);
    drawn
}

/// `element`, drawn on the whole pixel nearest where it is moved to, `short` of that: recorded where it is moved to, as a
/// browser's box is. Itself, unless the gallery is reading.
pub fn from_whole(
    short: gpui_kit::Point<gpui_kit::Pixels>,
    element: gpui_kit::AnyElement,
) -> gpui_kit::AnyElement {
    #[cfg(feature = "test-support")]
    {
        use gpui_kit::IntoElement as _;
        recording::FromWhole(element, short).into_any_element()
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = short;
        element
    }
}

/// Where an element of the kit's CSS engine is in the tree it was drawn from: the tree, and its node there.
pub type Place = (usize, u32);

/// Something of what an element says, in the document's order ([`DomSaid::says`]).
#[derive(Clone, Debug)]
pub enum Says {
    /// Words of its own, as they were given: before a `text-transform`, and whole where they are painted cut.
    Words(gpui_kit::SharedString),
    /// The element (or span) at this place, by what it says itself.
    Element(Place),
    /// What a foreign element drew at this place: the engine's elements in it, or else the lines it painted.
    Slot(Place),
}

/// Paints what is drawn at a place of a tree, its lines recorded as that place's ([`Says::Slot`]).
pub fn in_slot<R>(
    slot: Place,
    window: &mut gpui_kit::Window,
    paint: impl FnOnce(&mut gpui_kit::Window) -> R,
) -> R {
    #[cfg(feature = "test-support")]
    {
        recording::in_slot(slot, window, paint)
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = slot;
        paint(window)
    }
}

/// What a web element the kit's CSS engine draws is, for a play's `querySelector`: its tag, its module's classes (by
/// their names in the module) and its attributes.
#[derive(Clone, Debug, Default)]
pub struct DomSaid {
    pub tag: gpui_kit::SharedString,
    pub classes: Vec<gpui_kit::SharedString>,
    pub attrs: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)>,
    /// Its own words: its text children, joined, as Testing Library's `getNodeText` reads an element's.
    pub text: gpui_kit::SharedString,
    /// All it says, its own words and its children's in their order, as `textContent` reads them.
    pub says: Vec<Says>,
    /// Where it is in its tree, and the place in another's it is drawn in, where it is the first element of its own.
    pub place: Place,
    pub within: Option<Place>,
    /// What it is from one frame to the next, where it has an identity: what a state is forced on it by
    /// ([`crate::forced::on`]).
    pub kept: Option<u64>,
    /// The elements set as spans in its line of text, which draw no element of their own.
    pub spans: Vec<DomSpan>,
    /// Whether a pseudo-element of its lies over all of the positioned box it is in (`::after` with `inset: 0`), whose
    /// press it takes (a card's title).
    pub over: bool,
    /// Its inline style (`style="…"`), property by property.
    pub style: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)>,
    /// What of its computed style a play reads (`toHaveStyle`), as `getComputedStyle` says it.
    pub computed: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)>,
}

/// An element the engine sets in a line of text as a span (`<code>` in a sentence): it draws no element of its own,
/// so it is recorded with the element whose words it is in.
#[derive(Clone, Debug, Default)]
pub struct DomSpan {
    pub tag: gpui_kit::SharedString,
    pub classes: Vec<gpui_kit::SharedString>,
    pub attrs: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)>,
    /// Its own words, as [`DomSaid::text`].
    pub text: gpui_kit::SharedString,
    /// All it says, as [`DomSaid::says`], and where it is, as [`DomSaid::place`].
    pub says: Vec<Says>,
    pub place: Place,
    /// The span it is in, by its index among the element's spans; `None` for one directly in the element.
    pub parent: Option<usize>,
    /// Whether it isn't a span but an element not drawn (`display: none`), whose words are on the page all the same.
    pub hidden: bool,
}

/// An element the kit's CSS engine draws, recorded as the web's element it stands for ([`DomSaid`]): its box, what
/// it stands in and the lines painted inside it, so a play can find it by a CSS selector. Itself, unless the gallery
/// is reading.
pub fn dom_element(element: gpui_kit::AnyElement, said: DomSaid) -> gpui_kit::AnyElement {
    #[cfg(feature = "test-support")]
    {
        use gpui_kit::IntoElement as _;
        recording::Observed {
            inner: element,
            part: None,
            looping: None,
            kept: None,
            said: None,
            own: None,
            styled: false,
            dom: Some(said),
        }
        .into_any_element()
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = said;
        element
    }
}

/// A name made once and kept for as long as the program runs: a part's name made of its class
/// (`handle::after`).
pub fn intern(name: String) -> &'static str {
    thread_local! {
        static NAMES: std::cell::RefCell<std::collections::HashSet<&'static str>> =
            std::cell::RefCell::new(std::collections::HashSet::new());
    }
    NAMES.with(|names| {
        let mut names = names.borrow_mut();
        match names.get(name.as_str()) {
            Some(kept) => kept,
            None => {
                let kept: &'static str = Box::leak(name.into_boxed_str());
                names.insert(kept);
                kept
            }
        }
    })
}

/// A pseudo-element the kit's CSS engine draws (`::before`, `::after`), named for the motion capture as the web
/// names it by its part's class, with the background it is painted in; `loops` where an animation of its own runs for
/// ever. Itself, unless the gallery is reading.
pub fn pseudo_part(
    element: gpui_kit::AnyElement,
    name: &'static str,
    background: Option<gpui_kit::Hsla>,
    moves: Moves,
    loops: bool,
) -> gpui_kit::AnyElement {
    let looped = Looped {
        scale: Some(moves.scale),
        pseudo: true,
        settles: !loops,
        ..Looped::default()
    };
    styled_part(element, name, None, background, None, Some(looped), moves)
}

/// An element the kit's CSS engine draws with no role of its own, named for the motion capture as the web names
/// it, by its class, with the colours it is painted in (eased). `kept` is what it is from one frame to the next,
/// among what the node or part around it holds: the web samples an element, whatever its name becomes (a step's bar,
/// `now i` then `done i`). Itself, unless the gallery is reading.
pub fn styled_part(
    element: gpui_kit::AnyElement,
    name: &'static str,
    kept: Option<u64>,
    background: Option<gpui_kit::Hsla>,
    color: Option<gpui_kit::Hsla>,
    looped: Option<Looped>,
    moves: Moves,
) -> gpui_kit::AnyElement {
    #[cfg(feature = "test-support")]
    {
        use gpui_kit::IntoElement as _;
        recording::Observed {
            inner: element,
            part: Some(name),
            looping: looped,
            kept,
            said: Some(Said {
                background,
                color,
                moves: Some(moves),
                ..Default::default()
            }),
            own: Some(moves),
            styled: true,
            dom: None,
        }
        .into_any_element()
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = (name, kept, background, color, looped, moves);
        element
    }
}

/// A part of a picture a component paints itself, with no element of its own to observe (a group of an `<svg>`), told as
/// it is painted: its box and its opacity as painted, what moves it of itself, and which of its name it is among all the
/// window draws. Nothing, unless the gallery is reading.
pub fn painted_part(
    name: &'static str,
    which: impl std::hash::Hash,
    bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    opacity: f32,
    moves: Moves,
    window: &gpui_kit::Window,
) {
    #[cfg(feature = "test-support")]
    recording::painted_part(name, which, bounds, opacity, moves, window);
    #[cfg(not(feature = "test-support"))]
    let _ = (name, which, bounds, opacity, moves, window);
}

#[cfg(feature = "test-support")]
thread_local! {
    /// How many frames the frame being drawn asked for by a script's own motion ([`moves_by_script`]).
    static BY_SCRIPT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many it asked for by what never ends ([`never_ends`]).
    static ENDLESS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many frames each window has yet to draw for what never ends ([`on_endless_frame`]).
    static AWAITED: std::cell::RefCell<std::collections::HashMap<gpui_kit::WindowId, usize>> =
        std::cell::RefCell::default();
}

/// Runs `then` at the window's next frame, asked for by what never ends or a script of its own moves on the web: a spec
/// that waits for the window to rest waits for no such frame ([`awaited_for_ever`]).
pub fn on_endless_frame(
    window: &gpui_kit::Window,
    then: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) {
    #[cfg(feature = "test-support")]
    {
        let id = window.window_handle().window_id();
        AWAITED.with_borrow_mut(|awaited| *awaited.entry(id).or_default() += 1);
        window.on_next_frame(move |window, cx| {
            AWAITED.with_borrow_mut(|awaited| {
                if let Some(count) = awaited.get_mut(&id) {
                    *count -= 1;
                }
            });
            then(window, cx);
        });
    }
    #[cfg(not(feature = "test-support"))]
    window.on_next_frame(then);
}

/// How many of the frames `window` waits for are for what never ends.
#[cfg(feature = "test-support")]
pub fn awaited_for_ever(window: gpui_kit::WindowId) -> usize {
    AWAITED.with_borrow(|awaited| awaited.get(&window).copied().unwrap_or(0))
}

/// Told as a part asks for its next frame, where what moves it goes on for ever, an endless animation of the page's: a play
/// waits for it as for any other, but nothing waits for its end before it reads where each thing rests. Nothing, unless the
/// gallery is reading.
pub fn never_ends() {
    #[cfg(feature = "test-support")]
    ENDLESS.set(ENDLESS.get() + 1);
}

/// How many of the frames asked for since the last call were for what never ends.
#[cfg(feature = "test-support")]
pub fn asked_for_ever() -> usize {
    ENDLESS.take()
}

/// Told as a part asks for its next frame, where a script of its own moves it on the web (frame after frame of
/// `requestAnimationFrame`), not an animation of the page's: Storybook waits for the page's alone before it forces a
/// story's states. Nothing, unless the gallery is reading.
pub fn moves_by_script() {
    #[cfg(feature = "test-support")]
    BY_SCRIPT.set(BY_SCRIPT.get() + 1);
}

/// How many of the frames asked for since the last call were scripts' own.
#[cfg(feature = "test-support")]
pub fn asked_by_script() -> usize {
    BY_SCRIPT.take()
}

/// What a browser draws beside the page's words that is no text of the page (a list item's `::marker`): its lines are
/// painted and kept as any other's ([`painted_text`]), and left out of the page's own ([`page_text`]), as the web's
/// capture reads text nodes alone. Itself, unless the gallery is reading.
pub fn beside_text(element: gpui_kit::AnyElement) -> gpui_kit::AnyElement {
    #[cfg(feature = "test-support")]
    {
        use gpui_kit::IntoElement as _;
        recording::Beside(element).into_any_element()
    }
    #[cfg(not(feature = "test-support"))]
    {
        element
    }
}

/// Makes what `draw` prepaints while a component moves it, `by` so much and at `scale` of its size: the first element
/// drawn in it that the motion capture reads is what the web moves, whatever its own style says of it. `behind` is what
/// is painted under it meanwhile, its background where it has none of its own.
pub fn gliding<R>(
    by: gpui_kit::Point<gpui_kit::Pixels>,
    scale: f32,
    behind: Option<gpui_kit::Hsla>,
    draw: impl FnOnce() -> R,
) -> R {
    #[cfg(feature = "test-support")]
    {
        let moves = by != gpui_kit::Point::default() || scale != 1.;
        let around = recording::GLIDE.replace(moves.then_some((by, scale, behind)));
        let drawn = draw();
        recording::GLIDE.set(around);
        drawn
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = (by, scale, behind);
        draw()
    }
}

/// [`gliding`], for a list's item on its way to its place: the web's list sets its style for as long.
pub fn sliding<R>(
    by: gpui_kit::Point<gpui_kit::Pixels>,
    scale: f32,
    behind: Option<gpui_kit::Hsla>,
    draw: impl FnOnce() -> R,
) -> R {
    #[cfg(feature = "test-support")]
    {
        let around = recording::SLIDES.replace(by != gpui_kit::Point::default());
        let drawn = gliding(by, scale, behind, draw);
        recording::SLIDES.set(around);
        drawn
    }
    #[cfg(not(feature = "test-support"))]
    {
        gliding(by, scale, behind, draw)
    }
}

/// A still copy of what has gone, fading: hidden from assistive technology, as the web's clone is, so nothing in it is a
/// node of the tree. Itself, unless the gallery is reading.
pub fn still_copy(element: gpui_kit::AnyElement) -> gpui_kit::AnyElement {
    #[cfg(feature = "test-support")]
    {
        use gpui_kit::IntoElement as _;
        recording::StillCopy(element, false).into_any_element()
    }
    #[cfg(not(feature = "test-support"))]
    {
        element
    }
}

/// Where something stands that may be drawn above the page (a card on its way to its lane): the gallery records it as in
/// what it stands in, as the web's element is.
#[derive(Clone, Default)]
pub struct Standing {
    #[cfg(feature = "test-support")]
    within: std::rc::Rc<std::cell::RefCell<Option<recording::Within>>>,
}

impl Standing {
    /// `element`, recorded where it was last said to stand ([`Standing::here`]). Itself, unless the gallery is reading.
    pub fn of(&self, element: gpui_kit::AnyElement) -> gpui_kit::AnyElement {
        #[cfg(feature = "test-support")]
        {
            use gpui_kit::IntoElement as _;
            recording::Travelling(element, self.within.clone()).into_any_element()
        }
        #[cfg(not(feature = "test-support"))]
        {
            element
        }
    }

    /// It stands in what is drawn now, though it is drawn after, `by` so far from its place and over `behind`.
    pub fn here(&self, by: gpui_kit::Point<gpui_kit::Pixels>, behind: Option<gpui_kit::Hsla>) {
        #[cfg(feature = "test-support")]
        self.within.replace(Some(recording::within((by, behind))));
        #[cfg(not(feature = "test-support"))]
        let _ = (by, behind);
    }
}

/// What a list draws of an item that left it, in its place: on the web it is the item's own element, put back over the
/// page to fade, so the motion capture reads the part drawn first in it as the item it was. Itself, unless the gallery
/// is reading.
pub fn leaving_item(element: gpui_kit::AnyElement) -> gpui_kit::AnyElement {
    #[cfg(feature = "test-support")]
    {
        use gpui_kit::IntoElement as _;
        recording::StillCopy(element, true).into_any_element()
    }
    #[cfg(not(feature = "test-support"))]
    {
        element
    }
}

/// Set right after words drawn cut by GPUI itself: says them whole, as the web's page holds them, for a test that reads
/// its text ([`whole_of`]). Nothing where they are drawn whole, and nothing at all unless the gallery is reading.
pub fn whole_text(whole: impl Into<gpui_kit::SharedString>) -> Option<gpui_kit::AnyElement> {
    #[cfg(feature = "test-support")]
    {
        use gpui_kit::{IntoElement as _, Styled as _};
        let whole = whole.into();
        let says = gpui_kit::canvas(
            |_, _, _| {},
            move |_, _, window, _| recording::says_whole(whole, window),
        );
        Some(says.absolute().size_0().into_any_element())
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = whole;
        None
    }
}

/// What `.part()` makes of an element: itself, unless the gallery is reading.
#[cfg(feature = "test-support")]
pub type NamedPart<E> = recording::Observed<E>;
#[cfg(not(feature = "test-support"))]
pub type NamedPart<E> = E;

/// Names a part that moves but has no role, for the gallery's motion capture: as the web names it, by its `data-part`
/// or its CSS module class (`indicator` for `Segmented.module.css`'s `.indicator`).
pub trait ObservePart: gpui_kit::Element + Sized {
    fn part(self, name: &'static str) -> NamedPart<Self> {
        #[cfg(feature = "test-support")]
        {
            // What was said of it stays for the part observed round it, if any: only whether it loops is taken.
            let said = recording::SAID.take();
            let looping = said.as_ref().and_then(|said| said.looped);
            // What moves it, and what it is painted in, which its own transition may ease.
            let own = said.as_ref().and_then(|said| said.moves);
            let painted = said.as_ref().filter(|said| said.moves.is_some()).cloned();
            recording::SAID.set(said);
            recording::Observed {
                inner: self,
                part: Some(name),
                looping,
                kept: None,
                said: painted,
                own,
                styled: false,
                dom: None,
            }
        }
        #[cfg(not(feature = "test-support"))]
        {
            let _ = name;
            self
        }
    }

    /// A part kept by what it is (`key`), one of several of its name that change places.
    fn keyed_part(self, name: &'static str, key: &str) -> NamedPart<Self> {
        #[cfg(feature = "test-support")]
        {
            let mut part = self.part(name);
            // What it is painted in, as said of it, though nothing of its own moves it.
            let said = recording::SAID.take();
            part.said.clone_from(&said);
            recording::SAID.set(said);
            let mut hasher = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(&(name, key), &mut hasher);
            part.kept = Some(std::hash::Hasher::finish(&hasher));
            part
        }
        #[cfg(not(feature = "test-support"))]
        {
            let _ = key;
            self.part(name)
        }
    }

    /// A part whose component sizes it itself as it moves (a fold's row): the web, where a script sets its style, lists
    /// it wherever its size changed, though it changed at once.
    fn sized_part(self, name: &'static str) -> NamedPart<Self> {
        #[cfg(feature = "test-support")]
        {
            let mut part = self.part(name);
            part.own = Some(Moves {
                ran: true,
                ..part.own.unwrap_or_default()
            });
            part
        }
        #[cfg(not(feature = "test-support"))]
        {
            self.part(name)
        }
    }

    /// A part a script's animation plays on now and then (`element.animate`), told whether one does now: the web lists
    /// it for that alone, and not for a size of its own that changes.
    fn played_part(self, name: &'static str, plays: bool) -> NamedPart<Self> {
        #[cfg(feature = "test-support")]
        {
            let mut part = self.part(name);
            part.own = Some(Moves {
                plays,
                ..part.own.unwrap_or_default()
            });
            part
        }
        #[cfg(not(feature = "test-support"))]
        {
            let _ = plays;
            self.part(name)
        }
    }

    /// A part of one shape of what a script takes from one shape to another, kept by which (`key`): the other's of its
    /// name is another. With `plays`, the script sizes it, and it is told whether its animation plays.
    fn shaped_part(self, name: &'static str, key: &str, plays: Option<bool>) -> NamedPart<Self> {
        #[cfg(feature = "test-support")]
        {
            let mut part = match plays {
                Some(_) => self.sized_part(name),
                None => self.part(name),
            };
            if let (Some(own), Some(plays)) = (&mut part.own, plays) {
                own.plays = plays;
            }
            let mut hasher = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(&(name, key), &mut hasher);
            part.kept = Some(std::hash::Hasher::finish(&hasher));
            part
        }
        #[cfg(not(feature = "test-support"))]
        {
            let _ = (key, plays);
            self.part(name)
        }
    }

    /// A part that goes round for as long as it's shown (`animation: … infinite`), as it is now ([`Looped`]): the
    /// motion capture samples it, and doesn't wait for it to settle.
    fn looping_part(self, name: &'static str, looped: Looped) -> NamedPart<Self> {
        #[cfg(feature = "test-support")]
        {
            recording::Observed {
                inner: self,
                part: Some(name),
                looping: Some(looped),
                kept: None,
                said: None,
                own: None,
                styled: false,
                dom: None,
            }
        }
        #[cfg(not(feature = "test-support"))]
        {
            let _ = (name, looped);
            self
        }
    }
}

impl<E: gpui_kit::Element> ObservePart for E {}

#[cfg(feature = "test-support")]
mod recording {
    use std::{
        cell::RefCell,
        collections::{HashMap, HashSet},
        hash::{Hash, Hasher},
        ops::Range,
    };

    use gpui_kit::{
        App, Bounds, Carrying, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
        LayoutId, PaintedText, Pixels, Window, accesskit, px,
    };

    /// A part's accessibility node, as GPUI builds it for a screen reader, and where it was painted.
    #[derive(Clone, Debug)]
    pub struct Node {
        /// The node's id in the window's AccessKit tree, as `debug_a11y_tree_json` writes it (`accesskit_id`).
        pub id: u64,
        /// The ids of the identified elements it sits in, and its own last: how deep it is, and in what.
        pub path: Vec<ElementId>,
        pub node: accesskit::Node,
        /// Its border box, in the window's logical pixels, as drawn: scaled where it is painted scaled.
        pub bounds: Bounds<Pixels>,
        /// Its border box as laid out, before any scale it is painted at.
        pub laid: Bounds<Pixels>,
        /// Whether any of it shows inside the window and its clip.
        pub visible: bool,
        /// The overlay it is in, numbered 1, 2, … in the order they are drawn; 0 for the page.
        pub layer: usize,
        /// What it is painted through: the window, or the list that scrolls it.
        pub clip: Bounds<Pixels>,
        /// The lines of text painted inside it, as indices into [`painted_text`]: its words. Empty while the window
        /// doesn't keep what it paints.
        pub lines: Range<usize>,
        /// The opacity it was painted at: its own times its ancestors'.
        pub opacity: f32,
        /// Whether it was painted: one hidden (`visibility: hidden`) keeps its place and paints nothing.
        pub painted: bool,
        /// What the kit's CSS engine said of it, where it painted it: its colours and its attributes.
        pub said: Option<super::Said>,
        /// Whether the focus said to be its own ([`super::Said::focus`]) is focused.
        pub focused: bool,
        /// The nearest node or named part it was drawn in.
        pub above: Option<Above>,
        /// What the scene moves it with, once, where it does: [`nodes`] has its box and its opacity as the window shows it by then.
        pub carried: Option<Carrying>,
    }

    /// A node or a named part, by its index in [`nodes`] or [`parts`]: what something was drawn in.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Above {
        Node(usize),
        Part(usize),
    }

    /// A part named with [`super::ObservePart::part`], as a frame drew it.
    #[derive(Clone, Debug)]
    pub struct Part {
        pub name: &'static str,
        /// Its box as drawn, moved and scaled, in the window's logical pixels: before it is turned.
        pub bounds: Bounds<Pixels>,
        /// Its box as laid out, before any scale it is painted at.
        pub laid: Bounds<Pixels>,
        /// Where it loops for ever (`ObservePart::looping_part`), where it is in its round; nothing waits for it to
        /// settle.
        pub looped: Option<super::Looped>,
        /// Which element it is drawn under, by the ids there: two cards of one name, each its own trigger's, are two.
        pub place: u64,
        /// Its own id, where it has one: one put in another's place in a frame is another.
        pub own: Option<u64>,
        /// What it is from one frame to the next, among what the node or part it was drawn in holds, where the
        /// kit's CSS engine says: its name may change (`now i`, then `done i`), as its classes do.
        pub kept: Option<u64>,
        /// The background it is painted in, where the kit's CSS engine says it (a pseudo-element's).
        pub colours: Option<(Option<Hsla>, Option<Hsla>)>,
        /// What moves it of itself, where the kit's CSS engine draws it.
        pub moves: Option<super::Moves>,
        /// Whether the engine named it, by its class, and not a component.
        pub styled: bool,
        /// The nearest node or named part it was drawn in.
        pub above: Option<Above>,
        /// Whether it was painted: one hidden (`visibility: hidden`) keeps its place and paints nothing.
        pub painted: bool,
        /// Whether it is an item that left its list, drawn on as it goes ([`super::leaving_item`]).
        pub left: bool,
        pub opacity: f32,
        pub visible: bool,
        pub layer: usize,
        /// What the scene moves it with, once, where it does: [`parts`] has its box and its opacity as the window shows it
        /// by then.
        pub carried: Option<Carrying>,
    }

    /// An element of the kit's CSS engine, as a frame drew it ([`super::dom_element`]).
    #[derive(Clone, Debug)]
    pub struct Dom {
        pub tag: gpui_kit::SharedString,
        pub classes: Vec<gpui_kit::SharedString>,
        pub attrs: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)>,
        /// Its box as drawn, in the window's logical pixels.
        pub bounds: Bounds<Pixels>,
        /// The element of the engine's it stands in, by its index in [`dom`].
        pub parent: Option<usize>,
        pub layer: usize,
        /// The lines painted inside it, as indices into [`painted_text`].
        pub lines: Range<usize>,
        pub visible: bool,
        /// Its own words ([`super::DomSaid::text`]).
        pub text: gpui_kit::SharedString,
        /// All it says, where it is and what it is drawn in ([`super::DomSaid::says`], [`super::DomSaid::place`]).
        pub says: Vec<super::Says>,
        pub place: super::Place,
        pub within: Option<super::Place>,
        /// What it is from one frame to the next ([`super::DomSaid::kept`]).
        pub kept: Option<u64>,
        /// The node of the accessibility tree that is this very element, where it has one ([`Node::id`]).
        pub node: Option<u64>,
        /// Whether it lies over all of the positioned box it is in ([`super::DomSaid::over`]).
        pub over: bool,
        /// The focus it takes and how far it scrolls, where it does either.
        pub interactive: Option<gpui_kit::KeptInteractive>,
        /// The spans in its line of text ([`super::DomSaid::spans`]).
        pub spans: Vec<super::DomSpan>,
        /// Its inline style ([`super::DomSaid::style`]).
        pub style: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)>,
        /// What of its computed style is kept ([`super::DomSaid::computed`]).
        pub computed: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)>,
        /// What the scene moves it with, once, where it does: [`dom`] has its box where the window shows it by then.
        pub carried: Option<Carrying>,
    }

    /// `bounds` as drawn, where the window shows them now.
    fn shown(bounds: Bounds<Pixels>, carried: Option<&Carrying>) -> Bounds<Pixels> {
        carried.map_or(bounds, |carried| carried.shows(bounds))
    }

    fn shown_opacity(opacity: f32, carried: Option<&Carrying>) -> f32 {
        opacity * carried.map_or(1., Carrying::opacity)
    }

    /// The elements of the kit's CSS engine the window drew since [`begin_frame`], each after what it stands in.
    pub fn dom(window: &Window) -> Vec<Dom> {
        FRAMES
            .with(|frames| {
                frames
                    .borrow()
                    .get(&key(window))
                    .map(|frame| frame.dom.clone())
                    .unwrap_or_default()
            })
            .into_iter()
            .map(|one| Dom {
                bounds: shown(one.bounds, one.carried.as_ref()),
                ..one
            })
            .collect()
    }

    /// The lines painted at each place of a tree a foreign element was drawn at ([`super::Says::Slot`]).
    pub fn slots(window: &Window) -> HashMap<super::Place, Range<usize>> {
        FRAMES.with(|frames| {
            frames
                .borrow()
                .get(&key(window))
                .map(|frame| frame.slots.clone())
                .unwrap_or_default()
        })
    }

    pub(super) fn in_slot<R>(
        slot: super::Place,
        window: &mut Window,
        paint: impl FnOnce(&mut Window) -> R,
    ) -> R {
        if !RECORDS.get() {
            return paint(window);
        }
        let start = take_lines(window);
        let painted = paint(window);
        let end = take_lines(window);
        FRAMES.with(|frames| {
            if let Some(frame) = frames.borrow_mut().get_mut(&key(window)) {
                frame.slots.insert(slot, start..end);
            }
        });
        painted
    }

    #[derive(Default)]
    struct Frame {
        /// Which of the frame's nodes, and of the window's kept interactive elements, an element of the engine's is.
        claimed: (HashSet<usize>, HashSet<usize>),
        slots: HashMap<super::Place, Range<usize>>,
        nodes: Vec<Node>,
        parts: Vec<Part>,
        dom: Vec<Dom>,
        /// The lines of text the frame painted, taken from the window as each part paints.
        lines: Vec<PaintedText>,
        /// Those of them that are no text of the page ([`super::beside_text`]).
        beside: Vec<Range<usize>>,
    }

    /// Says the line painted last whole, where it was drawn cut.
    pub(super) fn says_whole(whole: gpui_kit::SharedString, window: &mut Window) {
        take_lines(window);
        FRAMES.with(|frames| {
            let mut frames = frames.borrow_mut();
            let last = frames
                .get_mut(&key(window))
                .and_then(|frame| frame.lines.last_mut());
            if let Some(line) = last.filter(|line| line.text != whole) {
                line.whole = Some(whole);
            }
        });
    }

    thread_local! {
        static FRAMES: RefCell<HashMap<u64, Frame>> = RefCell::new(HashMap::new());
        /// The elements each window's frame before drew.
        static LAST: RefCell<HashMap<u64, Vec<Dom>>> = RefCell::new(HashMap::new());
        /// The nodes and named parts being prepainted now, the innermost last: what a new one is drawn in.
        static ABOVE: RefCell<Vec<Above>> = const { RefCell::new(Vec::new()) };
        /// The engine's elements being prepainted now, the innermost last: what a new one stands in.
        static DOM_STACK: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
        /// How the component around what is prepainted now moves it, until an element takes it ([`super::gliding`]).
        /// Whether that is its list's doing ([`super::sliding`]).
        pub(super) static SLIDES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        pub(super) static GLIDE: std::cell::Cell<Option<Glide>> =
            const { std::cell::Cell::new(None) };
        /// Whether what is prepainted now is in a still copy ([`super::still_copy`]).
        static COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Whether the part observed next is an item that left its list ([`super::leaving_item`]).
        static LEFT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// How far from its place what is drawn next travels: the web's is a copy of it, beside the item itself, which
        /// waits unseen there.
        static TRAVELS: std::cell::Cell<Option<Travel>> = const { std::cell::Cell::new(None) };
        /// What was said of the part observed next ([`super::say`]).
        pub(crate) static SAID: std::cell::Cell<Option<super::Said>> =
            const { std::cell::Cell::new(None) };
        /// The overlay being laid out now, and how many the frame has drawn so far.
        static LAYER: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    }

    /// The layer a part is recorded in: the page's, or an overlay's of its own (a popover, a menu, a dialog), as the web's
    /// overlays are in theirs.
    #[derive(Clone, Copy, Default)]
    pub struct Layer(usize);

    impl Layer {
        /// A new one, over all the frame has drawn so far.
        pub fn over() -> Layer {
            let (now, drawn) = LAYER.get();
            LAYER.set((now, drawn + 1));
            Layer(drawn + 1)
        }

        /// The one being drawn in: what is kept in it and drawn alone is in it still.
        pub fn now() -> Layer {
            Layer(LAYER.get().0)
        }

        /// `f`, laying out or drawing what is in it.
        pub fn within<R>(self, f: impl FnOnce() -> R) -> R {
            let (outer, drawn) = LAYER.get();
            LAYER.set((self.0, drawn.max(self.0)));
            let result = f();
            let (_, drawn) = LAYER.get();
            LAYER.set((outer, drawn));
            result
        }
    }

    fn key(window: &Window) -> u64 {
        window.window_handle().window_id().as_u64()
    }

    thread_local! {
        /// Whether what is drawn is recorded: always, but in an app read only when asked ([`record`]).
        static RECORDS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// The lines with a box set among their words, and those words run by run ([`runs_of`]).
        static AMONG: RefCell<Vec<(PaintedText, Vec<PaintedText>)>> = const { RefCell::new(Vec::new()) };
        /// The lines with spans of their own among their words, and the words of each ([`spans_of`]).
        static SPANS: RefCell<Vec<(PaintedText, Vec<PaintedText>)>> = const { RefCell::new(Vec::new()) };
        /// The lines drawn with words of a pseudo-element's, and what they say without them ([`whole_of`]).
        static WRITTEN: RefCell<Vec<(PaintedText, String)>> = const { RefCell::new(Vec::new()) };
    }

    /// Keeps the runs of words of a line with a box (a picker, a chip) set among them.
    pub(crate) fn set_among(line: &PaintedText, runs: Vec<PaintedText>) {
        if RECORDS.get() {
            AMONG.with(|among| among.borrow_mut().push((line.clone(), runs)));
        }
    }

    /// The runs of words of a line painted since [`begin_frame`] between the boxes set among them, each where it
    /// stands: none for a line of words alone.
    pub fn runs_of(line: &PaintedText) -> Vec<PaintedText> {
        AMONG.with(|among| {
            (among.borrow().iter())
                .find(|(whole, _)| whole.bounds == line.bounds && whole.text == line.text)
                .map(|(_, runs)| runs.clone())
                .unwrap_or_default()
        })
    }

    /// Keeps what a line drawn with a pseudo-element's words says in the document: all but those.
    pub(crate) fn set_said(line: &PaintedText, said: &str) {
        if RECORDS.get() {
            let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
            WRITTEN.with(|kept| kept.borrow_mut().push((line.clone(), said)));
        }
    }

    /// Keeps the words of each span in a line: inline code, a link.
    pub(crate) fn set_spans(line: &PaintedText, spans: Vec<PaintedText>) {
        if RECORDS.get() {
            SPANS.with(|kept| kept.borrow_mut().push((line.clone(), spans)));
        }
    }

    /// The words of each span in a line painted since [`begin_frame`], each where it stands, the outer before the
    /// inner: none for a line of words alone.
    pub fn spans_of(line: &PaintedText) -> Vec<PaintedText> {
        SPANS.with(|spans| {
            (spans.borrow().iter())
                .find(|(whole, _)| whole.bounds == line.bounds && whole.text == line.text)
                .map(|(_, spans)| spans.clone())
                .unwrap_or_default()
        })
    }

    /// All a line painted since [`begin_frame`] says, as the DOM's text has it, where it is drawn cut short or with a
    /// pseudo-element's words: none for a line drawn as it is written.
    pub fn whole_of(line: &PaintedText) -> Option<String> {
        let said = WRITTEN.with(|said| {
            (said.borrow().iter())
                .find(|(whole, _)| whole.bounds == line.bounds && whole.text == line.text)
                .map(|(_, said)| said.clone())
        });
        if said.is_some() {
            return said;
        }
        let whole = line.whole.as_ref()?;
        Some(whole.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    /// Records what is drawn from now on, or none of it: an app that is read now and then
    /// (`apps/native/crates/app/src/hooks.rs`) records only the frame it is read from, so what it drew before isn't kept.
    pub fn record(on: bool) {
        RECORDS.set(on);
    }

    /// Whether what is drawn now is recorded.
    pub fn records() -> bool {
        RECORDS.get()
    }

    /// Forgets what the window drew before: call it before the frame to read.
    pub fn begin_frame(window: &Window) {
        LAYER.set((0, 0));
        DOM_STACK.with(|stack| stack.borrow_mut().clear());
        ABOVE.with(|stack| stack.borrow_mut().clear());
        AMONG.with(|among| among.borrow_mut().clear());
        SPANS.with(|spans| spans.borrow_mut().clear());
        WRITTEN.with(|said| said.borrow_mut().clear());
        let gone = FRAMES.with(|frames| frames.borrow_mut().remove(&key(window)));
        if let Some(mut gone) = gone {
            // What its node says of an element's state is its attribute on the web.
            let nodes: HashMap<u64, usize> = (gone.nodes.iter().enumerate())
                .map(|(at, node)| (node.id, at))
                .collect();
            for one in &mut gone.dom {
                let Some(at) = one.node.and_then(|id| nodes.get(&id)) else {
                    continue;
                };
                let node = &gone.nodes[*at].node;
                let toggled = match node.role() {
                    accesskit::Role::Button => "aria-pressed",
                    _ => "aria-checked",
                };
                let said = [
                    ("aria-expanded", node.is_expanded()),
                    ("aria-selected", node.is_selected()),
                    (
                        toggled,
                        (node.toggled()).map(|toggled| toggled == accesskit::Toggled::True),
                    ),
                ];
                for (name, value) in said {
                    if let Some(value) = value
                        && one.attrs.iter().all(|(own, _)| own.as_ref() != name)
                    {
                        one.attrs.push((name.into(), value.to_string().into()));
                    }
                }
            }
            LAST.with(|last| last.borrow_mut().insert(key(window), gone.dom));
        }
    }

    /// How much the window has drawn since [`begin_frame`]: more once it is drawn again with none begun, as a test's
    /// window is when something changes what it shows.
    pub fn drawn(window: &Window) -> usize {
        FRAMES.with(|frames| {
            (frames.borrow().get(&key(window))).map_or(0, |frame| {
                frame.nodes.len() + frame.parts.len() + frame.dom.len()
            })
        })
    }

    /// The elements of the kit's CSS engine the frame before this one drew ([`dom`]): what a selector is read
    /// against while this one is made.
    pub fn last_dom(window: &Window) -> Vec<Dom> {
        LAST.with(|last| last.borrow().get(&key(window)).cloned().unwrap_or_default())
    }

    /// The lines of text the window painted since [`begin_frame`], in the order they were painted, whatever drew them:
    /// read in place of `Window::take_painted_text`, since each part takes the lines painted inside it as it paints.
    pub fn painted_text(window: &mut Window) -> Vec<PaintedText> {
        take_lines(window);
        FRAMES
            .with(|frames| {
                frames
                    .borrow()
                    .get(&key(window))
                    .map(|frame| frame.lines.clone())
                    .unwrap_or_default()
            })
            .into_iter()
            .map(|line| PaintedText {
                bounds: shown(line.bounds, line.carried.as_ref()),
                opacity: shown_opacity(line.opacity, line.carried.as_ref()),
                ..line
            })
            .collect()
    }

    /// The lines of [`painted_text`] that are text of the page, as the web's capture reads it: without what was
    /// painted beside it ([`super::beside_text`]).
    pub fn page_text(window: &mut Window) -> Vec<PaintedText> {
        let lines = painted_text(window);
        let beside = FRAMES.with(|frames| {
            frames
                .borrow()
                .get(&key(window))
                .map(|frame| frame.beside.clone())
                .unwrap_or_default()
        });
        lines
            .into_iter()
            .enumerate()
            .filter(|(index, _)| !beside.iter().any(|range| range.contains(index)))
            .map(|(_, line)| line)
            .collect()
    }

    /// An element whose lines are no text of the page ([`super::beside_text`]).
    pub struct Beside(pub(super) gpui_kit::AnyElement);

    impl Element for Beside {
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
            (self.0.request_layout(window, cx), ())
        }

        fn prepaint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            self.0.prepaint(window, cx);
        }

        fn paint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            let start = take_lines(window);
            self.0.paint(window, cx);
            let end = take_lines(window);
            FRAMES.with(|frames| {
                if let Some(frame) = frames.borrow_mut().get_mut(&key(window)) {
                    frame.beside.push(start..end);
                }
            });
        }
    }

    /// How a component moves what is in it: by how far, at what scale, and what it paints under it.
    type Glide = (gpui_kit::Point<Pixels>, f32, Option<Hsla>);

    /// An element nothing in is a node of the tree ([`super::still_copy`]), or, where it says so, an item that left its
    /// list ([`super::leaving_item`]).
    pub struct StillCopy(pub(super) gpui_kit::AnyElement, pub(super) bool);

    impl Element for StillCopy {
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
            (self.0.request_layout(window, cx), ())
        }

        fn prepaint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            if self.1 {
                LEFT.set(true);
                // The web's is at the end of the body, outside the page it left: what looks for its words there finds
                // the item's own alone, where it has come back meanwhile.
                Layer::over().within(|| self.0.prepaint(window, cx));
                LEFT.set(false);
                return;
            }
            let around = COPY.replace(true);
            self.0.prepaint(window, cx);
            COPY.set(around);
        }

        fn paint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            self.0.paint(window, cx);
        }
    }

    /// What is being drawn, in the tree and in the engine's, and how far from there what is drawn after it goes.
    pub(super) type Within = (Vec<Above>, Vec<usize>, Travel);

    /// How far from its place a thing is drawn, and what fills it where it has no background of its own.
    type Travel = (gpui_kit::Point<Pixels>, Option<Hsla>);

    pub(super) fn within(by: Travel) -> Within {
        let above = ABOVE.with(|stack| stack.borrow().clone());
        (above, DOM_STACK.with(|stack| stack.borrow().clone()), by)
    }

    /// An element that may be drawn later than what it stands in ([`super::Standing`]).
    pub struct Travelling(
        pub(super) gpui_kit::AnyElement,
        pub(super) std::rc::Rc<RefCell<Option<Within>>>,
    );

    impl Element for Travelling {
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
            (self.0.request_layout(window, cx), ())
        }

        fn again(&mut self, _: &mut (), (): ()) -> bool {
            self.0.again()
        }

        fn prepaint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            let Some((above, dom, by)) = self.1.take() else {
                self.0.prepaint(window, cx);
                return;
            };
            let above = ABOVE.replace(above);
            let dom = DOM_STACK.replace(dom);
            TRAVELS.set(Some(by));
            self.0.prepaint(window, cx);
            TRAVELS.set(None);
            ABOVE.set(above);
            DOM_STACK.set(dom);
        }

        fn paint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            self.0.paint(window, cx);
        }
    }

    /// An element recorded so far from where it is drawn ([`super::from_whole`]).
    pub struct FromWhole(
        pub(super) gpui_kit::AnyElement,
        pub(super) gpui_kit::Point<Pixels>,
    );

    impl Element for FromWhole {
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
            (self.0.request_layout(window, cx), ())
        }

        fn again(&mut self, _: &mut (), (): ()) -> bool {
            self.0.again()
        }

        fn prepaint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            super::snapped(self.1, || self.0.prepaint(window, cx));
        }

        fn paint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            self.0.paint(window, cx);
        }
    }

    /// Moves the lines the window painted since the last call into the frame's; how many the frame has then.
    fn take_lines(window: &mut Window) -> usize {
        let painted = window.take_painted_text();
        FRAMES.with(|frames| {
            let mut frames = frames.borrow_mut();
            let frame = frames.entry(key(window)).or_default();
            frame.lines.extend(painted);
            frame.lines.len()
        })
    }

    /// The nodes the window painted since [`begin_frame`], in the order they were painted: the tree's order, parents
    /// first.
    pub fn nodes(window: &Window) -> Vec<Node> {
        FRAMES
            .with(|frames| {
                frames
                    .borrow()
                    .get(&key(window))
                    .map(|frame| frame.nodes.clone())
                    .unwrap_or_default()
            })
            .into_iter()
            .map(|node| Node {
                bounds: shown(node.bounds, node.carried.as_ref()),
                opacity: shown_opacity(node.opacity, node.carried.as_ref()),
                ..node
            })
            .collect()
    }

    /// The named parts the window painted since [`begin_frame`], in the order they were painted.
    pub fn parts(window: &Window) -> Vec<Part> {
        let mut parts = FRAMES.with(|frames| {
            frames
                .borrow()
                .get(&key(window))
                .map(|frame| frame.parts.clone())
                .unwrap_or_default()
        });
        for part in &mut parts {
            part.bounds = shown(part.bounds, part.carried.as_ref());
            part.opacity = shown_opacity(part.opacity, part.carried.as_ref());
        }
        // What is left of a modal's parts, each another of its name, as the web's copy is.
        let left = window.left_behind().iter();
        let page = Bounds::new(Default::default(), window.viewport_size_unasked());
        parts.extend(left.filter_map(|left| {
            let goes = left
                .about
                .downcast_ref::<crate::motion::leave_behind::Goes>()?;
            let mut hasher = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(goes.part, &mut hasher);
            let (opacity, scale) = (left.opacity, left.scale);
            let middle = left.bounds.center();
            let drawn = left.bounds.size.map(|side| side * scale);
            Some(Part {
                name: goes.part,
                bounds: Bounds::centered_at(middle, drawn),
                laid: left.bounds,
                looped: None,
                place: 0,
                own: None,
                kept: Some(std::hash::Hasher::finish(&hasher)),
                colours: None,
                moves: Some(super::Moves {
                    opacity,
                    scale,
                    shift: [0., 0., goes.across, 0.],
                    ..Default::default()
                }),
                styled: false,
                above: None,
                painted: true,
                left: false,
                opacity,
                // Read once the frame is drawn: it is cut by the window alone.
                visible: left.bounds.intersects(&page),
                layer: 0,
                carried: None,
            })
        }));
        parts
    }

    /// The id GPUI gives the element's node in the AccessKit tree: its path's hash, which is all a `GlobalElementId`
    /// hashes (gpui's `GlobalElementId::accesskit_node_id`, which is the crate's own).
    fn node_id(id: &GlobalElementId) -> u64 {
        struct Taken(u64);
        impl Hasher for Taken {
            fn write(&mut self, _: &[u8]) {
                unreachable!("a GlobalElementId hashes as its path's hash alone")
            }
            fn write_u64(&mut self, hash: u64) {
                self.0 = hash;
            }
            fn finish(&self) -> u64 {
                self.0
            }
        }
        let mut taken = Taken(0);
        id.hash(&mut taken);
        taken.0
    }

    /// Changes the frame's node at `index`, as its part paints.
    fn update(window: &Window, index: usize, change: impl FnOnce(&mut Node)) {
        FRAMES.with(|frames| {
            if let Some(node) = frames
                .borrow_mut()
                .get_mut(&key(window))
                .and_then(|frame| frame.nodes.get_mut(index))
            {
                change(node);
            }
        });
    }

    pub fn painted_part(
        name: &'static str,
        which: impl std::hash::Hash,
        bounds: Bounds<Pixels>,
        opacity: f32,
        moves: super::Moves,
        window: &Window,
    ) {
        if !RECORDS.get() {
            return;
        }
        let mut hasher = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&(name, which), &mut hasher);
        FRAMES.with(|frames| {
            let mut frames = frames.borrow_mut();
            frames.entry(key(window)).or_default().parts.push(Part {
                name,
                bounds,
                laid: bounds,
                looped: None,
                place: 0,
                own: None,
                kept: Some(std::hash::Hasher::finish(&hasher)),
                colours: None,
                moves: Some(moves),
                styled: true,
                above: None,
                painted: true,
                left: false,
                opacity,
                visible: shows(bounds, window),
                layer: LAYER.get().0,
                carried: window.carrying(),
            });
        });
    }

    fn shows(bounds: Bounds<Pixels>, window: &Window) -> bool {
        let clipped = bounds
            .intersect(&window.shown_mask().bounds)
            .intersect(&Bounds::new(
                Default::default(),
                window.viewport_size_unasked(),
            ));
        clipped.size.width > px(0.) && clipped.size.height > px(0.)
    }

    /// A part as the gallery reads it: everything goes to the part, and its node is recorded as it is laid out.
    pub struct Observed<E> {
        pub(super) inner: E,
        /// Its name, where it is a part named for the motion capture rather than one with a role.
        pub(super) part: Option<&'static str>,
        /// Where it loops for ever, where it is in its round.
        pub(super) looping: Option<super::Looped>,
        /// What it is from one frame to the next, where the CSS engine says ([`super::styled_part`]).
        pub(super) kept: Option<u64>,
        /// What the CSS engine said of it.
        pub(super) said: Option<super::Said>,
        /// What moves a named part of itself, where the CSS engine draws it.
        pub(super) own: Option<super::Moves>,
        /// Whether it is the CSS engine that names it, not a component.
        pub(super) styled: bool,
        /// Where it is an element of the CSS engine's, what web element it stands for.
        pub(super) dom: Option<super::DomSaid>,
    }

    /// Styled as its part is, so a part named for the capture can still be styled by what wraps it (a list's item).
    impl<E: gpui_kit::Styled> gpui_kit::Styled for Observed<E> {
        fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
            self.inner.style()
        }
    }

    /// Which of the frame's records is this part's.
    #[derive(Clone, Copy)]
    pub enum Recorded {
        Node(usize),
        Part(usize),
        Dom(usize),
    }

    impl<E: Element> Element for Observed<E> {
        type RequestLayoutState = E::RequestLayoutState;
        /// The inner part's, and which of the frame's nodes is this part's.
        type PrepaintState = (E::PrepaintState, Option<Recorded>);

        fn id(&self) -> Option<ElementId> {
            self.inner.id()
        }

        fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
            self.inner.source_location()
        }

        fn request_layout(
            &mut self,
            id: Option<&GlobalElementId>,
            inspector: Option<&InspectorElementId>,
            window: &mut Window,
            cx: &mut App,
        ) -> (LayoutId, Self::RequestLayoutState) {
            self.inner.request_layout(id, inspector, window, cx)
        }

        fn again(
            &mut self,
            layout: &mut Self::RequestLayoutState,
            (prepaint, _): Self::PrepaintState,
        ) -> bool {
            self.inner.again(layout, prepaint)
        }

        fn prepaint(
            &mut self,
            id: Option<&GlobalElementId>,
            inspector: Option<&InspectorElementId>,
            bounds: Bounds<Pixels>,
            layout: &mut Self::RequestLayoutState,
            window: &mut Window,
            cx: &mut App,
        ) -> Self::PrepaintState {
            let node = self.part.is_none() && self.dom.is_none();
            if !RECORDS.get() || (node && COPY.get()) {
                let prepainted = self
                    .inner
                    .prepaint(id, inspector, bounds, layout, window, cx);
                return (prepainted, None);
            }
            if self.dom.is_none()
                && let Some((by, scale, behind)) = GLIDE.take()
            {
                let slides = SLIDES.take();
                let moved = |own: Option<super::Moves>| {
                    let own = own.unwrap_or_default();
                    let [x, y, wide, tall] = own.shift;
                    Some(super::Moves {
                        shift: [x + f32::from(by.x), y + f32::from(by.y), wide, tall],
                        scale: own.scale * scale,
                        ran: true,
                        slides,
                        ..own
                    })
                };
                match (&self.part, &mut self.said) {
                    (Some(_), said) => {
                        self.own = moved(self.own);
                        // What is painted under it as it passes is its background, as the web's is.
                        if let Some(behind) = behind {
                            let said = said.get_or_insert_default();
                            said.background = said.background.or(Some(behind));
                        }
                    }
                    (None, Some(said)) => {
                        said.moves = moved(said.moves);
                        said.background = said.background.or(behind);
                    }
                    (None, None) => {}
                }
            }
            // Recorded before the part's children prepaint, so a parent comes before what it holds.
            // Where it's drawn: a part scaled as it's painted (a button pressed, an overlay popping open) has its
            // box scaled, as a browser's box is under `transform: scale()`.
            let mut drawn = window.paint_scale().map_bounds(bounds);
            // What is put on whole pixels as it moves is where it moves to, as a browser's box is, not on the pixel.
            drawn.origin += super::SNAPPED.get();
            if let Some(said) = &self.dom {
                let index = FRAMES.with(|frames| {
                    let mut frames = frames.borrow_mut();
                    let frame = frames.entry(key(window)).or_default();
                    frame.dom.push(Dom {
                        tag: said.tag.clone(),
                        classes: said.classes.clone(),
                        attrs: said.attrs.clone(),
                        bounds: drawn,
                        parent: DOM_STACK.with(|stack| stack.borrow().last().copied()),
                        layer: LAYER.get().0,
                        lines: 0..0,
                        visible: false,
                        text: said.text.clone(),
                        says: said.says.clone(),
                        place: said.place,
                        within: said.within,
                        kept: said.kept,
                        node: None,
                        over: said.over,
                        interactive: None,
                        spans: said.spans.clone(),
                        style: said.style.clone(),
                        computed: said.computed.clone(),
                        carried: window.carrying(),
                    });
                    (frame.dom.len() - 1, frame.nodes.len())
                });
                let (index, nodes) = index;
                let kept = window.kept_interactive().len();
                DOM_STACK.with(|stack| stack.borrow_mut().push(index));
                let prepainted = self
                    .inner
                    .prepaint(id, inspector, bounds, layout, window, cx);
                DOM_STACK.with(|stack| stack.borrow_mut().pop());
                // The node and the interactive element that are this one: the first since it began, where it was laid
                // out in its box and is nothing it holds.
                FRAMES.with(|frames| {
                    let mut frames = frames.borrow_mut();
                    let Some(frame) = frames.get_mut(&key(window)) else {
                        return;
                    };
                    let own = (frame.nodes.get(nodes))
                        .filter(|node| node.laid == bounds)
                        .map(|node| node.id);
                    if own.is_some() && frame.claimed.0.insert(nodes) {
                        frame.dom[index].node = own;
                    }
                    let own = window.kept_interactive().get(kept);
                    if let Some(own) = own.filter(|own| own.bounds == bounds)
                        && frame.claimed.1.insert(kept)
                    {
                        frame.dom[index].interactive = Some(own.clone());
                    }
                });
                return (prepainted, Some(Recorded::Dom(index)));
            }
            // A part a component named, round the engine's own of that name: one element, which it names already.
            if self.styled
                && FRAMES.with(|frames| {
                    let mut frames = frames.borrow_mut();
                    let parts = &mut frames.entry(key(window)).or_default().parts;
                    let Some(Above::Part(at)) = ABOVE.with(|stack| stack.borrow().last().copied())
                    else {
                        return false;
                    };
                    match parts.get_mut(at) {
                        Some(part) if Some(part.name) == self.part && part.laid == bounds => {
                            part.moves = part.moves.or(self.own);
                            true
                        }
                        _ => false,
                    }
                })
            {
                let prepainted = self
                    .inner
                    .prepaint(id, inspector, bounds, layout, window, cx);
                return (prepainted, None);
            }
            // The other way round, the element a component draws where the engine's stands for it (`<Icon
            // className={s.chev} />`, turned by the component itself): one again, looping as the component says.
            if !self.styled
                && self.part.is_some()
                && FRAMES.with(|frames| {
                    let mut frames = frames.borrow_mut();
                    let parts = &mut frames.entry(key(window)).or_default().parts;
                    let Some(Above::Part(at)) = ABOVE.with(|stack| stack.borrow().last().copied())
                    else {
                        return false;
                    };
                    match parts.get_mut(at) {
                        // One the component moves between the two (a morph's glide) is as large where it moves it to,
                        // and is drawn there: the move is the element's own.
                        Some(part)
                            if part.styled
                                && Some(part.name) == self.part
                                && part.laid.size == bounds.size =>
                        {
                            let by = bounds.origin - part.laid.origin;
                            let own = part.moves.unwrap_or_default();
                            let scale = match part.bounds.size.width > gpui_kit::px(0.) {
                                true => drawn.size.width / part.bounds.size.width,
                                false => 1.,
                            };
                            if by != gpui_kit::Point::default() || scale != 1. {
                                let [x, y, wide, tall] = own.shift;
                                part.moves = Some(super::Moves {
                                    shift: [x + f32::from(by.x), y + f32::from(by.y), wide, tall],
                                    scale: own.scale * scale,
                                    ran: true,
                                    ..own
                                });
                                (part.laid, part.bounds) = (bounds, drawn);
                            }
                            part.looped = self.looping.or(part.looped);
                            part.styled = false;
                            true
                        }
                        _ => false,
                    }
                })
            {
                let prepainted = self
                    .inner
                    .prepaint(id, inspector, bounds, layout, window, cx);
                return (prepainted, None);
            }
            let place = window.with_global_id("part".into(), |id, _| node_id(id));
            let own = self.inner.id().map(|own| {
                let mut hasher = std::hash::DefaultHasher::new();
                std::hash::Hash::hash(&own, &mut hasher);
                std::hash::Hasher::finish(&hasher)
            });
            // A part of no role that is live is a node for what it holds alone, as a web's is.
            let role =
                (self.inner.a11y_role()).filter(|role| *role != gpui_kit::Role::GenericContainer);
            let index = match (id, role, self.part) {
                (_, _, Some(name)) => FRAMES.with(|frames| {
                    let mut frames = frames.borrow_mut();
                    let frame = frames.entry(key(window)).or_default();
                    frame.parts.push(Part {
                        name,
                        place,
                        own,
                        bounds: drawn,
                        laid: bounds,
                        looped: self.looping,
                        kept: self.kept,
                        colours: self.said.as_ref().map(|said| (said.background, said.color)),
                        moves: self.own,
                        styled: self.styled,
                        above: ABOVE.with(|stack| stack.borrow().last().copied()),
                        painted: false,
                        left: LEFT.take(),
                        opacity: 1.,
                        visible: false,
                        layer: LAYER.get().0,
                        carried: window.carrying(),
                    });
                    Some(Recorded::Part(frame.parts.len() - 1))
                }),
                (Some(id), Some(role), None) => {
                    let mut node = accesskit::Node::new(role);
                    self.inner.write_a11y_info(&mut node);
                    let path = id.to_vec();
                    FRAMES.with(|frames| {
                        let mut frames = frames.borrow_mut();
                        let frame = frames.entry(key(window)).or_default();
                        if let Some((by, behind)) = TRAVELS.take()
                            && let Some(name) = self.said.as_ref().and_then(|said| said.part)
                        {
                            let mut hasher = std::hash::DefaultHasher::new();
                            std::hash::Hash::hash(&("travels", node_id(id)), &mut hasher);
                            frame.parts.push(Part {
                                name,
                                place,
                                own: None,
                                bounds: drawn,
                                laid: bounds,
                                looped: None,
                                kept: Some(std::hash::Hasher::finish(&hasher)),
                                colours: self
                                    .said
                                    .as_ref()
                                    .map(|said| (said.background.or(behind), said.color)),
                                moves: Some(super::Moves {
                                    shift: [f32::from(by.x), f32::from(by.y), 0., 0.],
                                    ran: true,
                                    ..super::Moves::default()
                                }),
                                styled: true,
                                above: None,
                                painted: true,
                                left: false,
                                opacity: 1.,
                                visible: true,
                                layer: LAYER.get().0,
                                carried: window.carrying(),
                            });
                        }
                        frame.nodes.push(Node {
                            id: node_id(id),
                            path,
                            node,
                            bounds: drawn,
                            laid: bounds,
                            visible: false,
                            layer: LAYER.get().0,
                            clip: window.shown_mask().bounds,
                            lines: 0..0,
                            opacity: 1.,
                            painted: false,
                            said: self.said.clone(),
                            focused: self
                                .said
                                .as_ref()
                                .and_then(|said| said.focus.as_ref())
                                .is_some_and(|focus| focus.is_focused(window)),
                            above: ABOVE.with(|stack| stack.borrow().last().copied()),
                            carried: window.carrying(),
                        });
                        Some(Recorded::Node(frame.nodes.len() - 1))
                    })
                }
                _ => None,
            };
            // What it holds is drawn in it.
            let above = match index {
                Some(Recorded::Node(at)) => Some(Above::Node(at)),
                Some(Recorded::Part(at)) => Some(Above::Part(at)),
                _ => None,
            };
            if let Some(above) = above {
                ABOVE.with(|stack| stack.borrow_mut().push(above));
            }
            let prepainted = self
                .inner
                .prepaint(id, inspector, bounds, layout, window, cx);
            if above.is_some() {
                ABOVE.with(|stack| stack.borrow_mut().pop());
            }
            (prepainted, index)
        }

        fn paint(
            &mut self,
            id: Option<&GlobalElementId>,
            inspector: Option<&InspectorElementId>,
            bounds: Bounds<Pixels>,
            layout: &mut Self::RequestLayoutState,
            prepaint: &mut Self::PrepaintState,
            window: &mut Window,
            cx: &mut App,
        ) {
            let inner = &mut self.inner;
            if !RECORDS.get() {
                return inner.paint(id, inspector, bounds, layout, &mut prepaint.0, window, cx);
            }
            let visible = shows(bounds, window);
            let mut paint = |window: &mut Window| {
                window.painted_opacity(|window| {
                    inner.paint(id, inspector, bounds, layout, &mut prepaint.0, window, cx)
                })
            };
            match prepaint.1 {
                Some(Recorded::Node(index)) => {
                    // What was painted before it is around it; what is painted from now, inside it.
                    let start = take_lines(window);
                    update(window, index, |node| {
                        node.visible = visible;
                        node.lines = start..start;
                    });
                    let ((), opacity) = paint(window);
                    let end = take_lines(window);
                    update(window, index, |node| {
                        node.lines.end = end;
                        (node.opacity, node.painted) = (opacity, true);
                    });
                }
                Some(Recorded::Part(index)) => {
                    let ((), opacity) = paint(window);
                    FRAMES.with(|frames| {
                        if let Some(part) = frames
                            .borrow_mut()
                            .get_mut(&key(window))
                            .and_then(|frame| frame.parts.get_mut(index))
                        {
                            part.visible = visible;
                            part.opacity = opacity;
                            part.painted = true;
                        }
                    });
                }
                Some(Recorded::Dom(index)) => {
                    let start = take_lines(window);
                    // Its opacity is for what is recorded round it to read, where that is.
                    inner.paint(id, inspector, bounds, layout, &mut prepaint.0, window, cx);
                    let end = take_lines(window);
                    FRAMES.with(|frames| {
                        if let Some(dom) = frames
                            .borrow_mut()
                            .get_mut(&key(window))
                            .and_then(|frame| frame.dom.get_mut(index))
                        {
                            dom.visible = visible;
                            dom.lines = start..end;
                        }
                    });
                }
                // Nothing of its own: what it paints at is for what holds it to say.
                None => inner.paint(id, inspector, bounds, layout, &mut prepaint.0, window, cx),
            }
        }

        fn a11y_role(&self) -> Option<gpui_kit::Role> {
            self.inner.a11y_role()
        }

        fn write_a11y_info(&self, node: &mut accesskit::Node) {
            self.inner.write_a11y_info(node);
        }

        fn a11y_synthetic_children(
            &mut self,
            prepaint: &mut Self::PrepaintState,
            builder: &mut gpui_kit::A11ySubtreeBuilder,
        ) {
            self.inner.a11y_synthetic_children(&mut prepaint.0, builder);
        }
    }
}
