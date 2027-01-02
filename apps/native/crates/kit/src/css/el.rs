//! Elements styled by the kit's compiled CSS: what a component's `render` is made of. A component writes its tree
//! as its React counterpart renders it, each element with its tag and its module's classes, the attributes and
//! states its selectors read, and its children; the engine gives each its style ([`super::resolve`]) and makes
//! GPUI's elements of them.
//!
//! ```ignore
//! static STYLES: Module = Module::new("primitives/Notice/Notice.module.css");
//!
//! el(&STYLES, "notice")
//!     .id(self.id)
//!     .child(el(&STYLES, "mark").tag("span").element(Icon::new(icon)))
//!     .child(el(&STYLES, "words").child(el(&STYLES, "title").text(title)))
//! ```
//!
//! - **The tree.** [`El::child`] takes another [`El`], which selectors see (`.words > .title`, `:has()`,
//!   `:first-child`); [`El::text`] words; [`El::element`] anything else GPUI draws, which selectors see as an
//!   element they know nothing of. An `El` made inside such an element (a component a slot was given) is a tree of
//!   its own whose first element stands in that element's place ([`Tree::within`]): among its siblings, under the
//!   elements it is drawn in, whose classes, attributes, states and custom properties reach it. Each `El` drawn
//!   inside one foreign element stands there.
//! - **States.** A component that follows the pointer and the keyboard itself says so ([`El::pointer`],
//!   [`El::state`], [`El::disabled`]), forced states with them. A state a selector asks of an element that doesn't
//!   say it (`.row:hover .action`) is followed here, where the element has an id or is under one that has.
//! - **Behaviour.** What hears the pointer and the keyboard and carries the role is a GPUI element the component
//!   makes, and the `El` is drawn on ([`El::on`]).
//! - **Inline content.** A block's words, the inline elements among them (`<b>`, `<code>`: spans of the same
//!   lines) and its inline boxes are one run of the kit's inline formatting context ([`crate::text::inline`]), which
//!   breaks them as `text-wrap` asks and cuts them short as the block's `text-overflow: ellipsis` or
//!   `-webkit-line-clamp` asks. An inline element that carries a role (its own host, [`El::on`]) is a box in the run.
//! - **Pseudo-elements** with `content` are drawn as the element's first and last child; a list item's `::marker`
//!   outside it, on its first line ([`Marker`]).
//! - **Motion.** A `transition` eases a property that changes from where it was (colours, shadows, opacity,
//!   `transform`, a `width` or `height` from one length to another), and an `animation` plays its `@keyframes`, on the
//!   kit's clock ([`crate::motion::now`]); both need the element to have an id or be under one. With less motion
//!   base.css stills them, as on the web.
//! - **Containers.** A `container-type` element's content box is measured as it is drawn, and its queries hold by it
//!   in that frame, laid out again before it is shown. A padding of a share of its parent's width isn't taken off. A container needs an id, or to be
//!   under one, to keep its size from one frame to the next: one that has none is measured as the viewport, and says
//!   so in its [`Css::unread`].
//!
//! - **Moves.** `translate` and `transform: translate()` move by px, by shares of the element's own size and by
//!   `calc()` of both, and by fractions of a pixel, drawn there as Chromium draws a moved layer
//!   ([`crate::motion::Moved`]).
//!
//! - **Stacking.** `z-index` puts what is placed (`position`), or is an item, over and under the rest of the stacking
//!   context around it, for the eye and for the pointer; what is faded, moved, masked or `isolation: isolate` holds in
//!   what stacks inside it. What is placed with no `z-index` is drawn where it is in the tree, under what follows it.
//!
//! - **Titles.** An element's `title` shows by the pointer once it has rested on it ([`super::titled`]).
//!
//! What isn't drawn yet, or GPUI can't draw: a transition of a margin or of a size to or from `auto`,
//! `@starting-style`, a box turned by other than quarters (its icons and letters are; the box is drawn at the nearest
//! quarter), a `clip-path` other than a square `inset()`, a border
//! of more than one colour, and `calc()` of a percentage and px in a size, a margin or a padding, which isn't read, so
//! what was declared before it stands (an inset of what is placed absolutely takes it whole). A part that needs one is
//! written in Rust beside its `El`.
//! A known difference: under `zoom`, a length in `vw` or `vh` is zoomed with the rest, where Chromium keeps it a share
//! of the viewport as it is.
//! What the reader can't read at all is said in [`Css::unread`].

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    f32::consts::FRAC_PI_2,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AbsoluteLength, AnyElement, App, Bounds, BoxShadow, DefiniteLength, DispatchPhase, Div,
    Element, ElementId, Entity, FocusHandle, Global, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, InteractiveElement, IntoElement, LayoutId, Length, LoopMotion, LoopPose,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Radians,
    Refineable as _, RenderOnce, SharedString, Stateful, StatefulInteractiveElement,
    StyleRefinement, Styled, TextAlign, Window,
    base::{Interpolate, MotionStatus, Transition as Policy, transition_with_status},
    canvas_again, div, point, px,
};

use super::{
    Css, Display, Len, LineHeight, ListType, Paint,
    gradient::Layers,
    marker::Marker,
    resolve::{self, Media, Vars},
    select::State,
    sheet::Module,
    sticky::{Holder, Sticky},
    titled::{self, Titled},
    tree::{Node, Tree},
    turned::{Leaning, Rotated, Turned},
    value::{self, Animation, TextWrap, Transition, WhiteSpace, WordBreak},
};
use crate::{
    ActiveTheme,
    control::{Pointer, Premultiplied, outline, round_what_holds_it},
    dom::Unsaid,
    foundations::{
        ByScene, MovedByScene,
        loops::{seen, seen_over},
    },
    motion::{self, Moved},
    observe::Observe as _,
    text::{
        Case,
        inline::{Atom, Inline, Span},
        selection::{Pick, PickPiece, Stand},
    },
};

/// An element with the class (or classes, spaced) `class` of `module`: a `div` until [`El::tag`] says otherwise.
pub fn el(module: &'static Module, class: &'static str) -> El {
    El::new().class(module, class)
}

/// What an [`El`] is drawn on.
enum Host {
    /// A `div` of its own.
    Plain,
    Div(Div),
    Stateful(Stateful<Div>),
    /// A component that takes a style, as one given a `className` does.
    Styled(Box<dyn for<'a> FnOnce(Dress<'a>) -> AnyElement>),
}

enum Child {
    El(Box<El>),
    Text(SharedString),
    Any {
        element: AnyElement,
        inline: bool,
        /// What a selector knows it as ([`El::element_like`]).
        like: Option<Box<Node>>,
        /// Whether it stands beside none of the others ([`El::element_apart`]).
        apart: bool,
    },
}

/// An element styled by CSS. See the module's doc.
pub struct El {
    node: Node,
    host: Host,
    id: Option<ElementId>,
    /// The states the component says itself, which are never followed here.
    supplied: u16,
    /// [`El::holding`].
    holding: bool,
    observed: bool,
    finish: Option<Finish>,
    around: Option<Around>,
    sampled: Option<(&'static str, u64)>,
    scripted: bool,
    refine: Option<StyleRefinement>,
    children: Vec<Child>,
}

/// What a component makes of its host once it is dressed.
type Finish = Box<dyn FnOnce(Stateful<Div>) -> AnyElement>;

/// What a component draws an element in.
type Around = Box<dyn FnOnce(AnyElement) -> AnyElement>;

impl Default for El {
    fn default() -> El {
        El::new()
    }
}

impl El {
    /// A `div` with no class.
    pub fn new() -> El {
        El {
            node: Node::new("div"),
            host: Host::Plain,
            id: None,
            supplied: 0,
            holding: false,
            observed: false,
            finish: None,
            around: None,
            sampled: None,
            scripted: false,
            refine: None,
            children: Vec::new(),
        }
    }

    /// Its HTML tag as the web kit renders it (`button`, `span`, `li`), for the selectors that name one.
    pub fn tag(mut self, tag: &'static str) -> El {
        self.node.tag = tag.into();
        self
    }

    /// Adds the class (or classes, spaced) `class` of `module`, as `className={styles.name}` does: a class of the
    /// component's own module, or one a consumer passes it.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> El {
        let sheet = module.sheet();
        for name in class.split_ascii_whitespace() {
            debug_assert!(sheet.has_class(name), "no class .{name} in {}", sheet.path);
            #[cfg(feature = "test-support")]
            super::reached::drawn(sheet.path, name);
            self.node.class(sheet, name);
        }
        self
    }

    /// Adds a class whose rules, for what is in the parts drawn in it, say nothing that isn't drawn otherwise: the parts it
    /// changes have it in their key, and the others stay as it comes and goes.
    pub fn class_aside(mut self, module: &'static Module, class: &'static str) -> El {
        self = self.class(module, class);
        self.node.aside.push((module.sheet().id, class));
        self
    }

    /// `className={styles[name]}` where `name` is made of data, or is one the web names and no rule of the module does:
    /// what of `class` the module has, and no class where it has none, as the web's `styles.name` is `undefined` there.
    pub fn maybe_class(mut self, module: &'static Module, class: &'static str) -> El {
        let sheet = module.sheet();
        for name in class.split_ascii_whitespace() {
            if sheet.has_class(name) {
                #[cfg(feature = "test-support")]
                super::reached::drawn(sheet.path, name);
                self.node.class(sheet, name);
            }
        }
        self
    }

    /// Adds a class of the page's, which a module reads with `:global()`.
    pub fn global(mut self, class: &'static str) -> El {
        self.node.classes.push((super::tree::GLOBAL, class));
        self
    }

    /// Sets an attribute a selector may read: `data-tone`, `aria-pressed`.
    pub fn attr(mut self, name: &'static str, value: impl Into<SharedString>) -> El {
        self.node.attrs.push((name.into(), value.into()));
        self
    }

    /// Says that it is the `at`th, from 0, of `all` siblings, for one made on its own (a component that is one of a
    /// row's), whose tree has none of them: `:first-child`, `:last-child` and `:nth-child()` go by it. Said nothing, one
    /// on its own is an only child.
    pub fn among(mut self, at: usize, all: usize) -> El {
        self.node.unseen = (at as u16, all.saturating_sub(at + 1) as u16);
        self
    }

    /// Says whether it is in `state`; the engine then never follows that state itself.
    pub fn state(mut self, state: State, on: bool) -> El {
        self.node.states = self.node.states.with(state, on);
        self.supplied |= state as u16;
        self
    }

    /// `:hover`, `:active` and `:focus-visible`, as the component follows them ([`Pointer`]).
    pub fn pointer(self, pointer: Pointer) -> El {
        self.state(State::Hover, pointer.hovered)
            .state(State::Active, pointer.held)
            .state(State::FocusVisible, pointer.focus_visible)
            .state(State::Focus, pointer.focus_visible)
    }

    /// `:disabled`.
    pub fn disabled(self, disabled: bool) -> El {
        self.state(State::Disabled, disabled)
    }

    /// One declaration of its inline style, as `style={{ width }}` gives one: a custom property too
    /// (`--measure`).
    pub fn style(mut self, name: &'static str, value: impl Into<SharedString>) -> El {
        self.node.inline.push((name.into(), value.into()));
        self
    }

    /// Its identity across frames: what its transitions, its animations and the states followed here are kept
    /// by, for it and for the elements under it that have no id of their own.
    pub fn id(mut self, id: impl Into<ElementId>) -> El {
        self.id = Some(id.into());
        self
    }

    /// [`El::id`], where it has none of its own yet: for one of many of which only some are drawn, who else would be known
    /// by how many are drawn before it.
    pub fn known_by(mut self, id: impl Into<ElementId>) -> El {
        self.id = self.id.or_else(|| Some(id.into()));
        self
    }

    /// Draws it on `host`, an element the component made with its role, its focus and its handlers. The host's id
    /// is its own, as [`El::id`] says it, unless it is given another.
    pub fn on(mut self, host: Stateful<Div>) -> El {
        self.id = self.id.or_else(|| Element::id(&host));
        self.host = Host::Stateful(host);
        self
    }

    /// Draws it on `host`, a `div` the component made.
    pub fn on_div(mut self, host: Div) -> El {
        self.host = Host::Div(host);
        self
    }

    /// Draws it as `component`, which takes the style as a component given a `className` does
    /// (`<Icon className={s.mark} />`): its box, its place and its colour, over the component's own. It has no
    /// children here; what the component holds is its own.
    pub fn styling<E: Styled + IntoElement + 'static>(self, component: E) -> El {
        self.styling_told(|_| {}, component)
    }

    /// The component it is drawn as holds controls and is none itself (a change with its lines' comments, a card with its
    /// buttons): the focus is on one of them, which shows it, and never on this.
    pub fn holding(mut self) -> El {
        self.holding = true;
        self
    }

    /// [`El::styling`], `told` how opaque its rules have it, from where a transition starts to it: what the component
    /// moves with it goes at once, not a frame on, as the first of it shows.
    pub fn styling_told<E: Styled + IntoElement + 'static>(
        mut self,
        told: impl FnOnce(f32) + 'static,
        component: E,
    ) -> El {
        self.host = Host::Styled(Box::new(move |dress| {
            told(dress.css.opacity.unwrap_or(1.));
            // A `className` that says no `display` leaves the component its own: a grid stays a grid.
            let unsaid = dress.css.display.is_none();
            let mut component = dress.style(component).0;
            if unsaid {
                component.style().display = None;
            }
            component.into_any_element()
        }));
        self
    }

    /// Holds an icon as the web's holds its `<svg>`, so that what the module says of one (`.link > svg`) is said of it.
    pub fn glyph<E: Styled + IntoElement + 'static>(self, icon: E) -> El {
        self.child(El::new().tag("svg").styling(icon))
    }

    /// Marks it for the gallery and gpui-kit's tests as `.observe()` does: on a host with a role ([`El::on`]).
    pub fn observed(mut self) -> El {
        self.observed = true;
        self
    }

    /// What the component makes of its host ([`El::on`]) once it has its style and holds what the element holds:
    /// what wraps it, as `.aria(…).observe()` does.
    pub fn finish(mut self, finish: impl FnOnce(Stateful<Div>) -> AnyElement + 'static) -> El {
        self.finish = Some(Box::new(finish));
        self
    }

    /// `aria-live="polite"`: what changes in it is read out as it does. It stands from the start, whatever it holds, as
    /// what comes with its region is no change.
    pub fn live(self, id: impl Into<ElementId>) -> El {
        self.attr("aria-live", "polite")
            .on(gpui_kit::div().id(id))
            .finish(|region| {
                use crate::{aria::AriaExt as _, observe::Observe as _};
                let live = Some(gpui_kit::accesskit::Live::Polite);
                (region
                    .aria(crate::aria::Aria {
                        live,
                        ..Default::default()
                    })
                    .observe())
                .into_any_element()
            })
    }

    /// Draws it, dressed, in what `around` makes of it: what measures where it stands, or glides it there. It takes the
    /// element's place in its line or its grid, so it is laid out as the element is. For one that is a box, not words
    /// in a line.
    pub fn around(mut self, around: impl FnOnce(AnyElement) -> AnyElement + 'static) -> El {
        self.around = Some(Box::new(around));
        self
    }

    /// Ends the entrances of it and of what is under it, as the web's `finish()` on each does: what plays once, first
    /// drawn in a frame that says so, stands as it ends from then on; what loops goes on, and what comes in later
    /// plays its own.
    pub fn settled(mut self) -> El {
        self.node.settled = true;
        self
    }

    /// Names it for the motion capture, as the web names an element an animation of its own moves, where what holds it
    /// eases its colour for it: a word of code among a line's, which keeps nothing from one frame to the next. `kept`
    /// is which it is, among all of that name in what holds them.
    pub fn sampled(mut self, name: &'static str, kept: u64) -> El {
        self.sampled = Some((name, kept));
        self
    }

    /// [`El::sampled`], for what a component places and sizes by its style: the motion capture lists it wherever that puts it
    /// elsewhere in what holds it, as the web's lists what a script's style does (a graph fitted to its canvas). One with a
    /// role goes by that, not by `name`.
    pub fn scripted(mut self, name: &'static str, kept: u64) -> El {
        self.scripted = true;
        self.sampled(name, kept)
    }

    /// What a consumer sets on it through GPUI's `Styled`, over its CSS.
    pub fn refine(mut self, style: &StyleRefinement) -> El {
        self.refine.get_or_insert_default().refine(style);
        self
    }

    /// Adds an element of the tree.
    pub fn child(mut self, child: El) -> El {
        self.children.push(Child::El(Box::new(child)));
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = El>) -> El {
        self.children
            .extend(children.into_iter().map(|child| Child::El(Box::new(child))));
        self
    }

    /// Adds words.
    pub fn text(mut self, text: impl Into<SharedString>) -> El {
        self.node.has_text = true;
        self.children.push(Child::Text(text.into()));
        self
    }

    /// Adds something else GPUI draws, as a block: a component, a slot's element.
    pub fn element(mut self, element: impl IntoElement) -> El {
        self.children.push(Child::Any {
            element: element.into_any_element(),
            inline: false,
            like: None,
            apart: false,
        });
        self
    }

    /// [`El::element`], which a selector from around it knows as `like`, by its tag, classes and attributes: a component
    /// whose element is made inside it, out of this one's sight (a disclosure's button). So `.row:has(> button.toggle:hover)`
    /// lights the row, the engine following the pointer and the focus over it.
    pub fn element_like(mut self, like: El, element: impl IntoElement) -> El {
        self.children.push(Child::Any {
            element: element.into_any_element(),
            inline: false,
            like: Some(Box::new(like.node)),
            apart: false,
        });
        self
    }

    /// [`El::element`], a part with an id of its own ([`super::kept()`]) that no selector sees beside the others, nor them
    /// beside it: it is the only child of its parent that it sees. So one of many that come and go around it, as what
    /// scrolls has them, stays as it is drawn as they do.
    pub fn element_apart(mut self, element: impl IntoElement) -> El {
        self.children.push(Child::Any {
            element: element.into_any_element(),
            inline: false,
            like: None,
            apart: true,
        });
        self
    }

    /// [`El::element`], a part with an id of its own that draws by nothing of the states of what it stands in, nor by what stands
    /// beside that, or beside itself too where it is `apart` ([`El::element_apart`]): the words of a message, which are as they are
    /// whether the pointer is over their turn, and whatever comes after it. So it isn't drawn again for those. None of the kit's
    /// rules may reach into it by them.
    pub fn element_quiet(mut self, element: impl IntoElement, apart: bool) -> El {
        let mut like = Node::new("");
        like.quiet = true;
        self.children.push(Child::Any {
            element: element.into_any_element(),
            inline: false,
            like: Some(Box::new(like)),
            apart,
        });
        self
    }

    /// Adds something else GPUI draws that sits in a line of text, as an inline box does: an icon among words.
    pub fn inline(mut self, element: impl IntoElement) -> El {
        self.children.push(Child::Any {
            element: element.into_any_element(),
            inline: true,
            like: None,
            apart: false,
        });
        self
    }
}

impl IntoElement for El {
    type Element = gpui_kit::ViewElement<Drawn>;

    fn into_element(self) -> Self::Element {
        gpui_kit::ViewElement::new(Drawn(self))
    }
}

/// An [`El`] made as it is laid out, inside what it is drawn in.
pub struct Drawn(El);

impl RenderOnce for Drawn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        Build::draw(self.0, window, cx)
    }
}

/// What the window is to `@media`, where it isn't a desktop's own: the gallery's `nohover` variant, a story's frame
/// in place of the window.
#[derive(Clone, Copy, Debug)]
pub struct Environment {
    /// The viewport queries measure, in place of the window's.
    pub viewport: Option<(f32, f32)>,
    pub hover: bool,
    pub fine_pointer: bool,
}

impl Global for Environment {}

/// What `@media` asks of `window`.
pub fn media(window: &Window, cx: &App) -> Media {
    // Not asked for here: what a style goes by it says ([`Build::draw`]).
    let size = window.viewport_size_unasked();
    let environment = cx.try_global::<Environment>();
    Media {
        theme: cx.theme().tokens,
        dark: cx.theme().appearance == crate::theme::Appearance::Dark,
        viewport: environment
            .and_then(|environment| environment.viewport)
            .unwrap_or((f32::from(size.width), f32::from(size.height))),
        reduced_motion: motion::reduced_motion(cx),
        hover: environment.is_none_or(|environment| environment.hover),
        fine_pointer: environment.is_none_or(|environment| environment.fine_pointer),
    }
}

// What an `El` is drawn in: the elements above it, as far as selectors and custom properties read them.

/// Where a foreign element is drawn: the tree of the part it is in, and its place there, which the first element of
/// any `El` made inside it stands in, among the part's own and under the elements above it.
struct Above {
    tree: Rc<Tree>,
    slot: u32,
    /// Whether the `El`s made inside are under the element rather than in its place: inside a component that
    /// stands for the element itself (`El::styling`), whose own tree the element's rules then reach
    /// (`.track i`, of the module that styles a StepTrack).
    under: bool,
    /// What the text there inherits, which goes on into what is drawn inside as it does into any element.
    inherited: Type,
    /// What the first element of an `El` made inside is found by from one frame to the next, where it is given no
    /// id: this, and which it is of those made here so far, as this is made again each frame.
    named: Option<(ElementId, u64)>,
    made: Cell<usize>,
}

impl Above {
    /// The identity of the next `El` made here.
    fn name(&self) -> Option<(ElementId, u64)> {
        let (id, path) = self.named.as_ref()?;
        Some((
            id.clone(),
            beneath(*path, "made", self.made.replace(self.made.get() + 1)),
        ))
    }
}

/// The path of what is `index`th of its kind under `path`.
fn beneath(path: u64, kind: &str, index: usize) -> u64 {
    let mut hasher = DefaultHasher::new();
    (path, kind, index).hash(&mut hasher);
    hasher.finish()
}

/// What is forced on the button a component is drawn as ([`El::styling`] of a `button`): a story's selector picks the
/// element, whose look its rules give, and the component draws what it does then itself, its ring among it.
pub(crate) fn forced_on_drawn_as() -> crate::forced::Forced {
    if !crate::forced::any() {
        return crate::forced::Forced::NONE;
    }
    ABOVE.with_borrow(|above| {
        let Some(above) = above.last().filter(|above| above.under) else {
            return crate::forced::Forced::NONE;
        };
        let node = above.tree.node(above.slot);
        if &*node.tag != "button" {
            return crate::forced::Forced::NONE;
        }
        crate::forced::Forced {
            hover: node.states.has(State::Hover),
            focus: node.states.has(State::Focus),
            focus_visible: node.states.has(State::FocusVisible),
            focus_within: node.states.has(State::FocusWithin),
            pressed: node.states.has(State::Active),
        }
    })
}

thread_local! {
    static ABOVE: RefCell<Vec<Rc<Above>>> = const { RefCell::new(Vec::new()) };
    /// What the first element of an `El` made at the page's root is found by, where it opened from inside another
    /// ([`at_the_root`]), and how many were made there so far.
    static ROOT: RefCell<Option<((ElementId, u64), usize)>> = const { RefCell::new(None) };
}

/// The identity of the next `El` made at the page's root.
fn name_at_the_root() -> Option<(ElementId, u64)> {
    ROOT.with_borrow_mut(|root| {
        let ((id, path), made) = root.as_mut()?;
        *made += 1;
        Some((id.clone(), beneath(*path, "made", *made)))
    })
}

/// Makes what `make` makes at the page's root, as a portal's content stands there on the web: under no element, so
/// no rule reaches it and it inherits nothing. It is still found from one frame to the next by where it opened, which its
/// hover, its focus and what it eases are kept by.
pub(crate) fn at_the_root<R>(make: impl FnOnce() -> R) -> R {
    /// Puts what was above back however `make` ends.
    struct Back(Vec<Rc<Above>>, Option<((ElementId, u64), usize)>);
    impl Drop for Back {
        fn drop(&mut self) {
            let above = std::mem::take(&mut self.0);
            ABOVE.with(|kept| *kept.borrow_mut() = above);
            ROOT.set(self.1.take());
        }
    }
    let named = ABOVE.with_borrow(|above| above.last().map(|above| above.name()));
    let named = named.unwrap_or_else(name_at_the_root);
    let _back = Back(
        ABOVE.with(|above| std::mem::take(&mut *above.borrow_mut())),
        ROOT.replace(named.map(|named| (named, 0))),
    );
    make()
}

/// Where what is being drawn stands. Two are the same as far as what is drawn there can tell: what its selectors can read of
/// the elements above it and beside them, and what its text inherits.
#[derive(Clone)]
pub(crate) struct Seat {
    /// The element it stands in, naming what is made in it apart from what is made beside it.
    above: Option<Rc<Above>>,
    told: Option<(u64, Type, bool)>,
}

impl PartialEq for Seat {
    fn eq(&self, other: &Seat) -> bool {
        self.told == other.told
    }
}

impl Seat {
    /// Where what is being drawn stands now, asked as a part is drawn. What is made in the part is told apart by the part's
    /// own id, and not by how many were made before it: a list's rows stay who they are as the ones over them go.
    pub(crate) fn now() -> Seat {
        let above = ABOVE
            .with_borrow(|above| above.last().cloned())
            .map(|above| {
                Rc::new(Above {
                    tree: above.tree.clone(),
                    slot: above.slot,
                    under: above.under,
                    inherited: above.inherited,
                    named: (above.named.as_ref())
                        .map(|(id, path)| (id.clone(), beneath(*path, "kept", 0))),
                    made: Cell::new(0),
                })
            });
        let told = above.as_ref().map(|above| {
            let mut hasher = DefaultHasher::new();
            above.named.hash(&mut hasher);
            above.tree.stands(above.slot, &mut hasher);
            (hasher.finish(), above.inherited, above.under)
        });
        Seat { above, told }
    }

    /// What was drawn there last is put back as it `was`: what is beside it reads what it is all the same.
    pub(crate) fn wears(&self, was: &Seat) {
        if let (Some(now), Some(was)) = (&self.above, &was.above)
            && let Some(worn) = was.tree.node(was.slot).worn.get()
        {
            (now.tree.node(now.slot).worn).get_or_init(|| worn.clone());
        }
    }

    /// Runs `draw` there, whatever is above it now.
    pub(crate) fn within<R>(&self, draw: impl FnOnce() -> R) -> R {
        if let Some(above) = &self.above {
            // Made again, it is named as it was.
            above.made.set(0);
        }
        let around = ABOVE.replace(self.above.iter().cloned().collect());
        let drawn = draw();
        ABOVE.set(around);
        drawn
    }
}

/// Whether what is being drawn stands where an [`El`] lays its children out as its items (`display: flex`, `grid`):
/// something inline-level drawn there is an item, in no line.
pub fn is_item() -> bool {
    ABOVE.with_borrow(|above| {
        above.last().is_some_and(|above| {
            !above.under
                && (above.tree.node(above.slot).parent)
                    .is_some_and(|parent| above.tree.node(parent).items)
        })
    })
}

/// The colour the custom property `name` (`--signal`) has where a component is drawn: an element's above it that sets
/// one of its own (`--signal: var(--signal-on-ink)`), or `plain`, the theme's.
pub fn colour_here(name: &str, plain: Hsla, window: &Window, cx: &App) -> Hsla {
    let set = ABOVE.with_borrow(|above| {
        let above = above.last()?;
        let node = above.tree.node(above.slot);
        let around = node.parent.map(|parent| above.tree.node(parent));
        (node.vars.get(name)).or_else(|| around.and_then(|around| around.vars.get(name)))
    });
    set.and_then(|value| value::colour_in(&value, media(window, cx).theme))
        .map_or(plain, crate::theme::colour)
}

/// An element drawn as it is, with what the engine keeps around it: a foreign element with the elements above it
/// (`above`) in reach of any `El` made inside it; and an element whose focus the engine follows, with the handle
/// (`focus`) that says whether the focus is in it.
///
/// GPUI knows where the focus is by the handles its elements set as they are drawn, each under the ones around
/// it. The engine's handle, set here around the element, is never focused itself: asked whether it contains the
/// focus, it says whether anything drawn in the element has it, a component the engine didn't make too
/// ([`Build::follow`]).
struct Scoped {
    above: Option<Rc<Above>>,
    focus: Option<FocusHandle>,
    /// Told whether the pointer is over it and holds it down, where a selector asks ([`Build::follow`]).
    pointer: Option<Entity<Followed>>,
    /// `pointer-events` of a component drawn as an element of the tree, which takes no more of its style than a look.
    hears: Option<bool>,
    child: AnyElement,
}

impl Scoped {
    fn within<R>(&mut self, draw: impl FnOnce(&mut AnyElement) -> R) -> R {
        let Some(scope) = &self.above else {
            return draw(&mut self.child);
        };
        ABOVE.with_borrow_mut(|above| above.push(scope.clone()));
        let drawn = draw(&mut self.child);
        ABOVE.with_borrow_mut(|above| above.pop());
        drawn
    }
}

impl Element for Scoped {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.within(|child| child.request_layout(window, cx)), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Hitbox> {
        if let Some(focus) = &self.focus {
            window.set_focus_handle(focus, cx);
        }
        let hears = self.hears;
        // Under what it holds, so that it is pointed at with it.
        let hitbox =
            (self.pointer.is_some()).then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal));
        self.within(|child| {
            window.within_hitbox(hitbox.as_ref(), |window| {
                window.with_pointer_events(hears, |window| child.prepaint(window, cx))
            })
        });
        hitbox
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        hitbox: &mut Option<Hitbox>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some((followed, hitbox)) = self.pointer.as_ref().zip(hitbox.as_ref()) {
            follow_over(hitbox, followed, window, cx);
        }
        let slot = (self.above.as_ref()).map(|above| place_of(&above.tree, above.slot));
        self.within(|child| match slot {
            Some(slot) => crate::observe::in_slot(slot, window, |window| child.paint(window, cx)),
            None => child.paint(window, cx),
        });
    }
}

// Inline content.

/// One piece of a block's run of inline content.
pub enum Piece {
    Text(SharedString),
    /// An inline element whose words are set in the run's own lines: until its [`Piece::Close`], in its style.
    Open(Box<Span>),
    Close,
    /// An inline box: an element of its own size, set in the line.
    Atom(Atom),
    /// A `<br>`: the line ends, whatever its white space.
    Break,
}

/// What a run inherits from its block, and what of the block's own cuts its lines.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Run {
    pub align: Option<TextAlign>,
    /// `text-align: left`, said of what reads from the right too.
    pub left: bool,
    /// The block's own `unicode-bidi: plaintext`.
    pub plaintext: bool,
    /// Whether it is in what has `dir="auto"`, whose direction what is inside inherits.
    pub auto: bool,
    pub indent: f32,
    pub white_space: Option<WhiteSpace>,
    pub word_break: Option<WordBreak>,
    /// `text-wrap-style`, which inherits.
    pub wrap: Option<TextWrap>,
    /// The block's own `text-overflow: ellipsis`, where it clips.
    pub ellipsis: bool,
    /// The block's own `-webkit-line-clamp`, where it is a `-webkit-box`.
    pub clamp: Option<usize>,
    /// `user-select`, which what is inside takes too.
    pub selects: Option<bool>,
}

impl Run {
    /// What a block inside inherits of it: all but what cuts this one's own lines.
    fn inherited(self) -> Run {
        Run {
            ellipsis: false,
            clamp: None,
            plaintext: false,
            ..self
        }
    }
}

/// A block's run of inline content, laid out in lines by the kit's inline formatting context
/// ([`crate::text::inline`]): its words, the spans among them and its inline boxes.
fn inline_run(pieces: Vec<Piece>, run: Run, place: Option<(ElementId, Stand)>) -> AnyElement {
    // Words alone are GPUI's own text, which wraps in its block: nothing for a formatting context to place.
    if let [Piece::Text(text)] = pieces.as_slice()
        && run.wrap.is_none_or(|wrap| wrap == TextWrap::Auto)
        // GPUI sets a centred line by its width with the space it wraps at, which hangs past it in a browser.
        && matches!(run.align, None | Some(gpui_kit::TextAlign::Left))
        && run.indent == 0.
        && run.white_space.is_none_or(|white_space| {
            matches!(white_space, WhiteSpace::Normal | WhiteSpace::Nowrap)
        })
        && run.word_break.is_none()
        && !run.ellipsis
        && run.clamp.is_none()
        && !crate::text::clamp::counts()
        // Which side words that read from the right start at, a formatting context knows.
        && !gpui_kit::has_right_to_left(text)
        && place.is_none()
    {
        return collapsed(text).into_any_element();
    }
    let mut inline = Inline::new();
    if let Some(align) = run.align {
        inline = inline.text_align(align).at_left(run.left);
    }
    if run.indent != 0. {
        inline = inline.text_indent(px(run.indent));
    }
    if let Some(white_space) = run.white_space {
        inline = inline.white_space(white_space);
    }
    if let Some(word_break) = run.word_break {
        inline = inline.word_break(word_break);
    }
    if let Some(wrap) = run.wrap {
        inline = inline.text_wrap(wrap);
    }
    inline = inline.ellipsis(run.ellipsis).plaintext(run.plaintext);
    if let Some(lines) = run.clamp {
        inline = inline.line_clamp(lines);
    }
    if let Some((key, of)) = place {
        let mut asides = 0;
        let pieces = (pieces.iter())
            .map(|piece| match piece {
                // What a pseudo-element says isn't in the document.
                Piece::Text(_) | Piece::Break if asides > 0 => PickPiece::Aside,
                // A line break is a line's end among the words.
                Piece::Text(_) | Piece::Break => PickPiece::Words,
                Piece::Open(span) if asides == 0 && span.standing.is_some() => {
                    (span.standing.clone()).map_or(PickPiece::Aside, PickPiece::Open)
                }
                Piece::Open(_) => {
                    asides += 1;
                    PickPiece::Aside
                }
                Piece::Close if asides > 0 => {
                    asides -= 1;
                    PickPiece::Aside
                }
                Piece::Close => PickPiece::Close,
                Piece::Atom(atom) => match &atom.standing {
                    Some(standing) if asides == 0 => PickPiece::Box(standing.clone()),
                    _ => PickPiece::Aside,
                },
            })
            .collect();
        inline = inline.picked(Pick { key, of, pieces });
    }
    for piece in pieces {
        inline = match piece {
            Piece::Text(text) => inline.text(text),
            Piece::Open(span) => inline.open(*span),
            Piece::Close => inline.close(),
            Piece::Atom(atom) => inline.atom_with(atom),
            Piece::Break => inline.line_break(),
        };
    }
    inline.into_any_element()
}

/// The place of an element of the engine's that what is being laid out is drawn in, for what records itself without it.
pub(crate) fn within() -> Option<crate::observe::Place> {
    ABOVE.with_borrow(|above| (above.last()).map(|above| place_of(&above.tree, above.slot)))
}

/// A place in a tree, as what is recorded of a frame names it.
fn place_of(tree: &Rc<Tree>, node: u32) -> crate::observe::Place {
    (tree.id.0, node)
}

/// A part's own words: its text children, joined, as Testing Library's `getNodeText` reads an element's.
fn own_text(kids: &[Kid]) -> SharedString {
    let mut text = String::new();
    for kid in kids {
        if let Kid::Text(words) = kid {
            text.push_str(words);
        }
    }
    text.into()
}

/// What a pseudo-element says where it is words in a line of text, with nothing of its own that moves: set in the
/// line, as a span is, not as a box of its own (`.from > * + *::before { content: '·' }`).
fn words_of(css: &Css) -> Option<&SharedString> {
    let still = css.extra.transitions.as_ref().is_none_or(Vec::is_empty)
        && css.extra.animations.as_ref().is_none_or(Vec::is_empty);
    let inline = css.display.is_none_or(|display| display == Display::Inline)
        && css.position != Some(gpui_kit::Position::Absolute);
    let words = css.extra.content.as_ref()?.as_ref()?;
    (still && inline && !words.is_empty()).then_some(words)
}

/// A pseudo-element that is words ([`words_of`]), as pieces of the line of the element it is in.
fn pseudo_span(css: &Css, own: Type, pieces: &mut Vec<Piece>) {
    let Some(content) = words_of(css) else {
        return;
    };
    let under = own.under(css);
    let mut span = css.apply_text(css.apply_box(Span::new(), under.font), under.font);
    span.drawn_alone = true;
    if let Some(align) = css.vertical_align {
        span = span.vertical_align(align.of(under.font, under.line.px(under.font)));
    }
    if let Some(white_space) = css.white_space {
        span = span.white_space(white_space);
    }
    pieces.push(Piece::Open(Box::new(span)));
    pieces.push(Piece::Text(under.words(content)));
    pieces.push(Piece::Close);
}

/// Words alone in a block as `white-space: normal` or `nowrap` sets them: each run of white space one space, and none
/// at either end.
pub(crate) fn collapsed(text: &SharedString) -> SharedString {
    let words: Vec<&str> = text
        .split([' ', '\t', '\n', '\r', '\u{c}'])
        .filter(|word| !word.is_empty())
        .collect();
    let out = words.join(" ");
    match out == text.as_ref() {
        true => text.clone(),
        false => out.into(),
    }
}

// Motion: what a transition or an animation eases.

/// `box-shadow`, interpolated as CSS interpolates two lists: shadow by shadow, the shorter list made up with
/// shadows of nothing, and at once where one is inset and the other not.
#[derive(Clone, PartialEq)]
struct Shadows(Vec<BoxShadow>);

/// Between two colours. Its ends are the colours themselves, to the last bit: a transition sent back to where it started is
/// told by that, and shortened.
fn mix_colour(from: Hsla, to: Hsla, progress: f32) -> Hsla {
    if from == to || progress == 1. {
        return to;
    }
    if progress == 0. {
        return from;
    }
    Premultiplied::from(from)
        .interpolate(&Premultiplied::from(to), progress)
        .into()
}

impl Interpolate for Shadows {
    fn interpolate(&self, target: &Shadows, progress: f32) -> Shadows {
        // Where it starts and where it goes as they are, not through the mix's rounding: one sent back before it had gone
        // anywhere is where it was.
        if progress == 0. || progress == 1. {
            return if progress == 0. { self } else { target }.clone();
        }
        let nothing = |like: &BoxShadow| BoxShadow {
            color: gpui_kit::transparent_black(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: like.inset,
        };
        let count = self.0.len().max(target.0.len());
        let mut mixed = Vec::with_capacity(count);
        for at in 0..count {
            let (from, to) = match (self.0.get(at), target.0.get(at)) {
                (Some(from), Some(to)) => (from.clone(), to.clone()),
                (Some(from), None) => (from.clone(), nothing(from)),
                (None, Some(to)) => (nothing(to), to.clone()),
                (None, None) => break,
            };
            if from.inset != to.inset {
                return target.clone();
            }
            let number = |from: Pixels, to: Pixels| {
                px(motion::mix(f32::from(from), f32::from(to), progress))
            };
            mixed.push(BoxShadow {
                color: mix_colour(from.color, to.color, progress),
                offset: point(
                    number(from.offset.x, to.offset.x),
                    number(from.offset.y, to.offset.y),
                ),
                blur_radius: number(from.blur_radius, to.blur_radius),
                spread_radius: number(from.spread_radius, to.spread_radius),
                inset: to.inset,
            });
        }
        Shadows(mixed)
    }
}

/// A colour that may be absent: no background is a transparent one to a transition. With it, whether it is one
/// `color-mix()` made ([`Css::background_mixed`]): a change with such a colour at either end is drawn in Oklab, as
/// Chromium draws it (CSS Color 4), and one between two legacy colours in sRGB. Only a background says so yet:
/// `color`, a border's and a shadow's are eased in sRGB whatever made them.
#[derive(Clone, Copy)]
struct Colour(Option<Hsla>, bool, Current);

/// A background and `currentColor`: how much of it it is, where it is that thinned ([`Css::background_current`]), and
/// what it is to the element now. Chromium keeps `currentColor` as itself through a change, so one that starts from it
/// is drawn from the colour the element has by then, not the one it had.
#[derive(Clone, Copy, Default, PartialEq)]
struct Current {
    share: Option<f32>,
    colour: Option<Hsla>,
}

impl Colour {
    /// One of CSS's legacy colours, or none.
    fn legacy(colour: Option<Hsla>) -> Colour {
        Colour(colour, false, Current::default())
    }
}

/// The same where they paint the same: a colour written another way starts no transition, nor does none where a
/// transparent one is written.
impl PartialEq for Colour {
    fn eq(&self, other: &Colour) -> bool {
        let painted = |colour: Option<Hsla>| colour.filter(|colour| colour.a > 0.);
        painted(self.0) == painted(other.0)
    }
}

impl Interpolate for Colour {
    fn interpolate(&self, target: &Colour, progress: f32) -> Colour {
        let mixed = self.1 || target.1;
        match (self.0, target.0) {
            (None, None) => Colour(None, mixed, target.2),
            (from, to) => {
                let from = match (self.2.share, target.2.colour) {
                    (Some(share), Some(now)) => Some(now.opacity(share)),
                    _ => from,
                };
                let from = from.unwrap_or_else(gpui_kit::transparent_black);
                let to = to.unwrap_or_else(gpui_kit::transparent_black);
                let colour = match mixed {
                    true => mix_in_oklab(from, to, progress),
                    false => mix_colour(from, to, progress),
                };
                // There, it is `currentColor` where what it went to is.
                let share = target.2.share.filter(|_| progress >= 1.);
                Colour(Some(colour), mixed, Current { share, ..target.2 })
            }
        }
    }
}

/// Between two colours of which one isn't a legacy colour: in Oklab, premultiplied, as the tokens' own mix.
fn mix_in_oklab(from: Hsla, to: Hsla, progress: f32) -> Hsla {
    if from == to || progress == 1. {
        return to;
    }
    if progress == 0. {
        return from;
    }
    let mixed = |colour: Hsla| {
        let gpui_kit::Rgba { r, g, b, a } = colour.into();
        althar_tokens::Rgba::mixed(r, g, b, a)
    };
    let althar_tokens::Rgba { r, g, b, a, .. } = mixed(from).interpolate(mixed(to), progress);
    gpui_kit::Rgba { r, g, b, a }.into()
}

/// How far an element is drawn from where it is laid out.
#[derive(Clone, Copy, PartialEq)]
struct Offset(f32, f32);

impl Interpolate for Offset {
    fn interpolate(&self, target: &Offset, progress: f32) -> Offset {
        Offset(
            motion::mix(self.0, target.0, progress),
            motion::mix(self.1, target.1, progress),
        )
    }
}

/// `to`, eased from where it was by `policy`; `ran` where that is running, or has ended.
fn ease<T: Interpolate + Clone + PartialEq + 'static>(
    ran: &mut bool,
    id: ElementId,
    to: T,
    policy: Policy,
    window: &mut Window,
    cx: &mut App,
) -> T {
    let eased = transition_with_status(id, to.clone(), policy, window, cx);
    // One sent back before it had gone anywhere never ran, as a browser that styles once between frames starts none.
    *ran |= seen()
        && match eased.status {
            MotionStatus::Running => eased.value != to,
            MotionStatus::Finished => true,
            _ => false,
        };
    eased.value
}

/// A length a transition eases: so many px, and a share of what holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Reach {
    px: f32,
    share: f32,
}

impl Reach {
    /// `len`, where one length runs to another by the px and the share of each: `auto` and what is worked out as it is
    /// laid out (`min()`, `max-content`) don't, as CSS has it of `auto`.
    fn of(len: Option<Len>, em: f32) -> Option<Reach> {
        match len? {
            Len::Percent(share) => Some(Reach { px: 0., share }),
            Len::Calc { px, share } => Some(Reach { px, share }),
            len => len.px(em).map(|px| Reach { px, share: 0. }),
        }
    }

    fn length(self) -> Length {
        match (self.px, self.share) {
            (0., share) if share != 0. => gpui_kit::relative(share).into(),
            (px, 0.) => gpui_kit::px(px).into(),
            (px, share) => Length::Calc(gpui_kit::px(px), share),
        }
    }

    /// As a padding, which is px or a share: of both, what the greater part of a move to one of them is.
    fn definite(self) -> DefiniteLength {
        match self.share {
            0. => gpui_kit::px(self.px).into(),
            share => gpui_kit::relative(share),
        }
    }
}

impl Interpolate for Reach {
    fn interpolate(&self, to: &Self, progress: f32) -> Self {
        Reach {
            px: motion::mix(self.px, to.px, progress),
            share: motion::mix(self.share, to.share, progress),
        }
    }
}

/// Four sides' lengths, eased together.
#[derive(Clone, Debug, PartialEq)]
struct Sides([Reach; 4]);

impl Interpolate for Sides {
    fn interpolate(&self, to: &Self, progress: f32) -> Self {
        Sides(std::array::from_fn(|side| {
            self.0[side].interpolate(&to.0[side], progress)
        }))
    }
}

/// The lengths of an element's box its transitions ease, each with its channel's name and the properties that name it.
const SPANS: [(&str, &[&str]); 18] = [
    ("css-width", &["width"]),
    ("css-height", &["height"]),
    ("css-top", &["top", "inset"]),
    ("css-right", &["right", "inset"]),
    ("css-bottom", &["bottom", "inset"]),
    ("css-left", &["left", "inset"]),
    ("css-margin-top", &["margin-top", "margin"]),
    ("css-margin-right", &["margin-right", "margin"]),
    ("css-margin-bottom", &["margin-bottom", "margin"]),
    ("css-margin-left", &["margin-left", "margin"]),
    ("css-padding-top", &["padding-top", "padding"]),
    ("css-padding-right", &["padding-right", "padding"]),
    ("css-padding-bottom", &["padding-bottom", "padding"]),
    ("css-padding-left", &["padding-left", "padding"]),
    ("css-radius-top-left", &["border-radius"]),
    ("css-radius-top-right", &["border-radius"]),
    ("css-radius-bottom-right", &["border-radius"]),
    ("css-radius-bottom-left", &["border-radius"]),
];

type Spans = [Option<Reach>; SPANS.len()];

/// Where `left` is among [`SPANS`].
const LEFT: usize = 5;

/// [`SPANS`] as an element's style has them: a margin or a padding it doesn't set is none, and a share of its box as a
/// corner stays one.
fn spans(css: &Css, em: f32) -> Spans {
    let none = Some(Reach::default());
    let corner = |at: usize| match css.radius[at] {
        Some(Len::Percent(_)) => None,
        radius => Reach::of(radius, em).or(none.filter(|_| radius.is_none())),
    };
    let around = |len: Option<Len>| match len {
        None => none,
        len => Reach::of(len, em),
    };
    std::array::from_fn(|at| match at {
        0 => Reach::of(css.width, em),
        1 => Reach::of(css.height, em),
        2..6 => Reach::of(css.inset[at - 2], em),
        6..10 => around(css.margin[at - 6]),
        10..14 => around(css.padding[at - 10]),
        _ => corner(at - 14),
    })
}

/// What of an element's look is eased: each as its CSS has it, until a transition or an animation says otherwise.
#[derive(Clone, PartialEq)]
struct Look {
    background: Option<Hsla>,
    /// Whether its background is a colour `color-mix()` made ([`Css::background_mixed`]).
    background_mixed: bool,
    /// What of it is `currentColor`.
    background_current: Current,
    colour: Option<Hsla>,
    /// Its underline's colour, where it says one (`text-decoration-color`).
    decoration: Option<Hsla>,
    border: Option<Hsla>,
    shadows: Option<Shadows>,
    opacity: f32,
    /// How much of black is washed over it, for a `brightness()` that darkens it.
    dim: f32,
    /// How much of its colour is left, for a `saturate()` or a `grayscale()`.
    saturation: f32,
    scale: f32,
    /// `scaleX()`: the share of its width it is drawn at.
    across: f32,
    dx: f32,
    dy: f32,
    /// A further move by shares of its own width and height: `translate: -50%`.
    sx: f32,
    sy: f32,
    /// `rotate` and `transform: rotate()` together, in quarter turns clockwise.
    turns: f32,
    /// Whether what is snapped to a pixel in it is snapped from the whole pixel it stands nearest, at rest too, as what
    /// a transform draws is: Chromium lets go of the fraction of a pixel its box stands at under `will-change:
    /// transform`, and where an animation that holds its last frame scales it.
    whole: bool,
    /// The lengths of its box a transition moves now ([`SPANS`]), `None` where they are as its style has them.
    spans: Option<Box<Spans>>,
    /// `clip-path: inset()`, where it says one.
    clip: Option<[Reach; 4]>,
    /// Where the round of an animation that moves it for ever starts, in shares of its own size: where the web has it
    /// settle.
    round: Option<(f32, f32)>,
    /// Where its background's layers are, where it says (`background-position`).
    slide: Option<[value::Place; 2]>,
    /// Whether an animation or a transition of its own runs, or has just ended.
    ran: bool,
    /// Whether one that ran eased its background or its colour.
    inks: bool,
    /// What the scene moves it by, for ever or once, on top of the rest.
    moved: Option<(LoopMotion, ByScene)>,
}

impl Look {
    fn of(css: &Css, em: f32) -> Look {
        let transform = css.extra.transform;
        let moved = |own: Option<Len>, alone: Option<Len>| {
            [own, alone]
                .into_iter()
                .map(|len| match len {
                    Some(Len::Calc { px, .. }) => px,
                    len => len.and_then(|len| len.px(em)).unwrap_or(0.),
                })
                .sum::<f32>()
        };
        // A percentage moves by a share of the element's own size.
        let share = |own: Option<Len>, alone: Option<Len>| {
            [own, alone]
                .into_iter()
                .map(|len| match len {
                    Some(Len::Percent(share) | Len::Calc { share, .. }) => share,
                    _ => 0.,
                })
                .sum::<f32>()
        };
        let alone = css.extra.translate;
        Look {
            background: match css.background {
                Some(Paint::Colour(colour)) => Some(colour),
                _ => None,
            },
            background_mixed: css.background_mixed,
            background_current: Current {
                share: css.background_current,
                colour: css.current,
            },
            // Words filled by their background are drawn opaque for it to colour, whatever hides them of their own.
            colour: match css.extra.filled && css.extra.layers.is_some() {
                true => Some(gpui_kit::black()),
                false => css.colour,
            },
            decoration: css.decoration_colour.flatten(),
            border: css.border_colour,
            shadows: css.shadows.clone().map(Shadows),
            opacity: css.opacity.unwrap_or(1.),
            dim: 1. - css.extra.brightness.unwrap_or(1.),
            saturation: css.extra.saturation.unwrap_or(1.),
            scale: transform.map_or(1., |transform| transform.scale) * css.scale.unwrap_or(1.),
            across: transform.map_or(1., |transform| transform.across),
            dx: moved(
                transform.map(|transform| transform.x),
                alone.map(|(x, _)| x),
            ),
            dy: moved(
                transform.map(|transform| transform.y),
                alone.map(|(_, y)| y),
            ),
            sx: share(
                transform.map(|transform| transform.x),
                alone.map(|(x, _)| x),
            ),
            sy: share(
                transform.map(|transform| transform.y),
                alone.map(|(_, y)| y),
            ),
            turns: transform.map_or(0., |transform| transform.turns)
                + css.extra.rotate.unwrap_or(0.),
            whole: css.extra.whole,
            spans: None,
            clip: css.extra.clip.flatten().and_then(|inset| {
                let [top, right, bottom, left] = inset.map(|len| Reach::of(Some(len), em));
                Some([top?, right?, bottom?, left?])
            }),
            round: None,
            slide: css.extra.layers_at,
            ran: false,
            inks: false,
            moved: None,
        }
    }

    /// What of it the web's motion capture reads a move by.
    fn moves(&self) -> crate::observe::Moves {
        crate::observe::Moves {
            opacity: self.opacity,
            scale: self.scale,
            shift: [self.dx, self.dy, self.sx, self.sy],
            turns: self.turns,
            left: (self.spans.as_deref())
                .and_then(|spans| spans[LEFT])
                .map_or(0., |left| left.px + left.share),
            ran: self.ran,
            inks: self.inks,
            sized: false,
            plays: false,
            slides: false,
            scripted: false,
        }
    }

    /// What the web's motion capture reads of an animation that `loops` for ever: how far through its round it moved.
    fn looped(&self, loops: bool) -> Option<crate::observe::Looped> {
        loops.then(|| crate::observe::Looped {
            shift: self.round.map(|(x, y)| (self.sx - x, self.sy - y)),
            ..Default::default()
        })
    }

    /// Whether it is drawn elsewhere than where it is laid out, or faded.
    fn drawn_apart(&self) -> bool {
        let moves = self.moves();
        crate::observe::Moves {
            inks: true,
            ..moves
        } != crate::observe::Moves::default()
    }

    /// Whether it is a stacking context for how it is drawn. A transition of its colours alone, running or just
    /// ended, makes none, as it makes none in CSS.
    fn stacks_apart(&self) -> bool {
        // What the scene moves once stands as it ends up, and is on its way there.
        let on_its_way = (self.moved.as_ref()).is_some_and(|(motion, _)| motion.is_once());
        if self.dim > 0. || self.saturation < 1. || on_its_way {
            return true;
        }
        let moves = self.moves();
        crate::observe::Moves {
            ran: false,
            inks: true,
            left: 0.,
            ..moves
        } != crate::observe::Moves::default()
    }

    fn background_colour(&self) -> Colour {
        let Look {
            background,
            background_mixed,
            background_current,
            ..
        } = *self;
        Colour(background, background_mixed, background_current)
    }

    fn mix(&self, to: &Look, progress: f32) -> Look {
        let none = Shadows(Vec::new());
        Look {
            ran: true,
            inks: self.inks || to.inks,
            background: (self.background_colour())
                .interpolate(&to.background_colour(), progress)
                .0,
            background_mixed: self.background_mixed || to.background_mixed,
            background_current: Current {
                share: None,
                ..to.background_current
            },
            // An element with no colour of its own has its parent's, which isn't known here: it changes at once.
            colour: match (self.colour, to.colour) {
                (Some(from), Some(to)) => Some(mix_colour(from, to, progress)),
                (_, to) => to,
            },
            decoration: Colour::legacy(self.decoration)
                .interpolate(&Colour::legacy(to.decoration), progress)
                .0,
            border: Colour::legacy(self.border)
                .interpolate(&Colour::legacy(to.border), progress)
                .0,
            shadows: match (&self.shadows, &to.shadows) {
                (None, None) => None,
                (from, to) => Some(
                    from.as_ref()
                        .unwrap_or(&none)
                        .interpolate(to.as_ref().unwrap_or(&none), progress),
                ),
            },
            opacity: motion::mix(self.opacity, to.opacity, progress),
            dim: motion::mix(self.dim, to.dim, progress),
            saturation: motion::mix(self.saturation, to.saturation, progress),
            scale: motion::mix(self.scale, to.scale, progress),
            across: motion::mix(self.across, to.across, progress),
            dx: motion::mix(self.dx, to.dx, progress),
            dy: motion::mix(self.dy, to.dy, progress),
            sx: motion::mix(self.sx, to.sx, progress),
            sy: motion::mix(self.sy, to.sy, progress),
            turns: motion::mix(self.turns, to.turns, progress),
            whole: self.whole || to.whole,
            spans: to.spans.clone(),
            clip: match (self.clip, to.clip) {
                (Some(from), Some(to)) => Some(std::array::from_fn(|side| {
                    from[side].interpolate(&to[side], progress)
                })),
                (_, to) => to,
            },
            round: self.round,
            slide: match (self.slide, to.slide) {
                (Some(from), Some(to)) => Some(std::array::from_fn(|axis| {
                    from[axis].mix(to[axis], progress)
                })),
                (_, to) => to,
            },
            moved: self.moved.clone(),
        }
    }
}

/// For each eased property, which frames of an animation declare it.
struct Declared {
    background: Vec<bool>,
    colour: Vec<bool>,
    border: Vec<bool>,
    shadows: Vec<bool>,
    opacity: Vec<bool>,
    filter: Vec<bool>,
    scale: Vec<bool>,
    moved: Vec<bool>,
    slide: Vec<bool>,
    clip: Vec<bool>,
}

impl Declared {
    fn of(frames: &[(f32, Css)]) -> Declared {
        let set = |has: fn(&Css) -> bool| frames.iter().map(|(_, css)| has(css)).collect();
        Declared {
            background: set(|css| css.background.is_some()),
            colour: set(|css| css.colour.is_some()),
            border: set(|css| css.border_colour.is_some()),
            shadows: set(|css| css.shadows.is_some()),
            opacity: set(|css| css.opacity.is_some()),
            filter: set(|css| css.extra.brightness.is_some() || css.extra.saturation.is_some()),
            scale: set(|css| css.extra.transform.is_some() || css.scale.is_some()),
            moved: set(|css| {
                css.extra.transform.is_some()
                    || css.extra.translate.is_some()
                    || css.extra.rotate.is_some()
            }),
            slide: set(|css| css.extra.layers_at.is_some()),
            clip: set(|css| css.extra.clip.flatten().is_some()),
        }
    }
}

/// `base` with each property the frames declare as it is `progress` of the way through them, each stretch between
/// two frames eased by `ease`; a property with no frame at the start or the end runs from, or to, `base`'s.
fn sample(
    base: &Look,
    frames: &[(f32, Look)],
    declared: &Declared,
    progress: f32,
    ease: impl Fn(f32) -> f32,
) -> Look {
    let mut look = base.clone();
    let mut property = |declares: &[bool], set: fn(&mut Look, &Look)| {
        // The frames around `progress` that declare it, the element's own look where none does on a side.
        let mut from: (f32, &Look) = (0., base);
        let mut to: (f32, &Look) = (1., base);
        let mut any = false;
        for ((offset, frame), declares) in frames.iter().zip(declares) {
            if !declares {
                continue;
            }
            any = true;
            if *offset <= progress {
                from = (*offset, frame);
            } else {
                to = (*offset, frame);
                break;
            }
        }
        if !any {
            return;
        }
        let local = match to.0 - from.0 {
            span if span > 0. => ease((progress - from.0) / span),
            _ => 0.,
        };
        set(&mut look, &from.1.mix(to.1, local));
    };
    property(&declared.background, |look, at| {
        look.background = at.background
    });
    property(&declared.colour, |look, at| look.colour = at.colour);
    property(&declared.border, |look, at| look.border = at.border);
    property(&declared.shadows, |look, at| {
        look.shadows = at.shadows.clone()
    });
    // An easing that overshoots takes it past 1, where a browser holds it.
    property(&declared.opacity, |look, at| {
        look.opacity = at.opacity.clamp(0., 1.)
    });
    property(&declared.filter, |look, at| {
        (look.dim, look.saturation) = (at.dim, at.saturation)
    });
    property(&declared.scale, |look, at| {
        (look.scale, look.across) = (at.scale, at.across)
    });
    property(&declared.moved, |look, at| {
        (look.dx, look.dy, look.sx, look.sy) = (at.dx, at.dy, at.sx, at.sy);
        look.turns = at.turns;
    });
    property(&declared.slide, |look, at| look.slide = at.slide);
    property(&declared.clip, |look, at| look.clip = at.clip);
    look
}

/// An animation that touches only where its element is and how opaque, which the scene then moves it by, painted
/// once ([`crate::foundations::looped`]).
struct SceneMotion {
    base: Look,
    /// Whether it fades it, and whether it moves it.
    fades: bool,
    moves: bool,
    frames: Vec<(f32, Look)>,
    declared: Declared,
    animation: Animation,
    /// Whether what moves it is scaled with it ([`carries`]).
    carries: bool,
}

/// Whether an animation of these `frames` scales by `scale`, which scales what is under it, the element's own `transform`
/// too: what that moves by is then that much less far.
fn carries(css: &Css, look: &Look, frames: &[(f32, Css)], declared: &Declared) -> bool {
    frames.iter().any(|(_, css)| css.scale.is_some())
        && !declared.moved.contains(&true)
        && css.extra.translate.is_none()
        && look.scale != 0.
}

/// `now` as it is moved with what scales it ([`carries`]) from `look`.
fn carry(now: &mut Look, look: &Look) {
    let share = now.scale / look.scale;
    for way in [&mut now.dx, &mut now.dy, &mut now.sx, &mut now.sy] {
        *way *= share;
    }
}

impl SceneMotion {
    fn of(
        css: &Css,
        base: &Look,
        frames: &[(f32, Css)],
        animation: &Animation,
        em: f32,
    ) -> Option<Self> {
        let declared = Declared::of(frames);
        let carries = carries(css, base, frames, &declared);
        let any = |declares: &[bool]| declares.contains(&true);
        let drawn = [
            &declared.background,
            &declared.colour,
            &declared.border,
            &declared.shadows,
            &declared.filter,
        ];
        let frames: Vec<(f32, Look)> = (frames.iter())
            .map(|(offset, css)| (*offset, Look::of(css, em)))
            .collect();
        // One side squeezed alone (`scaleX()`) is drawn anew.
        let squeezed = any(&declared.scale) && frames.iter().any(|(_, look)| look.across != 1.);
        if drawn.into_iter().any(|declares| any(declares)) || squeezed {
            return None;
        }
        Some(Self {
            base: base.clone(),
            fades: any(&declared.opacity),
            moves: any(&declared.scale) || any(&declared.moved),
            frames,
            declared,
            animation: animation.clone(),
            carries,
        })
    }

    /// Whether it says anything else of its element, which is then drawn anew for each frame.
    fn draws(&self) -> bool {
        self.declared.slide.contains(&true)
            || self.declared.clip.contains(&true)
            // What stands turned or squeezed can't be posed as it is.
            || self.base.across != 1.
            || self.base.moved.is_some()
            || self.animation.alternate
    }

    /// [`Self::look`], for one run alone, from `since`: `kept`, what moves it already.
    fn look_once(
        self,
        duration: Duration,
        since: Instant,
        kept: Option<(LoopMotion, ByScene)>,
    ) -> Look {
        let look = self.rests();
        let moved = kept.unwrap_or_else(|| {
            let motion = LoopMotion::once(duration, since, move |at| self.pose(at));
            (motion, ByScene::once())
        });
        Look {
            moved: Some(moved),
            ..look
        }
    }

    /// The element's look at rest.
    fn rests(&self) -> Look {
        let mut look = self.base.clone();
        look.ran = true;
        if self.fades {
            look.opacity = 1.;
        }
        if self.moves {
            (look.scale, look.turns) = (1., 0.);
            (look.dx, look.dy, look.sx, look.sy) = (0., 0., 0., 0.);
        }
        look
    }

    /// There and back is one round.
    fn runs(&self) -> u32 {
        if self.animation.alternate { 2 } else { 1 }
    }

    /// How it stands at a share of a round.
    fn pose(&self, at: f32) -> LoopPose {
        let runs = self.runs();
        let ran = at * runs as f32;
        let run = (ran.floor() as u32).min(runs - 1);
        let mut progress = ran - run as f32;
        if self.animation.reverse != (self.animation.alternate && run == 1) {
            progress = 1. - progress;
        }
        let easing = self.animation.easing;
        let mut now = sample(&self.base, &self.frames, &self.declared, progress, |at| {
            easing.sample(at)
        });
        if self.carries {
            carry(&mut now, &self.base);
        }
        let mut pose = LoopPose::default();
        if self.fades {
            pose.opacity = now.opacity;
        }
        if self.moves {
            pose.shift = point(now.dx, now.dy);
            pose.share = point(now.sx, now.sy);
            pose.scale = point(now.scale, now.scale);
            pose.turn = Radians(now.turns * FRAC_PI_2);
        }
        pose
    }

    /// The element's look at rest, with the scene to move it from `since`, a frame at most each `every`.
    fn look(self, duration: Duration, since: Instant, every: Duration, by: ByScene) -> Look {
        let mut look = self.rests();
        let motion = LoopMotion::new(duration * self.runs(), since, move |at| self.pose(at));
        look.moved = Some((motion.every(every), by));
        look
    }
}

/// An animation that is running on an element: which, and since when.
struct Running {
    name: SharedString,
    started: Instant,
    /// When it was paused (`animation-play-state: paused`), while it is: it holds where it was then.
    paused: Option<Instant>,
    /// Whether it was finished as it came in ([`El::settled`]).
    ended: bool,
    /// What the scene moves it by, where it runs once.
    moved: Option<(LoopMotion, ByScene)>,
}

/// The pointer over an element whose `:hover` or `:active` a selector asks and its component doesn't say.
#[derive(Clone, Copy, Default, PartialEq)]
struct Followed {
    hover: bool,
    active: bool,
}

/// What an element's text inherits that its lengths, its words and its lines read.
#[derive(Clone, Copy, PartialEq)]
struct Type {
    font: f32,
    line: Line,
    case: Option<Case>,
    run: Run,
    /// `list-style-type`, which a list's items inherit.
    list: Option<ListType>,
    /// `text-underline-offset` in px, `None` for `auto`: a line under words takes the one it inherits.
    offset: Option<f32>,
}

#[derive(Clone, Copy, PartialEq)]
enum Line {
    /// Times the font size, which inherits as the number.
    Times(f32),
    Px(f32),
}

impl Line {
    fn px(self, font: f32) -> f32 {
        match self {
            Line::Times(times) => times * font,
            Line::Px(px) => px,
        }
    }
}

impl Type {
    /// What an element with `css` passes on, itself under `self`.
    fn under(self, css: &Css) -> Type {
        let font = css.font_px(self.font);
        Type {
            font,
            line: match css.line_height {
                Some(LineHeight::Times(times)) => Line::Times(times),
                Some(LineHeight::Len(Len::Percent(share))) => Line::Px(share * font),
                Some(LineHeight::Len(len)) => Line::Px(len.px(font).unwrap_or(font * 1.2)),
                Some(LineHeight::Normal) => Line::Times(1.2),
                None => self.line,
            },
            case: css.case.unwrap_or(self.case),
            list: css.list_type.or(self.list),
            offset: css.underline_offset.map_or(self.offset, |offset| {
                offset.and_then(|offset| offset.px(font))
            }),
            run: Run {
                align: css.text_align.or(self.run.align),
                left: match css.text_align {
                    Some(_) => css.text_left,
                    None => self.run.left,
                },
                indent: css
                    .text_indent
                    .and_then(|indent| indent.px(font))
                    .unwrap_or(self.run.indent),
                white_space: css.white_space.or(self.run.white_space),
                word_break: css.word_break.or(self.run.word_break),
                wrap: css.text_wrap.or(self.run.wrap),
                // Neither inherits: they are the block's own, which [`Build::emit`] says.
                ellipsis: false,
                clamp: None,
                plaintext: css.plaintext || self.run.auto,
                auto: self.run.auto,
                // Of no matter where no words are to be selected: what is under it isn't another for it.
                selects: (crate::text::selection::within())
                    .and(css.extra.selects.or(self.run.selects)),
            },
        }
    }

    fn words(&self, text: &SharedString) -> SharedString {
        self.case.map_or_else(|| text.clone(), |case| case.of(text))
    }

    /// `css` with the offset its line takes from above, where it says a line under its words and no offset of its
    /// own: the line is the element's, and how far under the baseline it is drawn inherits.
    fn underlining(&self, css: Rc<Css>) -> Rc<Css> {
        match self.offset {
            Some(offset) if css.underline == Some(true) && css.underline_offset.is_none() => {
                let mut own = (*css).clone();
                own.underline_offset = Some(Some(Len::Px(offset)));
                Rc::new(own)
            }
            _ => css,
        }
    }
}

enum Kid {
    Part(usize),
    Text(SharedString),
    /// A foreign element, its place in the tree, and the handle its focus is followed by where a selector asks.
    Any {
        element: AnyElement,
        inline: bool,
        slot: u32,
        /// The part's identity and its path there ([`Above::named`]).
        named: Option<(ElementId, u64)>,
        focus: Option<FocusHandle>,
        /// The pointer over it, followed where a selector asks.
        pointer: Option<Entity<Followed>>,
    },
}

/// Where a part's first element goes in its tree.
#[derive(Clone, Copy)]
enum Spot {
    /// The last child of an element of the tree.
    Under(u32),
    /// In the place of the foreign element it is drawn inside ([`Tree::within`]).
    In,
    /// Under an element of the tree it is drawn inside, which a component stands for ([`Tree::beneath`]).
    Hung(u32),
}

/// A container's size as last measured. Until it is known, that of the last one of its classes ([`CONTAINERS`]), or the
/// viewport's.
struct Measured {
    /// Told anew without a word to what read it, where it is the same to all it holds ([`resolve::as_container`]).
    size: Rc<Cell<(f32, f32)>>,
    known: bool,
}

type Classes = Vec<(u16, &'static str)>;

thread_local! {
    /// The size last measured of a container of these classes. One that is new, as each of a task opened, is mostly that wide
    /// too: gone by, its queries hold as it is first laid out, and it isn't laid out twice before it shows.
    static CONTAINERS: RefCell<HashMap<Classes, (f32, f32)>> = RefCell::default();
}

/// Whether a box went from one width to the other by a step, as while an edge is dragged: what goes by its width can be a
/// frame behind, where drawing each frame twice would show. One that is new, or that jumped, is right at once
/// ([`Window::refresh_before_shown`](gpui_kit::Window)).
pub fn is_a_step(was: f32, now: f32) -> bool {
    (was - now).abs() < 64.
}

/// Draws again what goes by a size that is `now`, and `was` another or not known yet: before it is shown, or in the next
/// frame where it only took a step ([`is_a_step`]).
pub fn measured_anew(was: Option<f32>, now: f32, window: &mut gpui_kit::Window) {
    match was.is_some_and(|was| is_a_step(was, now)) {
        true => window.refresh(),
        false => window.refresh_before_shown(),
    }
}

/// An element of the tree being drawn: its node, and what the node doesn't keep.
struct Part {
    node: u32,
    host: Host,
    /// Its own id, or the id above it with where it stands under it.
    id: Option<ElementId>,
    under: Option<(ElementId, u64)>,
    supplied: u16,
    /// [`El::holding`].
    holding: bool,
    observed: bool,
    finish: Option<Finish>,
    around: Option<Around>,
    sampled: Option<(&'static str, u64)>,
    scripted: bool,
    refine: Option<StyleRefinement>,
    kids: Vec<Kid>,
    followed: Option<Entity<Followed>>,
    /// The handle its focus is followed by, where a selector asks whether the focus is in it.
    focus: Option<FocusHandle>,
    measured: Option<Entity<Measured>>,
}

impl Part {
    /// [`Part::key`] as a number, for what reads the engine from outside: the gallery's captures and what it forces.
    fn kept(&self) -> Option<u64> {
        self.key().map(|key| crate::forced::kept(&key))
    }

    /// What its kept state is found by, where it has an identity.
    fn key(&self) -> Option<ElementId> {
        self.id.clone().or_else(|| {
            let (id, path) = self.under.as_ref()?;
            Some(ElementId::from((
                id.clone(),
                SharedString::from(format!("css-{path:x}")),
            )))
        })
    }
}

struct Build {
    /// Shared with what is drawn inside its foreign elements once it is resolved.
    tree: Rc<Tree>,
    parts: Vec<Part>,
    styles: Vec<Rc<Css>>,
    /// Each part's `::before` and `::after`, where they have `content`.
    pseudos: Vec<[Option<Rc<Css>>; 2]>,
    media: Media,
    /// The spans set in the runs of the parts being emitted, as the web's elements they stand for: each part takes
    /// those from where it started.
    spans: Vec<crate::observe::DomSpan>,
    /// Where its first element is drawn: the place in another's tree ([`Above::slot`]).
    within: Option<crate::observe::Place>,
    /// Whether a cell sticks in the table being emitted, which holds it.
    cell_sticks: bool,
}

impl Build {
    fn draw(el: El, window: &mut Window, cx: &mut App) -> AnyElement {
        let (drawn, by_size) = value::by_viewport(|| Build::make(el, window, cx));
        if by_size {
            // Drawn again as the window is resized, and else not for that.
            window.viewport_size();
        }
        drawn
    }

    fn make(el: El, window: &mut Window, cx: &mut App) -> AnyElement {
        value::drawn_at(window.scale_factor());
        let media = media(window, cx);
        let above = ABOVE.with_borrow(|above| above.last().cloned());
        let named = match el.id {
            Some(_) => None,
            None => match &above {
                Some(above) => above.name(),
                None => name_at_the_root(),
            },
        };
        let passed = above.as_ref().map(|above| above.inherited);
        let within = above
            .as_ref()
            .map(|above| place_of(&above.tree, above.slot));
        let (tree, spot) = match above {
            Some(above) if above.under => {
                (Tree::beneath(above.tree.clone()), Spot::Hung(above.slot))
            }
            Some(above) => (Tree::within(above.tree.clone(), above.slot), Spot::In),
            None => {
                let mut tree = Tree::default();
                let root = tree.add(None, resolve::root());
                let (css, vars) =
                    resolve::resolve(&tree, root, None, &Vars::default(), &media, false);
                tree.settle(root, &css, vars);
                (tree, Spot::Under(root))
            }
        };
        let mut build = Build {
            tree: Rc::new(tree),
            parts: Vec::new(),
            styles: Vec::new(),
            pseudos: Vec::new(),
            media,
            spans: Vec::new(),
            within,
            cell_sticks: false,
        };
        let root = build.plant(el, spot, named);
        if crate::observe::READS && crate::forced::any() {
            build.force();
        }
        build.resolve_all(window, cx);
        if build.follow(window, cx) {
            if crate::observe::READS && crate::forced::any() {
                build.force();
            }
            build.resolve_all(window, cx);
        }
        let style = window.text_style();
        let inherited = Type {
            font: f32::from(style.font_size.to_pixels(window.rem_size())),
            // A line height that is a number inherits as the number, times the font size of the element that takes
            // it; `normal` as the font's own, near enough 1.2.
            line: match style.line_height {
                gpui_kit::DefiniteLength::Fraction(times) if times >= 0. => Line::Times(times),
                gpui_kit::DefiniteLength::Fraction(_) => Line::Times(1.2),
                _ => Line::Px(f32::from(style.line_height_in_pixels(window.rem_size()))),
            },
            // GPUI's own text style carries the rest: what it has no word for comes from the element this is drawn in.
            case: passed.and_then(|passed| passed.case),
            run: passed.map_or_else(Run::default, |passed| passed.run.inherited()),
            list: passed.and_then(|passed| passed.list),
            offset: passed.and_then(|passed| passed.offset),
        };
        crate::text::inline::say_in_line(|| {
            let css = &build.styles[root];
            let font = css.font_px(inherited.font);
            crate::text::inline::Said {
                align: (css.vertical_align).map(|align| align.of(font, inherited.line.px(font))),
                capped: capped(css),
            }
        });
        if let Some(held) = build.only_held(root, inherited) {
            return held;
        }
        // `display: none`: nothing, not even a gap in the row it is an item of.
        (build.emit(root, inherited, window, cx)).unwrap_or_else(|| build.nothing())
    }

    /// What the part `at`, at the root, holds, where it makes no box (`display: contents`) and holds one component
    /// alone: that component is laid out in its place, so an item of a row that may be cut short still is, a tip around
    /// it or not. A root that holds more, or dresses its words, is a box around them.
    fn only_held(&mut self, at: usize, inherited: Type) -> Option<AnyElement> {
        let css = self.styles[at].clone();
        let part = &mut self.parts[at];
        if css.display != Some(Display::Contents)
            || css.colour.is_some()
            || css.font_size.is_some()
            || css.weight.is_some()
            || part.id.is_some()
            || part.refine.is_some()
            || part.finish.is_some()
            || part.around.is_some()
            || !matches!(part.host, Host::Plain)
            || !matches!(part.kids[..], [Kid::Any { .. }])
        {
            return None;
        }
        let Some(Kid::Any {
            element,
            slot,
            named,
            focus,
            pointer,
            ..
        }) = part.kids.pop()
        else {
            return None;
        };
        let above = Rc::new(Above {
            tree: self.tree.clone(),
            slot,
            under: false,
            inherited: self.passed_to(at, inherited).under(&css),
            named,
            made: Cell::new(0),
        });
        let scoped = Scoped {
            hears: None,
            above: Some(above),
            focus,
            pointer,
            child: element,
        };
        Some(scoped.into_any_element())
    }

    /// The tree, while it is still the part's alone: before what is inside its foreign elements is drawn.
    fn tree(&mut self) -> &mut Tree {
        Rc::get_mut(&mut self.tree).expect("a part's tree changes only before it is drawn")
    }

    /// Moves `el` and everything under it into the tree, parents before children.
    fn plant(&mut self, el: El, spot: Spot, under: Option<(ElementId, u64)>) -> usize {
        let node = match spot {
            Spot::Under(parent) => self.tree().add(Some(parent), el.node),
            Spot::In => self.tree().stand(el.node),
            Spot::Hung(parent) => self.tree().hang(parent, el.node),
        };
        let at = self.parts.len();
        let below = match &el.id {
            Some(id) => Some((id.clone(), 0)),
            None => under.clone(),
        };
        self.parts.push(Part {
            node,
            host: el.host,
            id: el.id,
            under,
            supplied: el.supplied,
            holding: el.holding,
            observed: el.observed,
            finish: el.finish,
            around: el.around,
            sampled: el.sampled,
            scripted: el.scripted,
            refine: el.refine,
            kids: Vec::new(),
            followed: None,
            focus: None,
            measured: None,
        });
        let mut kids = Vec::with_capacity(el.children.len());
        for (index, child) in el.children.into_iter().enumerate() {
            kids.push(match child {
                Child::El(child) => {
                    let below = (below.as_ref())
                        .map(|(id, path)| (id.clone(), beneath(*path, "part", index)));
                    Kid::Part(self.plant(*child, Spot::Under(node), below))
                }
                Child::Text(text) => Kid::Text(text),
                Child::Any {
                    element,
                    inline,
                    like,
                    apart,
                } => {
                    // To a selector, an element it knows nothing of: it counts among its siblings, and the first
                    // element of an `El` drawn inside it stands in its place.
                    let like = like.map_or_else(|| Node::new(""), |like| *like);
                    let slot = match apart {
                        true => self.tree().hang(node, like),
                        false => self.tree().add(Some(node), like),
                    };
                    let name = match apart {
                        true => ("apart", 0),
                        false => ("slot", index),
                    };
                    Kid::Any {
                        element,
                        inline,
                        slot,
                        named: (below.as_ref())
                            .map(|(id, path)| (id.clone(), beneath(*path, name.0, name.1))),
                        focus: None,
                        pointer: None,
                    }
                }
            });
        }
        self.parts[at].kids = kids;
        at
    }

    /// Every part's style, parents first: a part's custom properties and its size as a container are its
    /// children's to read.
    fn resolve_all(&mut self, window: &mut Window, cx: &mut App) {
        self.styles.clear();
        self.pseudos.clear();
        for at in 0..self.parts.len() {
            let node = self.parts[at].node;
            let above = self
                .tree
                .node(node)
                .parent
                .map(|parent| self.tree.node(parent).vars.clone())
                .unwrap_or_default();
            let (mut css, vars) =
                resolve::resolve(&self.tree, node, None, &above, &self.media, false);
            if css.extra.container == Some(true) {
                let size = match self.parts[at].key() {
                    Some(key) => {
                        let viewport = self.media.viewport;
                        let classes = &self.tree.node(node).classes;
                        let measured = window.use_keyed_state(
                            ElementId::from((key, "css-container")),
                            cx,
                            |_, _| Measured {
                                size: Rc::new(Cell::new(
                                    CONTAINERS
                                        .with_borrow(|all| all.get(classes).copied())
                                        .unwrap_or(viewport),
                                )),
                                known: false,
                            },
                        );
                        let size = measured.read(cx).size.clone();
                        self.parts[at].measured = Some(measured);
                        size
                    }
                    // Nothing to keep its size by from one frame to the next: said, as what can't be read is.
                    None => {
                        Rc::make_mut(&mut css).unread.push(
                            "container-type (a container with no id, nor under one: its queries measure the viewport)"
                                .to_owned(),
                        );
                        Rc::new(Cell::new(value::viewport_read(self.media.viewport)))
                    }
                };
                // `padding-inline: min(14px, 12%)`: a share of the room it is given, which it fills, no more than a length.
                // GPUI's padding is one or the other, so it is said by which holds in the width last measured.
                let share = |side: usize| match css.padding[side] {
                    Some(Len::AtMost(most, share)) => Some((most, share)),
                    _ => None,
                };
                if let (Some((most, right)), Some((_, left))) = (share(1), share(3)) {
                    resolve::reads_size(&self.tree.node(node).classes);
                    let css = Rc::make_mut(&mut css);
                    for (side, share) in [(1, right), (3, left)] {
                        css.padding[side] =
                            Some(match share * size.get().0 / (1. - right - left) >= most {
                                true => Len::Px(most),
                                false => Len::Percent(share),
                            });
                    }
                }
                let block = css.extra.container_block == Some(true);
                let node = self.tree().node_mut(node);
                node.container = Some((css.extra.container_name.clone(), size));
                node.container_block = block;
            }
            // A browser's own sheet sets code in its monospace, where the module names no family.
            if css.fonts.is_none()
                && !css.extra.fonts_inherited
                && matches!(&*self.tree.node(node).tag, "pre" | "code" | "kbd" | "samp")
            {
                Rc::make_mut(&mut css).fonts = Some(Rc::new([value::MONOSPACE.into()]));
            }
            if css.extra.radius_inherited {
                let parent = self.tree.node(node).parent;
                Rc::make_mut(&mut css).radius =
                    parent.map_or([None; 4], |parent| self.tree.node(parent).radius);
            }
            self.tree().settle(node, &css, vars.clone());
            let pseudo = |name: &str| {
                let (css, _) =
                    resolve::resolve(&self.tree, node, Some(name), &vars, &self.media, false);
                // `content: attr()`: the element's own attribute, which the style, kept by its rules, doesn't know.
                let css = match css.extra.content_attr.clone() {
                    Some(name) => {
                        let mut said = (*css).clone();
                        let value = self.tree.node(node).attr(&name).cloned();
                        said.extra.content = Some(Some(value.unwrap_or_default()));
                        Rc::new(said)
                    }
                    None => css,
                };
                let css = match css.extra.radius_inherited {
                    true => Rc::new(Css {
                        radius: self.tree.node(node).radius,
                        ..(*css).clone()
                    }),
                    false => css,
                };
                // `display: none` draws none, whatever `content` an earlier rule gave it.
                (matches!(css.extra.content, Some(Some(_))) && css.display != Some(Display::None))
                    .then_some(css)
            };
            let pseudos = [pseudo("before"), pseudo("after")];
            self.styles.push(css);
            self.pseudos.push(pseudos);
            if self.styles[at].weight.is_none()
                && matches!(&*self.tree.node(node).tag, "b" | "strong")
            {
                let around = self.weight_around(at, window);
                Rc::make_mut(&mut self.styles[at]).weight = Some(bolder(around));
            }
        }
    }

    /// The weight the words around the part `at` are set in.
    fn weight_around(&self, at: usize, window: &Window) -> f32 {
        let mut node = self.tree.node(self.parts[at].node).parent;
        while let Some(own) = node {
            let Some(part) = self.parts[..at].iter().position(|part| part.node == own) else {
                break;
            };
            if let Some(weight) = self.styles[part].weight {
                return weight;
            }
            node = self.tree.node(own).parent;
        }
        window.text_style().font_weight.0
    }

    /// Puts each part in the states forced on it as an element (the gallery's `States` cells).
    fn force(&mut self) {
        let tree =
            Rc::get_mut(&mut self.tree).expect("a part's tree changes only before it is drawn");
        for part in &self.parts {
            let Some(forced) = part
                .kept()
                .map(crate::forced::on)
                .filter(|forced| forced.any())
            else {
                continue;
            };
            let node = tree.node_mut(part.node);
            for (state, on) in [
                (State::Hover, forced.hover),
                (State::Active, forced.pressed),
                (State::Focus, forced.focus),
                (State::FocusVisible, forced.focus_visible),
                (State::FocusWithin, forced.focus_within),
            ] {
                if on {
                    node.states = node.states.with(state, true);
                }
            }
        }
    }

    /// Reads the states the engine follows itself, of each part a selector asked them of and whose component
    /// doesn't say them; whether any is in a state its node didn't have.
    ///
    /// The pointer, for `:hover` and `:active`. And the focus, wherever it is under the part, in a component the
    /// engine didn't make too ([`Scoped`]): for `:focus-within`; for `:focus` and `:focus-visible` of a part that
    /// stands for a control a foreign element draws inside it (`El::new().tag("textarea").element(field)`: an
    /// `input`, a `textarea`, a `select`) or is drawn as a component ([`El::styling`]), so `.box:has(textarea:focus)` holds while the field has the focus; and
    /// for the same three of a foreign element itself, which a selector reaches from an element around it
    /// (`.pickable:has(:focus-visible)`). A part is followed by its id, or the one above it.
    fn follow(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let mut changed = false;
        let pointer = State::Hover as u16 | State::Active as u16;
        let focus = State::Focus as u16 | State::FocusVisible as u16;
        let within = State::FocusWithin as u16;
        // A handle kept from one frame to the next, and whether the focus was in what it was drawn around. Drawn
        // for the first time it can't say yet: once it is, it is drawn again where the focus is in it.
        let kept = |key: ElementId, window: &mut Window, cx: &mut App| {
            let handle = window
                .use_keyed_state(key, cx, |window, cx| {
                    let handle = cx.focus_handle();
                    let (around, this) = (handle.clone(), cx.entity().downgrade());
                    // After this frame, not in one asked for: most have the focus nowhere in them.
                    window.defer(cx, move |window, cx| {
                        if crate::primitives::overlay::focus_within(&around, window, cx) {
                            let _ = this.update(cx, |_, cx| cx.notify());
                        }
                    });
                    handle
                })
                .read(cx)
                .clone();
            let holds = crate::primitives::overlay::focus_within(&handle, window, cx);
            (handle, holds)
        };
        // What a component in it will ask, which is drawn after it: `.head:hover .collapse`, where `.collapse` is an
        // IconButton's own. Its own parts have asked already.
        let mut holders = Vec::new();
        for part in &self.parts {
            let foreign = matches!(part.host, Host::Styled(_))
                || part.kids.iter().any(|kid| matches!(kid, Kid::Any { .. }));
            let mut at = foreign.then_some(part.node);
            while let Some(node) = at.filter(|node| !holders.contains(node)) {
                holders.push(node);
                at = self.tree.node(node).parent;
            }
        }
        let tree =
            Rc::get_mut(&mut self.tree).expect("a part's tree changes only before it is drawn");
        for part in &mut self.parts {
            let Some(key) = part.key() else {
                continue;
            };
            let node = tree.node_mut(part.node);
            if holders.contains(&part.node) {
                let by_others = (node.classes.iter())
                    .filter_map(|(sheet, class)| Some((super::sheet::by_id(*sheet)?, class)))
                    .fold(0, |asked, (sheet, class)| {
                        asked | sheet.asked_for_others(class)
                    });
                node.asked.set(node.asked.get() | by_others);
            }
            let asked = node.asked.get() & !part.supplied;
            let mut states = node.states;
            if asked & pointer != 0 {
                let followed = window.use_keyed_state(
                    ElementId::from((key.clone(), "css-pointer")),
                    cx,
                    |_, _| Followed::default(),
                );
                let now = *followed.read(cx);
                part.followed = Some(followed);
                if part.supplied & State::Hover as u16 == 0 {
                    states = states.with(State::Hover, now.hover);
                }
                if part.supplied & State::Active as u16 == 0 {
                    states = states.with(State::Active, now.active);
                }
            }
            // What stands for a control drawn inside it has the focus while the control does; one that takes
            // text shows it however it came, as Chromium's `:focus-visible` does, another only from the keyboard.
            // So has a link, whose host takes the focus itself, and what is drawn as a component ([`El::styling`]),
            // which says none of its states.
            let control = matches!(&*node.tag, "input" | "textarea" | "select" | "a")
                || matches!(part.host, Host::Styled(_));
            let followed = within | if control { focus } else { 0 };
            if asked & followed != 0 {
                let (handle, holds) = kept(ElementId::from((key.clone(), "css-focus")), window, cx);
                part.focus = Some(handle);
                let text = match &*node.tag {
                    "textarea" => true,
                    "input" => !matches!(
                        node.attr("type").map(|kind| &**kind),
                        Some(
                            "button"
                                | "checkbox"
                                | "color"
                                | "file"
                                | "image"
                                | "radio"
                                | "range"
                                | "reset"
                                | "submit"
                        )
                    ),
                    _ => false,
                };
                for (state, on) in [
                    (State::FocusWithin, holds),
                    (State::Focus, holds),
                    (
                        State::FocusVisible,
                        // Asked only of what has the focus: a part is drawn anew as the answer changes.
                        holds && (text || crate::control::focus_shows(window)),
                    ),
                ] {
                    if asked & followed & state as u16 != 0 {
                        states = states.with(state, on);
                    }
                }
            }
            changed |= states != node.states;
            node.states = states;
            // A foreign element, where a selector asked one of them of it.
            for (index, kid) in part.kids.iter_mut().enumerate() {
                let Kid::Any {
                    slot,
                    focus: of,
                    pointer: over,
                    ..
                } = kid
                else {
                    continue;
                };
                let node = tree.node_mut(*slot);
                if node.asked.get() & pointer != 0 {
                    let name = SharedString::from(format!("css-pointer-{index}"));
                    let id = ElementId::from((key.clone(), name));
                    let followed = window.use_keyed_state(id, cx, |_, _| Followed::default());
                    let now = *followed.read(cx);
                    *over = Some(followed);
                    let states = (node.states)
                        .with(State::Hover, now.hover)
                        .with(State::Active, now.active);
                    changed |= states != node.states;
                    node.states = states;
                }
                if node.asked.get() & (focus | within) == 0 {
                    continue;
                }
                let name = SharedString::from(format!("css-focus-{index}"));
                let (handle, holds) = kept(ElementId::from((key.clone(), name)), window, cx);
                *of = Some(handle);
                let states = (node.states)
                    .with(State::FocusWithin, holds)
                    .with(State::Focus, holds)
                    .with(
                        State::FocusVisible,
                        holds && crate::control::focus_shows(window),
                    );
                changed |= states != node.states;
                node.states = states;
            }
        }
        changed
    }

    /// The look of the part `at` now: its style's, each property eased from where it was by its `transition`, then
    /// as its `animation`s have it.
    /// A pseudo-element's, `node` is its part's and `key` its own. Not `boxed`, it is words of a line, each frame of which
    /// is drawn here.
    #[allow(clippy::too_many_arguments)]
    fn look(
        &self,
        node: u32,
        key: Option<ElementId>,
        css: &Css,
        em: f32,
        boxed: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Look {
        let mut look = Look::of(css, em);
        let extra = &css.extra;
        let transitions = extra.transitions.as_deref().unwrap_or_default();
        let animations = extra.animations.as_deref().unwrap_or_default();
        if transitions.is_empty() && animations.is_empty() && extra.awaited.is_empty() {
            return look;
        }
        let Some(key) = key else {
            return look;
        };
        let mut ran = false;
        if !transitions.is_empty() {
            self.eased(&mut look, node, &key, css, em, false, &mut ran, window, cx);
        }
        if !extra.awaited.is_empty() {
            // Noted, and drawn as it is.
            self.eased(
                &mut look.clone(),
                node,
                &key,
                css,
                em,
                true,
                &mut false,
                window,
                cx,
            );
        }
        for (index, animation) in animations.iter().enumerate() {
            // Two on one element are mixed here: the scene moves it by one, and only where it has a box to move, not as words
            // of a line.
            let alone = boxed && animations.len() == 1;
            if let Some(animated) = self.animated(
                node, &key, index, animation, alone, css, &look, em, window, cx,
            ) {
                look = animated;
                ran = true;
            }
        }
        look.ran = ran;
        look
    }

    /// `look`, each property its `transition` names eased from where it was; or, where `awaited`, those that a rule not
    /// its own yet would ease, noted as they are for that to start from.
    #[allow(clippy::too_many_arguments)]
    fn eased<'c>(
        &self,
        look: &mut Look,
        node: u32,
        key: &ElementId,
        css: &'c Css,
        em: f32,
        awaited: bool,
        ran: &mut bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let extra = &css.extra;
        let transitions = extra.transitions.as_deref().unwrap_or_default();
        // The transition of the first of `names` the list has, the last such: its id and its policy.
        let eased = |name: &'static str, names: &[&str]| -> Option<(ElementId, Policy)> {
            let of = |list: &'c [Transition]| {
                (list.iter().rev())
                    .find(|spec| spec.property == "all" || names.contains(&&*spec.property))
            };
            let id = ElementId::from((key.clone(), name));
            let spec: &Transition = match (of(transitions), awaited) {
                (Some(_), true) => return None,
                (None, true) => {
                    of(&extra.awaited)?;
                    return Some((id, Policy::new(Duration::ZERO)));
                }
                (spec, false) => spec?,
            };
            let easing = extra.transition_easing.unwrap_or(spec.easing);
            Some((
                id,
                Policy::new(seen_over(
                    extra.transition_duration.unwrap_or(spec.duration),
                ))
                .delay(extra.transition_delay.unwrap_or(spec.delay))
                .ease(move |progress| easing.sample(progress)),
            ))
        };
        if let Some((id, policy)) = eased("css-background", &["background", "background-color"]) {
            let background = look.background_colour();
            let mut inks = false;
            Colour(look.background, look.background_mixed, _) =
                ease(&mut inks, id, background, policy, window, cx);
            (look.inks, *ran) = (look.inks || inks, *ran || inks);
        }
        if let Some((id, policy)) = eased("css-color", &["color"]) {
            // One that says none of its own has what it inherits, which its next eases from.
            look.colour = look
                .colour
                .or_else(|| Some(self.inherited_ink(node, window)));
            let (colour, mut inks) = (Colour::legacy(look.colour), false);
            look.colour = ease(&mut inks, id, colour, policy, window, cx).0;
            (look.inks, *ran) = (look.inks || inks, *ran || inks);
        }
        if look.decoration.is_some()
            && let Some((id, policy)) = eased(
                "css-decoration",
                &["text-decoration-color", "text-decoration"],
            )
        {
            let line = Colour::legacy(look.decoration);
            look.decoration = ease(ran, id, line, policy, window, cx).0;
        }
        if let Some((id, policy)) = eased("css-border", &["border-color", "border"]) {
            look.border = ease(ran, id, Colour::legacy(look.border), policy, window, cx).0;
        }
        if let Some((id, policy)) = eased("css-shadow", &["box-shadow"]) {
            let shadows = look.shadows.take().unwrap_or(Shadows(Vec::new()));
            let eased = ease(ran, id, shadows, policy, window, cx);
            look.shadows = (!eased.0.is_empty() || css.shadows.is_some()).then_some(eased);
        }
        if let Some((id, policy)) = eased("css-opacity", &["opacity"]) {
            look.opacity = ease(ran, id, look.opacity, policy, window, cx);
        }
        if let Some((id, policy)) = eased("css-filter", &["filter"]) {
            look.dim = ease(ran, id, look.dim, policy, window, cx);
        }
        if let Some((id, policy)) = eased("css-saturation", &["filter"]) {
            look.saturation = ease(ran, id, look.saturation, policy, window, cx);
        }
        if let Some((id, policy)) = eased("css-scale", &["transform", "scale"]) {
            look.scale = ease(ran, id, look.scale, policy, window, cx);
        }
        if let Some((id, policy)) = eased("css-scale-x", &["transform"]) {
            look.across = ease(ran, id, look.across, policy, window, cx);
        }
        if let Some((id, policy)) = eased("css-move", &["transform", "translate"]) {
            let Offset(dx, dy) = ease(ran, id, Offset(look.dx, look.dy), policy, window, cx);
            (look.dx, look.dy) = (dx, dy);
        }
        if let Some((id, policy)) = eased("css-turn", &["transform", "rotate"]) {
            look.turns = ease(ran, id, look.turns, policy, window, cx);
        }
        if let Some(clip) = look.clip
            && let Some((id, policy)) = eased("css-clip", &["clip-path"])
        {
            look.clip = Some(ease(ran, id, Sides(clip), policy, window, cx).0);
        }
        // A length of its box from one to another; to or from `auto`, at once, as CSS has it.
        let list = if awaited { &extra.awaited } else { transitions };
        if list.iter().any(|spec| {
            spec.property == "all"
                || (SPANS.iter()).any(|(_, names)| names.contains(&&*spec.property))
        }) {
            let own = spans(css, em);
            let mut now = own;
            for ((name, names), span) in SPANS.iter().zip(&mut now) {
                if let Some(to) = *span
                    && let Some((id, policy)) = eased(name, names)
                {
                    *span = Some(ease(ran, id, to, policy, window, cx));
                }
            }
            look.spans = (now != own).then(|| Box::new(now));
        }
    }

    /// `look`, as `animation` has it now; `None` where it isn't running and fills nothing.
    #[allow(clippy::too_many_arguments)]
    fn animated(
        &self,
        node: u32,
        key: &ElementId,
        index: usize,
        animation: &Animation,
        alone: bool,
        css: &Css,
        look: &Look,
        em: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Look> {
        let extra = &css.extra;
        let frames = resolve::keyframes(&self.tree, node, &animation.name, &self.media)?;
        let now = motion::now(cx);
        let paused = extra.animation_paused.unwrap_or(animation.paused);
        let name = animation.name.clone();
        let running = window.use_keyed_state(
            ElementId::from((
                key.clone(),
                SharedString::from(format!("css-animation-{index}")),
            )),
            cx,
            |_, _| Running {
                name,
                started: now,
                paused: paused.then_some(now),
                ended: self.tree.settled(node),
                moved: None,
            },
        );
        let Running {
            name: was,
            started,
            paused: since,
            ended,
            ..
        } = running.read(cx);
        let ended = *ended && *was == animation.name;
        // Started anew where its name changes; held where it is paused, and gone on from there once it runs again.
        let restarted = (*was != animation.name).then_some((now, paused.then_some(now)));
        let (started, since) = restarted.unwrap_or(match (*since, paused) {
            (None, true) => (*started, Some(now)),
            (Some(since), false) => (*started + now.saturating_duration_since(since), None),
            same => (*started, same.0),
        });
        if restarted.is_some() || since != running.read(cx).paused {
            running.update(cx, |running, _| {
                *running = Running {
                    name: animation.name.clone(),
                    started,
                    paused: since,
                    ended,
                    moved: None,
                }
            });
        }
        let duration = extra.animation_duration.unwrap_or(animation.duration);
        let delay = extra.animation_delay.unwrap_or(animation.delay);
        let count = extra.animation_count.unwrap_or(animation.count);
        // One that runs for ever is held at its start while the gallery holds every loop there.
        let looping = count.is_infinite();
        // Finished as it came in ([`El::settled`]).
        if ended && !looping && !animation.forwards {
            return None;
        }
        let elapsed = match looping && crate::foundations::loops::held() {
            true => delay,
            false => since.unwrap_or(now).saturating_duration_since(started),
        };
        // How many runs it is through, and whether it is still to end.
        let (runs, live) = if elapsed < delay {
            if !animation.backwards {
                if !paused {
                    window.request_animation_frame();
                }
                return None;
            }
            (0., true)
        } else if duration.is_zero() {
            (count, false)
        } else {
            let runs = (elapsed - delay).as_secs_f32() / duration.as_secs_f32();
            (runs.min(count), runs < count)
        };
        // One that runs for ever doesn't ask while the gallery samples motion, which draws every frame itself and
        // doesn't wait for it, as the web's doesn't wait for an infinite CSS animation.
        let unasked = crate::foundations::loops::sampled() || crate::foundations::loops::held();
        if live && !paused && looping && alone && !unasked {
            let kept = SharedString::from(format!("css-animation-{index}"));
            if let Some(scene) = SceneMotion::of(css, look, &frames, animation, em)
                && let Some(by) = ByScene::of((key.clone(), kept), window, cx)
            {
                let every = crate::foundations::loops::pace(window);
                return Some(scene.look(duration, started + delay, every, by));
            }
            crate::foundations::loops::ask(window, cx);
        } else if live && !paused && !looping {
            // One run is the scene's, from its start: not what waits for that unmoved.
            let moved = running.read(cx).moved.clone();
            let takes = |(motion, by): &(LoopMotion, ByScene)| !motion.is_settled() && by.moves();
            if alone
                && count == 1.
                && moved
                    .as_ref()
                    .map_or(crate::foundations::looped::moves_what_ends(), takes)
                && let Some(scene) = SceneMotion::of(css, look, &frames, animation, em)
                && !scene.draws()
            {
                let look = scene.look_once(duration, started + delay, moved);
                running.update(cx, |running, _| running.moved = look.moved.clone());
                return Some(look);
            }
            window.request_animation_frame();
        } else if !live && !animation.forwards {
            return None;
        }
        // Where in a run: once the last has ended, at its end.
        let run = match live {
            true => runs.floor(),
            false => (runs.ceil() - 1.).max(0.),
        };
        let mut progress = runs - run;
        if animation.reverse != (animation.alternate && run as u64 % 2 == 1) {
            progress = 1. - progress;
        }
        let declared = Declared::of(&frames);
        let looks: Vec<(f32, Look)> = frames
            .iter()
            .map(|(offset, css)| (*offset, Look::of(css, em)))
            .collect();
        let at = |progress| {
            sample(look, &looks, &declared, progress, |progress| {
                animation.easing.sample(progress)
            })
        };
        let mut now = at(progress);
        let scales = |(_, look): &(f32, Look)| look.scale != 1. || look.across != 1.;
        // From its start, as it stands on one while it is scaled.
        now.whole |= animation.forwards && looks.iter().any(scales);
        now.inks =
            look.inks || declared.background.contains(&true) || declared.colour.contains(&true);
        if carries(css, look, &frames, &declared) {
            carry(&mut now, look);
        }
        // Moved by shares of its size alone, which is what the capture reads a loop's own move by.
        if looping
            && looks.iter().any(|(_, look)| look.sx != 0. || look.sy != 0.)
            && looks.iter().all(|(_, look)| look.dx == 0. && look.dy == 0.)
        {
            let start = at(if animation.reverse { 1. } else { 0. });
            now.round = Some((start.sx, start.sy));
        }
        Some(now)
    }

    /// What the part `at` inherits: a control takes no `text-transform` and no indent of what holds it, which a
    /// browser's own sheet sets anew on it.
    fn passed_to(&self, at: usize, inherited: Type) -> Type {
        let mut inherited = inherited;
        inherited.run.auto |= (self.tree.node(self.parts[at].node).attr("dir"))
            .is_some_and(|dir| dir.as_ref() == "auto");
        match &*self.tree.node(self.parts[at].node).tag {
            tag @ ("button" | "input" | "select" | "textarea") => Type {
                case: None,
                run: Run {
                    indent: 0.,
                    // A button's words are selected with those around them, though a press on it selects none.
                    selects: match tag {
                        "button" => inherited.run.selects,
                        _ => Some(false),
                    },
                    ..inherited.run
                },
                ..inherited
            },
            _ => inherited,
        }
    }

    /// Whether the part `at` is an inline element whose words are set in its block's own lines: nothing but words
    /// and such elements in it, and nothing of its own to draw on or to keep.
    fn is_span(&self, at: usize) -> bool {
        let part = &self.parts[at];
        let css = &self.styles[at];
        let inline = match css.display {
            Some(display) => display == Display::Inline,
            // A button, a field or a picture is a box of its own in its line (`inline-block` in a browser's own
            // sheet, or replaced): its padding is inside its height, and its words never wrap with the line's.
            None => {
                let tag = &*self.tree.node(part.node).tag;
                inline_tag(tag) && !atomic_tag(tag)
            }
        };
        // A link among words (`<a>` on its host, with its role and handlers) is one too: its host stands for it
        // ([`Span::host`]). Its colour, and its underline's, ease in the line as its transitions and animations have
        // them; anything else that moves makes it a box of its own.
        let hosted = matches!(part.host, Host::Stateful(_));
        inline
            && css.position != Some(gpui_kit::Position::Absolute)
            && (hosted
                || matches!(part.host, Host::Plain) && part.id.is_none() && part.followed.is_none())
            && (self.pseudos[at].iter().flatten()).all(|css| words_of(css).is_some())
            && (hosted || css.extra.transitions.as_ref().is_none_or(Vec::is_empty))
            && self.inks_alone(
                part.node,
                &css.extra,
                !hosted && part.kids.iter().all(|kid| matches!(kid, Kid::Text(_))),
            )
            && part.kids.iter().all(|kid| match kid {
                Kid::Text(_) => true,
                // What it holds is of its lines too: words, spans, and boxes that sit in a line. A block inside
                // it would break its line in two, which isn't drawn: it is then a box of its own.
                Kid::Part(kid) => self.is_span(*kid) || self.in_line(*kid),
                Kid::Any { inline, .. } => *inline,
            })
    }

    /// Whether the words of the part `at` start and end with a space of the line it is in: those of an inline element
    /// (never an inline block's, whose own lines they end), where such spaces collapse.
    fn spaces_round(&self, at: usize, white_space: Option<WhiteSpace>) -> [bool; 2] {
        let tag = &*self.tree.node(self.parts[at].node).tag;
        let inline = match self.styles[at].display {
            Some(display) => display == Display::Inline,
            None => inline_tag(tag) && !atomic_tag(tag),
        };
        if !inline || matches!(white_space, Some(WhiteSpace::Pre | WhiteSpace::PreWrap)) {
            return [false; 2];
        }
        let kids = &self.parts[at].kids;
        let space = |kid: Option<&Kid>, at: fn(&str) -> Option<char>| matches!(kid, Some(Kid::Text(text)) if at(text).is_some_and(|c| c == ' ' || c == '\n'));
        [
            space(kids.first(), |text| text.chars().next()),
            space(kids.last(), |text| text.chars().next_back()),
        ]
    }

    /// Whether the animations of the element `node`, if it has any, change nothing but its colour, once each: what a
    /// span in a line can show without a box of its own (a diff's inks, coming from their line's). Nor but how faint it is,
    /// where it holds `words` alone: theirs is their ink's (a reply's words, each coming in after the one before).
    fn inks_alone(&self, node: u32, extra: &value::Extra, words: bool) -> bool {
        (extra.animations.iter().flatten()).all(|animation| {
            !extra
                .animation_count
                .unwrap_or(animation.count)
                .is_infinite()
                && resolve::keyframes(&self.tree, node, &animation.name, &self.media).is_some_and(
                    |frames| {
                        frames.iter().all(|(_, css)| {
                            let mut colour = Css {
                                colour: css.colour,
                                opacity: css.opacity.filter(|_| words),
                                ..Css::default()
                            };
                            // A filter nothing here draws, in a box of its own or not (`blur`), and `filter: none`.
                            if words && css.unread.iter().all(|css| css.starts_with("filter:")) {
                                colour.unread.clone_from(&css.unread);
                            }
                            let whole = |by: Option<f32>| by.filter(|by| *by == 1.);
                            colour.extra.brightness = whole(css.extra.brightness);
                            colour.extra.saturation = whole(css.extra.saturation);
                            *css == colour
                        })
                    },
                )
        })
    }

    /// Where the part `at` leads, if it is a link: an `<a>`'s `href`, which its host says to assistive technology
    /// as a browser's link says its address.
    fn href(&self, at: usize) -> Option<SharedString> {
        let node = self.tree.node(self.parts[at].node);
        (&*node.tag == "a")
            .then(|| node.attr("href").cloned())
            .flatten()
    }

    /// Whether the part `at` sits in a line of its parent's, as a span or a box: inline by its `display` or, with
    /// none, by its tag, and not placed absolutely.
    fn in_line(&self, at: usize) -> bool {
        let style = &self.styles[at];
        style.position != Some(gpui_kit::Position::Absolute)
            && match style.display {
                Some(Display::Contents) => false,
                Some(display) => display.inline(),
                None => inline_tag(&self.tree.node(self.parts[at].node).tag),
            }
    }

    /// What `kids` say, in the document's order, as `textContent` reads them: words, and the elements that say theirs.
    /// What isn't drawn (`display: none`) says its words all the same; what stands in its parent's place (`display:
    /// contents`) says them there.
    fn says(&self, kids: &[Kid], out: &mut Vec<crate::observe::Says>) {
        use crate::observe::Says;
        for kid in kids {
            match kid {
                Kid::Text(text) => out.push(Says::Words(text.clone())),
                Kid::Part(kid) => match self.styles[*kid].display {
                    Some(Display::None | Display::Contents) => {
                        self.says(&self.parts[*kid].kids, out)
                    }
                    _ => out.push(Says::Element(place_of(&self.tree, self.parts[*kid].node))),
                },
                Kid::Any { slot, .. } => out.push(Says::Slot(place_of(&self.tree, *slot))),
            }
        }
    }

    /// What the words of the part `at` are found by from one frame to the next, and the element they are of: nothing
    /// where they can't be selected.
    fn picks(&self, at: usize, run: Run) -> Option<(ElementId, Stand)> {
        if run.selects == Some(false) || crate::text::selection::within().is_none() {
            return None;
        }
        Some((self.parts[at].key()?, self.stands(at, true)?))
    }

    fn title(&self, at: usize) -> Option<&SharedString> {
        self.tree.node(self.parts[at].node).attr("title")
    }

    /// `element`, what is drawn of the part `at`, with the words of its `title`.
    fn titled(&self, at: usize, element: AnyElement) -> AnyElement {
        match self.title(at) {
            Some(title) => Titled::of(element, self.parts[at].key(), title),
            None => element,
        }
    }

    /// The part `at` as its words stand in it, where they can be selected.
    fn stands(&self, at: usize, picks: bool) -> Option<Stand> {
        picks.then(|| Stand {
            tree: self.tree.clone(),
            node: self.parts[at].node,
        })
    }

    /// What is drawn of a part that isn't: nothing. Where the page is read it is on it all the same, with its words, as
    /// a box of no size that takes no room.
    fn nothing(&mut self) -> AnyElement {
        let mut unshown = std::mem::take(&mut self.spans).into_iter();
        let Some(first) = unshown.next() else {
            return div().hidden().into_any_element();
        };
        let said = crate::observe::DomSaid {
            tag: first.tag,
            classes: first.classes,
            attrs: first.attrs,
            text: first.text,
            says: first.says,
            place: first.place,
            within: self.within,
            spans: unshown.collect(),
            ..Default::default()
        };
        crate::observe::dom_element(div().absolute().size_0().into_any_element(), said)
    }

    /// Records the part `at`, which isn't drawn, and what is in it, with the element around it: a query finds them by
    /// their words still.
    fn unshown(&mut self, at: usize) {
        let part = &self.parts[at];
        let node = self.tree.node(part.node);
        let mut says = Vec::new();
        self.says(&part.kids, &mut says);
        let inside: Vec<usize> = (part.kids.iter())
            .filter_map(|kid| match kid {
                Kid::Part(kid) => Some(*kid),
                _ => None,
            })
            .collect();
        let span = crate::observe::DomSpan {
            place: place_of(&self.tree, part.node),
            says,
            tag: node.tag.clone(),
            classes: (node.classes.iter())
                .map(|(_, class)| SharedString::from(*class))
                .collect(),
            attrs: node.attrs.clone(),
            text: own_text(&part.kids),
            parent: None,
            hidden: true,
        };
        self.spans.push(span);
        for kid in inside {
            self.unshown(kid);
        }
    }

    /// The part `at`, a span, as pieces of its block's run.
    fn span(
        &mut self,
        at: usize,
        inherited: Type,
        pieces: &mut Vec<Piece>,
        parent: Option<usize>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let css = self.styles[at].clone();
        let this = self.spans.len();
        if crate::observe::READS {
            let node = self.tree.node(self.parts[at].node);
            let mut says = Vec::new();
            self.says(&self.parts[at].kids, &mut says);
            let span = crate::observe::DomSpan {
                place: place_of(&self.tree, self.parts[at].node),
                says,
                tag: node.tag.clone(),
                classes: node
                    .classes
                    .iter()
                    .map(|(_, class)| SharedString::from(*class))
                    .collect(),
                attrs: node.attrs.clone(),
                text: own_text(&self.parts[at].kids),
                parent,
                hidden: false,
            };
            self.spans.push(span);
        }
        if &*self.tree.node(self.parts[at].node).tag == "br" {
            pieces.push(Piece::Break);
            return;
        }
        let own = self.passed_to(at, inherited).under(&css);
        let picks = crate::text::selection::within().is_some() && own.run.selects != Some(false);
        let mut css = own.underlining(css);
        let any = |all: usize| all > 0;
        let eases = !css.extra.awaited.is_empty()
            || any(css.extra.transitions.as_ref().map_or(0, Vec::len))
            || any(css.extra.animations.as_ref().map_or(0, Vec::len));
        let look = eases.then(|| {
            let key = self.parts[at].key();
            self.look(self.parts[at].node, key, &css, own.font, false, window, cx)
        });
        if let Some(look) = &look {
            css = inked(css, look);
            if css.opacity.unwrap_or(1.) != look.opacity {
                let mut now = (*css).clone();
                now.opacity = Some(look.opacity);
                css = Rc::new(now);
            }
        }
        let mut span = css.apply_text(css.apply_box(Span::new(), own.font), own.font);
        if css.decoration_clone == Some(true) {
            span = span.decoration_cloned();
        }
        if let Some(align) = css.vertical_align {
            span = span.vertical_align(align.of(own.font, own.line.px(own.font)));
        }
        if let Some(white_space) = css.white_space {
            span = span.white_space(white_space);
        }
        if let Some(word_break) = css.word_break {
            span = span.word_break(word_break);
        }
        let kids = std::mem::take(&mut self.parts[at].kids);
        // A link's host, filling its box, named by its words where it has no name of its own.
        let href = self.href(at);
        let mut named = false;
        if let Host::Stateful(host) = std::mem::replace(&mut self.parts[at].host, Host::Plain) {
            // A link or a button is read by its own name, so its words aren't read with those around it too.
            named = matches!(
                self.tree.node(self.parts[at].node).tag.as_ref(),
                "a" | "button"
            );
            let part = &mut self.parts[at];
            let host = match part.followed.take() {
                Some(followed) => follow_pointer(host, followed),
                None => host,
            };
            let words: String = (kids.iter())
                .filter_map(|kid| match kid {
                    Kid::Text(text) => Some(own.words(text).to_string()),
                    _ => None,
                })
                .collect();
            // Named by its words only where nothing else named it: a button's or a link's own label comes first.
            let mut host = host.size_full();
            if host.interactivity().given_label().is_none() {
                host = host.aria_label(words.trim().to_owned());
            }
            if let Some(href) = href {
                host = host.aria_url(href);
            }
            let node = self.tree.node(part.node);
            if let Some(look) = &look {
                crate::observe::say(crate::observe::Said {
                    color: look.colour,
                    attrs: node.attrs.clone(),
                    part: part_name(&self.tree, part.node),
                    moves: Some(crate::observe::Moves {
                        scripted: part.scripted,
                        ..look.moves()
                    }),
                    ..Default::default()
                });
            }
            let host = match (part.finish.take(), part.observed) {
                (Some(finish), _) => finish(host),
                (None, true) => host.observe().into_any_element(),
                (None, false) => host.into_any_element(),
            };
            span = span.host(self.titled(at, host));
            if look.is_some() {
                crate::observe::unsay();
            }
        } else if crate::observe::reads()
            && self.parts[at].sampled.is_none()
            && let Some(look) = look.filter(|look| look.ran)
            && let Some(name) = part_name(&self.tree, self.parts[at].node)
        {
            // Sampled as the web's motion capture samples the span, over its box.
            let kept = self.parts[at].kept();
            span = span.host(crate::observe::styled_part(
                div().size_full().opacity(look.opacity).into_any_element(),
                name,
                kept,
                None,
                look.colour,
                None,
                look.moves(),
            ));
        }
        if let (true, Some((name, kept))) = (crate::observe::reads(), self.parts[at].sampled) {
            span = span.host(crate::observe::styled_part(
                div().size_full().into_any_element(),
                name,
                Some(kept),
                None,
                css.colour,
                None,
                crate::observe::Moves {
                    ran: true,
                    ..Default::default()
                },
            ));
        }
        if !span.has_host() && titled::shows(self.title(at)) {
            span = span.host(self.titled(at, div().size_full().into_any_element()));
        }
        span.standing = self.stands(at, picks);
        span.unsaid = named || self.unsaid(at);
        pieces.push(Piece::Open(Box::new(span)));
        let [before, after] = self.pseudos[at].clone();
        if let Some(css) = before {
            pseudo_span(&css, own, pieces);
        }
        for kid in kids {
            match kid {
                Kid::Text(text) => pieces.push(Piece::Text(own.words(&text))),
                Kid::Part(kid) if self.is_span(kid) => {
                    self.span(kid, own, pieces, Some(this), window, cx)
                }
                // A box in the span's line: set among its words, in the line the words are in.
                Kid::Part(kid) => {
                    let align = self.styles[kid].vertical_align;
                    let capped = capped(&self.styles[kid]);
                    let stands = self.stands(kid, picks);
                    if let Some(element) = self.emit(kid, own, window, cx) {
                        let mut atom = Atom::new(element).capped(capped);
                        if let Some(align) = align {
                            atom = atom.vertical_align(align.of(own.font, own.line.px(own.font)));
                        }
                        atom.standing = stands;
                        pieces.push(Piece::Atom(atom));
                    }
                }
                Kid::Any {
                    element,
                    slot,
                    named,
                    focus,
                    pointer,
                    ..
                } => {
                    let above = Rc::new(Above {
                        tree: self.tree.clone(),
                        slot,
                        under: false,
                        inherited: own,
                        named,
                        made: Cell::new(0),
                    });
                    let scoped = Scoped {
                        hears: None,
                        above: Some(above),
                        focus,
                        pointer,
                        child: element,
                    };
                    pieces.push(Piece::Atom(Atom::new(scoped.into_any_element())));
                }
            }
        }
        if let Some(css) = after {
            pseudo_span(&css, own, pieces);
        }
        pieces.push(Piece::Close);
    }

    /// The colour the words of `node`'s element inherit: the nearest element's above it that says one, or the window's
    /// where none does.
    fn inherited_ink(&self, node: u32, window: &Window) -> Hsla {
        let mut above = Some(node);
        while let Some(own) = above {
            let part = self.parts.iter().position(|part| part.node == own);
            if let Some(colour) = part.and_then(|part| self.styles[part].colour) {
                return colour;
            }
            above = self.tree.node(own).parent;
        }
        window.text_style().color
    }

    /// `1ch` of the part `at`, whose font size is `size`: the advance of "0" in its font, the first of the families
    /// it or the nearest part above it names, at the weight and the slant they say, and what the window has where
    /// none does. Half an em where the font has no "0".
    fn zero(&self, at: usize, size: f32, window: &Window) -> f32 {
        let mut font = window.text_style().font();
        let (mut family, mut weight, mut italic) = (false, false, false);
        let mut node = Some(self.parts[at].node);
        while let Some(own) = node {
            let Some(part) = self.parts.iter().position(|part| part.node == own) else {
                break;
            };
            let css = &self.styles[part];
            if let (false, Some([first, rest @ ..])) = (family, css.fonts.as_deref()) {
                font.family = first.clone();
                font.fallbacks = Some(gpui_kit::FontFallbacks::from_fonts(
                    rest.iter().map(ToString::to_string).collect(),
                ));
                family = true;
            }
            if let (false, Some(own)) = (weight, css.weight) {
                font.weight = gpui_kit::FontWeight(own);
                weight = true;
            }
            if let (false, Some(own)) = (italic, css.italic) {
                font.style = match own {
                    true => gpui_kit::FontStyle::Italic,
                    false => gpui_kit::FontStyle::Normal,
                };
                italic = true;
            }
            node = self.tree.node(own).parent;
        }
        let system = window.text_system();
        system
            .ch_advance(system.resolve_font(&font), px(size))
            .map_or(size / 2., f32::from)
    }

    /// Whether the part `at` says `aria-hidden`: it is drawn, and a screen reader hears nothing of it.
    fn unsaid(&self, at: usize) -> bool {
        let node = self.tree.node(self.parts[at].node);
        node.attr("aria-hidden")
            .is_some_and(|hidden| hidden == "true")
    }

    /// Makes GPUI's element of the part `at` and everything under it; `None` where it is `display: none`.
    fn emit(
        &mut self,
        at: usize,
        inherited: Type,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let unsaid = self.unsaid(at);
        let drawn = self.drawn(at, inherited, window, cx)?;
        Some(match unsaid {
            true => Unsaid::new(drawn).into_any_element(),
            false => drawn,
        })
    }

    /// [`Build::emit`], said or not.
    fn drawn(
        &mut self,
        at: usize,
        inherited: Type,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let mut css = self.styles[at].clone();
        if css.display == Some(Display::None) {
            if crate::observe::READS {
                self.unshown(at);
            }
            return None;
        }
        if css.counts_zeros() {
            let zero = self.zero(at, css.font_px(inherited.font), window);
            let mut settled = (*css).clone();
            settled.settle_zeros(zero);
            css = Rc::new(settled);
        }
        let own = self.passed_to(at, inherited).under(&css);
        let font = own.font;
        css = own.underlining(css);
        if css.counts_lines() {
            let mut settled = (*css).clone();
            settled.settle(own.line.px(font));
            css = Rc::new(settled);
        }
        let key = self.parts[at].key();
        let look = self.look(self.parts[at].node, key, &css, font, true, window, cx);
        if css.decoration_colour.flatten() != look.decoration {
            css = inked(css, &look);
        }

        // What it holds, in order: `::before`, its children, `::after`. In a block, what sits in a line gathers
        // into a run, until something that doesn't ends it.
        let [before, after] = self.pseudos[at].clone();
        // Each pseudo-element's look, eased and animated as the part's own is, and the name the web's motion capture
        // samples it by, from the frame its first animation starts: its part's first class, then `::before` or
        // `::after`.
        let host_class = self
            .tree
            .node(self.parts[at].node)
            .classes
            .first()
            .map(|(_, class)| *class);
        let pseudo_key = self.parts[at].key();
        let mut ease_pseudo =
            |css: &Option<Rc<Css>>, which: &'static str| -> Option<(Look, Option<&'static str>)> {
                let css = css.as_ref()?;
                let key = pseudo_key.clone().map(|key| ElementId::from((key, which)));
                let look = self.look(
                    self.parts[at].node,
                    key.clone(),
                    css,
                    css.font_px(font),
                    true,
                    window,
                    cx,
                );
                let moves = !css
                    .extra
                    .transitions
                    .as_deref()
                    .unwrap_or_default()
                    .is_empty()
                    || !css
                        .extra
                        .animations
                        .as_deref()
                        .unwrap_or_default()
                        .is_empty();
                let moved = key.filter(|_| moves).is_some_and(|key| {
                    let seen =
                        window.use_keyed_state(ElementId::from((key, "moved")), cx, |_, _| false);
                    if look.ran && !*seen.read(cx) {
                        seen.update(cx, |seen, _| *seen = true);
                    }
                    *seen.read(cx)
                });
                let name = host_class
                    .filter(|_| moved)
                    .map(|class| crate::observe::intern(format!("{class}::{which}")));
                Some((look, name))
            };
        let eased = [ease_pseudo(&before, "before"), ease_pseudo(&after, "after")];
        let kids = std::mem::take(&mut self.parts[at].kids);
        // Its own words, as Testing Library's `getNodeText` reads them, all it says, and where its spans start.
        let (text, says) = match crate::observe::READS {
            true => {
                let mut says = Vec::new();
                self.says(&kids, &mut says);
                (own_text(&kids), says)
            }
            false => Default::default(),
        };
        // An inline block that is all a block holds, before and after it nothing.
        let alone = !flow_of(&css) && kids.len() == 1 && before.is_none() && after.is_none();
        let words_alone = !kids.is_empty() && kids.iter().all(|kid| matches!(kid, Kid::Text(_)));
        let spans_from = self.spans.len();
        let flow = flow_of(&css);
        // `align-items: safe center` and, in a grid, `justify-items: safe center`: which of its items' margins centre
        // them. A column's cross axis runs across.
        let column = matches!(css.display, Some(Display::Flex | Display::InlineFlex))
            && matches!(
                css.flex_direction,
                Some(gpui_kit::FlexDirection::Column | gpui_kit::FlexDirection::ColumnReverse)
            );
        let safe_down = flow
            && css.extra.safe_align == Some(true)
            && css.align_items == Some(super::Align::Center);
        let down_sides = if column { [3, 1] } else { [0, 2] };
        let safe_across = matches!(css.display, Some(Display::Grid | Display::InlineGrid))
            && css.extra.safe_justify == Some(true)
            && css.justify_items == Some(super::Align::Center);
        let mut held: Vec<AnyElement> = Vec::with_capacity(kids.len() + 3);
        // Whether something in it sticks, which stays within it.
        let mut stuck = [&before, &after]
            .into_iter()
            .flatten()
            .any(|css| sticks(css));
        let mut run: Vec<Piece> = Vec::new();
        let clips = css
            .overflows()
            .is_some_and(|(x, _)| x != gpui_kit::Overflow::Visible);
        let block = Run {
            ellipsis: clips && css.ellipsis == Some(true),
            clamp: css
                .line_clamp
                .filter(|_| clips && css.display == Some(Display::WebkitBox)),
            ..own.run
        };
        // Where its words are in the document, where they can be selected: its runs numbered.
        let picks = self.picks(at, own.run);
        let runs = Cell::new(0);
        let picked = || {
            let (key, of) = picks.clone()?;
            let run = runs.replace(runs.get() + 1);
            let key = ElementId::from((key, SharedString::from(format!("run-{run}"))));
            Some((key, of))
        };
        let end_run = |run: &mut Vec<Piece>, held: &mut Vec<AnyElement>| {
            if !run.is_empty() {
                held.push(inline_run(std::mem::take(run), block, picked()));
            }
        };
        let place = |element: AnyElement,
                     inline: Option<&Css>,
                     standing: Option<Stand>,
                     run: &mut Vec<Piece>,
                     held: &mut Vec<AnyElement>| {
            match inline {
                Some(css) if !flow => {
                    let mut atom = Atom::new(element);
                    if css.display.is_some() {
                        atom = atom.capped(capped(css));
                    }
                    if let Some(align) = css.vertical_align {
                        atom = atom.vertical_align(align.of(font, own.line.px(font)));
                    }
                    atom.standing = standing;
                    run.push(Piece::Atom(atom));
                }
                _ => {
                    end_run(run, held);
                    held.push(element);
                }
            }
        };
        let nothing = Css::default();
        let scale = window.scale_factor();
        let pseudo = |css: Option<Rc<Css>>,
                      eased: Option<(Look, Option<&'static str>)>,
                      run: &mut Vec<Piece>,
                      held: &mut Vec<AnyElement>| {
            let Some(css) = css else {
                return;
            };
            let font = css.font_px(font);
            let (look, name) = eased.unwrap_or_else(|| (Look::of(&css, font), None));
            let text = match &css.extra.content {
                Some(Some(text)) if !text.is_empty() => Some(own.words(text)),
                _ => None,
            };
            let inline = css.display.is_none_or(Display::inline)
                && css.position != Some(gpui_kit::Position::Absolute);
            if !flow && words_of(&css).is_some() {
                return pseudo_span(&css, own, run);
            }
            // What loops is moved by the scene, its light drawn by its component.
            let layers = layers_of(&css, &look, font, scale)
                .filter(|_| !css.extra.loops() && !css.extra.filled);
            // The shadows inside it go over its gradients, as the web paints them: here the gradients are a child, over
            // all that its own box paints.
            let mut look = look;
            let within = (layers.is_some().then_some(&mut look.shadows))
                .and_then(Option::as_mut)
                .map(|shadows| shadows.0.extract_if(.., |shadow| shadow.inset).collect())
                .filter(|within: &Vec<_>| !within.is_empty())
                .map(|within| {
                    let rounded = Css {
                        radius: css.radius,
                        ..Css::default()
                    };
                    let mut over = rounded.apply_box(div().absolute().inset_0(), font);
                    over.style().box_shadow = Some(value::back_to_front(&within));
                    over
                });
            let dress = Dress {
                css: &css,
                look: &look,
                font,
                refine: None,
                held: (layers.into_iter().map(IntoElement::into_any_element))
                    .chain(within.into_iter().map(IntoElement::into_any_element))
                    .chain(text.into_iter().map(IntoElement::into_any_element))
                    .collect(),
            };
            // Behind what the element holds, which hears the pointer itself.
            let behind = css.extra.z_index.flatten().is_some_and(|level| level < 0);
            let host = dress.heard(div());
            let (part, held_in) = dress.style(match behind {
                true => host.pointer_events(false),
                false => host,
            });
            let element = part.children(held_in).into_any_element();
            let element = match name {
                Some(name) => crate::observe::pseudo_part(
                    element,
                    name,
                    look.background,
                    look.moves(),
                    css.extra.loops(),
                ),
                None => element,
            };
            let element = placed(element, &css, &look);
            let element = match sticks(&css) {
                true => Stacked {
                    child: Sticky::new(element, &css, font, false).into_any_element(),
                    level: OVER,
                }
                .into_any_element(),
                false => element,
            };
            place(element, inline.then_some(&*css), None, run, held);
        };
        let [eased_before, eased_after] = eased;
        pseudo(before, eased_before, &mut run, &mut held);
        // Its children, each with what it inherits where it is: from this part, or from a child of it that is
        // `display: contents`, whose own children stand in its place.
        let mut queue: VecDeque<(Kid, Type)> = kids.into_iter().map(|kid| (kid, own)).collect();
        while let Some((kid, own)) = queue.pop_front() {
            match kid {
                Kid::Text(text) => {
                    let text = own.words(&text);
                    if flow {
                        // An anonymous item, whose spaces at its ends go as at a line's ends.
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            let words = SharedString::from(trimmed.to_owned());
                            held.push(match picked() {
                                None => words.into_any_element(),
                                place => inline_run(vec![Piece::Text(words)], own.run, place),
                            });
                        }
                    } else {
                        run.push(Piece::Text(text));
                    }
                }
                Kid::Part(kid) => {
                    // An item placed by the name of one of its grid's areas, at that area's lines.
                    if let Some(name) = self.styles[kid].extra.area.clone()
                        && let Some((row, column)) = css.area(&name)
                    {
                        let mut placed = (*self.styles[kid]).clone();
                        (placed.extra.row, placed.extra.column) = (Some(row), Some(column));
                        self.styles[kid] = Rc::new(placed);
                    }
                    // `safe center`: an item centred by `auto` margins, which take only what room there is, so one
                    // that overflows starts at its container's edge.
                    if (safe_down || safe_across)
                        && self.styles[kid].position != Some(gpui_kit::Position::Absolute)
                    {
                        let mut placed = (*self.styles[kid]).clone();
                        let none = |margin: Option<Len>| matches!(margin, None | Some(Len::Px(0.)));
                        for (safe, sides, justify) in
                            [(safe_down, down_sides, false), (safe_across, [3, 1], true)]
                        {
                            let own = match justify {
                                true => &mut placed.justify_self,
                                false => &mut placed.align_self,
                            };
                            if safe
                                && own.is_none()
                                && sides.iter().all(|&side| none(placed.margin[side]))
                            {
                                *own = Some(super::Align::Start);
                                for side in sides {
                                    placed.margin[side] = Some(Len::Auto);
                                }
                            }
                        }
                        self.styles[kid] = Rc::new(placed);
                    }
                    // A button that is a block is still only as wide as what it holds, where no width is said: a
                    // browser sizes it to fit its content, and `margin: 0 auto` then centres it.
                    if !flow
                        && &*self.tree.node(self.parts[kid].node).tag == "button"
                        && matches!(
                            self.styles[kid].display,
                            Some(Display::Block | Display::Flex | Display::Grid)
                        )
                        && self.styles[kid].width.is_none()
                        && self.styles[kid].justify_self.is_none()
                        && self.styles[kid].position != Some(gpui_kit::Position::Absolute)
                    {
                        let mut placed = (*self.styles[kid]).clone();
                        placed.justify_self = Some(super::Align::Start);
                        self.styles[kid] = Rc::new(placed);
                    }
                    // It is laid out as a block as wide as what it holds, in the room there is, which is the line it
                    // would have alone: a box in a line is measured before the line's width is known, so its words
                    // wouldn't have the height they wrap to (TaskLaunch's `.words` in its title).
                    if alone && fits_alone(&self.styles[kid], own.run.align) {
                        let mut placed = (*self.styles[kid]).clone();
                        placed.display = Some(Display::Block);
                        placed.width = placed.width.or(Some(Len::FitContent));
                        self.styles[kid] = Rc::new(placed);
                    }
                    let style = self.styles[kid].clone();
                    if style.display == Some(Display::Contents) {
                        let own = own.under(&style);
                        for inner in std::mem::take(&mut self.parts[kid].kids).into_iter().rev() {
                            queue.push_front((inner, own));
                        }
                        continue;
                    }
                    if !flow && self.is_span(kid) {
                        self.span(kid, own, &mut run, None, window, cx);
                        continue;
                    }
                    let inline = style.position != Some(gpui_kit::Position::Absolute)
                        && match style.display {
                            Some(display) => display.inline(),
                            None => inline_tag(&self.tree.node(self.parts[kid].node).tag),
                        };
                    // Drawn as a box since something in it moves, an inline element's words are still the line's: a space
                    // at their ends is too, and a box would drop it.
                    let [before, after] = match inline && !flow {
                        true => self.spaces_round(kid, own.under(&style).run.white_space),
                        false => [false; 2],
                    };
                    if sticks(&style) {
                        match cell_tag(&self.tree.node(self.parts[kid].node).tag) {
                            true => self.cell_sticks = true,
                            false => stuck = true,
                        }
                    }
                    let stands = self.stands(kid, picks.is_some());
                    if let Some(element) = self.emit(kid, own, window, cx) {
                        let space = || Piece::Text(" ".into());
                        run.extend(before.then(space));
                        place(
                            element,
                            inline.then_some(&*style),
                            stands,
                            &mut run,
                            &mut held,
                        );
                        run.extend(after.then(space));
                    }
                }
                Kid::Any {
                    element,
                    inline,
                    slot,
                    named,
                    focus,
                    pointer,
                } => {
                    let above = Rc::new(Above {
                        tree: self.tree.clone(),
                        slot,
                        under: false,
                        inherited: own,
                        named,
                        made: Cell::new(0),
                    });
                    let scoped = Scoped {
                        hears: None,
                        above: Some(above),
                        focus,
                        pointer,
                        child: element,
                    };
                    place(
                        scoped.into_any_element(),
                        inline.then_some(&nothing),
                        (picks.is_some()).then(|| Stand {
                            tree: self.tree.clone(),
                            node: slot,
                        }),
                        &mut run,
                        &mut held,
                    );
                }
            }
        }
        pseudo(after, eased_after, &mut run, &mut held);
        end_run(&mut run, &mut held);

        // A button's words stand in the middle of it, however tall it is made, as a browser stands them.
        let tall = [css.height, css.min_height]
            .iter()
            .any(|height| height.is_some_and(|height| height != Len::Auto));
        let css = match !flow
            && tall
            && words_alone
            && &*self.tree.node(self.parts[at].node).tag == "button"
        {
            true => {
                let inside = div().children(held.drain(..)).into_any_element();
                held.push(inside);
                let mut centred = (*css).clone();
                centred.display = Some(match css.display.is_none_or(Display::inline) {
                    true => Display::InlineFlex,
                    false => Display::Flex,
                });
                centred.flex_direction = Some(gpui_kit::FlexDirection::Column);
                centred.justify_content = Some(super::Align::Center);
                Rc::new(centred)
            }
            false => css,
        };

        // `writing-mode: vertical-rl`: what it holds is laid out as it lays it out across the page, in a box of
        // its own, and turned ([`Turned`]); its lines as long as its height leaves them, where it has one in px.
        if css.extra.vertical == Some(true) {
            let px_of = |len: Option<Len>| len.and_then(|len| len.px(font));
            let inline = px_of(css.height).map(|height| {
                let around = |side: usize| {
                    px_of(css.padding[side]).unwrap_or(0.) + css.border[side].unwrap_or(0.)
                };
                (height - around(0) - around(2)).max(0.)
            });
            let inner = css.apply_container(div(), font).children(held.drain(..));
            held.push(Turned::new(inner, inline).into_any_element());
        }

        // `::marker`, outside the item, on its first line ([`Marker`]).
        if css.display == Some(Display::ListItem)
            && let Some(marker) = own.list.and_then(|list| {
                let node = self.parts[at].node;
                let ordinal = self.tree.ordinal(node);
                let padding =
                    |side: usize| css.padding[side].and_then(|len| len.px(font)).unwrap_or(0.);
                let vars = &self.tree.node(node).vars;
                let (own, _) =
                    resolve::resolve(&self.tree, node, Some("marker"), vars, &self.media, false);
                Marker::new(list, ordinal, (padding(3), padding(0)), own.colour)
            })
        {
            held.insert(0, marker.into_any_element());
        }

        let scrolls = css.overflows().is_some_and(|(x, y)| {
            x == gpui_kit::Overflow::Scroll || y == gpui_kit::Overflow::Scroll
        });
        let cuts = css
            .overflows()
            .is_some_and(|ways| ways != (gpui_kit::Overflow::Visible, gpui_kit::Overflow::Visible));
        // What is drawn of a box that scrolls itself, under and over what it holds, stays still as that scrolls.
        let (mut under, mut over) = (Vec::new(), Vec::new());

        // `background-image`: its gradients, under everything it holds.
        let layers = layers_of(&css, &look, font, window.scale_factor());
        let filling = css.extra.filled && layers.is_some();
        let layers = match layers {
            Some(layers) if !filling => {
                match scrolls {
                    true => under.push(layers.into_any_element()),
                    false => held.insert(0, layers.into_any_element()),
                }
                None
            }
            layers => layers.map(|layers| layers.layers),
        };

        // `filter: brightness()`: a wash over what it holds, in its corners.
        if look.dim > 0. {
            let corners = Css {
                radius: css.radius,
                ..Css::default()
            };
            let wash = corners.apply_box(div().absolute().inset_0(), font);
            let wash = wash.bg(gpui_kit::black().opacity(look.dim));
            match scrolls {
                true => over.push(wash.into_any_element()),
                false => held.push(wash.into_any_element()),
            }
        }

        // `outline`: base.css's focus ring, or the module's own, round its corners.
        if let Some((width, Some(ink))) = css.extra.outline
            && width > 0.
            // What holds the control that has the focus says so to the rules that ask, and shows no ring of its own.
            && !(self.parts[at].holding
                && (self.tree.node(self.parts[at].node).states).has(State::FocusVisible))
        {
            let width = snapped(width, window.scale_factor());
            // Its offset is a whole number of the screen's pixels too.
            let offset = css.extra.outline_offset.unwrap_or(0.);
            let offset = match offset {
                0. => 0.,
                offset => snapped(offset.abs(), window.scale_factor()).copysign(offset),
            };
            // Its corners as they are drawn, each its own: the consumer's, where it sets them.
            let part_at = at;
            let refined = |at: usize| {
                let set = &self.parts[part_at].refine.as_ref()?.corner_radii;
                match [
                    set.top_left,
                    set.top_right,
                    set.bottom_right,
                    set.bottom_left,
                ][at]?
                {
                    gpui_kit::AbsoluteLength::Pixels(radius) => Some(f32::from(radius)),
                    gpui_kit::AbsoluteLength::Rems(_) => None,
                }
            };
            // A square corner stays square, however far out the ring is.
            let corner = |at: usize| {
                let radius = refined(at).or_else(|| css.radius[at].and_then(|len| len.px(font)));
                match radius.unwrap_or(0.) {
                    0. => px(0.),
                    radius => px((radius + offset + width).max(0.)),
                }
            };
            let mut ring = outline(0., offset, width, ink)
                .rounded_tl(corner(0))
                .rounded_tr(corner(1))
                .rounded_br(corner(2))
                .rounded_bl(corner(3));
            ring.style().border_style = css.extra.outline_line;
            // Round a corner that is a share of its box, the same share of the ring's: a circle's ring is a circle.
            let share = |at: usize| match css.radius[at] {
                Some(Len::Percent(share)) if refined(at).is_none() => Some(Some(share)),
                _ => None,
            };
            let shares = &mut ring.style().corner_shares;
            (shares.top_left, shares.top_right) = (share(0), share(1));
            (shares.bottom_right, shares.bottom_left) = (share(2), share(3));
            // Nor of what holds the box: a ring at its edge isn't scrolled to.
            let ring = round_what_holds_it(ring, offset + width);
            // An outline is none of what the box holds: one that cuts or scrolls what it holds still shows it whole.
            match cuts {
                true => over.push(ring.into_any_element()),
                false => held.push(ring.into_any_element()),
            }
        }

        let part = &mut self.parts[at];
        // A container says its size as it is drawn, for its queries: where it isn't what they went by, the frame is drawn
        // again before it is shown, or the next is where it only stepped. Its content box, as CSS measures it, which is its padding box (where what is placed absolutely is laid out) less its padding.
        if let Some(measured) = part.measured.take() {
            let padding =
                |side: usize| css.padding[side].and_then(|len| len.px(font)).unwrap_or(0.);
            let (across, down) = (padding(1) + padding(3), padding(0) + padding(2));
            // Its queries, and shares of it, go by its height only where that is contained too: one that grows with what it
            // holds is as it was to them.
            let block = css.extra.container_block == Some(true);
            let classes = self.tree.node(part.node).classes.clone();
            held.push(
                canvas_again(
                    move |bounds, window, cx| {
                        let size = content_box(
                            (f32::from(bounds.size.width), f32::from(bounds.size.height)),
                            (across, down),
                        );
                        let was = measured.read(cx);
                        let had = was.size.get();
                        // To what it holds, as its queries go by it.
                        let to_them = |(across, down): (f32, f32)| {
                            let size = (across, if block { down } else { had.1 });
                            let mut hasher = DefaultHasher::new();
                            resolve::as_container(&classes, size, &mut hasher);
                            hasher.finish()
                        };
                        let stands = had == size || to_them(had) == to_them(size);
                        if stands && was.known {
                            was.size.set(size);
                            return;
                        }
                        let steps = was.known && is_a_step(had.0, size.0);
                        measured.update(cx, |was, _| {
                            was.size.set(size);
                            was.known = true;
                        });
                        CONTAINERS.with_borrow_mut(|all| all.insert(classes.clone(), size));
                        match (stands, steps) {
                            (true, _) => {}
                            (_, true) => window.refresh(),
                            (_, false) => window.refresh_before_shown(),
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0()
                .into_any_element(),
            );
        }
        // Under its gradients, its colour and what it casts: drawn with them, so not by itself.
        let framed = (!under.is_empty() || !over.is_empty()).then(|| {
            let edges = Css {
                radius: css.radius,
                border: css.border,
                ..Css::default()
            };
            let frame = |held: Vec<AnyElement>| {
                let frame = edges.apply_box(div().relative().size_full(), font);
                frame.opacity(look.opacity).children(held)
            };
            let ground = (!under.is_empty()).then(|| {
                let mut ground = frame(std::mem::take(&mut under));
                ground.style().background = look.background.map(Into::into);
                let cast = look.shadows.iter().flat_map(|shadows| &shadows.0);
                let cast: Vec<_> = cast.filter(|shadow| !shadow.inset).cloned().collect();
                ground.style().box_shadow = Some(cast);
                ground.into_any_element()
            });
            (ground, frame(std::mem::take(&mut over)).into_any_element())
        });
        let bare = framed
            .as_ref()
            .is_some_and(|(ground, _)| ground.is_some())
            .then(|| {
                let mut bare = look.clone();
                // None at all would leave it the rule's own, over the gradients.
                bare.background = Some(gpui_kit::transparent_black());
                if let Some(shadows) = &mut bare.shadows {
                    shadows.0.retain(|shadow| shadow.inset);
                }
                bare
            });
        let dress = Dress {
            css: &css,
            look: bare.as_ref().unwrap_or(&look),
            font,
            refine: part.refine.take(),
            held,
        };
        let followed = part.followed.take();
        // Whether it is a node of the tree (it says so, or it is finished as a part with a role makes itself).
        // An icon a component draws is none: `<Icon className={s.chevron} />` is the `svg` itself.
        let icon = &*self.tree.node(part.node).tag == "svg";
        let observed =
            part.observed || part.finish.is_some() || matches!(part.host, Host::Styled(_)) && !icon;
        let host = std::mem::replace(&mut part.host, Host::Plain);
        // Where a link leads, which its host says.
        let href = {
            let node = self.tree.node(part.node);
            (&*node.tag == "a")
                .then(|| node.attr("href").cloned())
                .flatten()
        };
        // The web element it stands for, as a play's `querySelector` finds it.
        let dom = crate::observe::READS.then(|| {
            let node = self.tree.node(part.node);
            let place = place_of(&self.tree, part.node);
            let mut says = says;
            // What a component draws for it is its words.
            if matches!(host, Host::Styled(_)) {
                says.push(crate::observe::Says::Slot(place));
            }
            let word = |value: gpui_kit::Overflow| match value {
                gpui_kit::Overflow::Visible => "visible",
                gpui_kit::Overflow::Clip => "clip",
                gpui_kit::Overflow::Hidden => "hidden",
                gpui_kit::Overflow::Scroll => "auto",
            };
            let (across, down) = css
                .overflows()
                .unwrap_or((gpui_kit::Overflow::Visible, gpui_kit::Overflow::Visible));
            let overflow = match across == down {
                true => word(across).to_owned(),
                false => format!("{} {}", word(across), word(down)),
            };
            let padding = |side: usize| {
                let far = match css.padding[side] {
                    Some(Len::Px(far)) => far,
                    _ => 0.,
                };
                SharedString::from(format!("{far}px"))
            };
            crate::observe::DomSaid {
                place,
                within: self.within.filter(|_| at == 0),
                kept: part.kept(),
                says,
                tag: node.tag.clone(),
                classes: node
                    .classes
                    .iter()
                    .map(|(_, class)| SharedString::from(*class))
                    .collect(),
                attrs: node.attrs.clone(),
                text,
                spans: self.spans.split_off(spans_from),
                style: node.inline.clone(),
                over: self.pseudos[at].iter().flatten().any(|css| {
                    css.position == Some(gpui_kit::Position::Absolute)
                        && css.inset.iter().all(|len| matches!(len, Some(Len::Px(0.))))
                }),
                computed: vec![
                    (
                        "position".into(),
                        match css.position {
                            Some(gpui_kit::Position::Absolute) => "absolute",
                            _ if sticks(&css) => "sticky",
                            _ if css.extra.positioned == Some(true) => "relative",
                            _ => "static",
                        }
                        .into(),
                    ),
                    (
                        "text-align".into(),
                        match own.run.align.unwrap_or(TextAlign::Left) {
                            TextAlign::Left => "left",
                            TextAlign::Center => "center",
                            TextAlign::Right => "right",
                        }
                        .into(),
                    ),
                    (
                        "scroll-padding-top".into(),
                        format!("{}px", css.extra.scroll_padding[0].unwrap_or(0.)).into(),
                    ),
                    ("padding-top".into(), padding(0)),
                    ("padding-right".into(), padding(1)),
                    ("padding-bottom".into(), padding(2)),
                    ("padding-left".into(), padding(3)),
                    ("overflow".into(), overflow.into()),
                    ("opacity".into(), format!("{}", look.opacity).into()),
                    ("overflow-x".into(), word(across).into()),
                    ("overflow-y".into(), word(down).into()),
                    (
                        "text-overflow".into(),
                        match css.ellipsis {
                            Some(true) => "ellipsis",
                            _ => "clip",
                        }
                        .into(),
                    ),
                    (
                        "outline-style".into(),
                        match css.extra.outline {
                            Some((width, Some(_))) if width > 0. => "solid",
                            _ => "none",
                        }
                        .into(),
                    ),
                ],
            }
        });
        // A box that scrolls where nothing around it is named is known by its class and its place in the tree: with no
        // key it couldn't scroll at all.
        let key = part.key().or_else(|| {
            let name = scrolls
                .then(|| part_name(&self.tree, part.node))
                .flatten()?;
            Some(ElementId::from((name, part.node as usize)))
        });
        let element = match (host, followed, key) {
            // What the component draws of its own is under this element, as far as selectors read it.
            (Host::Styled(component), ..) => Scoped {
                pointer: None,
                above: Some(Rc::new(Above {
                    tree: self.tree.clone(),
                    slot: part.node,
                    under: true,
                    inherited: own,
                    named: (part.id.clone().map(|id| (id, 0))).or_else(|| part.under.clone()),
                    made: Cell::new(0),
                })),
                focus: None,
                hears: hears(&css),
                // Its states forced are the control's it draws too.
                child: match part.kept().map(crate::forced::on) {
                    Some(forced) if crate::observe::READS && forced.any() => {
                        crate::forced::stood(forced, component(dress))
                    }
                    _ => component(dress),
                },
            }
            .into_any_element(),
            (Host::Stateful(host), followed, _) => {
                let host = match followed {
                    Some(followed) => follow_pointer(host, followed),
                    None => host,
                };
                let host = match href {
                    Some(href) => host.aria_url(href),
                    None => host,
                };
                let said = crate::observe::Said {
                    background: look.background,
                    color: look.colour,
                    attrs: self.tree.node(part.node).attrs.clone(),
                    focus: None,
                    part: part_name(&self.tree, part.node),
                    // An animation that runs for ever loops, as the web's motion capture doesn't wait for it.
                    looped: look.looped(css.extra.loops()),
                    modal: false,
                    moves: Some(crate::observe::Moves {
                        scripted: part.scripted,
                        ..look.moves()
                    }),
                };
                let host = dress.on(host);
                crate::observe::say(said);
                let element = match (part.finish.take(), part.observed) {
                    (Some(finish), _) => finish(host),
                    (None, true) => host.observe().into_any_element(),
                    (None, false) => host.into_any_element(),
                };
                crate::observe::unsay();
                element
            }
            // What follows the pointer, or scrolls, keeps it by its key: GPUI keeps how far an element with an id
            // has scrolled, and moves it by the wheel.
            (host, followed, Some(key)) if followed.is_some() || scrolls => {
                let host = match host {
                    Host::Div(host) => host,
                    _ => div(),
                }
                .id(key);
                let host = match followed {
                    Some(followed) => follow_pointer(host, followed),
                    None => host,
                };
                dress.on(host).into_any_element()
            }
            (Host::Div(host), ..) => dress.on(host).into_any_element(),
            _ => dress.on(div()).into_any_element(),
        };
        let element = match framed {
            Some((under, over)) => Framed {
                child: element,
                under,
                over,
            }
            .into_any_element(),
            None => element,
        };
        // An element with no role of its own is sampled by its class, as the web's motion capture samples any element
        // that an animation or a transition of its own moves, or that is drawn elsewhere or faded.
        let moves = !css
            .extra
            .transitions
            .as_deref()
            .unwrap_or_default()
            .is_empty()
            || !css
                .extra
                .animations
                .as_deref()
                .unwrap_or_default()
                .is_empty()
            // And what another rule of its would ease: it is the same element while that rule isn't its own.
            || !css.extra.awaited.is_empty();
        let moved = !observed && (moves || look.drawn_apart());
        let element = match (moved, part_name(&self.tree, part.node)) {
            // Moved by its component, whose name for it holds.
            _ if crate::observe::READS
                && part.sampled.is_some()
                && !(part.scripted && part.observed) =>
            {
                let (name, kept) = part.sampled.unwrap_or_default();
                // Which it is among those of its name.
                let kept = crate::forced::kept(&(name, kept as usize).into());
                let moves = crate::observe::Moves {
                    ran: true,
                    scripted: part.scripted,
                    ..look.moves()
                };
                crate::observe::styled_part(
                    element,
                    name,
                    Some(kept),
                    look.background,
                    look.colour,
                    None,
                    moves,
                )
            }
            (true, Some(name)) => {
                // What it is from one frame to the next, as its kept state is found: its name changes with its
                // classes, and the web samples the element.
                let kept = part.kept();
                crate::observe::styled_part(
                    element,
                    name,
                    kept,
                    look.background,
                    look.colour,
                    look.looped(css.extra.loops()),
                    look.moves(),
                )
            }
            _ => element,
        };
        let element = match dom {
            Some(dom) => crate::observe::dom_element(element, dom),
            None => element,
        };
        let element = match self.parts[at].focus.take() {
            Some(focus) => Scoped {
                pointer: None,
                hears: None,
                above: None,
                focus: Some(focus),
                child: element,
            }
            .into_any_element(),
            None => element,
        };
        // `clip-path: inset()`: what it paints, and where it hears the pointer, is cut to its box less the insets.
        let element = match look.clip {
            Some(inset) => Clipped {
                child: element,
                inset,
            }
            .into_any_element(),
            None => element,
        };
        // `filter: saturate()`: less of the colour of all it paints.
        let element = match look.saturation {
            1. => element,
            saturation => Drained {
                child: element,
                saturation,
            }
            .into_any_element(),
        };
        // `background-clip: text`: its words are filled with its background's colours.
        let element = match layers.filter(|_| filling) {
            Some(layers) => Filled {
                child: element,
                layers,
                em: font,
            }
            .into_any_element(),
            None => element,
        };
        // `mask-image`: what it paints fades along its box.
        let mut element = element;
        for fade in css.extra.fade.iter().flatten() {
            element = Masked {
                child: element,
                fade: fade.clone(),
                em: font,
            }
            .into_any_element();
        }
        // What scrolls what it holds, or holds what sticks, says where it is to that.
        let table = &*self.tree.node(self.parts[at].node).tag == "table"
            && std::mem::take(&mut self.cell_sticks);
        let element = match cuts || stuck || table {
            true => Holder::new(element, &css, font)
                .scrolls(css.scrolls_inside())
                .contains(stuck || table, table)
                .into_any_element(),
            false => element,
        };
        let element = self.titled(at, element);
        let element = placed(element, &css, &look);
        let element = match sticks(&css) {
            true => {
                let cell = cell_tag(&self.tree.node(self.parts[at].node).tag);
                Sticky::new(element, &css, font, cell).into_any_element()
            }
            false => element,
        };
        let element = match self.parts[at].around.take() {
            Some(around) => around(element),
            None => element,
        };
        let item = || {
            (self.tree.node(self.parts[at].node).parent)
                .is_some_and(|parent| self.tree.node(parent).items)
        };
        let level =
            (css.extra.z_index.flatten()).filter(|_| css.extra.positioned == Some(true) || item());
        let holds_in = css.extra.isolated == Some(true)
            || css.extra.transform.is_some()
            || css
                .extra
                .fade
                .as_ref()
                .is_some_and(|fades| !fades.is_empty())
            || look.stacks_apart();
        // Between each level and the next is where CSS paints what is positioned with a level of no kind: over what is
        // around it and under what is at level 1. Only what sticks is told apart so far.
        let level = (level.map(|level| level * 2)).or(sticks(&css).then_some(OVER));
        Some(match level.or(holds_in.then_some(0)) {
            Some(level) => Stacked {
                child: element,
                level,
            }
            .into_any_element(),
            None => element,
        })
    }
}

/// The level of what is positioned and has no `z-index`, of levels twice the CSS's.
const OVER: i32 = 1;

fn sticks(css: &Css) -> bool {
    css.extra.sticky == Some(true)
}

/// Whether an element of this tag is held by its table, however deep in it, where it sticks.
fn cell_tag(tag: &str) -> bool {
    matches!(tag, "th" | "td" | "tr" | "thead" | "tbody" | "tfoot")
}

/// `background-image`: the gradients of a style, under everything its box holds; `None` where it has none.
fn layers_of(css: &Css, look: &Look, em: f32, scale: f32) -> Option<Layers> {
    let mut layers = (css.extra.layers.clone()).filter(|layers| !layers.is_empty())?;
    if let Some(place) = look.slide {
        layers.iter_mut().for_each(|layer| layer.place = place);
    }
    Some(Layers {
        layers,
        masks: css.extra.masks.clone().unwrap_or_default(),
        border: css
            .border
            .map(|width| width.map_or(0., |width| snapped(width, scale))),
        radius: css.radius,
        em,
    })
}

/// `element` drawn turned, moved and scaled as `look` has it, about its origin, and laid out where it is.
fn placed(element: AnyElement, css: &Css, look: &Look) -> AnyElement {
    let element = placed_still(element, css, look);
    let (x, y) = css.extra.origin.unwrap_or((0.5, 0.5));
    match look.moved.clone() {
        Some((motion, by)) => MovedByScene::new(element, motion, by)
            .origin(point(x, y))
            .into_any_element(),
        None => element,
    }
}

fn placed_still(element: AnyElement, css: &Css, look: &Look) -> AnyElement {
    let (x, y) = css.extra.origin.unwrap_or((0.5, 0.5));
    let element = match look.turns.rem_euclid(4.) == 0. {
        true => element,
        false => Rotated::new(element, look.turns, point(x, y)).into_any_element(),
    };
    let element = match css.extra.transform.map_or(0., |transform| transform.lean) {
        0. => element,
        lean => Leaning::new(element, lean, point(x, y)).into_any_element(),
    };
    // `zoom`, from its top left: only what it draws. The room it takes is its own size's, so what holds it gives it
    // the zoomed one.
    let element = match css.zoom.filter(|zoom| *zoom != 1.) {
        Some(zoom) => {
            (motion::scaled(element, zoom).origin(point(0., 0.)).zoom()).into_any_element()
        }
        None => element,
    };
    let still = look.dx == 0. && look.dy == 0. && look.sx == 0. && look.sy == 0.;
    if look.scale == 1. && still && !look.whole {
        return element;
    }
    let scrolls = (css.overflow).is_some_and(|(x, y)| [x, y].contains(&gpui_kit::Overflow::Scroll));
    Moved::new(element, point(px(look.dx), px(look.dy)), look.scale)
        .by_share(point(look.sx, look.sy))
        // Not while it is on its way, as Chromium doesn't then.
        .by_whole_pixels(scrolls && look.scale == 1. && !look.ran)
        .from_a_pixel(look.whole)
        .origin(point(x, y))
        .into_any_element()
}

/// The name the web's motion capture gives an element that isn't a node of the case: its first class, or, with
/// none, its `role` or its tag after the first class of the nearest element above it that has one (`done i`, the
/// bar of a step that is done); nothing where none above it has a class either.
fn part_name(tree: &Tree, node: u32) -> Option<&'static str> {
    let class = |node: u32| tree.node(node).classes.first().map(|(_, class)| *class);
    if let Some(own) = class(node) {
        return Some(crate::observe::intern(own.to_string()));
    }
    let mut above = tree.node(node).parent;
    while let Some(at) = above {
        if let Some(class) = class(at) {
            let own = tree.node(node);
            let what = own.attr("role").unwrap_or(&own.tag);
            return Some(crate::observe::intern(format!("{class} {what}")));
        }
        above = tree.node(at).parent;
    }
    // Under nothing named, by what it is alone, as the web's capture names it.
    let own = tree.node(node);
    Some(crate::observe::intern(
        own.attr("role").unwrap_or(&own.tag).to_string(),
    ))
}

/// `child` at `level` (`z-index`) among what is around it, for an element the engine doesn't draw itself: as levels
/// go here, twice the CSS's.
pub fn stacked(child: impl IntoElement, level: i32) -> AnyElement {
    let child = child.into_any_element();
    let level = level * 2;
    Stacked { child, level }.into_any_element()
}

/// `child`, a stacking context at `level` (`z-index`) among what is around it.
struct Stacked {
    child: AnyElement,
    level: i32,
}

impl Element for Stacked {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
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
        window.with_stacking(self.level, |window| self.child.prepaint(window, cx));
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
        window.with_stacking(self.level, |window| self.child.paint(window, cx));
    }
}

/// `child` with its words filled by its background's colours, as `background-clip: text` fills them: colours that run
/// across alone, as the kit's do.
struct Filled {
    child: AnyElement,
    layers: Vec<value::layers::Layer>,
    em: f32,
}

impl Element for Filled {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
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
        self.child.prepaint(window, cx);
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
        let width = f32::from(bounds.size.width);
        match value::layers::across(&self.layers, width, self.em) {
            Some(stops) => {
                window.with_paint_ink(bounds, stops, |window| self.child.paint(window, cx))
            }
            None => self.child.paint(window, cx),
        }
    }
}

/// `child` with `saturation` of the colour of what it paints left, as `filter: saturate()` leaves it.
struct Drained {
    child: AnyElement,
    saturation: f32,
}

impl Element for Drained {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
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
        self.child.prepaint(window, cx);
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
        window.with_paint_saturation(self.saturation, |window| self.child.paint(window, cx));
    }
}

/// `child` with what it paints cut to its box and faded along it, as `mask-image: linear-gradient()` fades it.
struct Masked {
    child: AnyElement,
    fade: super::value::Fade,
    em: f32,
}

impl Element for Masked {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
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
        self.child.prepaint(window, cx);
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
        let side = match self.fade.down {
            true => bounds.size.height,
            false => bounds.size.width,
        };
        let stops = self.fade.along(f32::from(side), self.em);
        window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
            window.with_paint_fade(bounds, self.fade.down, stops, |window| {
                self.child.paint(window, cx)
            })
        });
    }
}

/// `child`, which scrolls, with what is drawn under and over what it holds, each as large as it: still as that scrolls.
struct Framed {
    child: AnyElement,
    under: Option<AnyElement>,
    over: AnyElement,
}

impl Element for Framed {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let room = bounds.size.map(gpui_kit::AvailableSpace::Definite);
        if let Some(under) = &mut self.under {
            under.prepaint_as_root(bounds.origin, room, window, cx);
        }
        self.child.prepaint(window, cx);
        self.over.prepaint_as_root(bounds.origin, room, window, cx);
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
        if let Some(under) = &mut self.under {
            under.paint(window, cx);
        }
        self.child.paint(window, cx);
        self.over.paint(window, cx);
    }
}

/// `child` with what it paints cut to its box less `inset` (top, right, bottom, left), as `clip-path: inset()` cuts
/// it: a share is of the box's height above and below, of its width either side, and an inset below zero reaches
/// past the box. Where the insets leave nothing (VisuallyHidden's `inset(50%)`) nothing of it is painted and it
/// hears no pointer, and it stays in the accessibility tree.
struct Clipped {
    child: AnyElement,
    inset: [Reach; 4],
}

impl Clipped {
    /// The box it is cut to, in `bounds`; of no size where the insets meet.
    fn mask(&self, bounds: Bounds<Pixels>) -> gpui_kit::ContentMask<Pixels> {
        let inset = |at: usize, of: Pixels| of * self.inset[at].share + px(self.inset[at].px);
        let (width, height) = (bounds.size.width, bounds.size.height);
        let (top, right, bottom, left) = (
            inset(0, height),
            inset(1, width),
            inset(2, height),
            inset(3, width),
        );
        gpui_kit::ContentMask {
            bounds: Bounds {
                origin: bounds.origin + point(left, top),
                size: gpui_kit::size(
                    (width - left - right).max(px(0.)),
                    (height - top - bottom).max(px(0.)),
                ),
            },
        }
    }
}

impl Element for Clipped {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mask = self.mask(bounds);
        window.with_content_mask(Some(mask), |window| self.child.prepaint(window, cx));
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
        let mask = self.mask(bounds);
        // Lines cut away whole aren't painted: a test that reads the lines a frame drew doesn't read them.
        #[cfg(feature = "test-support")]
        let kept = (mask.bounds.is_empty() && window.keeps_painted_text()).then(|| {
            let kept = window.take_painted_text();
            window.keep_painted_text(false);
            kept
        });
        window.with_content_mask(Some(mask), |window| self.child.paint(window, cx));
        #[cfg(feature = "test-support")]
        if let Some(kept) = kept {
            window.keep_painted_text(true);
            window
                .painted_text_mut()
                .into_iter()
                .for_each(|lines| lines.extend(kept.clone()));
        }
    }
}

/// The content box of a box whose padding box is `size`, with `padding` across and down.
fn content_box(size: (f32, f32), padding: (f32, f32)) -> (f32, f32) {
    ((size.0 - padding.0).max(0.), (size.1 - padding.1).max(0.))
}

/// A border's or an outline's width as Chromium draws it: a whole number of the screen's pixels, the nearest below
/// it, and never less than one.
pub fn snapped(width: f32, scale: f32) -> f32 {
    (width * scale).floor().max(1.) / scale
}

/// The tags a browser's own sheet sets in a line of text.
fn inline_tag(tag: &str) -> bool {
    matches!(
        tag,
        "span"
            | "a"
            | "b"
            | "br"
            | "strong"
            | "i"
            | "em"
            | "code"
            | "kbd"
            | "small"
            | "label"
            | "abbr"
            | "time"
            | "mark"
            | "sub"
            | "sup"
            | "button"
            | "input"
            | "select"
            | "textarea"
            | "img"
            | "svg"
            | "output"
            | "q"
            | "s"
            | "u"
            | "cite"
            | "dfn"
            | "var"
            | "samp"
            | "data"
            | "del"
            | "ins"
            | "bdi"
            | "bdo"
            | "meter"
            | "progress"
    )
}

/// The tags among [`inline_tag`]'s that are a box of their own in the line, never a span of its words: a browser's
/// own sheet makes a form control `inline-block`, and a picture is replaced.
fn atomic_tag(tag: &str) -> bool {
    matches!(
        tag,
        "button" | "input" | "select" | "textarea" | "img" | "svg" | "meter" | "progress"
    )
}

/// Follows the pointer over `host` for `:hover` and `:active`.
fn follow_pointer(host: Stateful<Div>, followed: Entity<Followed>) -> Stateful<Div> {
    let set = |change: fn(&mut Followed, bool)| {
        let followed = followed.clone();
        move |on: bool, window: &mut Window, cx: &mut App| {
            let before = *followed.read(cx);
            let mut after = before;
            change(&mut after, on && !crate::control::unfelt());
            if after != before {
                followed.update(cx, |followed, _| *followed = after);
                window.refresh();
            }
        }
    };
    let hover = set(|followed, on| followed.hover = on);
    let (press, release, release_out) = (
        set(|followed, on| followed.active = on),
        set(|followed, on| followed.active = on),
        set(|followed, on| followed.active = on),
    );
    host.on_hover(move |hovered, window, cx| hover(*hovered, window, cx))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            press(true, window, cx)
        })
        // Heard on its way in: what it holds may keep the click it makes of the release to itself, and it is let go of
        // all the same.
        .capture_any_mouse_up(move |_, window, cx| release(false, window, cx))
        .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
            release_out(false, window, cx)
        })
}

/// [`follow_pointer`], over a foreign element's `hitbox`.
fn follow_over(hitbox: &Hitbox, followed: &Entity<Followed>, window: &mut Window, cx: &App) {
    let set = |change: fn(&mut Followed, bool)| {
        let followed = followed.clone();
        move |on: bool, window: &mut Window, cx: &mut App| {
            let before = *followed.read(cx);
            let mut after = before;
            change(&mut after, on && !crate::control::unfelt());
            if after != before {
                followed.update(cx, |followed, _| *followed = after);
                window.refresh();
            }
        }
    };
    let (over, hover) = (hitbox.clone(), set(|followed, on| followed.hover = on));
    // What moved from under a still pointer isn't pointed at, though nothing was heard of it.
    if followed.read(cx).hover && !over.is_hovered(window) {
        let hover = set(|followed, on| followed.hover = on);
        window.on_next_frame(move |window, cx| hover(false, window, cx));
    }
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture {
            hover(over.is_hovered(window), window, cx);
        }
    });
    let (over, press) = (hitbox.clone(), set(|followed, on| followed.active = on));
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture
            && event.button == MouseButton::Left
            && over.is_hovered(window)
        {
            press(true, window, cx);
        }
    });
    let release = set(|followed, on| followed.active = on);
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            release(false, window, cx);
        }
    });
}

/// Whether an element lays out what it holds as items, not in lines.
fn flow_of(css: &Css) -> bool {
    matches!(
        css.display,
        Some(Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid)
    )
}

/// Whether an inline block that is all its block holds stands where a block would: at the line's start, on a line no
/// taller than its own first, since its type is the block's.
fn fits_alone(css: &Css, align: Option<TextAlign>) -> bool {
    css.display == Some(Display::InlineBlock)
        && css.position != Some(gpui_kit::Position::Absolute)
        && css.vertical_align.is_none()
        && css.font_size.is_none()
        && css.line_height.is_none()
        && css.fonts.is_none()
        && css.overflows().is_none()
        && matches!(align, None | Some(TextAlign::Left))
}

/// `font-weight: bolder`, as a browser's own sheet sets `<b>` and `<strong>`: a step up from the words around them.
fn bolder(around: f32) -> f32 {
    match around {
        ..350. => 400.,
        350. ..550. => 700.,
        550. ..900. => 900.,
        _ => around,
    }
}

/// Whether a box is no wider than a share of its block, whatever it holds: `max-width: 100%`.
fn capped(css: &Css) -> bool {
    css.max_width
        .is_some_and(|len| !matches!(len, Len::Px(_) | Len::Em(_)))
}

/// A style with its words' colour, and their underline's, as they are eased now.
fn inked(css: Rc<Css>, look: &Look) -> Rc<Css> {
    let line = css.decoration_colour.map(|_| look.decoration);
    if css.colour == look.colour && css.decoration_colour == line {
        return css;
    }
    let mut now = (*css).clone();
    (now.colour, now.decoration_colour) = (look.colour, line);
    Rc::new(now)
}

/// A `share` of a length.
fn scaled(length: DefiniteLength, share: f32) -> DefiniteLength {
    match length {
        DefiniteLength::Absolute(AbsoluteLength::Pixels(length)) => (length * share).into(),
        DefiniteLength::Absolute(AbsoluteLength::Rems(length)) => {
            AbsoluteLength::Rems(gpui_kit::rems(length.0 * share)).into()
        }
        DefiniteLength::Fraction(length) => DefiniteLength::Fraction(length * share),
    }
}

/// An element's style and what it holds, to put on its host.
struct Dress<'a> {
    css: &'a Css,
    look: &'a Look,
    font: f32,
    refine: Option<StyleRefinement>,
    held: Vec<AnyElement>,
}

/// Whether the pointer reaches an element with `css`, where it says. A script's pointer shows on nothing
/// ([`crate::control::unfelt_pointer`]), so what takes it only as it is hovered would never say it does: it is given to it.
fn hears(css: &Css) -> Option<bool> {
    (css.extra.pointer_events).filter(|hears| *hears || !crate::control::unfelt())
}

impl Dress<'_> {
    fn on<E: Styled + ParentElement + InteractiveElement>(self, host: E) -> E {
        let host = self.heard(host);
        let (mut part, held) = self.style(host);
        // An outline, a container's measure and anything placed out of the flow stand on this element.
        if part.style().position.is_none() {
            part.style().position = Some(gpui_kit::Position::Relative);
        }
        part.children(held)
    }

    /// `host` hit as CSS hits a box: the topmost under the pointer hears it, with what that stands in, and nothing else
    /// behind. What can lie over something else is hit though it does nothing of its own; and `pointer-events: none`
    /// lets the pointer through it and what is in it.
    fn heard<E: InteractiveElement>(&self, host: E) -> E {
        let css = self.css;
        let pulled = |len: &Option<Len>| {
            len.and_then(|len| len.px(self.font))
                .is_some_and(|px| px < 0.)
        };
        let covers = css.extra.positioned == Some(true)
            || css.extra.z_index.flatten().is_some()
            || self.look.stacks_apart()
            || css.margin.iter().any(pulled);
        match hears(css) {
            // A script's press is given to the element itself, whatever it says; it covers nothing all the same.
            None if css.extra.pointer_events == Some(false) => host.pointer_box(false),
            None => host.pointer_box(covers),
            Some(hears) => host.pointer_box(covers).pointer_events(hears),
        }
    }

    /// `host` in the style, and what it was to hold.
    fn style<E: Styled>(self, host: E) -> (E, Vec<AnyElement>) {
        let Dress {
            css,
            look,
            font,
            refine,
            held,
        } = self;
        let mut part = css.apply_container(css.apply_item(css.apply_box(host, font)), font);
        // `container-type`: its own width is worked out as if it held nothing.
        if css.extra.container == Some(true) {
            part.style().contain_inline_size = Some(true);
        }
        // Where its transform puts it once it rests, which what holds it scrolls to; what eases it there moves no scroll.
        if css.extra.transform.is_some() || css.extra.translate.is_some() {
            let rest = Look::of(css, font);
            let (share, by) = (point(rest.sx, rest.sy), point(px(rest.dx), px(rest.dy)));
            if share != point(0., 0.) || by != point(px(0.), px(0.)) {
                part.style().moved = Some((share, by));
            }
        }
        let style = part.style();
        if let Some(now) = &look.spans {
            let own = spans(css, font);
            let moved = |at: usize| now[at].filter(|_| now[at] != own[at]);
            let (size, inset, margin) = (&mut style.size, &mut style.inset, &mut style.margin);
            let lengths = [
                &mut size.width,
                &mut size.height,
                &mut inset.top,
                &mut inset.right,
                &mut inset.bottom,
                &mut inset.left,
                &mut margin.top,
                &mut margin.right,
                &mut margin.bottom,
                &mut margin.left,
            ];
            for (at, slot) in lengths.into_iter().enumerate() {
                if let Some(span) = moved(at) {
                    *slot = Some(span.length());
                }
            }
            let padding = &mut style.padding;
            let paddings = [
                &mut padding.top,
                &mut padding.right,
                &mut padding.bottom,
                &mut padding.left,
            ];
            for (at, slot) in paddings.into_iter().enumerate() {
                if let Some(span) = moved(at + 10) {
                    *slot = Some(span.definite());
                }
            }
            let corners = &mut style.corner_radii;
            let radii = [
                &mut corners.top_left,
                &mut corners.top_right,
                &mut corners.bottom_right,
                &mut corners.bottom_left,
            ];
            for (at, slot) in radii.into_iter().enumerate() {
                if let Some(span) = moved(at + 14) {
                    *slot = Some(px(span.px).into());
                }
            }
        }
        // `transform: scaleX()`: GPUI scales the same both ways, so a box whose width is known is drawn that much
        // narrower where it stands, the room it leaves shared either side by where its origin is.
        if look.across != 1.
            && let Some(Length::Definite(width)) = style.size.width
        {
            let left = css.extra.origin.map_or(0.5, |(x, _)| x);
            let room = |share: f32| Some(scaled(width, (1. - look.across) * share).into());
            style.margin.left = room(left);
            style.margin.right = room(1. - left);
            style.size.width = Some(scaled(width, look.across).into());
        }
        if let Some(background) = look.background {
            style.background = Some(background.into());
        }
        if let Some(border) = look.border {
            style.border_color = Some(border);
        }
        if let Some(shadows) = &look.shadows {
            style.box_shadow = Some(value::back_to_front(&shadows.0));
        }
        if look.opacity != 1. || css.opacity.is_some() {
            style.opacity = Some(look.opacity);
        }
        if let Some(cursor) = css.extra.cursor {
            style.mouse_cursor = Some(cursor);
        }
        if css.extra.visible == Some(false) {
            style.visibility = Some(gpui_kit::Visibility::Hidden);
        }
        if let Some(colour) = look.colour {
            part = part.text_color(colour);
        }
        if let Some(refine) = &refine {
            let style = part.style();
            style.refine(refine);
            // A corner the consumer sets is no longer the share of the box its CSS made it.
            let (set, shares) = (&refine.corner_radii, &mut style.corner_shares);
            for (set, share) in [
                (set.top_left, &mut shares.top_left),
                (set.top_right, &mut shares.top_right),
                (set.bottom_right, &mut shares.bottom_right),
                (set.bottom_left, &mut shares.bottom_left),
            ] {
                if set.is_some() && refine.corner_shares == Default::default() {
                    *share = Some(None);
                }
            }
        }
        (part, held)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::time::Duration;

    use althar_tokens as tokens;
    use gpui_kit::{IntoElement, Modifiers, MouseButton, Role, div, px};

    use super::*;
    use crate::harness::{after, app, frame, inside, nodes, open};

    static BUTTON: Module = Module::new("primitives/Button/Button.module.css");
    static NOTICE: Module = Module::new("primitives/Notice/Notice.module.css");
    static COMPOSER: Module = Module::new("composer/Composer/Composer.module.css");
    static TABS: Module = Module::new("setup/AgentTabs/AgentTabs.module.css");
    static DOT: Module = Module::new("primitives/LiveDot/LiveDot.module.css");

    #[test]
    fn no_colour_is_the_same_as_a_transparent_one() {
        let clear = gpui_kit::transparent_black();
        let black = gpui_kit::black();
        assert!(Colour::legacy(None) == Colour::legacy(Some(clear)));
        assert!(Colour::legacy(Some(clear)) == Colour::legacy(None));
        assert!(Colour::legacy(None) != Colour::legacy(Some(black)));
        assert!(Colour::legacy(Some(black)) != Colour::legacy(Some(clear)));
    }

    /// A part observed by its role, `height` tall.
    #[cfg(feature = "test-support")]
    fn seen(id: &'static str, role: Role, height: &'static str) -> El {
        El::new()
            .id(id)
            .on(div().id(id).role(role))
            .observed()
            .style("height", height)
    }

    #[cfg(feature = "test-support")]
    fn bounds_of(cx: &mut gpui_kit::VisualTestContext, role: Role) -> Bounds<Pixels> {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role)
            .unwrap_or_else(|| panic!("no {role:?}"))
            .bounds
    }

    /// The gradient and the focus ring of a box that scrolls are no content of it: it scrolls no further for them.
    #[test]
    fn what_a_scrolling_box_draws_of_itself_is_no_content() {
        let mut app = app();
        let handle = gpui_kit::ScrollHandle::new();
        let held = handle.clone();
        let cx = open(&mut app, move |_, _| {
            use gpui_kit::StatefulInteractiveElement as _;
            let host = div().id("scroller").track_scroll(&held);
            El::new()
                .id("scroller")
                .on(host)
                .style("overflow-y", "auto")
                .style("padding", "40px")
                .style("height", "200px")
                .style("width", "100px")
                .style(
                    "background",
                    "radial-gradient(circle, #000, transparent), #fff",
                )
                .style("outline", "2px solid #00f")
                .child(El::new().style("height", "150px"))
                .into_any_element()
        });
        frame(cx);
        let max = handle.max_offset();
        assert_eq!((f32::from(max.x), f32::from(max.y)), (0., 30.));
    }

    /// A box of 12.5 device pixels from 52.5 is 12 of them wide, its far edge on one; under `will-change: transform` it is
    /// 13 wherever it stands, as Chromium draws it from the whole pixel it stands nearest.
    #[test]
    fn a_box_said_to_be_transformed_is_as_wide_wherever_it_stands() {
        let wide = |will: &'static str| {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                (El::new().style("position", "relative"))
                    .child(
                        (El::new().style("position", "absolute"))
                            .style("left", "26px")
                            .style("width", "10px")
                            .style("height", "10px")
                            .style("background", "#fff")
                            .style("will-change", will),
                    )
                    .into_any_element()
            });
            cx.update(|window, _| window.set_scale_factor(1.25));
            frame(cx);
            let white = Some(gpui_kit::rgb(0xffffff).into());
            cx.update(|window, _| {
                (window.painted_quads().iter())
                    .find(|quad| quad.background.as_solid() == white)
                    .map(|quad| {
                        (
                            quad.bounds.origin.x.as_f32(),
                            quad.bounds.size.width.as_f32(),
                        )
                    })
            })
        };
        assert_eq!(wide("auto"), Some((53., 12.)));
        assert_eq!(wide("transform"), Some((53., 13.)));
    }

    /// A box that scrolls has its colour under its gradient, once: over it, the gradient wouldn't be seen.
    #[test]
    fn a_scrolling_box_paints_its_colour_once_under_its_gradient() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            (El::new().id("scroller"))
                .style("overflow-y", "auto")
                .style("height", "200px")
                .style("width", "100px")
                .style(
                    "background",
                    "radial-gradient(circle, #000, transparent), #fff",
                )
                .child(El::new().style("height", "50px"))
                .into_any_element()
        });
        frame(cx);
        let white = Some(gpui_kit::rgb(0xffffff).into());
        let grounds = cx.update(|window, _| {
            (window.painted_quads().iter())
                .filter(|quad| quad.background.as_solid() == white)
                .count()
        });
        assert_eq!(grounds, 1);
    }

    /// A custom property set above a component is what the component reads (`--signal: var(--signal-on-ink)`), and the
    /// theme's own where nothing sets it.
    #[test]
    fn a_component_reads_the_colours_set_above_it() {
        #[derive(IntoElement)]
        struct Reads(Rc<Cell<Option<Hsla>>>);
        impl gpui_kit::RenderOnce for Reads {
            fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
                let plain = gpui_kit::black();
                self.0.set(Some(colour_here("--signal", plain, window, cx)));
                div()
            }
        }

        let ink = crate::theme::colour(tokens::SIGNAL_ON_INK);
        for (set, found) in [(true, ink), (false, gpui_kit::black())] {
            let read = Rc::new(Cell::new(None));
            let kept = read.clone();
            let mut app = app();
            open(&mut app, move |_, _| {
                El::new()
                    .style(
                        if set { "--signal" } else { "--other" },
                        "var(--signal-on-ink)",
                    )
                    .child(El::new().element(Reads(kept.clone())))
                    .into_any_element()
            });
            let near = |a: f32, b: f32| (a - b).abs() < 0.01;
            let read = read.get().expect("drawn");
            assert!(
                near(read.l, found.l) && near(read.s, found.s),
                "{set}: {read:?}"
            );
        }
    }

    /// Words alone in a block collapse their white space as `white-space: normal` does: `a  or  b` is set as `a or b`.
    #[test]
    fn words_alone_collapse_their_white_space() {
        assert_eq!(
            collapsed(&"backoff  or  Fail".into()).as_ref(),
            "backoff or Fail"
        );
        assert_eq!(collapsed(&" two\n lines ".into()).as_ref(), "two lines");
        assert_eq!(collapsed(&"as it is".into()).as_ref(), "as it is");
    }

    #[test]
    fn interpolates_shadows_as_css_does() {
        let shadow = |alpha: f32, blur: f32, inset: bool| BoxShadow {
            color: gpui_kit::hsla(0., 0., 0., alpha),
            offset: point(px(0.), px(4.)),
            blur_radius: px(blur),
            spread_radius: px(0.),
            inset,
        };
        let from = Shadows(vec![shadow(1., 0., true), shadow(0.5, 8., false)]);
        let to = Shadows(vec![shadow(1., 0., true)]);
        let half = from.interpolate(&to, 0.5);
        // The list that is shorter is made up with shadows of nothing: the lift fades and shrinks away.
        assert_eq!(half.0.len(), 2);
        assert_eq!(half.0[1].blur_radius, px(4.));
        assert_eq!(half.0[1].offset.y, px(2.));
        assert!((half.0[1].color.a - 0.25).abs() < 1e-6);
        // An inset shadow doesn't become an outer one by degrees.
        let outer = Shadows(vec![shadow(1., 0., false)]);
        assert!(to.interpolate(&outer, 0.5) == outer);
    }

    /// An element is named for the motion capture as the web names one: by its first class, or, with none, by its
    /// tag after the first class of the nearest element above it that has one.
    #[test]
    fn names_a_part_by_its_class_or_its_tag_under_the_nearest_class_above() {
        let classed = |tag: &'static str, classes: &[&'static str]| {
            let mut node = Node::new(tag);
            node.classes = classes.iter().map(|class| (0, *class)).collect();
            node
        };
        let mut tree = Tree::default();
        let track = tree.add(None, classed("ol", &["track", "fresh"]));
        let step = tree.add(Some(track), classed("li", &["done"]));
        let bar = tree.add(Some(step), Node::new("i"));
        let bare = tree.add(None, Node::new("div"));
        let under_bare = tree.add(Some(bare), Node::new("span"));
        assert_eq!(part_name(&tree, track), Some("track"));
        assert_eq!(part_name(&tree, step), Some("done"));
        assert_eq!(part_name(&tree, bar), Some("done i"));
        // Past an element with no class, to the nearest that has one; by its role, where it says one.
        let inner = tree.add(Some(bar), Node::new("b"));
        assert_eq!(part_name(&tree, inner), Some("done b"));
        let mut said = Node::new("span");
        said.attrs.push(("role".into(), "presentation".into()));
        let said = tree.add(Some(bar), said);
        assert_eq!(part_name(&tree, said), Some("done presentation"));
        // Under nothing with a class, by what it is alone, as the web names it.
        assert_eq!(part_name(&tree, under_bare), Some("span"));
    }

    /// A change between two legacy colours is drawn in sRGB; with a colour `color-mix()` made at either end, in
    /// Oklab, as Chromium draws it: `color-mix(in oklab, red, blue)` is its `rgb(140 83 162)`.
    #[test]
    fn eases_a_mixed_colour_in_oklab() {
        let rgb = |r: f32, g: f32, b: f32| -> Hsla { gpui_kit::Rgba { r, g, b, a: 1. }.into() };
        let bytes = |colour: Colour| {
            let gpui_kit::Rgba { r, g, b, .. } = colour.0.expect("a colour").into();
            [r, g, b].map(|channel| (channel * 255.).round() as u8)
        };
        let (red, blue) = (rgb(1., 0., 0.), rgb(0., 0., 1.));
        let legacy = Colour::legacy(Some(red)).interpolate(&Colour::legacy(Some(blue)), 0.5);
        assert_eq!(bytes(legacy), [128, 0, 128]);
        assert!(!legacy.1);
        for (from, to) in [
            (
                Colour(Some(red), false, Current::default()),
                Colour(Some(blue), true, Current::default()),
            ),
            (
                Colour(Some(red), true, Current::default()),
                Colour(Some(blue), false, Current::default()),
            ),
        ] {
            let mixed = from.interpolate(&to, 0.5);
            assert_eq!(bytes(mixed), [140, 83, 162]);
            // What comes of it isn't a legacy colour either: turned back half way, it goes on in Oklab.
            assert!(mixed.1);
        }
        // The step track's bar as its step starts: from `--n-3` to `--live-step`, which the tokens mix, about an
        // eighth of the way and three sevenths, as Chromium sampled them (`#e5e9fa`, `#afbfff`), to a byte: in sRGB
        // they would be `#e7e8f8` and `#b6bafa`.
        let n_3 = Colour::legacy(Some(rgb(251. / 255., 250. / 255., 247. / 255.)));
        let live_step = Colour(
            Some(rgb(89. / 255., 101. / 255., 253. / 255.)),
            true,
            Current::default(),
        );
        for (progress, chromium) in [(0.1235, [0xe5, 0xe9, 0xfa]), (0.426, [0xaf, 0xbf, 0xff])] {
            let eased = bytes(n_3.interpolate(&live_step, progress));
            assert!(
                eased
                    .iter()
                    .zip(chromium)
                    .all(|(one, two): (&u8, u8)| one.abs_diff(two) <= 1),
                "{eased:?} at {progress}"
            );
        }
        // A colour written another way paints the same, and starts no transition.
        assert!(
            Colour(Some(red), true, Current::default())
                == Colour(Some(red), false, Current::default())
        );
    }

    /// A disc of the button's own ink, thinned, that turns to a colour as the ink itself does (GNOME's close button in
    /// Yaru): the ink it is thinned from is the new one from the first.
    #[test]
    fn starts_from_the_ink_an_element_has_by_now() {
        let (black, white) = (gpui_kit::black(), gpui_kit::white());
        let orange: Hsla = gpui_kit::rgb(0xe95420).into();
        let current = |share, colour| Current {
            share,
            colour: Some(colour),
        };
        let rest = Colour(Some(black.opacity(0.1)), true, current(Some(0.1), black));
        let over = Colour(Some(orange), true, current(None, white));
        let from_white = Colour(Some(white.opacity(0.1)), true, Current::default());
        let drawn = |colour: Colour| u32::from(gpui_kit::Rgba::from(colour.0.expect("a colour")));
        let half = rest.interpolate(&over, 0.5);
        assert_eq!(drawn(half), drawn(from_white.interpolate(&over, 0.5)));
        // At rest at the end of a change, it is the ink thinned as before.
        let settled = over.interpolate(&rest, 1.);
        assert_eq!(drawn(settled.interpolate(&over, 0.5)), drawn(half));
        // Turned back on its way, it goes on from what is drawn.
        assert_eq!(drawn(half.interpolate(&rest, 0.)), drawn(half));
    }

    /// A shadow's change is at its ends exactly there, so one sent straight back starts nothing.
    #[test]
    fn a_shadow_starts_and_ends_as_it_is_written() {
        let shadow = |alpha| {
            Shadows(vec![BoxShadow {
                color: gpui_kit::hsla(0.63, 0.41, 0.13, alpha),
                offset: point(px(0.), px(1.)),
                blur_radius: px(3.),
                spread_radius: px(0.),
                inset: false,
            }])
        };
        let (from, to) = (shadow(0.07), shadow(0.11));
        assert!(from.interpolate(&to, 0.) == from);
        assert!(from.interpolate(&to, 1.) == to);
    }

    #[test]
    fn samples_keyframes_property_by_property() {
        let base = Look {
            background: None,
            background_mixed: false,
            background_current: Current::default(),
            colour: None,
            decoration: None,
            border: None,
            shadows: None,
            opacity: 1.,
            dim: 0.,
            saturation: 1.,
            scale: 1.,
            across: 1.,
            dx: 0.,
            dy: 0.,
            sx: 0.,
            sy: 0.,
            turns: 0.,
            whole: false,
            spans: None,
            clip: None,
            round: None,
            slide: None,
            ran: false,
            inks: false,
            moved: None,
        };
        let frame = |opacity: f32, dy: f32| Look {
            opacity,
            dy,
            ..base.clone()
        };
        // `from { opacity: 0; translate: 0 8px } 50% { opacity: 1 }`: opacity is there by half way, and the move
        // runs to the element's own place over the whole of it.
        let frames = [(0., frame(0., 8.)), (0.5, frame(1., 0.))];
        let declared = Declared {
            background: vec![false; 2],
            colour: vec![false; 2],
            border: vec![false; 2],
            shadows: vec![false; 2],
            opacity: vec![true, true],
            filter: vec![false; 2],
            scale: vec![false; 2],
            moved: vec![true, false],
            slide: vec![false; 2],
            clip: vec![false; 2],
        };
        let at = |progress: f32| sample(&base, &frames, &declared, progress, |progress| progress);
        assert_eq!((at(0.).opacity, at(0.).dy), (0., 8.));
        assert_eq!((at(0.25).opacity, at(0.25).dy), (0.5, 6.));
        assert_eq!((at(0.75).opacity, at(0.75).dy), (1., 2.));
        assert_eq!((at(1.).opacity, at(1.).dy), (1., 0.));
    }

    /// A `::before` with words, in a line of text, is set in the line, as a span is: `.from > * + *::before`'s "·"
    /// starts the line of the span it is before.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_pseudo_element_with_words_sits_in_its_line() {
        static CODE: Module = Module::new("thread/Code/Code.module.css");
        let mut app = app();
        let cx = app.add_empty_window();
        cx.update(|window, _| window.keep_painted_text(true));
        cx.draw(
            gpui_kit::point(px(0.), px(0.)),
            gpui_kit::size(px(400.), px(200.)).map(gpui_kit::AvailableSpace::Definite),
            |_, _| {
                div().w(px(400.)).child(
                    el(&CODE, "from")
                        .tag("span")
                        .child(El::new().tag("span").text("main"))
                        .child(El::new().tag("span").text("now")),
                )
            },
        );
        // Each element the engine draws takes the lines painted inside it, which the record gives back.
        let lines: Vec<(String, Option<String>)> = cx.update(|window, _| {
            crate::observe::painted_text(window)
                .into_iter()
                .map(|line| (line.text.to_string(), crate::observe::whole_of(&line)))
                .collect()
        });
        // Drawn, and no text of the document's.
        let now = lines.iter().find(|(drawn, _)| drawn == "·now");
        assert_eq!(
            now.map(|(_, said)| said.as_deref()),
            Some(Some("now")),
            "{lines:?}"
        );
    }

    /// A notice drawn from its module is laid out as the module says: its padding, its gap, its mark's place.
    #[cfg(feature = "test-support")]
    #[test]
    fn draws_a_tree_from_its_module() {
        let mut app = app();
        let cx =
            open(&mut app, |_, _| {
                div()
                    .w(px(300.))
                    .child(
                        el(&NOTICE, "notice")
                            .on(div().id("notice").role(Role::Note))
                            .observed()
                            .child(el(&NOTICE, "mark").tag("span").element(
                                div().id("mark").role(Role::Image).size(px(14.)).observe(),
                            ))
                            .child(
                                el(&NOTICE, "words")
                                    .child(el(&NOTICE, "title").text("Still experimental")),
                            ),
                    )
                    .into_any_element()
            });
        let nodes = nodes(cx);
        let find = |role: Role| {
            nodes
                .iter()
                .find(|node| node.node.role() == role)
                .unwrap_or_else(|| panic!("no {role:?}"))
        };
        let (notice, mark) = (find(Role::Note), find(Role::Image));
        assert_eq!(f32::from(notice.bounds.size.width), 300.);
        // `padding: 10px 12px`, and `margin-top: calc((1lh - var(--mark)) / 2)` of a 12.5px × 1.45 line.
        assert_eq!(
            f32::from(mark.bounds.origin.x - notice.bounds.origin.x),
            12.
        );
        let down = f32::from(mark.bounds.origin.y - notice.bounds.origin.y);
        assert!(
            (down - (10. + (12.5 * 1.45 - 14.) / 2.)).abs() < 0.02,
            "{down}"
        );
        // One line of 12.5px × 1.45, in 10px of padding.
        let height = f32::from(notice.bounds.size.height);
        assert!((height - (20. + 12.5 * 1.45)).abs() < 0.02, "{height}");
    }

    /// What a flex item gives up of the room missing is a share of its content's width, not of the width its
    /// `max-width` holds it to; and what holds it is as wide as that `max-width` lets it be.
    #[cfg(feature = "test-support")]
    #[test]
    fn shrinks_from_an_unclamped_base_size() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let item = |id: &'static str, role: Role, wide: &'static str| {
                seen(id, role, "10px")
                    .style("min-width", "0")
                    .child(El::new().style("width", wide).style("height", "10px"))
            };
            let row = |id: &'static str, role: Role, long: Role, short: Role| {
                seen(id, role, "10px")
                    .style("display", "flex")
                    .child(item("long", long, "300px").style("max-width", "200px"))
                    .child(item("short", short, "100px"))
            };
            El::new()
                .child(row("held", Role::List, Role::Note, Role::Image).style("width", "240px"))
                .child(
                    row("free", Role::Table, Role::Row, Role::Cell).style("width", "fit-content"),
                )
                .into_any_element()
        });
        let width =
            |cx: &mut gpui_kit::VisualTestContext, role| f32::from(bounds_of(cx, role).size.width);
        // 160 of 400 missing: 300 gives 120 of it, and 100 gives 40.
        assert_eq!(width(cx, Role::Note), 180.);
        assert_eq!(width(cx, Role::Image), 60.);
        assert_eq!(width(cx, Role::Table), 300.);
    }

    /// Words in what the keys reach but is no control, a table that scrolls, are selected from a press on it, which gives it
    /// the focus; and a button's press selects nothing, as ever.
    #[cfg(feature = "test-support")]
    #[test]
    fn selects_words_in_what_takes_the_focus_and_does_nothing() {
        use crate::text::{Selection, selectable, selection::words_in};
        let mut app = app();
        let selection = app.update(|cx| gpui_kit::AppContext::new(cx, |_| Selection::new()));
        let (table, control) = app.update(|cx| (cx.focus_handle(), cx.focus_handle()));
        let held = (selection.clone(), table.clone());
        let cx = open(&mut app, move |_, cx| {
            let (selection, table) = held.clone();
            let holder = table.clone();
            let lines = El::new()
                .id("page")
                .style("position", "absolute")
                .style("inset", "0")
                .child(
                    El::new()
                        .style("line-height", "20px")
                        .on(div().id("table").track_focus(&table))
                        .element(Holding(holder))
                        .text("Two words"),
                )
                .child(
                    El::new()
                        .style("line-height", "20px")
                        .on(div().id("control").track_focus(&control))
                        .text("Press me"),
                );
            #[derive(gpui_kit::IntoElement)]
            struct Holding(gpui_kit::FocusHandle);
            impl gpui_kit::RenderOnce for Holding {
                fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
                    words_in(&self.0, cx);
                    El::new()
                }
            }
            let _ = cx;
            selectable(&selection, lines).into_any_element()
        });
        let mut drag = |y: f32| {
            let at = |x: f32| point(px(x), px(y));
            cx.simulate_mouse_down(at(0.), MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_move(at(300.), Some(MouseButton::Left), Modifiers::none());
            cx.simulate_mouse_up(at(300.), MouseButton::Left, Modifiers::none());
            frame(cx);
            cx.update(|window, cx| (selection.read(cx).text(), table.is_focused(window)))
        };
        assert_eq!(drag(8.), ("Two words".to_owned(), true));
        assert!(!drag(28.).1);
        assert_eq!(
            drag(28.).0,
            "Two words",
            "a control's press leaves what is selected"
        );
    }

    /// Words the engine draws are selected as a browser's are: dragged over from one block to the next, a word pressed
    /// twice, and what says `user-select: none` left out; with the elements they stand in.
    #[cfg(feature = "test-support")]
    #[test]
    fn selects_words_across_blocks() {
        use crate::text::{Selection, selectable, selection::Said};
        let mut app = app();
        let selection = app.update(|cx| gpui_kit::AppContext::new(cx, |_| Selection::new()));
        let held = selection.clone();
        let cx = open(&mut app, move |_, _| {
            let block = |tag: &'static str| El::new().tag(tag).style("line-height", "20px");
            let page = El::new()
                .id("page")
                .style("position", "absolute")
                .style("inset", "0")
                .child(
                    block("p")
                        .text("Run ")
                        .child(El::new().tag("code").text("npm test"))
                        .text(" before."),
                )
                .child(block("div").style("user-select", "none").text("Copy"))
                .child(block("p").attr("data-turn", "").text("Then push it."))
                .child(
                    block("p")
                        .text("In ")
                        .child(El::new().tag("button").text("checkout.ts"))
                        .text(", once."),
                );
            selectable(&held, page).into_any_element()
        });
        let at = |x: f32, y: f32| point(px(x), px(y));
        let drag = |cx: &mut gpui_kit::VisualTestContext,
                    from: gpui_kit::Point<Pixels>,
                    to: gpui_kit::Point<Pixels>,
                    clicks: usize| {
            cx.simulate_event(gpui_kit::MouseDownEvent {
                button: MouseButton::Left,
                position: from,
                modifiers: Modifiers::none(),
                click_count: clicks,
                first_mouse: false,
            });
            cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
            cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
            frame(cx);
            cx.update(|_, cx| selection.read(cx).text())
        };
        // From the first line's start to past the last's end.
        assert_eq!(
            drag(cx, at(0., 8.), at(300., 50.), 1),
            "Run npm test before.\n\nThen push it."
        );
        // Up as down.
        assert_eq!(
            drag(cx, at(300., 50.), at(0., 8.), 1),
            "Run npm test before.\n\nThen push it."
        );
        // A button's words go with those around them, but a drag that starts on it selects nothing.
        assert_eq!(
            drag(cx, at(0., 70.), at(300., 70.), 1),
            "In checkout.ts, once."
        );
        assert_eq!(drag(cx, at(40., 70.), at(300., 70.), 1), "");
        assert_eq!(drag(cx, at(2., 50.), at(2., 50.), 2), "Then");
        assert_eq!(drag(cx, at(2., 50.), at(2., 50.), 3), "Then push it.");
        // Words painted in parts, those selected in their own ink, are one line's still.
        cx.update(|window, _| window.keep_painted_text(true));
        drag(cx, at(2., 50.), at(2., 50.), 2);
        let lines: Vec<_> = cx.update(|window, _| {
            let painted = crate::observe::painted_text(window);
            painted.iter().map(|line| line.text.to_string()).collect()
        });
        // The button's own words are painted by it, out of the line they stand in.
        assert_eq!(
            lines,
            [
                "Run npm test before.",
                "Copy",
                "Then push it.",
                "In , once.",
                "checkout.ts"
            ]
        );
        cx.update(|_, cx| {
            fn walk(all: &[Said], under: &str, found: &mut Vec<String>) {
                for said in all {
                    match said {
                        Said::Element { standing, children } => {
                            walk(children, &format!("{under}/{}", standing.tag), found)
                        }
                        Said::Words { text, selected, .. } => found.push(format!(
                            "{under}: {text}{}",
                            if selected.is_some() { " *" } else { "" }
                        )),
                    }
                }
            }
            let mut found = Vec::new();
            walk(&selection.read(cx).page(), "", &mut found);
            assert_eq!(
                found,
                [
                    "/div/div/p: Run ",
                    "/div/div/p/code: npm test",
                    "/div/div/p:  before.",
                    "/div/div/p: Then push it. *",
                    "/div/div/p: In ",
                    "/div/div/p/button: checkout.ts",
                    "/div/div/p: , once.",
                ]
            );
        });
        // A press alone puts it away.
        assert_eq!(drag(cx, at(2., 8.), at(2., 8.), 1), "");
    }

    /// A `title` shows once the pointer has rested on its element, the inner's of one inside another, and goes with the
    /// pointer, a press or its time.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_title_shows_where_the_pointer_rests() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let part = |id: &'static str, title: &'static str| {
                El::new()
                    .id(id)
                    .attr("title", title)
                    .style("height", "20px")
            };
            part("row", "The row")
                .style("width", "200px")
                .style("height", "60px")
                .child(part("name", "The whole name").on(div().id("name").occlude()))
                .into_any_element()
        });
        let shown = |cx: &mut gpui_kit::VisualTestContext| {
            frame(cx);
            cx.update(|window, cx| {
                // Its box is drawn over the row and the name, which have none.
                let drawn = !window.painted_quads().is_empty();
                assert_eq!(drawn, titled::said(window, cx).is_some());
                drawn
            })
        };
        let rest = |cx: &mut gpui_kit::VisualTestContext, y: f32, ms: u64| {
            cx.simulate_mouse_move(inside(10., y), None, Modifiers::none());
            after(Duration::from_millis(ms), cx);
        };
        rest(cx, 10., 300);
        assert!(!shown(cx));
        after(Duration::from_millis(300), cx);
        assert!(shown(cx));
        assert_eq!(
            cx.update(|window, cx| titled::said(window, cx)).as_deref(),
            Some("The whole name")
        );
        // On one line, whatever room GPUI lays a tooltip out in.
        let tall = cx.update(|window, _| {
            (window.painted_quads().iter())
                .map(|quad| quad.bounds.size.height.as_f32() / window.scale_factor())
                .fold(0., f32::max)
        });
        assert!(tall < 30., "{tall}");
        // From the name to the row around it.
        rest(cx, 40., 600);
        assert!(shown(cx));
        assert_eq!(
            cx.update(|window, cx| titled::said(window, cx)).as_deref(),
            Some("The row")
        );
        cx.simulate_mouse_down(inside(10., 40.), MouseButton::Left, Modifiers::none());
        assert!(!shown(cx));
        rest(cx, 10., 600);
        assert!(shown(cx));
        after(Duration::from_secs(10), cx);
        assert!(!shown(cx));
        rest(cx, 300., 600);
        assert!(!shown(cx));
    }

    /// What floats over a thread takes the press, though it does nothing of its own there, and what is under it hears
    /// nothing: the asides' pill over a card's button. What it stands in is still hovered and pressed; and what says
    /// `pointer-events: none` lets the pointer through, but for what in it says `auto`.
    #[cfg(feature = "test-support")]
    #[test]
    fn the_topmost_box_alone_is_pressed_and_what_it_stands_in() {
        let mut app = app();
        let heard = Rc::new(RefCell::new(Vec::new()));
        let kept = heard.clone();
        let cx = open(&mut app, move |_, _| {
            let part = |name: &'static str| {
                let heard = kept.clone();
                El::new().id(name).on(div()
                    .id(name)
                    .on_mouse_down(MouseButton::Left, move |_, _, _| {
                        heard.borrow_mut().push(name)
                    }))
            };
            let over = |el: El, left: &'static str| {
                el.style("position", "absolute")
                    .style("top", "0")
                    .style("left", left)
                    .style("width", "50px")
                    .style("height", "40px")
            };
            part("face")
                .style("position", "relative")
                .style("width", "300px")
                .style("height", "100px")
                .child(part("card").style("height", "100px"))
                .child(over(part("strip"), "0").child(over(El::new(), "50px")))
                .child(
                    over(El::new(), "100px")
                        .style("width", "150px")
                        .style("pointer-events", "none")
                        .child(over(part("fade"), "0"))
                        .child(over(part("auto"), "50px").style("pointer-events", "auto")),
                )
                .into_any_element()
        });
        let mut at = |x: f32, y: f32| {
            cx.simulate_mouse_down(inside(x, y), MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_up(inside(x, y), MouseButton::Left, Modifiers::none());
            heard.take()
        };
        assert_eq!(at(10., 10.), ["strip", "face"]);
        assert_eq!(at(60., 10.), ["strip", "face"]);
        assert_eq!(at(110., 10.), ["card", "face"]);
        assert_eq!(at(160., 10.), ["auto", "face"]);
        assert_eq!(at(210., 10.), ["card", "face"]);
        assert_eq!(at(10., 60.), ["card", "face"]);
    }

    /// What shows while its holder is hovered shows where a component draws it too, which is drawn once its holder is: the
    /// chevron of a lane's head, an IconButton.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_component_shows_as_what_holds_it_is_hovered() {
        static BOARD: Module = Module::new("board/Board/Board.module.css");
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let chevron = el(&BOARD, "collapse").id("collapse").text("chevron");
            el(&BOARD, "head")
                .id("head")
                .style("width", "200px")
                .element(chevron.into_any_element())
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        let mut shown = |x: f32| {
            cx.simulate_mouse_move(inside(x, 10.), None, Modifiers::none());
            after(Duration::from_secs(1), cx);
            after(Duration::from_secs(1), cx);
            let lines = cx.update(|window, _| crate::observe::painted_text(window));
            (lines.iter())
                .find(|line| line.text.as_ref() == "chevron")
                .map_or(0., |line| line.opacity)
        };
        assert_eq!(shown(350.), 0.);
        // Over the head's empty end, and over the chevron itself.
        assert_eq!(shown(150.), 1.);
        assert_eq!(shown(10.), 1.);
        assert_eq!(shown(350.), 0.);
    }

    /// A component drawn as an element of the tree hears the pointer as that element's rules say: the asides' × and +, whose
    /// strip lets the pointer through and gives it back to what stands in it (`.strip > *`).
    #[cfg(feature = "test-support")]
    #[test]
    fn a_component_hears_the_pointer_as_its_element_says() {
        static ASIDES: Module = Module::new("thread/Asides/Asides.module.css");
        for (rule, heard) in [("strip", true), ("", false)] {
            let mut app = app();
            let pressed = Rc::new(Cell::new(false));
            let hears = pressed.clone();
            let cx = open(&mut app, move |_, _| {
                let hears = hears.clone();
                let add = crate::primitives::IconButton::new(
                    "add",
                    crate::foundations::IconName::Plus,
                    "New aside",
                )
                .on_click(move |_, _, _| hears.set(true));
                el(&ASIDES, rule)
                    .style("width", "100px")
                    .style("pointer-events", "none")
                    .child(el(&ASIDES, "float").styling(add))
                    .into_any_element()
            });
            let add = nodes(cx)
                .into_iter()
                .find(|node| node.node.role() == Role::Button)
                .expect("the button");
            cx.simulate_click(add.bounds.center(), Modifiers::none());
            frame(cx);
            assert_eq!(pressed.get(), heard, "under {rule:?}");
        }
    }

    /// A `z-index` counts in the stacking context around it, not among siblings alone: a button in a row's cell is over
    /// the cover that follows the cell, for the eye and for the pointer, and one held in by its cell isn't.
    #[cfg(feature = "test-support")]
    #[test]
    fn stacks_by_z_index() {
        for (held_in, over) in [(false, true), (true, false)] {
            let mut app = app();
            let pressed = Rc::new(RefCell::new(Vec::new()));
            let heard = pressed.clone();
            let cx = open(&mut app, move |_, _| {
                let part = |name: &'static str, level: &'static str, colour: &'static str| {
                    let heard = heard.clone();
                    El::new()
                        .id(name)
                        .on(div()
                            .id(name)
                            .on_mouse_down(MouseButton::Left, move |_, _, _| {
                                heard.borrow_mut().push(name)
                            }))
                        .style("position", "absolute")
                        .style("inset", "0")
                        .style("z-index", level)
                        .style("background", colour)
                };
                let cell = El::new()
                    .id("cell")
                    .style("height", "40px")
                    .style("isolation", if held_in { "isolate" } else { "auto" })
                    .child(part("button", "3", "rgb(255 0 0)"));
                El::new()
                    .id("row")
                    .style("position", "relative")
                    .style("width", "100px")
                    .style("height", "40px")
                    .child(cell)
                    .child(part("cover", "1", "rgb(0 0 255)"))
                    .into_any_element()
            });
            cx.simulate_mouse_down(inside(10., 10.), MouseButton::Left, Modifiers::none());
            let on_top = if over { "button" } else { "cover" };
            assert_eq!(*pressed.borrow(), [on_top]);
            let last = cx.update(|window, _| {
                let solid = |quad: &gpui_kit::Quad| quad.background.as_solid();
                window.painted_quads().iter().rev().find_map(solid)
            });
            let red = last.is_some_and(|colour| colour.to_rgb().r > 0.5);
            assert_eq!(red, over, "{last:?}");
        }
    }

    #[test]
    fn a_colour_transition_makes_no_stacking_context() {
        let still = || Look::of(&Css::default(), 16.);
        let eased = Look {
            ran: true,
            ..still()
        };
        assert!(eased.drawn_apart() && !eased.stacks_apart());
        let faded = Look {
            opacity: 0.5,
            ..still()
        };
        assert!(faded.stacks_apart());
    }

    /// A colour sent back halfway takes half as long to return as it would have to arrive, as CSS shortens a reversal
    /// ("reversing shortening factor"): a switch let go of before it is dark isn't grey for its whole time again.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_colour_sent_back_halfway_returns_in_half_the_time() {
        let mut app = app();
        let lit = Rc::new(Cell::new(false));
        let state = lit.clone();
        let cx = open(&mut app, move |_, _| {
            let colour = if state.get() { "#141419" } else { "#1a1a1a14" };
            El::new()
                .id("switch")
                .style("width", "38px")
                .style("height", "22px")
                .style("transition", "background 400ms linear")
                .style("background", colour)
                .into_any_element()
        });
        let alpha = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| {
                let solid = |quad: &gpui_kit::Quad| quad.background.as_solid();
                (window.painted_quads().iter().rev().find_map(solid)).map_or(0., |colour| colour.a)
            })
        };
        let rest = alpha(cx);
        lit.set(true);
        after(Duration::ZERO, cx);
        after(Duration::from_millis(200), cx);
        let half = alpha(cx);
        assert!((0.45..0.65).contains(&half), "{half}");
        lit.set(false);
        after(Duration::ZERO, cx);
        after(Duration::from_millis(100), cx);
        let back = alpha(cx);
        assert!(back < half && back > rest + 0.1, "{back}");
        after(Duration::from_millis(125), cx);
        assert_eq!(alpha(cx), rest, "at rest in half the time");
    }

    /// A row whose colour has eased, as one the pointer has been over, still stacks what it holds with what the rows beside
    /// it hold: a line one of them runs into the next one's node stays under it.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_colour_that_eases_makes_no_stack() {
        let mut app = app();
        let lit = Rc::new(Cell::new(false));
        let state = lit.clone();
        let cx = open(&mut app, move |_, _| {
            let part = |name: &'static str, level: &'static str, colour: &'static str| {
                El::new()
                    .id(name)
                    .style("position", "absolute")
                    .style("inset", "0")
                    .style("z-index", level)
                    .style("background", colour)
            };
            let row = El::new()
                .id("row")
                .style("height", "40px")
                .style("transition", "background 100ms linear")
                .style(
                    "background",
                    if state.get() {
                        "rgb(0 255 0)"
                    } else {
                        "rgb(0 0 0)"
                    },
                )
                .child(part("node", "2", "rgb(255 0 0)"));
            El::new()
                .id("rows")
                .style("position", "relative")
                .style("width", "100px")
                .style("height", "40px")
                .child(part("line", "1", "rgb(0 0 255)"))
                .child(row)
                .into_any_element()
        });
        let last = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| {
                let solid = |quad: &gpui_kit::Quad| quad.background.as_solid();
                window.painted_quads().iter().rev().find_map(solid)
            })
        };
        let red = |colour: Option<Hsla>| colour.is_some_and(|colour| colour.to_rgb().r > 0.5);
        assert!(red(last(cx)), "at rest");
        lit.set(true);
        for ms in [0, 50, 50, 100] {
            after(Duration::from_millis(ms), cx);
            assert!(red(last(cx)), "{ms} ms on");
        }
    }

    /// A button's `:active` is followed where its component doesn't say it, and its `transform` eased as its
    /// `transition` says.
    #[cfg(feature = "test-support")]
    #[test]
    fn follows_the_pointer_and_eases_a_transition() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            el(&BUTTON, "button default")
                .tag("button")
                .on(div().id("button").role(Role::Button))
                .id("button")
                .observed()
                .text("Open task")
                .into_any_element()
        });
        let width =
            |cx: &mut gpui_kit::VisualTestContext| f32::from(nodes(cx)[0].bounds.size.width);
        let rest = width(cx);
        cx.simulate_mouse_down(inside(10., 10.), MouseButton::Left, Modifiers::none());
        frame(cx);
        after(tokens::PRESS * 2 + Duration::from_millis(40), cx);
        let held = width(cx);
        assert!(
            (held / rest - tokens::SCALE_PRESS).abs() < 1e-3,
            "{held} of {rest}"
        );
        cx.simulate_mouse_up(inside(10., 10.), MouseButton::Left, Modifiers::none());
        frame(cx);
        after(tokens::PRESS * 2 + Duration::from_millis(40), cx);
        assert_eq!(width(cx), rest);
    }

    /// A `width` from one length to another is eased as its `transition` says, as Switch's knob grows while it is
    /// pressed: half way there half way through.
    #[cfg(feature = "test-support")]
    #[test]
    fn eases_a_transition_of_a_size() {
        let mut app = app();
        let wide = Rc::new(std::cell::Cell::new(false));
        let now = wide.clone();
        let cx = open(&mut app, move |_, _| {
            div()
                .child(
                    seen("knob", Role::Image, "10px")
                        .style("width", if now.get() { "26px" } else { "16px" })
                        .style("transition", "width 200ms linear"),
                )
                .into_any_element()
        });
        let width =
            |cx: &mut gpui_kit::VisualTestContext| f32::from(bounds_of(cx, Role::Image).size.width);
        assert_eq!(width(cx), 16.);
        wide.set(true);
        frame(cx);
        after(Duration::from_millis(100), cx);
        let between = width(cx);
        assert!((between - 21.).abs() < 1.5, "{between}");
        after(Duration::from_millis(200), cx);
        assert_eq!(width(cx), 26.);
    }

    /// A pseudo-element's gradients are drawn, as ControlCenter's `.ghost::before` has them, and a token's is drawn as one
    /// written out: `--desk`, on `.desk`.
    #[cfg(feature = "test-support")]
    #[test]
    fn draws_the_gradients_of_a_pseudo_element_and_of_a_token() {
        static CENTER: Module = Module::new("setup/ControlCenter/ControlCenter.module.css");
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let sized = |class: &'static str| {
                El::new()
                    .id(class)
                    .class(&CENTER, class)
                    .style("width", "40px")
                    .style("height", "40px")
            };
            El::new()
                .child(sized("ghost").style("position", "relative"))
                .child(sized("desk"))
                .into_any_element()
        });
        assert_eq!(cx.update(|_, cx| super::super::gradient::kept(cx)), 2);
    }

    /// NeedLine's `.settled .title`, whose colour and whose `transition` come together, once the line has settled: a
    /// browser eases by the style the change comes to, from what it was.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_transition_that_comes_with_the_change_eases_it() {
        static LINE: Module = Module::new("home/NeedLine/NeedLine.module.css");
        let settled = Rc::new(std::cell::Cell::new(false));
        let mut app = app();
        let cx = open(&mut app, {
            let settled = settled.clone();
            move |_, _| {
                let line = El::new().id("line").class(&LINE, "line");
                let line = match settled.get() {
                    true => line.class(&LINE, "settled"),
                    false => line,
                };
                line.child(El::new().id("title").class(&LINE, "title").text("title"))
                    .into_any_element()
            }
        });
        let ink = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| window.keep_painted_text(true));
            frame(cx);
            cx.update(|window, _| crate::observe::painted_text(window)[0].color.l)
        };
        let before = ink(cx);
        settled.set(true);
        frame(cx);
        after(tokens::FAST / 4, cx);
        let between = ink(cx);
        after(tokens::FAST * 2, cx);
        let rest = ink(cx);
        assert!((rest - before).abs() > 0.05, "{before} {rest}");
        let (low, high) = (before.min(rest), before.max(rest));
        assert!(
            low + 0.01 < between && between < high - 0.01,
            "{before} {between} {rest}"
        );
    }

    /// WindowButtons' `.close:hover { color }`, over a button whose words are its holder's: they ease from the ink they
    /// inherit, not at once.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_colour_eases_from_the_one_inherited() {
        let over = Rc::new(std::cell::Cell::new(false));
        let mut app = app();
        let cx = open(&mut app, {
            let over = over.clone();
            move |_, _| {
                let close = El::new()
                    .id("close")
                    .style("transition", "color 1s linear")
                    .text("close");
                let close = match over.get() {
                    true => close.style("color", "#ffffff"),
                    false => close,
                };
                El::new()
                    .id("holder")
                    .style("color", "#000000")
                    .child(close)
                    .into_any_element()
            }
        });
        let ink = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| window.keep_painted_text(true));
            frame(cx);
            cx.update(|window, _| crate::observe::painted_text(window)[0].color.l)
        };
        assert_eq!(ink(cx), 0.);
        over.set(true);
        frame(cx);
        after(Duration::from_millis(500), cx);
        let half = ink(cx);
        assert!((half - 0.5).abs() < 0.03, "{half}");
    }

    /// TaskLaunch's `.bar` (`width: calc(var(--left) * 100%)`, `transition: width 1s linear`) and Segmented's
    /// `.dotSlot`, whose margin eases with its width: a share and a margin run from one to the other.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_share_and_a_margin_ease() {
        let left = Rc::new(std::cell::Cell::new(false));
        let mut app = app();
        let cx = open(&mut app, {
            let left = left.clone();
            move |_, _| {
                let (width, margin) = match left.get() {
                    true => ("50%", "20px"),
                    false => ("100%", "0"),
                };
                div()
                    .w(px(200.))
                    .child(
                        seen("bar", Role::Image, "2px")
                            .style("width", width)
                            .style("transition", "width 1s linear"),
                    )
                    .child(
                        seen("slot", Role::Note, "2px")
                            .style("width", "10px")
                            .style("margin-left", margin)
                            .style("transition", "width 1s linear, margin-left 1s linear"),
                    )
                    .into_any_element()
            }
        });
        let drawn = |cx: &mut gpui_kit::VisualTestContext| {
            let (bar, slot) = (bounds_of(cx, Role::Image), bounds_of(cx, Role::Note));
            let margin = f32::from(slot.origin.x - bar.origin.x);
            (f32::from(bar.size.width), margin)
        };
        assert_eq!(drawn(cx), (200., 0.));
        left.set(true);
        frame(cx);
        after(Duration::from_millis(500), cx);
        let (width, margin) = drawn(cx);
        assert!((width - 150.).abs() < 4., "{width}");
        assert!((margin - 10.).abs() < 1., "{margin}");
        after(Duration::from_millis(600), cx);
        assert_eq!(drawn(cx), (100., 20.));
    }

    /// A component drawn inside another's element through `.element()` stands where it is among that element's
    /// children: Composer's `.notice > * + * { margin-top: 4px }` reaches a second child that is a kit component.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_nested_part_stands_among_its_siblings() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(
                    el(&COMPOSER, "notice")
                        .child(seen("first", Role::Heading, "10px"))
                        .element(seen("second", Role::Image, "10px"))
                        .element(seen("third", Role::Note, "10px")),
                )
                .into_any_element()
        });
        let first = bounds_of(cx, Role::Heading);
        let second = bounds_of(cx, Role::Image);
        let third = bounds_of(cx, Role::Note);
        assert_eq!(f32::from(second.origin.y - first.origin.y), 14.);
        assert_eq!(f32::from(third.origin.y - second.origin.y), 14.);
    }

    /// A grid taller than its rows ask for, by its own `min-height` or stretched in one, shares what is over among them.
    #[test]
    fn a_grid_stretched_in_another_stretches_its_rows() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let grid = || El::new().style("display", "grid");
            let rows = grid()
                .style("gap", "8px")
                .child(grid().style("align-items", "center").child(seen(
                    "first",
                    Role::Heading,
                    "30px",
                )))
                .child(seen("second", Role::Image, "196px"));
            div()
                .w(px(300.))
                .child(grid().style("min-height", "236px").element(rows))
                .into_any_element()
        });
        let first = bounds_of(cx, Role::Heading);
        let second = bounds_of(cx, Role::Image);
        assert_eq!(f32::from(second.origin.y - first.origin.y), 38.5);
    }

    /// A row that aligns its items by their baselines (`align-items: baseline`, `align-self: baseline`) stands each
    /// item's first line on one line: words alone, a block of them, a flex container of them, a chip in a box.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_row_aligns_by_baselines() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(500.))
                .child(
                    El::new()
                        .id("row")
                        .style("display", "flex")
                        .style("align-items", "baseline")
                        .style("gap", "8px")
                        .child(El::new().style("font-size", "20px").text("Large"))
                        .child(El::new().style("font-size", "11px").text("Small"))
                        .child(
                            El::new()
                                .style("display", "flex")
                                .style("align-items", "center")
                                .style("padding", "9px 4px 2px")
                                .child(El::new().text("Flexed")),
                        )
                        .child(
                            El::new()
                                .style("display", "inline-flex")
                                .style("border", "1px solid red")
                                .child(El::tag(El::new(), "span").text("Chip")),
                        )
                        .child(
                            El::new()
                                .style("align-self", "baseline")
                                .style("padding-top", "5px")
                                .child(El::new().style("font-size", "15px").text("Selfish")),
                        ),
                )
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let painted = cx.update(|window, _| crate::observe::painted_text(window));
        let scale = cx.update(|window, _| window.scale_factor());
        // Where GPUI draws each line's baseline: from its top at a device pixel, a half up, as Chromium draws a line's
        // glyphs, and its ascent and descent there.
        let baseline_of = |words: &str| -> f32 {
            let line = (painted.iter())
                .find(|line| &*line.text == words)
                .unwrap_or_else(|| panic!("no {words:?} in {painted:?}"));
            let top = ((f32::from(line.bounds.origin.y) * scale * 64.).round() / 64. + 0.5).floor()
                / scale;
            let (height, ascent, descent) = (line.bounds.size.height, line.ascent, line.descent);
            top + f32::from(gpui_kit::baseline_in_line(
                height * scale,
                ascent * scale,
                descent * scale,
            )) / scale
        };
        let large = baseline_of("Large");
        for words in ["Small", "Flexed", "Chip", "Selfish"] {
            let baseline = baseline_of(words);
            // Each line's top at its own device pixel: as far apart as one of them, at most.
            assert!(
                (baseline - large).abs() <= 1. / scale,
                "{words:?} stands at {baseline}, \"Large\" at {large}"
            );
        }
    }

    /// Words that fit aren't cut: `text-overflow` changes nothing of the layout, so a span that cuts its words with
    /// an ellipsis is as wide as they are at its least (its min-content), and the button it is in (ProjectSwitcher's
    /// trigger, tracked closer) doesn't shrink below them in a row too narrow for it, as Chromium has it.
    #[cfg(feature = "test-support")]
    #[test]
    fn words_that_fit_are_not_cut() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(500.))
                .child(
                    El::new()
                        .id("bar")
                        .style("display", "flex")
                        .style("width", "40px")
                        .child(
                            El::new()
                                .tag("button")
                                .style("display", "inline-flex")
                                .style("align-items", "center")
                                .style("gap", "6px")
                                .style("padding", "0 7px 0 9px")
                                .style("font-size", "13px")
                                .style("font-weight", "560")
                                .style("letter-spacing", "-0.012em")
                                .child(
                                    El::tag(El::new(), "span")
                                        .style("max-width", "220px")
                                        .style("overflow", "hidden")
                                        .style("text-overflow", "ellipsis")
                                        .style("white-space", "nowrap")
                                        .text("Kestrel"),
                                )
                                .child(seen("caret", Role::Image, "11px").style("width", "11px")),
                        ),
                )
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let painted = cx.update(|window, _| crate::observe::painted_text(window));
        let words: Vec<&str> = painted.iter().map(|line| &*line.text).collect();
        assert_eq!(words, ["Kestrel"]);
        let caret = bounds_of(cx, Role::Image);
        assert_eq!(
            f32::from(caret.origin.x - painted[0].bounds.right()).round(),
            6.
        );
    }

    /// The other side of the same rule: a flex item that cuts its words with an ellipsis has no least width of its
    /// own (`min-width: auto` is 0 where it clips), so in a row with no room left for it it shrinks to nothing, not
    /// to its "…" (ProjectTabs' tab list, TaskParts' worktree row).
    #[cfg(feature = "test-support")]
    #[test]
    fn a_cut_item_shrinks_to_nothing() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(500.))
                .child(
                    El::new()
                        .id("row")
                        .style("display", "flex")
                        .style("width", "60px")
                        .style("font-size", "11.5px")
                        .child(
                            seen("cut", Role::Heading, "auto")
                                .tag("span")
                                .style("overflow", "hidden")
                                .style("text-overflow", "ellipsis")
                                .style("white-space", "nowrap")
                                .text("changelog-entry-for-your-own-host"),
                        )
                        .child(
                            seen("tail", Role::Image, "10px")
                                .style("flex", "none")
                                .style("width", "60px"),
                        ),
                )
                .into_any_element()
        });
        let cut = bounds_of(cx, Role::Heading);
        let tail = bounds_of(cx, Role::Image);
        assert_eq!(f32::from(cut.size.width), 0.);
        assert_eq!(tail.origin.x, cut.origin.x);
    }

    /// What a row has over goes to its items to the last 64th of a pixel, from the last to the first, as measured in Chromium.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_row_gives_out_all_it_has_as_chromium_does() {
        let mut app = app();
        let roles = [
            Role::Button,
            Role::Link,
            Role::Tab,
            Role::Switch,
            Role::Image,
        ];
        let cx = open(&mut app, move |_, _| {
            let item = |(at, role): (usize, Role)| {
                seen(["a", "b", "c", "d", "e"][at], role, "10px")
                    .style("min-width", "0")
                    .style("flex", if at == 0 { "2 1 64px" } else { "1 1 64px" })
            };
            (El::new()
                .style("display", "flex")
                .style("width", "336.609375px"))
            .children(roles.into_iter().enumerate().map(item))
            .into_any_element()
        });
        cx.simulate_scale_factor_change(1.);
        frame(cx);
        // 1063 of them over: a sixth is 177.17, and the first has what the others leave.
        let over = roles.map(|role| (f32::from(bounds_of(cx, role).size.width) - 64.) * 64.);
        assert_eq!(over, [355., 177., 177., 177., 177.]);
    }

    /// Words that fade in are set in their line, each as faint as it has come: no box of its own, which would drop the space
    /// after it.
    #[cfg(feature = "test-support")]
    #[test]
    fn words_that_fade_in_stay_in_their_line() {
        static SCENES: Module = Module::new("screens/Welcome/Scenes.module.css");
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let word = |word: &'static str| el(&SCENES, "word").tag("span").text(word);
            (El::new().tag("p").id("said"))
                .child(word("One "))
                .child(word("task."))
                .into_any_element()
        });
        after(Duration::from_millis(100), cx);
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let lines = cx.update(|window, _| crate::observe::painted_text(window));
        let said: Vec<String> = lines.iter().map(|line| line.text.to_string()).collect();
        assert_eq!(said, ["One task."]);
        // Each frame of theirs is drawn, up to the last.
        after(Duration::from_millis(400), cx);
        let inks = cx.update(|window, _| crate::observe::painted_text(window));
        let last = inks.last().expect("the words, come in");
        assert_eq!(last.color.a, 1.);
    }

    /// A component drawn as a flex item through `.element()` (a field in a row) is laid out by the flex its own
    /// `El` sets, as a browser lays out the element that stands in its place: `flex: 1` beside a box that doesn't
    /// grow, and a basis of its own.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_foreign_flex_item_takes_its_basis() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(500.))
                .child(
                    El::new()
                        .id("row")
                        .style("display", "flex")
                        .style("width", "300px")
                        .element(
                            seen("field", Role::Heading, "10px")
                                .style("flex", "1")
                                .style("min-width", "0"),
                        )
                        .element(seen("based", Role::Note, "10px").style("flex", "0 0 50px"))
                        .child(
                            seen("fixed", Role::Image, "10px")
                                .style("width", "100px")
                                .style("flex", "none"),
                        ),
                )
                .into_any_element()
        });
        assert_eq!(f32::from(bounds_of(cx, Role::Note).size.width), 50.);
        assert_eq!(f32::from(bounds_of(cx, Role::Heading).size.width), 150.);
    }

    /// An `inline-block` among words sits in their line as a box of its own: its words on the line's baseline, its
    /// padding and border round them; one with no words stands on the baseline by its bottom, as Chromium has it.
    #[cfg(feature = "test-support")]
    #[test]
    fn an_inline_block_sits_on_the_baseline() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(400.))
                .child(
                    El::new()
                        .id("para")
                        .tag("p")
                        .text("Before ")
                        .child(
                            seen("chip", Role::Note, "auto")
                                .tag("span")
                                .style("display", "inline-block")
                                .style("padding", "4px 6px")
                                .style("border", "1px solid red")
                                .text("chip"),
                        )
                        .text(" between ")
                        .child(
                            seen("square", Role::Image, "10px")
                                .tag("span")
                                .style("display", "inline-block")
                                .style("width", "10px"),
                        )
                        .text(" after"),
                )
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let painted = cx.update(|window, _| crate::observe::painted_text(window));
        let line = |words: &str| {
            (painted.iter())
                .find(|line| line.text.contains(words))
                .unwrap_or_else(|| panic!("no {words:?} in {painted:?}"))
                .clone()
        };
        let (words, chip_words) = (line("Before"), line("chip"));
        let baseline = words.bounds.origin.y + words.baseline;
        assert!((chip_words.bounds.origin.y + chip_words.baseline - baseline).abs() < px(0.51));
        let chip = bounds_of(cx, Role::Note);
        // Its box: its words' line, and 4px of padding and 1px of border above and below them.
        assert_eq!(chip.size.height, chip_words.bounds.size.height + px(10.));
        assert_eq!(chip_words.bounds.origin.x - chip.origin.x, px(7.));
        let square = bounds_of(cx, Role::Image);
        assert!(
            (square.bottom() - baseline).abs() < px(0.51),
            "{square:?} on {baseline:?}"
        );
    }

    /// A grid places its items by the names of its `grid-template-areas`, by `grid-area`'s lines, and takes its
    /// rows and columns from `grid-template`'s.
    #[cfg(feature = "test-support")]
    #[test]
    fn grids_place_by_area() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(
                    El::new()
                        .id("grid")
                        .style("display", "grid")
                        .style("grid-template", "20px 30px / 100px 50px")
                        .style("grid-template-areas", "'title done' 'at done'")
                        .child(seen("at", Role::Heading, "auto").style("grid-area", "at"))
                        .child(seen("done", Role::Image, "auto").style("grid-area", "done"))
                        .child(seen("title", Role::Note, "auto").style("grid-area", "title"))
                        .child(
                            seen("over", Role::Article, "auto")
                                .style("grid-area", "1 / 1 / span 2 / 2"),
                        ),
                )
                .into_any_element()
        });
        let title = bounds_of(cx, Role::Note);
        let at = bounds_of(cx, Role::Heading);
        let done = bounds_of(cx, Role::Image);
        let over = bounds_of(cx, Role::Article);
        let size =
            |bounds: Bounds<Pixels>| (f32::from(bounds.size.width), f32::from(bounds.size.height));
        assert_eq!(size(title), (100., 20.));
        assert_eq!(f32::from(at.origin.y - title.origin.y), 20.);
        assert_eq!(size(at), (100., 30.));
        assert_eq!(f32::from(done.origin.x - title.origin.x), 100.);
        assert_eq!(size(done), (50., 50.));
        assert_eq!(over.origin, title.origin);
        assert_eq!(size(over), (100., 50.));
    }

    /// `grid-template-areas` makes a row of each it names, an empty one too: KeptRow's third, for what went wrong,
    /// holds nothing while nothing has, and still has the gap before it.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_grid_has_every_row_its_areas_name() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(
                    seen("grid", Role::Article, "auto")
                        .style("display", "grid")
                        .style("grid-template-columns", "minmax(0, 1fr) auto")
                        .style(
                            "grid-template-areas",
                            "'title done' 'at done' 'error error'",
                        )
                        .style("gap", "2px 8px")
                        .child(seen("title", Role::Note, "20px").style("grid-area", "title"))
                        .child(seen("at", Role::Heading, "10px").style("grid-area", "at")),
                )
                .into_any_element()
        });
        let grid = bounds_of(cx, Role::Article);
        let at = bounds_of(cx, Role::Heading);
        assert_eq!(f32::from(at.top() - grid.top()), 22.);
        // Two rows of 20 and 10, an empty third, and a gap of 2 before each of the last two.
        assert_eq!(f32::from(grid.size.height), 34.);
    }

    /// Lists as the browser's own sheet sets them: a list's padding for its markers, and each item's `::marker`
    /// outside it, on its first line: a disc, or in a list in a list a circle, drawn as Chromium draws them, a shape
    /// a third of the ascent across, two thirds of it and 7px before the content; or its number, which the web's
    /// capture doesn't read as a line of text and neither does a test.
    #[cfg(feature = "test-support")]
    #[test]
    fn lists_have_markers() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(
                    El::new()
                        .id("lists")
                        .child(seen("edge", Role::Article, "1px"))
                        .child(
                            El::new()
                                .tag("ul")
                                .child(El::new().tag("li").style("padding-top", "10px").text("one"))
                                .child(El::new().tag("li").child(
                                    El::new().tag("ul").child(El::new().tag("li").text("two")),
                                )),
                        )
                        .child(
                            El::new()
                                .tag("ol")
                                .child(El::new().tag("li").text("three"))
                                .child(El::new().tag("li").child(seen(
                                    "four",
                                    Role::Image,
                                    "10px",
                                ))),
                        ),
                )
                .into_any_element()
        });
        let four = bounds_of(cx, Role::Image);
        let edge = bounds_of(cx, Role::Article).origin.x;
        assert_eq!(f32::from(four.origin.x - edge), 40.);
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let painted = cx.update(|window, _| crate::observe::painted_text(window));
        let words: Vec<&str> = painted.iter().map(|line| &*line.text).collect();
        assert_eq!(words, ["one", "two", "three"]);
        let (quads, scale) = cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
        // Each shape once, however many pieces its round corners are painted in.
        let mut shapes: Vec<&gpui_kit::Quad> = Vec::new();
        for quad in &quads {
            let size = quad.bounds.size;
            if size.width == size.height
                && size.width.as_f32() / scale < 10.
                && shapes.iter().all(|shape| shape.bounds != quad.bounds)
            {
                shapes.push(quad);
            }
        }
        // A disc for each item of the list, the second's on the line of the list in it; a circle for that list's.
        assert_eq!(shapes.len(), 3, "{shapes:?}");
        let at = |length: gpui_kit::ScaledPixels| length.as_f32() / scale;
        for (shape, line, start) in [
            (shapes[0], &painted[0], 40.),
            (shapes[1], &painted[1], 40.),
            (shapes[2], &painted[1], 80.),
        ] {
            let stroke = at(shape.border_widths.left);
            let ascent = f32::from(line.ascent * scale).round();
            let (offset, side) = (
                (ascent * 2. / 3.).floor(),
                ((ascent * 2. / 3.).floor() + 1.) / 2.,
            );
            let device = |length: f32| length.floor() / scale;
            // A circle's stroke is along its edge, half of it outside.
            let out = stroke / 2.;
            assert_eq!(at(shape.bounds.size.width), device(side) + 2. * out);
            // Its box is drawn from a whole pixel, which half a line of one isn't on.
            let off = at(shape.bounds.origin.x) - f32::from(edge);
            assert!((off - (start - device(offset) - 7. / scale - out)).abs() <= out);
            // Where GPUI draws the line's baseline: from its top at a device pixel, a half up.
            let drawn_top = ((f32::from(line.bounds.origin.y) * scale * 64.).round() / 64. + 0.5)
                .floor()
                / scale;
            let baseline = drawn_top
                + f32::from(gpui_kit::baseline_in_line(
                    line.bounds.size.height * scale,
                    line.ascent * scale,
                    line.descent * scale,
                )) / scale;
            let top = baseline - device(ascent) + device(3. * (ascent - offset) / 2.) - out;
            assert!((at(shape.bounds.origin.y) - top).abs() <= out);
        }
        // The discs are filled, the circle stroked.
        assert_eq!(shapes[0].border_widths.left, gpui_kit::ScaledPixels(0.));
        assert_ne!(shapes[2].border_widths.left, gpui_kit::ScaledPixels(0.));
    }

    /// An inline element that carries a role (DictationTray's `<output>`, a live region among its words) stands in
    /// its line as an inline box, the words before and after it on the same line.
    #[cfg(feature = "test-support")]
    #[test]
    fn an_inline_element_with_a_role_stays_in_its_line() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(
                    El::new()
                        .id("head")
                        .tag("p")
                        .child(seen("words", Role::Heading, "20px"))
                        .text("Before ")
                        .child(
                            El::new()
                                .tag("output")
                                .on(div().id("live").role(Role::Status))
                                .observed()
                                .text("Listening"),
                        )
                        .text(" after"),
                )
                .into_any_element()
        });
        let block = bounds_of(cx, Role::Heading);
        let live = bounds_of(cx, Role::Status);
        // Under the block before it, on the line, after "Before ".
        assert!(live.origin.y >= block.bottom() && live.origin.y < block.bottom() + px(8.));
        assert!(live.origin.x > block.origin.x + px(30.), "{live:?}");
    }

    /// A span that holds a box (a list of names, each with its mark) is still a span of its block's lines: its
    /// words and the words around it are one line, the box among them, not a box with lines of its own.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_span_holds_boxes_in_its_line() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.update(|window, _| window.keep_painted_text(true));
        let seen = Rc::new(RefCell::new(None));
        let mark = seen.clone();
        cx.draw(
            gpui_kit::point(px(0.), px(0.)),
            gpui_kit::size(px(400.), px(200.)).map(gpui_kit::AvailableSpace::Definite),
            move |_, _| {
                let mark = gpui_kit::canvas(
                    move |bounds, _, _| *mark.borrow_mut() = Some(bounds),
                    |_, _, _, _| {},
                )
                .w(px(20.))
                .h(px(10.));
                div().w(px(300.)).child(
                    El::new().tag("p").text("Before ").child(
                        El::new()
                            .tag("span")
                            .text("in ")
                            .child(El::new().tag("span").inline(mark))
                            .text(" after"),
                    ),
                )
            },
        );
        // Each element the engine draws takes the lines painted inside it, which the record gives back.
        let lines = cx.update(|window, _| crate::observe::painted_text(window));
        let words: Vec<&str> = lines.iter().map(|line| line.text.as_ref()).collect();
        assert_eq!(words, ["Before in after"]);
        let mark = seen.borrow().expect("the box was drawn");
        let line = lines[0].bounds;
        assert!(
            mark.left() > line.left() + px(40.) && mark.right() < line.right(),
            "{mark:?} in {line:?}"
        );
        assert!(
            mark.top() >= line.top() && mark.bottom() <= line.bottom(),
            "{mark:?} in {line:?}"
        );
    }

    /// Words that are each a part of their own, as each moves alone, are each a box, and the space each ends with still parts it from the next: the
    /// first run's coordinator says its reply so, a word at a time.
    #[cfg(feature = "test-support")]
    #[test]
    fn words_drawn_as_boxes_keep_the_spaces_between_them() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.update(|window, _| window.keep_painted_text(true));
        cx.draw(
            gpui_kit::point(px(0.), px(0.)),
            gpui_kit::size(px(400.), px(200.)).map(gpui_kit::AvailableSpace::Definite),
            |_, _| {
                let word = |at: usize, text: &'static str| {
                    let word = El::new().tag("span").id(("word", at));
                    word.text(text)
                };
                let reply = El::new().tag("p").child(word(0, "One "));
                div()
                    .w(px(300.))
                    .child(reply.child(word(1, "task. ")).child(word(2, "Opus")))
            },
        );
        let lines = cx.update(|window, _| crate::observe::painted_text(window));
        let said: Vec<&str> = lines.iter().map(|line| line.text.trim()).collect();
        assert_eq!(said, ["One", "task.", "Opus"]);
        for pair in lines.windows(2) {
            let gap = pair[1].bounds.left() - pair[0].bounds.right();
            assert!(gap > px(2.) && gap < px(12.), "{gap:?} between {pair:?}");
        }
    }

    /// A `<br>` ends its line, in a block's words or in a span's among them; one at the end of a block ends no other.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_break_ends_its_line() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.update(|window, _| window.keep_painted_text(true));
        cx.draw(
            gpui_kit::point(px(0.), px(0.)),
            gpui_kit::size(px(400.), px(200.)).map(gpui_kit::AvailableSpace::Definite),
            |_, _| {
                let br = || El::new().tag("br");
                let p = || {
                    El::new()
                        .tag("p")
                        .style("font-size", "13px")
                        .style("line-height", "20px")
                };
                div()
                    .w(px(300.))
                    .child(p().text("one ").child(br()).text(" two"))
                    .child(
                        p().child(El::new().tag("b").text("three").child(br()).text("four"))
                            .child(br()),
                    )
                    .child(p().text("five"))
            },
        );
        let lines = cx.update(|window, _| crate::observe::painted_text(window));
        let said: Vec<&str> = lines.iter().map(|line| &*line.text).collect();
        assert_eq!(said, ["one", "two", "three", "four", "five"]);
        let tops: Vec<f32> = (lines.iter())
            .map(|line| f32::from(line.bounds.top()))
            .collect();
        // Each line of the blocks with a break in them is 20px under the one before.
        for (at, top) in tops[..4].iter().enumerate() {
            assert_eq!(*top, tops[0] + 20. * at as f32, "{tops:?}");
        }
        // The block after is words alone, set by GPUI's own text, whose line is recorded from its own top: under four
        // lines, so the break at the end of the block before made none.
        assert_eq!(tops[4], 80., "{tops:?}");
    }

    /// `border-radius: inherit` takes its parent's corners, and `filter: brightness()` washes black over the box, in
    /// its own.
    #[cfg(feature = "test-support")]
    #[test]
    fn takes_its_parents_corners_and_darkens_in_its_own() {
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            El::new()
                .style("width", "100px")
                .child(
                    El::new().style("border-radius", "8px").child(
                        El::new()
                            .style("border-radius", "inherit")
                            .style("height", "40px")
                            .style("filter", "brightness(0.75)")
                            .style("background", "red"),
                    ),
                )
                .into_any_element()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let (quads, scale) = cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
        let rounded = |ink: Hsla| {
            quads.iter().any(|quad| {
                quad.background == ink.into() && quad.corner_radii.top_left.as_f32() / scale == 8.
            })
        };
        assert!(rounded(gpui_kit::hsla(0., 1., 0.5, 1.)), "the box");
        assert!(rounded(gpui_kit::black().opacity(0.25)), "the wash over it");
    }

    /// `filter: saturate()` takes of the colour of all it holds, one in another of what is left, and nothing beside it.
    #[cfg(feature = "test-support")]
    #[test]
    fn what_it_holds_has_the_colour_its_filter_leaves() {
        let mut app = app();
        let red = || {
            El::new()
                .style("width", "100px")
                .style("height", "20px")
                .style("background", "rgb(255, 0, 0)")
        };
        let cx = open(&mut app, move |_, _| {
            El::new()
                .child(
                    El::new()
                        .style("filter", "saturate(0.6)")
                        .child(red())
                        .child(El::new().style("filter", "grayscale(1)").child(red())),
                )
                .child(red())
                .into_any_element()
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let drawn: Vec<[u32; 3]> = cx.update(|window, _| {
            (window.painted_quads().iter())
                .filter_map(|quad| quad.background.as_solid())
                .map(|colour| {
                    let gpui_kit::Rgba { r, g, b, .. } = colour.to_rgb();
                    [r, g, b].map(|channel| (channel * 255.).round() as u32)
                })
                .collect()
        });
        // As Chromium draws them.
        assert_eq!(drawn, [[175, 22, 22], [54, 54, 54], [255, 0, 0]]);
    }

    /// A span that says `opacity` fades its own words, and a span inside it is faded by both, as Chromium paints
    /// them: `<span style="opacity: .5">` at half, and `opacity: .5` inside it at a quarter.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_span_fades_its_words_by_its_opacity() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.update(|window, _| window.keep_painted_text(true));
        cx.draw(
            gpui_kit::point(px(0.), px(0.)),
            gpui_kit::size(px(400.), px(200.)).map(gpui_kit::AvailableSpace::Definite),
            |_, _| {
                let span = || El::new().tag("span").style("opacity", "0.5");
                div()
                    .w(px(300.))
                    .child(El::new().tag("p").child(El::new().tag("span").text("full")))
                    .child(El::new().tag("p").child(span().text("half")))
                    .child(
                        El::new()
                            .tag("p")
                            .child(span().child(span().text("quarter"))),
                    )
            },
        );
        let lines = cx.update(|window, _| crate::observe::painted_text(window));
        let alpha = |words: &str| {
            let line = (lines.iter().find(|line| line.text.as_ref() == words)).expect("its line");
            line.color.a * line.opacity
        };
        let full = alpha("full");
        assert!(full > 0., "{full}");
        assert!((alpha("half") - full * 0.5).abs() < 1e-4);
        assert!((alpha("quarter") - full * 0.25).abs() < 1e-4);
    }

    /// A component given a `className` that says no `display` keeps its own: TaskHeader's `.track` sizes the
    /// StepTrack it styles, which stays the grid its module makes it, its steps side by side, and `.track i`
    /// reaches the bars inside it.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_styled_component_keeps_its_own_display() {
        use crate::{
            foundations::TrackStep,
            primitives::{StepTrack, TrackItem},
        };
        static HEADER: Module = Module::new("chrome/TaskHeader/TaskHeader.module.css");
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let steps = [TrackStep::Done, TrackStep::Next]
                .map(|state| TrackItem {
                    label: "Step".into(),
                    state,
                })
                .to_vec();
            div()
                .flex()
                .child(el(&HEADER, "track").styling(StepTrack::new("track", steps)))
                .into_any_element()
        });
        let steps: Vec<Bounds<Pixels>> = (nodes(cx).into_iter())
            .filter(|node| node.node.role() == Role::ListItem)
            .map(|node| node.bounds)
            .collect();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].top(), steps[1].top(), "{steps:?}");
        assert_eq!(steps[0].size.width, px(20.), "{steps:?}");
        assert_eq!(steps[1].left(), steps[0].right() + px(4.), "{steps:?}");
        assert_eq!(steps[0].size.height, px(3.), "{steps:?}");
    }

    /// What a host is called, it is called too, for what the engine keeps of it from frame to frame, unless it is
    /// given a name of its own.
    #[test]
    fn an_element_goes_by_its_hosts_id() {
        let host = || div().id("host");
        assert_eq!(El::new().on(host()).id, Some("host".into()));
        assert_eq!(El::new().id("own").on(host()).id, Some("own".into()));
        assert_eq!(El::new().on(host()).id("own").id, Some("own".into()));
    }

    /// A row sized to what it holds, in a column that aligns to its start, is no wider than the column: its items
    /// wrap onto another line (vendor patch 0033).
    #[cfg(feature = "test-support")]
    #[test]
    fn a_row_that_shrinks_to_fit_wraps_in_the_room_there_is() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let item = || El::new().style("width", "40px").style("height", "10px");
            El::new()
                .style("display", "flex")
                .style("flex-direction", "column")
                .style("align-items", "flex-start")
                .style("width", "100px")
                .child(
                    El::new()
                        .id("row")
                        .on(div().id("row").role(Role::Group))
                        .observed()
                        .style("display", "flex")
                        .style("flex-wrap", "wrap")
                        .child(item())
                        .child(item())
                        .child(item()),
                )
                .into_any_element()
        });
        let row = bounds_of(cx, Role::Group);
        assert!(row.size.width <= px(100.), "{:?}", row.size);
        assert_eq!(row.size.height, px(20.));
    }

    /// `padding-inline: min(14px, 12%)` of a container is the length where there is room for it, and the share of
    /// the room it fills where there is not.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_containers_padding_is_the_lesser_of_a_length_and_a_share() {
        let inset = |width: &'static str| {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                El::new()
                    .style("width", width)
                    .child(
                        El::new()
                            .id("container")
                            .on(div().id("container").role(Role::Group))
                            .observed()
                            .style("container-type", "inline-size")
                            .style("padding-inline", "min(14px, 12%)")
                            .child(seen("inside", Role::Image, "10px")),
                    )
                    .into_any_element()
            });
            // Its width is measured as it is drawn: what goes by it is there the frame after.
            frame(cx);
            frame(cx);
            f32::from(bounds_of(cx, Role::Image).left() - bounds_of(cx, Role::Group).left())
        };
        assert_eq!(inset("300px"), 14.);
        assert!((inset("50px") - 6.).abs() < 0.02, "{}", inset("50px"));
    }

    /// A container is laid out twice before it first shows, by its own width the second time; another of its classes is taken
    /// to be as wide, so where it is, or where what it holds is the same, it is laid out once. And one that only grows down the page isn't laid out again, as no
    /// query of it goes by its height.
    #[test]
    fn a_new_container_starts_as_wide_as_the_last_of_its_classes() {
        let at = Rc::new(Cell::new((0usize, 540., 100.)));
        let drawn = Rc::new(Cell::new(0));
        let mut app = app();
        let cx = open(&mut app, {
            let (at, drawn) = (at.clone(), drawn.clone());
            move |_, _| {
                drawn.set(drawn.get() + 1);
                static CARD: Module = Module::new("board/BoardCard/BoardCard.module.css");
                let (which, width, height) = at.get();
                El::new()
                    .style("width", format!("{width}px"))
                    .child(
                        el(&TABS, "body")
                            .id(("container", which))
                            .style("container-type", "inline-size")
                            // It isn't shown in one 180px wide or less.
                            .child(el(&CARD, "kind"))
                            .child(El::new().style("height", format!("{height}px"))),
                    )
                    .into_any_element()
            }
        });
        let mut draws = |which, width, height| {
            at.set((which, width, height));
            let before = drawn.get();
            frame(cx);
            drawn.get() - before
        };
        draws(0, 540., 100.);
        assert_eq!(draws(0, 540., 100.), 1);
        assert_eq!(draws(1, 540., 100.), 1, "as wide as the one before");
        assert_eq!(draws(2, 300., 100.), 1, "the same to what it holds");
        assert_eq!(draws(3, 170., 100.), 2, "of another width");
        assert_eq!(draws(3, 170., 400.), 1, "taller alone");
    }

    /// What is pressed is let go of though a control in it keeps the click to itself: RepositoryPick's row, with a
    /// checkbox in it.
    #[cfg(feature = "test-support")]
    #[test]
    fn what_is_pressed_is_let_go_of_when_what_it_holds_takes_the_click() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            el(&BUTTON, "button default")
                .on(div().id("row").role(Role::Group))
                .observed()
                .child(
                    El::new()
                        .on(div()
                            .id("tick")
                            .role(Role::CheckBox)
                            .on_click(|_, _, cx| cx.stop_propagation()))
                        .observed()
                        .style("width", "20px")
                        .style("height", "20px"),
                )
                .into_any_element()
        });
        let settle = Duration::from_millis(40) + tokens::PRESS * 2;
        let rest = bounds_of(cx, Role::Group).size.width;
        let at = bounds_of(cx, Role::CheckBox).center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        frame(cx);
        after(settle, cx);
        assert!(bounds_of(cx, Role::Group).size.width < rest);
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        frame(cx);
        after(settle, cx);
        assert_eq!(bounds_of(cx, Role::Group).size.width, rest);
    }

    /// A button made taller than its words has them in its middle.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_tall_buttons_words_stand_in_its_middle() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            El::new()
                .tag("button")
                .style("height", "40px")
                .style("padding", "0")
                .style("line-height", "20px")
                .text("All four")
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let line = cx.update(|window, _| crate::observe::painted_text(window).remove(0));
        let button = line.bounds.origin.y - crate::harness::inside(0., 0.).y;
        assert_eq!(button, px(10.));
    }

    /// A `<button>` that is `display: block` with no width is as wide as what it holds, not as its container, as
    /// a browser sizes it; `margin: 0 auto` centres it. One with a width keeps it.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_block_button_fits_its_content() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let button = |id: &'static str, role: Role| {
                El::new()
                    .tag("button")
                    .id(id)
                    .on(div().id(id).role(role))
                    .observed()
                    .style("display", "block")
                    .style("max-width", "200px")
                    .style("margin", "0 auto")
                    .style("padding", "0")
                    .style("border", "0")
                    .child(El::new().style("width", "80px").style("height", "10px"))
            };
            div()
                .w(px(300.))
                .child(
                    El::new()
                        .child(button("fits", Role::Button))
                        .child(button("wide", Role::Link).style("width", "100%")),
                )
                .into_any_element()
        });
        let fits = bounds_of(cx, Role::Button);
        let wide = bounds_of(cx, Role::Link);
        assert_eq!(fits.size.width, px(80.), "as wide as what it holds");
        assert_eq!(fits.left() - wide.left(), px(60.), "centred by its margins");
        assert_eq!(wide.size.width, px(200.), "a width said is kept");
    }

    /// Words that may break anywhere still don't wrap where their block says `white-space: nowrap`: NeedLine's
    /// command, a `<code>` whose `overflow-wrap: anywhere` breaks a long path, is one line in a brief that cuts it
    /// short with "…".
    #[cfg(feature = "test-support")]
    #[test]
    fn words_that_break_anywhere_keep_to_a_line_that_does_not_wrap() {
        let mut app = app();
        let cx = app.add_empty_window();
        cx.update(|window, _| window.keep_painted_text(true));
        cx.draw(
            gpui_kit::point(px(0.), px(0.)),
            gpui_kit::size(px(400.), px(200.)).map(gpui_kit::AvailableSpace::Definite),
            |_, _| {
                div().w(px(200.)).child(
                    El::new()
                        .tag("p")
                        .style("overflow", "hidden")
                        .style("text-overflow", "ellipsis")
                        .style("white-space", "nowrap")
                        .child(
                            El::new()
                                .tag("code")
                                .style("overflow-wrap", "anywhere")
                                .on(div().id("command"))
                                .text("pnpm --filter gateway exec vitest run src/routes/limits.test.ts"),
                        ),
                )
            },
        );
        let lines = cx.update(|window, _| crate::observe::painted_text(window));
        let words: Vec<&str> = lines.iter().map(|line| line.text.as_ref()).collect();
        assert_eq!(words.len(), 1, "{words:?}");
        assert!(words[0].ends_with('…'), "{words:?}");
    }

    /// `overflow-wrap: break-word` breaks a word too wide for its line, as `anywhere` does, but a flex item of it is
    /// never narrower than its longest word: only `anywhere` counts a letter in the least width it has.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_word_that_breaks_counts_whole_in_the_least_width_of_what_holds_it() {
        // The least width of what holds the words, in a row too narrow for them; and how many lines they take in a
        // block as narrow. With a span among them they are the kit's own lines, and without one GPUI's.
        let drawn = |wrap: &'static str, span: bool| {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let words = |id: &'static str, role: Role| {
                    let words = El::new()
                        .style("overflow-wrap", wrap)
                        .style("line-height", "20px")
                        .on(div().id(id).role(role))
                        .observed();
                    match span {
                        true => words.child(El::new().tag("b").text("idempotencykey")),
                        false => words.text("idempotencykey"),
                    }
                };
                div()
                    .w(px(40.))
                    .child(
                        El::new()
                            .style("display", "flex")
                            .child(words("item", Role::Button)),
                    )
                    .child(words("block", Role::Link))
                    .into_any_element()
            });
            let item = f32::from(bounds_of(cx, Role::Button).size.width);
            let block = f32::from(bounds_of(cx, Role::Link).size.height);
            (item, (block / 20.).round())
        };
        for span in [false, true] {
            let (normal, one) = drawn("normal", span);
            let (whole, lines) = drawn("break-word", span);
            let (shrunk, same) = drawn("anywhere", span);
            assert!(normal > 60. && one == 1., "{normal} {one}");
            assert_eq!(whole, normal, "as wide as its word");
            assert_eq!(shrunk, 40., "as narrow as its row");
            assert!(lines > 1. && lines == same, "{lines} {same}");
        }
    }

    /// A link among words that was given a name of its own keeps it: its words name it only where nothing else has,
    /// as a button's label from its pressable does.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_named_link_among_words_keeps_its_name() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(110.))
                .child(
                    El::new()
                        .tag("p")
                        .text("Read the ")
                        .child(
                            El::new()
                                .tag("a")
                                .on(div()
                                    .id("plan")
                                    .role(Role::Link)
                                    .aria_label("Open the plan"))
                                .observed()
                                .text("plan for the week"),
                        )
                        .text(" now"),
                )
                .into_any_element()
        });
        frame(cx);
        let link = (nodes(cx).into_iter())
            .find(|node| node.node.role() == Role::Link)
            .expect("the link's node");
        assert_eq!(link.node.label(), Some("Open the plan"));
    }

    /// A link among words (Markdown's `<a>`, Fold's, a citation's) is a span of their lines: its words break with
    /// theirs, and its host is a node of its own with its role, named by its words, over its box on its first line,
    /// which a press on it reaches.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_link_among_words_is_a_span_of_their_lines() {
        let mut app = app();
        let pressed = crate::harness::Count::default();
        let count = pressed.clone();
        let cx = open(&mut app, move |_, _| {
            let count = count.clone();
            div()
                .w(px(110.))
                .child(
                    El::new()
                        .id("para")
                        .tag("p")
                        .text("Read the ")
                        .child(
                            El::new()
                                .tag("a")
                                .attr("href", "https://althar.dev/plan")
                                .style("color", "blue")
                                .on(div()
                                    .id("plan")
                                    .role(Role::Link)
                                    .on_click(move |_, _, _| count.bump()))
                                .observed()
                                .text("plan for the week"),
                        )
                        .text(" now"),
                )
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let painted = cx.update(|window, _| crate::observe::painted_text(window));
        let words: Vec<&str> = painted.iter().map(|line| &*line.text).collect();
        assert!(words[0].starts_with("Read the plan"), "{words:?}");
        let link = (nodes(cx).into_iter())
            .find(|node| node.node.role() == Role::Link)
            .expect("the link's node");
        assert_eq!(link.node.label(), Some("plan for the week"));
        assert_eq!(link.node.url(), Some("https://althar.dev/plan"));
        let first = &painted[0];
        // Its box is its words' content area on the line: their ascent above the line's baseline.
        let baseline = first.bounds.origin.y + first.baseline;
        assert!(
            (link.bounds.origin.y + first.ascent - baseline).abs() < px(0.51),
            "{:?} {first:?}",
            link.bounds
        );
        // It wraps, and its box is all of it, as a browser boxes a link on two lines: from its first line's words
        // to its last's, across from where its second line starts to where its first ends.
        let second = &painted[1];
        assert_eq!(
            link.bounds.left(),
            second.bounds.left(),
            "{:?}",
            link.bounds
        );
        assert!(
            link.bounds.right() <= first.bounds.right() + px(0.5),
            "{:?}",
            link.bounds
        );
        assert!(
            link.bounds.bottom() > second.bounds.origin.y + second.baseline,
            "{:?} {second:?}",
            link.bounds
        );
        // Pressed on its words on the first line.
        let on_words = gpui_kit::point(
            first.bounds.right() - px(4.),
            first.bounds.origin.y + first.baseline - px(3.),
        );
        crate::harness::click(on_words, cx);
        assert_eq!(pressed.get(), 1);
    }

    /// `calc()` of a percentage and px, as Composer's `.floats` sets on what floats above it (`bottom: calc(100% +
    /// 8px)`): the share of the containing block and the px both, for an inset of what is placed absolutely and for
    /// a move.
    #[cfg(feature = "test-support")]
    #[test]
    fn calc_of_a_share_and_px_resolves() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .pt(px(100.))
                .child(
                    El::new()
                        .id("outer")
                        .style("position", "relative")
                        .style("height", "50px")
                        .child(seen("base", Role::Heading, "50px"))
                        .child(
                            seen("floats", Role::Image, "10px")
                                .style("position", "absolute")
                                .style("left", "0")
                                .style("width", "40px")
                                .style("bottom", "calc(100% + 8px)"),
                        )
                        .child(
                            seen("moved", Role::Note, "10px")
                                .style("position", "absolute")
                                .style("top", "0")
                                .style("left", "0")
                                .style("width", "40px")
                                .style("transform", "translateX(calc(50% - 2px))"),
                        ),
                )
                .into_any_element()
        });
        let base = bounds_of(cx, Role::Heading);
        let floats = bounds_of(cx, Role::Image);
        let moved = bounds_of(cx, Role::Note);
        assert_eq!(f32::from(base.origin.y - floats.bottom()), 8.);
        assert_eq!(f32::from(moved.origin.x - base.origin.x), 18.);
    }

    /// A size of `calc()` of a share and px is laid out by both, and takes the place of the one declared before it: a
    /// row as wide as its box and the gutters its margins reach into, and a `min-height` of 46% of 200px and 38px.
    #[cfg(feature = "test-support")]
    #[test]
    fn calc_of_a_share_and_px_is_laid_out_by_both() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .pl(px(50.))
                .child(
                    El::new()
                        .id("outer")
                        .style("height", "200px")
                        .child(seen("edge", Role::Heading, "10px"))
                        .child(
                            seen("row", Role::Image, "10px")
                                .style("width", "calc(100% + 16px)")
                                .style("margin", "0 -8px"),
                        )
                        .child(
                            seen("tall", Role::Note, "auto")
                                .style("min-height", "30px")
                                .style("min-height", "calc(46% + 38px)"),
                        ),
                )
                .into_any_element()
        });
        let edge = bounds_of(cx, Role::Heading);
        let row = bounds_of(cx, Role::Image);
        let tall = bounds_of(cx, Role::Note);
        assert_eq!(f32::from(row.origin.x - edge.origin.x), -8.);
        assert_eq!(f32::from(row.size.width - edge.size.width), 16.);
        assert_eq!(f32::from(tall.size.height), 130.);
    }

    /// `box-sizing: content-box`: a size is the content box's, the padding and the border added around it, so a row
    /// `width: 100%` with a padding either side and as much negative margin reaches into its parent's gutters
    /// (ChangeSet's `.line`, Evidence's `.row`), and a `min-height` is that of what it holds. Chromium gives the row
    /// below 316 by 38, 8 px left of its parent's edge, as a block's child, a flex item and a grid item.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_content_box_adds_its_padding_to_its_sizes() {
        let row = |id: &'static str, role: Role| {
            seen(id, role, "auto")
                .style("box-sizing", "content-box")
                .style("width", "100%")
                .style("min-height", "28px")
                .style("margin", "0 -8px")
                .style("padding", "5px 8px")
        };
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            div()
                .w(px(300.))
                .pl(px(50.))
                .child(
                    El::new()
                        .id("outer")
                        .child(seen("edge", Role::Heading, "10px"))
                        .child(row("block", Role::Image))
                        .child(
                            El::new()
                                .id("column")
                                .style("display", "flex")
                                .style("flex-direction", "column")
                                .child(row("flex", Role::Note)),
                        )
                        .child(
                            El::new()
                                .id("grid")
                                .style("display", "grid")
                                .child(row("cell", Role::Figure)),
                        )
                        .child(
                            seen("fixed", Role::Article, "20px")
                                .style("box-sizing", "content-box")
                                .style("width", "40px")
                                .style("padding", "3px")
                                .style("border", "2px solid red"),
                        ),
                )
                .into_any_element()
        });
        let edge = bounds_of(cx, Role::Heading);
        for role in [Role::Image, Role::Note, Role::Figure] {
            let row = bounds_of(cx, role);
            assert_eq!(f32::from(row.origin.x - edge.origin.x), -8., "{role:?}");
            assert_eq!(f32::from(row.size.width - edge.size.width), 16., "{role:?}");
            assert_eq!(f32::from(row.size.height), 38., "{role:?}");
        }
        let fixed = bounds_of(cx, Role::Article);
        assert_eq!(f32::from(fixed.size.width), 50.);
        assert_eq!(f32::from(fixed.size.height), 30.);
    }

    /// `dashed` and `dotted` reach what is painted: a border's own (the shorthand's, `border-style` after it, and a
    /// `solid` that takes it back), an outline's, and an underline's, which is painted as a dotted box's top edge.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_broken_line_is_painted_broken() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let edge = |width: &'static str| {
                El::new()
                    .id(width)
                    .style("width", width)
                    .style("height", "20px")
                    .style("border", "1px dashed red")
            };
            div()
                .w(px(300.))
                .child(edge("31px"))
                .child(edge("32px").style("border-style", "dotted"))
                .child(edge("33px").style("border", "1px solid red"))
                .child(
                    edge("40px")
                        .style("border", "0")
                        .style("outline", "2px dashed red"),
                )
                .child(
                    El::new()
                        .id("words")
                        .style("text-decoration", "underline dotted #ff0000")
                        .text("words"),
                )
                .into_any_element()
        });
        let (quads, scale) = cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
        let line = |width: f32| {
            let mut found = quads
                .iter()
                .filter(|quad| quad.bounds.size.width.as_f32() == width * scale)
                .filter(|quad| {
                    quad.border_widths.top.as_f32() > 0. || !quad.background.is_transparent()
                })
                .map(|quad| quad.border_style);
            found.next().expect("a box that wide")
        };
        assert_eq!(line(31.), gpui_kit::BorderStyle::Dashed);
        assert_eq!(line(32.), gpui_kit::BorderStyle::Dotted);
        assert_eq!(line(33.), gpui_kit::BorderStyle::Solid);
        assert_eq!(line(44.), gpui_kit::BorderStyle::Dashed);
        assert!(
            quads.iter().any(|quad| {
                quad.border_style == gpui_kit::BorderStyle::Dotted
                    && quad.border_widths.top.as_f32() > 0.
                    && quad.border_widths.bottom.as_f32() == 0.
            }),
            "the underline"
        );
    }

    /// A component in a line sits where its own root's CSS puts it, whoever makes the line: CommandToken's
    /// `vertical-align: 1px` among a clause's words. What the line is told wins, and an element inside it says nothing.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_box_in_a_line_sits_where_its_own_css_says() {
        use crate::text::inline::{Atom, Inline, VerticalAlign};
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let token =
                |id: &'static str, role: Role| seen(id, role, "10px").style("width", "10px");
            Inline::new()
                .text("a")
                .atom(token("still", Role::Heading))
                .atom(token("raised", Role::Note).style("vertical-align", "3px"))
                .atom_with(
                    Atom::new(token("told", Role::Image).style("vertical-align", "3px"))
                        .vertical_align(VerticalAlign::Baseline),
                )
                .atom(
                    El::new().style("display", "inline-block").child(
                        token("inside", Role::Article)
                            .style("display", "block")
                            .style("vertical-align", "3px"),
                    ),
                )
                .into_any_element()
        });
        let top = |role: Role, cx: &mut _| f32::from(bounds_of(cx, role).origin.y);
        let still = top(Role::Heading, cx);
        assert_eq!(still - top(Role::Note, cx), 3.);
        assert_eq!(top(Role::Image, cx), still);
        assert_eq!(top(Role::Article, cx), still);
    }

    /// The same, of what LoadPeek's holds: a column of rows, each a grid whose first column is `1fr`, as wide as its name
    /// at least, and whose bar lies across both.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_content_s_width_counts_a_grid_s_fraction_by_its_words() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(400.))
                .child(
                    El::new()
                        .id("along")
                        .style("display", "grid")
                        .style("grid-template-columns", "repeat(3, minmax(0, 1fr))")
                        .style("width", "300px")
                        .child(
                            seen("memory", Role::Article, "auto")
                                .style("display", "flex")
                                .style("flex-direction", "column")
                                .style("justify-self", "start")
                                .style("width", "max-content")
                                .style("min-width", "100%")
                                .child(
                                    seen("row", Role::Note, "auto")
                                        .style("display", "grid")
                                        .style("grid-template-columns", "1fr auto")
                                        .style("column-gap", "10px")
                                        .style("min-width", "0")
                                        .child(El::new().tag("span").text("Memory"))
                                        .child(
                                            seen("figure", Role::Heading, "auto")
                                                .tag("span")
                                                .text("1.7 GB of 15.7 GB"),
                                        )
                                        .child(
                                            El::new()
                                                .style("grid-column", "1 / -1")
                                                .style("height", "4px"),
                                        ),
                                ),
                        ),
                )
                .into_any_element()
        });
        let (memory, row, figure) = (
            bounds_of(cx, Role::Article),
            bounds_of(cx, Role::Note),
            bounds_of(cx, Role::Heading),
        );
        assert_eq!(memory.size.width, row.size.width);
        assert_eq!(figure.right(), row.right());
        // The name is as wide as its words, and the figure clear of it.
        let name = f32::from(figure.left() - row.left()) - 10.;
        assert!(name > 40., "{name}: {memory:?} {figure:?}");
    }

    /// LoadPeek's `.along .memory`: `width: max-content` with `min-width: 100%` is as wide as what it holds where its
    /// column is narrower, past the column, and as wide as the column where that is wider. A `calc()` is so much of
    /// what holds it and so many px, in a row's item and a grid's as in a block, and its margins and insets too.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_size_is_its_content_s_or_a_calc() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let wide = |id: &'static str, role: Role, holds: &'static str| {
                seen(id, role, "auto")
                    .style("justify-self", "start")
                    .style("width", "max-content")
                    .style("min-width", "100%")
                    .child(
                        El::new()
                            .id("held")
                            .style("width", holds)
                            .style("height", "4px"),
                    )
            };
            let grid = || {
                El::new()
                    .style("display", "grid")
                    .style("grid-template-columns", "repeat(2, minmax(0, 1fr))")
                    .style("width", "200px")
            };
            div()
                .w(px(300.))
                .child(
                    grid()
                        .id("grid")
                        .child(wide("past", Role::Heading, "140px"))
                        .child(wide("within", Role::Image, "40px")),
                )
                .child(
                    El::new()
                        .id("row")
                        .style("display", "flex")
                        .style("width", "200px")
                        .child(
                            seen("item", Role::Note, "10px")
                                .style("width", "calc(50% - 12px)")
                                .style("margin-left", "calc(10% + 1px)"),
                        ),
                )
                .child(seen("block", Role::Article, "10px").style("width", "calc(100% - 64px)"))
                .into_any_element()
        });
        let width = |role: Role, cx: &mut _| f32::from(bounds_of(cx, role).size.width);
        assert_eq!(width(Role::Heading, cx), 140.);
        assert_eq!(width(Role::Image, cx), 100.);
        assert_eq!(width(Role::Note, cx), 88.);
        assert_eq!(width(Role::Article, cx), 236.);
        let (item, block) = (bounds_of(cx, Role::Note), bounds_of(cx, Role::Article));
        assert_eq!(f32::from(item.origin.x - block.origin.x), 21.);
    }

    /// A worktree's folder in TaskParts: a line cut short (`min-width: 0`) in two grids that say the same, in two that
    /// say nothing. However long its words, Chromium holds every one of them to the panel's width.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_line_cut_short_holds_no_grid_open() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let grid = |id: &'static str| El::new().id(id).style("display", "grid");
            let line = El::new()
                .id("line")
                .style("display", "flex")
                .style("min-width", "0")
                .child(
                    El::new()
                        .id("words")
                        .style("overflow", "hidden")
                        .style("white-space", "nowrap")
                        .text("~/Library/Application Support/Althar/worktrees/kestrel/refunds"),
                );
            div()
                .w(px(200.))
                .child(
                    grid("list").child(
                        grid("body").child(
                            seen("inner", Role::Heading, "auto")
                                .style("display", "grid")
                                .style("min-width", "0")
                                .child(grid("where").style("min-width", "0").child(line)),
                        ),
                    ),
                )
                .into_any_element()
        });
        assert_eq!(f32::from(bounds_of(cx, Role::Heading).size.width), 200.);
    }

    /// TaskLaunch's `.words` (`display: inline-block`), all its title holds: its words wrap in the title's width, and
    /// the title is as tall as their lines.
    #[cfg(feature = "test-support")]
    #[test]
    fn an_inline_block_alone_is_as_tall_as_its_words_wrap() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let words =
                |id: &'static str, role: Role, width: &'static str, display: &'static str| {
                    seen(id, role, "auto")
                        .style("width", width)
                        .style("font-size", "14px")
                        .style("line-height", "20px")
                        .child(
                            El::new()
                                .tag("span")
                                .style("display", display)
                                .text("Backfill idempotency keys on refunds"),
                        )
                };
            div()
                .w(px(600.))
                .child(words("narrow", Role::Heading, "150px", "inline-block"))
                .child(words("plain", Role::Image, "150px", "inline"))
                .child(words("wide", Role::Note, "600px", "inline-block"))
                .into_any_element()
        });
        let plain = bounds_of(cx, Role::Image).size.height;
        assert!(f32::from(plain) >= 40.);
        assert_eq!(bounds_of(cx, Role::Heading).size.height, plain);
        assert_eq!(f32::from(bounds_of(cx, Role::Note).size.height), 20.);
    }

    /// `columns: 2` sets what it holds in two columns, `column-gap` apart and 1em apart where nothing says so, the
    /// first filled before the second and both as short as they can be (What's New's `.alsoList`). Chromium gives
    /// the boxes below.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_block_sets_what_it_holds_in_columns() {
        for (gap, second) in [(Some("40px"), 170.), (None, 157.)] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let list = El::new()
                    .id("list")
                    .style("columns", "2")
                    .style("font-size", "14px")
                    .style("width", "300px");
                let list = match gap {
                    Some(gap) => list.style("column-gap", gap),
                    None => list,
                };
                div()
                    .child(
                        list.child(seen("a", Role::Heading, "30px"))
                            .child(seen("b", Role::Image, "30px"))
                            .child(seen("c", Role::Note, "50px")),
                    )
                    .child(seen("after", Role::Article, "10px"))
                    .into_any_element()
            });
            let first = bounds_of(cx, Role::Heading);
            let below = bounds_of(cx, Role::Image);
            let beside = bounds_of(cx, Role::Note);
            let after = bounds_of(cx, Role::Article);
            assert_eq!(f32::from(first.size.width), 300. - second);
            assert_eq!(f32::from(below.origin.y - first.origin.y), 30.);
            assert_eq!(f32::from(beside.origin.x - first.origin.x), second);
            assert_eq!(beside.origin.y, first.origin.y);
            assert_eq!(f32::from(after.origin.y - first.origin.y), 60.);
        }
    }

    /// `grid-row: span 2` and `grid-column: span 2` take as many tracks from where the grid places the item
    /// (Permission's `.allowedStep`, ComingNext's `.top`), and `span 2 / 5` as many before a line. Chromium gives the
    /// boxes below, in three columns of 50 px and rows of 20.
    #[cfg(feature = "test-support")]
    #[test]
    fn grid_items_span_tracks() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(
                    El::new()
                        .id("grid")
                        .style("display", "grid")
                        .style("grid-template-columns", "repeat(3, 50px)")
                        .style("grid-auto-rows", "20px")
                        .child(seen("down", Role::Heading, "auto").style("grid-row", "span 2"))
                        .child(seen("one", Role::Image, "auto"))
                        .child(seen("across", Role::Note, "auto").style("grid-column", "span 2"))
                        .child(seen("next", Role::Article, "auto"))
                        .child(
                            seen("before", Role::Figure, "auto")
                                .style("grid-row", "span 2 / 5")
                                .style("grid-column", "3"),
                        ),
                )
                .child(
                    El::new()
                        .id("steps")
                        .style("display", "grid")
                        .style("grid-template-columns", "auto 1fr")
                        .style("gap", "1px 12px")
                        .child(
                            seen("step", Role::Button, "auto")
                                .style("grid-row", "span 2")
                                .style("width", "30px"),
                        )
                        .child(seen("command", Role::Link, "14px"))
                        .child(seen("by", Role::Cell, "16px")),
                )
                .into_any_element()
        });
        let step = bounds_of(cx, Role::Button);
        let command = bounds_of(cx, Role::Link);
        let by = bounds_of(cx, Role::Cell);
        assert_eq!(f32::from(step.size.height), 31.);
        assert_eq!(f32::from(command.origin.x - step.origin.x), 42.);
        assert_eq!(f32::from(command.size.width), 258.);
        assert_eq!(f32::from(by.origin.y - step.origin.y), 15.);
        assert_eq!(f32::from(by.origin.x), f32::from(command.origin.x));
        let origin = bounds_of(cx, Role::Heading).origin;
        let boxed = |cx: &mut gpui_kit::VisualTestContext, role| {
            let bounds = bounds_of(cx, role);
            (
                f32::from(bounds.origin.x - origin.x),
                f32::from(bounds.origin.y - origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            )
        };
        assert_eq!(boxed(cx, Role::Heading), (0., 0., 50., 40.));
        assert_eq!(boxed(cx, Role::Image), (50., 0., 50., 20.));
        assert_eq!(boxed(cx, Role::Note), (50., 20., 100., 20.));
        assert_eq!(boxed(cx, Role::Article), (0., 40., 50., 20.));
        assert_eq!(boxed(cx, Role::Figure), (100., 40., 50., 40.));
    }

    /// A grid of `repeat(auto-fill, minmax(320px, 1fr))` that is a flex item with no width of its own (the stories'
    /// `States` in a flex row) is as wide as one column of its widest cell, and counts its tracks in that width:
    /// Chromium gives one column of 504 px, its rows sharing the row's height.
    #[cfg(feature = "test-support")]
    #[test]
    fn auto_fill_counts_its_tracks_in_the_width_it_gets() {
        let cell = |id: &'static str, role: Role, holds: &'static str| {
            seen(id, role, "20px").child(El::new().style("width", holds).style("height", "5px"))
        };
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            div()
                .w(px(900.))
                .child(
                    El::new()
                        .id("row")
                        .style("display", "flex")
                        .style("height", "560px")
                        .child(
                            El::new()
                                .id("grid")
                                .style("display", "grid")
                                .style("gap", "10px")
                                .style(
                                    "grid-template-columns",
                                    "repeat(auto-fill, minmax(320px, 1fr))",
                                )
                                .child(cell("a", Role::Heading, "384px"))
                                .child(cell("b", Role::Image, "421px"))
                                .child(cell("c", Role::Note, "504px"))
                                .child(cell("d", Role::Article, "100px")),
                        ),
                )
                .into_any_element()
        });
        let first = bounds_of(cx, Role::Heading);
        for (at, role) in [Role::Heading, Role::Image, Role::Note, Role::Article]
            .into_iter()
            .enumerate()
        {
            let cell = bounds_of(cx, role);
            assert_eq!(f32::from(cell.size.width), 504., "{role:?}");
            assert_eq!(cell.origin.x, first.origin.x, "{role:?}");
            assert_eq!(
                f32::from(cell.origin.y - first.origin.y),
                142.5 * at as f32,
                "{role:?}"
            );
        }
    }

    /// BackCrumb's title as a button: an inline block in a heading that cuts what overflows, pulled out by its
    /// padding with `margin: 0 -6px` and `max-width: calc(100% + 12px)`. Chromium gives it its words and its padding
    /// either side, 6 px past the heading's edges, and the heading's line height within its own padding.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_button_pulled_out_by_its_padding_keeps_it() {
        static CRUMB: Module = Module::new("chrome/BackCrumb/BackCrumb.module.css");
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(600.))
                .child(
                    el(&CRUMB, "crumb").tag("nav").global("ch-root").child(
                        el(&CRUMB, "here").child(
                            el(&CRUMB, "title")
                                .tag("h1")
                                .id("title")
                                .on(div().id("title").role(Role::Heading))
                                .observed()
                                .child(
                                    el(&CRUMB, "rename")
                                        .tag("button")
                                        .id("rename")
                                        .on(div().id("rename").role(Role::Button))
                                        .observed()
                                        .text("Repair token refresh on privilege change"),
                                ),
                        ),
                    ),
                )
                .into_any_element()
        });
        let title = bounds_of(cx, Role::Heading);
        let rename = bounds_of(cx, Role::Button);
        assert_eq!(f32::from(title.origin.x - rename.origin.x), 6.);
        assert_eq!(f32::from(rename.size.width - title.size.width), 12.);
        // 13 px at 1.45 is 18.84375 as Chromium keeps a line's height, and 2 px above and below.
        assert_eq!(f32::from(rename.size.height), 22.84375);
    }

    /// `place-items: safe center` (Media's room): what fits is centred, and what overflows starts at the edge, where
    /// the scroll reaches it, as Chromium places it.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_safe_centre_starts_what_overflows_at_the_edge() {
        let room = |id: &'static str, held: &'static str, role: Role, side: &'static str| {
            El::new()
                .id(id)
                .on(div().id(id).role(role))
                .observed()
                .style("display", "grid")
                .style("place-items", "safe center")
                .style("overflow", "auto")
                .style("width", "100px")
                .style("height", "100px")
                .child(
                    El::new()
                        .id(held)
                        .on(div().id(held).role(Role::Image))
                        .observed()
                        .style("width", side)
                        .style("height", side),
                )
        };
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            div()
                .w(px(300.))
                .child(room("fits", "fits-held", Role::Heading, "40px"))
                .child(room("overflows", "overflows-held", Role::Note, "140px"))
                .into_any_element()
        });
        let boxes: Vec<_> = nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == Role::Image)
            .map(|node| node.bounds)
            .collect();
        let (fits, overflows) = (bounds_of(cx, Role::Heading), bounds_of(cx, Role::Note));
        assert_eq!(f32::from(boxes[0].origin.x - fits.origin.x), 30.);
        assert_eq!(f32::from(boxes[0].origin.y - fits.origin.y), 30.);
        assert_eq!(f32::from(boxes[1].origin.x - overflows.origin.x), 0.);
        assert_eq!(f32::from(boxes[1].origin.y - overflows.origin.y), 0.);
    }

    /// `translate` by a percentage moves by a share of the element's own size, and by a fraction of a pixel it is
    /// drawn that fraction over, as Chromium draws a layer moved so, not snapped to the pixel grid.
    #[cfg(feature = "test-support")]
    #[test]
    fn translate_moves_by_shares_and_fractions() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(
                    El::new()
                        .id("outer")
                        .child(seen("still", Role::Heading, "10px").style("width", "40px"))
                        .child(
                            seen("moved", Role::Image, "10px")
                                .style("width", "40px")
                                .style("translate", "-50% 0.25px"),
                        )
                        .child(
                            seen("transformed", Role::Note, "10px")
                                .style("width", "40px")
                                .style("transform", "translate(25%, 100%)"),
                        ),
                )
                .into_any_element()
        });
        let still = bounds_of(cx, Role::Heading);
        let moved = bounds_of(cx, Role::Image);
        let transformed = bounds_of(cx, Role::Note);
        assert_eq!(f32::from(moved.origin.x - still.origin.x), -20.);
        assert_eq!(f32::from(moved.origin.y - still.origin.y), 10.25);
        assert_eq!(f32::from(transformed.origin.x - still.origin.x), 10.);
        assert_eq!(f32::from(transformed.origin.y - still.origin.y), 30.);
    }

    /// Block margins collapse as CSS 2 §8.3.1 has them: two siblings' meeting margins are the larger, and a
    /// parent with no border or padding on a side shares its first and last child's margins on it.
    #[cfg(feature = "test-support")]
    #[test]
    fn block_margins_collapse() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(
                    El::new()
                        .id("outer")
                        .child(seen("before", Role::Heading, "10px").style("margin-bottom", "6px"))
                        .child(
                            El::new()
                                .style("margin-top", "4px")
                                .style("margin-bottom", "3px")
                                .child(
                                    seen("first", Role::Image, "10px").style("margin-top", "12px"),
                                )
                                .child(
                                    seen("last", Role::Note, "10px").style("margin-bottom", "9px"),
                                ),
                        )
                        .child(seen("after", Role::Article, "10px").style("margin-top", "5px")),
                )
                .into_any_element()
        });
        let before = bounds_of(cx, Role::Heading);
        let first = bounds_of(cx, Role::Image);
        let last = bounds_of(cx, Role::Note);
        let after = bounds_of(cx, Role::Article);
        // 6px, 4px and 12px meet: the largest.
        assert_eq!(f32::from(first.origin.y - before.bottom()), 12.);
        assert_eq!(f32::from(last.origin.y - first.bottom()), 0.);
        // 9px, 3px and 5px meet.
        assert_eq!(f32::from(after.origin.y - last.bottom()), 9.);

        // The same of parts drawn as elements of their own, a component's.
        let mut app = crate::harness::app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .child(
                    El::new()
                        .id("outer")
                        .element(
                            seen("before", Role::Heading, "10px").style("margin-bottom", "6px"),
                        )
                        .element(El::new().style("margin-top", "4px").element(
                            seen("first", Role::Image, "10px").style("margin-top", "12px"),
                        )),
                )
                .into_any_element()
        });
        let before = bounds_of(cx, Role::Heading);
        let first = bounds_of(cx, Role::Image);
        assert_eq!(f32::from(first.origin.y - before.bottom()), 12.);
    }

    /// Words that read from the right start at the right where their block says so (`unicode-bidi: plaintext`, as base.css has
    /// a paragraph's and what has `dir="auto"`), but where what is around them says `text-align: left`: a project's name in
    /// Home's list. In a block that doesn't they start at the left, and what is around them stays in its own order.
    #[cfg(feature = "test-support")]
    #[test]
    fn what_reads_from_the_right_keeps_to_the_left_where_it_is_said() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let line = |align: Option<&'static str>| {
                let row = El::new().style("width", "300px");
                let row = match align {
                    Some(align) => row.style("text-align", align),
                    None => row,
                };
                row.child(El::new().style("unicode-bidi", "plaintext").text("מוצר"))
            };
            El::new()
                .child(line(None))
                .child(line(Some("start")))
                .child(line(Some("left")))
                .child(
                    El::new()
                        .style("width", "300px")
                        .child(El::new().text("מוצר v2")),
                )
                // A heading's button, and what another part draws in it, take it from the heading.
                .child(
                    El::new()
                        .style("width", "300px")
                        .attr("dir", "auto")
                        .child(El::new().element(El::new().style("display", "block").text("מוצר"))),
                )
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let lines = cx.update(|window, _| crate::observe::painted_text(window));
        let at: Vec<f32> = lines
            .iter()
            .map(|line| line.bounds.origin.x.into())
            .collect();
        assert_eq!(at.len(), 5);
        assert_eq!(at[0], at[4]);
        assert_eq!(at[2], at[3]);
        assert_eq!(at[0], at[1]);
        assert!(at[0] - at[2] > 200., "{at:?}");
    }

    /// `<b>` is a step bolder than the words around it, as a browser has it, wherever its module says no weight.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_b_is_bolder_than_what_is_around_it() {
        for (around, bold) in [("normal", "700"), ("550", "900"), ("700", "900")] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let line = |role: Role, name: &'static str, b: El| {
                    El::new().child(
                        El::new()
                            .id(name)
                            .on(div().id(name).role(role))
                            .observed()
                            .style("display", "inline-block")
                            .style("font-weight", around)
                            .child(b.tag("b").text("Sketch the settings")),
                    )
                };
                El::new()
                    .child(line(Role::Article, "plain", El::new()))
                    .child(line(
                        Role::Group,
                        "said",
                        El::new().style("font-weight", bold),
                    ))
                    .into_any_element()
            });
            let wide = |cx: &mut _, role| bounds_of(cx, role).size.width;
            assert_eq!(wide(cx, Role::Article), wide(cx, Role::Group), "{around}");
        }
    }

    /// Two parts of a conversation, each a component's own, stand as far apart as the first's `data-rhythm` says.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_component_is_spaced_by_the_one_before_it() {
        static TURN: Module = Module::new("thread/Turn/Turn.module.css");
        #[derive(gpui_kit::IntoElement)]
        struct Part(&'static str);
        impl gpui_kit::RenderOnce for Part {
            fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
                El::new()
                    .attr("data-rhythm", self.0)
                    .style("height", "20px")
            }
        }
        for (first, apart) in [("fold", 12.), ("words", 14.)] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                el(&TURN, "turn")
                    .on(div().id("turn").role(Role::Article))
                    .observed()
                    .element(Part(first))
                    .element(Part("words"))
                    .into_any_element()
            });
            let tall = f32::from(bounds_of(cx, Role::Article).size.height);
            assert_eq!(tall, 40. + apart, "{first}");
        }
    }

    /// A container takes no width from what it holds, so what holds it isn't widened by it (a task card's foot): it is as
    /// wide as the room it is given.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_container_widens_nothing() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let words = |wide: &'static str| El::new().style("width", wide).style("height", "10px");
            El::new()
                .style("display", "flex")
                .child(
                    El::new()
                        .on(div().id("card").role(Role::Article))
                        .observed()
                        .child(words("60px"))
                        .child(
                            El::new()
                                .id("foot")
                                .on(div().id("foot").role(Role::Group))
                                .observed()
                                .style("container-type", "inline-size")
                                .child(words("200px")),
                        ),
                )
                .into_any_element()
        });
        assert_eq!(f32::from(bounds_of(cx, Role::Article).size.width), 60.);
        assert_eq!(f32::from(bounds_of(cx, Role::Group).size.width), 60.);
    }

    /// A container's queries compare its content box: AgentTabs' `.panel` is 540px with 20px of padding at each
    /// side, 500px of content, so its `@container (max-width: 520px)` holds and the body is one column.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_container_is_its_content_box() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(540.))
                .child(
                    el(&TABS, "panel")
                        .id("panel")
                        .on(div().id("panel").role(Role::Group))
                        .observed()
                        .child(
                            el(&TABS, "body")
                                .child(el(&TABS, "main").child(seen("main", Role::Heading, "10px")))
                                .child(el(&TABS, "aside").child(seen(
                                    "aside",
                                    Role::Image,
                                    "10px",
                                ))),
                        ),
                )
                .into_any_element()
        });
        // Measured as it is drawn: its queries hold from the next frame.
        frame(cx);
        assert_eq!(f32::from(bounds_of(cx, Role::Group).size.width), 540.);
        assert_eq!(f32::from(bounds_of(cx, Role::Image).size.width), 500.);
        assert_eq!(f32::from(bounds_of(cx, Role::Heading).size.width), 500.);
        assert_eq!(content_box((540., 80.), (40., 38.)), (500., 42.));
    }

    /// A part whose animation runs for ever loops for the motion capture, and while it samples, asks for no frames.
    #[cfg(feature = "test-support")]
    /// What is settled as it comes in stands as its entrance ends, and goes on standing so once nothing says it; what
    /// comes in under it later plays its own.
    #[test]
    fn what_is_settled_plays_no_entrance() {
        use crate::observe::ObservePart as _;

        let word = |name: &'static str| {
            El::new()
                .id(name)
                .on(div().id(name))
                .finish(move |word| word.part(name).into_any_element())
                .style("animation", "ping 1s linear backwards")
                .style("animation-delay", "1s")
                .text(name)
        };
        let drawn = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut app = app();
        let cx = open(&mut app, {
            let drawn = drawn.clone();
            move |_, _| {
                let first = drawn.get() == 0;
                drawn.set(drawn.get() + 1);
                let page = el(&DOT, "dot").id("page").child(word("first"));
                match first {
                    true => page.settled(),
                    false => page.child(word("later")),
                }
                .into_any_element()
            }
        });
        for _ in 0..3 {
            frame(cx);
        }
        assert!(drawn.get() > 1);
        let parts = cx.update(|window, _| crate::observe::parts(window));
        let ran = |name: &str| {
            let word = parts.iter().find(|part| part.name == name);
            word.expect("the word").moves.expect("its moves").ran
        };
        assert!(!ran("first"));
        assert!(ran("later"));
    }

    #[test]
    fn an_animation_that_runs_for_ever_loops() {
        use crate::observe::ObservePart as _;

        let mut app = app();
        let cx = open(&mut app, |_, _| {
            el(&DOT, "dot")
                .id("dot")
                .on(div().id("dot"))
                .finish(|dot| dot.part("dot").into_any_element())
                .style("width", "100px")
                .style("height", "100px")
                .style("animation", "ping 1s linear infinite")
                .into_any_element()
        });
        frame(cx);
        let parts = cx.update(|window, _| crate::observe::parts(window));
        let dot = parts
            .iter()
            .find(|part| part.name == "dot")
            .expect("the dot");
        assert!(dot.looped.is_some());
        crate::foundations::loops::sample(true);
        let asked = cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.simulate_next_frame(cx)
        });
        crate::foundations::loops::sample(false);
        assert_eq!(asked, 0);
    }

    /// A radius in percent is a share of the box it rounds, whatever sized that box: WindowButtons' light is a
    /// `::before` with `inset: 6px` and `border-radius: 50%`, a disc in its 24px button with no width said.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_radius_in_percent_is_a_share_of_the_used_box() {
        static LIGHTS: Module = Module::new("chrome/WindowButtons/WindowButtons.module.css");
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            el(&LIGHTS, "lights")
                .child(el(&LIGHTS, "close").tag("button"))
                // A box sized by its insets and its parent, rounded by a share of its own.
                .child(
                    El::new()
                        .style("position", "relative")
                        .style("width", "40px")
                        .style("height", "30px")
                        .child(
                            El::new()
                                .style("position", "absolute")
                                .style("inset", "5px 4px")
                                .style("border-radius", "25%")
                                .style("background", "#e0685c"),
                        ),
                )
                .into_any_element()
        });
        let (quads, scale) = cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
        // A box with round corners is painted in pieces, the one in its middle square: any of the others says them.
        let sized = |width: f32, height: f32| {
            quads
                .iter()
                .rfind(|quad| {
                    quad.bounds.size.width.as_f32() == width * scale
                        && quad.bounds.size.height.as_f32() == height * scale
                })
                .unwrap_or_else(|| panic!("no quad of {width} by {height}: {quads:?}"))
        };
        let radii = |quad: &gpui_kit::Quad| {
            let corners = &quad.corner_radii;
            [
                corners.top_left,
                corners.top_right,
                corners.bottom_right,
                corners.bottom_left,
            ]
            .map(|radius| radius.as_f32() / scale)
        };
        // The light: 24px less 6px a side, and half of that its radius.
        assert_eq!(radii(sized(12., 12.)), [6.; 4]);
        // 32px by 20px: a quarter of its shorter side, as far as a round corner goes for an elliptical one.
        assert_eq!(radii(sized(32., 20.)), [5.; 4]);
    }

    /// A line under words is where its style puts it, as Chromium draws it: its top `text-underline-offset` under
    /// the baseline, as thick as `text-decoration-thickness`, in `text-decoration-color`. LinkButton's, 12.5px with
    /// its line 4px down in `--line-3`; then an element's own line, 3px thick, by the offset it inherits; and one
    /// with neither said, a tenth of its font thick and half of that under the baseline.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_line_under_words_is_where_its_style_puts_it() {
        static LINK: Module = Module::new("primitives/LinkButton/LinkButton.module.css");
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            El::new()
                .child(
                    El::new().child(
                        el(&LINK, "link")
                            .tag("button")
                            .style("font-size", "12.5px")
                            .style("text-underline-offset", "4px")
                            .style("text-decoration-color", "var(--line-3)")
                            .text("Reads ana's branch"),
                    ),
                )
                .child(
                    El::new()
                        .style("font-size", "20px")
                        .style("line-height", "30px")
                        .style("text-underline-offset", "0.25em")
                        .child(
                            El::new()
                                .style("text-decoration", "underline 3px")
                                .text("thick"),
                        ),
                )
                .child(
                    El::new()
                        .style("font-size", "17px")
                        .style("line-height", "24px")
                        .style("text-decoration", "underline")
                        .text("plain"),
                )
                .child(
                    El::new()
                        .style("width", "7px")
                        .style("height", "7px")
                        .style("background", "var(--line-3)"),
                )
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let (lines, underlines, quads, scale) = cx.update(|window, _| {
            (
                crate::observe::painted_text(window),
                window.painted_underlines(),
                window.painted_quads(),
                window.scale_factor(),
            )
        });
        let words: Vec<&str> = lines.iter().map(|line| &*line.text).collect();
        assert_eq!(words, ["Reads ana's branch", "thick", "plain"]);
        assert_eq!(underlines.len(), 3, "{underlines:?}");
        // What is drawn of each, in device pixels: how far its top is under the baseline of its words, and how thick.
        let drawn = |at: usize| {
            let (line, under) = (&lines[at], &underlines[at]);
            let top = ((f32::from(line.bounds.origin.y) * scale * 64.).round() / 64. + 0.5).floor();
            let baseline = top
                + f32::from(gpui_kit::baseline_in_line(
                    line.bounds.size.height * scale,
                    line.ascent * scale,
                    line.descent * scale,
                ));
            (
                under.bounds.origin.y.as_f32() - baseline,
                under.thickness.as_f32(),
            )
        };
        // 4px down, and a tenth of 12.5px rounded down, a pixel at least.
        assert_eq!(drawn(0), (4. * scale, (1.25 * scale).floor().max(1.)));
        let line_3 = quads
            .iter()
            .find(|quad| quad.bounds.size.width.as_f32() == 7. * scale)
            .and_then(|quad| quad.background.as_solid())
            .expect("the swatch");
        assert_eq!(underlines[0].color, line_3);
        // A quarter of 20px down, which it inherits as 5px, and 3px thick.
        assert_eq!(drawn(1), (5. * scale, 3. * scale));
        // A tenth of 17px, and under the baseline by half of that rounded up.
        let thickness = 1.7 * scale;
        assert_eq!(
            drawn(2),
            ((thickness / 2.).ceil().max(1.), thickness.floor().max(1.))
        );
        // In its words' colour where no other is said.
        assert_ne!(underlines[2].color, line_3);
    }

    /// `writing-mode: vertical-rl` reads down the page: the board's folded column names its lane on a line turned a
    /// quarter clockwise (`.railName`). Its box is as wide as its line is tall and as tall as its words are long,
    /// and its words are drawn in it, turned: as the same heading across the page, on its side.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_vertical_line_reads_down_the_page() {
        static BOARD: Module = Module::new("board/Board/Board.module.css");
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let name = |classes: &'static str, id: &'static str, role: Role| {
                el(&BOARD, classes)
                    .tag("h2")
                    .id(id)
                    .on(div().id(id).role(role))
                    .observed()
                    .text("In review")
            };
            // A folded column: what it holds one under another, each in its middle.
            El::new()
                .style("display", "flex")
                .style("flex-direction", "column")
                .style("align-items", "center")
                .style("width", "120.5px")
                .child(name("title", "across", Role::Label))
                .child(name("title railName", "down", Role::Heading))
                .child(
                    El::new()
                        .id("held")
                        .on(div().id("held").role(Role::Group))
                        .observed()
                        .style("writing-mode", "vertical-rl")
                        .child(
                            El::new()
                                .style("width", "30px")
                                .style("height", "10px")
                                .style("border-radius", "4px 0 0 0")
                                .style("background", "#e0685c"),
                        ),
                )
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let (across, down) = (bounds_of(cx, Role::Label), bounds_of(cx, Role::Heading));
        assert_eq!(down.size.width, across.size.height);
        assert_eq!(down.size.height, across.size.width);
        // `margin-top: 4px`, its own, is where CSS says it: above it.
        assert_eq!(down.top() - across.bottom(), px(4.));
        let (lines, quads, scale) = cx.update(|window, _| {
            (
                crate::observe::painted_text(window),
                window.painted_quads(),
                window.scale_factor(),
            )
        });
        let words: Vec<&str> = lines.iter().map(|line| &*line.text).collect();
        assert_eq!(words, ["In review", "In review"]);
        // The line's box, turned: the heading's, its right edge and its top at whole pixels of the screen, a half up,
        // as Chromium draws a line's letters from one.
        // The line says it was painted turned, so what reads it knows its top is at its box's right.
        assert_eq!((lines[0].turns, lines[1].turns), (0, 1));
        let (flat, turned) = (lines[0].bounds, lines[1].bounds);
        assert_eq!(turned.size.width, flat.size.height);
        assert_eq!(turned.size.height, flat.size.width);
        let whole = |length: Pixels| px((f32::from(length) * scale + 0.5).floor() / scale);
        assert_eq!(turned.right(), whole(down.right()));
        assert_eq!(turned.top(), whole(down.top()));
        // What it holds is turned with its words: the box 30px across and 10px down stands 10px across and 30px
        // down, and the corner rounded at its top left is at its top right.
        let held = bounds_of(cx, Role::Group);
        assert_eq!(held.size, gpui_kit::size(px(10.), px(30.)));
        let quad = quads
            .iter()
            .rfind(|quad| quad.bounds.size.width.as_f32() == 10. * scale)
            .expect("the box");
        let at = |length: gpui_kit::ScaledPixels| length.as_f32() / scale;
        assert_eq!(at(quad.bounds.size.height), 30.);
        assert_eq!(px(at(quad.bounds.right())), whole(held.right()));
        assert_eq!(px(at(quad.bounds.top())), whole(held.top()));
        let corners = &quad.corner_radii;
        assert_eq!(
            [
                corners.top_left,
                corners.top_right,
                corners.bottom_right,
                corners.bottom_left
            ]
            .map(at),
            [0., 4., 0., 0.]
        );
    }

    /// `overflow-y: auto` scrolls what overflows it: the wheel moves what it holds, no further than its end, and it
    /// stays there in the frames after, kept by the part's id.
    #[cfg(feature = "test-support")]
    #[test]
    fn what_overflows_scrolls() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            El::new()
                .id("list")
                .style("height", "100px")
                .style("width", "200px")
                .style("overflow-y", "auto")
                .child(seen("first", Role::Heading, "150px"))
                .child(seen("last", Role::Image, "150px"))
                .into_any_element()
        });
        let top =
            |cx: &mut gpui_kit::VisualTestContext| f32::from(bounds_of(cx, Role::Heading).top());
        let wheel = |down: f32, cx: &mut gpui_kit::VisualTestContext| {
            cx.simulate_event(gpui_kit::ScrollEvent {
                position: inside(10., 10.),
                delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-down))),
                modifiers: Modifiers::none(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: gpui_kit::ScrollSource::Pointer,
                felt: None,
            });
            frame(cx);
        };
        let rest = top(cx);
        wheel(60., cx);
        assert_eq!(top(cx), rest - 60.);
        // It stays where it was scrolled to.
        frame(cx);
        assert_eq!(top(cx), rest - 60.);
        // 300px in 100px: 200px to scroll, and no more.
        wheel(500., cx);
        assert_eq!(top(cx), rest - 200.);
        wheel(-500., cx);
        assert_eq!(top(cx), rest);
    }

    /// A box that scrolls does so though neither it nor anything around it is named, as Runnables' scripts are.
    #[cfg(feature = "test-support")]
    #[test]
    fn what_overflows_scrolls_with_no_name() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let list = El::new()
                .style("max-height", "100px")
                .style("width", "200px")
                .style("overflow", "auto")
                .child(seen("first", Role::Heading, "300px"));
            El::new().child(list).into_any_element()
        });
        let rest = bounds_of(cx, Role::Heading).top();
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: inside(10., 10.),
            delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-60.))),
            modifiers: Modifiers::none(),
            touch_phase: gpui_kit::TouchPhase::Moved,
            source: gpui_kit::ScrollSource::Pointer,
            felt: None,
        });
        frame(cx);
        frame(cx);
        assert_eq!(bounds_of(cx, Role::Heading).top(), rest - px(60.));
    }

    /// What a box inside a scrolling one shows past its own edges is scrolled to, as CSS's scrollable overflow has it;
    /// what that box clips isn't. NewProject's side, whose column is wider than it.
    #[cfg(feature = "test-support")]
    #[test]
    fn what_overflows_a_box_inside_is_scrolled_to() {
        for (inner, moves) in [("visible", 200.), ("hidden", 0.)] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let held = El::new()
                    .style("width", "100px")
                    .style("overflow", inner)
                    .child(seen("wide", Role::Heading, "10px").style("width", "300px"));
                let side = El::new()
                    .style("width", "100px")
                    .style("height", "100px")
                    .style("overflow", "auto")
                    .child(held);
                El::new().child(side).into_any_element()
            });
            let rest = bounds_of(cx, Role::Heading).left();
            cx.simulate_event(gpui_kit::ScrollEvent {
                position: inside(10., 5.),
                delta: gpui_kit::ScrollDelta::Pixels(point(px(-500.), px(0.))),
                modifiers: Modifiers::none(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: gpui_kit::ScrollSource::Pointer,
                felt: None,
            });
            frame(cx);
            frame(cx);
            assert_eq!(
                bounds_of(cx, Role::Heading).left(),
                rest - px(moves),
                "{inner}"
            );
        }
    }

    /// What a transform moves is scrolled to where it puts it: a conversation's wide picture, begun at the middle of its
    /// column and moved back by half of itself, fits, and the conversation doesn't scroll sideways.
    /// One that sticks counts where the flow has it.
    #[cfg(feature = "test-support")]
    #[test]
    fn what_a_transform_moves_is_scrolled_to_where_it_puts_it() {
        for (position, transform, moves) in [
            ("static", "translateX(-50%)", 0.),
            ("static", "none", 45.),
            ("sticky", "none", 45.),
            ("sticky", "translateX(-50%)", 0.),
        ] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let picture = seen("wide", Role::Heading, "10px")
                    .style("width", "95px")
                    .style("margin-left", "50%")
                    .style("position", position)
                    .style("top", "0")
                    .style("transform", transform);
                let side = El::new()
                    .style("width", "100px")
                    .style("height", "100px")
                    .style("overflow", "auto")
                    .child(El::new().style("width", "100px").child(picture));
                El::new().child(side).into_any_element()
            });
            let rest = bounds_of(cx, Role::Heading).left();
            cx.simulate_event(gpui_kit::ScrollEvent {
                position: inside(10., 5.),
                delta: gpui_kit::ScrollDelta::Pixels(point(px(-500.), px(0.))),
                modifiers: Modifiers::none(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: gpui_kit::ScrollSource::Pointer,
                felt: None,
            });
            frame(cx);
            frame(cx);
            assert_eq!(
                bounds_of(cx, Role::Heading).left(),
                rest - px(moves),
                "{position}, {transform}"
            );
        }
    }

    /// An item that nothing stretches and that is wider at its narrowest than its track (the side panel in a narrow
    /// thread) is as tall as what it holds is at its own width, not at the track's.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_grid_item_wider_than_its_track_is_as_tall_as_at_its_width() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let sized = |width: &'static str| {
                El::new()
                    .style("width", width)
                    .style("height", "10px")
                    .style("flex", "none")
            };
            El::new()
                .style("display", "grid")
                .style("grid-template-columns", "minmax(0, 1fr)")
                .style("justify-items", "center")
                .style("width", "100px")
                .child(
                    El::new()
                        .id("item")
                        .on(div().id("item").role(Role::Heading))
                        .observed()
                        .style("display", "flex")
                        .style("flex-direction", "column")
                        .child(sized("200px"))
                        .child(
                            El::new()
                                .style("display", "flex")
                                .style("flex-wrap", "wrap")
                                .child(sized("90px"))
                                .child(sized("90px")),
                        ),
                )
                .into_any_element()
        });
        let size = bounds_of(cx, Role::Heading).size;
        assert_eq!((f32::from(size.width), f32::from(size.height)), (200., 20.));
    }

    /// What is made at the page's root, as a popover's panel is, inherits nothing from where it was opened: a row whose
    /// words wrap `pretty` broke the lines of the popover it opens.
    #[test]
    fn nothing_above_reaches_what_stands_at_the_root() {
        let mut app = app();
        let seen = Rc::new(std::cell::Cell::new((0, 0)));
        open(&mut app, {
            let seen = seen.clone();
            move |_, _| {
                let seen = seen.clone();
                let looks = gpui_kit::canvas(
                    move |_, _, _| {
                        let above = || super::ABOVE.with_borrow(Vec::len);
                        seen.set((above(), super::at_the_root(above)));
                    },
                    |_, _, _, _| {},
                );
                El::new()
                    .style("text-wrap", "pretty")
                    .element(looks)
                    .into_any_element()
            }
        });
        assert_eq!(seen.get(), (1, 0));
    }

    /// It is found by where it opened all the same, from one frame to the next: a part with no id of
    /// its own in a popover shows that the focus is in it (`:focus-within`), as the asides' search does.
    #[cfg(feature = "test-support")]
    #[test]
    fn what_stands_at_the_root_knows_its_focus() {
        static LIGHTS: Module = Module::new("chrome/WindowButtons/WindowButtons.module.css");
        let mut app = app();
        let focus = Rc::new(RefCell::new(None::<FocusHandle>));
        let cx = open(&mut app, {
            let focus = focus.clone();
            move |_, cx| {
                let handle = (focus.borrow_mut())
                    .get_or_insert_with(|| cx.focus_handle())
                    .clone();
                let panel = gpui_kit::canvas(
                    move |bounds, window, cx| {
                        let input = div().id("input").track_focus(&handle).size_full();
                        let mut field = el(&LIGHTS, "lights")
                            .child(el(&LIGHTS, "close").tag("button"))
                            .element(input)
                            .into_any_element();
                        super::at_the_root(|| {
                            field.layout_as_root(
                                bounds.size.map(gpui_kit::AvailableSpace::Definite),
                                window,
                                cx,
                            )
                        });
                        field.prepaint_at(bounds.origin, window, cx);
                        field
                    },
                    |_, mut field, window, cx| field.paint(window, cx),
                );
                El::new()
                    .id("pill")
                    .style("width", "100px")
                    .style("height", "20px")
                    .element(panel.size_full())
                    .into_any_element()
            }
        });
        let fills = |cx: &mut gpui_kit::VisualTestContext| {
            crate::harness::after(Duration::from_millis(200), cx);
            crate::harness::after(Duration::from_millis(200), cx);
            let quads = cx.update(|window, _| window.painted_quads());
            (quads.iter().map(|quad| quad.background)).collect::<Vec<_>>()
        };
        let rest = fills(cx);
        let handle = focus.borrow().clone().expect("the input's handle");
        cx.update(|window, cx| handle.focus(window, cx));
        assert_ne!(fills(cx), rest);
        cx.update(|window, cx| window.blur(cx));
        assert_eq!(fills(cx), rest);
    }

    /// A part held to a least height gives its column that height and its margins, less than none here (`.dark` of the
    /// stories' stages): the margins aren't of what `min-height` holds.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_least_height_is_held_without_its_margins() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            El::new()
                .id("column")
                .on(div().id("column").role(Role::Heading))
                .observed()
                .style("display", "flex")
                .style("flex-direction", "column")
                .child(
                    El::new()
                        .style("min-height", "30px")
                        .style("margin", "-4px 0")
                        .child(El::new().style("height", "10px")),
                )
                .into_any_element()
        });
        assert_eq!(
            f32::from(bounds_of(cx, Role::Heading).size.height),
            30. - 8.
        );
    }

    /// What scrolls has its scrollbar beside its content where the windows show them, but where its CSS says
    /// `scrollbar-width: none`; `scrollbar-gutter: stable both-edges` keeps the room of one either side of what fits.
    #[cfg(feature = "test-support")]
    #[test]
    fn what_scrolls_has_a_scrollbar_beside_its_content() {
        let mut app = app();
        app.update(|cx| crate::show_scrollbars(Some(gpui_kit::ScrollbarLook::Classic), cx));
        let cx = open(&mut app, |_, _| {
            let scroller = |id: &'static str, role: Role, tall: &'static str| {
                El::new()
                    .id(id)
                    .style("height", "100px")
                    .style("width", "200px")
                    .style("overflow-y", "auto")
                    .child(El::new().child(seen(id, role, tall)))
            };
            El::new()
                .child(scroller("overflows", Role::Heading, "300px"))
                .child(scroller("fits", Role::Image, "50px"))
                .child(scroller("bare", Role::Note, "300px").style("scrollbar-width", "none"))
                .child(
                    scroller("stable", Role::Article, "50px")
                        .style("scrollbar-gutter", "stable both-edges"),
                )
                .into_any_element()
        });
        let wide = [Role::Heading, Role::Image, Role::Note, Role::Article]
            .map(|role| f32::from(bounds_of(cx, role).size.width));
        assert_eq!(wide, [190., 200., 200., 180.]);
    }

    /// The container units are shares of the nearest container's content box: `50cqw` of a container 400px wide
    /// is 200px, `25cqi` 100px, and `cqh` a share of the viewport's height where no container has one, as an
    /// `inline-size` container hasn't. A part drawn inside a foreign element reads the container around that
    /// element, and its `@container` queries are that container's: AgentTabs' body, one column in a narrow panel.
    #[cfg(feature = "test-support")]
    #[test]
    fn container_units_are_shares_of_the_container() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let half = || {
                seen("half", Role::Heading, "10px")
                    .style("width", "calc(50cqw - 20px)")
                    .style("margin-left", "25cqi")
            };
            div()
                .w(px(600.))
                .child(
                    El::new()
                        .id("box")
                        .style("container-type", "inline-size")
                        .style("width", "400px")
                        .style("padding", "0 20px")
                        .child(half())
                        .child(seen("tall", Role::Label, "10cqh"))
                        // What a component the engine didn't make draws inside it is in the same container.
                        .element(
                            div()
                                .child(seen("inside", Role::Image, "10px").style("width", "50cqw")),
                        ),
                )
                .child(
                    el(&TABS, "panel")
                        .id("panel")
                        .style("width", "540px")
                        .element(
                            div().child(
                                el(&TABS, "body")
                                    .child(el(&TABS, "main").child(seen(
                                        "main",
                                        Role::Note,
                                        "10px",
                                    )))
                                    .child(el(&TABS, "aside").child(seen(
                                        "aside",
                                        Role::Group,
                                        "10px",
                                    ))),
                            ),
                        ),
                )
                .into_any_element()
        });
        let (half, inside) = (bounds_of(cx, Role::Heading), bounds_of(cx, Role::Image));
        // 400px less 20px of padding a side: 360px of content.
        assert_eq!(f32::from(half.size.width), 160.);
        assert_eq!(f32::from(inside.size.width), 180.);
        assert_eq!(f32::from(half.left() - inside.left()), 90.);
        let viewport = cx.update(|window, _| window.viewport_size().height);
        assert_eq!(bounds_of(cx, Role::Label).size.height, viewport / 10.);
        // One column: the panel's 500px of content are under its 520px.
        assert_eq!(f32::from(bounds_of(cx, Role::Note).size.width), 500.);
        assert_eq!(f32::from(bounds_of(cx, Role::Group).size.width), 500.);
    }

    /// `overflow: hidden` under a `border-radius` cuts what a box holds to its round corners, inside its border, as deep as
    /// it is; what comes to none of them is drawn as it was.
    #[test]
    fn a_round_box_that_hides_its_overflow_cuts_its_corners() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let filled = |height: &'static str, colour: &'static str| {
                El::new()
                    .style("height", height)
                    .style("flex", "none")
                    .style("background", colour)
            };
            El::new()
                .style("display", "flex")
                .style("flex-direction", "column")
                .style("width", "100px")
                .style("height", "60px")
                .style("border", "2px solid #000")
                .style("border-radius", "12px")
                .style("overflow", "hidden")
                .child(El::new().child(filled("16px", "#f00")))
                .child(filled("20px", "#0f0"))
                .into_any_element()
        });
        let quads = cx.update(|window, _| window.painted_quads());
        let scale = cx.update(|window, _| window.scale_factor());
        let rounding = |colour: u32| {
            let quad = quads
                .iter()
                .find(|quad| quad.background.as_solid() == Some(gpui_kit::rgb(colour).into()))
                .expect("what the box holds");
            (quad.rounding.corner_radii.top_left.as_f32() / scale).round()
        };
        assert_eq!(rounding(0xff0000), 10.);
        assert_eq!(rounding(0x00ff00), 0.);
    }

    /// The engine follows the focus into what it didn't make. A part that stands for a control a foreign element
    /// draws (`tag("input")`) has `:focus` and `:focus-visible` while that element has the focus, so Question's
    /// `.option:has(.input:focus-visible)` rings its option; a foreign element itself is asked them from around it,
    /// as TaskLaunch's `.pickable:has(:focus-visible)` asks, and shows the focus the keyboard gave, or any before a press; and
    /// `:focus-within` holds of a part that doesn't say it, as WindowButtons' lights take their colours.
    #[cfg(feature = "test-support")]
    #[test]
    fn the_focus_in_a_foreign_element_is_seen() {
        use gpui_kit::FocusHandle;
        static QUESTION: Module = Module::new("thread/Question/Question.module.css");
        static LAUNCH: Module = Module::new("coordinator/TaskLaunch/TaskLaunch.module.css");
        static LIGHTS: Module = Module::new("chrome/WindowButtons/WindowButtons.module.css");
        let handles: Rc<RefCell<Vec<FocusHandle>>> = Rc::default();
        let mut app = app();
        let cx = open(&mut app, {
            let handles = handles.clone();
            move |window, cx| {
                handles.borrow_mut().clear();
                // What a component of GPUI's own draws: something that takes the focus, with no class and no state
                // the engine is told.
                let mut field = |name: &'static str| {
                    let handle = window
                        .use_keyed_state(name, cx, |_, cx| cx.focus_handle())
                        .read(cx)
                        .clone();
                    handles.borrow_mut().push(handle.clone());
                    div().id(name).track_focus(&handle).w(px(40.)).h(px(10.))
                };
                El::new()
                    .child(
                        el(&QUESTION, "option")
                            .id("option")
                            .child(el(&QUESTION, "input").tag("input").element(field("typed"))),
                    )
                    .child(
                        // Round, as a square ring is painted as four bars, none of them a box with a border.
                        el(&LAUNCH, "pickable")
                            .id("row")
                            .style("border-radius", "6px")
                            .element(field("picked")),
                    )
                    .child(
                        el(&LIGHTS, "lights")
                            .id("lights")
                            .child(el(&LIGHTS, "close").tag("button"))
                            .element(field("among")),
                    )
                    .child(
                        el(&LAUNCH, "pickable")
                            .id("worn")
                            .style("border-radius", "6px")
                            .child(el(&LAUNCH, "branch").styling(field("branch"))),
                    )
                    .into_any_element()
            }
        });
        // An outline is a box with a border and nothing in it; the light is the only disc.
        let drawn = |cx: &mut gpui_kit::VisualTestContext| {
            let quads = cx.update(|window, _| window.painted_quads());
            let mut rings: Vec<Bounds<gpui_kit::ScaledPixels>> = Vec::new();
            for quad in &quads {
                if quad.border_widths.top.as_f32() > 0. && !rings.contains(&quad.bounds) {
                    rings.push(quad.bounds);
                }
            }
            let light = quads
                .iter()
                .rfind(|quad| {
                    quad.corner_radii.top_left.as_f32() > 0.
                        && quad.border_widths.top.as_f32() == 0.
                })
                .and_then(|quad| quad.background.as_solid())
                .expect("the light");
            (rings.len(), light)
        };
        let focus = |at: usize, cx: &mut gpui_kit::VisualTestContext| {
            let handle = handles.borrow()[at].clone();
            cx.update(|window, cx| handle.focus(window, cx));
            frame(cx);
        };
        let (rest, unlit) = drawn(cx);
        // A control that takes text shows its focus however it came.
        focus(0, cx);
        assert_eq!(drawn(cx), (rest + 1, unlit));
        // Another shows it while nothing was pressed yet, as in a page just opened, and once a pointer was, the focus the
        // keyboard gave it.
        focus(1, cx);
        assert_eq!(drawn(cx), (rest + 1, unlit));
        crate::harness::click(gpui_kit::point(px(300.), px(300.)), cx);
        focus(1, cx);
        assert_eq!(drawn(cx), (rest, unlit));
        crate::harness::keys("a", cx);
        frame(cx);
        assert_eq!(drawn(cx), (rest + 1, unlit));
        // `.lights:focus-within .close::before`: red while the focus is among the lights, once its
        // `transition: background var(--fast)` has run.
        let fast = std::time::Duration::from_millis(200);
        focus(2, cx);
        crate::harness::after(fast, cx);
        let (rings, lit) = drawn(cx);
        assert_eq!(rings, rest);
        assert_ne!(lit, unlit);
        // So does what is drawn as a component, in the row that asks it.
        focus(3, cx);
        assert_eq!(drawn(cx).0, rest + 1);
        cx.update(|window, cx| window.blur(cx));
        frame(cx);
        crate::harness::after(fast, cx);
        assert_eq!(drawn(cx), (rest, unlit));
    }

    /// A name beside what gives way ten thousand times as readily, as a finder's row has them, is whole where it fits.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_name_beside_what_gives_way_first_is_whole() {
        let mut app = app();
        let facts = "LimitRefundsForPartnersWhoNeverPickUpThePhone".repeat(5);
        let cx = open(&mut app, move |_, _| {
            let cut = |name: &'static str| {
                El::new()
                    .id(name)
                    .tag("span")
                    .style("min-width", "0")
                    .style("overflow", "hidden")
                    .style("text-overflow", "ellipsis")
                    .style("white-space", "nowrap")
            };
            El::new()
                .id("row")
                .style("display", "flex")
                .style("gap", "8px")
                .style("width", "560px")
                .child(
                    cut("name")
                        .style("flex", "0 1 auto")
                        .text("Opened draft pull request #2."),
                )
                .child(
                    cut("facts")
                        .style("flex", "0 10000 auto")
                        .text(facts.clone()),
                )
                .into_any_element()
        });
        cx.simulate_scale_factor_change(1.);
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let painted = cx.update(|window, _| crate::observe::painted_text(window));
        let texts: Vec<String> = painted.iter().map(|line| line.text.to_string()).collect();
        assert_eq!(texts[0], "Opened draft pull request #2.");
        assert!(texts[1].ends_with('…'));
    }

    /// A long name in a list that wraps keeps to its column, and the column to its page.
    #[test]
    fn a_long_name_in_a_wrapping_list_keeps_to_its_column() {
        let name = "northwind-invoicing-partner-export-service-with-a-long-name";
        for (justify, repo, scroll) in [
            ("start", "inline-flex", "auto"),
            ("stretch", "inline-flex", "auto"),
            ("start", "block", "auto"),
            ("start", "inline-flex", "visible"),
        ] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                El::new()
                    .style("display", "flex")
                    .style("justify-content", "center")
                    .style("width", "299px")
                    .style("padding", "40px")
                    .style("box-sizing", "border-box")
                    .style("overflow-y", scroll)
                    .child(
                        El::new()
                            .style("display", "grid")
                            .style("justify-items", justify)
                            .style("width", "100%")
                            .style("max-width", "380px")
                            .style("min-width", "0")
                            .child(El::new().text("Top"))
                            .child(
                                El::new()
                                    .style("display", "flex")
                                    .style("flex-wrap", "wrap")
                                    .style("min-width", "0")
                                    .style("gap", "6px 14px")
                                    .child(
                                        El::new()
                                            .style("display", repo)
                                            .style("min-width", "0")
                                            .text("northwind-app"),
                                    )
                                    .child(
                                        El::new()
                                            .style("display", repo)
                                            .style("align-items", "center")
                                            .style("gap", "6px")
                                            .child(
                                                El::new()
                                                    .style("width", "12px")
                                                    .style("height", "12px")
                                                    .style("flex", "none"),
                                            )
                                            .style("min-width", "0")
                                            .style("overflow-wrap", "anywhere")
                                            .text(name),
                                    ),
                            ),
                    )
                    .into_any_element()
            });
            cx.update(|window, _| window.keep_painted_text(true));
            frame(cx);
            let lines = cx.update(|window, _| crate::observe::painted_text(window));
            let said: Vec<_> = (lines.iter())
                .map(|line| {
                    let (x, width) = (line.bounds.origin.x, line.bounds.size.width);
                    (line.text.to_string(), f32::from(x), f32::from(width))
                })
                .collect();
            // Within the 219px its padding leaves, in the page's 16px.
            let within = |(_, x, width): &(String, f32, f32)| *x >= 56. && x + width <= 275.;
            assert!(
                said.iter().all(within),
                "{justify} {repo} {scroll}: {said:?}"
            );
        }
    }

    /// What `@media` asks of the theme is answered by the window's, whatever its tokens are laid over with.
    #[test]
    fn media_is_dark_in_the_dark_theme() {
        use crate::theme::{Appearance, Theme};
        let mut app = app();
        let cx = open(&mut app, |_, _| El::new().into_any_element());
        for appearance in [Appearance::Light, Appearance::Dark] {
            let dark = cx.update(|window, cx| {
                Theme::set(appearance, cx);
                media(window, cx).dark
            });
            assert_eq!(dark, appearance == Appearance::Dark);
        }
    }

    /// An outline follows each corner of its box, the consumer's where it sets one, and a square one stays square however
    /// far out the ring is.
    #[cfg(feature = "test-support")]
    #[test]
    fn an_outline_follows_each_corner() {
        // A split button's end: its corners are the consumer's on one side alone.
        let end = StyleRefinement::default().rounded_l_none();
        for (given, corners) in [
            (StyleRefinement::default(), [15., 15., 0., 0.]),
            (end, [0., 15., 0., 0.]),
            (
                StyleRefinement::default().rounded_br(px(4.)),
                [15., 15., 9., 0.],
            ),
        ] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                El::new()
                    .style("width", "100px")
                    .style("height", "40px")
                    .style("border-radius", "10px 10px 0 0")
                    .style("outline", "2px solid #f00")
                    .style("outline-offset", "3px")
                    .refine(&given)
                    .into_any_element()
            });
            let quads = cx.update(|window, _| window.painted_quads());
            let ring = (quads.iter())
                .find(|quad| quad.border_widths.top.as_f32() > 0.)
                .expect("the ring");
            let scale = cx.update(|window, _| window.scale_factor());
            let drawn = ring.corner_radii.map(|radius| radius.as_f32() / scale);
            let drawn = [
                drawn.top_left,
                drawn.top_right,
                drawn.bottom_right,
                drawn.bottom_left,
            ];
            assert_eq!(drawn, corners);
        }
    }

    /// An outline is drawn round a box that cuts what it holds, not cut with it.
    #[cfg(feature = "test-support")]
    #[test]
    fn an_outline_shows_round_a_box_that_cuts() {
        for overflow in ["visible", "hidden", "clip", "auto"] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let ringed = El::new()
                    .style("width", "50px")
                    .style("height", "6px")
                    .style("border-radius", "3px")
                    .style("overflow", overflow)
                    .style("outline", "2px solid #f00")
                    .style("outline-offset", "3px");
                (El::new().style("padding", "6px").child(ringed)).into_any_element()
            });
            // A ring is painted in bands, each cut to its own: all of them together show it whole.
            let quads = cx.update(|window, _| window.painted_quads());
            let bands: Vec<_> = (quads.iter())
                .filter(|quad| quad.border_widths.top.as_f32() > 0.)
                .collect();
            let ring = bands.first().expect("the ring").bounds;
            let shown = (bands.iter())
                .map(|band| band.bounds.intersect(&band.content_mask.bounds))
                .reduce(|one, two| one.union(&two))
                .expect("a band");
            assert_eq!(shown, ring, "overflow: {overflow}");
        }
    }

    /// The ring of what a box holds is none of what it scrolls to, on any side, as an outline is of no box's overflow.
    #[cfg(feature = "test-support")]
    #[test]
    fn what_a_box_holds_has_a_ring_that_does_not_scroll_it() {
        for overflow in ["auto", "visible"] {
            let mut app = app();
            let handle = gpui_kit::ScrollHandle::new();
            let held = handle.clone();
            let cx = open(&mut app, move |_, _| {
                use gpui_kit::StatefulInteractiveElement as _;
                let ringed = El::new()
                    .style("width", "24px")
                    .style("height", "12px")
                    .style("outline", "2px solid #f00")
                    .style("outline-offset", "3px");
                let scrolls = El::new()
                    .id("scrolls")
                    .on(div().id("scrolls").track_scroll(&held))
                    .style("width", "24px")
                    .style("max-height", "36px")
                    .style("overflow", overflow)
                    .child(ringed);
                (El::new().style("padding", "20px").child(scrolls)).into_any_element()
            });
            assert_eq!(handle.max_offset(), point(px(0.), px(0.)));
            // It is drawn round it all the same, where the box doesn't cut it away.
            let quads = cx.update(|window, _| window.painted_quads());
            let scale = cx.update(|window, _| window.scale_factor());
            let ring =
                (quads.first()).map(|quad| quad.bounds.size.map(|side| side.as_f32() / scale));
            if overflow == "visible" {
                let ring = ring.expect("the ring");
                assert_eq!((ring.width, ring.height), (34., 22.));
            }
        }
    }

    /// `animation-play-state: paused` holds an animation where it was when it paused, and running again it goes on
    /// from there.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_paused_animation_holds_where_it_paused() {
        let paused = Rc::new(std::cell::Cell::new(false));
        let mut app = app();
        let cx = open(&mut app, {
            let paused = paused.clone();
            move |_, _| {
                // LiveDot's `ping`: from scale(0.6) to scale(1.7) at 70%, here over a second, linear.
                el(&DOT, "dot")
                    .id("dot")
                    .style("width", "100px")
                    .style("height", "100px")
                    .style("background", "#f00")
                    .style("animation", "ping 1s linear infinite")
                    .style(
                        "animation-play-state",
                        if paused.get() { "paused" } else { "running" },
                    )
                    .into_any_element()
            }
        });
        // As it shows, whether the scene moves it or it is drawn where it is.
        let width = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| {
                window.advance_scene(cx);
                let quads = window.painted_quads();
                let red = quads.iter().find(|quad| {
                    let ink = quad.background.as_solid();
                    ink.is_some_and(|ink| ink.s > 0.9 && ink.h < 0.01)
                });
                red.expect("the dot").bounds.size.width.as_f32() / window.scale_factor()
            })
        };
        let at = |run: f32| 100. * (0.6 + 1.1 * run / 0.7);
        after(Duration::from_millis(210), cx);
        let held = width(cx);
        assert!((held - at(0.21)).abs() < 0.5, "{held}");
        paused.set(true);
        frame(cx);
        after(Duration::from_millis(300), cx);
        assert!(
            (width(cx) - held).abs() < 0.01,
            "{} after {held}",
            width(cx)
        );
        paused.set(false);
        frame(cx);
        after(Duration::from_millis(100), cx);
        let went_on = width(cx);
        assert!((went_on - at(0.31)).abs() < 0.5, "{went_on}");
    }

    /// `1ch` is the advance of "0" in the element's own font at its own size: a font it inherits from a part above
    /// it, at the size it sets itself.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_ch_is_the_advance_of_a_zero() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(600.))
                .child(
                    El::new()
                        .id("mono")
                        .style("font-family", "'Inter Variable'")
                        .style("font-size", "20px")
                        .child(seen("four", Role::Heading, "10px").style("width", "4ch"))
                        .child(
                            seen("small", Role::Image, "10px")
                                .style("font-size", "10px")
                                .style("width", "0")
                                .style("min-width", "4ch"),
                        ),
                )
                .into_any_element()
        });
        let zero = cx.update(|window, _| {
            let system = window.text_system();
            let inter = system.resolve_font(&gpui_kit::font("Inter Variable"));
            f32::from(system.ch_advance(inter, px(20.)).expect("Inter has a 0"))
        });
        // Not half an em, which is what a font with no "0" comes to.
        assert!(zero > 10.5, "{zero}");
        let four = f32::from(bounds_of(cx, Role::Heading).size.width);
        let small = f32::from(bounds_of(cx, Role::Image).size.width);
        assert!((four - 4. * zero).abs() < 0.02, "{four} of {zero}");
        assert!((small - 2. * zero).abs() < 0.02, "{small} of {zero}");
    }

    /// `1lh` under a line height that is a number is of the element's own font size, where the number comes from an
    /// element the engine didn't make too: Finder's input, 14.5px under the root's 1.45, is 21.03px tall.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_line_height_that_is_a_number_is_times_the_elements_own_font() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(300.))
                .text_size(px(13.))
                .line_height(gpui_kit::relative(1.45))
                .child(seen("input", Role::Heading, "1lh").style("font-size", "14.5px"))
                .child(
                    El::new()
                        .style("font-size", "20px")
                        .child(seen("under", Role::Image, "1lh").style("font-size", "10px")),
                )
                .into_any_element()
        });
        let input = f32::from(bounds_of(cx, Role::Heading).size.height);
        assert!((input - 14.5 * 1.45).abs() < 0.02, "{input}");
        let under = f32::from(bounds_of(cx, Role::Image).size.height);
        assert!((under - 14.5).abs() < 0.02, "{under}");
    }

    /// A size of `min()`, `max()` or `clamp()` of a share and lengths is the share, no more and no less than the
    /// lengths, and than the `max-width` beside it.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_size_of_a_share_and_lengths_is_held_between_them() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let wide = |id: &'static str, role: Role, width: &'static str| {
                seen(id, role, "10px").style("width", width)
            };
            div()
                .w(px(300.))
                .h(px(50.))
                .child(
                    El::new()
                        .id("box")
                        .style("height", "50px")
                        .child(wide("most", Role::Heading, "min(50%, 100px)"))
                        .child(wide("share", Role::Image, "min(50%, 200px)"))
                        .child(wide("least", Role::Note, "max(8px, 30%)"))
                        .child(wide("length", Role::Label, "max(200px, 50%)"))
                        .child(wide("clamped", Role::Group, "clamp(100px, 10%, 200px)"))
                        .child(
                            wide("under", Role::Button, "max(200px, 50%)")
                                .style("max-width", "120px"),
                        )
                        .child(
                            seen("tall", Role::Link, "min(740px, 100%)")
                                .style("position", "absolute")
                                .style("top", "0"),
                        )
                        .style("position", "relative"),
                )
                .into_any_element()
        });
        let width =
            |cx: &mut gpui_kit::VisualTestContext, role| f32::from(bounds_of(cx, role).size.width);
        assert_eq!(width(cx, Role::Heading), 100.);
        assert_eq!(width(cx, Role::Image), 150.);
        assert_eq!(width(cx, Role::Note), 90.);
        assert_eq!(width(cx, Role::Label), 200.);
        assert_eq!(width(cx, Role::Group), 100.);
        assert_eq!(width(cx, Role::Button), 120.);
        assert_eq!(f32::from(bounds_of(cx, Role::Link).size.height), 50.);
    }

    /// `font: inherit` takes the parent's line height with its font: base.css's on a `button`, whose words are set
    /// on the line of the element it is in, at its own font size where it sets one after.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_font_that_is_inherited_brings_its_line_height() {
        let mut app = app();
        let cx =
            open(&mut app, |_, _| {
                let button = |id: &'static str, role: Role| {
                    El::new()
                        .tag("button")
                        .id(id)
                        .on(div().id(id).role(role))
                        .observed()
                        .style("display", "block")
                        .style("line-height", "1")
                        .style("font", "inherit")
                        .text("Go")
                };
                div()
                    .w(px(300.))
                    .child(
                        El::new()
                            .id("root")
                            .style("font", "10px/2 'Inter Variable'")
                            .child(button("same", Role::Button))
                            .child(button("own", Role::Link).style("font-size", "20px"))
                            .child(El::new().text("Then ").child(
                                button("among", Role::Image).style("display", "inline-block"),
                            )),
                    )
                    .into_any_element()
            });
        assert_eq!(f32::from(bounds_of(cx, Role::Button).size.height), 20.);
        assert_eq!(f32::from(bounds_of(cx, Role::Link).size.height), 40.);
        assert_eq!(f32::from(bounds_of(cx, Role::Image).size.height), 20.);
    }

    /// `display: none` on a pseudo-element draws none, though an earlier rule gave it `content`: Turn's
    /// `.marked::before` takes away the square `.who::before` draws, and its gap with it.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_pseudo_element_that_is_not_displayed_is_not_drawn() {
        static TURN: Module = Module::new("thread/Turn/Turn.module.css");
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let who = |id: &'static str, role: Role, class: &'static str| {
                el(&TURN, class)
                    .id(id)
                    .on(div().id(id).role(role))
                    .observed()
                    .child(El::new().style("width", "20px").style("height", "8px"))
            };
            div()
                .w(px(300.))
                .child(
                    El::new()
                        .id("head")
                        .style("display", "flex")
                        .child(who("who", Role::Heading, "who"))
                        .child(who("marked", Role::Image, "who marked")),
                )
                .into_any_element()
        });
        // The 8px square and the 7px gap before what it holds, and neither.
        assert_eq!(f32::from(bounds_of(cx, Role::Heading).size.width), 35.);
        assert_eq!(f32::from(bounds_of(cx, Role::Image).size.width), 20.);
    }

    /// The web kit's VisuallyHidden (`position: absolute`, a 1px box, `overflow: hidden`, `clip-path: inset(50%)`):
    /// words for a screen reader alone. Nothing of them is painted, and no line of theirs is among the lines the
    /// frame drew; they are in the accessibility tree all the same, where they are laid out.
    #[cfg(feature = "test-support")]
    #[test]
    fn words_clipped_away_whole_are_not_painted() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            El::new()
                .style("position", "relative")
                .style("width", "200px")
                .child(El::new().text("Shown"))
                .child(
                    El::new()
                        .tag("span")
                        .id("hidden")
                        .on(div().id("hidden").role(Role::Note))
                        .observed()
                        .style("position", "absolute")
                        .style("width", "1px")
                        .style("height", "1px")
                        .style("overflow", "hidden")
                        .style("clip-path", "inset(50%)")
                        .style("white-space", "nowrap")
                        .text("Hidden words"),
                )
                .child(El::new().text("After"))
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let lines: Vec<String> = cx.update(|window, _| {
            crate::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        });
        assert_eq!(lines, ["Shown", "After"]);
        let hidden = nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::Note)
            .expect("the hidden words' part");
        assert_eq!(hidden.bounds.size, gpui_kit::size(px(1.), px(1.)));
        assert!(!hidden.visible);
        assert!(hidden.lines.is_empty());
    }

    /// `clip-path: inset()` cuts what an element paints to its box less the insets, a share being of the box, and an
    /// inset below zero reaching past it (OtherTools' drawer, cut below and never above).
    #[cfg(feature = "test-support")]
    #[test]
    fn an_inset_clip_cuts_what_is_painted() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            El::new()
                .style("padding", "20px")
                .child(
                    El::new()
                        .id("cut")
                        .on(div().id("cut").role(Role::Group))
                        .observed()
                        .style("width", "100px")
                        .style("height", "40px")
                        .style("clip-path", "inset(-10px 25% 10px 5px)")
                        .child(
                            El::new()
                                .style("width", "100px")
                                .style("height", "40px")
                                .style("background", "#e0685c"),
                        ),
                )
                .into_any_element()
        });
        let cut = bounds_of(cx, Role::Group);
        let (quads, scale) = cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
        let quad = quads
            .iter()
            .rfind(|quad| quad.bounds.size.width.as_f32() == 100. * scale)
            .expect("the box");
        let mask = quad.content_mask.bounds;
        let at = |length: gpui_kit::ScaledPixels| px(length.as_f32() / scale);
        assert_eq!(at(mask.left()), cut.left() + px(5.));
        assert_eq!(at(mask.right()), cut.right() - px(25.));
        assert_eq!(at(mask.bottom()), cut.bottom() - px(10.));
        assert!(at(mask.top()) <= cut.top());
    }

    /// `transform: rotate()` by quarter turns draws an element turned about its middle, laid out where it is: a
    /// box 30px across and 10px down stands 10px across and 30px down about the same middle at a quarter turn
    /// either way, and its corner rounded at the top left goes round with it. At an angle between, its box is drawn
    /// at the nearest quarter: at 45 degrees, as it is laid out.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_quarter_turn_is_drawn_turned() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let turned = |id: &'static str, role: Role, transform: &'static str| {
                El::new()
                    .id(id)
                    .on(div().id(id).role(role))
                    .observed()
                    .style("margin", "20px")
                    .style("width", "30px")
                    .style("height", "10px")
                    .style("border-radius", "4px 0 0 0")
                    .style("background", "#e0685c")
                    .style("transform", transform)
            };
            El::new()
                .child(turned("flat", Role::Label, "none"))
                .child(turned("quarter", Role::Heading, "rotate(90deg)"))
                .child(turned("half", Role::Image, "rotate(180deg)"))
                .child(turned("back", Role::Note, "rotate(-90deg) scale(1)"))
                .child(turned("three", Role::Group, "rotate(270deg)"))
                .child(turned("askew", Role::Status, "rotate(45deg)"))
                .into_any_element()
        });
        let (quads, scale) = cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
        let at = |length: gpui_kit::ScaledPixels| length.as_f32() / scale;
        // A box with a rounded corner is painted in strips, each the whole box cut to the strip.
        let mut boxes: Vec<_> = quads
            .iter()
            .filter(|quad| {
                let corners = &quad.corner_radii;
                [
                    corners.top_left,
                    corners.top_right,
                    corners.bottom_right,
                    corners.bottom_left,
                ]
                .iter()
                .any(|corner| at(*corner) == 4.)
            })
            .collect();
        boxes.dedup_by_key(|quad| quad.bounds);
        assert_eq!(boxes.len(), 6);
        let mut drawn = |role: Role, at_box: usize| {
            let laid = bounds_of(cx, role);
            assert_eq!(laid.size, gpui_kit::size(px(30.), px(10.)));
            let quad = boxes[at_box];
            let corners = &quad.corner_radii;
            (
                // Where its box is drawn, from where it is laid out.
                (
                    at(quad.bounds.left()) - f32::from(laid.left()),
                    at(quad.bounds.top()) - f32::from(laid.top()),
                    at(quad.bounds.size.width),
                    at(quad.bounds.size.height),
                ),
                [
                    corners.top_left,
                    corners.top_right,
                    corners.bottom_right,
                    corners.bottom_left,
                ]
                .map(at),
            )
        };
        let (across, down) = ((0., 0., 30., 10.), (10., -10., 10., 30.));
        assert_eq!(drawn(Role::Label, 0), (across, [4., 0., 0., 0.]));
        assert_eq!(drawn(Role::Heading, 1), (down, [0., 4., 0., 0.]));
        assert_eq!(drawn(Role::Image, 2), (across, [0., 0., 4., 0.]));
        assert_eq!(drawn(Role::Note, 3), (down, [0., 0., 0., 4.]));
        assert_eq!(drawn(Role::Group, 4), (down, [0., 0., 0., 4.]));
        assert_eq!(drawn(Role::Status, 5), (across, [4., 0., 0., 0.]));
    }

    /// What an element's text inherits goes on into a component drawn inside it, whose tree is its own: its capitals,
    /// and none into a control, which a browser's own sheet sets anew.
    #[test]
    fn text_inherits_into_a_component_drawn_inside() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .child(
                    El::new()
                        .style("text-transform", "uppercase")
                        .element(El::new().tag("p").text("kept notes"))
                        .element(El::new().tag("button").id("clear").text("clear these")),
                )
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let painted: Vec<String> = cx
            .update(|window, _| crate::observe::painted_text(window))
            .iter()
            .map(|line| line.text.to_string())
            .collect();
        assert_eq!(painted, ["KEPT NOTES", "clear these"]);
    }

    /// A transition between two turns lands where CSS has it: a chevron that turns from pointing down to pointing
    /// up is drawn at a half turn once its transition is over.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_transition_between_turns_lands_on_its_end() {
        let mut app = app();
        let open_now = Rc::new(std::cell::Cell::new(false));
        let now = open_now.clone();
        let cx = open(&mut app, move |_, _| {
            div()
                .child(
                    El::new()
                        .id("chevron")
                        .style("width", "16px")
                        .style("height", "16px")
                        .style("border-radius", "4px 0 0 0")
                        .style("background", "#e0685c")
                        .style(
                            "transform",
                            if now.get() {
                                "rotate(180deg)"
                            } else {
                                "rotate(0deg)"
                            },
                        )
                        .style("transition", "transform 200ms linear"),
                )
                .into_any_element()
        });
        let corners = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| {
                let scale = window.scale_factor();
                let quads = window.painted_quads();
                let quad = quads
                    .iter()
                    .rfind(|quad| quad.bounds.size.width.as_f32() == 16. * scale)
                    .expect("the chevron");
                let corners = &quad.corner_radii;
                [
                    corners.top_left,
                    corners.top_right,
                    corners.bottom_right,
                    corners.bottom_left,
                ]
                .map(|corner| corner.as_f32() / scale)
            })
        };
        assert_eq!(corners(cx), [4., 0., 0., 0.]);
        open_now.set(true);
        frame(cx);
        after(Duration::from_millis(300), cx);
        assert_eq!(corners(cx), [0., 0., 4., 0.]);
    }
}
/// Out of every part being drawn, after a panic in one ([`crate::panicked`]).
pub(crate) fn forget() {
    ABOVE.take();
    ROOT.take();
}
