#[cfg(feature = "profiler")]
use crate::DebugFrameOverlayMode;
#[cfg(any(feature = "inspector", debug_assertions))]
use crate::Inspector;
#[cfg(feature = "profiler")]
use crate::profiler;
use crate::stacking::StackMark;
use crate::subscription::SingleSubscriberSet;
use crate::taffy::TaffyLayoutEngine;
use crate::{
    Action, AnyDrag, AnyElement, AnyImageCache, AnyTooltip, AnyView, App, AppContext, Arena, Asset,
    AsyncWindowContext, AtlasKey, AtlasTextureId, AtlasTile, AvailableSpace, Backdrop,
    BackdropFilter, Background, BorderStyle, Bounds, BoxShadow, Capslock, Context, Corners,
    CursorHideMode, CursorStyle, Decorations, DevicePixels, DispatchActionListener, DispatchNodeId,
    DispatchTree, DisplayBeat, DisplayId, DisplayTime, Edges, Effect, Entity, EntityId,
    EventEmitter, FileDropEvent, FontId, FrameTime, Global, GlobalElementId, GlyphId, GpuSpecs,
    HeldScroll, Hsla, ImageId, InputHandler, InputPreference, IsZero, KeyBinding, KeyContext,
    KeyDownEvent, KeyEvent, Keystroke, KeystrokeEvent, LayoutId, LetterSpacing, LineLayoutIndex,
    LoopMotion, Modifiers, ModifiersChangedEvent, MonochromeSprite, MouseButton, MouseEvent,
    MouseMoveEvent, MouseUpEvent, PaintedLoop, PaintedPath, Path, PathHash, Pixels, PlatformAtlas,
    PlatformDisplay, PlatformInput, PlatformInputHandler, PlatformWindow, Point, PolychromeSprite,
    Priority, PromptButton, PromptLevel, Quad, Radians, Render, RenderGlyphParams, RenderImage,
    RenderImageParams, RenderSvgParams, Replay, ResizeEdge, Rgba, RoundedClip, Rounding,
    SMOOTH_SVG_SCALE_FACTOR, SUBPIXEL_VARIANTS_X, SUBPIXEL_VARIANTS_Y, ScaledPixels, Scene, Shadow,
    SharedString, Size, SpriteAnimation, SpriteAnimationId, StrikethroughStyle, Style,
    SubpixelSprite, Subscription, SystemWindowTab, SystemWindowTabController, TabPlace, TabStopMap,
    Task, TextInputConfiguration, TextInputStateChange, TextRenderingMode, TextStyle,
    TextStyleRefinement, ThermalState, TransformationMatrix, Underline, UnderlineStyle,
    WindowAppearance, WindowBackgroundAppearance, WindowBounds, WindowControls, WindowDecorations,
    WindowInsets, WindowOptions, WindowParams, WindowTextSystem, WindowVisibility,
    looped::Carried,
    point,
    prelude::*,
    px, rems,
    scene::{Fade, Ink},
    size, transparent_black,
};

use crate::gestures::{GestureTuning, RecognizedTouchGesture, TouchGestureRecognizer};
use crate::interactive::TouchEvent;
use anyhow::{Context as _, Result, anyhow};
use derive_more::{Deref, DerefMut};
use futures::channel::oneshot;
use gpui_scheduler::Instant;
use gpui_util::{
    ResultExt,
    collections::{FxHashMap, FxHashSet},
    measure, post_inc,
};
use itertools::FoldWhile::{Continue, Done};
use itertools::Itertools;
#[cfg(any(target_os = "macos", target_os = "ios"))]
use objc2_core_foundation::CFRetained;
#[cfg(any(target_os = "macos", target_os = "ios"))]
use objc2_core_video::CVPixelBuffer;
use parking_lot::{RwLock, RwLockUpgradableReadGuard};
use raw_window_handle::{HandleError, HasDisplayHandle, HasWindowHandle};
use refineable::Refineable;
use slotmap::SlotMap;
use smallvec::SmallVec;
use std::{
    any::{Any, TypeId},
    borrow::Cow,
    cell::{Cell, RefCell},
    cmp,
    fmt::{Debug, Display},
    hash::{Hash, Hasher},
    marker::PhantomData,
    mem,
    ops::Range,
    rc::Rc,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
    thread::AccessError,
    time::Duration,
};
use uuid::Uuid;

pub(crate) mod a11y;
mod native_view;
mod prompts;

pub use a11y::A11ySubtreeBuilder;
use native_view::NativeViewState;
pub use native_view::{NativeView, NativeViewId};

use self::a11y::A11y;
#[cfg(not(target_family = "wasm"))]
use self::a11y::ROOT_NODE_ID;
use crate::util::{
    LAYOUT_UNITS_PER_PIXEL, atomic_incr_if_not_zero, border_width_to_device_pixel,
    ceil_to_device_pixel, floor_to_device_pixel, round_half_toward_zero,
    round_half_toward_zero_f64, round_stroke_to_device_pixel, round_to_device_pixel,
    round_to_layout_unit, snap_to_pixel, to_layout_unit,
};
pub use prompts::*;

/// Default window size used when no explicit size is provided.
pub const DEFAULT_WINDOW_SIZE: Size<Pixels> = size(px(1536.), px(1095.));

/// A 6:5 aspect ratio minimum window size to be used for functional,
/// additional-to-main-Zed windows, like the settings and rules library windows.
pub const DEFAULT_ADDITIONAL_WINDOW_SIZE: Size<Pixels> = Size {
    width: Pixels(900.),
    height: Pixels(750.),
};

/// Represents the two different phases when dispatching events.
#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub enum DispatchPhase {
    /// After the capture phase comes the bubble phase, in which mouse event listeners are
    /// invoked front to back and keyboard event listeners are invoked from the focused element
    /// to the root of the element tree. This is the phase you'll most commonly want to use when
    /// registering event listeners.
    #[default]
    Bubble,
    /// During the initial capture phase, mouse event listeners are invoked back to front, and keyboard
    /// listeners are invoked from the root of the tree downward toward the focused element. This phase
    /// is used for special purposes such as clearing the "pressed" state for click events. If
    /// you stop event propagation during this phase, you need to know what you're doing. Handlers
    /// outside of the immediate region may rely on detecting non-local events during this phase.
    Capture,
}

impl DispatchPhase {
    /// Returns true if this represents the "bubble" phase.
    #[inline]
    pub fn bubble(self) -> bool {
        self == DispatchPhase::Bubble
    }

    /// Returns true if this represents the "capture" phase.
    #[inline]
    pub fn capture(self) -> bool {
        self == DispatchPhase::Capture
    }
}

struct WindowInvalidatorInner {
    #[cfg(feature = "profiler")]
    pub window_id: WindowId,
    pub dirty: bool,
    pub draw_phase: DrawPhase,
    pub dirty_views: FxHashSet<EntityId>,
    pub update_count: usize,
    #[cfg(feature = "profiler")]
    pub frame_dirty: FrameDirtyAccumulator,
    pub platform_waker: Option<Rc<dyn Fn()>>,
}

/// Per-frame invalidation bookkeeping, drained at draw time and emitted to the
/// frame profiler. Tracks when the current frame first became dirty and how
/// many invalidations were coalesced into it, whenever the profiler is
/// compiled in. Retention of the resulting per-frame records is what
/// `profiler::trace_enabled()` controls, not this measurement.
#[cfg(feature = "profiler")]
#[derive(Default)]
struct FrameDirtyAccumulator {
    dirty_at: Option<Instant>,
    invalidations: u64,
}

#[derive(Clone)]
pub(crate) struct WindowInvalidator {
    inner: Rc<RefCell<WindowInvalidatorInner>>,
}

impl WindowInvalidator {
    pub fn new(#[allow(unused_variables)] window_id: WindowId) -> Self {
        WindowInvalidator {
            inner: Rc::new(RefCell::new(WindowInvalidatorInner {
                #[cfg(feature = "profiler")]
                window_id,
                dirty: true,
                draw_phase: DrawPhase::None,
                dirty_views: FxHashSet::default(),
                update_count: 0,
                #[cfg(feature = "profiler")]
                frame_dirty: FrameDirtyAccumulator::default(),
                platform_waker: None,
            })),
        }
    }

    pub fn invalidate_view(&self, entity: EntityId, cx: &mut App) -> bool {
        let mut inner = self.inner.borrow_mut();
        inner.update_count += 1;
        inner.dirty_views.insert(entity);
        if inner.draw_phase == DrawPhase::None {
            #[cfg(feature = "profiler")]
            let dirty_at = Self::record_frame_dirty(&mut inner);
            let became_dirty = !inner.dirty;
            inner.dirty = true;
            let waker = became_dirty.then(|| inner.platform_waker.clone()).flatten();
            #[cfg(feature = "profiler")]
            let window_id = inner.window_id;
            drop(inner);
            #[cfg(feature = "profiler")]
            if became_dirty {
                profiler::journal::record_frame_pending(window_id, dirty_at);
            }
            cx.push_effect(Effect::Notify { emitter: entity });
            if let Some(waker) = waker {
                waker();
            }
            true
        } else {
            false
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.inner.borrow().dirty
    }

    pub fn set_dirty(&self, dirty: bool) {
        let mut inner = self.inner.borrow_mut();
        let became_dirty = dirty && !inner.dirty;
        inner.dirty = dirty;
        if dirty {
            inner.update_count += 1;
        }
        #[cfg(feature = "profiler")]
        let dirty_at = dirty.then(|| Self::record_frame_dirty(&mut inner));
        let waker = became_dirty.then(|| inner.platform_waker.clone()).flatten();
        #[cfg(feature = "profiler")]
        let window_id = inner.window_id;
        drop(inner);
        #[cfg(feature = "profiler")]
        if became_dirty && let Some(dirty_at) = dirty_at {
            profiler::journal::record_frame_pending(window_id, dirty_at);
        }
        if let Some(waker) = waker {
            waker();
        }
    }

    pub fn set_platform_waker(&self, waker: Option<Rc<dyn Fn()>>) {
        let mut inner = self.inner.borrow_mut();
        inner.platform_waker = waker;
        let waker = inner.dirty.then(|| inner.platform_waker.clone()).flatten();
        drop(inner);
        if let Some(waker) = waker {
            waker();
        }
    }

    /// Wakes the platform's frame-request source so a frame request is
    /// delivered even if the platform stops requesting frames for idle
    /// windows. No-op on platforms without a frame waker.
    pub fn wake_platform(&self) {
        let waker = self.inner.borrow().platform_waker.clone();
        if let Some(waker) = waker {
            waker();
        }
    }

    pub(crate) fn phase(&self) -> DrawPhase {
        self.inner.borrow().draw_phase
    }

    pub fn set_phase(&self, phase: DrawPhase) {
        self.inner.borrow_mut().draw_phase = phase
    }

    pub fn update_count(&self) -> usize {
        self.inner.borrow().update_count
    }

    #[cfg(feature = "profiler")]
    fn record_frame_dirty(inner: &mut WindowInvalidatorInner) -> Instant {
        let dirty_at = *inner.frame_dirty.dirty_at.get_or_insert_with(Instant::now);
        inner.frame_dirty.invalidations += 1;
        dirty_at
    }

    #[cfg(feature = "profiler")]
    fn take_frame_dirty(&self) -> FrameDirtyAccumulator {
        mem::take(&mut self.inner.borrow_mut().frame_dirty)
    }

    /// Has `view` drawn anew in the next frame, which is drawn at once.
    pub fn dirty_view(&self, view: EntityId) {
        self.inner.borrow_mut().dirty_views.insert(view);
    }

    pub fn take_views(&self) -> FxHashSet<EntityId> {
        mem::take(&mut self.inner.borrow_mut().dirty_views)
    }

    pub fn replace_views(&self, views: FxHashSet<EntityId>) {
        self.inner.borrow_mut().dirty_views = views;
    }

    pub fn not_drawing(&self) -> bool {
        self.inner.borrow().draw_phase == DrawPhase::None
    }

    /// Whether the window is painting, rather than laying out or prepainting.
    pub fn is_painting(&self) -> bool {
        matches!(self.inner.borrow().draw_phase, DrawPhase::Paint)
    }

    #[track_caller]
    pub fn debug_assert_paint(&self) {
        debug_assert!(
            matches!(self.inner.borrow().draw_phase, DrawPhase::Paint),
            "this method can only be called during paint"
        );
    }

    #[track_caller]
    pub fn debug_assert_prepaint(&self) {
        debug_assert!(
            matches!(self.inner.borrow().draw_phase, DrawPhase::Prepaint),
            "this method can only be called during request_layout, or prepaint"
        );
    }

    #[track_caller]
    pub fn debug_assert_paint_or_prepaint(&self) {
        debug_assert!(
            matches!(
                self.inner.borrow().draw_phase,
                DrawPhase::Paint | DrawPhase::Prepaint
            ),
            "this method can only be called during request_layout, prepaint, or paint"
        );
    }
}

type AnyObserver = Box<dyn FnMut(&mut Window, &mut App) -> bool + 'static>;

pub(crate) type AnyWindowFocusListener =
    Box<dyn FnMut(&WindowFocusEvent, &mut Window, &mut App) -> bool + 'static>;

pub(crate) struct WindowFocusEvent {
    pub(crate) previous_focus_path: SmallVec<[FocusId; 8]>,
    pub(crate) current_focus_path: SmallVec<[FocusId; 8]>,
}

impl WindowFocusEvent {
    pub fn is_focus_in(&self, focus_id: FocusId) -> bool {
        !self.previous_focus_path.contains(&focus_id) && self.current_focus_path.contains(&focus_id)
    }

    pub fn is_focus_out(&self, focus_id: FocusId) -> bool {
        self.previous_focus_path.contains(&focus_id) && !self.current_focus_path.contains(&focus_id)
    }
}

/// This is provided when subscribing for `Context::on_focus_out` events.
pub struct FocusOutEvent {
    /// A weak focus handle representing what was blurred.
    pub blurred: WeakFocusHandle,
}

slotmap::new_key_type! {
    /// A globally unique identifier for a focusable element.
    pub struct FocusId;
}

thread_local! {
    /// Fallback arena used when no app-specific arena is active.
    /// In production, each window draw sets CURRENT_ELEMENT_ARENA to the app's arena.
    pub(crate) static ELEMENT_ARENA: RefCell<Arena> = RefCell::new(Arena::new(1024 * 1024));

    /// Points to the current App's element arena during draw operations.
    /// This allows multiple test Apps to have isolated arenas, preventing
    /// cross-session corruption when the scheduler interleaves their tasks.
    static CURRENT_ELEMENT_ARENA: Cell<Option<*const RefCell<Arena>>> = const { Cell::new(None) };
}

/// Whether a window draw is currently in progress on this thread.
///
/// This holds exactly while an `ElementArenaScope` is active: nested scopes
/// restore the previous (still set) arena pointer, so `CURRENT_ELEMENT_ARENA`
/// is `Some` from the outermost draw's start to its end.
///
/// The `on_request_frame` callback uses this to defer draw requests that
/// arrive re-entrantly while a draw is already on the stack (e.g. via nested
/// message pumping in the Windows window procedure), instead of running a
/// nested draw or panicking on the already-borrowed App.
pub(crate) fn draw_in_progress() -> bool {
    CURRENT_ELEMENT_ARENA.with(|current| current.get().is_some())
}

/// Allocates an element in the current arena. Uses the app-specific arena if one
/// is active (during draw), otherwise falls back to the thread-local ELEMENT_ARENA.
#[inline(always)]
pub(crate) fn with_element_arena<R>(callback: impl FnOnce(&mut Arena) -> R) -> R {
    let mut callback = Some(callback);
    let mut result = None;
    let access = with_element_arena_erased(&mut |arena| {
        result = Some(callback.take().expect("arena callback runs once")(arena));
    });
    drop(callback);
    access.expect("cannot access a Thread Local Storage value during or after destruction");
    result.expect("arena callback produces a result")
}

/// Scope guard that sets CURRENT_ELEMENT_ARENA for the duration of a draw
/// operation and tracks the arena's scope depth, so that a nested draw's
/// `ArenaClearNeeded::clear` is deferred rather than freeing memory the outer
/// draw still references (see `Arena::clear`).
///
/// Call [`ElementArenaScope::exit`] with the same arena that was entered to
/// obtain the [`ArenaClearNeeded`] token the draw now owes; requiring `exit`
/// makes it impossible to request a clear before the scope has ended. The
/// scope's teardown — restoring the thread-local and balancing `begin_scope`
/// with `end_scope` — happens in `Drop`, so the arena's scope depth stays
/// balanced on every path, including when a panic unwinds a draw before `exit`
/// is reached. (If teardown lived only in `exit`, such a panic would leave the
/// scope depth permanently elevated and defer every future clear, leaking
/// memory unboundedly.)
pub(crate) struct ElementArenaScope {
    /// The entered arena: compared against the argument in `exit`, and
    /// dereferenced in `Drop` to end its scope (see the SAFETY note there).
    entered: *const RefCell<Arena>,
    previous: Option<*const RefCell<Arena>>,
    exited: bool,
}

impl ElementArenaScope {
    /// Enter a scope where element allocations use the given arena.
    pub(crate) fn enter(arena: &RefCell<Arena>) -> Self {
        arena.borrow_mut().begin_scope();
        let previous = CURRENT_ELEMENT_ARENA.with(|current| {
            let prev = current.get();
            current.set(Some(arena as *const RefCell<Arena>));
            prev
        });
        Self {
            entered: arena as *const RefCell<Arena>,
            previous,
            exited: false,
        }
    }

    /// End the scope: restores the previously-current arena and ends the
    /// arena's clear-deferral scope. Returns the token for the arena clear the
    /// draw now owes; producing it here makes it impossible to request a clear
    /// before the scope has ended (which would be silently deferred forever).
    ///
    /// Panics if passed a different arena than was entered: ending the scope
    /// of the wrong arena would unbalance two arenas' scope depths, allowing
    /// one of them to clear while a draw still references its memory.
    pub(crate) fn exit(mut self, arena: &RefCell<Arena>) -> ArenaClearNeeded {
        assert!(
            std::ptr::eq(self.entered, arena),
            "ElementArenaScope::exit called with a different arena than was entered"
        );
        self.exited = true;
        // Teardown (restoring the thread-local and ending the arena's
        // clear-deferral scope) runs in `Drop`, which fires both here — `self`
        // is dropped as `exit` returns, before the token reaches the caller —
        // and when a panic unwinds the draw before `exit` is reached.
        ArenaClearNeeded::new(arena)
    }

    /// Ends the scope of an arena that is kept as it is, and dropped whole.
    pub(crate) fn leave(mut self) {
        self.exited = true;
    }
}

impl Drop for ElementArenaScope {
    fn drop(&mut self) {
        // Teardown lives here (rather than in `exit`) so it runs exactly once on
        // every path: `exit` consumes and drops the guard on the normal path,
        // and unwinding drops it on the panic path. Balancing `begin_scope` here
        // keeps the arena's scope depth correct even when a draw panics; if this
        // only happened in `exit`, a panic between `enter` and `exit` would leave
        // the depth elevated and defer every future clear.
        CURRENT_ELEMENT_ARENA.with(|current| {
            current.set(self.previous);
        });
        // SAFETY: `entered` came from a `&RefCell<Arena>` in `enter`, and the
        // arena (owned by the `App` being drawn) outlives this guard on both the
        // normal and unwinding paths, since the guard is a local of the draw.
        unsafe { &*self.entered }.borrow_mut().end_scope();
        if !self.exited && !std::thread::panicking() {
            debug_assert!(false, "ElementArenaScope dropped without calling exit()");
            log::error!(
                "ElementArenaScope dropped without calling exit(); \
                 the arena clear for this draw was never requested"
            );
        }
    }
}

/// Returned when the element arena has been used and so must be cleared before the next draw.
#[must_use]
pub struct ArenaClearNeeded {
    /// Identity of the arena that was drawn into. Only ever compared against
    /// another pointer in `clear`; never dereferenced.
    arena: *const RefCell<Arena>,
}

impl ArenaClearNeeded {
    /// Create a new ArenaClearNeeded token for the App whose arena was drawn
    /// into. Private: the only way to obtain one is [`ElementArenaScope::exit`].
    fn new(arena: &RefCell<Arena>) -> Self {
        Self {
            arena: arena as *const RefCell<Arena>,
        }
    }

    /// Clear the element arena of the App the draw ran against. If an enclosing
    /// draw is still in progress (this draw was nested inside it), the clear is
    /// deferred to the enclosing draw's own `ArenaClearNeeded` so that its live
    /// allocations aren't freed.
    ///
    /// Panics if passed a different App than the draw ran against, since
    /// clearing another App's arena could free memory its draws still
    /// reference.
    pub fn clear(self, cx: &mut App) {
        assert!(
            std::ptr::eq(self.arena, &*cx.element_arena),
            "ArenaClearNeeded::clear called with a different App than the draw ran against"
        );
        RefCell::borrow_mut(&cx.element_arena).clear();
    }
}

#[derive(Default)]
pub(crate) struct FocusMap {
    pub(crate) handles: SlotMap<FocusId, FocusRef>,
    pub(crate) dropped_handles: Vec<FocusId>,
}

pub(crate) struct FocusRef {
    pub(crate) ref_count: AtomicUsize,
    pub(crate) tab_index: isize,
    pub(crate) tab_stop: bool,
}

impl FocusId {
    /// Obtains whether the element associated with this handle is currently focused.
    pub fn is_focused(&self, window: &Window) -> bool {
        window.asked_focus(crate::kept::Asked::Is(*self))
    }

    /// Obtains whether the element associated with this handle contains the focused
    /// element or is itself focused.
    pub fn contains_focused(&self, window: &Window, _: &App) -> bool {
        window.asked_focus(crate::kept::Asked::Contains(*self))
    }

    /// Obtains whether the element associated with this handle is contained within the
    /// focused element or is itself focused.
    pub fn within_focused(&self, window: &Window, _: &App) -> bool {
        window.asked_focus(crate::kept::Asked::Within(*self))
    }

    /// Obtains whether this handle contains the given handle in the most recently rendered frame.
    pub(crate) fn contains(&self, other: Self, window: &Window) -> bool {
        window
            .rendered_frame
            .dispatch_tree
            .focus_contains(*self, other)
    }
}

/// A handle which can be used to track and manipulate the focused element in a window.
pub struct FocusHandle {
    pub(crate) id: FocusId,
    handles: Arc<RwLock<FocusMap>>,
    /// The index of this element in the tab order.
    pub tab_index: isize,
    /// Whether this element can be focused by tab navigation.
    pub tab_stop: bool,
}

impl std::fmt::Debug for FocusHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_fmt(format_args!("FocusHandle({:?})", self.id))
    }
}

impl FocusHandle {
    pub(crate) fn new(handles: &Arc<RwLock<FocusMap>>) -> Self {
        let id = handles.write().handles.insert(FocusRef {
            ref_count: AtomicUsize::new(1),
            tab_index: 0,
            tab_stop: false,
        });

        Self {
            id,
            tab_index: 0,
            tab_stop: false,
            handles: handles.clone(),
        }
    }

    pub(crate) fn for_id(id: FocusId, handles: &Arc<RwLock<FocusMap>>) -> Option<Self> {
        let lock = handles.read();
        let focus = lock.handles.get(id)?;
        if atomic_incr_if_not_zero(&focus.ref_count) == 0 {
            return None;
        }
        Some(Self {
            id,
            tab_index: focus.tab_index,
            tab_stop: focus.tab_stop,
            handles: handles.clone(),
        })
    }

    /// Sets the tab index of the element associated with this handle.
    pub fn tab_index(mut self, index: isize) -> Self {
        self.tab_index = index;
        if let Some(focus) = self.handles.write().handles.get_mut(self.id) {
            focus.tab_index = index;
        }
        self
    }

    /// Sets whether the element associated with this handle is a tab stop.
    ///
    /// When `false`, the element will not be included in the tab order.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        if let Some(focus) = self.handles.write().handles.get_mut(self.id) {
            focus.tab_stop = tab_stop;
        }
        self
    }

    /// Converts this focus handle into a weak variant, which does not prevent it from being released.
    pub fn downgrade(&self) -> WeakFocusHandle {
        WeakFocusHandle {
            id: self.id,
            handles: Arc::downgrade(&self.handles),
        }
    }

    /// Moves the focus to the element associated with this handle.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(self, cx)
    }

    /// Obtains whether the element associated with this handle is currently focused.
    pub fn is_focused(&self, window: &Window) -> bool {
        self.id.is_focused(window)
    }

    /// Obtains whether the element associated with this handle contains the focused
    /// element or is itself focused.
    pub fn contains_focused(&self, window: &Window, cx: &App) -> bool {
        self.id.contains_focused(window, cx)
    }

    /// Obtains whether the element associated with this handle is contained within the
    /// focused element or is itself focused.
    pub fn within_focused(&self, window: &Window, cx: &mut App) -> bool {
        self.id.within_focused(window, cx)
    }

    /// Obtains whether this handle contains the given handle in the most recently rendered frame.
    pub fn contains(&self, other: &Self, window: &Window) -> bool {
        self.id.contains(other.id, window)
    }

    /// Obtains whether the element associated with this handle is part of the most recently rendered frame.
    pub fn is_rendered(&self, window: &Window) -> bool {
        window
            .rendered_frame
            .dispatch_tree
            .focusable_node_id(self.id)
            .is_some()
    }

    /// Dispatch an action on the element that rendered this focus handle
    pub fn dispatch_action(&self, action: &dyn Action, window: &mut Window, cx: &mut App) {
        if let Some(node_id) = window
            .rendered_frame
            .dispatch_tree
            .focusable_node_id(self.id)
        {
            window.dispatch_action_on_node(node_id, action, cx)
        }
    }
}

impl Clone for FocusHandle {
    fn clone(&self) -> Self {
        Self::for_id(self.id, &self.handles).unwrap()
    }
}

impl PartialEq for FocusHandle {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for FocusHandle {}

impl Drop for FocusHandle {
    fn drop(&mut self) {
        let handles = self.handles.upgradable_read();
        let focus = handles.handles.get(self.id).expect("focus handle missing");
        let previous_count = focus.ref_count.fetch_sub(1, SeqCst);
        assert_ne!(previous_count, 0, "over-released focus handle");
        if previous_count == 1 {
            RwLockUpgradableReadGuard::upgrade(handles)
                .dropped_handles
                .push(self.id);
        }
    }
}

/// A weak reference to a focus handle.
#[derive(Clone, Debug)]
pub struct WeakFocusHandle {
    pub(crate) id: FocusId,
    pub(crate) handles: Weak<RwLock<FocusMap>>,
}

impl WeakFocusHandle {
    /// Attempts to upgrade the [WeakFocusHandle] to a [FocusHandle].
    pub fn upgrade(&self) -> Option<FocusHandle> {
        let handles = self.handles.upgrade()?;
        FocusHandle::for_id(self.id, &handles)
    }
}

impl PartialEq for WeakFocusHandle {
    fn eq(&self, other: &WeakFocusHandle) -> bool {
        self.id == other.id
    }
}

impl Eq for WeakFocusHandle {}

impl PartialEq<FocusHandle> for WeakFocusHandle {
    fn eq(&self, other: &FocusHandle) -> bool {
        self.id == other.id
    }
}

impl PartialEq<WeakFocusHandle> for FocusHandle {
    fn eq(&self, other: &WeakFocusHandle) -> bool {
        self.id == other.id
    }
}

/// Focusable allows users of your view to easily
/// focus it (using window.focus_view(cx, view))
pub trait Focusable: 'static {
    /// Returns the focus handle associated with this view.
    fn focus_handle(&self, cx: &App) -> FocusHandle;
}

impl<V: Focusable> Focusable for Entity<V> {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.read(cx).focus_handle(cx)
    }
}

/// ManagedView is a view (like a Modal, Popover, Menu, etc.)
/// where the lifecycle of the view is handled by another view.
pub trait ManagedView: Focusable + EventEmitter<DismissEvent> + Render {}

impl<M: Focusable + EventEmitter<DismissEvent> + Render> ManagedView for M {}

/// Emitted by implementers of [`ManagedView`] to indicate the view should be dismissed, such as when a view is presented as a modal.
pub struct DismissEvent;

type FrameCallback = Box<dyn FnOnce(&mut Window, &mut App)>;

pub(crate) type AnyMouseListener =
    Box<dyn FnMut(&dyn Any, DispatchPhase, &mut Window, &mut App) + 'static>;

#[derive(Clone)]
pub(crate) struct CursorStyleRequest {
    pub(crate) hitbox_id: Option<HitboxId>,
    pub(crate) style: CursorStyle,
}

#[derive(Default, Eq, PartialEq)]
pub(crate) struct HitTest {
    pub(crate) ids: SmallVec<[HitboxId; 8]>,
    pub(crate) hover_hitbox_count: usize,
}

/// A type of window control area that corresponds to the platform window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowControlArea {
    /// An area that allows dragging of the platform window.
    Drag,
    /// An area that allows closing of the platform window.
    Close,
    /// An area that allows maximizing of the platform window.
    Max,
    /// An area that allows minimizing of the platform window.
    Min,
}

/// An identifier for a [Hitbox] which also includes [HitboxBehavior].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct HitboxId(u64);

#[cfg(any(test, feature = "test-support"))]
impl HitboxId {
    /// A placeholder HitboxId exclusively for integration testing API's that
    /// need a hitbox but where the value of the hitbox does not matter. The
    /// alternative is to make the Hitbox optional but that complicates the
    /// implementation.
    pub const fn placeholder() -> Self {
        Self(0)
    }
}

impl HitboxId {
    /// Checks if the hitbox with this ID is currently hovered: whether the pointer is over it, a key
    /// pressed since or not, as a browser's `:hover` has it. Except when handling `ScrollEvent`, this
    /// is typically what you want when determining whether to handle mouse events or paint hover
    /// styles.
    ///
    /// See [`Hitbox::is_hovered`] for details.
    pub fn is_hovered(self, window: &Window) -> bool {
        let over = self.is_hovered_now(window);
        window.asked_hover(self, over);
        over
    }

    /// [`Self::is_hovered`], with nothing drawn by the answer.
    pub(crate) fn is_hovered_now(self, window: &Window) -> bool {
        // If this hitbox has captured the pointer, it's always considered hovered
        window.captured_hitbox == Some(self) || self.hit_test(window)
    }

    fn hit_test(self, window: &Window) -> bool {
        let hit_test = &window.mouse_hit_test;
        for id in hit_test.ids.iter().take(hit_test.hover_hitbox_count) {
            if self == *id {
                return true;
            }
        }
        false
    }

    /// Checks if the hitbox with this ID contains the mouse and should handle scroll events.
    /// Typically this should only be used when handling `ScrollEvent`, and otherwise
    /// `is_hovered` should be used. See the documentation of `Hitbox::is_hovered` for details about
    /// this distinction.
    pub fn should_handle_scroll(self, window: &Window) -> bool {
        window.mouse_hit_test.ids.contains(&self)
    }

    pub(crate) fn next(self) -> HitboxId {
        HitboxId(self.0.wrapping_add(1))
    }
}

/// A rectangular region that potentially blocks hitboxes inserted prior.
/// See [Window::insert_hitbox] for more details.
#[derive(Clone, Debug, Deref)]
pub struct Hitbox {
    /// A unique identifier for the hitbox.
    pub id: HitboxId,
    /// The bounds of the hitbox.
    #[deref]
    pub bounds: Bounds<Pixels>,
    /// The content mask when the hitbox was inserted.
    pub content_mask: ContentMask<Pixels>,
    /// Flags that specify hitbox behavior.
    pub behavior: HitboxBehavior,
    /// The paint scale the hitbox is drawn at: the pointer is mapped back through it.
    pub paint_scale: PaintScale,
    /// What the scene moves it with ([`Window::prepaint_moving`]).
    pub(crate) carried: Option<Rc<Carried>>,
}

#[cfg(any(test, feature = "test-support"))]
impl Hitbox {
    /// One of what `content_mask` shows of `bounds`, in no window: for a test of what takes one, wherever it is.
    pub fn placeholder(bounds: Bounds<Pixels>, content_mask: ContentMask<Pixels>) -> Self {
        Self {
            id: HitboxId::placeholder(),
            bounds,
            content_mask,
            behavior: HitboxBehavior::Normal,
            paint_scale: PaintScale::default(),
            carried: None,
        }
    }
}

/// Where a hitbox stands in its frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HitboxPlace {
    /// The hitbox it stands in, by where that is among the frame's.
    within: Option<usize>,
    /// Whether the pointer goes through it, as CSS's `pointer-events: none` has it: hit only as what holds the one that is.
    passes: bool,
    /// Whether it scrolls what is in it.
    scrolls: bool,
    /// What cuts it besides what the window shows, for one in a part that can be drawn from this frame elsewhere
    /// ([`crate::Kept::travels`]).
    loose: Option<ContentMask<Pixels>>,
}

impl HitboxPlace {
    /// As a frame shows it: not what is kept of it for the next.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn shown(&self) -> HitboxPlace {
        HitboxPlace {
            loose: None,
            ..*self
        }
    }
}

impl Hitbox {
    /// Whether it is at `position` in the window, where the scene shows it now.
    fn is_at(&self, position: Point<Pixels>) -> bool {
        let carried = (self.carried.as_ref()).map_or(position, |carried| carried.unmap(position));
        self.is_drawn_at(carried)
    }

    /// Whether it is, where it rests.
    fn is_drawn_at(&self, position: Point<Pixels>) -> bool {
        let position = match self.paint_scale.is_identity() {
            true => position,
            false => self.paint_scale.unmap_point(position),
        };
        self.bounds
            .intersect(&self.content_mask.bounds)
            .contains(&position)
    }

    /// Checks if the hitbox is currently hovered: whether the pointer is over it, a key pressed since
    /// or not, as a browser's `:hover` has it. Except when handling `ScrollEvent`, this is typically
    /// what you want when determining whether to handle mouse events or paint hover styles.
    ///
    /// This can return `false` even when the hitbox contains the mouse, if a hitbox in front of
    /// this sets `HitboxBehavior::BlockMouse` (`InteractiveElement::occlude`) or
    /// `HitboxBehavior::BlockMouseExceptScroll` (`InteractiveElement::block_mouse_except_scroll`).
    ///
    /// Handling of `ScrollEvent` should typically use `should_handle_scroll` instead.
    /// Concretely, this is due to use-cases like overlays that cause the elements under to be
    /// non-interactive while still allowing scrolling. More abstractly, this is because
    /// `is_hovered` is about element interactions directly under the mouse - mouse moves, clicks,
    /// hover styling, etc. In contrast, scrolling is about finding the current outer scrollable
    /// container.
    pub fn is_hovered(&self, window: &Window) -> bool {
        self.id.is_hovered(window)
    }

    /// Checks whether this hitbox would be hovered at `position`, regardless of the current input
    /// modality or mouse position.
    pub fn is_hovered_at(&self, position: Point<Pixels>, window: &Window) -> bool {
        let hit_test = window.rendered_frame.hit_test(position);
        hit_test
            .ids
            .iter()
            .take(hit_test.hover_hitbox_count)
            .any(|id| self.id == *id)
    }

    /// Checks if the hitbox contains the mouse and should handle scroll events. Typically this
    /// should only be used when handling `ScrollEvent`, and otherwise `is_hovered` should be
    /// used. See the documentation of `Hitbox::is_hovered` for details about this distinction.
    ///
    /// This can return `false` even when the hitbox contains the mouse, if a hitbox in front of
    /// this sets `HitboxBehavior::BlockMouse` (`InteractiveElement::occlude`).
    pub fn should_handle_scroll(&self, window: &Window) -> bool {
        self.id.should_handle_scroll(window)
    }
}

/// How the hitbox affects mouse behavior.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum HitboxBehavior {
    /// Normal hitbox mouse behavior, doesn't affect mouse handling for other hitboxes.
    #[default]
    Normal,

    /// All hitboxes behind this hitbox will be ignored and so will have `hitbox.is_hovered() ==
    /// false` and `hitbox.should_handle_scroll() == false`. Typically for elements this causes
    /// skipping of all mouse events, hover styles, and tooltips. This flag is set by
    /// [`InteractiveElement::occlude`].
    ///
    /// For mouse handlers that check those hitboxes, this behaves the same as registering a
    /// bubble-phase handler for every mouse event type:
    ///
    /// ```ignore
    /// window.on_mouse_event(move |_: &EveryMouseEventTypeHere, phase, window, cx| {
    ///     if phase == DispatchPhase::Capture && hitbox.is_hovered(window) {
    ///         cx.stop_propagation();
    ///     }
    /// })
    /// ```
    ///
    /// This has effects beyond event handling - any use of hitbox checking, such as hover
    /// styles and tooltips. These other behaviors are the main point of this mechanism. An
    /// alternative might be to not affect mouse event handling - but this would allow
    /// inconsistent UI where clicks and moves interact with elements that are not considered to
    /// be hovered.
    BlockMouse,

    /// All hitboxes behind this hitbox will have `hitbox.is_hovered() == false`, even when
    /// `hitbox.should_handle_scroll() == true`. Typically for elements this causes all mouse
    /// interaction except scroll events to be ignored - see the documentation of
    /// [`Hitbox::is_hovered`] for details. This flag is set by
    /// [`InteractiveElement::block_mouse_except_scroll`].
    ///
    /// For mouse handlers that check those hitboxes, this behaves the same as registering a
    /// bubble-phase handler for every mouse event type **except** `ScrollEvent`:
    ///
    /// ```ignore
    /// window.on_mouse_event(move |_: &EveryMouseEventTypeExceptScroll, phase, window, cx| {
    ///     if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
    ///         cx.stop_propagation();
    ///     }
    /// })
    /// ```
    ///
    /// See the documentation of [`Hitbox::is_hovered`] for details of why `ScrollEvent` is
    /// handled differently than other mouse events. If also blocking these scroll events is
    /// desired, then a `cx.stop_propagation()` handler like the one above can be used.
    ///
    /// This has effects beyond event handling - this affects any use of `is_hovered`, such as
    /// hover styles and tooltips. These other behaviors are the main point of this mechanism.
    /// An alternative might be to not affect mouse event handling - but this would allow
    /// inconsistent UI where clicks and moves interact with elements that are not considered to
    /// be hovered.
    BlockMouseExceptScroll,

    /// As a box of CSS is hit: where it is the topmost under the pointer, of those with a behavior, the hitboxes behind it
    /// are ignored but for those it stands in ([`Window::within_hitbox`]), which are hovered with it, even where it lies
    /// outside of them. Those over it that are [`Self::Normal`] are hovered besides. The wheel is for those too; and where
    /// none of them scrolls, for what scrolls behind, as in Chromium: a thread scrolls under what floats over it.
    /// Set by [`InteractiveElement::pointer_box`](crate::InteractiveElement::pointer_box).
    Box,
}

/// An identifier for a tooltip.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TooltipId(usize);

impl TooltipId {
    /// Checks if the tooltip is currently hovered.
    pub fn is_hovered(&self, window: &Window) -> bool {
        window
            .tooltip_bounds
            .as_ref()
            .is_some_and(|tooltip_bounds| {
                tooltip_bounds.id == *self
                    && tooltip_bounds.bounds.contains(&window.mouse_position())
            })
    }
}

pub(crate) struct TooltipBounds {
    id: TooltipId,
    bounds: Bounds<Pixels>,
}

#[derive(Clone)]
pub(crate) struct TooltipRequest {
    id: TooltipId,
    tooltip: AnyTooltip,
}

/// The paths of the elements being drawn, root first: that of the current one, a [`GlobalElementId`], is on top. Each is the
/// one it was the last time it was drawn ([`GlobalElementId::beneath`]), so neither is the path copied for each element of
/// each frame, nor are two of them compared id by id.
#[derive(Clone, Default)]
pub(crate) struct ElementIdStack {
    paths: SmallVec<[GlobalElementId; 32]>,
}

impl ElementIdStack {
    /// As it is while what is at `path` is drawn.
    pub(crate) fn at(path: &GlobalElementId) -> Self {
        Self { paths: path.down() }
    }

    pub(crate) fn push(&mut self, id: ElementId) {
        let path = GlobalElementId::beneath(self.paths.last(), id);
        self.paths.push(path);
    }

    pub(crate) fn pop(&mut self) {
        self.paths.pop();
    }

    pub(crate) fn clear(&mut self) {
        self.paths.clear();
    }

    /// The hash of the whole path on the stack.
    fn hash(&self) -> PathHash {
        self.paths.last().map_or(PathHash::EMPTY, |path| path.hash)
    }

    pub(crate) fn global_id(&self) -> GlobalElementId {
        self.paths.last().cloned().unwrap_or_default()
    }

    fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }
}

pub(crate) struct DeferredDraw {
    current_view: EntityId,
    priority: usize,
    parent_node: DispatchNodeId,
    element_id_stack: ElementIdStack,
    text_style_stack: Vec<TextStyleRefinement>,
    content_mask: Option<ContentMask<Pixels>>,
    rem_size: Pixels,
    element: Option<AnyElement>,
    absolute_offset: Point<Pixels>,
    prepaint_range: Range<PrepaintStateIndex>,
    paint_range: Range<PaintIndex>,
    /// The part kept from frame to frame it was put over the window from, if any, whose reads are its own (`kept.rs`).
    part: Option<Rc<crate::kept::Facts>>,
}

pub(crate) struct Frame {
    pub(crate) focus: Option<FocusId>,
    pub(crate) window_active: bool,
    pub(crate) element_states: FxHashMap<(GlobalElementId, TypeId), ElementStateBox>,
    pub(crate) accessed_element_states: Vec<(GlobalElementId, TypeId)>,
    pub(crate) mouse_listeners: Vec<Option<AnyMouseListener>>,
    pub(crate) dispatch_tree: DispatchTree,
    pub(crate) scene: Scene,
    pub(crate) hitboxes: Vec<Hitbox>,
    /// Where each of `hitboxes` stands.
    pub(crate) hitbox_places: Vec<HitboxPlace>,
    pub(crate) stacked_hitboxes: crate::stacking::StackedHitboxes,
    /// Whether a stack was started whose own box hasn't been drawn yet ([`Window::stack_content`]).
    pub(crate) stack_opened: bool,
    pub(crate) window_control_hitboxes: Vec<(WindowControlArea, Hitbox)>,
    /// Where each part that can be drawn from this frame is in it (`kept.rs`).
    pub(crate) records: crate::kept::Records,
    /// How often the fonts it was set in had been changed.
    fonts: usize,
    /// Whether it was read whole, and drew what is scrolled out of sight too ([`Window::is_read_whole`]).
    read_whole: bool,
    pub(crate) deferred_draws: Vec<DeferredDraw>,
    pub(crate) input_handlers: Vec<Option<PlatformInputHandler>>,
    pub(crate) tooltip_requests: Vec<Option<TooltipRequest>>,
    /// What its parts told those around them, for a copy to tell again ([`Window::note`]).
    pub(crate) notes: Vec<crate::kept::Note>,
    pub(crate) cursor_styles: Vec<CursorStyleRequest>,
    pub(crate) painted_images: Vec<RenderImageParams>,
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) debug_bounds: FxHashMap<String, Bounds<Pixels>>,
    #[cfg(any(test, feature = "test-support"))]
    debug_bounds_records: Vec<(String, Bounds<Pixels>)>,
    #[cfg(any(feature = "inspector", debug_assertions))]
    pub(crate) next_inspector_instance_ids: FxHashMap<Rc<crate::InspectorElementPath>, usize>,
    #[cfg(any(feature = "inspector", debug_assertions))]
    pub(crate) inspector_hitboxes: FxHashMap<HitboxId, crate::InspectorElementId>,
    pub(crate) tab_stops: TabStopMap,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct PrepaintStateIndex {
    pub(crate) hitboxes_index: usize,
    hitbox_marks_index: usize,
    tooltips_index: usize,
    pub(crate) notes_index: usize,
    deferred_draws_index: usize,
    dispatch_tree_index: usize,
    accessed_element_states_index: usize,
    line_layout_index: LineLayoutIndex,
    pub(crate) records_index: usize,
    pub(crate) a11y_index: usize,
}

impl PrepaintStateIndex {
    /// Whether what was prepainted from here to `end` put nothing over the window. What it told assistive technology it tells
    /// again as it is drawn where it comes to rest.
    pub(crate) fn only_itself_to(&self, end: &Self) -> bool {
        self.tooltips_index == end.tooltips_index
            && self.deferred_draws_index == end.deferred_draws_index
    }

    /// Where it is, in a stretch copied from one that began at `was` to `now`.
    pub(crate) fn moved(&self, was: &Self, now: &Self) -> Self {
        PrepaintStateIndex {
            hitboxes_index: self.hitboxes_index - was.hitboxes_index + now.hitboxes_index,
            hitbox_marks_index: self.hitbox_marks_index - was.hitbox_marks_index
                + now.hitbox_marks_index,
            tooltips_index: self.tooltips_index - was.tooltips_index + now.tooltips_index,
            notes_index: self.notes_index - was.notes_index + now.notes_index,
            deferred_draws_index: self.deferred_draws_index - was.deferred_draws_index
                + now.deferred_draws_index,
            dispatch_tree_index: self.dispatch_tree_index - was.dispatch_tree_index
                + now.dispatch_tree_index,
            accessed_element_states_index: self.accessed_element_states_index
                - was.accessed_element_states_index
                + now.accessed_element_states_index,
            records_index: self.records_index - was.records_index + now.records_index,
            a11y_index: self.a11y_index - was.a11y_index + now.a11y_index,
            line_layout_index: self
                .line_layout_index
                .moved(&was.line_layout_index, &now.line_layout_index),
        }
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct PaintIndex {
    scene_index: usize,
    #[cfg(any(test, feature = "test-support"))]
    debug_bounds_index: usize,
    mouse_listeners_index: usize,
    input_handlers_index: usize,
    cursor_styles_index: usize,
    accessed_element_states_index: usize,
    tab_handle_index: usize,
    line_layout_index: LineLayoutIndex,
    painted_images_index: usize,
    window_controls_index: usize,
    a11y_actions_index: usize,
}

impl PaintIndex {
    /// Whether what was painted from here to `end` is only drawn and pressed: nothing the system was told the place of.
    pub(crate) fn only_drawn_to(&self, end: &Self) -> bool {
        self.input_handlers_index == end.input_handlers_index
            && self.window_controls_index == end.window_controls_index
    }

    pub(crate) fn scene_to(&self, end: &Self) -> Range<usize> {
        self.scene_index..end.scene_index
    }

    /// Where it is, in a stretch copied from one that began at `was` to `now`.
    pub(crate) fn moved(&self, was: &Self, now: &Self) -> Self {
        PaintIndex {
            scene_index: self.scene_index - was.scene_index + now.scene_index,
            #[cfg(any(test, feature = "test-support"))]
            debug_bounds_index: self.debug_bounds_index - was.debug_bounds_index
                + now.debug_bounds_index,
            mouse_listeners_index: self.mouse_listeners_index - was.mouse_listeners_index
                + now.mouse_listeners_index,
            input_handlers_index: self.input_handlers_index - was.input_handlers_index
                + now.input_handlers_index,
            cursor_styles_index: self.cursor_styles_index - was.cursor_styles_index
                + now.cursor_styles_index,
            accessed_element_states_index: self.accessed_element_states_index
                - was.accessed_element_states_index
                + now.accessed_element_states_index,
            tab_handle_index: self.tab_handle_index - was.tab_handle_index + now.tab_handle_index,
            painted_images_index: self.painted_images_index - was.painted_images_index
                + now.painted_images_index,
            window_controls_index: self.window_controls_index - was.window_controls_index
                + now.window_controls_index,
            a11y_actions_index: self.a11y_actions_index - was.a11y_actions_index
                + now.a11y_actions_index,
            line_layout_index: self
                .line_layout_index
                .moved(&was.line_layout_index, &now.line_layout_index),
        }
    }
}

impl Frame {
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn record_debug_bounds(&mut self, selector: String, bounds: Bounds<Pixels>) {
        self.debug_bounds.insert(selector.clone(), bounds);
        self.debug_bounds_records.push((selector, bounds));
    }

    pub(crate) fn new(dispatch_tree: DispatchTree) -> Self {
        Frame {
            focus: None,
            window_active: false,
            element_states: FxHashMap::default(),
            accessed_element_states: Vec::new(),
            mouse_listeners: Vec::new(),
            dispatch_tree,
            scene: Scene::default(),
            hitboxes: Vec::new(),
            hitbox_places: Vec::new(),
            stacked_hitboxes: Default::default(),
            stack_opened: false,
            window_control_hitboxes: Vec::new(),
            records: Default::default(),
            fonts: 0,
            read_whole: false,
            deferred_draws: Vec::new(),
            input_handlers: Vec::new(),
            tooltip_requests: Vec::new(),
            notes: Vec::new(),
            cursor_styles: Vec::new(),
            painted_images: Vec::new(),

            #[cfg(any(test, feature = "test-support"))]
            debug_bounds: FxHashMap::default(),
            #[cfg(any(test, feature = "test-support"))]
            debug_bounds_records: Vec::new(),

            #[cfg(any(feature = "inspector", debug_assertions))]
            next_inspector_instance_ids: FxHashMap::default(),

            #[cfg(any(feature = "inspector", debug_assertions))]
            inspector_hitboxes: FxHashMap::default(),
            tab_stops: TabStopMap::default(),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.element_states.clear();
        self.accessed_element_states.clear();
        self.mouse_listeners.clear();
        self.dispatch_tree.clear();
        self.scene.clear();
        self.input_handlers.clear();
        self.tooltip_requests.clear();
        self.notes.clear();
        self.cursor_styles.clear();
        self.painted_images.clear();
        self.hitboxes.clear();
        self.hitbox_places.clear();
        self.stacked_hitboxes.clear();
        self.stack_opened = false;
        self.window_control_hitboxes.clear();
        self.records.clear();
        self.deferred_draws.clear();
        self.tab_stops.clear();
        self.focus = None;

        #[cfg(any(test, feature = "test-support"))]
        {
            self.debug_bounds.clear();
            self.debug_bounds_records.clear();
        }

        #[cfg(any(feature = "inspector", debug_assertions))]
        {
            self.next_inspector_instance_ids.clear();
            self.inspector_hitboxes.clear();
        }
    }

    pub(crate) fn cursor_style(&self, window: &Window) -> Option<CursorStyle> {
        self.cursor_styles
            .iter()
            .rev()
            .fold_while(None, |style, request| match request.hitbox_id {
                None => Done(Some(request.style)),
                Some(hitbox_id) => Continue(
                    style.or_else(|| hitbox_id.is_hovered_now(window).then_some(request.style)),
                ),
            })
            .into_inner()
    }

    pub(crate) fn hit_test(&self, position: Point<Pixels>) -> HitTest {
        let mut hit_test = HitTest::default();
        // How many are hovered, once something keeps the pointer from what is behind it.
        let mut hovered = None;
        // Whether a box keeps all but the wheel from what is behind it, which is then for what scrolls there alone.
        let mut wheel_alone = false;
        let order = self.stacked_hitboxes.order.as_deref();
        for at in (0..self.hitboxes.len()).rev() {
            let at = order.map_or(at, |order| order[at]);
            let (hitbox, place) = (&self.hitboxes[at], self.hitbox_places[at]);
            if place.passes {
                continue;
            }
            if !hitbox.is_at(position) {
                continue;
            }
            if wheel_alone && !place.scrolls {
                if hitbox.behavior == HitboxBehavior::BlockMouse {
                    break;
                }
                continue;
            }
            hit_test.ids.push(hitbox.id);
            let boxed = wheel_alone || hitbox.behavior == HitboxBehavior::Box;
            // What it stands in, from the nearest.
            let (mut scrolls, mut last) = (place.scrolls, hitbox);
            let mut within = place.within.filter(|_| boxed);
            loop {
                match last.behavior {
                    HitboxBehavior::BlockMouse => break,
                    HitboxBehavior::BlockMouseExceptScroll => {
                        hovered.get_or_insert(hit_test.ids.len());
                    }
                    HitboxBehavior::Normal | HitboxBehavior::Box => {}
                }
                let Some(at) = within else {
                    break;
                };
                let place = self.hitbox_places[at];
                last = &self.hitboxes[at];
                if (!wheel_alone || place.scrolls) && !hit_test.ids.contains(&last.id) {
                    hit_test.ids.push(last.id);
                }
                scrolls |= place.scrolls;
                within = place.within;
            }
            if boxed {
                hovered.get_or_insert(hit_test.ids.len());
                wheel_alone = true;
            }
            if last.behavior == HitboxBehavior::BlockMouse || (boxed && scrolls) {
                break;
            }
        }
        hit_test.hover_hitbox_count = hovered.unwrap_or(hit_test.ids.len());
        hit_test
    }

    pub(crate) fn focus_path(&self) -> SmallVec<[FocusId; 8]> {
        self.focus
            .map(|focus_id| self.dispatch_tree.focus_path(focus_id))
            .unwrap_or_default()
    }

    pub(crate) fn finish(&mut self, prev_frame: &mut Self) {
        // Most states stay from frame to frame: they stay in the last frame's table, which becomes this one's, and only what
        // came goes in it, and what is no longer asked for out of it.
        let states = &mut prev_frame.element_states;
        if !states.is_empty() {
            for key in &self.accessed_element_states {
                if let Some(state) = states.get_mut(key) {
                    state.kept = true;
                }
            }
            let gone: FxHashMap<_, _> = states
                .extract_if(|_, state| !mem::take(&mut state.kept))
                .collect();
            states.extend(self.element_states.drain());
            mem::swap(states, &mut self.element_states);
            prev_frame.element_states = gone;
        }

        self.scene.finish();
    }
}

/// The textures of pictures a window shows no more that it keeps, to show them again without sending them to the graphics
/// card again: a few large ones. Each is kept decoded by whoever holds the picture.
const MAX_INACTIVE_IMAGE_ATLAS_BYTES: usize = 16 * 1024 * 1024;

struct ResidentImageTile {
    texture_id: AtlasTextureId,
    bytes: usize,
    last_used_frame: u64,
    evict_when_inactive: bool,
}

#[derive(Default)]
struct InactiveTextureGroup {
    has_active: bool,
    max_last_used_frame: u64,
    tile_bytes_sum: usize,
    inactive_keys: Vec<RenderImageParams>,
}

struct WindowImageAtlasCache {
    frame_counter: u64,
    max_inactive_bytes: usize,
    resident_tiles: FxHashMap<RenderImageParams, ResidentImageTile>,
    live_images: FxHashMap<ImageId, std::sync::Weak<RenderImage>>,
}

impl WindowImageAtlasCache {
    fn new(max_inactive_bytes: usize) -> Self {
        Self {
            frame_counter: 0,
            max_inactive_bytes,
            resident_tiles: FxHashMap::default(),
            live_images: FxHashMap::default(),
        }
    }

    fn record_painted(
        &mut self,
        data: &Arc<RenderImage>,
        frame_index: usize,
        texture_id: AtlasTextureId,
        bytes: usize,
    ) {
        let params = RenderImageParams {
            image_id: data.id,
            frame_index,
        };
        self.live_images
            .entry(data.id)
            .or_insert_with(|| Arc::downgrade(data));
        let frame_count = data.frame_count();
        let evict_when_inactive = data.is_animated()
            || frame_count > 1 && bytes.saturating_mul(frame_count) > self.max_inactive_bytes;
        // What was made of it before isn't drawn again.
        if data.is_made() {
            for (tile, resident) in &mut self.resident_tiles {
                resident.evict_when_inactive |=
                    tile.image_id == data.id && tile.frame_index != frame_index;
            }
        }
        self.resident_tiles.insert(
            params,
            ResidentImageTile {
                texture_id,
                bytes,
                last_used_frame: self.frame_counter,
                evict_when_inactive,
            },
        );
    }

    fn request_drop(
        &mut self,
        data: &RenderImage,
        sprite_atlas: &dyn PlatformAtlas,
        rendered_painted: &[RenderImageParams],
        next_painted: &[RenderImageParams],
    ) {
        let mut frames: Vec<RenderImageParams> = (0..data.frame_count())
            .map(|frame_index| RenderImageParams {
                image_id: data.id,
                frame_index,
            })
            .collect();
        // One made as it is drawn is in the tile of whichever stands.
        if data.is_made() {
            let tiles = self.resident_tiles.keys();
            frames.extend(tiles.filter(|tile| tile.image_id == data.id));
        }
        for params in frames {
            if rendered_painted.contains(&params) || next_painted.contains(&params) {
                if let Some(tile) = self.resident_tiles.get_mut(&params) {
                    tile.evict_when_inactive = true;
                }
            } else {
                self.resident_tiles.remove(&params);
                sprite_atlas.remove(&AtlasKey::from(params));
            }
        }
        self.prune_dead_live_images();
    }

    fn finish_frame(
        &mut self,
        sprite_atlas: &dyn PlatformAtlas,
        rendered_painted: &[RenderImageParams],
    ) {
        self.frame_counter = self.frame_counter.wrapping_add(1);
        if self.resident_tiles.is_empty() {
            return;
        }
        let current_frame = self.frame_counter;

        for params in rendered_painted {
            if let Some(tile) = self.resident_tiles.get_mut(params) {
                tile.last_used_frame = current_frame;
            }
        }

        let live_images = &self.live_images;
        let mut has_inactive = false;
        self.resident_tiles.retain(|params, tile| {
            if tile.last_used_frame == current_frame {
                return true;
            }
            let image_dropped = live_images
                .get(&params.image_id)
                .is_some_and(|weak| weak.strong_count() == 0);
            if tile.evict_when_inactive || image_dropped {
                sprite_atlas.remove(&AtlasKey::from(*params));
                return false;
            }
            has_inactive = true;
            true
        });

        if has_inactive {
            let mut texture_groups = FxHashMap::<AtlasTextureId, InactiveTextureGroup>::default();
            for (params, tile) in &self.resident_tiles {
                let group = texture_groups.entry(tile.texture_id).or_default();
                if tile.last_used_frame == current_frame {
                    group.has_active = true;
                } else {
                    group.max_last_used_frame = group.max_last_used_frame.max(tile.last_used_frame);
                    group.tile_bytes_sum = group.tile_bytes_sum.saturating_add(tile.bytes);
                    group.inactive_keys.push(*params);
                }
            }

            let mut total_inactive_bytes = 0usize;
            let mut inactive_groups = Vec::new();
            for (texture_id, group) in texture_groups {
                if group.inactive_keys.is_empty() {
                    continue;
                }
                let retained_bytes = if group.has_active {
                    group.tile_bytes_sum
                } else {
                    match sprite_atlas.texture_bytes(texture_id) {
                        0 => group.tile_bytes_sum,
                        bytes => bytes,
                    }
                };
                total_inactive_bytes = total_inactive_bytes.saturating_add(retained_bytes);
                inactive_groups.push((
                    group.max_last_used_frame,
                    retained_bytes,
                    group.inactive_keys,
                ));
            }

            if total_inactive_bytes > self.max_inactive_bytes {
                inactive_groups.sort_unstable_by_key(|(last_used_frame, _, _)| *last_used_frame);
                for (_, retained_bytes, keys) in inactive_groups {
                    if total_inactive_bytes <= self.max_inactive_bytes {
                        break;
                    }
                    for params in keys {
                        self.resident_tiles.remove(&params);
                        sprite_atlas.remove(&AtlasKey::from(params));
                    }
                    total_inactive_bytes = total_inactive_bytes.saturating_sub(retained_bytes);
                }
            }
        }

        self.prune_dead_live_images();
    }

    fn reap_dropped_images(
        &mut self,
        sprite_atlas: &dyn PlatformAtlas,
        rendered_painted: &[RenderImageParams],
        next_painted: &[RenderImageParams],
    ) {
        if !self
            .live_images
            .values()
            .any(|weak| weak.strong_count() == 0)
        {
            return;
        }
        let live_images = &self.live_images;
        self.resident_tiles.retain(|params, _| {
            let image_dropped = live_images
                .get(&params.image_id)
                .is_some_and(|weak| weak.strong_count() == 0);
            if !image_dropped || rendered_painted.contains(params) || next_painted.contains(params)
            {
                return true;
            }
            sprite_atlas.remove(&AtlasKey::from(*params));
            false
        });
        self.prune_dead_live_images();
    }

    fn prune_dead_live_images(&mut self) {
        let resident_tiles = &self.resident_tiles;
        self.live_images.retain(|image_id, weak| {
            weak.strong_count() > 0
                || resident_tiles
                    .keys()
                    .any(|params| params.image_id == *image_id)
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub(crate) enum InputModality {
    Mouse,
    Keyboard,
    Touch,
}

const MAX_GLYPH_CACHE_ENTRIES: usize = 16_384;

#[derive(Clone, Copy)]
struct CachedGlyph {
    raster_bounds: Bounds<DevicePixels>,
    tile: Option<AtlasTile>,
}

/// Foreground-only cache for glyph raster bounds and atlas tiles.
///
/// Every entry in the cache is valid; the window clears it on scale-factor
/// changes or when [`PlatformAtlas::take_glyphs_invalidated`] reports that the
/// atlas was cleared or glyph tiles were removed.
struct WindowGlyphCache {
    entries: FxHashMap<RenderGlyphParams, CachedGlyph>,
}

impl WindowGlyphCache {
    fn new() -> Self {
        Self {
            entries: FxHashMap::default(),
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
    }

    fn resolve_glyph(
        &mut self,
        params: RenderGlyphParams,
        text_system: &WindowTextSystem,
        sprite_atlas: &Arc<dyn PlatformAtlas>,
    ) -> Result<(Bounds<DevicePixels>, Option<AtlasTile>)> {
        if let Some(&entry) = self.entries.get(&params) {
            return Ok((entry.raster_bounds, entry.tile));
        }

        let raster_bounds = text_system.raster_bounds(&params)?;
        let tile = if raster_bounds.is_zero() {
            None
        } else {
            let tile = sprite_atlas
                .get_or_insert_with(params.clone().into(), &mut || {
                    let (size, bytes) =
                        text_system.rasterize_glyph_with_bounds(&params, raster_bounds)?;
                    Ok(Some((size, Cow::Owned(bytes))))
                })?
                .context("missing atlas tile for glyph")?;
            Some(tile)
        };

        if self.entries.len() >= MAX_GLYPH_CACHE_ENTRIES {
            self.entries.clear();
        }
        self.entries.insert(
            params,
            CachedGlyph {
                raster_bounds,
                tile,
            },
        );
        Ok((raster_bounds, tile))
    }
}

/// Holds the state for a specific window.
pub struct Window {
    pub(crate) handle: AnyWindowHandle,
    pub(crate) invalidator: WindowInvalidator,
    pub(crate) removed: bool,
    /// It panicked as it was drawn: nothing updates it, and it closes ([`crate::Panicked`]).
    pub(crate) given_up: bool,
    /// A frame of it is being drawn.
    drawing: bool,
    pub(crate) platform_window: Box<dyn PlatformWindow>,
    pub(crate) display_id: Option<DisplayId>,
    pub(crate) display_observers: SingleSubscriberSet<AnyObserver>,
    is_resizable: bool,
    is_minimizable: bool,
    sprite_atlas: Arc<dyn PlatformAtlas>,
    image_atlas_cache: WindowImageAtlasCache,
    last_atlas_scale_factor: f32,
    text_system: Rc<WindowTextSystem>,
    glyph_cache: WindowGlyphCache,
    text_rendering_mode: Rc<Cell<TextRenderingMode>>,
    rem_size: Pixels,
    /// The stack of override values for the window's rem size.
    ///
    /// This is used by `with_rem_size` to allow rendering an element tree with
    /// a given rem size.
    rem_size_override_stack: SmallVec<[Pixels; 8]>,
    pub(crate) viewport_size: Size<Pixels>,
    /// Whether it is maximized and fullscreen, and how it is framed, as it last changed its size.
    looks: Option<(bool, bool, Decorations)>,
    pub(crate) layout_engine: Option<TaffyLayoutEngine>,
    pub(crate) root: Option<AnyView>,
    pub(crate) element_id_stack: ElementIdStack,
    pub(crate) text_style_stack: Vec<TextStyleRefinement>,
    pub(crate) rendered_entity_stack: Vec<EntityId>,
    pub(crate) element_offset_stack: Vec<Point<Pixels>>,
    pub(crate) element_opacity: f32,
    /// The hitbox what is prepainted now stands in, by where it is among the next frame's ([`Self::within_hitbox`]).
    pub(crate) hitbox_within: Option<usize>,
    /// What all that is drawn now shows in, where it is drawn past that too, for the next frames to draw from this one
    /// elsewhere ([`crate::Kept::travels`]): the content mask is then wider than this.
    pub(crate) cut: Option<ContentMask<Pixels>>,
    /// Whether what is prepainted now hears the pointer ([`Self::with_pointer_events`]).
    pub(crate) pointer_events: bool,
    /// How opaque each thing is painted: all of [`Self::element_opacity`] but what the scene fades as one.
    painted_opacity: f32,
    pub(crate) paint_scale: PaintScale,
    /// What the scene moves the hitboxes prepainted now with.
    pub(crate) carried: Option<Rc<Carried>>,
    /// How far what is scaled or moved is drawn from there, its corner on a whole pixel
    /// ([`Self::with_paint_corner`]); none in what isn't transformed, or is zoomed.
    paint_shift: Option<Point<Pixels>>,
    /// The corner what is scaled is put on whole pixels from, in place of the window's ([`Self::with_paint_from`]).
    pub(crate) paint_from: Option<Point<Pixels>>,
    /// Whether what is painted is put by it where nothing scales it, too ([`Self::with_paint_on_pixel`]).
    paint_on_pixel: bool,
    /// How the glyphs and SVGs painted now are rotated ([`Self::with_paint_rotation`]).
    pub(crate) sprite_rotation: TransformationMatrix,
    /// The first baseline the leaf being measured reported ([`Window::report_first_baseline`]),
    /// until layout takes it.
    pub(crate) reported_first_baseline: Option<Pixels>,
    /// Each line of text painted, kept while a test asks for them ([`Window::keep_painted_text`]).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) painted_text: Option<Vec<PaintedText>>,
    /// The letters painted, while a part's are asked for ([`Window::paint_letters`]).
    pub(crate) letters: Option<Vec<crate::letters::Letter>>,
    /// The boxes and lines painted by the paint being traced ([`Window::trace_paint`]).
    pub(crate) traced: Option<Vec<Traced>>,
    /// What takes focus or scrolls in the frame, kept beside the lines ([`Window::kept_interactive`]).
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) kept_interactive: Vec<KeptInteractive>,
    /// While an element's paint is read for its opacity ([`Window::painted_opacity`]): the
    /// first opacity it set, once it has set one.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) opacity_probe: Option<Option<f32>>,
    pub(crate) content_mask_stack: Vec<ContentMask<Pixels>>,
    /// The round corners what is drawn now is clipped to, the innermost's ([`Window::with_rounded_mask`]).
    pub(crate) rounded_mask: Option<(Bounds<Pixels>, Corners<Pixels>)>,
    pub(crate) requested_autoscroll: Option<Bounds<Pixels>>,
    /// The [`TextInputConfiguration`] most recently forwarded to the platform
    /// window, so that only actual changes are forwarded (reconfiguring a live
    /// input session can restart the IME connection).
    last_text_input_configuration: Option<TextInputConfiguration>,
    focused_text_input: Option<FocusId>,
    pub(crate) image_cache_stack: Vec<AnyImageCache>,
    pub(crate) rendered_frame: Frame,
    pub(crate) next_frame: Frame,
    next_hitbox_id: HitboxId,
    native_views: Vec<std::rc::Weak<NativeViewState>>,
    next_native_view_id: u64,
    pub(crate) next_tooltip_id: TooltipId,
    pub(crate) tooltip_bounds: Option<TooltipBounds>,
    pub(crate) next_frame_callbacks: Rc<RefCell<Vec<FrameCallback>>>,
    pub(crate) dirty_views: FxHashSet<EntityId>,
    /// What it keeps from frame to frame of what is kept in it (`kept.rs`).
    pub(crate) keeping: crate::kept::Keeping,
    pub(crate) departures: crate::leaving::Departures,
    focus_listeners: SingleSubscriberSet<AnyWindowFocusListener>,
    pub(crate) focus_lost_listeners: SingleSubscriberSet<AnyObserver>,
    focus_lost_path: SmallVec<[FocusId; 8]>,
    default_prevented: bool,
    /// What the keys nothing takes scroll.
    pub(crate) scrolls_by_key: crate::elements::ScrollsByKey,
    pub(crate) middle_scroll: Option<crate::elements::MiddleScroll>,
    pub(crate) mouse_position: Point<Pixels>,
    pub(crate) mouse_hit_test: HitTest,
    pub(crate) modifiers: Modifiers,
    capslock: Capslock,
    /// How far all of it is zoomed ([`Window::set_page_zoom`]); in `scale_factor` already.
    page_zoom: f32,
    scale_factor: f32,
    pub(crate) bounds_observers: SingleSubscriberSet<AnyObserver>,
    appearance: WindowAppearance,
    pub(crate) appearance_observers: SingleSubscriberSet<AnyObserver>,
    pub(crate) button_layout_observers: SingleSubscriberSet<AnyObserver>,
    active: Rc<Cell<bool>>,
    visibility: WindowVisibility,
    pub(crate) visibility_observers:
        SingleSubscriberSet<Box<dyn FnMut(WindowVisibility, &mut Window, &mut App) -> bool>>,
    hovered: Rc<Cell<bool>>,
    pub(crate) needs_present: Rc<Cell<bool>>,
    /// Whether the last frame shown waited for the display ([`PRESENT_WAITED`]), which then has all it can show.
    present_waited: Rc<Cell<bool>>,
    /// Whether the frame drawn last was for a key let go of, not to be shown yet, and asked for another as it was drawn: it
    /// is shown before that one is drawn ([`Window::dispatch_key_event`]).
    unshown: Rc<Cell<bool>>,
    /// The rendered scene's [`Scene::animation_frame_interval`]. While it is
    /// `Some`, the scene must keep being presented even when nothing is redrawn.
    scene_animation_interval: Rc<Cell<Option<Duration>>>,
    /// What the scene moves by, and since when: for a picture of it, taken with no app at hand.
    scene_clock: (crate::BackgroundExecutor, Instant),
    /// The views whose states are held while they aren't drawn.
    pub(crate) held: crate::kept::Holding,
    /// How many frames it has shown.
    presented: usize,
    /// Who hears how long each frame and each press took ([`Window::on_took`]).
    took: Option<Rc<dyn Fn(Took)>>,
    /// How long the last frame took to hand over.
    present_took: Duration,
    /// Who hears what each frame it hands to the system is of ([`Window::on_shown`]).
    shows: Option<Rc<dyn Fn(Showed)>>,
    /// When the display shows the frame that is made now, or was last.
    display_time: Rc<Cell<Option<DisplayTime>>>,
    /// What a trackpad scrolled that the elements have yet to hear, and whether there is some.
    held_scroll: HeldScroll,
    scroll_held: Rc<Cell<bool>>,
    /// How far all that was scrolled went, as the elements heard it.
    scrolled: Point<Pixels>,
    /// The presses whose frame hasn't shown yet: when each came, by which event, and which press it was part of.
    presses: SmallVec<[(Instant, &'static str, u32); 4]>,
    /// What the last press was on, by its role.
    pressed_on: Option<accesskit::Role>,
    /// How many presses began.
    pressed: u32,
    /// Tracks recent input event timestamps to determine if input is arriving at a high rate.
    /// Used to selectively enable VRR optimization only when input rate exceeds 60fps.
    pub(crate) input_rate_tracker: Rc<RefCell<InputRateTracker>>,
    #[cfg(feature = "profiler")]
    pub(crate) window_profiler: profiler::WindowProfiler,
    pub(crate) last_input_modality: InputModality,
    /// Whether a key was pressed since the last press of a pointer, or nothing was pressed yet.
    pub(crate) keyed_since_press: bool,
    /// Whether a press is being heard: what it gives the focus itself doesn't show it.
    hearing_press: bool,
    /// Whether the person moves by Tab: lists draw the rows of their overdraw for it to reach ([`Window::focus_next`]).
    tabbing: bool,
    /// Whether a list only measured rows of its overdraw, since the window was last drawn whole.
    pub(crate) measured_rows: bool,
    /// The moves by Tab, backward or not, that wait for a frame with those rows.
    tabs_waiting: SmallVec<[bool; 2]>,
    touch_gestures: TouchGestureRecognizer,
    touch_prediction_enabled: bool,
    long_press_timer: Option<Task<()>>,
    long_press_capture: Option<EntityId>,
    pub(crate) refreshing: bool,
    /// Whether a redraw was asked for as the window was drawn: the next frame, once this one is done.
    refresh_once_drawn: bool,
    /// The parts one was asked for in, each with those it is in (`kept.rs`).
    refresh_parts: FxHashSet<EntityId>,
    pub(crate) activation_observers: SingleSubscriberSet<AnyObserver>,
    pub(crate) focus: Option<FocusId>,
    /// What was focused last and is still in the window, and, once it has gone, what was around it.
    tabbed_at: Option<FocusId>,
    tab_place: Option<TabPlace>,
    focus_enabled: bool,
    /// Incremented every time focus moves. Used to invalidate a
    /// pending keyboard activation state when focus changes.
    pub(crate) focus_generation: u64,
    /// Which frame is being drawn, counted from the window's first.
    pub(crate) frame_serial: u64,
    pending_input: Option<PendingInput>,
    pending_modifier: ModifierState,
    pub(crate) pending_input_observers: SingleSubscriberSet<AnyObserver>,
    prompt: Option<RenderablePromptHandle>,
    pub(crate) client_inset: Option<Pixels>,
    /// The hitbox that has captured the pointer, if any.
    /// While captured, mouse events route to this hitbox regardless of hit testing.
    captured_hitbox: Option<HitboxId>,
    #[cfg(any(feature = "inspector", debug_assertions))]
    inspector: Option<Entity<Inspector>>,
    #[cfg(feature = "profiler")]
    debug_frame_overlay: crate::debug_overlay::DebugFrameOverlay,
    pub(crate) a11y: A11y,
}

/// A frame handed to the system, as [`Window::on_shown`] hears it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Showed {
    /// Which it is of all it handed over ([`Window::frames_presented`]).
    pub frame: usize,
    /// When it was begun.
    pub began: Instant,
    /// When it was handed over.
    pub handed: Instant,
    /// How long handing it over took, which is a wait where the display isn't done with an earlier one.
    pub waited: Duration,
    /// When the display was to show it, and how often it shows one, where the platform knows.
    pub display: Option<DisplayTime>,
    /// The time what moves was drawn at.
    pub timed: Instant,
    /// Whether the window was drawn for it, or the scene alone moved.
    pub drawn: bool,
    /// How far all that was scrolled had gone.
    pub scrolled: Point<Pixels>,
}

/// How long a frame or a press took, as [`Window::on_took`] hears it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Took {
    /// A frame, from when it was asked for until it was handed to the system.
    Frame(Duration),
    /// A press, from when it came until the frame it changed was handed to the system, or until it was handled where it
    /// changed nothing.
    Press {
        /// The event: `pointerdown`, `pointerup` or `keydown`.
        event: &'static str,
        /// Which press it is part of: a button's going down and coming up are one.
        press: u32,
        /// The role of what it was on, the innermost that hears clicks there: never its name, which a person may have
        /// written.
        on: Option<accesskit::Role>,
        /// How long it took.
        lasted: Duration,
    },
}

#[derive(Clone, Debug, Default)]
struct ModifierState {
    modifiers: Modifiers,
    saw_other_input: bool,
}

/// Tracks input event timestamps to determine if input is arriving at a high rate.
/// Used for selective VRR (Variable Refresh Rate) optimization.
#[derive(Clone, Debug)]
pub(crate) struct InputRateTracker {
    timestamps: Vec<Instant>,
    window: Duration,
    inputs_per_second: u32,
    sustain_until: Instant,
    sustain_duration: Duration,
}

/// How often who reads the accessibility tree is asked after, while something does.
const A11Y_ASKED_AFTER: Duration = Duration::from_secs(1);

/// How long showing a frame takes where it waits for the display to be done with an earlier one.
const PRESENT_WAITED: Duration = Duration::from_millis(4);

/// Whether a frame that `took` so long to show waited, on a display that shows each for `every`: four ms, and no more than
/// a quarter of a frame, which at 120 Hz is two, where four would be half of all there is.
fn present_waited(took: Duration, every: Option<Duration>) -> bool {
    took >= every.map_or(PRESENT_WAITED, |every| PRESENT_WAITED.min(every / 4))
}

const FRAME_INTERVAL_TOLERANCE: Duration = Duration::from_millis(1);

/// Keeps throttled frames on a stable cadence despite callback delivery jitter.
#[derive(Default)]
struct FramePacer {
    last_frame: Option<Instant>,
}

impl FramePacer {
    fn should_defer(&mut self, now: Instant, minimum_interval: Option<Duration>) -> bool {
        if let Some(interval) = minimum_interval
            && let Some(last_frame) = self.last_frame
        {
            let deadline = last_frame + interval;
            if now + FRAME_INTERVAL_TOLERANCE < deadline {
                return true;
            }
            // Correct small dispatch delays without shifting subsequent deadlines,
            // but bound the correction to a quarter interval. Larger delays restart
            // the cadence so recovery cannot produce closely spaced catch-up frames.
            self.last_frame = Some(if now.saturating_duration_since(deadline) <= interval / 4 {
                deadline
            } else {
                now
            });
        } else {
            self.last_frame = Some(now);
        }
        false
    }
}

fn minimum_frame_interval(
    should_throttle: bool,
    inactive_without_high_rate_input: bool,
    inactive_frame_interval: Option<Duration>,
    low_power_frame_interval: Option<Duration>,
    thermal_frame_interval: Option<Duration>,
    thermal_state: ThermalState,
    power_mode: crate::PowerMode,
) -> Option<Duration> {
    if !should_throttle {
        return None;
    }

    [
        inactive_frame_interval.filter(|_| inactive_without_high_rate_input),
        low_power_frame_interval.filter(|_| power_mode == crate::PowerMode::LowPower),
        thermal_frame_interval.filter(|_| {
            matches!(
                thermal_state,
                ThermalState::Critical | ThermalState::Serious
            )
        }),
    ]
    .into_iter()
    .flatten()
    .max()
}

impl Default for InputRateTracker {
    fn default() -> Self {
        Self {
            timestamps: Vec::new(),
            window: Duration::from_millis(100),
            inputs_per_second: 60,
            sustain_until: Instant::now(),
            sustain_duration: Duration::from_secs(1),
        }
    }
}

impl InputRateTracker {
    pub fn record_input(&mut self) {
        let now = Instant::now();
        self.timestamps.push(now);
        self.prune_old_timestamps(now);

        let min_events = self.inputs_per_second as u128 * self.window.as_millis() / 1000;
        if self.timestamps.len() as u128 >= min_events {
            self.sustain_until = now + self.sustain_duration;
        }
    }

    pub fn is_high_rate(&self) -> bool {
        Instant::now() < self.sustain_until
    }

    fn prune_old_timestamps(&mut self, now: Instant) {
        self.timestamps
            .retain(|&t| now.duration_since(t) <= self.window);
    }
}

/// A uniform scale about a point, applied as elements paint: what an element paints at `p` is
/// drawn at `offset + p * scale`, its corner radii, borders, shadows and glyphs scaled with it.
/// Layout doesn't see it, as CSS's `transform` doesn't; hit tests map the pointer back through
/// it. Set it with [`Window::with_paint_scale`] or the [`crate::scaled`] element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintScale {
    /// How much bigger what's painted is drawn.
    pub scale: f32,
    /// Where the element space's origin is drawn.
    pub offset: Point<Pixels>,
    /// Whether all of it is CSS's `zoom` ([`Window::with_paint_zoom`]), whose boxes are laid out at the size they are
    /// drawn, and so go on whole pixels there; what a transform draws doesn't.
    pub zoomed: bool,
}

impl Default for PaintScale {
    fn default() -> Self {
        Self {
            scale: 1.,
            offset: Point::default(),
            zoomed: false,
        }
    }
}

impl PaintScale {
    /// A scale by `scale` that leaves `origin` where it is.
    pub fn about(scale: f32, origin: Point<Pixels>) -> Self {
        Self {
            scale,
            offset: origin - origin.map(|c| c * scale),
            zoomed: false,
        }
    }

    /// Whether this draws everything where it was.
    pub fn is_identity(&self) -> bool {
        self.scale == 1. && self.offset.is_zero()
    }

    /// `inner`, then this.
    pub fn then(self, inner: PaintScale) -> PaintScale {
        PaintScale {
            scale: self.scale * inner.scale,
            offset: self.offset + inner.offset.map(|c| c * self.scale),
            zoomed: match (self.is_identity(), inner.is_identity()) {
                (true, _) => inner.zoomed,
                (_, true) => self.zoomed,
                _ => self.zoomed && inner.zoomed,
            },
        }
    }

    /// Where a point of element space is drawn.
    pub fn map_point(&self, point: Point<Pixels>) -> Point<Pixels> {
        self.offset + point.map(|c| c * self.scale)
    }

    /// The element-space point drawn at `point`.
    pub fn unmap_point(&self, point: Point<Pixels>) -> Point<Pixels> {
        (point - self.offset).map(|c| c / self.scale)
    }

    /// Where bounds in element space are drawn.
    pub fn map_bounds(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds {
            origin: self.map_point(bounds.origin),
            size: bounds.size.map(|length| length * self.scale),
        }
    }
}

/// An element a frame laid out that takes focus or scrolls, as [`Window::kept_interactive`] keeps it for a test.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug)]
pub struct KeptInteractive {
    /// Its box as laid out, before any paint scale.
    pub bounds: Bounds<Pixels>,
    /// The handle focus is on when it is on this element.
    pub focus: Option<FocusHandle>,
    /// How far it has scrolled, negative as what it holds moves up or to the left; shared with the element, so a
    /// test that sets it scrolls it from the next frame.
    pub scroll: Option<Rc<RefCell<Point<Pixels>>>>,
    /// How large what it holds is, its padding included.
    pub content: Size<Pixels>,
}

/// A line of text as it was painted, for a test that reads what a frame drew: each row of a
/// wrapped line is one ([`Window::keep_painted_text`]).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug)]
pub struct PaintedText {
    /// Its text, without the spaces at its end, which hang past it, or at its start.
    pub text: SharedString,
    /// All it says from its start, where it was cut short with an ellipsis.
    pub whole: Option<SharedString>,
    /// Its line box, in the element space it was painted in: from its first printed glyph to the
    /// end of its last character, letter-spacing included, and as tall as its line height.
    pub bounds: Bounds<Pixels>,
    /// Where its baseline is, from the top of its line box.
    pub baseline: Pixels,
    /// Its first font's ascent above the baseline.
    pub ascent: Pixels,
    /// Its first font's descent below the baseline.
    pub descent: Pixels,
    /// The colour of its first run.
    pub color: Hsla,
    /// The content mask it was painted in, as the window held it: where it was drawn, not in
    /// its element space.
    pub content_mask: Bounds<Pixels>,
    /// The opacity it was painted at.
    pub opacity: f32,
    /// The paint scale it was drawn at.
    pub paint_scale: PaintScale,
    /// How many quarter turns clockwise it was painted under ([`Window::with_paint_turn`]):
    /// under one its line box is turned, its top at the box's right, so its baseline, ascent
    /// and descent are measured from there leftwards.
    pub turns: u8,
    /// What the scene moves it with, once, where it does.
    pub carried: Option<crate::Carrying>,
}

impl Window {
    /// Starts keeping the boxes and lines of text painted from here on, where they are laid out,
    /// whether or not a mask or an opacity lets them show: each box with a fill, a border or a
    /// shadow, and each row of each line. For what draws an outline of a part before it shows: it
    /// starts this before the part is painted and ends it after ([`Self::end_trace`]).
    pub fn start_trace(&mut self) {
        self.traced = Some(Vec::new());
    }

    /// What has been painted since [`Self::start_trace`], in the order it was.
    pub fn end_trace(&mut self) -> Vec<Traced> {
        self.traced.take().unwrap_or_default()
    }

    pub(crate) fn trace(&mut self, bounds: Bounds<Pixels>, radius: Pixels, text: bool) {
        if let Some(traced) = self.traced.as_mut() {
            traced.push(Traced {
                bounds,
                radius,
                text,
            });
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Window {
    /// Starts keeping each line of text this window paints, or stops, for a test that reads
    /// what a frame drew. Lines a cached view replays aren't painted again: refresh the window
    /// before the frame to read.
    pub fn keep_painted_text(&mut self, keep: bool) {
        self.painted_text = keep.then(Vec::new);
        if keep {
            self.kept_interactive.clear();
        }
    }

    /// The lines of text painted since this was last called, or since keeping them began, in
    /// the order they were painted.
    pub fn take_painted_text(&mut self) -> Vec<PaintedText> {
        self.painted_text
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Runs `f`, an element's paint, and gives back the opacity it was painted at: the first
    /// one it set, its own times its ancestors', or, where it set none, the one it was painted
    /// in. For a test that reads how a part fades.
    pub fn painted_opacity<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> (R, f32) {
        let outer = self.opacity_probe.replace(None);
        let result = f(self);
        let probed = std::mem::replace(&mut self.opacity_probe, outer).flatten();
        (result, probed.unwrap_or(self.element_opacity))
    }

    /// Whether this window is keeping the lines it paints.
    pub fn keeps_painted_text(&self) -> bool {
        self.painted_text.is_some()
    }

    /// The elements that take focus or scroll laid out so far in the frame, each before what it holds, while lines of
    /// text are kept ([`Self::keep_painted_text`]): how a test finds the focus of an element no accessibility node
    /// stands for, and how far one has scrolled.
    #[cfg(any(test, feature = "test-support"))]
    pub fn kept_interactive(&self) -> &[KeptInteractive] {
        &self.kept_interactive
    }

    /// The lines painted and not yet taken, while they're kept, for an element that paints one
    /// line of text in several pieces (runs of several sizes, around boxes among them) and
    /// makes one record of them, as a browser gives one box for a line of a block.
    pub fn painted_text_mut(&mut self) -> Option<&mut Vec<PaintedText>> {
        self.painted_text.as_mut()
    }

    pub(crate) fn keep_painted_line(&mut self, line: PaintedText) {
        if let Some(painted) = self.painted_text.as_mut() {
            painted.push(line);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DrawPhase {
    None,
    Prepaint,
    Paint,
    Focus,
}

pub(crate) const PENDING_INPUT_TIMEOUT: Duration = Duration::from_secs(1);

/// Pending input for a potential multi-stroke key binding.
pub struct PendingInputStatus<'a> {
    keystrokes: &'a [Keystroke],
    timeout: Option<PendingInputTimeoutStatus>,
}

impl<'a> PendingInputStatus<'a> {
    /// Returns the keystrokes entered so far.
    pub fn keystrokes(&self) -> &'a [Keystroke] {
        self.keystrokes
    }

    /// Returns the timeout state for flushing this input, if it needs a timeout.
    pub fn timeout(&self) -> Option<PendingInputTimeoutStatus> {
        self.timeout
    }
}

/// The timeout state for pending input.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PendingInputTimeoutStatus {
    duration: Duration,
    remaining: Duration,
    started_at: Option<Instant>,
    paused: bool,
}

impl PendingInputTimeoutStatus {
    /// Returns the full timeout duration.
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Returns the duration remaining before pending input is flushed.
    pub fn remaining(&self, cx: &App) -> Duration {
        self.started_at
            .map(|started_at| {
                self.remaining
                    .saturating_sub(cx.background_executor().now() - started_at)
            })
            .unwrap_or(self.remaining)
    }

    /// Returns whether the timeout is paused.
    pub fn is_paused(&self) -> bool {
        self.paused
    }
}

#[derive(Debug)]
struct PendingInputTimeout {
    duration: Duration,
    remaining: Duration,
    state: PendingInputTimeoutState,
}

#[derive(Debug)]
enum PendingInputTimeoutState {
    Running { started_at: Instant, task: Task<()> },
    Paused { pause: PendingInputTimeoutPause },
}

#[derive(Debug)]
struct PendingInputTimeoutPause {
    owner_id: EntityId,
    _release_subscription: Subscription,
}

impl PendingInputTimeout {
    fn is_paused(&self) -> bool {
        matches!(&self.state, PendingInputTimeoutState::Paused { .. })
    }

    fn pause(&mut self, pause: PendingInputTimeoutPause, now: Instant) -> bool {
        match std::mem::replace(&mut self.state, PendingInputTimeoutState::Paused { pause }) {
            PendingInputTimeoutState::Running { started_at, task } => {
                self.remaining = self.remaining.saturating_sub(now - started_at);
                drop(task);
                true
            }
            previous_state @ PendingInputTimeoutState::Paused { .. } => {
                self.state = previous_state;
                false
            }
        }
    }

    fn pause_owner_id(&self) -> Option<EntityId> {
        match &self.state {
            PendingInputTimeoutState::Running { .. } => None,
            PendingInputTimeoutState::Paused { pause } => Some(pause.owner_id),
        }
    }

    fn resume(&mut self, owner_id: EntityId, started_at: Instant, task: Task<()>) -> bool {
        match std::mem::replace(
            &mut self.state,
            PendingInputTimeoutState::Running { started_at, task },
        ) {
            PendingInputTimeoutState::Paused { pause } if pause.owner_id == owner_id => true,
            previous_state => {
                self.state = previous_state;
                false
            }
        }
    }

    fn reset_duration(&mut self, duration: Duration) {
        self.duration = duration;
        self.remaining = duration;
    }

    fn status(&self) -> PendingInputTimeoutStatus {
        let (started_at, paused) = match &self.state {
            PendingInputTimeoutState::Running { started_at, .. } => (Some(*started_at), false),
            PendingInputTimeoutState::Paused { .. } => (None, true),
        };
        PendingInputTimeoutStatus {
            duration: self.duration,
            remaining: self.remaining,
            started_at,
            paused,
        }
    }
}

#[derive(Default, Debug)]
struct PendingInput {
    keystrokes: SmallVec<[Keystroke; 1]>,
    focus: Option<FocusId>,
    timeout: Option<PendingInputTimeout>,
}

pub(crate) struct ElementStateBox {
    pub(crate) inner: Box<dyn Any>,
    /// It goes with the first frame it isn't in, whoever holds the others ([`Window::use_passing_state`]).
    pub(crate) passing: bool,
    /// Said only while a frame is finished: it is in it ([`Frame::finish`]).
    kept: bool,
    #[cfg(debug_assertions)]
    pub(crate) type_name: &'static str,
}

fn default_bounds(
    active_window_bounds: Option<WindowBounds>,
    display: Option<&dyn PlatformDisplay>,
) -> WindowBounds {
    const CASCADE_OFFSET: f32 = 25.0;

    let default_placement = || Bounds::new(point(px(0.), px(0.)), DEFAULT_WINDOW_SIZE);

    // Use visible_bounds to exclude taskbar/dock areas
    let display_bounds = display
        .map(|d| d.visible_bounds())
        .unwrap_or_else(default_placement);

    let (
        Bounds {
            origin: base_origin,
            size: base_size,
        },
        window_bounds_ctor,
    ): (_, fn(Bounds<Pixels>) -> WindowBounds) = match active_window_bounds {
        Some(bounds) => match bounds {
            WindowBounds::Windowed(bounds) => (bounds, WindowBounds::Windowed),
            WindowBounds::Maximized(bounds) => (bounds, WindowBounds::Maximized),
            WindowBounds::Fullscreen(bounds) => (bounds, WindowBounds::Fullscreen),
        },
        None => (
            display
                .map(|d| d.default_bounds())
                .unwrap_or_else(default_placement),
            WindowBounds::Windowed,
        ),
    };

    let cascade_offset = point(px(CASCADE_OFFSET), px(CASCADE_OFFSET));
    let proposed_origin = base_origin + cascade_offset;
    let proposed_bounds = Bounds::new(proposed_origin, base_size);

    let display_right = display_bounds.origin.x + display_bounds.size.width;
    let display_bottom = display_bounds.origin.y + display_bounds.size.height;
    let window_right = proposed_bounds.origin.x + proposed_bounds.size.width;
    let window_bottom = proposed_bounds.origin.y + proposed_bounds.size.height;

    let fits_horizontally = window_right <= display_right;
    let fits_vertically = window_bottom <= display_bottom;

    let final_origin = match (fits_horizontally, fits_vertically) {
        (true, true) => proposed_origin,
        (false, true) => point(display_bounds.origin.x, base_origin.y),
        (true, false) => point(base_origin.x, display_bounds.origin.y),
        (false, false) => display_bounds.origin,
    };
    window_bounds_ctor(Bounds::new(final_origin, base_size))
}

impl Window {
    pub(crate) fn new(
        handle: AnyWindowHandle,
        options: WindowOptions,
        cx: &mut App,
    ) -> Result<Self> {
        let WindowOptions {
            window_bounds,
            titlebar,
            focus,
            show,
            kind,
            is_movable,
            app_owns_titlebar_drag,
            inactive_frame_interval,
            low_power_frame_interval,
            thermal_frame_interval,
            is_resizable,
            is_minimizable,
            display_id,
            window_background,
            app_id,
            window_min_size,
            window_decorations,
            #[cfg_attr(
                not(any(target_os = "linux", target_os = "freebsd")),
                allow(unused_variables)
            )]
            icon,
            #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
            tabbing_identifier,
            #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
            use_display_p3,
        } = options;

        let initial_window_title = titlebar
            .as_ref()
            .and_then(|titlebar| titlebar.title.clone());

        // Explicit bounds only make sense on the display they were computed for.
        let active_window = cx
            .active_window()
            .filter(|_| window_bounds.is_none())
            .and_then(|handle| cx.windows.get(handle.window_id())?.as_deref());
        let target_display_id = display_id.or_else(|| active_window.and_then(Window::display_id));
        let display = target_display_id
            .and_then(|display_id| cx.find_display(display_id))
            .or_else(|| cx.primary_display());
        let display_id = display
            .as_ref()
            .map(|display| display.id())
            .or(target_display_id);
        let window_bounds = window_bounds.unwrap_or_else(|| {
            let active_window_bounds = active_window
                .filter(|window| window.display_id() == display_id)
                .map(Window::window_bounds);
            default_bounds(active_window_bounds, display.as_deref())
        });
        let mut platform_window = cx.platform.open_window(
            handle,
            WindowParams {
                bounds: window_bounds.get_bounds(),
                titlebar,
                kind,
                is_movable,
                app_owns_titlebar_drag,
                is_resizable,
                is_minimizable,
                focus,
                show,
                display_id,
                window_min_size,
                app_id: app_id.clone(),
                icon,
                #[cfg(target_os = "macos")]
                tabbing_identifier,
                #[cfg(target_os = "macos")]
                use_display_p3,
            },
        )?;

        let tab_bar_visible = platform_window.tab_bar_visible();
        SystemWindowTabController::init_visible(cx, tab_bar_visible);
        if let Some(tabs) = platform_window.tabbed_windows() {
            SystemWindowTabController::add_tab(cx, handle.window_id(), tabs);
        }

        let display_id = platform_window.display().map(|display| display.id());
        let sprite_atlas = platform_window.sprite_atlas();
        let mouse_position = platform_window.mouse_position();
        let modifiers = platform_window.modifiers();
        let capslock = platform_window.capslock();
        let content_size = platform_window.content_size();
        let scale_factor = platform_window.scale_factor();
        let appearance = platform_window.appearance();
        let text_system = Rc::new(WindowTextSystem::new(cx.text_system().clone()));
        text_system.set_scale_factor(scale_factor);
        let invalidator = WindowInvalidator::new(handle.window_id());
        let active = Rc::new(Cell::new(platform_window.is_active()));
        let visibility = platform_window.visibility();
        #[cfg(feature = "profiler")]
        profiler::journal::record_window_visibility(handle.window_id(), visibility);
        let hovered = Rc::new(Cell::new(platform_window.is_hovered()));
        let needs_present = Rc::new(Cell::new(false));
        let present_waited = Rc::new(Cell::new(false));
        let display_time = Rc::new(Cell::new(None));
        let scroll_held = Rc::new(Cell::new(false));
        let unshown = Rc::new(Cell::new(false));
        let scene_animation_interval = Rc::new(Cell::new(None::<Duration>));
        let next_frame_callbacks: Rc<RefCell<Vec<FrameCallback>>> = Default::default();
        let input_rate_tracker = Rc::new(RefCell::new(InputRateTracker::default()));

        platform_window
            .request_decorations(window_decorations.unwrap_or(WindowDecorations::Server));
        platform_window.set_background_appearance(window_background);

        match window_bounds {
            WindowBounds::Fullscreen(_) => platform_window.toggle_fullscreen(),
            WindowBounds::Maximized(_) => platform_window.zoom(),
            WindowBounds::Windowed(_) => {}
        }

        let accessibility_force_disabled = cx.accessibility_force_disabled;
        let a11y_active_flag = Arc::new(AtomicBool::new(false));

        #[cfg(not(target_family = "wasm"))]
        if !accessibility_force_disabled {
            let mut initial_root_node = accesskit::Node::new(accesskit::Role::Window);
            if let Some(title) = &initial_window_title {
                initial_root_node.set_label(title.to_string());
            }
            let initial_tree = accesskit::TreeUpdate {
                nodes: vec![(ROOT_NODE_ID, initial_root_node)],
                tree: Some(accesskit::Tree::new(ROOT_NODE_ID)),
                tree_id: accesskit::TreeId::ROOT,
                focus: ROOT_NODE_ID,
            };
            let (activation_sender, activation_receiver) = async_channel::unbounded::<()>();
            let (deactivation_sender, deactivation_receiver) = async_channel::unbounded::<()>();
            let (action_sender, action_receiver) =
                async_channel::unbounded::<accesskit::ActionRequest>();

            platform_window.a11y_init(crate::A11yCallbacks {
                activation: {
                    let active_flag = a11y_active_flag.clone();
                    Box::new(move || {
                        log::info!("Accessibility activated");
                        active_flag.store(true, SeqCst);
                        activation_sender
                            .send_blocking(())
                            .with_context(|| {
                                format!(
                                    "queuing accessibility activation for window {:?}",
                                    handle.window_id()
                                )
                            })
                            .log_err();
                        Some(initial_tree.clone())
                    })
                },
                action: Box::new(move |request| {
                    action_sender
                        .send_blocking(request)
                        .with_context(|| {
                            format!(
                                "queuing accessibility action for window {:?}",
                                handle.window_id()
                            )
                        })
                        .log_err();
                }),
                deactivation: {
                    let active_flag = a11y_active_flag.clone();
                    Box::new(move || {
                        log::info!("Accessibility deactivated");
                        active_flag.store(false, SeqCst);
                        deactivation_sender
                            .send_blocking(())
                            .with_context(|| {
                                format!(
                                    "queuing accessibility deactivation for window {:?}",
                                    handle.window_id()
                                )
                            })
                            .log_err();
                    })
                },
            });

            // A11y can be activated at any time, and so we cannot compute a
            // correct `TreeUpdate` on-demand. When this happens, we return a
            // default empty `TreeUpdate`.
            //
            // So we force a new frame, which will then send a correct `TreeUpdate`.
            let mut async_cx = cx.to_async();
            cx.foreground_executor()
                .spawn(async move {
                    while activation_receiver.recv().await.is_ok() {
                        handle
                            .update(&mut async_cx, |_, window, cx| {
                                window.follow_a11y_reader(cx);
                                window.refresh_whole();
                            })
                            .with_context(|| {
                                format!(
                                    "handling accessibility activation for window {:?}",
                                    handle.window_id()
                                )
                            })
                            .log_err();
                    }
                })
                .detach();

            let mut async_cx = cx.to_async();
            cx.foreground_executor()
                .spawn(async move {
                    while deactivation_receiver.recv().await.is_ok() {
                        handle
                            .update(&mut async_cx, |_, window, _| window.refresh_whole())
                            .with_context(|| {
                                format!(
                                    "handling accessibility deactivation for window {:?}",
                                    handle.window_id()
                                )
                            })
                            .log_err();
                    }
                })
                .detach();

            let mut async_cx = cx.to_async();
            cx.foreground_executor()
                .spawn(async move {
                    while let Ok(request) = action_receiver.recv().await {
                        handle
                            .update(&mut async_cx, |_, window, cx| {
                                window.handle_a11y_action(request, cx);
                            })
                            .with_context(|| {
                                format!(
                                    "handling accessibility action for window {:?}",
                                    handle.window_id()
                                )
                            })
                            .log_err();
                    }
                })
                .detach();
        }

        platform_window.on_close(Box::new({
            let window_id = handle.window_id();
            let cx = cx.to_async();
            move || {
                // Native destruction can re-enter while the app is borrowed.
                // Schedule both operations without borrowing the app here.
                cx.spawn(async move |cx| {
                    cx.update(|cx| {
                        // App-driven closure may already have removed the window.
                        if cx.windows.contains_key(window_id) {
                            handle
                                .update(cx, |_, window, _| window.remove_window())
                                .with_context(|| format!("handling close for window {window_id:?}"))
                                .log_err();
                        }
                        SystemWindowTabController::remove_tab(cx, window_id);
                    });
                })
                .detach();
            }
        }));
        platform_window.on_request_frame(Box::new({
            let mut cx = cx.to_async();
            let invalidator = invalidator.clone();
            let active = active.clone();
            let needs_present = needs_present.clone();
            let present_waited = present_waited.clone();
            let unshown = unshown.clone();
            let scene_animation_interval = scene_animation_interval.clone();
            let next_frame_callbacks = next_frame_callbacks.clone();
            let input_rate_tracker = input_rate_tracker.clone();
            let display_time = display_time.clone();
            let scroll_held = scroll_held.clone();
            let mut display = None;
            // Of a display whose platform only calls for its frames.
            let mut beat = Some(DisplayBeat::default());
            let mut deferred_force_render = false;
            let mut frame_pacer = FramePacer::default();
            move |request_frame_options| {
                #[cfg(feature = "profiler")]
                let (_foreground_turn, window_id) = {
                    let foreground_turn = profiler::journal::foreground_turn();
                    let window_id = handle.window_id();
                    profiler::journal::record_platform_signal(profiler::journal::PlatformSignal {
                        window_id,
                        signal_at: request_frame_options.signal_at,
                        handled_at: Instant::now(),
                        source: request_frame_options.signal_source,
                    });
                    (foreground_turn, window_id)
                };
                // This must be checked before accessing App: if this request
                // arrived re-entrantly while a draw is on this thread's stack
                // (e.g. via a nested message pump in the Windows window
                // procedure), drawing would nest draws, and even touching the
                // App would panic on its already-mutable borrow. Skip instead;
                // the platform leaves the window invalidated (or re-invalidates
                // it), so a fresh request arrives once the in-progress draw
                // unwinds. Remember force_render so the deferred frame still
                // bypasses the view cache.
                //
                // Returning here skips `complete_frame`, which on Wayland would
                // stall the window's frame callbacks (no `surface.commit()`) —
                // but calling it would hit the App borrow panic above, and this
                // branch is unreachable there in practice: only Windows pumps
                // platform events (and thus requests frames) mid-draw.
                if draw_in_progress() {
                    log::debug!("deferring re-entrant window draw request");
                    deferred_force_render |= request_frame_options.force_render;
                    #[cfg(feature = "profiler")]
                    profiler::journal::record_reentrant_frame_skipped(window_id, Instant::now());
                    return;
                }
                // Take the deferred flag first: `||` short-circuits, and leaving
                // the flag set when this request already forces a render would
                // force a second, redundant render on the next frame.
                let force_render =
                    mem::take(&mut deferred_force_render) || request_frame_options.force_render;

                let power_state = handle
                    .update(&mut cx, |_, _, cx| (cx.thermal_state(), cx.power_mode()))
                    .with_context(|| {
                        format!(
                            "reading power state for frame request for window {:?}",
                            handle.window_id()
                        )
                    })
                    .log_err();

                // Keep presenting briefly after high-rate input to prevent display
                // underclocking, but subject to the same power limits as redraws.
                let high_rate_input = input_rate_tracker.borrow_mut().is_high_rate();
                let has_next_frame_callbacks = !next_frame_callbacks.borrow().is_empty();
                let has_demand_besides_animation = invalidator.is_dirty()
                    || force_render
                    || has_next_frame_callbacks
                    || scroll_held.get()
                    || request_frame_options.require_presentation
                    || needs_present.get()
                    || high_rate_input;
                let has_frame_demand =
                    has_demand_besides_animation || scene_animation_interval.get().is_some();

                let should_throttle = !request_frame_options.require_presentation;
                let inactive_without_high_rate_input =
                    should_throttle && !active.get() && !high_rate_input;
                let (thermal_state, power_mode) =
                    power_state.unwrap_or((ThermalState::Nominal, crate::PowerMode::Unknown));
                let min_frame_interval = minimum_frame_interval(
                    should_throttle,
                    inactive_without_high_rate_input,
                    inactive_frame_interval,
                    low_power_frame_interval,
                    thermal_frame_interval,
                    thermal_state,
                    power_mode,
                );
                let animation_frame_interval = scene_animation_interval
                    .get()
                    .filter(|interval| !has_demand_besides_animation && !interval.is_zero());
                let min_frame_interval = min_frame_interval.max(animation_frame_interval);

                let now = Instant::now();
                // Idle display-link ticks must neither consume a frame slot nor
                // wake a demand-driven frame source.
                if has_frame_demand && frame_pacer.should_defer(now, min_frame_interval) {
                    // Don't lose a pending forced render to throttling.
                    deferred_force_render |= force_render;
                    // Deferred by throttling: ask demand-driven platforms to retry.
                    handle
                        .update(&mut cx, |_, window, _| {
                            // Animation limits only apply without other demand,
                            // so no input or invalidation waits on them.
                            #[cfg(feature = "profiler")]
                            if animation_frame_interval.is_none()
                                || animation_frame_interval != min_frame_interval
                            {
                                window.window_profiler.record_frame_throttled();
                            }
                            window.platform_window.schedule_frame();
                        })
                        .with_context(|| {
                            format!(
                                "rescheduling throttled frame for window {:?}",
                                handle.window_id()
                            )
                        })
                        .log_err();
                    // The demand is still unserved; platforms that stop
                    // requesting frames for idle windows need a wakeup to retry.
                    invalidator.wake_platform();
                    #[cfg(feature = "profiler")]
                    profiler::journal::record_frame_skipped(
                        window_id,
                        Instant::now(),
                        if animation_frame_interval.is_some()
                            && animation_frame_interval == min_frame_interval
                        {
                            profiler::journal::FrameSkipReason::AnimationFrameRateLimit
                        } else if inactive_without_high_rate_input
                            && inactive_frame_interval == min_frame_interval
                        {
                            profiler::journal::FrameSkipReason::InactiveFrameRateLimit
                        } else if power_mode == crate::PowerMode::LowPower
                            && low_power_frame_interval == min_frame_interval
                        {
                            profiler::journal::FrameSkipReason::LowPowerFrameRateLimit
                        } else {
                            profiler::journal::FrameSkipReason::ThermalFrameRateLimit
                        },
                    );
                    return;
                }

                let frame_began = Instant::now();
                // Known by an earlier tick where this frame came by none of its own.
                display = match request_frame_options.shows {
                    Some(shows) => {
                        beat = None;
                        Some(shows)
                    }
                    None => (beat.as_mut())
                        .filter(|_| {
                            request_frame_options.signal_source
                                == crate::FrameRequestSource::NativeCallback
                        })
                        .and_then(|beat| {
                            let every = handle
                                .update(&mut cx, |_, window, cx| window.refresh_interval(cx))
                                .ok()??;
                            Some(beat.called(frame_began, every))
                        })
                        .or(display),
                };
                let shows = display.map(|display: DisplayTime| display.after(frame_began));
                display_time.set(shows);
                // All that moves in it is drawn for when it is seen.
                let _frame_time =
                    shows.map(|shows| FrameTime::begin(shows.at, shows.every, frame_began));
                // What it asked for as it was drawn is for the frame after it.
                let shows_it = unshown.take() && needs_present.get() && !force_render;
                let pending_next_frame_callbacks = match shows_it {
                    true => Vec::new(),
                    false => next_frame_callbacks.take(),
                };
                if !pending_next_frame_callbacks.is_empty() {
                    handle
                        .update(&mut cx, |_, window, cx| {
                            window.call_for_next_frame(pending_next_frame_callbacks, cx);
                        })
                        .with_context(|| {
                            format!(
                                "running next-frame callbacks for window {:?}",
                                handle.window_id()
                            )
                        })
                        .log_err();
                }

                if scroll_held.get() && !shows_it {
                    handle
                        .update(&mut cx, |_, window, cx| {
                            let moment = shows.map_or(frame_began, |shows| {
                                crate::resample::moment(shows.at, shows.every)
                            });
                            let steps = window.held_scroll.step(moment);
                            window.scroll_by(steps, cx);
                        })
                        .with_context(|| format!("scrolling for window {:?}", handle.window_id()))
                        .log_err();
                }

                let should_draw = (invalidator.is_dirty() || force_render) && !shows_it;
                let has_more_to_show = request_frame_options.require_presentation
                    || needs_present.get()
                    || scene_animation_interval.get().is_some();
                // The last frame is shown again only for the display's rate, which one that has all it can show keeps:
                // to wait for it once more would hold up the frame that is wanted next.
                let rests =
                    high_rate_input && !should_draw && !has_more_to_show && present_waited.take();
                let needs_present = has_more_to_show || high_rate_input && !rests;
                if should_draw {
                    measure("frame duration", || {
                        handle
                            .update(&mut cx, |_, window, cx| {
                                #[cfg(feature = "profiler")]
                                window
                                    .window_profiler
                                    .record_frame_signal(request_frame_options.signal_at);
                                if force_render {
                                    // Bypass cached view reuse so we don't replay stale
                                    // atlas tile references after a GPU device recovery.
                                    window.refresh_whole();
                                }
                                let timed = cx.background_executor().now();
                                let mut steps = crate::kept::Steps::begin();
                                let arena_clear_needed = window.draw(cx);
                                steps.did("drawn");
                                window.advance_scene_animations(cx);
                                steps.did("moved by the scene");
                                window.present();
                                steps.did("handed over");
                                arena_clear_needed.clear(cx);
                                steps.did("elements let go");
                                steps.say("showing");
                                FrameTime::ended(Instant::now());
                                window.frame_took(frame_began);
                                window.frame_showed(frame_began, timed, true);
                            })
                            .with_context(|| {
                                format!(
                                    "drawing and presenting frame for window {:?}",
                                    handle.window_id()
                                )
                            })
                            .log_err();
                    })
                } else if needs_present {
                    handle
                        .update(&mut cx, |_, window, cx| {
                            let moves = window.scene_animation_interval.get().is_some();
                            window.advance_scene_animations(cx);
                            let timed = cx.background_executor().now();
                            window.present();
                            if moves {
                                window.frame_showed(frame_began, timed, false);
                            }
                        })
                        .with_context(|| {
                            format!("presenting frame for window {:?}", handle.window_id())
                        })
                        .log_err();
                }

                handle
                    .update(&mut cx, |_, window, _| {
                        if window.invalidator.is_dirty()
                            || !window.next_frame_callbacks.borrow().is_empty()
                            || window.scene_animation_interval.get().is_some()
                            || window.scroll_held.get()
                        {
                            window.platform_window.schedule_frame();
                        }
                    })
                    .with_context(|| {
                        format!(
                            "scheduling follow-up frame for window {:?}",
                            handle.window_id()
                        )
                    })
                    .log_err();

                // Platforms that stop requesting frames for idle windows only
                // deliver another request after a wakeup. If demand remains
                // after this frame (the window was re-invalidated mid-draw, or
                // animations scheduled next-frame callbacks), re-arm the frame
                // source explicitly.
                if rests
                    || invalidator.is_dirty()
                    || !next_frame_callbacks.borrow().is_empty()
                    || scene_animation_interval.get().is_some()
                    || scroll_held.get()
                {
                    invalidator.wake_platform();
                }
                #[cfg(feature = "profiler")]
                if !should_draw {
                    profiler::journal::record_frame_skipped(
                        window_id,
                        Instant::now(),
                        profiler::journal::FrameSkipReason::NoRenderNeeded,
                    );
                }
            }
        }));
        invalidator.set_platform_waker(platform_window.frame_waker());
        platform_window.on_visual_viewport_changed(Box::new({
            let mut cx = cx.to_async();
            move || {
                handle
                    .update(&mut cx, |_, window, _| window.refresh_whole())
                    .with_context(|| {
                        format!(
                            "handling visual viewport change for window {:?}",
                            handle.window_id()
                        )
                    })
                    .log_err();
            }
        }));
        platform_window.on_insets_changed(Box::new({
            let mut cx = cx.to_async();
            move |_| {
                handle
                    .update(&mut cx, |_, window, _| window.refresh_whole())
                    .with_context(|| {
                        format!("handling insets change for window {:?}", handle.window_id())
                    })
                    .log_err();
            }
        }));
        platform_window.on_resize(Box::new({
            let mut cx = cx.to_async();
            move |_, _| {
                handle
                    .update(&mut cx, |_, window, cx| window.bounds_changed(cx))
                    .with_context(|| format!("handling resize for window {:?}", handle.window_id()))
                    .log_err();
            }
        }));
        platform_window.on_moved(Box::new({
            let mut cx = cx.to_async();
            move || {
                handle
                    .update(&mut cx, |_, window, cx| window.bounds_changed(cx))
                    .with_context(|| format!("handling move for window {:?}", handle.window_id()))
                    .log_err();
            }
        }));
        platform_window.on_display_changed(Box::new({
            let cx = cx.to_async();
            move || cx.update(|cx| Window::display_changed(handle, cx))
        }));
        platform_window.on_appearance_changed(Box::new({
            let cx = cx.to_async();
            let foreground_executor = cx.foreground_executor().clone();
            move || {
                let mut cx = cx.clone();
                // Defer the update because changing the AppKit appearance may
                // synchronously invoke this callback while App is already borrowed.
                foreground_executor
                    .spawn(async move {
                        handle
                            .update(&mut cx, |_, window, cx| window.appearance_changed(cx))
                            .with_context(|| {
                                format!(
                                    "handling appearance change for window {:?}",
                                    handle.window_id()
                                )
                            })
                            .log_err();
                    })
                    .detach();
            }
        }));
        platform_window.on_button_layout_changed(Box::new({
            let mut cx = cx.to_async();
            move || {
                handle
                    .update(&mut cx, |_, window, cx| window.button_layout_changed(cx))
                    .with_context(|| {
                        format!(
                            "handling button layout change for window {:?}",
                            handle.window_id()
                        )
                    })
                    .log_err();
            }
        }));
        platform_window.on_active_status_change(Box::new({
            let mut cx = cx.to_async();
            move |active| {
                handle
                    .update(&mut cx, |_, window, cx| {
                        window.active.set(active);
                        if !active {
                            window.end_middle_scroll(cx);
                        }
                        if active && let Some(tabs) = window.platform_window.tabbed_windows() {
                            SystemWindowTabController::sync_tab_group(cx, tabs);
                        }
                        window.modifiers = window.platform_window.modifiers();
                        window.capslock = window.platform_window.capslock();
                        window
                            .activation_observers
                            .clone()
                            .retain(|callback| callback(window, cx));

                        window.bounds_changed(cx);
                        window.refresh_whole();

                        SystemWindowTabController::update_last_active(cx, window.handle.id);
                    })
                    .with_context(|| {
                        format!(
                            "handling active status change for window {:?}",
                            handle.window_id()
                        )
                    })
                    .log_err();
            }
        }));
        platform_window.on_visibility_change(Box::new({
            let mut cx = cx.to_async();
            move |_| {
                handle
                    .update(&mut cx, |_, window, cx| {
                        window.refresh_visibility(cx);
                    })
                    .with_context(|| {
                        format!(
                            "handling visibility change for window {:?}",
                            handle.window_id()
                        )
                    })
                    .log_err();
            }
        }));
        platform_window.on_hover_status_change(Box::new({
            let mut cx = cx.to_async();
            move |active| {
                handle
                    .update(&mut cx, |_, window, _| {
                        window.hovered.set(active);
                        window.refresh_whole();
                    })
                    .with_context(|| {
                        format!(
                            "handling hover status change for window {:?}",
                            handle.window_id()
                        )
                    })
                    .log_err();
            }
        }));
        platform_window.on_input({
            let mut cx = cx.to_async();
            Box::new(move |event| {
                handle
                    .update(&mut cx, |_, window, cx| {
                        let event = event.in_page(window.page_zoom);
                        window.hear_input(event, cx)
                    })
                    .with_context(|| {
                        format!("dispatching input for window {:?}", handle.window_id())
                    })
                    .log_err()
                    .unwrap_or(DispatchEventResult::default())
            })
        });
        platform_window.on_hit_test_window_control({
            let mut cx = cx.to_async();
            Box::new(move || {
                handle
                    .update(&mut cx, |_, window, _cx| {
                        for (area, hitbox) in &window.rendered_frame.window_control_hitboxes {
                            if hitbox.id.hit_test(window) {
                                return Some(*area);
                            }
                        }
                        None
                    })
                    .with_context(|| {
                        format!(
                            "hit-testing window controls for window {:?}",
                            handle.window_id()
                        )
                    })
                    .log_err()
                    .unwrap_or(None)
            })
        });
        platform_window.on_hit_test_native_view({
            let mut cx = cx.to_async();
            Box::new(move |position| {
                // The platform can ask while this window is already being
                // updated, in which case the event stays with GPUI.
                handle
                    .update(&mut cx, |_, window, _| {
                        window.hit_test_native_view(position / window.page_zoom)
                    })
                    .ok()
                    .flatten()
            })
        });
        platform_window.on_key_down_before_native_view({
            let mut cx = cx.to_async();
            Box::new(move |event| {
                handle
                    .update(&mut cx, |_, window, cx| {
                        window.dispatch_key_down_before_native_view(event, cx)
                    })
                    .unwrap_or(false)
            })
        });
        platform_window.on_native_view_focused({
            let mut cx = cx.to_async();
            Box::new(move |id| {
                handle
                    .update(&mut cx, |_, window, cx| window.focus_native_view(id, cx))
                    .with_context(|| {
                        format!("focusing a native view in window {:?}", handle.window_id())
                    })
                    .log_err();
            })
        });
        platform_window.on_move_tab_to_new_window({
            let mut cx = cx.to_async();
            Box::new(move || {
                handle
                    .update(&mut cx, |_, _window, cx| {
                        SystemWindowTabController::move_tab_to_new_window(cx, handle.window_id());
                    })
                    .with_context(|| {
                        format!(
                            "moving tab to new window from window {:?}",
                            handle.window_id()
                        )
                    })
                    .log_err();
            })
        });
        platform_window.on_merge_all_windows({
            let mut cx = cx.to_async();
            Box::new(move || {
                handle
                    .update(&mut cx, |_, _window, cx| {
                        SystemWindowTabController::merge_all_windows(cx, handle.window_id());
                    })
                    .with_context(|| {
                        format!("merging all windows into window {:?}", handle.window_id())
                    })
                    .log_err();
            })
        });
        platform_window.on_select_next_tab({
            let mut cx = cx.to_async();
            Box::new(move || {
                handle
                    .update(&mut cx, |_, _window, cx| {
                        SystemWindowTabController::select_next_tab(cx, handle.window_id());
                    })
                    .with_context(|| {
                        format!("selecting next tab for window {:?}", handle.window_id())
                    })
                    .log_err();
            })
        });
        platform_window.on_select_previous_tab({
            let mut cx = cx.to_async();
            Box::new(move || {
                handle
                    .update(&mut cx, |_, _window, cx| {
                        SystemWindowTabController::select_previous_tab(cx, handle.window_id())
                    })
                    .with_context(|| {
                        format!("selecting previous tab for window {:?}", handle.window_id())
                    })
                    .log_err();
            })
        });
        platform_window.on_toggle_tab_bar({
            let mut cx = cx.to_async();
            Box::new(move || {
                handle
                    .update(&mut cx, |_, window, cx| {
                        let tab_bar_visible = window.platform_window.tab_bar_visible();
                        SystemWindowTabController::set_visible(cx, tab_bar_visible);
                    })
                    .with_context(|| {
                        format!("toggling tab bar for window {:?}", handle.window_id())
                    })
                    .log_err();
            })
        });

        if let Some(app_id) = app_id {
            platform_window.set_app_id(&app_id);
        }

        platform_window.map_window().unwrap();

        Ok(Window {
            handle,
            invalidator,
            removed: false,
            given_up: false,
            drawing: false,
            platform_window,
            display_id,
            display_observers: SingleSubscriberSet::new(),
            is_resizable,
            is_minimizable,
            sprite_atlas,
            image_atlas_cache: WindowImageAtlasCache::new(MAX_INACTIVE_IMAGE_ATLAS_BYTES),
            last_atlas_scale_factor: scale_factor,
            text_system,
            glyph_cache: WindowGlyphCache::new(),
            text_rendering_mode: cx.text_rendering_mode.clone(),
            rem_size: px(16.),
            rem_size_override_stack: SmallVec::new(),
            viewport_size: content_size,
            looks: None,
            layout_engine: Some(TaffyLayoutEngine::new()),
            root: None,
            element_id_stack: ElementIdStack::default(),
            text_style_stack: Vec::new(),
            rendered_entity_stack: Vec::new(),
            element_offset_stack: Vec::new(),
            content_mask_stack: Vec::new(),
            rounded_mask: None,
            element_opacity: 1.0,
            hitbox_within: None,
            cut: None,
            pointer_events: true,
            painted_opacity: 1.0,
            paint_scale: PaintScale::default(),
            carried: None,
            paint_shift: None,
            paint_from: None,
            paint_on_pixel: false,
            sprite_rotation: TransformationMatrix::unit(),
            reported_first_baseline: None,
            #[cfg(any(test, feature = "test-support"))]
            painted_text: None,
            letters: None,
            traced: None,
            #[cfg(any(test, feature = "test-support"))]
            kept_interactive: Vec::new(),
            #[cfg(any(test, feature = "test-support"))]
            opacity_probe: None,
            requested_autoscroll: None,
            last_text_input_configuration: None,
            focused_text_input: None,
            rendered_frame: Frame::new(DispatchTree::new(cx.keymap.clone(), cx.actions.clone())),
            next_frame: Frame::new(DispatchTree::new(cx.keymap.clone(), cx.actions.clone())),
            next_frame_callbacks,
            next_hitbox_id: HitboxId(0),
            native_views: Vec::new(),
            next_native_view_id: 0,
            next_tooltip_id: TooltipId::default(),
            tooltip_bounds: None,
            dirty_views: FxHashSet::default(),
            keeping: Default::default(),
            departures: Default::default(),
            focus_listeners: SingleSubscriberSet::new(),
            focus_lost_listeners: SingleSubscriberSet::new(),
            focus_lost_path: SmallVec::new(),
            default_prevented: true,
            scrolls_by_key: Default::default(),
            middle_scroll: None,
            mouse_position,
            mouse_hit_test: HitTest::default(),
            modifiers,
            capslock,
            page_zoom: 1.,
            scale_factor,
            bounds_observers: SingleSubscriberSet::new(),
            appearance,
            appearance_observers: SingleSubscriberSet::new(),
            button_layout_observers: SingleSubscriberSet::new(),
            active,
            visibility,
            visibility_observers: SingleSubscriberSet::new(),
            hovered,
            needs_present,
            unshown,
            scene_animation_interval,
            scene_clock: (cx.background_executor().clone(), cx.synced_animation_epoch),
            held: Default::default(),
            presented: 0,
            took: None,
            present_took: Duration::ZERO,
            shows: None,
            display_time,
            held_scroll: HeldScroll::default(),
            scroll_held,
            scrolled: Point::default(),
            presses: SmallVec::new(),
            pressed_on: None,
            pressed: 0,
            present_waited,
            input_rate_tracker,
            #[cfg(feature = "profiler")]
            window_profiler: profiler::WindowProfiler::new(handle.window_id())?,
            last_input_modality: InputModality::Mouse,
            // Nothing was pressed yet: what takes the focus by itself as it opens shows it, as in a page just opened.
            keyed_since_press: true,
            hearing_press: false,
            tabbing: false,
            measured_rows: false,
            tabs_waiting: SmallVec::new(),
            touch_gestures: TouchGestureRecognizer::new(
                cx.platform
                    .gestures()
                    .map_or_else(GestureTuning::default, |gestures| gestures.tuning()),
            ),
            touch_prediction_enabled: true,
            long_press_timer: None,
            long_press_capture: None,
            refreshing: false,
            refresh_once_drawn: false,
            refresh_parts: FxHashSet::default(),
            activation_observers: SingleSubscriberSet::new(),
            focus: None,
            tabbed_at: None,
            tab_place: None,
            focus_enabled: true,
            focus_generation: 0,
            frame_serial: 0,
            pending_input: None,
            pending_modifier: ModifierState::default(),
            pending_input_observers: SingleSubscriberSet::new(),
            prompt: None,
            client_inset: None,
            image_cache_stack: Vec::new(),
            captured_hitbox: None,
            #[cfg(any(feature = "inspector", debug_assertions))]
            inspector: None,
            #[cfg(feature = "profiler")]
            debug_frame_overlay: crate::debug_overlay::DebugFrameOverlay::new(),
            a11y: A11y::new(
                a11y_active_flag,
                accessibility_force_disabled,
                initial_window_title,
            ),
        })
    }

    pub(crate) fn new_focus_listener(
        &self,
        value: AnyWindowFocusListener,
    ) -> (Subscription, impl FnOnce() + use<>) {
        self.focus_listeners.insert_pending(value)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[expect(missing_docs)]
pub struct DispatchEventResult {
    pub propagate: bool,
    pub default_prevented: bool,
}

/// Indicates which region of the window is visible. Content falling outside of this mask will not be
/// rendered. Currently, only rectangular content masks are supported, but we give the mask its own type
/// to leave room to support more complex shapes in the future.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ContentMask<P: Clone + Debug + Default + PartialEq> {
    /// The bounds
    pub bounds: Bounds<P>,
}

impl ContentMask<Pixels> {
    /// Scale the content mask's pixel units by the given scaling factor.
    pub fn scale(&self, factor: f32) -> ContentMask<ScaledPixels> {
        ContentMask {
            bounds: self.bounds.scale(factor),
        }
    }

    /// Intersect the content mask with the given content mask.
    pub fn intersect(&self, other: &Self) -> Self {
        let bounds = self.bounds.intersect(&other.bounds);
        ContentMask { bounds }
    }
}

impl Window {
    fn mark_view_dirty(&mut self, view_id: EntityId) {
        // Mark ancestor views as dirty. If already in the `dirty_views` set, then all its ancestors
        // should already be dirty.
        for view_id in self
            .rendered_frame
            .dispatch_tree
            .view_path_reversed(view_id)
        {
            if !self.dirty_views.insert(view_id) {
                break;
            }
        }
    }

    pub(crate) fn refresh_visibility(&mut self, cx: &mut App) {
        let visibility = self.platform_window.visibility();
        if self.visibility != visibility {
            self.visibility = visibility;
            #[cfg(feature = "profiler")]
            profiler::journal::record_window_visibility(self.handle.window_id(), visibility);
            self.visibility_observers
                .clone()
                .retain(|callback| callback(visibility, self, cx));
        }
        #[cfg(feature = "profiler")]
        if self.invalidator.is_dirty() || self.needs_present.get() {
            profiler::journal::record_frame_pending(self.handle.window_id(), Instant::now());
        }
    }

    /// This window's part of [`App::debug_state`].
    ///
    /// Values GPUI caches are reported next to what the platform reports now,
    /// so a stale cache shows up as a mismatch.
    pub(crate) fn debug_state(&self) -> serde_json::Value {
        let platform_window = &self.platform_window;
        serde_json::json!({
            "id": self.handle.window_id().as_u64(),
            "title": platform_window.get_title(),
            "bounds": platform_window.bounds(),
            "window_bounds": format!("{:?}", platform_window.window_bounds()),
            "content_size": platform_window.content_size(),
            "viewport_size": self.viewport_size,
            "scale_factor": {
                "cached": self.scale_factor,
                "platform": platform_window.scale_factor(),
            },
            "display_id": {
                "cached": self.display_id.map(u64::from),
                "platform": platform_window.display().map(|display| u64::from(display.id())),
            },
            "active": {
                "cached": self.active.get(),
                "platform": platform_window.is_active(),
            },
            "hovered": {
                "cached": self.hovered.get(),
                "platform": platform_window.is_hovered(),
            },
            "visibility": {
                "cached": format!("{:?}", self.visibility),
                "platform": format!("{:?}", platform_window.visibility()),
            },
            "appearance": {
                "cached": format!("{:?}", self.appearance),
                "platform": format!("{:?}", platform_window.appearance()),
            },
            "is_fullscreen": platform_window.is_fullscreen(),
            "is_maximized": platform_window.is_maximized(),
            "mouse_position": {
                "cached": self.mouse_position,
                "platform": platform_window.mouse_position(),
            },
            "modifiers": {
                "cached": self.modifiers,
                "platform": platform_window.modifiers(),
            },
            "cursor_style": self.rendered_frame.cursor_style(self),
            "frame": {
                "dirty": self.invalidator.is_dirty(),
                "needs_present": self.needs_present.get(),
                "refreshing": self.refreshing,
                "next_frame_callbacks": self.next_frame_callbacks.borrow().len(),
            },
            "gpu": platform_window.gpu_specs(),
            "platform": platform_window.debug_state(),
        })
    }

    /// Whether the platform is presenting this window's frames (see
    /// [`WindowVisibility`]).
    pub fn visibility(&self) -> WindowVisibility {
        self.visibility
    }

    /// Whether frames drawn for this window will be shown.
    ///
    /// This is not the window's shown/hidden state: a shown window that is
    /// fully behind another window, minimized, or on a sleeping display is not
    /// visible here.
    pub fn is_visible(&self) -> bool {
        self.visibility.is_visible()
    }

    /// Registers a callback to be invoked when the window's visibility changes.
    pub fn observe_window_visibility(
        &self,
        mut callback: impl FnMut(WindowVisibility, &mut Window, &mut App) + 'static,
    ) -> Subscription {
        self.visibility_observers
            .insert(Box::new(move |visibility, window, cx| {
                callback(visibility, window, cx);
                true
            }))
    }

    /// Registers a callback to be invoked when the window appearance changes.
    pub fn observe_window_appearance(
        &self,
        mut callback: impl FnMut(&mut Window, &mut App) + 'static,
    ) -> Subscription {
        self.appearance_observers
            .insert(Box::new(move |window, cx| {
                callback(window, cx);
                true
            }))
    }

    /// Registers a callback to be invoked when the window button layout changes.
    pub fn observe_button_layout_changed(
        &self,
        mut callback: impl FnMut(&mut Window, &mut App) + 'static,
    ) -> Subscription {
        self.button_layout_observers
            .insert(Box::new(move |window, cx| {
                callback(window, cx);
                true
            }))
    }

    /// Replaces the root entity of the window with a new one.
    pub fn replace_root<E>(
        &mut self,
        cx: &mut App,
        build_view: impl FnOnce(&mut Window, &mut Context<E>) -> E,
    ) -> Entity<E>
    where
        E: 'static + Render,
    {
        let view = cx.new(|cx| build_view(self, cx));
        self.root = Some(view.clone().into());
        self.refresh_whole();
        view
    }

    /// Returns the root entity of the window, if it has one.
    pub fn root<E>(&self) -> Option<Option<Entity<E>>>
    where
        E: 'static + Render,
    {
        self.root
            .as_ref()
            .map(|view| view.clone().downcast::<E>().ok())
    }

    /// Obtain a handle to the window that belongs to this context.
    pub fn window_handle(&self) -> AnyWindowHandle {
        self.handle
    }

    /// Mark the window as dirty, scheduling it to be redrawn on the next frame: what changed since the handler that asks for
    /// it began. That is what read the entities it updated, drawn as though each were notified, while the rest may come from
    /// the last frame (`kept.rs`); or all of it, where it updated none or changed a global, as what it did can't be told.
    pub fn refresh(&mut self) {
        if self.invalidator.not_drawing() {
            match crate::touched::take() {
                Some(mut changed) => {
                    // The root holds everything, and is updated to reach the window.
                    if let Some(root) = &self.root
                        && changed.remove(&root.entity_id())
                        && changed.is_empty()
                    {
                        return self.refresh_whole();
                    }
                    for entity in changed {
                        self.invalidator.dirty_view(entity);
                    }
                    self.invalidator.set_dirty(true);
                }
                None => self.refresh_whole(),
            }
        } else {
            // By what goes by a size only known now, or the like: what it is in, as the next frame begins.
            // What is put over the window is in the part that put it there, whatever that one is in.
            match self.parts_known() {
                Some(parts) => self.refresh_parts.extend(parts),
                None => self.refresh_whole(),
            }
        }
    }

    /// As [`Self::refresh`], asked as the window is drawn, but before the frame is shown: what goes by a size only known
    /// now is laid out by it in a frame drawn at once in this one's place, as a browser lays out again before it paints.
    /// Out of a draw, it is [`Self::refresh`].
    #[cfg_attr(any(test, feature = "test-support"), track_caller)]
    pub fn refresh_before_shown(&mut self) {
        if self.invalidator.not_drawing() {
            return self.refresh();
        }
        #[cfg(any(test, feature = "test-support"))]
        (self.keeping.asked_anew).push(core::panic::Location::caller());
        match self.parts_open() {
            Some(parts) => self.draw_anew(parts),
            None => self.keeping.unsound = true,
        }
    }

    /// Has the whole window drawn again, nothing in it from the last frame.
    pub fn refresh_whole(&mut self) {
        if self.invalidator.not_drawing() {
            self.refreshing = true;
            self.invalidator.set_dirty(true);
        } else {
            // Asked for as the frame is laid out or painted, by what goes by a size only then known: the next frame.
            self.refresh_once_drawn = true;
        }
    }

    /// Has the window drawn again, each part kept in it from the last frame where nothing it asked of the window answers
    /// otherwise now: where the focus is, and what the person last pressed (`kept.rs`).
    pub fn draw_what_changed(&mut self) {
        if self.invalidator.not_drawing() {
            self.invalidator.set_dirty(true);
        }
    }

    /// Close this window.
    pub fn remove_window(&mut self) {
        self.removed = true;
    }

    /// Obtain the currently focused [`FocusHandle`]. If no elements are focused, returns `None`.
    pub fn focused(&self, cx: &App) -> Option<FocusHandle> {
        self.asked_focus(crate::kept::Asked::Has(self.focus));
        self.focus
            .and_then(|id| FocusHandle::for_id(id, &cx.focus_handles))
    }

    /// Whether what is focused was in the frame drawn last. What was focused as it went stays so until something else is:
    /// a part drawn in its place takes the focus where this says none has it.
    pub fn focus_stands(&self) -> bool {
        self.focus.is_some_and(|id| {
            self.rendered_frame
                .dispatch_tree
                .focusable_node_id(id)
                .is_some()
        })
    }

    /// While focus-lost listeners are being dispatched, returns the closest ancestor of the
    /// previously focused element that can still receive focus, making it a suitable target
    /// for focus restoration. Returns `None` at all other times, or when no such ancestor exists.
    pub fn focus_lost_restore_target(&self, cx: &App) -> Option<FocusHandle> {
        let (_leaf, ancestors) = self.focus_lost_path.split_last()?;
        ancestors.iter().rev().find_map(|id| {
            self.rendered_frame.dispatch_tree.focusable_node_id(*id)?;
            FocusHandle::for_id(*id, &cx.focus_handles)
        })
    }

    /// Move focus to the element associated with the given [`FocusHandle`].
    pub fn focus(&mut self, handle: &FocusHandle, cx: &mut App) {
        if !self.focus_enabled || self.focus == Some(handle.id) {
            return;
        }

        self.end_composition_before_focusing_native_view(handle.id, cx);
        self.focus = Some(handle.id);
        // What prevents a press's default moves the focus itself, which shows as it did.
        if self.hearing_press && !self.default_prevented {
            self.keyed_since_press = false;
        }
        self.sync_native_view_focus();
        self.focus_generation = self.focus_generation.wrapping_add(1);
        self.clear_pending_keystrokes(cx);

        self.draw_what_changed();
    }

    /// Remove focus from all elements within this context's window.
    pub fn blur(&mut self, cx: &mut App) {
        self.clear_pending_keystrokes(cx);

        if !self.focus_enabled {
            return;
        }

        if self.focus.is_some() {
            self.focus_generation = self.focus_generation.wrapping_add(1);
        }
        self.focus = None;
        self.sync_native_view_focus();
        self.draw_what_changed();
    }

    /// Blur the window and don't allow anything in it to be focused again.
    pub fn disable_focus(&mut self, cx: &mut App) {
        self.blur(cx);
        self.focus_enabled = false;
    }

    /// Move focus to next tab stop.
    ///
    /// A list only measures the rows near its view, which so have no tab stop. While the person moves by Tab they are drawn,
    /// as a browser has them on the page; the first such move waits for the frame that does.
    pub fn focus_next(&mut self, cx: &mut App) {
        if !self.focus_enabled || self.tab_waits(false) {
            return;
        }

        let from = self.tabs_from(|place| &place.before);
        if let Some(handle) = self.rendered_frame.tab_stops.next(from.as_ref()) {
            self.focus(&handle, cx);
            self.reveal(handle.id, cx);
        }
    }

    /// Whether a move by Tab waits for the rows of lists that were only measured to be drawn, or for one that does.
    fn tab_waits(&mut self, backward: bool) -> bool {
        let waits = !self.tabs_waiting.is_empty() || self.measured_rows && !self.is_read_whole();
        if waits {
            self.tabs_waiting.push(backward);
            self.tabbing = true;
            // The frame is drawn whole, as the last one was read less far.
            self.invalidator.set_dirty(true);
        }
        waits
    }

    /// Makes the moves by Tab that waited for the frame just drawn.
    fn move_waiting_tabs(&mut self, cx: &mut App) {
        // What a list still only measures, as one drawn since, waits no longer.
        self.measured_rows = false;
        for backward in mem::take(&mut self.tabs_waiting) {
            match backward {
                true => self.focus_prev(cx),
                false => self.focus_next(cx),
            }
        }
    }

    /// What Tab goes on from: what is focused, or was until it was blurred; or, where that has gone, the nearest of what
    /// was on that side of it, as a browser goes on from where it was.
    fn tabs_from(&self, side: impl Fn(&TabPlace) -> &Vec<FocusId>) -> Option<FocusId> {
        let here = |id: &FocusId| self.rendered_frame.tab_stops.contains(*id);
        let gone = self.tab_place.as_ref().map(|place| side(place));
        (self.focus.filter(here))
            .or_else(|| self.tabbed_at.filter(here))
            .or_else(|| gone?.iter().copied().find(here))
    }

    /// Scrolls what is around what has the focus until it shows, as a browser does as a page focuses something itself:
    /// where the last frame drew it.
    pub fn reveal_focus(&mut self, cx: &mut App) {
        if let Some(id) = self.focus {
            self.reveal(id, cx);
        }
    }

    /// Scrolls what is around the element of a focus handle until it shows.
    fn reveal(&mut self, id: FocusId, cx: &mut App) {
        let Some((mut bounds, areas)) = self.rendered_frame.tab_stops.place_of(id) else {
            return;
        };
        for area in areas {
            bounds.origin += area.reveal(bounds, self, cx);
        }
    }

    /// Keeps the place Tab goes on from as the element there leaves the frame just drawn, before it takes the last one's
    /// place.
    fn keep_tab_place(&mut self) {
        let stands = |id: &FocusId| self.next_frame.tab_stops.contains(*id);
        if let Some(focused) = self.focus.filter(stands) {
            (self.tabbed_at, self.tab_place) = (Some(focused), None);
        } else if let Some(gone) = self.tabbed_at.filter(|at| !stands(at)) {
            self.tabbed_at = None;
            self.tab_place = self.rendered_frame.tab_stops.around(gone);
        }
    }

    /// Move focus to previous tab stop.
    pub fn focus_prev(&mut self, cx: &mut App) {
        if !self.focus_enabled || self.tab_waits(true) {
            return;
        }

        let from = self.tabs_from(|place| &place.after);
        if let Some(handle) = self.rendered_frame.tab_stops.prev(from.as_ref()) {
            self.focus(&handle, cx);
            self.reveal(handle.id, cx);
        }
    }

    /// Moves focus to the next tab stop inside `container`, or, `backward`, the one before, going round from its last to its
    /// first. What is passed over on the way takes no focus, and isn't scrolled into view. Returns whether there was one.
    pub fn focus_next_in(&mut self, container: &FocusHandle, backward: bool, cx: &mut App) -> bool {
        let Some(handle) = self.next_tab_stop_in(container, backward) else {
            return false;
        };
        self.focus(&handle, cx);
        self.reveal(handle.id, cx);
        true
    }

    /// The tab stop [`Self::focus_next_in`] would move to, for what gives it the focus where it is.
    pub fn next_tab_stop_in(
        &mut self,
        container: &FocusHandle,
        backward: bool,
    ) -> Option<FocusHandle> {
        if !self.focus_enabled {
            return None;
        }
        let from = match backward {
            true => self.tabs_from(|place| &place.after),
            false => self.tabs_from(|place| &place.before),
        };
        let (mut at, mut first) = (from, None);
        loop {
            let stops = &mut self.rendered_frame.tab_stops;
            let handle = match backward {
                true => stops.prev(at.as_ref()),
                false => stops.next(at.as_ref()),
            }?;
            if first == Some(handle.id) {
                return None;
            }
            first = first.or(Some(handle.id));
            if handle.id != container.id && container.contains(&handle, self) {
                return Some(handle);
            }
            at = Some(handle.id);
        }
    }

    /// Accessor for the text system.
    pub fn text_system(&self) -> &Rc<WindowTextSystem> {
        &self.text_system
    }

    /// The current text style. Which is composed of all the style refinements provided to `with_text_style`.
    pub fn text_style(&self) -> TextStyle {
        let mut style = TextStyle::default();
        for refinement in &self.text_style_stack {
            style.refine(refinement);
        }
        style
    }

    /// Check if the platform window is maximized.
    ///
    /// On some platforms (namely Windows) this is different than the bounds being the size of the display
    pub fn is_maximized(&self) -> bool {
        self.platform_window.is_maximized()
    }

    /// request a certain window decoration (Wayland)
    pub fn request_decorations(&self, decorations: WindowDecorations) {
        self.platform_window.request_decorations(decorations);
    }

    /// Set the exclusive zone for a layer-shell surface: how much screen space it
    /// reserves so other surfaces avoid occluding it (e.g. a panel reserving space).
    /// Positive values reserve that distance from the anchored edge, 0 lets the
    /// surface be moved out of others' exclusive zones, and -1 ignores reserved
    /// space and may extend under other surfaces. (Wayland layer-shell windows only)
    pub fn set_exclusive_zone(&self, zone: Pixels) {
        self.platform_window.set_exclusive_zone(zone);
    }

    /// Set which anchored edge a layer-shell surface's exclusive zone applies to.
    /// This is only needed to disambiguate a corner-anchored surface; otherwise the
    /// edge is deduced from the anchor. The edge must be a single edge the surface
    /// is anchored to, or it is ignored. (Wayland layer-shell windows only)
    #[cfg(all(target_os = "linux", feature = "wayland"))]
    pub fn set_exclusive_edge(&self, edge: crate::layer_shell::Anchor) {
        self.platform_window.set_exclusive_edge(edge);
    }

    /// Start an interactive window resize operation if this window is resizable.
    pub fn start_window_resize(&self, edge: ResizeEdge) {
        if self.is_resizable {
            self.platform_window.start_window_resize(edge);
        }
    }

    /// Linux (wayland) only: Set the window's input region, the area that receives pointer
    /// and touch input. Events outside it pass through to whatever is below the window.
    ///
    /// - `Some(rects)` restricts input to the union of `rects`, in window coordinates.
    /// - `Some(&[])` is an empty region, so the window receives no pointer or touch input.
    /// - `None` resets the region to the default, so the whole window receives input again.
    pub fn set_input_region(&self, region: Option<&[Bounds<Pixels>]>) {
        let zoom = self.page_zoom;
        let region = region
            .map(|rects| -> Vec<_> { rects.iter().map(|rect| rect.map(|at| at * zoom)).collect() });
        self.platform_window.set_input_region(region.as_deref());
    }

    /// Return the `WindowBounds` to indicate that how a window should be opened
    /// after it has been closed
    pub fn window_bounds(&self) -> WindowBounds {
        self.bounds();
        self.platform_window.window_bounds()
    }

    /// What an update of it that panicked ended.
    pub(crate) fn panicked(&self) -> crate::Panicked {
        crate::Panicked {
            window: self.handle,
            bounds: self.window_bounds(),
            drawing: self.drawing,
        }
    }

    pub(crate) fn display_id(&self) -> Option<DisplayId> {
        self.display_id
    }

    /// Return the `WindowBounds` excluding insets (Wayland and X11)
    pub fn inner_window_bounds(&self) -> WindowBounds {
        self.bounds();
        self.platform_window.inner_window_bounds()
    }

    /// Encode the window's native restorable state into an opaque blob.
    /// Returns `None` on platforms without native state restoration or if encoding fails.
    pub fn native_window_state(&self) -> Option<Vec<u8>> {
        self.platform_window.native_window_state()
    }

    /// Restore the window's native state from a blob previously produced
    /// by [`Window::native_window_state`]. A no-op on platforms without native state restoration.
    pub fn restore_native_window_state(&self, state: &[u8]) {
        self.platform_window.restore_native_window_state(state);
    }

    /// Dispatch the given action on the currently focused element.
    pub fn dispatch_action(&mut self, action: Box<dyn Action>, cx: &mut App) {
        let focus_id = self.focused(cx).map(|handle| handle.id);

        let window = self.handle;
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    let node_id = window.focus_node_id_in_rendered_frame(focus_id);
                    window.dispatch_action_on_node(node_id, action.as_ref(), cx);
                })
                .with_context(|| format!("dispatching action for window {:?}", window.window_id()))
                .log_err();
        })
    }

    pub(crate) fn dispatch_keystroke_observers(
        &mut self,
        keystroke: &Keystroke,
        input_preference: InputPreference,
        action: Option<&dyn Action>,
        context_stack: Vec<KeyContext>,
        cx: &mut App,
    ) {
        cx.keystroke_observers.clone().retain(move |callback| {
            (callback)(
                &KeystrokeEvent {
                    keystroke: keystroke.clone(),
                    input_preference,
                    action: action.map(|action| action.boxed_clone()),
                    context_stack: context_stack.clone(),
                },
                self,
                cx,
            )
        });
    }

    pub(crate) fn dispatch_keystroke_interceptors(
        &mut self,
        keystroke: &Keystroke,
        input_preference: InputPreference,
        context_stack: Vec<KeyContext>,
        cx: &mut App,
    ) {
        cx.keystroke_interceptors.clone().retain(move |callback| {
            (callback)(
                &KeystrokeEvent {
                    keystroke: keystroke.clone(),
                    input_preference,
                    action: None,
                    context_stack: context_stack.clone(),
                },
                self,
                cx,
            )
        });
    }

    /// Schedules the given function to be run at the end of the current effect cycle, allowing entities
    /// that are currently on the stack to be returned to the app.
    pub fn defer(&self, cx: &mut App, f: impl FnOnce(&mut Window, &mut App) + 'static) {
        let handle = self.handle;
        cx.defer(move |cx| {
            handle.update(cx, |_, window, cx| f(window, cx)).ok();
        });
    }

    /// Subscribe to events emitted by a entity.
    /// The entity to which you're subscribing must implement the [`EventEmitter`] trait.
    /// The callback will be invoked a handle to the emitting entity, the event, and a window context for the current window.
    pub fn observe<T: 'static>(
        &mut self,
        observed: &Entity<T>,
        cx: &mut App,
        mut on_notify: impl FnMut(Entity<T>, &mut Window, &mut App) + 'static,
    ) -> Subscription {
        let entity_id = observed.entity_id();
        let observed = observed.downgrade();
        let window_handle = self.handle;
        cx.new_observer(
            entity_id,
            Box::new(move |cx| {
                window_handle
                    .update(cx, |_, window, cx| {
                        if let Some(handle) = observed.upgrade() {
                            on_notify(handle, window, cx);
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false)
            }),
        )
    }

    /// Subscribe to events emitted by a entity.
    /// The entity to which you're subscribing must implement the [`EventEmitter`] trait.
    /// The callback will be invoked a handle to the emitting entity, the event, and a window context for the current window.
    pub fn subscribe<Emitter, Evt>(
        &mut self,
        entity: &Entity<Emitter>,
        cx: &mut App,
        mut on_event: impl FnMut(Entity<Emitter>, &Evt, &mut Window, &mut App) + 'static,
    ) -> Subscription
    where
        Emitter: EventEmitter<Evt>,
        Evt: 'static,
    {
        let entity_id = entity.entity_id();
        let handle = entity.downgrade();
        let window_handle = self.handle;
        cx.new_subscription(
            entity_id,
            (
                TypeId::of::<Evt>(),
                Box::new(move |event, cx| {
                    window_handle
                        .update(cx, |_, window, cx| {
                            if let Some(entity) = handle.upgrade() {
                                let event = event.downcast_ref().expect("invalid event type");
                                on_event(entity, event, window, cx);
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false)
                }),
            ),
        )
    }

    /// Register a callback to be invoked when the given `Entity` is released.
    pub fn observe_release<T>(
        &self,
        entity: &Entity<T>,
        cx: &mut App,
        on_release: impl FnOnce(&mut T, &mut Window, &mut App) + 'static,
    ) -> Subscription
    where
        T: 'static,
    {
        let entity_id = entity.entity_id();
        let window_handle = self.handle;
        cx.release_listeners.insert(
            entity_id,
            Box::new(move |entity, cx| {
                let entity = entity.downcast_mut().expect("invalid entity type");
                let _ = window_handle.update(cx, |_, window, cx| on_release(entity, window, cx));
            }),
        )
    }

    /// Creates an [`AsyncWindowContext`], which has a static lifetime and can be held across
    /// await points in async code.
    pub fn to_async(&self, cx: &App) -> AsyncWindowContext {
        AsyncWindowContext::new_context(cx.to_async(), self.handle)
    }

    /// Schedule the given closure to be run directly after the current frame is rendered.
    pub fn on_next_frame(&self, callback: impl FnOnce(&mut Window, &mut App) + 'static) {
        RefCell::borrow_mut(&self.next_frame_callbacks).push(Box::new(callback));
        self.platform_window.schedule_frame();
        // Next-frame callbacks create frame demand without dirtying the
        // window, so the platform's frame source must be woken explicitly.
        self.invalidator.wake_platform();
    }

    /// Schedule a frame to be drawn on the next animation frame.
    ///
    /// This is useful for elements that need to animate continuously, such as a video player or an animated GIF.
    /// It will cause the window to redraw on the next frame, even if no other changes have occurred.
    ///
    /// If called from within a view, it will notify that view on the next frame. Otherwise, it will refresh the entire window.
    ///
    /// Callers driving purely decorative animations (spinners, pulses, and the
    /// like) should prefer [`AnimationExt::with_animation`](crate::AnimationExt::with_animation),
    /// which automatically respects [`App::reduce_motion`]. When using this
    /// method directly for decorative motion, check [`App::reduce_motion`]
    /// and skip the frame request when it is set.
    pub fn request_animation_frame(&self) {
        self.keeping.asked.set(self.keeping.asked.get() + 1);
        let entity = self.current_view();
        self.on_next_frame(move |_, cx| cx.notify(entity));
    }

    /// Hears how long each frame drawn and each press takes from now on, in place of who heard before: on the thread that
    /// draws, so what hears it only keeps it.
    pub fn on_took(&mut self, hears: impl Fn(Took) + 'static) {
        self.took = Some(Rc::new(hears));
    }

    /// Has `hears` told of each frame as it is handed to the system, whether the window was drawn for it or the scene
    /// alone moved. One shown again with nothing changed isn't told of.
    pub fn on_shown(&mut self, hears: impl Fn(Showed) + 'static) {
        self.shows = Some(Rc::new(hears));
    }

    /// Keeps when the display showed each frame handed over from now on ([`Self::take_shown`]), or no longer does.
    pub fn watch_shown(&self, watched: bool) {
        self.platform_window.watch_shown(watched);
    }

    /// What came of the frames handed over since they were last taken, those shown again among them, in order; nothing at
    /// all where the system doesn't say.
    pub fn take_shown(&self) -> Vec<crate::Shown> {
        self.platform_window.take_shown()
    }

    /// Tells of a frame that was handed over just now.
    fn frame_showed(&self, began: Instant, timed: Instant, drawn: bool) {
        if let Some(shows) = &self.shows {
            shows(Showed {
                frame: self.presented,
                began,
                handed: Instant::now(),
                waited: self.present_took,
                display: self.display_time.get(),
                timed,
                drawn,
                scrolled: self.scrolled,
            });
        }
    }

    /// A frame was drawn and handed to the system.
    fn frame_took(&self, began: Instant) {
        if let Some(took) = &self.took {
            took(Took::Frame(began.elapsed()));
        }
    }

    /// Each press that waited to show has: what it changed was handed to the system, or it changed nothing.
    fn presses_took(&mut self) {
        let Some(took) = self.took.clone() else {
            return;
        };
        for (at, event, press) in self.presses.drain(..) {
            took(Took::Press {
                event,
                press,
                on: self.pressed_on,
                lasted: at.elapsed(),
            });
        }
    }

    /// The key `press`, handled by `handled` with nothing to draw, has been given what comes after: nothing where it waits
    /// still with nothing to draw.
    fn key_took(&mut self, press: u32, handled: Instant) {
        let waits = self.presses.iter().any(|(_, _, one)| *one == press);
        if !waits || self.invalidator.is_dirty() || self.needs_present.get() {
            return;
        }
        let over = handled.elapsed();
        for (at, ..) in &mut self.presses {
            *at += over;
        }
        self.presses_took();
    }

    /// A press came, where who hears of it is there.
    fn press_came(&mut self, event: &PlatformInput, cx: &mut App) {
        if self.took.is_none() {
            return;
        }
        let event = match event {
            PlatformInput::MouseDown(_) => "pointerdown",
            PlatformInput::MouseUp(_) => "pointerup",
            PlatformInput::KeyDown(_) => "keydown",
            _ => return,
        };
        if event != "pointerup" {
            self.pressed = self.pressed.wrapping_add(1).max(1);
            self.pressed_on = None;
        }
        self.presses.push((Instant::now(), event, self.pressed));
        // Once it is handled and what it changed has said so: a press that leaves nothing to draw took that long.
        self.defer(cx, move |window, cx| {
            if window.invalidator.is_dirty() || window.needs_present.get() {
                return;
            }
            if event != "keydown" {
                return window.presses_took();
            }
            // A Mac gives the field its letter once the key's own event is over: what comes of it is known a turn later.
            let handled = Instant::now();
            let key = window.pressed;
            window
                .spawn(cx, async move |cx| {
                    let _ = cx.update(|window, _| window.key_took(key, handled));
                })
                .detach();
        });
    }

    /// The press being handled is on what has this role, unless something in it said so first.
    pub(crate) fn press_is_on(&mut self, role: Option<accesskit::Role>) {
        self.pressed_on = self.pressed_on.or(role);
    }

    /// How many frames it has shown since it was opened, whether its views were drawn for them or the scene alone moved.
    pub fn frames_presented(&self) -> usize {
        self.presented
    }

    /// Paints `paint`, what fills `bounds` as it rests, and has the scene move it from then on as `motion` says about
    /// `origin`: no view is drawn again for it. Its bounds clip nothing. False if the scene can't move all of it:
    /// it then stands as it rests, and is the caller's to draw anew.
    pub fn paint_looped(
        &mut self,
        motion: &LoopMotion,
        bounds: Bounds<Pixels>,
        origin: Point<Pixels>,
        paint: impl FnOnce(&mut Self),
    ) -> bool {
        let painted = self.painted_loop(motion, bounds, origin);
        self.next_frame.scene.start_loop(painted);
        self.paint_unmasked(paint);
        self.next_frame.scene.end_loop()
    }

    /// Prepaints what [`Self::paint_moving`] is to paint, what fills `bounds` moved by `motion` about `origin`: what is hit in
    /// it is hit where the window shows it, but for a turn.
    pub fn prepaint_moving<R>(
        &mut self,
        motion: &LoopMotion,
        bounds: Bounds<Pixels>,
        origin: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let origin = self.paint_scale.map_point(origin);
        let around = self.carried.take();
        self.carried = Some(Rc::new(Carried {
            motion: motion.clone(),
            origin,
            size: self.paint_scale.map_bounds(bounds).size,
            around: around.clone(),
        }));
        let result = f(self);
        self.carried = around;
        result
    }

    /// What moves what is prepainted now ([`Self::prepaint_moving`]).
    #[cfg(any(test, feature = "test-support"))]
    pub fn carrying(&self) -> Option<crate::Carrying> {
        self.carried.clone().map(crate::Carrying)
    }

    /// Paints `paint`, what fills `bounds` as it ends up, and has the scene move it there once, as `motion` says
    /// ([`LoopMotion::once`]) about `origin`, and fade it as one: no view is drawn again for it, but the one that paints it
    /// once it is over. Pressed, it is that view's to draw anew where it is by then ([`LoopMotion::is_settled`]). False if the
    /// scene can't move all of it, which then stands where it ends up, only faded, and is that view's to draw anew too.
    pub fn paint_moving(
        &mut self,
        motion: &LoopMotion,
        bounds: Bounds<Pixels>,
        origin: Point<Pixels>,
        paint: impl FnOnce(&mut Self),
    ) -> bool {
        motion.painted_by(self.current_view());
        let painted = self.painted_loop(motion, bounds, origin);
        // In what is turned, or drawn as a whole, nothing fades as one: only what doesn't is moved there.
        let takes = self.next_frame.scene.takes_opacity();
        match takes {
            true => self.next_frame.scene.start_moving(painted),
            false => self.next_frame.scene.start_loop(painted),
        }
        // For the lines of text a test reads.
        #[cfg(any(test, feature = "test-support"))]
        self.prepaint_moving(motion, bounds, origin, |window| {
            window.paint_unmasked(paint)
        });
        #[cfg(not(any(test, feature = "test-support")))]
        self.paint_unmasked(paint);
        match takes {
            true => self.next_frame.scene.end_moving(),
            false => self.next_frame.scene.end_loop() && !motion.fades(),
        }
    }

    fn painted_loop(
        &self,
        motion: &LoopMotion,
        bounds: Bounds<Pixels>,
        origin: Point<Pixels>,
    ) -> PaintedLoop {
        self.invalidator.debug_assert_paint();
        let scale_factor = self.scale_factor();
        let zoom = self.paint_scale.scale;
        PaintedLoop {
            motion: motion.clone(),
            bounds: Bounds::from_corners(
                self.drawn_scale().map_point(bounds.origin),
                self.drawn_scale().map_point(bounds.bottom_right()),
            )
            .scale(scale_factor),
            origin: self.drawn_scale().map_point(origin).scale(scale_factor),
            scale: scale_factor * zoom,
            mask: match self.next_frame.scene.cut {
                Some(cut) => self.snapped_content_mask().bounds.intersect(&cut),
                None => self.snapped_content_mask().bounds,
            },
            loose: self.snapped_content_mask().bounds,
            corners: self.next_frame.scene.corners(),
        }
    }

    /// Paints what the scene moves. What clips it is where it was, and isn't moved with it: what it paints is clipped by
    /// what is in it alone.
    fn paint_unmasked(&mut self, paint: impl FnOnce(&mut Self)) {
        const FAR: Pixels = px(100_000.);
        self.content_mask_stack.push(ContentMask {
            bounds: Bounds::new(point(-FAR, -FAR), size(FAR * 2., FAR * 2.)),
        });
        paint(self);
        self.content_mask_stack.pop();
    }

    /// What is pressed at `position` in something the scene moves once is drawn where it is now, and is its view's to draw
    /// from then on: what hears a press reads where it was drawn. What is beside it, though it ends up there, is.
    fn settle_moving(&mut self, position: Point<Pixels>, cx: &mut App) {
        let mut settled = false;
        let at = (self.rendered_frame.hitboxes.iter()).filter_map(|hitbox| {
            let carried = hitbox.carried.as_ref()?;
            (hitbox.is_at(position) || hitbox.is_drawn_at(position)).then(|| carried.clone())
        });
        for carried in at.collect::<SmallVec<[Rc<Carried>; 4]>>() {
            for motion in carried.going() {
                settled = true;
                if let Some(view) = motion.settle() {
                    cx.notify(view);
                }
            }
        }
        if settled {
            self.draw_what_changed();
            self.draw(cx).clear(cx);
            self.needs_present.set(true);
        }
    }

    pub(crate) fn advance_scene_animations(&mut self, _: &App) {
        let now = self.pose_scene();
        self.scene_animation_interval
            .set(self.rendered_frame.scene.animation_frame_interval(now));
    }

    /// Moves what the scene moves to where it is now, and says when that is.
    fn pose_scene(&mut self) -> Instant {
        let (clock, since) = &self.scene_clock;
        let now = clock.now();
        self.rendered_frame.scene.advance_animations(now - *since);
        self.rendered_frame.scene.advance_loops(now);
        let scene = &self.rendered_frame.scene;
        let mut ends = FxHashMap::default();
        for motion in scene.moving_once() {
            motion.shows(now);
            if let Some(alike) = motion.alike() {
                let last = ends.entry(alike).or_insert_with(|| motion.ends());
                *last = motion.ends().max(*last);
            }
        }
        let mut over: SmallVec<[_; 2]> = SmallVec::new();
        for motion in scene.moving_once() {
            let last = motion.alike().map(|alike| ends[&alike]);
            if let Some(view) = motion.tells(now, last)
                && !over.iter().any(|(other, _)| *other == view)
            {
                over.push((view, motion.inks()));
            }
        }
        // Letters that have their ink are as they were painted to end: drawn again only to be at rest, one view's in a frame.
        let mut before = 0;
        for (view, inks) in over {
            if inks && let Some(view) = view {
                self.notify_after(before, view);
                before += 1;
                continue;
            }
            // Shown where it ends: what comes after that is the next frame's.
            self.on_next_frame(move |window, cx| match view {
                Some(view) => cx.notify(view),
                None => window.draw_what_changed(),
            });
        }
        now
    }

    /// Has `view` drawn again in the next frame, or so many `frames` after that.
    fn notify_after(&mut self, frames: usize, view: EntityId) {
        self.on_next_frame(move |window, cx| match frames.checked_sub(1) {
            Some(frames) => window.notify_after(frames, view),
            None => cx.notify(view),
        });
    }

    /// Runs all callbacks scheduled via [`Self::on_next_frame`], returning how many ran.
    ///
    /// Tests have no platform frame loop, so this simulates the delivery of the
    /// next frame.
    #[cfg(any(test, feature = "test-support"))]
    pub fn simulate_next_frame(&mut self, cx: &mut App) -> usize {
        let callbacks = self.next_frame_callbacks.take();
        let count = callbacks.len();
        self.call_for_next_frame(callbacks, cx);
        // It is shown with what the scene moves where that is by then.
        self.advance_scene_animations(cx);
        count
    }

    /// Calls what asked for the next frame. Each is a handler of its own: what one told of isn't all that another changed.
    fn call_for_next_frame(&mut self, callbacks: Vec<FrameCallback>, cx: &mut App) {
        for callback in callbacks {
            crate::touched::begin();
            callback(self, cx);
        }
    }

    /// Spawn the future returned by the given closure on the application thread pool.
    /// The closure is provided a handle to the current window and an `AsyncWindowContext` for
    /// use within your future.
    #[track_caller]
    pub fn spawn<AsyncFn, R>(&self, cx: &App, f: AsyncFn) -> Task<R>
    where
        R: 'static,
        AsyncFn: AsyncFnOnce(&mut AsyncWindowContext) -> R + 'static,
    {
        let handle = self.handle;
        cx.spawn(async move |app| {
            let mut async_window_cx = AsyncWindowContext::new_context(app.clone(), handle);
            f(&mut async_window_cx).await
        })
    }

    /// Spawn the future returned by the given closure on the application thread
    /// pool, with the given priority. The closure is provided a handle to the
    /// current window and an `AsyncWindowContext` for use within your future.
    #[track_caller]
    pub fn spawn_with_priority<AsyncFn, R>(
        &self,
        priority: Priority,
        cx: &App,
        f: AsyncFn,
    ) -> Task<R>
    where
        R: 'static,
        AsyncFn: AsyncFnOnce(&mut AsyncWindowContext) -> R + 'static,
    {
        let handle = self.handle;
        cx.spawn_with_priority(priority, async move |app| {
            let mut async_window_cx = AsyncWindowContext::new_context(app.clone(), handle);
            f(&mut async_window_cx).await
        })
    }

    /// Notify the window that its bounds have changed.
    ///
    /// This updates internal state like `viewport_size` and `scale_factor` from
    /// the platform window, then notifies observers. Normally called automatically
    /// by the platform's resize callback, but exposed publicly for test infrastructure.
    pub fn bounds_changed(&mut self, cx: &mut App) {
        let zoom = self.page_zoom;
        let scale_factor = self.platform_window.scale_factor() * zoom;
        // What is asked of the window with no word of it kept, else than how large it is and where.
        let looks = (
            self.platform_window.is_maximized(),
            self.platform_window.is_fullscreen(),
            self.platform_window.window_decorations(),
        );
        let mut only_sized = self.looks.replace(looks) == Some(looks);
        if self.scale_factor != scale_factor {
            only_sized = false;
            self.scale_factor = scale_factor;
            self.text_system.set_scale_factor(scale_factor);
            if let Some(layout_engine) = self.layout_engine.as_mut() {
                layout_engine.clear_layout_cache();
            }
        }
        self.viewport_size = self.platform_window.content_size() / zoom;
        cx.sync_window_update_display(self);
        self.mouse_position = self.platform_window.mouse_position() / zoom;

        // A part of it that stays as large, and asked for none of that, comes from the last frame.
        match only_sized {
            true => self.draw_what_changed(),
            false => self.refresh_whole(),
        }

        self.bounds_observers
            .clone()
            .retain(|callback| callback(self, cx));
    }

    fn display_changed(handle: AnyWindowHandle, cx: &mut App) {
        let moved_to = handle
            .update(cx, |_, window, _| {
                let display_id = window.platform_window.display().map(|display| display.id());
                let moved = display_id != window.display_id;
                window.display_id = display_id;
                moved.then_some(display_id)
            })
            .with_context(|| {
                format!(
                    "handling display change for window {:?}",
                    handle.window_id()
                )
            })
            .log_err()
            .flatten();
        let Some(display_id) = moved_to else {
            return;
        };
        // The platform's notifications about the window and about displays
        // arrive in no guaranteed order, so make sure App knows the display
        // before the window's observers read its state.
        if let Some(display_id) = display_id
            && !cx.knows_display(display_id)
        {
            cx.displays_changed();
        }
        handle
            .update(cx, |_, window, cx| window.notify_display_observers(cx))
            .with_context(|| {
                format!(
                    "notifying display observers for window {:?}",
                    handle.window_id()
                )
            })
            .log_err();
    }

    pub(crate) fn notify_display_observers(&mut self, cx: &mut App) {
        self.display_observers
            .clone()
            .retain(|callback| callback(self, cx));
    }

    /// The time between refreshes of the display the window is on, as of the
    /// platform's last display change notification. Variable refresh rate
    /// displays report their maximum rate. Returns `None` when the platform
    /// doesn't report it.
    pub fn refresh_interval(&self, cx: &App) -> Option<Duration> {
        cx.display_refresh_interval(self.display_id?)
    }

    /// Registers a callback invoked when the window moves to another display
    /// or its display's properties change, for example its refresh
    /// interval. [`Self::refresh_interval`] already returns the new value
    /// when the callback runs.
    pub fn observe_window_display(
        &self,
        mut callback: impl FnMut(&mut Window, &mut App) + 'static,
    ) -> Subscription {
        self.display_observers.insert(Box::new(move |window, cx| {
            callback(window, cx);
            true
        }))
    }

    /// Returns the bounds of the current window in the global coordinate space, which could span across multiple displays.
    pub fn bounds(&self) -> Bounds<Pixels> {
        let bounds = self.platform_window.bounds();
        self.asked_focus(crate::kept::Asked::Stands(bounds));
        bounds
    }

    /// Returns the regions of this window obscured by system UI and the keyboard.
    pub fn insets(&self) -> WindowInsets {
        self.platform_window.insets()
    }

    /// Renders the current frame's scene to a texture and returns the pixel data as an RGBA image.
    /// This does not present the frame to screen - useful for visual testing where we want
    /// to capture what would be rendered without displaying it or requiring the window to be visible.
    #[cfg(any(
        test,
        feature = "test-support",
        target_os = "macos",
        target_os = "linux"
    ))]
    pub fn render_to_image(&mut self) -> anyhow::Result<image::RgbaImage> {
        // As a screen shows it: a frame drawn and not presented yet has what the scene moves where it rests.
        self.pose_scene();
        self.platform_window
            .render_to_image(&self.rendered_frame.scene)
    }

    /// Borrows the most recently rendered frame's scene, so benchmarks can validate their
    /// output and report batch counts without cloning it.
    #[cfg(feature = "bench-support")]
    pub fn rendered_scene(&self) -> &Scene {
        &self.rendered_frame.scene
    }

    /// Returns how many paths the most recently rendered frame's scene has.
    #[cfg(any(test, feature = "test-support"))]
    pub fn painted_paths(&self) -> usize {
        self.rendered_frame.scene.paths.len()
    }

    /// How opaque each copy of what is under something that fades as one is laid back over it, in the most recently rendered
    /// frame's scene.
    #[cfg(any(test, feature = "test-support"))]
    pub fn laid_back(&self) -> Vec<f32> {
        (self.rendered_frame.scene.strips.iter())
            .map(|strip| strip.opacity)
            .collect()
    }

    /// Returns the quads in the most recently rendered frame's scene, so tests can assert on
    /// painted output without rasterizing the frame. Quad bounds are in scaled pixels and are
    /// not clipped; each quad carries the content mask it will be clipped to when drawn. Quads
    /// whose bounds don't intersect their content mask are culled at paint time and won't appear.
    #[cfg(any(test, feature = "test-support"))]
    pub fn painted_quads(&self) -> Vec<Quad> {
        self.rendered_frame.scene.quads.clone()
    }

    /// Moves what the scene moves alone ([`Self::paint_looped`], an SVG's animation) to where it is by now, as the next
    /// frame would, and how long after it the scene needs another: nothing with nothing moving.
    #[cfg(any(test, feature = "test-support"))]
    pub fn advance_scene(&mut self, cx: &App) -> Option<Duration> {
        self.advance_scene_animations(cx);
        self.scene_animation_interval.get()
    }

    /// Returns the underlines in the most recently rendered frame's scene.
    #[cfg(any(test, feature = "test-support"))]
    pub fn painted_underlines(&self) -> Vec<Underline> {
        self.rendered_frame.scene.underlines.clone()
    }

    /// Where each glyph and SVG of the most recently rendered frame's scene is drawn, in scaled
    /// pixels: its box as its own transformation leaves it, a turn's too
    /// ([`Self::with_paint_turn`]).
    #[cfg(any(test, feature = "test-support"))]
    pub fn painted_glyph_bounds(&self) -> Vec<Bounds<ScaledPixels>> {
        let scene = &self.rendered_frame.scene;
        let monochrome = scene
            .monochrome_sprites
            .iter()
            .map(|sprite| sprite.transformation.transform_bounds(sprite.bounds));
        let subpixel = scene
            .subpixel_sprites
            .iter()
            .map(|sprite| sprite.transformation.transform_bounds(sprite.bounds));
        monochrome.chain(subpixel).collect()
    }

    /// Set the content size of the window.
    pub fn resize(&mut self, size: Size<Pixels>) {
        self.platform_window.resize(size);
    }

    /// Whether the window is put away, on the Dock, the taskbar or in the window manager's list, and so covers nothing.
    /// Always `false` on Wayland, which never says.
    pub fn is_minimized(&self) -> bool {
        self.platform_window.is_minimized()
    }

    /// Returns whether or not the window is currently fullscreen
    pub fn is_fullscreen(&self) -> bool {
        self.platform_window.is_fullscreen()
    }

    /// Returns whether the window is currently in simple (borderless) fullscreen,
    /// where it covers the entire screen including the menu bar and notch area.
    /// Always `false` on platforms other than macOS.
    pub fn is_simple_fullscreen(&self) -> bool {
        self.platform_window.is_simple_fullscreen()
    }

    pub(crate) fn appearance_changed(&mut self, cx: &mut App) {
        self.appearance = self.platform_window.appearance();

        self.appearance_observers
            .clone()
            .retain(|callback| callback(self, cx));
    }

    pub(crate) fn button_layout_changed(&mut self, cx: &mut App) {
        self.button_layout_observers
            .clone()
            .retain(|callback| callback(self, cx));
    }

    /// Returns the appearance of the current window.
    pub fn appearance(&self) -> WindowAppearance {
        self.appearance
    }

    /// Returns the size of the drawable area within the window.
    pub fn viewport_size(&self) -> Size<Pixels> {
        self.asked_focus(crate::kept::Asked::Viewport(self.viewport_size));
        self.viewport_size
    }

    /// [`Self::viewport_size`], for what says itself, by asking for that, whether what it draws went by it: a kept part that
    /// asked is drawn anew as the window is resized.
    pub fn viewport_size_unasked(&self) -> Size<Pixels> {
        self.viewport_size
    }

    /// Returns the platform's visible viewport in window-local logical pixels.
    ///
    /// Unlike `viewport_size`, this can shrink or move when the keyboard opens.
    /// During drawing this is a consistent frame snapshot. Outside drawing it
    /// reflects the latest platform sample, not a synchronous geometry query.
    pub fn visual_viewport_bounds(&self) -> Bounds<Pixels> {
        self.viewport_size();
        let shows = self.platform_window.visual_viewport_bounds();
        shows.map(|at| at / self.page_zoom)
    }

    /// Returns a conservative rectangle avoiding platform-known obscured content.
    ///
    /// Intersects the visual viewport with the full layout area inset by system
    /// safe areas and keyboard occlusion. Unknown overlays cannot be excluded.
    pub fn fully_visible_bounds(&self) -> Bounds<Pixels> {
        let insets =
            (self.platform_window.insets().effective()).map(|inset| *inset / self.page_zoom);
        let viewport = self.viewport_size();
        let left = insets.left.max(Pixels::ZERO).min(viewport.width);
        let top = insets.top.max(Pixels::ZERO).min(viewport.height);
        let right = (viewport.width - insets.right.max(Pixels::ZERO)).max(left);
        let bottom = (viewport.height - insets.bottom.max(Pixels::ZERO)).max(top);
        let safe_bounds = Bounds::from_corners(point(left, top), point(right, bottom));
        let mut visible = safe_bounds.intersect(&self.visual_viewport_bounds());
        visible.size.width = visible.size.width.max(Pixels::ZERO);
        visible.size.height = visible.size.height.max(Pixels::ZERO);
        visible
    }

    /// Requests the virtual keyboard for the currently focused text input.
    ///
    /// Call from a user gesture on platforms that require one. The platform may
    /// decline the request; this does not change focus or the layout viewport.
    pub fn request_virtual_keyboard(&self) {
        self.platform_window.show_soft_keyboard();
    }

    /// Requests dismissal of the virtual keyboard without changing GPUI focus.
    pub fn dismiss_virtual_keyboard(&self) {
        self.platform_window.hide_soft_keyboard();
    }

    /// Returns whether this window is focused by the operating system (receiving key events).
    pub fn is_window_active(&self) -> bool {
        self.active.get()
    }

    /// Returns whether this window is considered to be the window
    /// that currently owns the mouse cursor.
    /// On mac, this is equivalent to `is_window_active`.
    pub fn is_window_hovered(&self) -> bool {
        if cfg!(any(
            target_os = "windows",
            target_os = "linux",
            target_os = "freebsd"
        )) {
            self.hovered.get()
        } else {
            self.is_window_active()
        }
    }

    /// Toggle zoom on the window.
    pub fn zoom_window(&self) {
        self.platform_window.zoom();
    }

    /// Opens the native title bar context menu, useful when implementing client side decorations (Wayland and X11)
    pub fn show_window_menu(&self, position: Point<Pixels>) {
        self.platform_window
            .show_window_menu(position * self.page_zoom)
    }

    /// Handle window movement for Linux and macOS.
    /// Tells the compositor to take control of window movement (Wayland and X11)
    ///
    /// Events may not be received during a move operation.
    pub fn start_window_move(&self) {
        self.platform_window.start_window_move()
    }

    /// When using client side decorations, set this to the width of the invisible decorations (Wayland and X11)
    pub fn set_client_inset(&mut self, inset: Pixels) {
        self.client_inset = Some(inset);
        self.platform_window.set_client_inset(inset);
    }

    /// Sets the client-drawn corner radii so platform effects can match the window's shape.
    pub fn set_client_corner_radii(&mut self, radii: Corners<Pixels>) {
        self.platform_window.set_client_corner_radii(radii);
    }

    /// Returns the client_inset value by [`Self::set_client_inset`].
    pub fn client_inset(&self) -> Option<Pixels> {
        self.client_inset
    }

    /// Returns whether the title bar window controls need to be rendered by the application (Wayland and X11)
    pub fn window_decorations(&self) -> Decorations {
        self.platform_window.window_decorations()
    }

    /// Returns whether this window is resizable.
    pub fn is_resizable(&self) -> bool {
        self.is_resizable
    }

    /// Returns whether this window is minimizable.
    pub fn is_minimizable(&self) -> bool {
        self.is_minimizable
    }

    /// Returns the controls supported by the platform.
    pub fn window_controls(&self) -> WindowControls {
        self.platform_window.window_controls()
    }

    /// Updates the window's title at the platform level.
    pub fn set_window_title(&mut self, title: &str) {
        self.platform_window.set_title(title);
        self.a11y.set_window_title(title.to_string());
    }

    /// Sets the position of the macOS traffic light buttons.
    #[cfg(target_os = "macos")]
    pub fn set_traffic_light_position(&self, position: Point<Pixels>) {
        self.platform_window.set_traffic_light_position(position);
    }

    /// Shows or hides the native macOS titlebar, including the traffic light buttons.
    #[cfg(target_os = "macos")]
    pub fn set_native_titlebar_visibility(&self, visible: bool) {
        self.platform_window.set_native_titlebar_visibility(visible);
    }

    /// Sets the application identifier.
    pub fn set_app_id(&mut self, app_id: &str) {
        self.platform_window.set_app_id(app_id);
    }

    /// Sets the window background appearance.
    pub fn set_background_appearance(&self, background_appearance: WindowBackgroundAppearance) {
        self.platform_window
            .set_background_appearance(background_appearance);
    }

    /// Mark the window as dirty at the platform level.
    pub fn set_window_edited(&mut self, edited: bool) {
        self.platform_window.set_edited(edited);
    }

    /// Set the path of the file this window represents.
    /// On macOS, this sets the window's accessibility document property (AXDocument).
    pub fn set_document_path(&self, path: Option<&std::path::Path>) {
        self.platform_window.set_document_path(path);
    }

    /// Returns whether `preview_file` can show a preview in this window.
    pub fn can_preview_files(&self) -> bool {
        self.platform_window.can_preview_files()
    }

    /// Shows the platform's preview of a local file. Does nothing on platforms without one.
    /// Previewing the same file again closes the preview, and so do single-keystroke
    /// bindings for `toggle_action` while the preview has focus.
    /// On macOS, calls made during a key repeat are ignored, so holding the shortcut
    /// doesn't reopen the preview it just closed.
    pub fn preview_file(&self, path: &std::path::Path, toggle_action: &dyn Action) {
        // `Window::bindings_for_action` uses the stack from building the frame, which is
        // empty in an action handler, so look up the focused element's contexts instead.
        let dismiss_keystrokes = self
            .rendered_frame
            .dispatch_tree
            .bindings_for_action(toggle_action, &self.context_stack())
            .into_iter()
            .filter_map(|binding| match binding.keystrokes() {
                [keystroke] => Some(keystroke.clone()),
                _ => None,
            })
            .collect();
        self.platform_window.preview_file(path, dismiss_keystrokes);
    }

    /// Determine the display on which the window is visible.
    pub fn display(&self, cx: &App) -> Option<Rc<dyn PlatformDisplay>> {
        cx.platform
            .displays()
            .into_iter()
            .find(|display| Some(display.id()) == self.display_id)
    }

    /// Show the platform character palette.
    pub fn show_character_palette(&self) {
        self.platform_window.show_character_palette();
    }

    /// The scale factor of the display associated with the window. For example, it could
    /// return 2.0 for a "retina" display, indicating that each logical pixel should actually
    /// be rendered as two pixels on screen.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// How far the window is zoomed, 1 being 100%.
    pub fn page_zoom(&self) -> f32 {
        self.page_zoom
    }

    /// Zooms all the window shows, as a browser zooms a page: a pixel is as much larger, so the window is laid out in as
    /// many fewer of them, which its [`Self::viewport_size`], where the pointer is and what it says of its elements are in.
    /// Its [`Self::scale_factor`] has the zoom in it: text is shaped, and boxes stand on whole pixels, at the size drawn.
    /// What is said of the window on the screen ([`Self::bounds`], [`Self::resize`]) isn't zoomed.
    pub fn set_page_zoom(&mut self, zoom: f32, cx: &mut App) {
        if zoom > 0. && self.page_zoom != zoom {
            self.page_zoom = zoom;
            self.bounds_changed(cx);
        }
    }

    /// Overrides the display scale factor for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_scale_factor(&mut self, scale_factor: f32) {
        if self.scale_factor != scale_factor {
            self.scale_factor = scale_factor;
            self.text_system.set_scale_factor(scale_factor);
            if let Some(layout_engine) = self.layout_engine.as_mut() {
                layout_engine.clear_layout_cache();
            }
            self.refresh_whole();
        }
    }

    /// The size of an em for the base font of the application. Adjusting this value allows the
    /// UI to scale, just like zooming a web page.
    pub fn rem_size(&self) -> Pixels {
        self.rem_size_override_stack
            .last()
            .copied()
            .unwrap_or(self.rem_size)
    }

    /// Sets the size of an em for the base font of the application. Adjusting this value allows the
    /// UI to scale, just like zooming a web page.
    pub fn set_rem_size(&mut self, rem_size: impl Into<Pixels>) {
        self.rem_size = rem_size.into();
    }

    /// Acquire a globally unique identifier for the given ElementId.
    /// Only valid for the duration of the provided closure.
    pub fn with_global_id<R>(
        &mut self,
        element_id: ElementId,
        f: impl FnOnce(&GlobalElementId, &mut Self) -> R,
    ) -> R {
        self.with_id(element_id, |this| {
            let global_id = this.element_id_stack.global_id();

            f(&global_id, this)
        })
    }

    /// Calls the provided closure with the element ID pushed on the stack.
    #[inline]
    pub fn with_id<R>(
        &mut self,
        element_id: impl Into<ElementId>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.element_id_stack.push(element_id.into());
        let result = f(self);
        self.element_id_stack.pop();
        result
    }

    /// Executes the provided function with the specified rem size.
    ///
    /// This method must only be called as part of element drawing.
    // This function is called in a highly recursive manner in editor
    // prepainting, make sure its inlined to reduce the stack burden
    #[inline]
    pub fn with_rem_size<F, R>(&mut self, rem_size: Option<impl Into<Pixels>>, f: F) -> R
    where
        F: FnOnce(&mut Self) -> R,
    {
        self.invalidator.debug_assert_paint_or_prepaint();

        if let Some(rem_size) = rem_size {
            self.rem_size_override_stack.push(rem_size.into());
            let result = f(self);
            self.rem_size_override_stack.pop();
            result
        } else {
            f(self)
        }
    }

    /// The line height associated with the current text style, as its lines are laid out
    /// ([`crate::TextSystem::layout_line_height`]).
    pub fn line_height(&self) -> Pixels {
        self.text_system().layout_line_height(
            &self.text_style(),
            self.rem_size(),
            self.scale_factor(),
        )
    }

    /// Rounds a logical value to the nearest device pixel.
    #[inline]
    pub fn pixel_snap(&self, value: Pixels) -> Pixels {
        px(round_to_device_pixel(value.0, self.scale_factor()) / self.scale_factor())
    }

    /// A length as layout keeps it: in device pixels truncated to 64ths, as Chromium takes a
    /// CSS length to a `LayoutUnit`, and back in logical pixels.
    #[inline]
    pub(crate) fn to_layout_unit(&self, value: Pixels) -> Pixels {
        let scale_factor = self.scale_factor();
        px(to_layout_unit(value.0 * scale_factor) / scale_factor)
    }

    /// f64 variant of [`Self::pixel_snap`].
    #[inline]
    pub fn pixel_snap_f64(&self, value: f64) -> f64 {
        let scale_factor = f64::from(self.scale_factor());
        round_half_toward_zero_f64(value * scale_factor) / scale_factor
    }

    /// Snaps a bounds' origin and size to the nearest device pixel.
    #[inline]
    pub fn pixel_snap_bounds(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        bounds.map(|c| self.pixel_snap(c))
    }

    /// Snaps a point's coordinates to the nearest device pixel.
    #[inline]
    pub fn pixel_snap_point(&self, position: Point<Pixels>) -> Point<Pixels> {
        position.map(|c| self.pixel_snap(c))
    }

    /// Returns the snapped device-space bounds used to paint an underline.
    pub fn underline_bounds(
        &self,
        origin: Point<Pixels>,
        width: Pixels,
        style: &UnderlineStyle,
    ) -> Bounds<ScaledPixels> {
        let scale_factor = self.scale_factor();
        let mut origin = origin.map(|c| ScaledPixels(round_to_device_pixel(c.0, scale_factor)));
        let thickness = self.snap_stroke(style.thickness);
        let height = if style.is_spelling_mark() {
            // The wave's middle is where Chromium was seen to put it at each scale, in a box
            // that has all of the wave, its edges' softness too.
            let stroke = style.thickness.0 * scale_factor;
            let height = stroke * 4. + 2.;
            origin.y.0 += (stroke * 1.5).ceil() + 1.5 - height / 2.;
            ScaledPixels(height)
        } else if style.wavy {
            ScaledPixels(thickness.0 * 3.)
        } else {
            thickness
        };
        Bounds {
            origin,
            size: size(self.snap_stroke(width), height),
        }
    }

    /// Paints an underline excluding absolute device-space horizontal spans.
    pub fn paint_underline_with_exclusions(
        &mut self,
        origin: Point<Pixels>,
        width: Pixels,
        style: &UnderlineStyle,
        exclusions: &[Range<ScaledPixels>],
    ) {
        self.invalidator.debug_assert_paint();
        let underline = self.underline(origin, width, style);
        if exclusions.is_empty() {
            self.insert_underline(underline, style);
            return;
        }

        let bounds = underline.bounds.intersect(&underline.content_mask.bounds);
        if bounds.is_empty() {
            return;
        }

        let mut exclusions = exclusions
            .iter()
            .filter_map(|span| {
                let start = span.start.max(bounds.left());
                let end = span.end.min(bounds.right());
                (start < end).then_some(start..end)
            })
            .collect::<SmallVec<[_; 4]>>();
        if exclusions.is_empty() {
            self.insert_underline(underline, style);
            return;
        }
        exclusions.sort_unstable_by_key(|span| span.start);

        let mut paint_span = |start, end| {
            let content_mask = ContentMask {
                bounds: Bounds::from_corners(
                    point(start, bounds.top()),
                    point(end, bounds.bottom()),
                ),
            };
            self.insert_underline(
                Underline {
                    content_mask,
                    ..underline
                },
                style,
            );
        };
        let mut start = bounds.left();
        for exclusion in exclusions {
            if start < exclusion.start {
                paint_span(start, exclusion.start);
            }
            start = start.max(exclusion.end);
        }
        if start < bounds.right() {
            paint_span(start, bounds.right());
        }
    }

    /// A dashed or dotted underline is the top border of a box as tall as it, so the shader
    /// that breaks up borders breaks it up too.
    fn insert_underline(&mut self, underline: Underline, style: &UnderlineStyle) {
        if style.wavy || style.line == BorderStyle::Solid {
            self.next_frame.scene.insert_primitive(underline);
            return;
        }
        self.next_frame.scene.insert_primitive(Quad {
            order: 0,
            border_style: style.line,
            bounds: underline.bounds,
            content_mask: underline.content_mask,
            background: Hsla::transparent_black().into(),
            border_color: underline.color,
            corner_radii: Corners::default(),
            border_widths: Edges {
                top: underline.thickness,
                ..Default::default()
            },
            rounding: Rounding::default(),
        });
    }

    fn underline(&self, origin: Point<Pixels>, width: Pixels, style: &UnderlineStyle) -> Underline {
        let mark = style.is_spelling_mark();
        Underline {
            order: 0,
            mark: mark.into(),
            bounds: self.underline_bounds(origin, width, style),
            content_mask: self.snapped_content_mask(),
            color: style
                .color
                .unwrap_or_default()
                .opacity(self.painted_opacity),
            // A mark's is its scale, which its wave is as long by.
            thickness: match mark {
                true => ScaledPixels(style.thickness.0 * self.scale_factor()),
                false => self.snap_stroke(style.thickness),
            },
            wavy: style.wavy.into(),
            rounding: Rounding::default(),
        }
    }

    /// Bounds snapped to whole device pixels as Chromium snaps a box it paints, its
    /// background, its border, the clip of its overflow (`ToPixelSnappedRect`,
    /// physical_rect.h): its origin rounded, a half up (`LayoutUnit::Round`), and its far edge
    /// where its size takes it from there (`SnapSizeToPixel(size, location)`, layout_unit.h),
    /// which is its own edge rounded the same way, except that a box more than 4 LayoutUnits
    /// across keeps a pixel.
    #[inline]
    pub(crate) fn snap_bounds(&self, bounds: Bounds<Pixels>) -> Bounds<ScaledPixels> {
        let scale_factor = self.scale_factor();
        let snap_span = |origin: Pixels, length: Pixels| {
            let origin = round_to_layout_unit(origin.0 * scale_factor);
            let length = round_to_layout_unit(length.0 * scale_factor);
            let near = snap_to_pixel(origin);
            let mut far = snap_to_pixel(origin + length).max(near);
            if far == near && length * LAYOUT_UNITS_PER_PIXEL > 4. {
                far = near + 1.;
            }
            (ScaledPixels(near), ScaledPixels(far))
        };
        let (left, right) = snap_span(bounds.origin.x, bounds.size.width);
        let (top, bottom) = snap_span(bounds.origin.y, bounds.size.height);
        Bounds::from_corners(point(left, top), point(right, bottom))
    }

    /// Rounds half-to-zero but clamps any non-zero input up to 1 dp so thin strokes do not disappear.
    #[inline]
    fn snap_stroke(&self, value: Pixels) -> ScaledPixels {
        ScaledPixels(round_stroke_to_device_pixel(value.0, self.scale_factor()))
    }

    /// Floors the near edge and ceils the far edge, producing a strict superset of the raw region.
    #[inline]
    pub(crate) fn cover_bounds(&self, bounds: Bounds<Pixels>) -> Bounds<ScaledPixels> {
        let scale_factor = self.scale_factor();
        let left = floor_to_device_pixel(bounds.left().0, scale_factor);
        let top = floor_to_device_pixel(bounds.top().0, scale_factor);
        // Rounding outward would turn an empty region into a 1px strip at
        // fractional positions, so return a zero size instead. Negative
        // sizes become zero too, because the blurred shadow shader draws a
        // negative-size hole the same as a positive one.
        if bounds.is_empty() {
            return Bounds::new(
                point(ScaledPixels(left), ScaledPixels(top)),
                Size::default(),
            );
        }
        let right = ceil_to_device_pixel(bounds.right().0, scale_factor).max(left);
        let bottom = ceil_to_device_pixel(bounds.bottom().0, scale_factor).max(top);
        Bounds::from_corners(
            point(ScaledPixels(left), ScaledPixels(top)),
            point(ScaledPixels(right), ScaledPixels(bottom)),
        )
    }

    /// The content mask as drawn: snapped as Chromium snaps an overflow clip
    /// (`ToSnappedClipRect`, paint_property_tree_builder.cc), so a box's content is cut where
    /// its background ends; under a paint scale, the whole device pixels it covers.
    #[inline]
    fn snapped_content_mask(&self) -> ContentMask<ScaledPixels> {
        let bounds = self.content_mask().bounds;
        ContentMask {
            bounds: if self.paint_scale.is_identity() || self.paint_scale.zoomed {
                self.snap_bounds(bounds)
            } else {
                self.cover_bounds(bounds)
            },
        }
    }

    /// Call to prevent the default action of an event. Currently only used to prevent
    /// parent elements from becoming focused on mouse down.
    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }

    /// Obtain whether default has been prevented for the event currently being dispatched.
    pub fn default_prevented(&self) -> bool {
        self.default_prevented
    }

    /// Determine whether the given action is available along the dispatch path to the currently
    /// focused element, or is handled by a global action listener.
    pub fn is_action_available(&self, action: &dyn Action, cx: &App) -> bool {
        let node_id =
            self.focus_node_id_in_rendered_frame(self.focused(cx).map(|handle| handle.id));
        self.is_action_available_on_node(action, node_id, cx)
    }

    /// Determine whether the given action is available along the dispatch path to the given
    /// focus_handle, or is handled by a global action listener. Returns false if the focus_handle
    /// was not rendered in the last frame, since actions can't be dispatched to it.
    pub fn is_action_available_in(
        &self,
        action: &dyn Action,
        focus_handle: &FocusHandle,
        cx: &App,
    ) -> bool {
        self.rendered_frame
            .dispatch_tree
            .focusable_node_id(focus_handle.id)
            .is_some_and(|node_id| self.is_action_available_on_node(action, node_id, cx))
    }

    fn is_action_available_on_node(
        &self,
        action: &dyn Action,
        node_id: DispatchNodeId,
        cx: &App,
    ) -> bool {
        self.rendered_frame
            .dispatch_tree
            .is_action_available(action, node_id)
            || cx
                .global_action_listeners
                .contains_key(&action.as_any().type_id())
    }

    /// The position of the mouse relative to the window.
    pub fn mouse_position(&self) -> Point<Pixels> {
        self.asked_focus(crate::kept::Asked::Pointer(self.mouse_position));
        self.mouse_position
    }

    /// Where the pointer is now, relative to the window, as the system says when asked: [`Self::mouse_position`] is where
    /// the window last heard it, and one that lets the pointer through hears none. Nothing is drawn for it.
    pub fn pointer_now(&self) -> Point<Pixels> {
        self.platform_window.mouse_position() / self.page_zoom
    }

    /// Captures the pointer for the given hitbox. While captured, all mouse move and mouse up
    /// events will be routed to listeners that check this hitbox's `is_hovered` status,
    /// regardless of actual hit testing. This enables drag operations that continue
    /// even when the pointer moves outside the element's bounds.
    ///
    /// The capture is automatically released on mouse up.
    pub fn capture_pointer(&mut self, hitbox_id: HitboxId) {
        self.captured_hitbox = Some(hitbox_id);
    }

    /// Releases any active pointer capture.
    pub fn release_pointer(&mut self) {
        self.captured_hitbox = None;
    }

    /// Returns the hitbox that has captured the pointer, if any.
    pub fn captured_hitbox(&self) -> Option<HitboxId> {
        self.captured_hitbox
    }

    /// Captures the current long press for the given entity.
    ///
    /// The capture is released when the gesture ends or is cancelled, or when
    /// a replacement touch begins. A listener must also call
    /// [`Self::prevent_default`] on the started event to claim the gesture.
    pub fn capture_long_press<T: 'static>(&mut self, entity: &Entity<T>) {
        self.long_press_capture = Some(entity.entity_id());
    }

    /// Returns whether the given entity has captured the current long press.
    pub fn has_long_press_capture<T: 'static>(&self, entity: &Entity<T>) -> bool {
        self.long_press_capture == Some(entity.entity_id())
    }

    /// The current state of the keyboard's modifiers
    pub fn modifiers(&self) -> Modifiers {
        self.asked_focus(crate::kept::Asked::Held(self.modifiers));
        self.modifiers
    }

    /// Returns true if the last input event was keyboard-based (key press, tab navigation, etc.)
    /// This is used for focus-visible styling to show focus indicators only for keyboard navigation.
    pub fn last_input_was_keyboard(&self) -> bool {
        self.asked_focus(crate::kept::Asked::Keyboard)
    }

    /// Returns whether what has the focus shows that it does, as `:focus-visible`: a key was pressed since a press last gave
    /// something the focus, or none has yet. A press whose default is prevented, or on what has the focus already, keeps it:
    /// so a menu opened by a press after typing gives the focus back to a button that shows it.
    /// Unlike [`Window::last_input_was_keyboard`], moving the mouse keeps it.
    pub fn focus_is_visible(&self) -> bool {
        self.asked_focus(crate::kept::Asked::Visible)
    }

    /// Returns whether the last input event came from a touch screen.
    pub fn last_input_was_touch(&self) -> bool {
        self.asked_focus(crate::kept::Asked::Touch)
    }

    /// The current state of the keyboard's capslock
    pub fn capslock(&self) -> Capslock {
        self.capslock
    }

    /// Produces a new frame and assigns it to `rendered_frame`. To actually show
    /// the contents of the new [`Scene`], use [`Self::present`].
    ///
    /// A part drawn from the last frame that turns out, once the frame is laid out, to be painted through something else, is
    /// drawn anew in a frame drawn at once in its place; one that turns out to be under the pointer now, or not to be any more,
    /// in the next, as Chromium has `:hover` (`kept.rs`).
    pub fn draw(&mut self, cx: &mut App) -> ArenaClearNeeded {
        crate::executor::shows_what_was_pressed();
        let drawn = self.draw_soundly(cx);
        for view in self.take_lit() {
            self.on_next_frame(move |_, cx| cx.notify(view));
        }
        drawn
    }

    fn draw_soundly(&mut self, cx: &mut App) -> ArenaClearNeeded {
        let _drawing = crate::executor::Drawing::begin();
        #[cfg(any(test, feature = "test-support"))]
        self.keeping.asked_anew.clear();
        let mut drawn = self.draw_frame(cx);
        if !self.tabs_waiting.is_empty() {
            self.defer(cx, |window, cx| window.move_waiting_tabs(cx));
        }
        // What is in a part drawn anew can be painted through something else in turn: seldom more than once.
        for _ in 0..4 {
            let again = self.take_drawn_again();
            let unsound = mem::take(&mut self.keeping.unsound);
            if again.is_empty() && !unsound {
                return drawn;
            }
            drawn.clear(cx);
            #[cfg(any(test, feature = "test-support"))]
            if crate::kept::Phases::said() {
                let asked = self.keeping.asked_anew.iter().map(|at| at.to_string());
                let asked = asked.collect::<Vec<_>>().join(", ");
                let of = if unsound { "whole" } else { "in part" };
                eprintln!("a frame drawn again in its place, {of}, asked at [{asked}]");
            }
            if unsound {
                self.refresh_whole();
            }
            for view in again {
                self.invalidator.dirty_view(view);
            }
            #[cfg(any(test, feature = "test-support"))]
            self.keeping.asked_anew.clear();
            drawn = self.draw_frame(cx);
        }
        #[cfg(any(test, feature = "test-support"))]
        self.say_who_asks_still();
        // Asked for still where no part is open: the next frame is drawn whole, as this one would be.
        if mem::take(&mut self.keeping.unsound) {
            self.refresh_whole();
        }
        // Said still, it moves by itself: the next frame has it.
        for view in self.take_drawn_again() {
            self.on_next_frame(move |_, cx| cx.notify(view));
        }
        drawn
    }

    /// Says who still has the frame drawn in its place, drawn five times already: each of its frames costs five while it does.
    /// Once for each of them, for a test that drives a program to hear.
    #[cfg(any(test, feature = "test-support"))]
    fn say_who_asks_still(&mut self) {
        let asked = mem::take(&mut self.keeping.asked_anew);
        if self.keeping.again.is_empty() && !self.keeping.unsound {
            return;
        }
        for place in asked {
            if !self.keeping.said_anew.contains(&place) {
                self.keeping.said_anew.push(place);
                eprintln!("a frame drawn five times is asked for again at {place}");
            }
        }
    }

    #[profiling::function]
    fn draw_frame(&mut self, cx: &mut App) -> ArenaClearNeeded {
        self.drawing = true;
        self.take_lit();
        let drawn = crate::touched::while_drawing(|| self.draw_frame_now(cx));
        self.drawing = false;
        drawn
    }

    fn draw_frame_now(&mut self, cx: &mut App) -> ArenaClearNeeded {
        self.frame_serial += 1;
        // Drain every draw in profiler builds so a previous frame's
        // first-invalidation timestamp can't be attributed to this one.
        #[cfg(feature = "profiler")]
        let frame_dirty = self.invalidator.take_frame_dirty();
        #[cfg(feature = "profiler")]
        self.window_profiler.begin_draw();

        // Set up the per-App arena for element allocation during this draw.
        // This ensures that multiple test Apps have isolated arenas.
        let arena_scope = ElementArenaScope::enter(&cx.element_arena);
        let mut steps = crate::kept::Steps::begin();

        if self.platform_window.prepare_frame() {
            self.refresh_whole();
        }
        self.invalidate_entities();
        cx.entities.clear_accessed();
        debug_assert!(self.rendered_entity_stack.is_empty());
        self.invalidator.set_dirty(false);
        self.requested_autoscroll = None;
        // The person can have the system show its scrollbars otherwise at any time.
        if let Some((scrollbars, look)) = cx.scrollbars {
            let now = crate::ScrollbarLook::of(&scrollbars, cx);
            if now != look {
                cx.scrollbars = Some((scrollbars, now));
                self.refresh_whole();
            }
        }

        // Restore the previously-used input handler.
        // Place it back into a None slot (left by a previous .take()) so that
        // cached paint_range indices in reuse_paint find the handler at the
        // expected position.
        if let Some(input_handler) = self.platform_window.take_input_handler() {
            if let Some(slot) = self
                .rendered_frame
                .input_handlers
                .iter_mut()
                .rev()
                .find(|h| h.is_none())
            {
                *slot = Some(input_handler);
            } else {
                self.rendered_frame.input_handlers.push(Some(input_handler));
            }
        }
        if !cx.mode.skip_drawing() {
            self.layout_engine
                .as_mut()
                .unwrap()
                .clear_if_scale_factor_changed(self.scale_factor);
            if self.scale_factor != self.last_atlas_scale_factor && self.refreshing {
                let scale_factor = self.scale_factor;
                self.sprite_atlas.remove_where(&mut |key| match key {
                    AtlasKey::Glyph(params) => params.scale_factor != scale_factor,
                    AtlasKey::Svg(_) => true,
                    AtlasKey::Image(_) => false,
                });
                self.sprite_atlas.take_glyphs_invalidated();
                self.glyph_cache.clear();
                self.departures.forget();
                self.last_atlas_scale_factor = scale_factor;
            } else if self.sprite_atlas.take_glyphs_invalidated() {
                self.glyph_cache.clear();
                self.departures.forget();
            }
            self.next_frame.scene.put_together_once =
                self.rendered_frame.scene.was_put_together_again();
            steps.did("made ready");
            self.draw_roots(cx);
            steps.did("its elements");
            #[cfg(feature = "profiler")]
            {
                let viewport_size = self.viewport_size;
                let scale_factor = self.scale_factor();
                self.debug_frame_overlay.paint(
                    &mut self.next_frame.scene,
                    viewport_size,
                    scale_factor,
                );
            }
        }
        self.dirty_views.clear();
        self.keeping.finish(self.viewport_size);
        self.next_frame.window_active = self.active.get();

        // Register requested input handler with the platform window.
        // Use .take() instead of .pop() to preserve Vec length, so that cached
        // paint_range indices remain valid for reuse_paint on the next frame.
        // Search backwards to find the last Some entry, since reuse_paint may
        // have copied None slots from the previous frame. (Fixes #50456)
        let focused_text_input = if let Some(mut input_handler) = self
            .next_frame
            .input_handlers
            .iter_mut()
            .rev()
            .find_map(|h| h.take())
        {
            let accepts_text_input = input_handler.accepts_text_input(self, cx);
            self.platform_window.set_input_handler(input_handler);
            self.focus.filter(|_| accepts_text_input)
        } else {
            None
        };
        self.apply_text_input_configuration(cx);
        let previous = mem::replace(&mut self.focused_text_input, focused_text_input);
        if previous.is_some() != focused_text_input.is_some() {
            self.platform_window
                .text_input_state_changed(if focused_text_input.is_some() {
                    TextInputStateChange::FocusGained
                } else {
                    TextInputStateChange::FocusLost
                });
        }

        steps.did("text input");
        self.layout_engine.as_mut().unwrap().clear();
        self.text_system().finish_frame();
        steps.did("layout and text let go");
        self.next_frame.finish(&mut self.rendered_frame);
        steps.did("the scene in order, and states");
        self.held
            .end_frame(&mut self.next_frame, &mut self.rendered_frame);
        self.keep_tab_place();
        steps.did("held states");

        self.invalidator.set_phase(DrawPhase::Focus);
        let previous_focus_path = self.rendered_frame.focus_path();
        let previous_window_active = self.rendered_frame.window_active;
        mem::swap(&mut self.rendered_frame, &mut self.next_frame);
        self.boxes_are_shown();
        self.scene_animation_interval.set(
            self.rendered_frame
                .scene
                .animation_frame_interval(cx.background_executor().now()),
        );
        self.next_frame.clear();
        self.image_atlas_cache.finish_frame(
            self.sprite_atlas.as_ref(),
            &self.rendered_frame.painted_images,
        );
        steps.did("the last frame let go");
        let current_focus_path = self.rendered_frame.focus_path();
        let current_window_active = self.rendered_frame.window_active;
        let mut focus_before_listeners = self.focus;

        if previous_focus_path != current_focus_path
            || previous_window_active != current_window_active
        {
            if !previous_focus_path.is_empty() && current_focus_path.is_empty() {
                self.focus_lost_path = previous_focus_path.clone();
                self.focus_lost_listeners
                    .clone()
                    .retain(|listener| listener(self, cx));
                self.focus_lost_path = SmallVec::new();
                // The focus-lost fallback (e.g. a workspace refocusing itself) may target
                // an element that isn't part of the element tree, in which case scheduling
                // a redraw below would dispatch focus-lost again, looping forever. Only
                // track focus movement caused by the focus listeners.
                focus_before_listeners = self.focus;
            }

            let event = WindowFocusEvent {
                previous_focus_path: if previous_window_active {
                    previous_focus_path
                } else {
                    Default::default()
                },
                current_focus_path: if current_window_active {
                    current_focus_path
                } else {
                    Default::default()
                },
            };
            self.focus_listeners
                .clone()
                .retain(|listener| listener(&event, self, cx));
        }

        steps.did("the focus told");
        debug_assert!(self.rendered_entity_stack.is_empty());
        self.record_entities_accessed(cx);
        self.reset_cursor_style(cx);
        steps.did("what was read");
        steps.say("drawing");
        self.refreshing = false;
        self.invalidator.set_phase(DrawPhase::None);
        // Focus listeners may move focus (e.g. a dock forwarding focus to its active
        // panel). `Window::focus` suppresses `refresh` while a draw is in progress, so
        // schedule another frame here to render the new focus state and dispatch the
        // resulting focus events.
        let parts = mem::take(&mut self.refresh_parts);
        if mem::take(&mut self.refresh_once_drawn) {
            self.refresh_whole();
        } else if !parts.is_empty() || self.focus != focus_before_listeners {
            for part in parts {
                self.invalidator.dirty_view(part);
            }
            self.invalidator.set_dirty(true);
        }
        self.needs_present.set(true);

        #[cfg(feature = "profiler")]
        {
            self.window_profiler
                .set_refresh_interval(self.refresh_interval(cx));
            let draw_duration = self
                .window_profiler
                .end_draw(frame_dirty.dirty_at, frame_dirty.invalidations);
            self.debug_frame_overlay.record_frame(draw_duration);
        }

        // Exit the scope to obtain the arena-clear token this draw owes; the
        // scope's teardown itself happens in `ElementArenaScope::drop`.
        arena_scope.exit(&cx.element_arena)
    }

    fn record_entities_accessed(&mut self, cx: &mut App) {
        let entities = cx.entities.take_accessed();
        let handle = self.handle;
        cx.record_entities_accessed(
            handle,
            // Try moving window invalidator into the Window
            self.invalidator.clone(),
            &entities,
        );
        cx.entities.restore_accessed(entities);
    }

    fn invalidate_entities(&mut self) {
        let mut views = self.invalidator.take_views();
        for entity in views.drain() {
            self.mark_view_dirty(entity);
            self.keeping.notified.insert(entity);
        }
        self.invalidator.replace_views(views);
    }

    #[profiling::function]
    fn present(&mut self) {
        #[cfg(feature = "profiler")]
        let _foreground_turn = profiler::journal::foreground_turn();
        #[cfg(feature = "profiler")]
        let present_start = Instant::now();
        let asked = Instant::now();
        self.platform_window.draw(&self.rendered_frame.scene);
        self.present_took = asked.elapsed();
        self.present_waited.set(present_waited(
            self.present_took,
            self.display_time.get().map(|display| display.every),
        ));
        self.presses_took();
        #[cfg(feature = "profiler")]
        self.window_profiler.record_present(
            present_start,
            Instant::now(),
            self.active.get(),
            !self.next_frame_callbacks.borrow().is_empty()
                || self.scene_animation_interval.get().is_some(),
            self.scene_animation_interval.get().is_some(),
        );
        self.needs_present.set(false);
        self.presented += 1;
        profiling::finish_frame!();
    }

    /// Presents the most recently drawn frame if it hasn't been presented yet.
    #[cfg(all(test, feature = "profiler"))]
    pub fn present_if_needed(&mut self) {
        if self.needs_present.get() {
            self.present();
        }
    }

    /// Returns a snapshot of the current input-latency histograms.
    #[cfg(feature = "profiler")]
    pub fn input_latency_snapshot(&self) -> profiler::InputLatencySnapshot {
        self.window_profiler.input_latency_snapshot()
    }

    /// Returns a snapshot of the current frame-duration histograms.
    #[cfg(feature = "profiler")]
    pub fn frame_duration_snapshot(&self) -> profiler::FrameDurationSnapshot {
        self.window_profiler.frame_duration_snapshot()
    }

    /// Returns the current mode of the debug frame overlay.
    #[cfg(feature = "profiler")]
    pub fn debug_frame_overlay_mode(&self) -> DebugFrameOverlayMode {
        self.debug_frame_overlay.mode()
    }

    /// Sets the mode of the debug frame overlay and schedules a redraw.
    #[cfg(feature = "profiler")]
    pub fn set_debug_frame_overlay_mode(&mut self, mode: DebugFrameOverlayMode) {
        self.debug_frame_overlay.set_mode(mode);
        self.refresh_whole();
    }

    /// Advances the debug frame overlay through its hidden, frame-time-only,
    /// and detailed modes.
    #[cfg(feature = "profiler")]
    pub fn cycle_debug_frame_overlay_mode(&mut self) {
        self.set_debug_frame_overlay_mode(self.debug_frame_overlay.mode().next());
    }

    /// Clears the debug frame overlay's frame-time statistics, except for the
    /// total frame count, and schedules a redraw.
    #[cfg(feature = "profiler")]
    pub fn reset_debug_frame_overlay_stats(&mut self) {
        self.debug_frame_overlay.reset_stats();
        self.refresh_whole();
    }

    /// Asks who reads the tree now and then while something does: a screen reader started later is given the whole page,
    /// and a tree no one has asked for in a while is let go of, so no frame makes one for a program that asked once.
    fn follow_a11y_reader(&mut self, cx: &mut App) {
        if self.a11y.followed || self.platform_window.a11y_reader().is_none() {
            return;
        }
        self.a11y.followed = true;
        let window = self.handle;
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(A11Y_ASKED_AFTER).await;
                let over = window.update(cx, |_, window, _| {
                    let reader = window.platform_window.a11y_reader();
                    if !window.a11y.is_wanted() || window.a11y.is_forgotten(reader) {
                        window.a11y.let_go();
                        window.platform_window.a11y_let_go();
                        window.a11y.followed = false;
                        // Nothing of the next frame is taken from one that had a tree.
                        window.refresh_whole();
                        return true;
                    }
                    if window.a11y.read_by(reader) {
                        window.refresh_whole();
                    }
                    false
                });
                if over.unwrap_or(true) {
                    return;
                }
            }
        })
        .detach();
    }

    fn draw_roots(&mut self, cx: &mut App) {
        self.invalidator.set_phase(DrawPhase::Prepaint);
        self.tooltip_bounds.take();

        let was_active = self.a11y.is_active();
        self.a11y.sync_active_flag();
        if self.a11y.is_active() && !was_active {
            self.a11y.read_by(self.platform_window.a11y_reader());
        }
        if self.a11y.is_active() {
            self.a11y.begin_frame();
        } else {
            self.a11y.sent(false);
        }
        // A tree not read whole before, or not sent, has nothing to be drawn from; nor has text in other fonts, nor what is
        // drawn further than the view, or no further.
        let fonts = self.text_system.font_generation();
        let read_whole = self.is_read_whole();
        if self.a11y.starts_over()
            || self.rendered_frame.fonts != fonts
            || self.rendered_frame.read_whole != read_whole
        {
            self.refreshing = true;
        }
        self.next_frame.fonts = fonts;
        self.next_frame.read_whole = read_whole;
        if self.refreshing {
            self.measured_rows = false;
        }

        let _inspector_width: Pixels = rems(30.0).to_pixels(self.rem_size());
        let root_size = {
            #[cfg(any(feature = "inspector", debug_assertions))]
            {
                if self.inspector.is_some() {
                    let mut size = self.viewport_size;
                    size.width = (size.width - _inspector_width).max(px(0.0));
                    size
                } else {
                    self.viewport_size
                }
            }
            #[cfg(not(any(feature = "inspector", debug_assertions)))]
            {
                self.viewport_size
            }
        };

        // Layout all root elements. Like the root element on the web, which
        // stretches to fill the viewport unless explicitly sized, window roots
        // fill the window when their size is `auto`.
        let scale_factor = self.scale_factor();
        #[cfg(feature = "profiler")]
        let request_layout_start = Instant::now();
        let mut phases = crate::kept::Phases::begin(self);
        let mut root_element = self.root.as_ref().unwrap().clone().into_any_element();
        let root_layout_id = root_element.request_layout(self, cx);
        #[cfg(feature = "profiler")]
        let prepaint_start = Instant::now();
        phases.next();
        self.layout_engine
            .as_mut()
            .unwrap()
            .stretch_auto_size_to_fill(root_layout_id, root_size, scale_factor);
        self.with_stacking(0, |window| {
            root_element.prepaint_as_root(Point::default(), root_size.into(), window, cx)
        });

        #[cfg(any(feature = "inspector", debug_assertions))]
        let inspector_element = self.prepaint_inspector(_inspector_width, cx);

        self.prepaint_deferred_draws(cx);

        let mut prompt_element = None;
        let mut active_drag_element = None;
        let mut tooltip_element = None;
        if let Some(prompt) = self.prompt.take() {
            let mut element = prompt.view.any_view().into_any_element();
            let prompt_layout_id = element.request_layout(self, cx);
            self.layout_engine
                .as_mut()
                .unwrap()
                .stretch_auto_size_to_fill(prompt_layout_id, root_size, scale_factor);
            element.prepaint_as_root(Point::default(), root_size.into(), self, cx);
            prompt_element = Some(element);
            self.prompt = Some(prompt);
        } else if let Some(active_drag) = cx.active_drag.take() {
            let mut element = active_drag.view.clone().into_any_element();
            let offset = self.mouse_position() - active_drag.cursor_offset;
            // A picture of what is dragged: what is dropped is dropped on what it is over.
            self.with_pointer_events(Some(false), |window| {
                element.prepaint_as_root(offset, AvailableSpace::min_size(), window, cx);
            });
            active_drag_element = Some(element);
            cx.active_drag = Some(active_drag);
        } else {
            tooltip_element = self.prepaint_tooltip(cx);
        }

        let hitboxes = self.next_frame.hitboxes.len();
        self.next_frame.stacked_hitboxes.sort(hitboxes);
        self.mouse_hit_test = self.next_frame.hit_test(self.mouse_position);
        self.passes_what_goes_fast();

        // Now actually paint the elements.
        #[cfg(feature = "profiler")]
        let paint_start = Instant::now();
        self.invalidator.set_phase(DrawPhase::Paint);
        phases.next();
        self.with_stacking(0, |window| root_element.paint(window, cx));

        #[cfg(any(feature = "inspector", debug_assertions))]
        self.paint_inspector(inspector_element, cx);

        let over = self.paint_deferred_draws(cx);

        self.with_stacking(over, |window| {
            if let Some(mut prompt_element) = prompt_element {
                prompt_element.paint(window, cx);
            } else if let Some(mut drag_element) = active_drag_element {
                drag_element.paint(window, cx);
            } else if let Some(mut tooltip_element) = tooltip_element {
                tooltip_element.paint(window, cx);
            }
        });

        #[cfg(any(feature = "inspector", debug_assertions))]
        self.paint_inspector_hitbox(cx);
        phases.end(self);

        #[cfg(feature = "profiler")]
        self.window_profiler
            .record_draw_phases(profiler::DrawPhases {
                request_layout: prepaint_start.duration_since(request_layout_start),
                prepaint: paint_start.duration_since(prepaint_start),
                paint: Instant::now().duration_since(paint_start),
            });

        // a11y may have been activated/deactivated halfway through the frame
        let a11y_active_start_of_frame = self.a11y.is_active();
        self.a11y.sync_active_flag();
        let a11y_active_end_of_frame = self.a11y.is_active();

        self.keeping.unsound |= a11y_active_start_of_frame && self.a11y.needs_the_whole();
        let should_send_a11y_update = a11y_active_start_of_frame
            && a11y_active_end_of_frame
            // A tree that isn't true isn't sent: the frame is drawn whole in its place.
            && !self.keeping.unsound;

        if a11y_active_start_of_frame {
            // Harvest frame metadata for the debug dump while the live window
            // and frame are still in scope.
            let frame_info = crate::window::a11y::debug::FrameDebugInfo {
                viewport_size: self.viewport_size,
                scale_factor: self.scale_factor,
                tab_stop_count: self.next_frame.tab_stops.tab_stop_count(),
            };
            // clear the builder state regardless
            let tree_update = self.a11y.end_frame(frame_info);
            self.a11y.sent(should_send_a11y_update);

            if should_send_a11y_update {
                log::debug!(
                    "Sending a11y tree update: {} nodes",
                    tree_update.nodes.len()
                );
                #[cfg(test)]
                self.a11y.given(&tree_update);
                self.platform_window.a11y_tree_update(tree_update);
            }
        }
    }

    fn prepaint_tooltip(&mut self, cx: &mut App) -> Option<AnyElement> {
        // Use indexing instead of iteration to avoid borrowing self for the duration of the loop.
        for tooltip_request_index in (0..self.next_frame.tooltip_requests.len()).rev() {
            let Some(Some(tooltip_request)) = self
                .next_frame
                .tooltip_requests
                .get(tooltip_request_index)
                .cloned()
            else {
                log::error!("Unexpectedly absent TooltipRequest");
                continue;
            };
            let mut element = tooltip_request.tooltip.view.clone().into_any_element();
            let mouse_position = tooltip_request.tooltip.mouse_position;
            let tooltip_size = element.layout_as_root(AvailableSpace::min_size(), self, cx);

            let mut tooltip_bounds =
                Bounds::new(mouse_position + point(px(1.), px(1.)), tooltip_size);
            let window_bounds = Bounds {
                origin: Point::default(),
                size: self.viewport_size(),
            };

            if tooltip_bounds.right() > window_bounds.right() {
                let new_x = mouse_position.x - tooltip_bounds.size.width - px(1.);
                if new_x >= Pixels::ZERO {
                    tooltip_bounds.origin.x = new_x;
                } else {
                    tooltip_bounds.origin.x = cmp::max(
                        Pixels::ZERO,
                        tooltip_bounds.origin.x - tooltip_bounds.right() - window_bounds.right(),
                    );
                }
            }

            if tooltip_bounds.bottom() > window_bounds.bottom() {
                let new_y = mouse_position.y - tooltip_bounds.size.height - px(1.);
                if new_y >= Pixels::ZERO {
                    tooltip_bounds.origin.y = new_y;
                } else {
                    tooltip_bounds.origin.y = cmp::max(
                        Pixels::ZERO,
                        tooltip_bounds.origin.y - tooltip_bounds.bottom() - window_bounds.bottom(),
                    );
                }
            }

            // It's possible for an element to have an active tooltip while not being painted (e.g.
            // via the `visible_on_hover` method). Since mouse listeners are not active in this
            // case, instead update the tooltip's visibility here.
            let is_visible =
                (tooltip_request.tooltip.check_visible_and_update)(tooltip_bounds, self, cx);
            if !is_visible {
                continue;
            }

            self.with_absolute_element_offset(tooltip_bounds.origin, |window| {
                element.prepaint(window, cx)
            });

            self.tooltip_bounds = Some(TooltipBounds {
                id: tooltip_request.id,
                bounds: tooltip_bounds,
            });
            return Some(element);
        }
        None
    }

    fn prepaint_deferred_draws(&mut self, cx: &mut App) {
        assert!(self.element_id_stack.is_empty());

        // Process deferred draws in multiple rounds to support nesting.
        // Each round processes all current deferred draws, which may push new ones.
        //
        // The draws are processed in place rather than being moved out of
        // `next_frame.deferred_draws`: `prepaint_index` snapshots that vector's
        // length, so any prepaint range recorded during a round (view caches,
        // nested deferred draws) must index the same vector `reuse_prepaint`
        // slices on the next frame. Moving the draws out and re-appending them
        // shifts the indices of nested draws, causing reused subtrees to graft
        // the wrong deferred draws and panic in the dispatch tree.
        let mut round_start = 0;
        let mut depth = 0;
        loop {
            let round_end = self.next_frame.deferred_draws.len();
            if round_start == round_end {
                break;
            }
            // Limit maximum nesting depth to prevent infinite loops.
            assert!(depth < 10, "Exceeded maximum (10) deferred depth");
            depth += 1;

            // Sort this round by priority.
            let mut traversal_order = (round_start..round_end).collect::<SmallVec<[usize; 8]>>();
            traversal_order.sort_by_key(|ix| self.next_frame.deferred_draws[*ix].priority);

            for deferred_draw_ix in traversal_order {
                let (element, parent_node, current_view, rem_size, absolute_offset, prepaint_range) = {
                    let deferred_draw = &mut self.next_frame.deferred_draws[deferred_draw_ix];
                    self.element_id_stack
                        .clone_from(&deferred_draw.element_id_stack);
                    self.text_style_stack
                        .clone_from(&deferred_draw.text_style_stack);
                    (
                        deferred_draw.element.take(),
                        deferred_draw.parent_node,
                        deferred_draw.current_view,
                        deferred_draw.rem_size,
                        deferred_draw.absolute_offset,
                        deferred_draw.prepaint_range.clone(),
                    )
                };
                self.next_frame.dispatch_tree.set_active_node(parent_node);
                self.start_stack(0);

                let prepaint_start = self.prepaint_index();
                if let Some(mut element) = element {
                    let content_mask =
                        self.next_frame.deferred_draws[deferred_draw_ix].content_mask;
                    let part = self.next_frame.deferred_draws[deferred_draw_ix]
                        .part
                        .clone();
                    self.drawing_over(part.as_ref(), cx, |window, cx| {
                        window.with_rendered_view(current_view, |window| {
                            window.with_rem_size(Some(rem_size), |window| {
                                window.with_absolute_element_offset(absolute_offset, |window| {
                                    window.with_content_mask(content_mask, |window| {
                                        element.prepaint(window, cx);
                                    });
                                });
                            });
                        });
                    });
                    self.next_frame.deferred_draws[deferred_draw_ix].element = Some(element);
                } else {
                    self.reuse_prepaint(prepaint_range, cx);
                }
                let prepaint_end = self.prepaint_index();
                self.end_stack();
                self.next_frame.deferred_draws[deferred_draw_ix].prepaint_range =
                    prepaint_start..prepaint_end;
            }

            self.element_id_stack.clear();
            self.text_style_stack.clear();
            round_start = round_end;
        }
    }

    /// Paints what is drawn over the window, and what is left of what was ([`crate::leaving`]), each at its priority. At
    /// which level what is over all of that stacks.
    fn paint_deferred_draws(&mut self, cx: &mut App) -> i32 {
        assert!(self.element_id_stack.is_empty());
        self.begin_leaving();

        // Paint all deferred draws in priority order.
        // Since prepaint has already processed nested deferreds, we just paint them all.
        if self.next_frame.deferred_draws.len() == 0 {
            self.paint_left_behind(None, cx);
            self.go_on_leaving();
            return 0;
        }

        // What leaves copies stacks over them, though they are known only once all of it is painted.
        let leaves_under = self.may_leave_under();
        let mut over = 0;
        let mut painted_to = None;
        let traversal_order = self.deferred_draw_traversal_order();
        let mut deferred_draws = mem::take(&mut self.next_frame.deferred_draws);
        for deferred_draw_ix in traversal_order {
            let deferred_draw = &mut deferred_draws[deferred_draw_ix];
            if painted_to.is_none_or(|painted| painted < deferred_draw.priority) {
                self.paint_left_behind(Some(deferred_draw.priority), cx);
            }
            painted_to = Some(deferred_draw.priority);
            if leaves_under && deferred_draw.priority >= self.least_leaving() {
                over = 1;
            }
            self.element_id_stack
                .clone_from(&deferred_draw.element_id_stack);
            // What is drawn in it later, alone, is painted in these: it would seem to be painted otherwise.
            self.text_style_stack
                .clone_from(&deferred_draw.text_style_stack);
            self.next_frame
                .dispatch_tree
                .set_active_node(deferred_draw.parent_node);

            self.start_stack(over);
            let paint_start = self.paint_index();
            let content_mask = deferred_draw.content_mask;
            if let Some(element) = deferred_draw.element.as_mut() {
                let part = deferred_draw.part.clone();
                self.drawing_over(part.as_ref(), cx, |window, cx| {
                    window.with_rendered_view(deferred_draw.current_view, |window| {
                        window.with_content_mask(content_mask, |window| {
                            window.with_rem_size(Some(deferred_draw.rem_size), |window| {
                                element.paint(window, cx);
                            });
                        })
                    })
                });
            } else {
                let records = deferred_draw.prepaint_range.start.records_index
                    ..deferred_draw.prepaint_range.end.records_index;
                self.reuse_paint(deferred_draw.paint_range.clone(), records, cx);
            }
            let paint_end = self.paint_index();
            self.end_stack();
            deferred_draw.paint_range = paint_start..paint_end;
        }
        self.next_frame.deferred_draws = deferred_draws;
        self.element_id_stack.clear();
        self.text_style_stack.clear();
        self.paint_left_behind(None, cx);
        self.go_on_leaving();
        over
    }

    fn deferred_draw_traversal_order(&mut self) -> SmallVec<[usize; 8]> {
        let deferred_count = self.next_frame.deferred_draws.len();
        let mut sorted_indices = (0..deferred_count).collect::<SmallVec<[_; 8]>>();
        sorted_indices.sort_by_key(|ix| self.next_frame.deferred_draws[*ix].priority);
        sorted_indices
    }

    pub(crate) fn prepaint_index(&self) -> PrepaintStateIndex {
        PrepaintStateIndex {
            hitboxes_index: self.next_frame.hitboxes.len(),
            hitbox_marks_index: self.next_frame.stacked_hitboxes.marks.len(),
            tooltips_index: self.next_frame.tooltip_requests.len(),
            notes_index: self.next_frame.notes.len(),
            deferred_draws_index: self.next_frame.deferred_draws.len(),
            dispatch_tree_index: self.next_frame.dispatch_tree.len(),
            accessed_element_states_index: self.next_frame.accessed_element_states.len(),
            line_layout_index: self.text_system.layout_index(),
            records_index: self.next_frame.records.len(),
            a11y_index: self.a11y.nodes.logged(),
        }
    }

    /// Prepaints `range` of the last frame as it was, but for the records of the parts in it.
    pub(crate) fn copy_prepaint(
        &mut self,
        range: Range<PrepaintStateIndex>,
        copying: &mut crate::kept::Copying,
    ) {
        let scale = self.paint_scale().scale;
        let by = (self.keeping.travel).map_or(Point::default(), |travel| travel.by * scale);
        self.a11y
            .replay(range.start.a11y_index..range.end.a11y_index, self.focus, by);
        let (was, now) = (range.start.hitboxes_index, self.next_frame.hitboxes.len());
        self.next_frame.stacked_hitboxes.marks.extend(
            self.rendered_frame.stacked_hitboxes.marks
                [range.start.hitbox_marks_index..range.end.hitbox_marks_index]
                .iter()
                .map(|(at, mark)| (at - was + now, *mark)),
        );
        let travel = self.keeping.travel;
        let copied = range.start.hitboxes_index..range.end.hitboxes_index;
        // What was drawn where it all showed is from now on past that.
        let loose_of = |hitbox: &Hitbox, place: &HitboxPlace| {
            place.loose.or_else(|| {
                let (was, now) = travel?.starts?;
                Some(match hitbox.content_mask == was {
                    true => now,
                    false => hitbox.content_mask,
                })
            })
        };
        self.next_frame.hitboxes.extend(
            (self.rendered_frame.hitboxes[copied.clone()].iter())
                .zip(&self.rendered_frame.hitbox_places[copied.clone()])
                .map(|(hitbox, place)| match (&travel, loose_of(hitbox, place)) {
                    (Some(travel), Some(loose)) => Hitbox {
                        bounds: hitbox.bounds + travel.by,
                        content_mask: ContentMask {
                            bounds: loose.bounds + travel.by,
                        }
                        .intersect(&travel.cut),
                        ..hitbox.clone()
                    },
                    _ => hitbox.clone(),
                }),
        );
        if let Some(ended) = &self.keeping.ended {
            for hitbox in &mut self.next_frame.hitboxes[now..] {
                hitbox.carried = Carried::without(hitbox.carried.as_ref(), ended);
            }
        }
        (copying.hitboxes).push((range.start.hitboxes_index..range.end.hitboxes_index, now));
        self.next_frame.hitbox_places.extend(
            (self.rendered_frame.hitboxes[copied.clone()].iter())
                .zip(&self.rendered_frame.hitbox_places[copied])
                .map(|(hitbox, place)| HitboxPlace {
                    within: copying.hitbox(place.within),
                    loose: match &travel {
                        Some(travel) => loose_of(hitbox, place).map(|loose| ContentMask {
                            bounds: loose.bounds + travel.by,
                        }),
                        None => place.loose,
                    },
                    ..*place
                }),
        );
        self.next_frame.tooltip_requests.extend(
            self.rendered_frame.tooltip_requests
                [range.start.tooltips_index..range.end.tooltips_index]
                .iter_mut()
                .map(|request| request.take()),
        );
        self.next_frame.accessed_element_states.extend(
            self.rendered_frame.accessed_element_states[range.start.accessed_element_states_index
                ..range.end.accessed_element_states_index]
                .iter()
                .map(|(id, type_id)| (id.clone(), *type_id)),
        );
        self.text_system
            .reuse_layouts(range.start.line_layout_index..range.end.line_layout_index);

        let reused_subtree = self.next_frame.dispatch_tree.reuse_subtree(
            range.start.dispatch_tree_index..range.end.dispatch_tree_index,
            &mut self.rendered_frame.dispatch_tree,
            self.focus,
            &mut copying.open,
        );

        if reused_subtree.contains_focus() {
            self.next_frame.focus = self.focus;
        }
        copying.subtrees.push(reused_subtree);

        self.next_frame.deferred_draws.extend(
            self.rendered_frame.deferred_draws
                [range.start.deferred_draws_index..range.end.deferred_draws_index]
                .iter()
                .map(|deferred_draw| DeferredDraw {
                    current_view: deferred_draw.current_view,
                    parent_node: copying.node(deferred_draw.parent_node),
                    element_id_stack: deferred_draw.element_id_stack.clone(),
                    text_style_stack: deferred_draw.text_style_stack.clone(),
                    content_mask: deferred_draw.content_mask,
                    rem_size: deferred_draw.rem_size,
                    priority: deferred_draw.priority,
                    element: None,
                    absolute_offset: deferred_draw.absolute_offset,
                    prepaint_range: deferred_draw.prepaint_range.clone(),
                    paint_range: deferred_draw.paint_range.clone(),
                    part: deferred_draw.part.clone(),
                }),
        );
    }

    /// The layout nodes asked for so far this frame: a place among them, for [`Self::layout_claims_from`].
    pub(crate) fn layout_claims(&self) -> usize {
        (self.layout_engine.as_ref()).map_or(0, |engine| engine.claims.len())
    }

    /// Takes the layout nodes asked for since `from`, which are no concern of what is around what asked for them.
    pub(crate) fn take_layout_claims(&mut self, from: usize) -> Rc<[crate::kept::LayoutClaim]> {
        (self.layout_engine.as_mut()).map_or_else(
            || Rc::from([]),
            |engine| engine.claims.drain(from..).collect(),
        )
    }

    /// Lays out `now` where `was`, kept this frame, was laid out, with what it was.
    pub(crate) fn lay_out_in_place(
        &mut self,
        was: LayoutId,
        now: LayoutId,
        stood: Option<crate::taffy::Stood>,
        input: Option<taffy::LayoutInput>,
        cx: &mut App,
    ) -> Option<[f32; 2]> {
        let mut engine = self.layout_engine.take()?;
        let takes = engine.lay_out_in_place(was, now, stood, input, self, cx);
        self.layout_engine = Some(engine);
        takes
    }

    /// How opaque what is drawn now is, as it is laid out and as it is painted.
    pub(crate) fn opacities(&self) -> (f32, f32) {
        (self.element_opacity, self.painted_opacity)
    }

    /// Has what is drawn from now on be so opaque; how opaque it was.
    pub(crate) fn set_opacities(&mut self, (element, painted): (f32, f32)) -> (f32, f32) {
        (
            mem::replace(&mut self.element_opacity, element),
            mem::replace(&mut self.painted_opacity, painted),
        )
    }

    /// How the glyphs and SVGs painted now are rotated.
    pub(crate) fn rotation(&self) -> TransformationMatrix {
        self.sprite_rotation
    }

    pub(crate) fn set_rotation(&mut self, rotation: TransformationMatrix) -> TransformationMatrix {
        mem::replace(&mut self.sprite_rotation, rotation)
    }

    pub(crate) fn paint_index(&self) -> PaintIndex {
        PaintIndex {
            scene_index: self.next_frame.scene.len(),
            #[cfg(any(test, feature = "test-support"))]
            debug_bounds_index: self.next_frame.debug_bounds_records.len(),
            mouse_listeners_index: self.next_frame.mouse_listeners.len(),
            input_handlers_index: self.next_frame.input_handlers.len(),
            cursor_styles_index: self.next_frame.cursor_styles.len(),
            accessed_element_states_index: self.next_frame.accessed_element_states.len(),
            tab_handle_index: self.next_frame.tab_stops.paint_index(),
            line_layout_index: self.text_system.layout_index(),
            painted_images_index: self.next_frame.painted_images.len(),
            window_controls_index: self.next_frame.window_control_hitboxes.len(),
            a11y_actions_index: self.a11y.actions_logged(),
        }
    }

    /// Paints again what the last frame painted in `range`: whether that is all of it.
    pub(crate) fn copy_paint(&mut self, range: Range<PaintIndex>) -> bool {
        let began = self.paint_index();
        self.a11y
            .replay_actions(range.start.a11y_actions_index..range.end.a11y_actions_index);
        self.next_frame.window_control_hitboxes.extend(
            self.rendered_frame.window_control_hitboxes
                [range.start.window_controls_index..range.end.window_controls_index]
                .iter()
                .cloned(),
        );
        // Cached elements still exist in the frame even when their paint methods don't run.
        #[cfg(any(test, feature = "test-support"))]
        for (selector, bounds) in &self.rendered_frame.debug_bounds_records
            [range.start.debug_bounds_index..range.end.debug_bounds_index]
        {
            let by = (self.keeping.travel).map_or(Point::default(), |travel| travel.by);
            self.next_frame
                .record_debug_bounds(selector.clone(), *bounds + by);
        }
        self.next_frame.cursor_styles.extend(
            self.rendered_frame.cursor_styles
                [range.start.cursor_styles_index..range.end.cursor_styles_index]
                .iter()
                .cloned(),
        );
        self.next_frame.input_handlers.extend(
            self.rendered_frame.input_handlers
                [range.start.input_handlers_index..range.end.input_handlers_index]
                .iter_mut()
                .map(|handler| handler.take()),
        );
        self.next_frame.mouse_listeners.extend(
            self.rendered_frame.mouse_listeners
                [range.start.mouse_listeners_index..range.end.mouse_listeners_index]
                .iter_mut()
                .map(|listener| listener.take()),
        );
        self.next_frame.accessed_element_states.extend(
            self.rendered_frame.accessed_element_states[range.start.accessed_element_states_index
                ..range.end.accessed_element_states_index]
                .iter()
                .map(|(id, type_id)| (id.clone(), *type_id)),
        );
        self.next_frame.tab_stops.replay(
            &self.rendered_frame.tab_stops.insertion_history
                [range.start.tab_handle_index..range.end.tab_handle_index],
            (self.keeping.travel).map_or(Point::default(), |travel| travel.by),
        );

        self.text_system
            .reuse_layouts(range.start.line_layout_index..range.end.line_layout_index);
        let painted = range.start.scene_index..range.end.scene_index;
        match self.keeping.travel {
            Some(travel) => self.next_frame.scene.replay_moved(
                painted,
                &self.rendered_frame.scene,
                travel.drawn,
                travel.shows,
            ),
            None => (self.next_frame.scene).replay(painted, &self.rendered_frame.scene),
        }
        self.next_frame.painted_images.extend_from_slice(
            &self.rendered_frame.painted_images
                [range.start.painted_images_index..range.end.painted_images_index],
        );
        range.end.moved(&range.start, &began) == self.paint_index()
    }

    /// Push a text style onto the stack, and call a function with that style active.
    /// Use [`Window::text_style`] to get the current, combined text style. This method
    /// should only be called as part of element drawing.
    pub fn with_text_style<F, R>(&mut self, style: Option<TextStyleRefinement>, f: F) -> R
    where
        F: FnOnce(&mut Self) -> R,
    {
        self.invalidator.debug_assert_paint_or_prepaint();
        if let Some(mut style) = style {
            // CSS computes an em letter-spacing at the element that sets it, and what inherits
            // it gets the length.
            if let Some(LetterSpacing::Em(em)) = style.letter_spacing {
                let font_size = style
                    .font_size
                    .unwrap_or_else(|| self.text_style().font_size)
                    .to_pixels(self.rem_size());
                style.letter_spacing = Some(LetterSpacing::Px(font_size * em));
            }
            self.text_style_stack.push(style);
            let result = f(self);
            self.text_style_stack.pop();
            result
        } else {
            f(self)
        }
    }

    /// Updates the cursor style at the platform level. This method should only be called
    /// during the paint phase of element drawing.
    pub fn set_cursor_style(&mut self, style: CursorStyle, hitbox: &Hitbox) {
        self.invalidator.debug_assert_paint();
        self.next_frame.cursor_styles.push(CursorStyleRequest {
            hitbox_id: Some(hitbox.id),
            style,
        });
    }

    /// Updates the cursor style for the entire window at the platform level. A cursor
    /// style using this method will have precedence over any cursor style set using
    /// `set_cursor_style`. This method should only be called during the paint
    /// phase of element drawing.
    pub fn set_window_cursor_style(&mut self, style: CursorStyle) {
        self.invalidator.debug_assert_paint();
        self.next_frame.cursor_styles.push(CursorStyleRequest {
            hitbox_id: None,
            style,
        })
    }

    /// Sets a tooltip to be rendered for the upcoming frame. This method should only be called
    /// during the paint phase of element drawing.
    pub fn set_tooltip(&mut self, tooltip: AnyTooltip) -> TooltipId {
        self.invalidator.debug_assert_prepaint();
        let id = TooltipId(post_inc(&mut self.next_tooltip_id.0));
        self.next_frame
            .tooltip_requests
            .push(Some(TooltipRequest { id, tooltip }));
        id
    }

    /// Invoke the given function with the given content mask after intersecting it
    /// with the current mask. This method should only be called during element drawing.
    // This function is called in a highly recursive manner in editor
    // prepainting, make sure its inlined to reduce the stack burden
    #[inline]
    pub fn with_content_mask<R>(
        &mut self,
        mask: Option<ContentMask<Pixels>>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_paint_or_prepaint();
        if let Some(mut mask) = mask {
            // While painting, masks are kept where they're drawn, so a clip inside a scaled
            // element shrinks with it. Prepaint keeps them in element space, where elements
            // cull their children and hitboxes are tested.
            if !self.paint_scale.is_identity() && self.invalidator.is_painting() {
                mask.bounds = self.drawn_scale().map_bounds(mask.bounds);
            }
            let mask = mask.intersect(&self.content_mask());
            self.content_mask_stack.push(mask);
            let result = f(self);
            self.content_mask_stack.pop();
            result
        } else {
            f(self)
        }
    }

    /// [`Self::with_content_mask`], with `radii` round corners: what `f` paints is cut to them too, as CSS's
    /// `overflow: hidden` cuts it under a `border-radius`, one box inside another by both where they share a corner.
    /// The pointer is still tested against the rectangle, and a native view isn't cut round.
    pub fn with_rounded_mask<R>(
        &mut self,
        mask: Option<ContentMask<Pixels>>,
        radii: Corners<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let Some(bounds) = mask
            .map(|mask| mask.bounds)
            .filter(|_| radii.max() > Pixels::ZERO)
        else {
            return self.with_content_mask(mask, f);
        };
        self.with_content_mask(mask, |window| {
            let around = window.rounded_mask.replace((bounds, radii));
            let clip = window.next_frame.scene.clip;
            if window.invalidator.is_painting() {
                let rounding = window.device_rounding(bounds, radii);
                let depth = window.next_frame.scene.loop_depth();
                window.next_frame.scene.clip = Some(RoundedClip {
                    rounding: match &clip {
                        Some(outer) if outer.depth == depth => rounding.within(&outer.rounding),
                        _ => rounding,
                    },
                    depth,
                });
            }
            let result = f(window);
            window.next_frame.scene.clip = clip;
            window.rounded_mask = around;
            result
        })
    }

    /// A box's round corners where they are drawn, its edges where its content mask's are.
    fn device_rounding(&self, bounds: Bounds<Pixels>, radii: Corners<Pixels>) -> Rounding {
        let scale = self.painted_scale_factor();
        let rounding = Rounding {
            bounds: match self.paint_scale.is_identity() {
                true => self.snap_bounds(bounds),
                false => self.painted_bounds(bounds),
            },
            corner_radii: radii.map(|radius| ScaledPixels(f32::from(*radius) * scale)),
        };
        match &self.next_frame.scene.turn {
            Some(turn) => rounding.turned(turn),
            None => rounding,
        }
    }

    /// The scale what's painted now is drawn at (see [`PaintScale`]).
    pub fn paint_scale(&self) -> PaintScale {
        self.paint_scale
    }

    /// Scales what `f` paints by `scale` about `origin` (in the current element space), as CSS's
    /// `transform: scale()` does: bounds, corner radii, border widths, shadows, glyphs (drawn at
    /// the scaled size), images and SVGs. Call it around both an element's prepaint and its
    /// paint: hitboxes inserted in prepaint remember it, so the pointer is tested where things
    /// are drawn.
    pub fn with_paint_scale<R>(
        &mut self,
        scale: f32,
        origin: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = self.paint_scale;
        self.paint_scale = previous.then(PaintScale::about(scale, origin));
        let result = f(self);
        self.paint_scale = previous;
        result
    }

    /// Draws what `f` scales or moves as it is painted ([`Self::with_paint_scale`]) from the whole device pixel
    /// nearest `corner`, the top left of the box that is, as Chromium puts an element with a `transform` on one
    /// before it transforms it (`PaintPropertyTreeBuilder`'s paint offset translation). Where the box is, and
    /// where it is pressed, stay as [`Self::paint_scale`] says; within one already scaled nothing changes.
    pub fn with_paint_corner<R>(
        &mut self,
        corner: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = (self.paint_shift, std::mem::take(&mut self.paint_on_pixel));
        if self.paint_scale.is_identity() {
            let scale_factor = self.scale_factor();
            let whole = corner.map(|c| {
                px(snap_to_pixel(round_to_layout_unit(c.0 * scale_factor)) / scale_factor)
            });
            self.paint_shift = Some(whole - corner);
        }
        let result = f(self);
        (self.paint_shift, self.paint_on_pixel) = previous;
        result
    }

    /// As [`Self::with_paint_corner`], where nothing scales it or moves it by part of a pixel, too: each box in what `f`
    /// paints is as wide wherever `corner` is, as Chromium draws what is under `will-change: transform`.
    pub fn with_paint_on_pixel<R>(
        &mut self,
        corner: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.with_paint_corner(corner, |window| {
            window.paint_on_pixel = window.paint_shift.is_some();
            f(window)
        })
    }

    /// Puts what `f` paints on whole pixels from `corner`, the top left of a box within what is scaled, wherever that is: as
    /// Chromium draws what a `transform` moves and scales, whose boxes are put on pixels before either. So they stand to one
    /// another, and to their words, as they did when it is moved. Where nothing is scaled, nothing changes. Said as
    /// what it holds is prepainted as well as painted, for a part drawn there by itself to go by it.
    pub fn with_paint_from<R>(
        &mut self,
        corner: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = self.paint_from.replace(corner);
        let result = f(self);
        self.paint_from = previous;
        result
    }

    /// How what is painted now is moved to be put on whole pixels, and back from there.
    pub(crate) fn snapped_by(&self) -> Point<Pixels> {
        match self.paint_from {
            Some(from) if !self.paint_scale.is_identity() && !self.paint_scale.zoomed => {
                Point::default() - from
            }
            _ => self.painted_shift(),
        }
    }

    /// The shift what is scaled is drawn from, and whether it is where nothing scales it, for a part painted by itself.
    pub(crate) fn paint_shifts(&self) -> (Option<Point<Pixels>>, bool) {
        (self.paint_shift, self.paint_on_pixel)
    }

    pub(crate) fn set_paint_shifts(
        &mut self,
        shifts: (Option<Point<Pixels>>, bool),
    ) -> (Option<Point<Pixels>>, bool) {
        let before = self.paint_shifts();
        (self.paint_shift, self.paint_on_pixel) = shifts;
        before
    }

    /// Draws what `f` paints as under CSS's `zoom`, which lays its boxes out at the size they are drawn: none is put
    /// on a whole pixel before it is scaled, whatever is transformed round it, and each is where it is drawn, its
    /// borders whole too, but in what a transform draws.
    pub fn with_paint_zoom<R>(
        &mut self,
        zoom: f32,
        origin: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let shift = self.painted_shift();
        let on_pixel = std::mem::take(&mut self.paint_on_pixel);
        let (previous, scale) = (self.paint_shift.take(), self.paint_scale);
        self.paint_scale.offset += shift;
        self.paint_scale = self.paint_scale.then(PaintScale {
            zoomed: true,
            ..PaintScale::about(zoom, origin)
        });
        let result = f(self);
        (self.paint_shift, self.paint_scale) = (previous, scale);
        self.paint_on_pixel = on_pixel;
        result
    }

    /// Turns what `f` paints a quarter turn clockwise about `pivot` (in the current element
    /// space), so what would read rightwards reads downwards, as a line of CSS's
    /// `writing-mode: vertical-rl` is its horizontal line turned: boxes with their corners,
    /// borders and shadows, glyphs and SVGs, and underlines, each a bar. An emoji and an image
    /// keep their own way up in their turned box, and paths aren't turned, but clipped as they show. About a pivot at a
    /// whole device pixel each pixel of a glyph lands on a pixel, as Skia's turned glyphs do.
    ///
    /// Call it around an element's paint alone. Hitboxes aren't turned, so what is turned
    /// should hear no pointer: prepaint it where its hitboxes can't be hit. A line kept for a
    /// test ([`Self::keep_painted_text`]) has the box it was drawn in, turned.
    pub fn with_paint_turn<R>(
        &mut self,
        pivot: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_paint();
        // Under a scale set outside it, the turn is about where the scale draws the pivot.
        let pivot = self.drawn_scale().map_point(pivot);
        let turn = TransformationMatrix::quarter_turn(pivot.scale(self.scale_factor()));
        let outer = self.next_frame.scene.turn;
        self.next_frame.scene.turn = Some(outer.map_or(turn, |outer| outer.compose(turn)));
        // Clips set inside are where their elements are before the turn: so is the one around
        // them, turned back.
        let mask = self.content_mask().bounds;
        let unturned = Bounds::from_corners(
            point(
                pivot.x - pivot.y + mask.top(),
                pivot.y + pivot.x - mask.right(),
            ),
            point(
                pivot.x - pivot.y + mask.bottom(),
                pivot.y + pivot.x - mask.left(),
            ),
        );
        self.content_mask_stack
            .push(ContentMask { bounds: unturned });
        #[cfg(any(test, feature = "test-support"))]
        let kept = self.painted_text.as_ref().map(Vec::len);
        let result = f(self);
        self.content_mask_stack.pop();
        self.next_frame.scene.turn = outer;
        #[cfg(any(test, feature = "test-support"))]
        if let (Some(kept), Some(painted)) = (kept, self.painted_text.as_mut()) {
            let turned = |bounds: Bounds<Pixels>| {
                Bounds::from_corners(
                    point(
                        pivot.x + pivot.y - bounds.bottom(),
                        pivot.y - pivot.x + bounds.left(),
                    ),
                    point(
                        pivot.x + pivot.y - bounds.top(),
                        pivot.y - pivot.x + bounds.right(),
                    ),
                )
            };
            for line in painted.iter_mut().skip(kept) {
                line.bounds = turned(line.paint_scale.map_bounds(line.bounds));
                line.content_mask = turned(line.content_mask);
                line.paint_scale = PaintScale::default();
                line.turns = (line.turns + 1) % 4;
            }
        }
        result
    }

    /// Fades what `f` paints along `bounds` (in the current element space), down it or across it, as CSS's
    /// `mask-image: linear-gradient()` does: `stops` are shares of that side, in order, each with how opaque what is
    /// painted there is. All of it fades as one, but in a layer or a loop: there each thing painted fades on its own, so
    /// where two overlap in a part half faded, the lower shows through the upper. A sprite [`Self::paint_svg`]'s animations move isn't faded as it moves.
    pub fn with_paint_fade<R>(
        &mut self,
        bounds: Bounds<Pixels>,
        down: bool,
        stops: impl IntoIterator<Item = (f32, f32)>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_paint();
        let drawn = self
            .drawn_scale()
            .map_bounds(bounds)
            .scale(self.scale_factor());
        let (start, length) = match down {
            true => (drawn.origin.y.0, drawn.size.height.0),
            false => (drawn.origin.x.0, drawn.size.width.0),
        };
        let stops = stops
            .into_iter()
            .map(|(share, opacity)| (start + length * share, opacity))
            .collect();
        let scene = &mut self.next_frame.scene;
        let depth = scene.loop_depth();
        let fade = Fade { down, stops, depth };
        let grouped = scene.takes_groups();
        match grouped {
            true => scene.start_group(1., Some(fade)),
            false => scene.fades.push(fade),
        }
        let result = f(self);
        let scene = &mut self.next_frame.scene;
        match grouped {
            true => scene.end_group(),
            false => {
                scene.fades.pop();
            }
        }
        result
    }

    /// Paints what `f` does as CSS's `filter: saturate()` has it: `saturation` of its colour left, 1 all of it and 0 none,
    /// as `grayscale(1)`. One in another multiplies. What a blur behind a box shows keeps its colour.
    pub fn with_paint_saturation<R>(
        &mut self,
        saturation: f32,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_paint();
        let outer = self.next_frame.scene.drained;
        self.next_frame.scene.drained = 1. - (1. - outer) * saturation.clamp(0., 1.);
        let result = f(self);
        self.next_frame.scene.drained = outer;
        result
    }

    /// Fills the glyphs and underlines `f` paints with a gradient across `bounds` (in the current element space), as
    /// CSS's `background-clip: text` does: `stops` are shares of its width, in order, each with its colour, which
    /// may be outside it. A colour runs to the next with its alpha multiplied in. What a glyph's own colour hides
    /// stays hidden, so text that is `transparent` for its background to show is painted opaque.
    pub fn with_paint_ink<R>(
        &mut self,
        bounds: Bounds<Pixels>,
        stops: impl IntoIterator<Item = (f32, Hsla)>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_paint();
        let drawn = self
            .drawn_scale()
            .map_bounds(bounds)
            .scale(self.scale_factor());
        let stops = stops
            .into_iter()
            .map(|(share, color)| {
                let Rgba { r, g, b, a } = color.into();
                let place = drawn.origin.x.0 + drawn.size.width.0 * share;
                (place, [r * a, g * a, b * a, a])
            })
            .collect();
        #[cfg(any(test, feature = "test-support"))]
        let kept = self.painted_text.as_ref().map_or(0, Vec::len);
        let outer = self.next_frame.scene.ink.replace(Ink { stops });
        let result = f(self);
        self.next_frame.scene.ink = outer;
        // Kept for a test as a browser says it: the text itself is transparent, its background showing through.
        #[cfg(any(test, feature = "test-support"))]
        for line in self.painted_text.iter_mut().flatten().skip(kept) {
            line.color = transparent_black();
        }
        result
    }

    /// Rotates the glyphs and SVGs `f` paints by `angle`, clockwise about `pivot` (in the current element space), as
    /// CSS's `transform: rotate()` does by any angle: an icon as it turns. A box has no such turn, nor an image or a
    /// path: turned by quarters ([`Self::with_paint_turn`]), they are drawn at the nearest.
    ///
    /// Call it around an element's paint alone: hitboxes aren't rotated.
    pub fn with_paint_rotation<R>(
        &mut self,
        angle: Radians,
        pivot: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.with_sprites_about(pivot, |matrix| matrix.rotate(angle), f)
    }

    /// Leans the glyphs and SVGs `f` paints by `angle` about `pivot` (in the current element space), what is over it to
    /// the right for a negative one, as CSS's `transform: skewX()` does. A box stays upright.
    ///
    /// Call it around an element's paint alone, as [`Self::with_paint_rotation`].
    pub fn with_paint_skew<R>(
        &mut self,
        angle: Radians,
        pivot: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.with_sprites_about(pivot, |matrix| matrix.skew_x(angle), f)
    }

    fn with_sprites_about<R>(
        &mut self,
        pivot: Point<Pixels>,
        turn: impl FnOnce(TransformationMatrix) -> TransformationMatrix,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_paint();
        let pivot = self
            .drawn_scale()
            .map_point(pivot)
            .scale(self.scale_factor());
        let about = turn(TransformationMatrix::unit().translate(pivot))
            .translate(point(-pivot.x, -pivot.y));
        let outer = self.sprite_rotation;
        self.sprite_rotation = outer.compose(about);
        let result = f(self);
        self.sprite_rotation = outer;
        result
    }

    /// Where a box painted at `bounds` now is drawn, in device pixels: between them where a scale puts it there.
    pub fn drawn_bounds(&self, bounds: Bounds<Pixels>) -> Bounds<ScaledPixels> {
        self.painted_bounds(bounds)
    }

    /// Paints `f` where it says in the window, whatever scale is around it ([`Self::with_paint_scale`]): for what is
    /// drawn by its [`Self::drawn_bounds`] already.
    pub fn without_paint_scale<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let scaled = std::mem::take(&mut self.paint_scale);
        let result = f(self);
        self.paint_scale = scaled;
        result
    }

    /// Bounds as they're drawn, in device pixels: snapped to them as Chromium snaps a box it
    /// paints ([`Self::snap_bounds`]), and, where they're scaled, then drawn where the scale
    /// puts them, edges antialiased, as Chromium draws a transformed layer.
    #[inline]
    fn painted_bounds(&self, bounds: Bounds<Pixels>) -> Bounds<ScaledPixels> {
        if self.paint_scale.is_identity() {
            // Put on a pixel, it is snapped from there.
            self.snap_bounds(Bounds::new(
                bounds.origin + self.painted_shift(),
                bounds.size,
            ))
        } else {
            let whole = 1. / self.scale_factor();
            if self.paint_scale.zoomed {
                return self.snap_bounds(self.paint_scale.map_bounds(bounds));
            }
            if self.paint_shift.is_none() && self.paint_from.is_none() {
                return (self.paint_scale.map_bounds(bounds)).scale(self.scale_factor());
            }
            let shift = self.snapped_by();
            let shifted = Bounds::new(bounds.origin + shift, bounds.size);
            let snapped = self.snap_bounds(shifted).map(|length| px(length.0 * whole));
            let snapped = Bounds::new(snapped.origin - shift, snapped.size);
            self.drawn_scale()
                .map_bounds(snapped)
                .scale(self.scale_factor())
        }
    }

    /// Whether what is painted is drawn where it is laid out, neither scaled nor put on a pixel.
    fn paints_in_place(&self) -> bool {
        self.paint_scale.is_identity() && !self.paint_on_pixel
    }

    /// How far what is painted now is put from where it is laid out, for the corner of what is scaled round it to be on
    /// a whole pixel ([`Self::with_paint_corner`]): what is rounded to a pixel is rounded from there.
    pub(crate) fn painted_shift(&self) -> Point<Pixels> {
        match self.paints_in_place() {
            true => Point::default(),
            false => self.paint_shift.unwrap_or_default(),
        }
    }

    /// The scale as what is painted is drawn by it: its [`Self::paint_scale`], from the whole
    /// pixel its corner is put on.
    #[inline]
    pub(crate) fn drawn_scale(&self) -> PaintScale {
        match self.paints_in_place() {
            true => self.paint_scale,
            false => PaintScale {
                offset: self.paint_scale.offset + self.painted_shift(),
                ..self.paint_scale
            },
        }
    }

    /// A border's width as drawn: whole device pixels, rounded down and at least one, as
    /// Chromium computes it (`StyleBuilderConverter::ClampLineWidth`), unless scaled.
    #[inline]
    fn painted_border_width(&self, width: Pixels) -> ScaledPixels {
        if self.paint_scale.is_identity() {
            ScaledPixels(border_width_to_device_pixel(width.0, self.scale_factor()))
        } else if self.paint_scale.zoomed {
            let width = width.0 * self.paint_scale.scale;
            ScaledPixels(border_width_to_device_pixel(width, self.scale_factor()))
        } else {
            ScaledPixels(width.0 * self.paint_scale.scale * self.scale_factor())
        }
    }

    /// A shadow's shape as drawn, in device pixels: the box snapped as its background is,
    /// then moved by the shadow's offset and grown by its spread, unsnapped, as Chromium
    /// draws one (`BoxPainterBase::PaintNormalBoxShadow` from `PixelSnappedContouredBorder`).
    #[inline]
    fn painted_shadow_shape(
        &self,
        bounds: Bounds<Pixels>,
        offset: Point<Pixels>,
        spread: Pixels,
    ) -> Bounds<ScaledPixels> {
        let scale_factor = self.painted_scale_factor();
        let shape = self.painted_bounds(bounds);
        let shape = Bounds {
            origin: shape.origin + offset.map(|c| ScaledPixels(c.0 * scale_factor)),
            size: shape.size,
        }
        .dilate(ScaledPixels(spread.0 * scale_factor));
        // Spread away, a shape is an empty point, on the pixel grid.
        if shape.size.width <= ScaledPixels(0.) || shape.size.height <= ScaledPixels(0.) {
            Bounds::new(
                shape.center().map(|c| ScaledPixels(c.0.floor())),
                Size::default(),
            )
        } else {
            shape
        }
    }

    /// The size a glyph is rasterized at under the paint scale. Scaled, it's held to quarters of
    /// a pixel, so an animated scale reuses a few sizes' glyphs from the atlas rather than adding
    /// every frame's: a quarter of a pixel is under 2% of the smallest text the kit sets.
    #[inline]
    fn painted_font_size(&self, font_size: Pixels) -> Pixels {
        if self.paint_scale.scale == 1. {
            font_size
        } else {
            px((font_size.0 * self.paint_scale.scale * 4.).round() / 4.)
        }
    }

    /// The device scale times the paint scale: what a length in element space is multiplied by.
    #[inline]
    fn painted_scale_factor(&self) -> f32 {
        self.scale_factor() * self.paint_scale.scale
    }

    /// Updates the global element offset relative to the current offset, by whole device pixels: what
    /// scrolls is moved by them, as Chromium moves it. This is used to implement scrolling. This
    /// method should only be called during the prepaint phase of element drawing.
    pub fn with_element_offset<R>(
        &mut self,
        offset: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_prepaint();

        if offset.is_zero() {
            return f(self);
        };

        let abs_offset = self.element_offset() + self.pixel_snap_point(offset);
        self.with_absolute_element_offset(abs_offset, f)
    }

    /// Updates the global element offset based on the given offset. This is used to implement
    /// drag handles and other manual painting of elements. This method should only be called during
    /// the prepaint phase of element drawing.
    pub fn with_absolute_element_offset<R>(
        &mut self,
        offset: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_prepaint();
        self.element_offset_stack.push(offset);
        let result = f(self);
        self.element_offset_stack.pop();
        result
    }

    pub(crate) fn with_element_opacity<R>(
        &mut self,
        opacity: Option<f32>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_paint_or_prepaint();

        #[cfg(any(test, feature = "test-support"))]
        if let Some(probe @ None) = self.opacity_probe.as_mut() {
            *probe = Some(self.element_opacity * opacity.unwrap_or(1.));
        }

        let Some(opacity) = opacity else {
            return f(self);
        };

        let previous = (self.element_opacity, self.painted_opacity);
        self.element_opacity *= opacity;
        // It fades as one where the scene can have it so; else, and where none of it shows, each thing in it does.
        let grouped = (opacity > 0. && opacity != 1.)
            && self.invalidator.is_painting()
            && self.next_frame.scene.takes_opacity();
        let result = if grouped {
            self.next_frame
                .scene
                .start_group(opacity.clamp(0., 1.), None);
            let result = f(self);
            self.next_frame.scene.end_group();
            result
        } else {
            self.painted_opacity *= opacity;
            f(self)
        };
        (self.element_opacity, self.painted_opacity) = previous;
        result
    }

    /// Perform prepaint on child elements in a "retryable" manner, so that any side effects
    /// of prepaints can be discarded before prepainting again. This is used to support autoscroll
    /// where we need to prepaint children to detect the autoscroll bounds, then adjust the
    /// element offset and prepaint again. See [`crate::List`] for an example. This method should only be
    /// called during the prepaint phase of element drawing.
    pub fn transact<T, U>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, U>) -> Result<T, U> {
        self.invalidator.debug_assert_prepaint();
        let index = self.prepaint_index();
        let result = f(self);
        if result.is_err() {
            self.next_frame.hitboxes.truncate(index.hitboxes_index);
            self.next_frame.hitbox_places.truncate(index.hitboxes_index);
            self.next_frame
                .stacked_hitboxes
                .marks
                .truncate(index.hitbox_marks_index);
            self.next_frame
                .tooltip_requests
                .truncate(index.tooltips_index);
            self.next_frame.notes.truncate(index.notes_index);
            self.next_frame
                .deferred_draws
                .truncate(index.deferred_draws_index);
            self.next_frame
                .dispatch_tree
                .truncate(index.dispatch_tree_index);
            self.next_frame
                .accessed_element_states
                .truncate(index.accessed_element_states_index);
            self.text_system.truncate_layouts(index.line_layout_index);
            let copied = self.next_frame.records.truncate(index.records_index);
            self.keeping.spent.extend(copied);
            self.a11y.nodes.truncate(index.a11y_index);
        }
        result
    }

    /// When you call this method during [`Element::prepaint`], containing elements will attempt to
    /// scroll to cause the specified bounds to become visible. When they decide to autoscroll, they will call
    /// [`Element::prepaint`] again with a new set of bounds. See [`crate::List`] for an example of an element
    /// that supports this method being called on the elements it contains. This method should only be
    /// called during the prepaint phase of element drawing.
    pub fn request_autoscroll(&mut self, bounds: Bounds<Pixels>) {
        self.invalidator.debug_assert_prepaint();
        self.requested_autoscroll = Some(bounds);
    }

    /// This method can be called from a containing element such as [`crate::List`] to support the autoscroll behavior
    /// described in [`Self::request_autoscroll`].
    pub fn take_autoscroll(&mut self) -> Option<Bounds<Pixels>> {
        self.invalidator.debug_assert_prepaint();
        self.requested_autoscroll.take()
    }

    /// Asynchronously load an asset, if the asset hasn't finished loading this will return None.
    /// Your view will be re-drawn once the asset has finished loading.
    ///
    /// Note that the multiple calls to this method will only result in one `Asset::load` call at a
    /// time.
    pub fn use_asset<A: Asset>(&mut self, source: &A::Source, cx: &mut App) -> Option<A::Output> {
        cx.asset_entry::<A>(source).use_by(self.current_view())
    }

    /// Asynchronously load an asset, if the asset hasn't finished loading or doesn't exist this will return None.
    /// Your view will not be re-drawn once the asset has finished loading.
    ///
    /// Note that the multiple calls to this method will only result in one `Asset::load` call at a
    /// time.
    pub fn get_asset<A: Asset>(&mut self, source: &A::Source, cx: &mut App) -> Option<A::Output> {
        cx.fetch_asset::<A>(source)
    }
    /// Obtain the current element offset. This method should only be called during the
    /// prepaint phase of element drawing.
    pub fn element_offset(&self) -> Point<Pixels> {
        self.invalidator.debug_assert_prepaint();
        self.element_offset_stack
            .last()
            .copied()
            .unwrap_or_default()
    }

    /// Obtain the current element opacity. This method should only be called during the
    /// prepaint phase of element drawing.
    #[cfg(any(test, feature = "test-support"))]
    #[inline]
    pub(crate) fn element_opacity(&self) -> f32 {
        self.invalidator.debug_assert_paint_or_prepaint();
        self.element_opacity
    }

    /// What shows of what is drawn now: the [content mask](Self::content_mask), and what cuts a part drawn past that for
    /// the frames to come ([`crate::Kept::travels`]). What says whether a thing is in sight goes by this.
    pub fn shown_mask(&self) -> ContentMask<Pixels> {
        let mask = self.content_mask();
        match &self.cut {
            Some(cut) => mask.intersect(cut),
            None => mask,
        }
    }

    /// Obtain the current content mask. This method should only be called during element drawing.
    pub fn content_mask(&self) -> ContentMask<Pixels> {
        self.invalidator.debug_assert_paint_or_prepaint();
        self.content_mask_stack
            .last()
            .cloned()
            .unwrap_or_else(|| ContentMask {
                bounds: Bounds {
                    origin: Point::default(),
                    size: self.viewport_size,
                },
            })
    }

    /// Provide elements in the called function with a new namespace in which their identifiers must be unique.
    /// This can be used within a custom element to distinguish multiple sets of child elements.
    pub fn with_element_namespace<R>(
        &mut self,
        element_id: impl Into<ElementId>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.element_id_stack.push(element_id.into());
        let result = f(self);
        self.element_id_stack.pop();
        result
    }

    /// Use a piece of state that exists as long this element is being rendered in consecutive frames.
    pub fn use_keyed_state<S: 'static>(
        &mut self,
        key: impl Into<ElementId>,
        cx: &mut App,
        init: impl FnOnce(&mut Self, &mut Context<S>) -> S,
    ) -> Entity<S> {
        self.use_state_as(key.into(), false, cx, init)
    }

    fn use_state_as<S: 'static>(
        &mut self,
        key: ElementId,
        passing: bool,
        cx: &mut App,
        init: impl FnOnce(&mut Self, &mut Context<S>) -> S,
    ) -> Entity<S> {
        let current_view = self.current_view();
        self.with_global_id(key, |global_id, window| {
            window.with_state_as(global_id, passing, |state: Option<Entity<S>>, window| {
                if let Some(state) = state {
                    (state.clone(), state)
                } else {
                    let new_state = cx.new(|cx| init(window, cx));
                    Self::observe_keyed_state(&new_state, current_view, cx);
                    (new_state.clone(), new_state)
                }
            })
        })
    }

    /// [`Self::use_keyed_state`], for what does something only while it is seen, or by being let go of: it goes with the first
    /// frame it isn't in, where a view that isn't drawn has its states held ([`Kept::holding`](crate::Kept::holding)).
    pub fn use_passing_state<S: 'static>(
        &mut self,
        key: impl Into<ElementId>,
        cx: &mut App,
        init: impl FnOnce(&mut Self, &mut Context<S>) -> S,
    ) -> Entity<S> {
        self.use_state_as(key.into(), true, cx, init)
    }

    /// Use a piece of state that exists as long this element is being rendered in consecutive frames, without needing to specify a key
    ///
    /// NOTE: This method uses the location of the caller to generate an ID for this state.
    ///       If this is not sufficient to identify your state (e.g. you're rendering a list item),
    ///       you can provide a custom ElementID using the `use_keyed_state` method.
    #[track_caller]
    pub fn use_state<S: 'static>(
        &mut self,
        cx: &mut App,
        init: impl FnOnce(&mut Self, &mut Context<S>) -> S,
    ) -> Entity<S> {
        self.use_keyed_state(
            ElementId::CodeLocation(*core::panic::Location::caller()),
            cx,
            init,
        )
    }

    /// Updates or initializes state for an element with the given id that lives across multiple
    /// frames. If an element with this ID existed in the rendered frame, its state will be passed
    /// to the given closure. The state returned by the closure will be stored so it can be referenced
    /// when drawing the next frame. This method should only be called as part of element drawing.
    #[inline(always)]
    pub fn with_element_state<S, R>(
        &mut self,
        global_id: &GlobalElementId,
        f: impl FnOnce(Option<S>, &mut Self) -> (R, S),
    ) -> R
    where
        S: 'static,
    {
        self.with_state_as(global_id, false, f)
    }

    /// [`Self::with_element_state`], for a state that goes with the first frame it isn't in, as [`Self::use_passing_state`]'s.
    pub fn with_passing_state<S, R>(
        &mut self,
        global_id: &GlobalElementId,
        f: impl FnOnce(Option<S>, &mut Self) -> (R, S),
    ) -> R
    where
        S: 'static,
    {
        self.with_state_as(global_id, true, f)
    }

    /// [`Self::with_element_state`], whose state, where it is made, is a `passing` one or not.
    #[inline(always)]
    pub(crate) fn with_state_as<S, R>(
        &mut self,
        global_id: &GlobalElementId,
        passing: bool,
        f: impl FnOnce(Option<S>, &mut Self) -> (R, S),
    ) -> R
    where
        S: 'static,
    {
        self.invalidator.debug_assert_paint_or_prepaint();

        let (key, state) = self.take_element_state(global_id, TypeId::of::<S>());

        if let Some(any) = state {
            let ElementStateBox {
                inner,
                passing: was_passing,
                kept: _,
                #[cfg(debug_assertions)]
                type_name,
            } = any;
            // Using the extra inner option to avoid needing to reallocate a new box.
            let mut state_box = inner
                .downcast::<Option<S>>()
                .map_err(|_| {
                    #[cfg(debug_assertions)]
                    {
                        anyhow::anyhow!(
                            "invalid element state type for id, requested {:?}, actual: {:?}",
                            std::any::type_name::<S>(),
                            type_name
                        )
                    }

                    #[cfg(not(debug_assertions))]
                    {
                        anyhow::anyhow!(
                            "invalid element state type for id, requested {:?}",
                            std::any::type_name::<S>(),
                        )
                    }
                })
                .unwrap();

            let state = state_box.take().expect(
                "reentrant call to with_element_state for the same state type and element id",
            );
            let (result, state) = f(Some(state), self);
            state_box.replace(state);
            self.insert_element_state(
                key,
                ElementStateBox {
                    inner: state_box,
                    passing: was_passing,
                    kept: false,
                    #[cfg(debug_assertions)]
                    type_name,
                },
            );
            result
        } else {
            let (result, state) = f(None, self);
            self.insert_element_state(
                key,
                ElementStateBox {
                    inner: Box::new(Some(state)),
                    passing,
                    kept: false,
                    #[cfg(debug_assertions)]
                    type_name: std::any::type_name::<S>(),
                },
            );
            result
        }
    }

    /// A variant of `with_element_state` that allows the element's id to be optional. This is a convenience
    /// method for elements where the element id may or may not be assigned. Prefer using `with_element_state`
    /// when the element is guaranteed to have an id.
    ///
    /// The first option means 'no ID provided'
    /// The second option means 'not yet initialized'
    pub fn with_optional_element_state<S, R>(
        &mut self,
        global_id: Option<&GlobalElementId>,
        f: impl FnOnce(Option<Option<S>>, &mut Self) -> (R, Option<S>),
    ) -> R
    where
        S: 'static,
    {
        self.invalidator.debug_assert_paint_or_prepaint();

        if let Some(global_id) = global_id {
            self.with_element_state(global_id, |state, cx| {
                let (result, state) = f(Some(state), cx);
                let state =
                    state.expect("you must return some state when you pass some element id");
                (result, state)
            })
        } else {
            let (result, state) = f(None, self);
            debug_assert!(
                state.is_none(),
                "you must not return an element state when passing None for the global id"
            );
            result
        }
    }

    /// Executes the given closure within the context of a tab group.
    #[inline]
    pub fn with_tab_group<R>(&mut self, index: Option<isize>, f: impl FnOnce(&mut Self) -> R) -> R {
        if let Some(index) = index {
            self.next_frame.tab_stops.begin_group(index);
            let result = f(self);
            self.next_frame.tab_stops.end_group();
            result
        } else {
            f(self)
        }
    }

    /// Defers the drawing of the given element, scheduling it to be painted on top of the currently-drawn tree
    /// at a later time. The `priority` parameter determines the drawing order relative to other deferred elements,
    /// with higher values being drawn on top.
    ///
    /// When `content_mask` is provided, the deferred element will be clipped to that region during
    /// both prepaint and paint. When `None`, no additional clipping is applied.
    ///
    /// This method should only be called as part of the prepaint phase of element drawing.
    pub fn defer_draw(
        &mut self,
        element: AnyElement,
        absolute_offset: Point<Pixels>,
        priority: usize,
        content_mask: Option<ContentMask<Pixels>>,
    ) {
        self.invalidator.debug_assert_prepaint();
        let parent_node = self.next_frame.dispatch_tree.active_node_id().unwrap();
        self.next_frame.deferred_draws.push(DeferredDraw {
            current_view: self.current_view(),
            parent_node,
            element_id_stack: self.element_id_stack.clone(),
            text_style_stack: self.text_style_stack.clone(),
            content_mask,
            rem_size: self.rem_size(),
            priority,
            element: Some(element),
            absolute_offset,
            prepaint_range: PrepaintStateIndex::default()..PrepaintStateIndex::default(),
            paint_range: PaintIndex::default()..PaintIndex::default(),
            part: self.open_part(),
        });
    }

    /// What `f` prepaints or paints stacks as one at `level` among what is around it, as CSS's `z-index` stacks a
    /// stacking context: over what is at a lower level, whichever is drawn first, for the eye and for the pointer.
    /// What isn't in a stack of its own is at 0, and so is a stack that only holds in what stacks inside it. Below 0
    /// is behind the rest of the stack around it, and over that stack's own box.
    ///
    /// An element calls it around its child in both phases. Inside a paint layer or a loop the order is as painted.
    pub fn with_stacking<R>(&mut self, level: i32, f: impl FnOnce(&mut Self) -> R) -> R {
        self.start_stack(level);
        let result = f(self);
        self.end_stack();
        result
    }

    fn start_stack(&mut self, level: i32) {
        self.mark_stack(StackMark::Start(level));
        self.next_frame.stack_opened = true;
    }

    fn end_stack(&mut self) {
        self.mark_stack(StackMark::End);
        self.next_frame.stack_opened = false;
    }

    /// Notes that an element's own box is drawn, and its children come next.
    pub(crate) fn stack_content(&mut self) {
        if mem::take(&mut self.next_frame.stack_opened) {
            self.mark_stack(StackMark::Content);
        }
    }

    fn mark_stack(&mut self, mark: StackMark) {
        self.invalidator.debug_assert_paint_or_prepaint();
        if self.invalidator.phase() == DrawPhase::Paint {
            self.next_frame.scene.mark_stack(mark);
        } else {
            let at = self.next_frame.hitboxes.len();
            self.next_frame.stacked_hitboxes.marks.push((at, mark));
        }
    }

    /// Creates a new painting layer. A "layer" is a batch of geometry that are
    /// non-overlapping and have the same draw order. This is typically used
    /// for performance reasons.
    ///
    /// Layers painted inside `f` are drawn above this layer, including above
    /// what `f` paints after them.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_layer<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.invalidator.debug_assert_paint();

        self.next_frame.scene.push_layer();
        let result = f(self);
        self.next_frame.scene.pop_layer();
        result
    }

    /// Paint the drop (non-inset) shadows from `shadows` into the scene at the current
    /// z-index. Inset shadows are skipped; paint those with [`Self::paint_inset_shadows`]
    /// after the element's background so they layer on top of the fill.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    ///
    /// As in CSS, none of a shadow is painted inside `bounds`, so a translucent background isn't darkened by it.
    pub fn paint_drop_shadows(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        shadows: &[BoxShadow],
    ) {
        self.paint_drop_shadows_under(bounds, corner_radii, shadows, false);
    }

    /// [`Self::paint_drop_shadows`], for a box whose background is `opaque`: the shadow runs a pixel under its edge, as
    /// Chromium paints it, so no seam of what is behind shows between the two.
    pub(crate) fn paint_drop_shadows_under(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        shadows: &[BoxShadow],
        opaque: bool,
    ) {
        self.invalidator.debug_assert_paint();
        if shadows.iter().any(|shadow| shadow.color.a > 0.) {
            self.trace(bounds, corner_radii.top_left, false);
        }

        let scale_factor = self.painted_scale_factor();
        let content_mask = self.snapped_content_mask();
        let opacity = self.painted_opacity;
        let under = match opaque && opacity >= 1. {
            true => ScaledPixels(1.),
            false => ScaledPixels(0.),
        };
        let element_bounds = self.painted_bounds(bounds).dilate(-under);
        let element_corner_radii = corner_radii
            .scale(scale_factor)
            .map(|radius| (*radius - under).max(ScaledPixels(0.)));
        for shadow in shadows {
            if shadow.inset {
                continue;
            }
            let shape_bounds =
                self.painted_shadow_shape(bounds, shadow.offset, shadow.spread_radius);
            if shape_bounds.is_empty() {
                continue;
            }
            let blur_radius = shadow.blur_radius.scale(scale_factor);
            self.next_frame.scene.insert_primitive(Shadow {
                order: 0,
                blur_radius,
                // Room for the tail of the blur, and every pixel it covers part of: one whose middle is past the
                // edge isn't drawn by what ends there, so a ring half a pixel wider had it on two sides only.
                bounds: every_pixel_of(shape_bounds.dilate(blur_radius * 3.)),
                content_mask,
                corner_radii: element_corner_radii,
                color: shadow.color.opacity(opacity),
                shape_bounds,
                shape_corner_radii: corner_radii
                    .map(|radius| spread_radius(*radius, shadow.spread_radius))
                    .scale(scale_factor),
                element_bounds,
                inset: false.into(),
                pad: 0,
                rounding: Rounding::default(),
            });
        }
    }

    /// Shows what is painted under `bounds` so far blurred, within `corner_radii`, as CSS's
    /// `backdrop-filter: blur() saturate()` does. What is painted there after shows over it.
    ///
    /// Each one costs the frames that show it a pass over the box and a few smaller ones, and textures kept while it
    /// shows; a frame with none costs nothing. As a paint fade ([`Self::with_paint_fade`]) can't cut one, it is whole
    /// there.
    pub fn paint_backdrop(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        backdrop: BackdropFilter,
    ) {
        self.invalidator.debug_assert_paint();
        let scale = self.painted_scale_factor();
        let opacity = self.painted_opacity;
        if opacity <= 0. || backdrop.blur <= Pixels::ZERO {
            return;
        }
        let primitive = Backdrop {
            order: 0,
            kind: crate::BackdropKind::Blur,
            blur_radius: backdrop.blur.scale(scale),
            bounds: self.painted_bounds(bounds),
            content_mask: self.snapped_content_mask(),
            corner_radii: corner_radii.scale(scale),
            rounding: Rounding::default(),
            saturation: backdrop.saturation,
            opacity,
        };
        self.next_frame.scene.insert_primitive(primitive);
    }

    /// Paint the inset shadows from `shadows` into the scene at the current z-index. Should
    /// be called after the element's background so the shadow layers on top of the fill.
    /// Drop shadows are skipped; paint those with [`Self::paint_drop_shadows`] before the background.
    pub fn paint_inset_shadows(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        shadows: &[BoxShadow],
    ) {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.painted_scale_factor();
        let content_mask = self.snapped_content_mask();
        let opacity = self.painted_opacity;
        let element_bounds = self.painted_bounds(bounds);
        let element_corner_radii = corner_radii.scale(scale_factor);
        for shadow in shadows {
            if !shadow.inset {
                continue;
            }
            // Clamp at zero so a large spread can't produce negative radii, which would
            // break the SDF in the shader.
            let zero = Pixels::ZERO;
            let hole_corner_radii = Corners {
                top_left: (corner_radii.top_left - shadow.spread_radius).max(zero),
                top_right: (corner_radii.top_right - shadow.spread_radius).max(zero),
                bottom_right: (corner_radii.bottom_right - shadow.spread_radius).max(zero),
                bottom_left: (corner_radii.bottom_left - shadow.spread_radius).max(zero),
            };
            self.next_frame.scene.insert_primitive(Shadow {
                order: 0,
                blur_radius: shadow.blur_radius.scale(scale_factor),
                bounds: element_bounds,
                content_mask,
                corner_radii: element_corner_radii,
                color: shadow.color.opacity(opacity),
                shape_bounds: self.painted_shadow_shape(
                    bounds,
                    shadow.offset,
                    -shadow.spread_radius,
                ),
                shape_corner_radii: hole_corner_radii.scale(scale_factor),
                element_bounds,
                inset: true.into(),
                pad: 0,
                rounding: Rounding::default(),
            });
        }
    }

    fn largest_border_interior(quad: &Quad) -> Bounds<ScaledPixels> {
        let size = quad.bounds.size;
        let diagonal = (size.width.0 * size.width.0 + size.height.0 * size.height.0).sqrt();
        if diagonal == 0. {
            return Bounds::default();
        }
        // The interior's corners sit on the corner arcs. Taking the angle along
        // the arc whose tangent is the quad's aspect ratio stays within 1% of
        // the largest interior.
        let cos = size.height.0 / diagonal;
        let sin = size.width.0 / diagonal;

        // A corner's inner border edge is a quarter ellipse around the
        // corner's center, with the border widths taken off its radius.
        let corner_inset = |radius: ScaledPixels, width_x: ScaledPixels, width_y: ScaledPixels| {
            point(
                width_x.max(radius - (radius - width_x) * cos),
                width_y.max(radius - (radius - width_y) * sin),
            )
        };

        let radii = &quad.corner_radii;
        let widths = &quad.border_widths;
        let top_left = corner_inset(radii.top_left, widths.left, widths.top);
        let top_right = corner_inset(radii.top_right, widths.right, widths.top);
        let bottom_right = corner_inset(radii.bottom_right, widths.right, widths.bottom);
        let bottom_left = corner_inset(radii.bottom_left, widths.left, widths.bottom);

        let antialias_inset = point(ScaledPixels(1.0), ScaledPixels(1.0));
        Bounds::from_corners(
            quad.bounds.origin
                + point(top_left.x.max(bottom_left.x), top_left.y.max(top_right.y))
                + antialias_inset,
            quad.bounds.bottom_right()
                - point(
                    top_right.x.max(bottom_right.x),
                    bottom_left.y.max(bottom_right.y),
                )
                - antialias_inset,
        )
    }

    /// Paint one or more quads into the scene for the next frame at the current stacking context.
    /// Quads are colored rectangular regions with an optional background, border, and corner radius.
    /// see [`fill`], [`outline`], and [`quad`] to construct this type.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    ///
    /// Note that the `quad.corner_radii` are allowed to exceed the bounds, creating sharp corners
    /// where the circular arcs meet. This will not display well when combined with dashed borders.
    /// Use `Corners::clamp_radii_for_quad_size` if the radii should fit within the bounds.
    pub fn paint_quad(&mut self, quad: PaintQuad) {
        self.invalidator.debug_assert_paint();

        let edges = quad.border_widths;
        if !quad.background.is_transparent()
            || [edges.top, edges.right, edges.bottom, edges.left]
                .iter()
                .any(|width| *width > px(0.))
        {
            self.trace(quad.bounds, quad.corner_radii.top_left, false);
        }

        let opacity = self.painted_opacity;
        let snapped_bounds = self.painted_bounds(quad.bounds);
        let snapped_border_widths = quad
            .border_widths
            .map(|width| self.painted_border_width(*width));
        let quad = Quad {
            order: 0,
            bounds: snapped_bounds,
            content_mask: self.snapped_content_mask(),
            background: quad.background.opacity(opacity),
            border_color: quad.border_color.opacity(opacity),
            corner_radii: quad.corner_radii.scale(self.painted_scale_factor()),
            border_widths: snapped_border_widths,
            border_style: quad.border_style,
            rounding: Rounding::default(),
        };
        match self.cut_to_a_fraction(&quad) {
            Some(cut) => self.insert_cut(quad, cut),
            None => self.insert_quad(quad),
        }
    }

    /// `quad` as `cut` draws it ([`Self::cut_to_a_fraction`]): the pixels all its own as a plain rectangle, which hides
    /// what is under it and costs what one does, and those round it, that it covers part of or that are at its corners,
    /// cut.
    fn insert_cut(&mut self, quad: Quad, cut: Quad) {
        let inside = match quad.corner_radii == Corners::default() {
            true => quad.bounds,
            false => Self::largest_border_interior(&quad),
        };
        let inside = whole_pixels_in(inside);
        if !worth_splitting(inside.size) {
            self.next_frame.scene.insert_primitive(cut);
            return;
        }
        let part = |bounds: Bounds<ScaledPixels>| ContentMask {
            bounds: cut.content_mask.bounds.intersect(&bounds),
        };
        self.next_frame.scene.insert_primitive(Quad {
            bounds: inside,
            corner_radii: Corners::default(),
            ..quad
        });
        for round in Self::round_about(cut.bounds, inside) {
            self.next_frame.scene.insert_primitive(Quad {
                content_mask: part(round),
                ..cut
            });
        }
    }

    /// What of `outer` is round `inner`, in it: over it, under it, and at its left and its right.
    fn round_about(
        outer: Bounds<ScaledPixels>,
        inner: Bounds<ScaledPixels>,
    ) -> [Bounds<ScaledPixels>; 4] {
        [
            Bounds::from_corners(outer.origin, point(outer.right(), inner.top())),
            Bounds::from_corners(point(outer.left(), inner.bottom()), outer.bottom_right()),
            Bounds::from_corners(point(outer.left(), inner.top()), inner.bottom_left()),
            Bounds::from_corners(inner.top_right(), point(outer.right(), inner.bottom())),
        ]
    }

    /// A box of one colour and no border whose edges are between pixels, as a scale leaves them, drawn over every
    /// pixel it touches and cut to itself: a pixel it covers part of is that much of its colour, as Skia fills a
    /// box a transform draws. Drawn itself, a pixel it covers half of is its colour whole, and one it covers less
    /// of has none.
    fn cut_to_a_fraction(&self, quad: &Quad) -> Option<Quad> {
        let bounds = quad.bounds;
        let between = [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]
            .into_iter()
            .any(|edge| (edge.0 - edge.0.round()).abs() > 1. / 256.);
        if self.paint_scale.is_identity()
            || !between
            || quad.border_widths != Edges::default()
            || (quad.background.as_solid()).is_none_or(|colour| colour.is_transparent())
            || self.next_frame.scene.moves_or_turns()
        {
            return None;
        }
        // One with no round corner cuts nothing.
        let least = ScaledPixels(1. / 256.);
        Some(Quad {
            bounds: every_pixel_of(bounds),
            corner_radii: Corners::default(),
            rounding: Rounding {
                bounds,
                corner_radii: quad.corner_radii.map(|radius| (*radius).max(least)),
            },
            ..quad.clone()
        })
    }

    fn insert_quad(&mut self, quad: Quad) {
        let has_background = !quad.background.is_transparent();
        let has_border =
            quad.border_widths != Edges::default() && !quad.border_color.is_transparent();
        if !has_background && !has_border {
            return;
        }

        let is_rectangle =
            quad.border_widths == Edges::default() && quad.corner_radii == Corners::default();
        if has_background && is_rectangle {
            self.next_frame.scene.insert_primitive(quad);
            return;
        }

        // Edges a scale leaves between pixels cover part of those they fall in, which the quad's own shading works out.
        let between = !self.paint_scale.is_identity() && every_pixel_of(quad.bounds) != quad.bounds;
        let plain_border = !between
            && quad.corner_radii == Corners::default()
            && quad.border_style == BorderStyle::Solid
            && (!has_background || quad.border_color.is_opaque());

        // Splitting off the interior leaves only the strips around it for the
        // border and corner shading.
        let (outer_bounds, inner_bounds) = if plain_border {
            let inner = quad.bounds.extend(quad.border_widths.map(|width| -*width));
            (quad.bounds, inner)
        } else if between {
            let inner = Self::largest_border_interior(&quad);
            (every_pixel_of(quad.bounds), whole_pixels_in(inner))
        } else {
            (quad.bounds, Self::largest_border_interior(&quad))
        };

        // A plain border's strips can be plain rectangles of the border color.
        // Otherwise, each strip is the whole quad masked to the strip, so the
        // border, corners and gradients are still shaded relative to the full quad.
        let strip_quad = if plain_border {
            Quad {
                background: quad.border_color.into(),
                border_widths: Edges::default(),
                ..quad
            }
        } else {
            quad
        };

        // A small one costs more in five than whole, and in five its parts, as a loop moves them, are each over another:
        // one that fades as it moves would have what is under it kept.
        let small = !plain_border && !worth_splitting(inner_bounds.size);
        if inner_bounds.is_empty() || small {
            self.next_frame.scene.insert_primitive(strip_quad);
            return;
        }

        if has_background {
            self.next_frame.scene.insert_primitive(Quad {
                content_mask: ContentMask {
                    bounds: quad.content_mask.bounds.intersect(&inner_bounds),
                },
                border_widths: Edges::default(),
                corner_radii: Corners::default(),
                ..quad
            });
        }

        for strip in Self::round_about(outer_bounds, inner_bounds) {
            self.next_frame.scene.insert_primitive(Quad {
                content_mask: ContentMask {
                    bounds: quad.content_mask.bounds.intersect(&strip),
                },
                ..strip_quad
            });
        }
    }

    /// Paint the given `Path` into the scene for the next frame at the current z-index.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_path(&mut self, path: Path, color: impl Into<Background>) {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let mut content_mask = self.content_mask();
        if let Some(turn) = self.next_frame.scene.turn {
            // A path isn't turned, and is clipped where the window shows it: its clip is the one turned.
            let mask = turn.transform_bounds(content_mask.bounds.scale(scale_factor));
            content_mask.bounds = mask.map(|side| px(side.0 / scale_factor));
        }
        let opacity = self.painted_opacity;
        let color: Background = color.into();
        self.next_frame.scene.insert_primitive(PaintedPath::new(
            path,
            scale_factor,
            content_mask,
            color.opacity(opacity),
        ));
    }

    /// Paint an underline into the scene for the next frame at the current z-index.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_underline(
        &mut self,
        origin: Point<Pixels>,
        width: Pixels,
        style: &UnderlineStyle,
    ) {
        self.invalidator.debug_assert_paint();
        let scale = self.drawn_scale();
        let style = &UnderlineStyle {
            thickness: style.thickness * scale.scale,
            ..*style
        };
        let underline = self.underline(scale.map_point(origin), width * scale.scale, style);
        self.insert_underline(underline, style);
    }

    /// Paint a strikethrough into the scene for the next frame at the current z-index.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_strikethrough(
        &mut self,
        origin: Point<Pixels>,
        width: Pixels,
        style: &StrikethroughStyle,
    ) {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let origin = self.drawn_scale().map_point(origin);
        let width = width * self.paint_scale.scale;
        let style = &StrikethroughStyle {
            thickness: style.thickness * self.paint_scale.scale,
            ..*style
        };
        // A part of a pixel over is let go, as Chromium has it: 2.8 are two.
        let thickness = ScaledPixels((style.thickness.0 * scale_factor + 0.001).floor().max(1.));
        let bounds = Bounds {
            origin: origin.map(|c| ScaledPixels(round_to_device_pixel(c.0, scale_factor))),
            size: size(self.snap_stroke(width), thickness),
        };
        let opacity = self.painted_opacity;

        self.next_frame.scene.insert_primitive(Underline {
            order: 0,
            mark: 0,
            bounds,
            content_mask: self.snapped_content_mask(),
            thickness,
            color: style.color.unwrap_or_default().opacity(opacity),
            wavy: false.into(),
            rounding: Rounding::default(),
        });
    }

    /// Paints a monochrome (non-emoji) glyph into the scene for the next frame at the current z-index.
    ///
    /// The y component of the origin is the baseline of the glyph.
    /// You should generally prefer to use the [`ShapedLine::paint`](crate::ShapedLine::paint) or
    /// [`WrappedLine::paint`](crate::WrappedLine::paint) methods in the [`TextSystem`](crate::TextSystem).
    /// This method is only useful if you need to paint a single glyph that has already been shaped.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_glyph(
        &mut self,
        origin: Point<Pixels>,
        font_id: FontId,
        glyph_id: GlyphId,
        font_size: Pixels,
        color: Hsla,
    ) -> Result<()> {
        self.invalidator.debug_assert_paint();

        let element_opacity = self.painted_opacity;
        let scale_factor = self.scale_factor();
        // A scaled glyph is rasterized at the size the scale makes it, at the point it moves
        // to: its layout stays the unscaled line's, as Chromium keeps a transformed line's.
        let glyph_origin = self.drawn_scale().map_point(origin).scale(scale_factor);
        let font_size = self.painted_font_size(font_size);

        // Where Skia puts a glyph Chromium draws: to the nearest of its subpixel positions,
        // a half up (`SkGlyphPositionRoundingSpec`, an eighth of a pixel added before a
        // quarter's taken), so a line at x.125 draws its first glyph a quarter right.
        let quantize = |c: f32, variants: u8| {
            let variants = variants as f32;
            let quantized = (c * variants + 0.5).floor() / variants;
            let integer = quantized.floor();
            (integer, ((quantized - integer) * variants) as u8)
        };
        let (integer_x, variant_x) = quantize(glyph_origin.x.0, SUBPIXEL_VARIANTS_X);
        let (integer_y, variant_y) = quantize(glyph_origin.y.0, SUBPIXEL_VARIANTS_Y);
        let subpixel_variant = Point::new(variant_x, variant_y);
        let integer_origin = point(ScaledPixels(integer_x), ScaledPixels(integer_y));
        let subpixel_rendering = self.should_use_subpixel_rendering(font_id, font_size);
        let dilation = self.text_system().glyph_dilation_for_color(color);
        let params = RenderGlyphParams {
            font_id,
            glyph_id,
            font_size,
            subpixel_variant,
            scale_factor,
            is_emoji: false,
            subpixel_rendering,
            dilation,
        };
        if let Some(letters) = &mut self.letters {
            letters.push(crate::letters::Letter {
                params: RenderGlyphParams {
                    subpixel_rendering: false,
                    ..params.clone()
                },
                at: integer_origin,
                color,
            });
        }

        let (raster_bounds, tile) =
            self.glyph_cache
                .resolve_glyph(params, &self.text_system, &self.sprite_atlas)?;
        if let Some(tile) = tile {
            let bounds = Bounds {
                origin: integer_origin + raster_bounds.origin.map(Into::into),
                size: tile.bounds.size.map(Into::into),
            };
            let content_mask = self.snapped_content_mask();

            if subpixel_rendering {
                self.next_frame.scene.insert_primitive(SubpixelSprite {
                    order: 0,
                    pad: 0,
                    bounds,
                    content_mask,
                    color: color.opacity(element_opacity),
                    tile,
                    transformation: self.sprite_rotation,
                    rounding: Rounding::default(),
                });
            } else {
                self.next_frame.scene.insert_primitive(MonochromeSprite {
                    order: 0,
                    animation: SpriteAnimationId::NONE,
                    bounds,
                    content_mask,
                    color: color.opacity(element_opacity),
                    tile,
                    transformation: self.sprite_rotation,
                    rounding: Rounding::default(),
                });
            }
        }
        Ok(())
    }

    fn should_use_subpixel_rendering(&self, font_id: FontId, font_size: Pixels) -> bool {
        // Checked first because it's cheap, while some platforms lock the window to read its
        // background appearance, and this runs for every glyph.
        if !self.platform_window.is_subpixel_rendering_supported() {
            return false;
        }

        if self.platform_window.background_appearance() != WindowBackgroundAppearance::Opaque {
            return false;
        }

        let mode = match self.text_rendering_mode.get() {
            TextRenderingMode::PlatformDefault => self
                .text_system()
                .recommended_rendering_mode(font_id, font_size),
            mode => mode,
        };

        mode == TextRenderingMode::Subpixel
    }

    /// Paints an emoji glyph into the scene for the next frame at the current z-index.
    ///
    /// The y component of the origin is the baseline of the glyph. Its colours are its own, but it is as faint as its
    /// text is, `alpha`, as a browser draws one.
    /// You should generally prefer to use the [`ShapedLine::paint`](crate::ShapedLine::paint) or
    /// [`WrappedLine::paint`](crate::WrappedLine::paint) methods in the [`TextSystem`](crate::TextSystem).
    /// This method is only useful if you need to paint a single emoji that has already been shaped.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_emoji(
        &mut self,
        origin: Point<Pixels>,
        font_id: FontId,
        glyph_id: GlyphId,
        font_size: Pixels,
        alpha: f32,
    ) -> Result<()> {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let glyph_origin = self.drawn_scale().map_point(origin).scale(scale_factor);
        let font_size = self.painted_font_size(font_size);
        let integer_origin = glyph_origin.map(|c| ScaledPixels((c.0 + 0.5).floor()));
        let params = RenderGlyphParams {
            font_id,
            glyph_id,
            font_size,
            subpixel_variant: Default::default(),
            scale_factor,
            is_emoji: true,
            subpixel_rendering: false,
            dilation: 0,
        };

        let (raster_bounds, tile) =
            self.glyph_cache
                .resolve_glyph(params, &self.text_system, &self.sprite_atlas)?;
        if let Some(tile) = tile {
            let bounds = Bounds {
                origin: integer_origin + raster_bounds.origin.map(Into::into),
                size: tile.bounds.size.map(Into::into),
            };
            let content_mask = self.snapped_content_mask();
            let opacity = self.painted_opacity * alpha;

            self.next_frame.scene.insert_primitive(PolychromeSprite {
                order: 0,
                pad: 0,
                grayscale: 0.,
                bounds,
                corner_radii: Default::default(),
                content_mask,
                tile,
                opacity,
                rounding: Rounding::default(),
            });
        }
        Ok(())
    }

    /// Paint a monochrome SVG into the scene for the next frame at the current stacking context.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_svg(
        &mut self,
        bounds: Bounds<Pixels>,
        path: SharedString,
        data: Option<&[u8]>,
        transformation: TransformationMatrix,
        color: Hsla,
        cx: &App,
    ) -> Result<()> {
        self.paint_animated_svg(bounds, path, data, transformation, None, color, cx)
    }

    /// Like [`Self::paint_svg`], with an `animation` the window applies before every
    /// present, so the view isn't re-rendered to advance it.
    pub(crate) fn paint_animated_svg(
        &mut self,
        bounds: Bounds<Pixels>,
        path: SharedString,
        data: Option<&[u8]>,
        transformation: TransformationMatrix,
        animation: Option<SpriteAnimation>,
        color: Hsla,
        cx: &App,
    ) -> Result<()> {
        self.invalidator.debug_assert_paint();

        let element_opacity = self.painted_opacity;
        let bounds = self.painted_bounds(bounds);

        let params = RenderSvgParams {
            path,
            size: bounds.size.map(|pixels| {
                DevicePixels::from((pixels.0 * SMOOTH_SVG_SCALE_FACTOR).ceil() as i32)
            }),
        };

        let Some(tile) =
            self.sprite_atlas
                .get_or_insert_with(params.clone().into(), &mut || {
                    let Some((size, bytes)) = cx.svg_renderer.render_alpha_mask(&params, data)?
                    else {
                        return Ok(None);
                    };
                    Ok(Some((size, Cow::Owned(bytes))))
                })?
        else {
            return Ok(());
        };
        let content_mask = self.snapped_content_mask();
        let svg_bounds = Bounds {
            origin: bounds.center()
                - Point::new(
                    ScaledPixels(tile.bounds.size.width.0 as f32 / SMOOTH_SVG_SCALE_FACTOR / 2.),
                    ScaledPixels(tile.bounds.size.height.0 as f32 / SMOOTH_SVG_SCALE_FACTOR / 2.),
                ),
            size: tile
                .bounds
                .size
                .map(|value| ScaledPixels(value.0 as f32 / SMOOTH_SVG_SCALE_FACTOR)),
        };
        // Where a scale puts it, as Chromium draws what is transformed; put on whole pixels otherwise.
        let final_bounds = match self.paint_scale.is_identity() {
            true => svg_bounds
                .map_origin(|value| ScaledPixels(round_half_toward_zero(value.0)))
                .map_size(|size| size.ceil()),
            false => bounds,
        };

        let sprite = MonochromeSprite {
            order: 0,
            animation: SpriteAnimationId::NONE.of_a_shape(),
            bounds: final_bounds,
            content_mask,
            color: color.opacity(element_opacity),
            tile,
            transformation: self.sprite_rotation.compose(transformation),
            rounding: Rounding::default(),
        };
        match animation {
            Some(animation) => self
                .next_frame
                .scene
                .insert_animated_sprite(sprite, animation),
            None => self.next_frame.scene.insert_primitive(sprite),
        }

        Ok(())
    }

    /// Paint an image into the scene for the next frame at the current z-index.
    /// This method will panic if the frame_index is not valid
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    /// Paint an image into `bounds`, positioning and scaling it according to `image_bounds`.
    ///
    /// The visible region rendered is `bounds.intersect(&image_bounds)`, with `corner_radii`
    /// applied to `bounds`.
    pub fn paint_image(
        &mut self,
        bounds: Bounds<Pixels>,
        image_bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        data: Arc<RenderImage>,
        frame_index: usize,
        grayscale: bool,
    ) -> Result<()> {
        self.invalidator.debug_assert_paint();

        let visible_bounds = bounds.intersect(&image_bounds);
        if visible_bounds.size.width <= Pixels::ZERO || visible_bounds.size.height <= Pixels::ZERO {
            return Ok(());
        }
        if image_bounds.size.width <= Pixels::ZERO || image_bounds.size.height <= Pixels::ZERO {
            return Ok(());
        }

        let drawn = (self.painted_bounds(image_bounds).size).map(|length| length.0);
        let data = data.nearest(drawn).unwrap_or(data);

        // One made as it is drawn is drawn as it stands, in a tile that goes once the next one's takes its place.
        let made = data.held();
        if made.is_none() && data.is_made() {
            return Ok(());
        }
        let frame_index = made.as_ref().map_or(frame_index, |(_, count)| *count);
        let params = RenderImageParams {
            image_id: data.id,
            frame_index,
        };
        let frame_size = match &made {
            Some((frame, _)) => {
                let (width, height) = frame.buffer().dimensions();
                size(width.into(), height.into())
            }
            None => data.size(frame_index),
        };
        let tile_bytes = (frame_size.width.0.max(0) as usize)
            .saturating_mul(frame_size.height.0.max(0) as usize)
            .saturating_mul(4);

        let tile = self
            .sprite_atlas
            .get_or_insert_with(AtlasKey::from(params), &mut || {
                Ok(Some((
                    frame_size,
                    match &made {
                        Some((frame, _)) => Cow::Borrowed(frame.buffer().as_raw().as_slice()),
                        None => data
                            .as_bytes(frame_index)
                            .expect("It's the caller's job to pass a valid frame index"),
                    },
                )))
            })?
            .expect("Callback above only returns Some");

        let frame_bytes = if frame_size.width.0 > 512 || frame_size.height.0 > 512 {
            self.sprite_atlas
                .texture_bytes(tile.texture_id)
                .max(tile_bytes)
        } else {
            tile_bytes
        };

        self.next_frame.painted_images.push(params);
        self.image_atlas_cache
            .record_painted(&data, frame_index, tile.texture_id, frame_bytes);

        let visible_bounds_snapped = self.painted_bounds(visible_bounds);

        let sub_tile = if visible_bounds == image_bounds {
            tile
        } else {
            let x_offset_ratio =
                (visible_bounds.origin.x - image_bounds.origin.x) / image_bounds.size.width;
            let y_offset_ratio =
                (visible_bounds.origin.y - image_bounds.origin.y) / image_bounds.size.height;
            let width_ratio = visible_bounds.size.width / image_bounds.size.width;
            let height_ratio = visible_bounds.size.height / image_bounds.size.height;

            let tile_origin_x = tile.bounds.origin.x.0;
            let tile_origin_y = tile.bounds.origin.y.0;
            let tile_width = tile.bounds.size.width.0;
            let tile_height = tile.bounds.size.height.0;

            let sub_origin_x = tile_origin_x + (x_offset_ratio * tile_width as f32).round() as i32;
            let sub_origin_y = tile_origin_y + (y_offset_ratio * tile_height as f32).round() as i32;
            let sub_width = (width_ratio * tile_width as f32).round() as i32;
            let sub_height = (height_ratio * tile_height as f32).round() as i32;

            let max_x = tile_origin_x + tile_width;
            let max_y = tile_origin_y + tile_height;

            let clamped_origin_x = sub_origin_x.clamp(tile_origin_x, max_x);
            let clamped_origin_y = sub_origin_y.clamp(tile_origin_y, max_y);
            let clamped_width = sub_width.min(max_x - clamped_origin_x).max(0);
            let clamped_height = sub_height.min(max_y - clamped_origin_y).max(0);

            AtlasTile {
                bounds: Bounds {
                    origin: point(
                        DevicePixels(clamped_origin_x),
                        DevicePixels(clamped_origin_y),
                    ),
                    size: size(DevicePixels(clamped_width), DevicePixels(clamped_height)),
                },
                ..tile
            }
        };

        let content_mask = self.snapped_content_mask();
        let corner_radii = corner_radii
            .clamp_radii_for_quad_size(visible_bounds.size)
            .scale(self.painted_scale_factor());
        let opacity = self.painted_opacity;

        self.next_frame.scene.insert_primitive(PolychromeSprite {
            order: 0,
            pad: 0,
            grayscale: if grayscale { 1. } else { 0. },
            bounds: visible_bounds_snapped,
            content_mask,
            corner_radii,
            tile: sub_tile,
            opacity,
            rounding: Rounding::default(),
        });
        Ok(())
    }

    /// Puts `new` where the frame on show drew `old`, and shows it, with nothing laid out or painted again: for a picture
    /// whose next frame is all that changed, as a film's or a page's drawn elsewhere, which would otherwise have the
    /// window drawn whole each time. What draws it draws `new` from then on.
    ///
    /// `false` where the window has to be drawn instead, by a `notify`: one that is about to be, a picture of another
    /// size, or one the frame didn't draw, or drew in part.
    pub fn swap_image(&mut self, old: &Arc<RenderImage>, new: &Arc<RenderImage>) -> bool {
        let moves = |image: &RenderImage| image.is_made() || image.frame_count() != 1;
        if self.invalidator.is_dirty()
            || moves(old)
            || moves(new)
            || old.id == new.id
            || old.size(0) != new.size(0)
        {
            return false;
        }
        let [was, now] = [old, new].map(|image| RenderImageParams {
            image_id: image.id,
            frame_index: 0,
        });
        if !self.rendered_frame.painted_images.contains(&was) {
            return false;
        }
        let atlas = self.sprite_atlas.clone();
        let there = atlas.get_or_insert_with(AtlasKey::from(was), &mut || Ok(None));
        let Some(from) = there.log_err().flatten() else {
            return false;
        };
        if !self.rendered_frame.scene.draws_whole(&from) {
            return false;
        }
        let drawn = atlas.get_or_insert_with(AtlasKey::from(now), &mut || {
            Ok(new.as_bytes(0).map(|bytes| (new.size(0), bytes)))
        });
        let Some(to) = drawn.log_err().flatten() else {
            return false;
        };
        self.rendered_frame.scene.swap_tile(&from, &to);
        for painted in &mut self.rendered_frame.painted_images {
            if *painted == was {
                *painted = now;
            }
        }
        let bytes = atlas.texture_bytes(to.texture_id);
        self.image_atlas_cache
            .record_painted(new, 0, to.texture_id, bytes);
        self.needs_present.set(true);
        self.invalidator.wake_platform();
        true
    }

    /// Paint a surface into the scene for the next frame at the current z-index.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub fn paint_surface(
        &mut self,
        bounds: Bounds<Pixels>,
        image_buffer: CFRetained<CVPixelBuffer>,
    ) {
        use crate::PaintSurface;

        self.invalidator.debug_assert_paint();

        let bounds = self.painted_bounds(bounds);
        let content_mask = self.snapped_content_mask();
        self.next_frame.scene.insert_primitive(PaintSurface {
            order: 0,
            bounds,
            content_mask,
            image_buffer,
            rounding: Rounding::default(),
        });
    }

    /// Removes an image from the sprite atlas.
    pub fn drop_image(&mut self, data: Arc<RenderImage>) -> Result<()> {
        for data in data.halves().iter().chain([&data]) {
            self.image_atlas_cache.request_drop(
                data,
                self.sprite_atlas.as_ref(),
                &self.rendered_frame.painted_images,
                &self.next_frame.painted_images,
            );
        }

        Ok(())
    }

    pub(crate) fn reap_dropped_images(&mut self) {
        self.image_atlas_cache.reap_dropped_images(
            self.sprite_atlas.as_ref(),
            &self.rendered_frame.painted_images,
            &self.next_frame.painted_images,
        );
    }

    #[cfg(test)]
    pub(crate) fn set_max_inactive_image_atlas_bytes(&mut self, max_bytes: usize) {
        self.image_atlas_cache.max_inactive_bytes = max_bytes;
    }

    #[cfg(test)]
    pub(crate) fn has_atlas_key(&self, key: &AtlasKey) -> bool {
        self.sprite_atlas.contains(key)
    }

    #[cfg(any(test, feature = "test-support"))]
    #[expect(missing_docs)]
    pub fn has_image_frame_atlas_entry(&self, image_id: ImageId, frame_index: usize) -> bool {
        self.sprite_atlas
            .contains(&AtlasKey::from(RenderImageParams {
                image_id,
                frame_index,
            }))
    }

    /// Returns whether every frame of an image is present in the sprite atlas.
    #[cfg(any(test, feature = "test-support"))]
    pub fn has_image_atlas_entry(&self, data: &RenderImage) -> bool {
        data.frame_count() > 0
            && (0..data.frame_count()).all(|frame_index| {
                self.sprite_atlas.contains(
                    &RenderImageParams {
                        image_id: data.id,
                        frame_index,
                    }
                    .into(),
                )
            })
    }

    /// Add a node to the layout tree for the current frame. Takes the `Style` of the element for which
    /// layout is being requested, along with the layout ids of any children. This method is called during
    /// calls to the [`Element::request_layout`] trait method and enables any element to participate in layout.
    ///
    /// This method should only be called as part of the request_layout or prepaint phase of element drawing.
    #[must_use]
    pub fn request_layout(
        &mut self,
        mut style: Style,
        children: impl IntoIterator<Item = LayoutId>,
        cx: &mut App,
    ) -> LayoutId {
        self.invalidator.debug_assert_prepaint();
        crate::elements::reserve_scrollbars(&mut style, self.screen(), cx);

        cx.layout_id_buffer.clear();
        cx.layout_id_buffer.extend(children);
        let rem_size = self.rem_size();
        let scale_factor = self.scale_factor();

        let scope = self.element_id_stack.hash();
        self.layout_engine.as_mut().unwrap().request_layout(
            scope,
            &style,
            rem_size,
            scale_factor,
            &cx.layout_id_buffer,
        )
    }

    /// How far what a box holds scrolls each way, once it is laid out.
    pub(crate) fn scroll_range(&self, id: LayoutId) -> Size<Pixels> {
        let scale_factor = self.scale_factor();
        (self.layout_engine.as_ref()).map_or(Size::default(), |engine| {
            engine.scroll_range(id, scale_factor)
        })
    }

    /// What it is drawn on, as its scrollbars are measured.
    pub(crate) fn screen(&self) -> crate::elements::Screen {
        crate::elements::Screen {
            scale: self.scale_factor(),
            zoom: self.page_zoom,
        }
    }

    /// The room a box's scrollbars took beside its content, once it is laid out.
    pub(crate) fn scrollbar_room(&self, id: LayoutId) -> Size<Pixels> {
        let scale_factor = self.scale_factor();
        (self.layout_engine.as_ref()).map_or(Size::default(), |engine| {
            engine.scrollbar_room(id, scale_factor)
        })
    }

    /// Add a node to the layout tree for the current frame. Instead of taking a `Style` and children,
    /// this variant takes a function that is invoked during layout so you can use arbitrary logic to
    /// determine the element's size.
    ///
    /// The given closure is invoked at layout time with the known dimensions and available space and
    /// returns a `Size`. It is invoked every frame; see [`Self::request_keyed_measured_layout`] to
    /// keep the measured sizes while what they depend on is unchanged.
    ///
    /// This method should only be called as part of the request_layout or prepaint phase of element drawing.
    pub fn request_measured_layout<F>(&mut self, style: Style, measure: F) -> LayoutId
    where
        F: Fn(Size<Option<Pixels>>, Size<AvailableSpace>, &mut Window, &mut App) -> Size<Pixels>
            + 'static,
    {
        self.request_keyed_measure(
            &style,
            (),
            |_, _| false,
            move |_, known_dimensions, available_space, _, window, cx| {
                measure(known_dimensions, available_space, window, cx)
            },
        )
    }

    /// Says where the first baseline of the leaf being measured is, from the top of what it
    /// measures: called by a measure function ([`Self::request_measured_layout`]) each time it
    /// measures, for what sets text. Layout then aligns it by that baseline where CSS would
    /// (`align-items: baseline` in a flex row or a grid, and a container's own first baseline,
    /// which is its first child's); a leaf that reports none is aligned by its bottom edge.
    pub fn report_first_baseline(&mut self, baseline: Pixels) {
        self.reported_first_baseline = Some(baseline);
    }

    /// Like [`Self::request_measured_layout`], but `key` must describe everything the size depends
    /// on besides the known dimensions and available space: while it equals the key the element's
    /// node was last measured with, the sizes measured then can be used without calling `measure`
    /// again, and the node doesn't need to be laid out again.
    ///
    /// Do not pass a constant key such as `()` unless the measure function's result truly never
    /// changes for a given available space; use [`Self::request_measured_layout`] instead.
    ///
    /// This method should only be called as part of the request_layout or prepaint phase of element drawing.
    pub fn request_keyed_measured_layout<K, F>(
        &mut self,
        style: Style,
        key: K,
        measure: F,
    ) -> LayoutId
    where
        K: PartialEq + 'static,
        F: Fn(Size<Option<Pixels>>, Size<AvailableSpace>, &mut Window, &mut App) -> Size<Pixels>
            + 'static,
    {
        self.request_keyed_measure(
            &style,
            key,
            |key, previous| key == previous,
            move |_, known_dimensions, available_space, _, window, cx| {
                measure(known_dimensions, available_space, window, cx)
            },
        )
    }

    /// Like [`Self::request_keyed_measured_layout`], but `reuse` decides whether a key measures
    /// the same as the previous one, and `measure` is given the key and whether this is
    /// the node's final measurement rather than a sizing probe.
    pub(crate) fn request_keyed_measure<K, F>(
        &mut self,
        style: &Style,
        key: K,
        reuse: fn(&mut K, &mut K) -> bool,
        measure: F,
    ) -> LayoutId
    where
        K: 'static,
        F: FnMut(
                &K,
                Size<Option<Pixels>>,
                Size<AvailableSpace>,
                bool,
                &mut Window,
                &mut App,
            ) -> Size<Pixels>
            + 'static,
    {
        self.invalidator.debug_assert_prepaint();

        let rem_size = self.rem_size();
        let scale_factor = self.scale_factor();
        let scope = self.element_id_stack.hash();
        self.layout_engine.as_mut().unwrap().request_keyed_measure(
            scope,
            style,
            rem_size,
            scale_factor,
            key,
            reuse,
            measure,
        )
    }

    /// Drops the layout nodes kept from earlier frames, so the next frame builds its
    /// layout tree from scratch.
    #[cfg(test)]
    pub(crate) fn clear_layout_cache(&mut self) {
        self.layout_engine.as_mut().unwrap().clear_layout_cache();
    }

    #[cfg(test)]
    pub(crate) fn layout_node_count(&self) -> usize {
        self.layout_engine.as_ref().unwrap().node_count()
    }

    /// Compute the layout for the given id within the given available space.
    /// This method is called for its side effect, typically by the framework prior to painting.
    /// After calling it, you can request the bounds of the given layout node id or any descendant.
    ///
    /// This method should only be called as part of the prepaint phase of element drawing.
    pub fn compute_layout(
        &mut self,
        layout_id: LayoutId,
        available_space: Size<AvailableSpace>,
        cx: &mut App,
    ) {
        self.invalidator.debug_assert_prepaint();

        let mut layout_engine = self.layout_engine.take().unwrap();
        layout_engine.compute_layout(layout_id, available_space, self, cx);
        self.layout_engine = Some(layout_engine);
    }

    /// Obtain the bounds computed for the given LayoutId relative to the window. This method will usually be invoked by
    /// GPUI itself automatically in order to pass your element its `Bounds` automatically.
    ///
    /// This method should only be called as part of element drawing.
    pub fn layout_bounds(&mut self, layout_id: LayoutId) -> Bounds<Pixels> {
        self.invalidator.debug_assert_prepaint();

        let scale_factor = self.scale_factor();
        let mut bounds = self
            .layout_engine
            .as_mut()
            .unwrap()
            .layout_bounds(layout_id, scale_factor)
            .map(Into::into);
        // Where the element is, a fraction of a pixel and all: a chip in a line of text or a row of a
        // list stands where layout has it, and is snapped as it's painted. What scrolls is offset by
        // whole pixels already (`with_element_offset`).
        bounds.origin += self.element_offset();
        bounds
    }

    /// This method should be called during `prepaint`. You can use
    /// the returned [Hitbox] during `paint` or in an event handler
    /// to determine whether the inserted hitbox was the topmost.
    ///
    /// This method should only be called as part of the prepaint phase of element drawing.
    pub fn insert_hitbox(&mut self, bounds: Bounds<Pixels>, behavior: HitboxBehavior) -> Hitbox {
        self.invalidator.debug_assert_prepaint();

        let loose = self.cut.is_some().then(|| self.content_mask());
        let content_mask = self.shown_mask();
        let id = self.next_hitbox_id;
        self.next_hitbox_id = self.next_hitbox_id.next();
        let hitbox = Hitbox {
            id,
            bounds,
            content_mask,
            behavior,
            paint_scale: self.paint_scale,
            carried: self.carried.clone(),
        };
        self.next_frame.hitboxes.push(hitbox.clone());
        self.next_frame.hitbox_places.push(HitboxPlace {
            within: self.hitbox_within,
            passes: !self.pointer_events,
            scrolls: false,
            loose,
        });
        hitbox
    }

    /// `hitbox`, just inserted, is that of what scrolls: the wheel over it is for nothing behind it.
    pub(crate) fn hitbox_scrolls(&mut self, hitbox: &Hitbox) {
        let at = (self.next_frame.hitboxes.iter()).rposition(|inserted| inserted.id == hitbox.id);
        if let Some(at) = at {
            self.next_frame.hitbox_places[at].scrolls = true;
        }
    }

    /// What `f` prepaints stands in `hitbox`, which is hit wherever one of those in it is that is hit as a box of CSS
    /// ([`HitboxBehavior::Box`]). An element does so of its own children; one made by hand that keeps a hitbox of its own
    /// around a child does it itself.
    pub fn within_hitbox<R>(
        &mut self,
        hitbox: Option<&Hitbox>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let at = hitbox.and_then(|hitbox| {
            (self.next_frame.hitboxes.iter()).rposition(|inserted| inserted.id == hitbox.id)
        });
        let previous = self.hitbox_within;
        self.hitbox_within = at.or(previous);
        let result = f(self);
        self.hitbox_within = previous;
        result
    }

    /// Whether what `f` prepaints hears the pointer, as CSS's `pointer-events` says it: what doesn't lets it through to
    /// what is behind, unless what is in it says it does. `None` leaves it as it is around `f`.
    pub fn with_pointer_events<R>(
        &mut self,
        hears: Option<bool>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = self.pointer_events;
        self.pointer_events = hears.unwrap_or(previous);
        let result = f(self);
        self.pointer_events = previous;
        result
    }

    /// Set a hitbox which will act as a control area of the platform window.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn insert_window_control_hitbox(&mut self, area: WindowControlArea, hitbox: Hitbox) {
        self.invalidator.debug_assert_paint();
        self.next_frame.window_control_hitboxes.push((area, hitbox));
    }

    /// Sets the key context for the current element. This context will be used to translate
    /// keybindings into actions.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn set_key_context(&mut self, context: KeyContext) {
        self.invalidator.debug_assert_paint();
        self.next_frame.dispatch_tree.set_key_context(context);
    }

    /// Sets the focus handle for the current element. This handle will be used to manage focus state
    /// and keyboard event dispatch for the element.
    ///
    /// This method should only be called as part of the prepaint phase of element drawing.
    pub fn set_focus_handle(&mut self, focus_handle: &FocusHandle, _: &App) {
        self.invalidator.debug_assert_prepaint();
        if focus_handle.is_focused(self) {
            self.next_frame.focus = Some(focus_handle.id);
        }
        self.next_frame.dispatch_tree.set_focus_id(focus_handle.id);
    }

    /// Sets the view id for the current element, which will be used to manage view caching.
    ///
    /// This method should only be called as part of element prepaint. We plan on removing this
    /// method eventually when we solve some issues that require us to construct editor elements
    /// directly instead of always using editors via views.
    pub fn set_view_id(&mut self, view_id: EntityId) {
        self.invalidator.debug_assert_prepaint();
        self.next_frame.dispatch_tree.set_view_id(view_id);
    }

    /// Get the entity ID for the currently rendering view
    pub fn current_view(&self) -> EntityId {
        self.invalidator.debug_assert_paint_or_prepaint();
        self.rendered_entity_stack.last().copied().unwrap()
    }

    #[inline]
    pub(crate) fn with_rendered_view<R>(
        &mut self,
        id: EntityId,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.rendered_entity_stack.push(id);
        let result = f(self);
        self.rendered_entity_stack.pop();
        result
    }

    /// Executes the provided function with the specified image cache.
    pub fn with_image_cache<F, R>(&mut self, image_cache: Option<AnyImageCache>, f: F) -> R
    where
        F: FnOnce(&mut Self) -> R,
    {
        if let Some(image_cache) = image_cache {
            self.image_cache_stack.push(image_cache);
            let result = f(self);
            self.image_cache_stack.pop();
            result
        } else {
            f(self)
        }
    }

    /// Sets an input handler, such as [`ElementInputHandler`][element_input_handler], which interfaces with the
    /// platform to receive textual input with proper integration with concerns such
    /// as IME interactions. This handler will be active for the upcoming frame until the following frame is
    /// rendered.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    ///
    /// [element_input_handler]: crate::ElementInputHandler
    pub fn handle_input(
        &mut self,
        focus_handle: &FocusHandle,
        input_handler: impl InputHandler,
        cx: &App,
    ) {
        self.invalidator.debug_assert_paint();

        if focus_handle.is_focused(self) {
            let cx = self.to_async(cx);
            self.next_frame.input_handlers.push(Some(
                PlatformInputHandler::new(cx, Box::new(input_handler)).with_focus(focus_handle.id),
            ));
        }
    }

    /// Notifies native text services that the focused component's text changed.
    ///
    /// Text components should call this after application-driven edits, in addition
    /// to notifying GPUI to redraw. Unfocused or unregistered components are ignored.
    pub fn notify_text_input_changed(&self, focus_handle: &FocusHandle) {
        if self.focused_text_input == Some(focus_handle.id) && focus_handle.is_focused(self) {
            self.platform_window
                .text_input_state_changed(TextInputStateChange::ContentChanged);
        }
    }

    /// Notifies native text services that the focused component's selection changed.
    ///
    /// Text components should call this after application-driven selection changes,
    /// in addition to notifying GPUI to redraw.
    pub fn notify_text_selection_changed(&self, focus_handle: &FocusHandle) {
        if self.focused_text_input == Some(focus_handle.id) && focus_handle.is_focused(self) {
            self.platform_window
                .text_input_state_changed(TextInputStateChange::SelectionChanged);
        }
    }

    /// Forwards the focused input handler's [`TextInputConfiguration`] to the
    /// platform window when it differs from the last forwarded value. With no
    /// input handler the default configuration applies, so a field's
    /// preferences don't outlive its focus.
    fn apply_text_input_configuration(&mut self, cx: &mut App) {
        let configuration = match self.platform_window.take_input_handler() {
            Some(mut input_handler) => {
                let configuration = input_handler.text_input_configuration(self, cx);
                self.platform_window.set_input_handler(input_handler);
                configuration
            }
            None => TextInputConfiguration::default(),
        };
        if self.last_text_input_configuration.as_ref() != Some(&configuration) {
            self.platform_window
                .set_text_input_configuration(configuration.clone());
            self.last_text_input_configuration = Some(configuration);
        }
    }

    /// Register a mouse event listener on the window for the next frame. The type of event
    /// is determined by the first parameter of the given listener. When the next frame is rendered
    /// the listener will be cleared.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn on_mouse_event<Event: MouseEvent>(
        &mut self,
        mut listener: impl FnMut(&Event, DispatchPhase, &mut Window, &mut App) + 'static,
    ) {
        self.invalidator.debug_assert_paint();

        self.next_frame.mouse_listeners.push(Some(Box::new(
            move |event: &dyn Any, phase: DispatchPhase, window: &mut Window, cx: &mut App| {
                if let Some(event) = event.downcast_ref() {
                    listener(event, phase, window, cx)
                }
            },
        )));
    }

    /// Paints `paint` as if in the element around the one being painted, which then hears its keys.
    pub(crate) fn in_dispatch_parent(&mut self, paint: impl FnOnce(&mut Window)) {
        let Some(node) = self.next_frame.dispatch_tree.active_node_id() else {
            return paint(self);
        };
        let parent = self.next_frame.dispatch_tree.parent_of(node);
        self.next_frame.dispatch_tree.set_active_node(parent);
        paint(self);
        self.next_frame.dispatch_tree.set_active_node(node);
    }

    /// Register a key event listener on this node for the next frame. The type of event
    /// is determined by the first parameter of the given listener. When the next frame is rendered
    /// the listener will be cleared.
    ///
    /// This is a fairly low-level method, so prefer using event handlers on elements unless you have
    /// a specific need to register a listener yourself.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn on_key_event<Event: KeyEvent>(
        &mut self,
        listener: impl Fn(&Event, DispatchPhase, &mut Window, &mut App) + 'static,
    ) {
        self.invalidator.debug_assert_paint();

        self.next_frame.dispatch_tree.on_key_event(Rc::new(
            move |event: &dyn Any, phase, window: &mut Window, cx: &mut App| {
                if let Some(event) = event.downcast_ref::<Event>() {
                    listener(event, phase, window, cx)
                }
            },
        ));
    }

    /// Register a modifiers changed event listener on the window for the next frame.
    ///
    /// This is a fairly low-level method, so prefer using event handlers on elements unless you have
    /// a specific need to register a global listener.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn on_modifiers_changed(
        &mut self,
        listener: impl Fn(&ModifiersChangedEvent, &mut Window, &mut App) + 'static,
    ) {
        self.invalidator.debug_assert_paint();

        self.next_frame.dispatch_tree.on_modifiers_changed(Rc::new(
            move |event: &ModifiersChangedEvent, window: &mut Window, cx: &mut App| {
                listener(event, window, cx)
            },
        ));
    }

    /// Register a listener to be called when the given focus handle or one of its descendants receives focus.
    /// This does not fire if the given focus handle - or one of its descendants - was previously focused.
    /// Returns a subscription and persists until the subscription is dropped.
    pub fn on_focus_in(
        &mut self,
        handle: &FocusHandle,
        cx: &mut App,
        mut listener: impl FnMut(&mut Window, &mut App) + 'static,
    ) -> Subscription {
        let focus_id = handle.id;
        let (subscription, activate) =
            self.new_focus_listener(Box::new(move |event, window, cx| {
                if event.is_focus_in(focus_id) {
                    listener(window, cx);
                }
                true
            }));
        cx.defer(move |_| activate());
        subscription
    }

    /// Register a listener to be called when the given focus handle or one of its descendants loses focus.
    /// Returns a subscription and persists until the subscription is dropped.
    pub fn on_focus_out(
        &mut self,
        handle: &FocusHandle,
        cx: &mut App,
        mut listener: impl FnMut(FocusOutEvent, &mut Window, &mut App) + 'static,
    ) -> Subscription {
        let focus_id = handle.id;
        let (subscription, activate) =
            self.new_focus_listener(Box::new(move |event, window, cx| {
                if let Some(blurred_id) = event.previous_focus_path.last().copied()
                    && event.is_focus_out(focus_id)
                {
                    let event = FocusOutEvent {
                        blurred: WeakFocusHandle {
                            id: blurred_id,
                            handles: Arc::downgrade(&cx.focus_handles),
                        },
                    };
                    listener(event, window, cx)
                }
                true
            }));
        cx.defer(move |_| activate());
        subscription
    }

    pub(crate) fn reset_cursor_style(&self, cx: &mut App) {
        // Set the cursor only if we're the active window.
        if self.is_window_hovered() {
            // A drag can start before the next paint records its cursor in the frame.
            let style = cx
                .active_drag_cursor_style()
                .or_else(|| self.middle_scroll.as_ref().map(|scroll| scroll.cursor()))
                .or_else(|| self.rendered_frame.cursor_style(self))
                .unwrap_or(CursorStyle::Arrow);
            cx.platform.set_cursor_style(style);
        }
    }

    /// Dispatch a given keystroke as though the user had typed it.
    /// You can create a keystroke with Keystroke::parse("").
    pub fn dispatch_keystroke(&mut self, keystroke: Keystroke, cx: &mut App) -> bool {
        let keystroke = keystroke.with_simulated_ime();
        let result = self.dispatch_event(
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            }),
            cx,
        );
        if !result.propagate {
            return true;
        }

        if let Some(input) = keystroke.key_char
            && let Some(mut input_handler) = self.platform_window.take_input_handler()
        {
            input_handler.dispatch_input(&input, self, cx);
            self.platform_window.set_input_handler(input_handler);
            return true;
        }

        false
    }

    /// Return a key binding string for an action, to display in the UI. Uses the highest precedence
    /// binding for the action (last binding added to the keymap).
    pub fn keystroke_text_for(&self, action: &dyn Action, cx: &App) -> String {
        self.highest_precedence_binding_for_action(action)
            .map(|binding| {
                binding
                    .keystrokes()
                    .iter()
                    .map(|keystroke| keystroke.display(cx.platform_info().os).to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_else(|| action.name().to_string())
    }

    /// Hears `event` as the platform gives it. What a trackpad scrolls is held for the frame, where the display says when it
    /// shows one: the elements hear one step for each, to where the fingers were at one moment. All else is
    /// [dispatched](Self::dispatch_event) at once, what was scrolled before it first.
    pub fn hear_input(&mut self, event: PlatformInput, cx: &mut App) -> DispatchEventResult {
        match event {
            PlatformInput::Scroll(event)
                if self.display_time.get().is_some() && self.held_scroll.holds(&event) =>
            {
                self.held_scroll.hears(event);
                self.scroll_held.set(true);
                // As input that changes something does, though it does so with the frame.
                self.input_rate_tracker.borrow_mut().record_input();
                self.platform_window.schedule_frame();
                self.invalidator.wake_platform();
                DispatchEventResult {
                    propagate: false,
                    default_prevented: false,
                }
            }
            event => {
                // A pointer that only shakes under the fingers stops nothing.
                let stays = matches!(
                    event,
                    PlatformInput::MouseMove(_) | PlatformInput::MousePressure(_)
                );
                if !stays && self.held_scroll.is_moving() {
                    let steps = self.held_scroll.rest();
                    self.scroll_by(steps, cx);
                }
                self.dispatch_event(event, cx)
            }
        }
    }

    /// Has the elements hear what was held of a trackpad's scrolling.
    fn scroll_by(&mut self, steps: Vec<crate::ScrollEvent>, cx: &mut App) {
        self.scroll_held.set(self.held_scroll.is_moving());
        for step in steps {
            self.dispatch_event(PlatformInput::Scroll(step), cx);
        }
    }

    /// Dispatch a mouse, keyboard, or touch event on the window.
    #[profiling::function]
    pub fn dispatch_event(&mut self, event: PlatformInput, cx: &mut App) -> DispatchEventResult {
        match &event {
            PlatformInput::MouseMove(moved) if self.holds_moves(moved, cx) => {
                (self.mouse_position, self.modifiers) = (moved.position, moved.modifiers);
                self.keeping.moved = Some(moved.clone());
                return DispatchEventResult {
                    propagate: true,
                    default_prevented: false,
                };
            }
            // A newer one is all a move that was held has to say.
            PlatformInput::MouseMove(moved) if moved.pressed_button.is_none() => {
                self.keeping.moved = None;
            }
            PlatformInput::Scroll(_) => {
                self.keeping.wheeled_at = Some(cx.background_executor().clock_now());
            }
            _ => self.hears_held_move(cx),
        }
        self.hears(event, cx)
    }

    /// Whether a move of the pointer waits, as what a box holds goes by under it: heard, all of that would be drawn anew where
    /// it is, for each frame of the scroll. What it is over is lit all the same, by each frame, and it is heard once that
    /// rests, or before anything else is.
    fn holds_moves(&self, moved: &MouseMoveEvent, cx: &App) -> bool {
        self.slides_by_hand(cx)
            && moved.pressed_button.is_none()
            && !cx.has_active_drag()
            && self.captured_hitbox.is_none()
            && self.middle_scroll.is_none()
    }

    pub(crate) fn hears_held_move(&mut self, cx: &mut App) {
        if let Some(moved) = self.keeping.moved.take() {
            self.hears(PlatformInput::MouseMove(moved), cx);
        }
    }

    fn hears(&mut self, event: PlatformInput, cx: &mut App) -> DispatchEventResult {
        #[cfg(feature = "profiler")]
        self.window_profiler.begin_input(event.kind_name());
        match event {
            PlatformInput::Scroll(_) => {}
            PlatformInput::MouseMove(_)
            | PlatformInput::MouseUp(_)
            | PlatformInput::MouseExited(_)
            | PlatformInput::ModifiersChanged(_) => self.settle_in_sight(cx),
            _ => self.settle(cx),
        }
        match &event {
            PlatformInput::MouseDown(down) => self.settle_moving(down.position, cx),
            PlatformInput::MouseUp(up) => self.settle_moving(up.position, cx),
            PlatformInput::Touch(touch) => self.settle_moving(touch.position, cx),
            _ => {}
        }
        if matches!(
            event,
            PlatformInput::MouseDown(_)
                | PlatformInput::MouseUp(_)
                | PlatformInput::Touch(_)
                | PlatformInput::KeyDown(_)
                | PlatformInput::KeyUp(_)
        ) {
            crate::executor::pressed();
            if !matches!(event, PlatformInput::KeyUp(_)) {
                crate::executor::counts_a_press();
            }
        }
        self.press_came(&event, cx);
        if self.middle_scroll_hears(&event, cx) {
            #[cfg(feature = "profiler")]
            self.window_profiler.end_input(false);
            return DispatchEventResult {
                propagate: false,
                default_prevented: true,
            };
        }
        let update_count_before = self.invalidator.update_count();
        // Track input modality for focus-visible styling. Hover doesn't go by it: it stays through typing.
        let old_modality = self.last_input_modality;
        self.last_input_modality = match &event {
            PlatformInput::KeyDown(_) => InputModality::Keyboard,
            // A file dragged in from another app comes with no mouse moves of its own.
            PlatformInput::MouseMove(_)
            | PlatformInput::MouseDown(_)
            | PlatformInput::FileDrop(_) => InputModality::Mouse,
            PlatformInput::Touch(_) => InputModality::Touch,
            _ => self.last_input_modality,
        };
        let was_keyed = self.keyed_since_press;
        match &event {
            PlatformInput::KeyDown(_) => self.keyed_since_press = true,
            PlatformInput::Touch(_) => self.keyed_since_press = false,
            _ => {}
        }
        // Moving by Tab ends at a press, or at a key that isn't it.
        match &event {
            PlatformInput::KeyDown(key) if key.keystroke.key == "tab" => {}
            PlatformInput::KeyDown(_) | PlatformInput::MouseDown(_) | PlatformInput::Touch(_) => {
                self.tabbing = false
            }
            _ => {}
        }
        if self.last_input_modality != old_modality || self.keyed_since_press != was_keyed {
            self.draw_what_changed();
        }

        match &event {
            PlatformInput::MouseDown(_) => self.keeping.pressing = true,
            PlatformInput::MouseUp(_) => self.keeping.pressing = false,
            PlatformInput::MouseMove(moved) => {
                self.keeping.pressing = moved.pressed_button.is_some()
            }
            _ => {}
        }

        // Handlers may set this to false by calling `stop_propagation`.
        cx.propagate_event = true;
        // Handlers may set this to true by calling `prevent_default`.
        self.default_prevented = false;

        let event = match event {
            // Track the mouse position with our own state, since accessing the platform
            // API for the mouse position can only occur on the main thread.
            PlatformInput::MouseMove(mouse_move) => {
                self.mouse_position = mouse_move.position;
                self.modifiers = mouse_move.modifiers;
                PlatformInput::MouseMove(mouse_move)
            }
            PlatformInput::MouseDown(mouse_down) => {
                self.mouse_position = mouse_down.position;
                self.modifiers = mouse_down.modifiers;
                PlatformInput::MouseDown(mouse_down)
            }
            PlatformInput::MouseUp(mouse_up) => {
                self.mouse_position = mouse_up.position;
                self.modifiers = mouse_up.modifiers;
                PlatformInput::MouseUp(mouse_up)
            }
            PlatformInput::MousePressure(mouse_pressure) => {
                PlatformInput::MousePressure(mouse_pressure)
            }
            PlatformInput::MouseExited(mouse_exited) => {
                self.modifiers = mouse_exited.modifiers;
                PlatformInput::MouseExited(mouse_exited)
            }
            PlatformInput::ModifiersChanged(modifiers_changed) => {
                self.modifiers = modifiers_changed.modifiers;
                self.capslock = modifiers_changed.capslock;
                PlatformInput::ModifiersChanged(modifiers_changed)
            }
            PlatformInput::Scroll(scroll_wheel) => {
                self.mouse_position = scroll_wheel.position;
                self.modifiers = scroll_wheel.modifiers;
                self.scrolled += scroll_wheel.delta.pixel_delta(px(20.));
                PlatformInput::Scroll(scroll_wheel)
            }
            PlatformInput::Pinch(pinch) => {
                self.mouse_position = pinch.position;
                self.modifiers = pinch.modifiers;
                PlatformInput::Pinch(pinch)
            }
            // Translate dragging and dropping of external files from the operating system
            // to internal drag and drop events.
            PlatformInput::FileDrop(file_drop) => match file_drop {
                FileDropEvent::Entered { position, paths } => self.dragged_in(position, paths, cx),
                FileDropEvent::TextEntered { position, text } => {
                    self.dragged_in(position, text, cx)
                }
                FileDropEvent::Pending { position } => {
                    self.mouse_position = position;
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Modifiers::default(),
                    })
                }
                FileDropEvent::Submit { position } => {
                    cx.activate(true);
                    self.mouse_position = position;
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    })
                }
                FileDropEvent::Exited => {
                    if !cx.hand_restored_drag_to_platform(self.handle.window_id()) {
                        cx.active_drag.take();
                    }
                    self.refresh_whole();
                    PlatformInput::FileDrop(FileDropEvent::Exited)
                }
                FileDropEvent::Ended => {
                    cx.end_platform_drag(self.handle.window_id());
                    self.refresh_whole();
                    PlatformInput::FileDrop(FileDropEvent::Ended)
                }
            },
            PlatformInput::Touch(touch) => PlatformInput::Touch(touch),
            PlatformInput::LongPress(long_press) => {
                self.mouse_position = if long_press.phase == crate::TouchPhase::Started {
                    long_press.start_position
                } else {
                    long_press.position
                };
                if long_press.phase == crate::TouchPhase::Started {
                    self.long_press_capture = None;
                }
                PlatformInput::LongPress(long_press)
            }
            PlatformInput::TouchDrag(touch_drag) => {
                self.mouse_position = touch_drag.start_position;
                PlatformInput::TouchDrag(touch_drag)
            }
            PlatformInput::BackGesture(back) => {
                self.mouse_position = back.start_position;
                PlatformInput::BackGesture(back)
            }
            PlatformInput::KeyDown(_) | PlatformInput::KeyUp(_) => event,
        };

        if let Some(any_mouse_event) = event.mouse_event() {
            self.dispatch_mouse_event(any_mouse_event, cx);
            // Heard by nothing that takes the focus, a browser's takes it from what has it.
            if std::mem::take(&mut self.hearing_press)
                && !self.default_prevented
                && std::mem::take(&mut self.keyed_since_press)
            {
                self.draw_what_changed();
            }
        } else if let Some(any_key_event) = event.keyboard_event() {
            self.dispatch_key_event(any_key_event, cx);
        } else if let Some(touch_event) = event.touch_event() {
            self.dispatch_touch_event(touch_event, cx);
        }
        if let PlatformInput::LongPress(long_press) = &event {
            match long_press.phase {
                crate::TouchPhase::Started if !self.default_prevented => {
                    self.long_press_capture = None;
                }
                crate::TouchPhase::Ended | crate::TouchPhase::Cancelled => {
                    self.long_press_capture = None;
                }
                crate::TouchPhase::Started | crate::TouchPhase::Moved => {}
            }
        }

        // Must run after the move is dispatched: the platform owns the gesture afterwards, so this
        // is the last chance for drag listeners to see the pointer leave and reset their state.
        self.promote_external_drag_to_platform(&event, cx);

        let caused_invalidation = self.invalidator.update_count() > update_count_before;
        if caused_invalidation {
            self.input_rate_tracker.borrow_mut().record_input();
        }
        #[cfg(feature = "profiler")]
        self.window_profiler.end_input(caused_invalidation);

        DispatchEventResult {
            propagate: cx.propagate_event,
            default_prevented: self.default_prevented,
        }
    }

    /// What another app drags in becomes the active drag, and the mouse move it comes with.
    fn dragged_in<T: Render + Clone>(
        &mut self,
        position: Point<Pixels>,
        dragged: T,
        cx: &mut App,
    ) -> PlatformInput {
        self.mouse_position = position;
        let source_window = self.handle.window_id();
        if !cx.restore_platform_drag(source_window) && cx.active_drag.is_none() {
            cx.active_drag = Some(AnyDrag {
                value: Arc::new(dragged.clone()),
                view: cx.new(|_| dragged).into(),
                cursor_offset: position,
                cursor_style: None,
                external_payload_source: None,
            });
        }
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        })
    }

    /// Hands a drag to the system, for other apps to take: one of the app's own, or that of something it shows, as the
    /// pointer leaves the window with its button down. Whether the system took it; the button let go is then the
    /// system's to hear, and [`FileDropEvent::Ended`] what says it is over.
    pub fn drag_out(&self, payload: &crate::ExternalDragPayload) -> bool {
        self.platform_window.can_start_external_drag()
            && self.platform_window.start_external_drag(payload)
    }

    fn promote_external_drag_to_platform(&mut self, event: &PlatformInput, cx: &mut App) {
        let PlatformInput::MouseMove(mouse_move) = event else {
            return;
        };
        if mouse_move.pressed_button != Some(MouseButton::Left) {
            return;
        }
        if Bounds::new(Point::default(), self.viewport_size).contains(&mouse_move.position) {
            return;
        }
        if !self.platform_window.can_start_external_drag() {
            return;
        }
        let Some(payload_source) = cx
            .active_drag
            .as_mut()
            .and_then(|drag| drag.external_payload_source.take())
        else {
            return;
        };
        let Some(payload) = payload_source(self, cx) else {
            return;
        };
        if self.platform_window.start_external_drag(&payload)
            && cx.hand_active_drag_to_platform(self.handle.window_id())
        {
            self.refresh_whole();
        }
    }

    /// Whether recognized touch pans may use the platform's predicted touch
    /// positions ([`TouchEvent::predicted_position`]) to compensate for input
    /// latency. Defaults to true.
    pub fn touch_prediction_enabled(&self) -> bool {
        self.touch_prediction_enabled
    }

    /// Sets whether recognized touch pans may use the platform's predicted
    /// touch positions. Disabling drops [`TouchEvent::predicted_position`]
    /// before gesture recognition, so pans track only raw touch positions.
    pub fn set_touch_prediction_enabled(&mut self, enabled: bool) {
        self.touch_prediction_enabled = enabled;
    }

    /// Runs the portable gesture recognizer over a raw touch event and
    /// dispatches whatever it resolves (scroll steps, synthesized taps)
    /// through the ordinary mouse-event path.
    fn dispatch_touch_event(&mut self, event: &TouchEvent, cx: &mut App) {
        let mut event = event.clone();
        if !self.touch_prediction_enabled {
            event.predicted_position = None;
        }
        let recognized_gestures = self.touch_gestures.handle_event(&event);
        if event.phase == crate::TouchPhase::Started
            && let Some(touch_drag) = self.touch_gestures.offer_touch_drag(event.id)
        {
            self.dispatch_recognized_touch_gesture(touch_drag, cx);
        }
        if event.phase == crate::TouchPhase::Started
            && self.touch_gestures.pending_long_press().is_some()
        {
            self.long_press_capture = None;
        }
        let mut tapped = false;
        for gesture in recognized_gestures {
            tapped |= matches!(gesture, RecognizedTouchGesture::Tap { .. });
            self.dispatch_recognized_touch_gesture(gesture, cx);
        }
        if event.phase == crate::TouchPhase::Started {
            self.schedule_long_press_timer(cx);
        } else if self.touch_gestures.pending_long_press().is_none() {
            self.long_press_timer.take();
        }
        // The platform's touch-release handler may inspect the input handler
        // as soon as this dispatch returns (the web platform decides virtual
        // keyboard visibility there, inside the user gesture). Input handlers
        // are registered during draw, so draw now to make them reflect any
        // focus change the tap just caused.
        if tapped && self.invalidator.is_dirty() {
            self.draw(cx).clear(cx);
        }
        if self.touch_gestures.has_momentum() {
            self.schedule_touch_momentum_tick();
        }
    }

    fn dispatch_recognized_touch_gesture(&mut self, gesture: RecognizedTouchGesture, cx: &mut App) {
        match gesture {
            RecognizedTouchGesture::Scroll(scroll_wheel) => {
                self.mouse_position = scroll_wheel.position;
                cx.propagate_event = true;
                self.dispatch_mouse_event(&scroll_wheel, cx);
            }
            RecognizedTouchGesture::Tap { down, up } => {
                self.mouse_position = up.position;
                // The pointer comes first, as a browser has a tap: what shows as it does can be tapped.
                let comes = MouseMoveEvent {
                    position: down.position,
                    pressed_button: None,
                    modifiers: down.modifiers,
                };
                cx.propagate_event = true;
                self.dispatch_mouse_event(&comes, cx);
                cx.propagate_event = true;
                self.dispatch_mouse_event(&down, cx);
                cx.propagate_event = true;
                self.dispatch_mouse_event(&up, cx);
            }
            RecognizedTouchGesture::TouchDrag(touch_drag) => {
                self.mouse_position = touch_drag.start_position;
                cx.propagate_event = true;
                self.default_prevented = false;
                let started = touch_drag.phase == crate::TouchPhase::Started;
                self.dispatch_mouse_event(&touch_drag, cx);
                if started {
                    self.touch_gestures
                        .resolve_touch_drag(self.default_prevented);
                }
            }
            RecognizedTouchGesture::LongPress(long_press) => {
                self.mouse_position = if long_press.phase == crate::TouchPhase::Started {
                    long_press.start_position
                } else {
                    long_press.position
                };
                cx.propagate_event = true;
                self.default_prevented = false;
                let started = long_press.phase == crate::TouchPhase::Started;
                let ended = matches!(
                    long_press.phase,
                    crate::TouchPhase::Ended | crate::TouchPhase::Cancelled
                );
                self.dispatch_mouse_event(&long_press, cx);
                if started {
                    let claimed = self.default_prevented;
                    self.touch_gestures.resolve_long_press(claimed);
                    if !claimed {
                        self.long_press_capture = None;
                    }
                }
                if ended {
                    self.long_press_capture = None;
                }
            }
        }
    }

    fn schedule_long_press_timer(&mut self, cx: &mut App) {
        self.long_press_timer.take();
        let Some((touch_id, duration)) = self.touch_gestures.pending_long_press() else {
            return;
        };
        self.long_press_timer = Some(self.spawn(cx, async move |cx| {
            cx.background_executor.timer(duration).await;
            cx.update(move |window, cx| {
                window.long_press_timer.take();
                if let Some(gesture) = window.touch_gestures.offer_long_press(touch_id) {
                    window.dispatch_recognized_touch_gesture(gesture, cx);
                }
            })
            .with_context(|| {
                format!(
                    "handling long-press timer for window {:?}",
                    cx.window_handle().window_id()
                )
            })
            .log_err();
        }));
    }

    fn schedule_touch_momentum_tick(&mut self) {
        self.on_next_frame(|window, cx| {
            if let Some(gesture) = window.touch_gestures.tick_momentum() {
                window.dispatch_recognized_touch_gesture(gesture, cx);
            }
            if window.touch_gestures.has_momentum() {
                window.schedule_touch_momentum_tick();
            }
        });
    }

    fn dispatch_mouse_event(&mut self, event: &dyn Any, cx: &mut App) {
        // A press goes to what is there now, as a key does: one that comes with the pointer finds what its coming showed.
        if event.is::<crate::MouseDownEvent>() && self.invalidator.is_dirty() {
            self.draw(cx).clear(cx);
        }
        self.hearing_press = event.is::<crate::MouseDownEvent>();
        self.mouse_hit_test = self.rendered_frame.hit_test(self.mouse_position());

        #[cfg(any(feature = "inspector", debug_assertions))]
        if self.is_inspector_picking(cx) {
            self.reset_cursor_style(cx);
            self.handle_inspector_mouse_event(event, cx);
            // When inspector is picking, all other mouse handling is skipped.
            return;
        }

        let focus = self.focus_generation;
        if event.is::<crate::MouseDownEvent>() {
            self.scrolls_by_key.press_starts();
        }
        let mut mouse_listeners = mem::take(&mut self.rendered_frame.mouse_listeners);

        // Capture phase, events bubble from back to front. Handlers for this phase are used for
        // special purposes, such as detecting events outside of a given Bounds.
        for listener in &mut mouse_listeners {
            let listener = listener.as_mut().unwrap();
            crate::touched::begin();
            listener(event, DispatchPhase::Capture, self, cx);
            if !cx.propagate_event {
                break;
            }
        }

        // Bubble phase, where most normal handlers do their work.
        if cx.propagate_event {
            for listener in mouse_listeners.iter_mut().rev() {
                let listener = listener.as_mut().unwrap();
                crate::touched::begin();
                listener(event, DispatchPhase::Bubble, self, cx);
                if !cx.propagate_event {
                    break;
                }
            }
        }

        self.rendered_frame.mouse_listeners = mouse_listeners;
        if event.is::<crate::MouseDownEvent>() {
            // Pressed where nothing takes the focus, what had it lets go of it, as in a browser. What takes it, or means
            // to leave it where it is, prevents the default; and a window is moved by its bar with the focus kept.
            let moves_the_window = (self.rendered_frame.window_control_hitboxes.iter())
                .any(|(_, hitbox)| self.mouse_hit_test.ids.contains(&hitbox.id));
            if cx.propagate_event
                && !self.default_prevented
                && self.focus.is_some()
                && self.focus_generation == focus
                && !moves_the_window
            {
                self.blur(cx);
            }
            self.scrolls_by_key.pressed(self.focus_generation);
            if let Some(down) = event.downcast_ref::<crate::MouseDownEvent>()
                && down.button == MouseButton::Middle
                && cx.propagate_event
            {
                // What takes the focus prevents the default, so only one kept to itself starts none.
                self.middle_scroll_starts(down.position, cx);
            }
        }

        if cx.has_active_drag() {
            if event.is::<MouseMoveEvent>() {
                // If this was a mouse move event, redraw the window so that the
                // active drag can follow the mouse cursor.
                self.refresh_whole();
            } else if event.is::<MouseUpEvent>() {
                // If this was a mouse up event, cancel the active drag and redraw
                // the window.
                cx.active_drag = None;
                self.refresh_whole();
            }
        }

        // Auto-release pointer capture on mouse up
        if event.is::<MouseUpEvent>() && self.captured_hitbox.is_some() {
            self.captured_hitbox = None;
        }

        // Runs after the listeners so that a drag they start takes effect in this event. Resolving
        // the cursor any earlier would briefly select whatever is under the pointer instead.
        self.reset_cursor_style(cx);
    }

    // If modifiers are not excessive (e.g. AltGr), and the input handler is accepting text input,
    // we prefer the text input over bindings.
    fn input_preference(&mut self, event: &dyn Any, cx: &mut App) -> InputPreference {
        let prefer_character_input = event
            .downcast_ref::<KeyDownEvent>()
            .is_some_and(|key_down_event| key_down_event.prefer_character_input);
        if !prefer_character_input {
            return InputPreference::KeyBindings;
        }
        if self.accepts_text_input(cx) {
            InputPreference::CharacterInput
        } else {
            InputPreference::KeyBindings
        }
    }

    /// Whether what has the focus is typed in.
    fn accepts_text_input(&mut self, cx: &mut App) -> bool {
        let Some(mut input_handler) = self.platform_window.take_input_handler() else {
            return false;
        };
        let accepts_text_input = input_handler.accepts_text_input(self, cx);
        self.platform_window.set_input_handler(input_handler);
        accepts_text_input
    }

    fn dispatch_key_event(&mut self, event: &dyn Any, cx: &mut App) {
        // A key let go of brings nothing new to draw, and comes right after the press where a person is quick or a tool
        // presses it: the frame drawn to hear it is the press', and is shown as it is, with no wait for what it asked to be
        // drawn after it; nor is another drawn for the next key let go of.
        let let_go = event.is::<crate::KeyUpEvent>() || event.is::<ModifiersChangedEvent>();
        if self.invalidator.is_dirty() && !(let_go && self.unshown.get()) {
            self.draw(cx).clear(cx);
            let more =
                self.invalidator.is_dirty() || !self.next_frame_callbacks.borrow().is_empty();
            self.unshown.set(let_go && more && self.needs_present.get());
        }

        let node_id = self.focus_node_id_in_rendered_frame(self.focus);
        let dispatch_path = self.rendered_frame.dispatch_tree.dispatch_path(node_id);

        let mut keystroke: Option<Keystroke> = None;

        if let Some(event) = event.downcast_ref::<ModifiersChangedEvent>() {
            if event.modifiers.number_of_modifiers() == 0
                && self.pending_modifier.modifiers.number_of_modifiers() == 1
                && !self.pending_modifier.saw_other_input
            {
                let key = match self.pending_modifier.modifiers {
                    modifiers if modifiers.shift => Some("shift"),
                    modifiers if modifiers.control => Some("control"),
                    modifiers if modifiers.alt => Some("alt"),
                    modifiers if modifiers.platform => Some("platform"),
                    modifiers if modifiers.function => Some("function"),
                    _ => None,
                };
                if let Some(key) = key {
                    keystroke = Some(Keystroke {
                        key: key.to_string(),
                        key_char: None,
                        modifiers: Modifiers::default(),
                    });
                }
            }

            if self.pending_modifier.modifiers.number_of_modifiers() == 0
                && event.modifiers.number_of_modifiers() == 1
            {
                self.pending_modifier.saw_other_input = false
            } else if event.modifiers.number_of_modifiers() > 1 {
                self.pending_modifier.saw_other_input = true
            }
            self.pending_modifier.modifiers = event.modifiers
        } else if let Some(key_down_event) = event.downcast_ref::<KeyDownEvent>() {
            self.pending_modifier.saw_other_input = true;
            keystroke = Some(key_down_event.keystroke.clone());
            if key_down_event.keystroke.key_char.is_some()
                && matches!(
                    cx.cursor_hide_mode,
                    CursorHideMode::OnTyping | CursorHideMode::OnTypingAndAction
                )
            {
                cx.platform.hide_cursor_until_mouse_moves();
            }
        }

        let Some(keystroke) = keystroke else {
            self.finish_dispatch_key_event(
                event,
                None,
                InputPreference::KeyBindings,
                dispatch_path,
                self.context_stack(),
                cx,
            );
            return;
        };

        let input_preference = self.input_preference(event, cx);

        cx.propagate_event = true;
        self.dispatch_keystroke_interceptors(
            &keystroke,
            input_preference,
            self.context_stack(),
            cx,
        );
        if !cx.propagate_event {
            self.finish_dispatch_key_event(
                event,
                Some(&keystroke),
                input_preference,
                dispatch_path,
                self.context_stack(),
                cx,
            );
            return;
        }

        let mut currently_pending = self.pending_input.take().unwrap_or_default();
        if currently_pending.focus.is_some() && currently_pending.focus != self.focus {
            currently_pending = PendingInput::default();
        }

        let match_result = self.rendered_frame.dispatch_tree.dispatch_key(
            currently_pending.keystrokes,
            keystroke.clone(),
            &dispatch_path,
        );

        if !match_result.to_replay.is_empty() {
            self.replay_pending_input(match_result.to_replay, cx);
            cx.propagate_event = true;
        }

        if !match_result.pending.is_empty() {
            let previous_timeout = currently_pending.timeout.take();
            currently_pending.keystrokes = match_result.pending;
            currently_pending.focus = self.focus;

            let text_input_requires_timeout = event
                .downcast_ref::<KeyDownEvent>()
                .filter(|key_down| key_down.keystroke.key_char.is_some())
                .and_then(|_| self.platform_window.take_input_handler())
                .map_or(false, |mut input_handler| {
                    let accepts = input_handler.accepts_text_input(self, cx);
                    self.platform_window.set_input_handler(input_handler);
                    accepts
                });

            let standalone_modifier = matches!(currently_pending.keystrokes.as_slice(), [keystroke] if keystroke.is_modifier_key());
            let needs_timeout = previous_timeout.is_some()
                || match_result.pending_has_binding
                || text_input_requires_timeout
                || standalone_modifier;
            currently_pending.timeout = if needs_timeout {
                match previous_timeout {
                    Some(mut timeout) if timeout.is_paused() => {
                        timeout.reset_duration(PENDING_INPUT_TIMEOUT);
                        Some(timeout)
                    }
                    previous_timeout => {
                        drop(previous_timeout);
                        Some(self.new_pending_input_timeout(PENDING_INPUT_TIMEOUT, cx))
                    }
                }
            } else {
                None
            };
            self.pending_input = Some(currently_pending);
            self.pending_input_changed(cx);
            cx.propagate_event = false;
            return;
        }

        // Interceptors or replayed actions may have changed whether the input handler accepts text.
        let input_preference = self.input_preference(event, cx);
        if input_preference == InputPreference::KeyBindings {
            for binding in match_result.bindings {
                self.dispatch_action_on_node(node_id, binding.action.as_ref(), cx);
                if !cx.propagate_event {
                    self.dispatch_keystroke_observers(
                        &keystroke,
                        input_preference,
                        Some(binding.action.as_ref()),
                        match_result.context_stack,
                        cx,
                    );
                    self.pending_input_changed(cx);
                    return;
                }
            }
        }

        self.finish_dispatch_key_event(
            event,
            Some(&keystroke),
            input_preference,
            dispatch_path,
            match_result.context_stack,
            cx,
        );
        self.pending_input_changed(cx);
    }

    fn new_pending_input_timeout(&self, duration: Duration, cx: &App) -> PendingInputTimeout {
        let (started_at, task) = self.start_pending_input_timeout(duration, cx);
        PendingInputTimeout {
            duration,
            remaining: duration,
            state: PendingInputTimeoutState::Running { started_at, task },
        }
    }

    fn start_pending_input_timeout(&self, remaining: Duration, cx: &App) -> (Instant, Task<()>) {
        let started_at = cx.background_executor().now();
        let task = self.spawn(cx, async move |cx| {
            cx.background_executor.timer(remaining).await;
            cx.update(move |window, cx| window.flush_pending_input(cx))
                .with_context(|| {
                    format!(
                        "handling pending input timeout for window {:?}",
                        cx.window_handle().window_id()
                    )
                })
                .log_err();
        });
        (started_at, task)
    }

    /// Ends a pending multi-key binding as its timeout does, dispatching what
    /// the keys pressed so far are bound to on their own.
    fn flush_pending_input(&mut self, cx: &mut App) {
        let Some(currently_pending) = self
            .pending_input
            .take()
            .filter(|pending| pending.focus == self.focus)
        else {
            return;
        };

        let node_id = self.focus_node_id_in_rendered_frame(self.focus);
        let dispatch_path = self.rendered_frame.dispatch_tree.dispatch_path(node_id);

        let to_replay = self
            .rendered_frame
            .dispatch_tree
            .flush_dispatch(currently_pending.keystrokes, &dispatch_path);

        self.pending_input_changed(cx);
        self.replay_pending_input(to_replay, cx)
    }

    fn finish_dispatch_key_event(
        &mut self,
        event: &dyn Any,
        recognized_keystroke: Option<&Keystroke>,
        input_preference: InputPreference,
        dispatch_path: SmallVec<[DispatchNodeId; 32]>,
        context_stack: Vec<KeyContext>,
        cx: &mut App,
    ) {
        self.dispatch_key_down_up_event(event, &dispatch_path, cx);
        if !cx.propagate_event {
            return;
        }

        self.dispatch_modifiers_changed_event(event, &dispatch_path, cx);
        if !cx.propagate_event {
            return;
        }

        if let Some(keystroke) = recognized_keystroke {
            self.dispatch_keystroke_observers(keystroke, input_preference, None, context_stack, cx);
        }
    }

    pub(crate) fn pending_input_changed(&mut self, cx: &mut App) {
        self.pending_input_observers
            .clone()
            .retain(|callback| callback(self, cx));
    }

    fn defer_pending_input_changed(&self, cx: &mut App) {
        // Avoid re-entrant entity updates by deferring observer notifications to the end of the
        // current effect cycle, and only for this window.
        let window_handle = self.handle;
        cx.defer(move |cx| {
            window_handle
                .update(cx, |_, window, cx| {
                    window.pending_input_changed(cx);
                })
                .ok();
        });
    }

    fn dispatch_key_down_up_event(
        &mut self,
        event: &dyn Any,
        dispatch_path: &SmallVec<[DispatchNodeId; 32]>,
        cx: &mut App,
    ) {
        self.scrolls_by_key.key_starts();
        // Capture phase
        for node_id in dispatch_path {
            let node = self.rendered_frame.dispatch_tree.node(*node_id);

            for key_listener in node.key_listeners.clone() {
                crate::touched::begin();
                key_listener(event, DispatchPhase::Capture, self, cx);
                if !cx.propagate_event {
                    return;
                }
            }
        }

        // Bubble phase
        for node_id in dispatch_path.iter().rev() {
            // Handle low level key events
            let node = self.rendered_frame.dispatch_tree.node(*node_id);
            for key_listener in node.key_listeners.clone() {
                crate::touched::begin();
                key_listener(event, DispatchPhase::Bubble, self, cx);
                if !cx.propagate_event {
                    return;
                }
            }
        }

        // What the window itself does by a key is done once nothing else has taken it.
        if let Some(event) = event.downcast_ref::<KeyDownEvent>()
            && !self.default_prevented
        {
            let types = self.accepts_text_input(cx);
            if self.scroll_by_key(event, types, cx) {
                cx.propagate_event = false;
            }
        }
    }

    fn dispatch_modifiers_changed_event(
        &mut self,
        event: &dyn Any,
        dispatch_path: &SmallVec<[DispatchNodeId; 32]>,
        cx: &mut App,
    ) {
        let Some(event) = event.downcast_ref::<ModifiersChangedEvent>() else {
            return;
        };
        for node_id in dispatch_path.iter().rev() {
            let node = self.rendered_frame.dispatch_tree.node(*node_id);
            for listener in node.modifiers_changed_listeners.clone() {
                crate::touched::begin();
                listener(event, self, cx);
                if !cx.propagate_event {
                    return;
                }
            }
        }
    }

    /// Determine whether a potential multi-stroke key binding is in progress on this window.
    pub fn has_pending_keystrokes(&self) -> bool {
        self.pending_input().is_some()
    }

    #[cfg(test)]
    pub(crate) fn pending_input_is_none(&self) -> bool {
        self.pending_input.is_none()
    }

    pub(crate) fn clear_pending_keystrokes(&mut self, cx: &mut App) {
        if self.pending_input.take().is_some() {
            self.defer_pending_input_changed(cx);
        }
    }

    /// Returns pending input that can still complete a multi-stroke key binding. Input left over
    /// from a previous focus can never complete one.
    pub fn pending_input(&self) -> Option<PendingInputStatus<'_>> {
        self.pending_input
            .as_ref()
            .filter(|pending_input| pending_input.focus == self.focus)
            .map(|pending_input| PendingInputStatus {
                keystrokes: pending_input.keystrokes.as_slice(),
                timeout: pending_input
                    .timeout
                    .as_ref()
                    .map(PendingInputTimeout::status),
            })
    }

    /// Pauses or resumes the current pending input timeout on behalf of `owner`.
    ///
    /// A paused timeout resumes automatically if `owner` is released. Returns whether the timeout
    /// state changed. A timeout paused by one owner cannot be resumed by another.
    pub fn set_pending_input_timeout_paused<T: 'static>(
        &mut self,
        owner: &Entity<T>,
        paused: bool,
        cx: &mut App,
    ) -> bool {
        let owner_id = owner.entity_id();
        if !paused {
            return self.resume_pending_input_timeout(owner_id, cx);
        }

        let timeout = self
            .pending_input
            .as_ref()
            .filter(|pending_input| pending_input.focus == self.focus)
            .and_then(|pending_input| pending_input.timeout.as_ref());
        let Some(timeout) = timeout else {
            return false;
        };
        if timeout.is_paused() {
            return false;
        }

        let release_subscription = self.observe_release(owner, cx, move |_, window, cx| {
            window.resume_pending_input_timeout(owner_id, cx);
        });
        let now = cx.background_executor().now();
        let changed = self
            .pending_input
            .as_mut()
            .filter(|pending_input| pending_input.focus == self.focus)
            .and_then(|pending_input| pending_input.timeout.as_mut())
            .is_some_and(|timeout| {
                timeout.pause(
                    PendingInputTimeoutPause {
                        owner_id,
                        _release_subscription: release_subscription,
                    },
                    now,
                )
            });

        if changed {
            self.defer_pending_input_changed(cx);
        }
        changed
    }

    fn resume_pending_input_timeout(&mut self, owner_id: EntityId, cx: &mut App) -> bool {
        let Some(remaining) = self
            .pending_input
            .as_ref()
            .and_then(|pending_input| pending_input.timeout.as_ref())
            .filter(|timeout| timeout.pause_owner_id() == Some(owner_id))
            .map(|timeout| timeout.remaining)
        else {
            return false;
        };

        let (started_at, task) = self.start_pending_input_timeout(remaining, cx);
        let changed = self
            .pending_input
            .as_mut()
            .and_then(|pending_input| pending_input.timeout.as_mut())
            .is_some_and(|timeout| timeout.resume(owner_id, started_at, task));

        if changed {
            self.defer_pending_input_changed(cx);
        }
        changed
    }

    /// Returns the currently pending input keystrokes that might result in a multi-stroke key binding.
    pub fn pending_input_keystrokes(&self) -> Option<&[Keystroke]> {
        self.pending_input()
            .map(|pending_input| pending_input.keystrokes())
    }

    fn replay_pending_input(&mut self, replays: SmallVec<[Replay; 1]>, cx: &mut App) {
        let node_id = self.focus_node_id_in_rendered_frame(self.focus);
        let dispatch_path = self.rendered_frame.dispatch_tree.dispatch_path(node_id);

        'replay: for replay in replays {
            let event = KeyDownEvent {
                keystroke: replay.keystroke.clone(),
                is_held: false,
                prefer_character_input: true,
            };

            cx.propagate_event = true;
            for binding in replay.bindings {
                self.dispatch_action_on_node(node_id, binding.action.as_ref(), cx);
                if !cx.propagate_event {
                    self.dispatch_keystroke_observers(
                        &replay.keystroke,
                        InputPreference::KeyBindings,
                        Some(binding.action.as_ref()),
                        Vec::default(),
                        cx,
                    );
                    continue 'replay;
                }
            }

            self.dispatch_key_down_up_event(&event, &dispatch_path, cx);
            if !cx.propagate_event {
                continue 'replay;
            }
            if let Some(input) = replay.keystroke.key_char.as_ref().cloned()
                && let Some(mut input_handler) = self.platform_window.take_input_handler()
            {
                input_handler.dispatch_input(&input, self, cx);
                self.platform_window.set_input_handler(input_handler)
            }
        }
    }

    fn focus_node_id_in_rendered_frame(&self, focus_id: Option<FocusId>) -> DispatchNodeId {
        focus_id
            .and_then(|focus_id| {
                self.rendered_frame
                    .dispatch_tree
                    .focusable_node_id(focus_id)
            })
            .unwrap_or_else(|| self.rendered_frame.dispatch_tree.root_node_id())
    }

    fn dispatch_action_on_node(
        &mut self,
        node_id: DispatchNodeId,
        action: &dyn Action,
        cx: &mut App,
    ) {
        self.dispatch_action_on_node_inner(node_id, action, cx);

        if !cx.propagate_event
            && cx.cursor_hide_mode == CursorHideMode::OnTypingAndAction
            && self.last_input_was_keyboard()
        {
            cx.platform.hide_cursor_until_mouse_moves();
        }
    }

    fn dispatch_action_on_node_inner(
        &mut self,
        node_id: DispatchNodeId,
        action: &dyn Action,
        cx: &mut App,
    ) {
        let dispatch_path = self.rendered_frame.dispatch_tree.dispatch_path(node_id);

        // Capture phase for global actions.
        cx.propagate_event = true;
        if let Some(mut global_listeners) = cx
            .global_action_listeners
            .remove(&action.as_any().type_id())
        {
            for listener in &global_listeners {
                #[cfg(feature = "profiler")]
                self.window_profiler.begin_action_handler(action, cx);
                listener(action.as_any(), DispatchPhase::Capture, cx);
                #[cfg(feature = "profiler")]
                self.window_profiler.end_action_handler();
                if !cx.propagate_event {
                    break;
                }
            }

            global_listeners.extend(
                cx.global_action_listeners
                    .remove(&action.as_any().type_id())
                    .unwrap_or_default(),
            );

            cx.global_action_listeners
                .insert(action.as_any().type_id(), global_listeners);
        }

        if !cx.propagate_event {
            return;
        }

        // Capture phase for window actions.
        for node_id in &dispatch_path {
            let node = self.rendered_frame.dispatch_tree.node(*node_id);
            for DispatchActionListener {
                action_type,
                listener,
            } in node.action_listeners.clone()
            {
                let any_action = action.as_any();
                if action_type == any_action.type_id() {
                    #[cfg(feature = "profiler")]
                    self.window_profiler.begin_action_handler(action, cx);
                    crate::touched::begin();
                    listener(any_action, DispatchPhase::Capture, self, cx);
                    #[cfg(feature = "profiler")]
                    self.window_profiler.end_action_handler();

                    if !cx.propagate_event {
                        return;
                    }
                }
            }
        }

        // Bubble phase for window actions.
        for node_id in dispatch_path.iter().rev() {
            let node = self.rendered_frame.dispatch_tree.node(*node_id);
            for DispatchActionListener {
                action_type,
                listener,
            } in node.action_listeners.clone()
            {
                let any_action = action.as_any();
                if action_type == any_action.type_id() {
                    cx.propagate_event = false; // Actions stop propagation by default during the bubble phase
                    #[cfg(feature = "profiler")]
                    self.window_profiler.begin_action_handler(action, cx);
                    crate::touched::begin();
                    listener(any_action, DispatchPhase::Bubble, self, cx);
                    #[cfg(feature = "profiler")]
                    self.window_profiler.end_action_handler();

                    if !cx.propagate_event {
                        return;
                    }
                }
            }
        }

        // Bubble phase for global actions.
        if let Some(mut global_listeners) = cx
            .global_action_listeners
            .remove(&action.as_any().type_id())
        {
            for listener in global_listeners.iter().rev() {
                cx.propagate_event = false; // Actions stop propagation by default during the bubble phase

                #[cfg(feature = "profiler")]
                self.window_profiler.begin_action_handler(action, cx);
                listener(action.as_any(), DispatchPhase::Bubble, cx);
                #[cfg(feature = "profiler")]
                self.window_profiler.end_action_handler();
                if !cx.propagate_event {
                    break;
                }
            }

            global_listeners.extend(
                cx.global_action_listeners
                    .remove(&action.as_any().type_id())
                    .unwrap_or_default(),
            );

            cx.global_action_listeners
                .insert(action.as_any().type_id(), global_listeners);
        }
    }

    /// Register the given handler to be invoked whenever the global of the given type
    /// is updated.
    pub fn observe_global<G: Global>(
        &mut self,
        cx: &mut App,
        f: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Subscription {
        let window_handle = self.handle;
        let (subscription, activate) = cx.global_observers.insert_pending(
            TypeId::of::<G>(),
            Box::new(move |cx| {
                window_handle
                    .update(cx, |_, window, cx| f(window, cx))
                    .is_ok()
            }),
        );
        cx.defer(move |_| activate());
        subscription
    }

    /// Focus the current window and bring it to the foreground at the platform level.
    pub fn activate_window(&self) {
        self.platform_window.activate();
    }

    /// [`Self::activate_window`] by a token the desktop gave another program for it, which lets the window
    /// come forward on Wayland with no press of its own.
    pub fn activate_window_with(&self, token: String) {
        self.platform_window.activate_with(token);
    }

    /// Requests that the operating system draw attention to this window.
    pub fn request_attention(&self) {
        self.platform_window.request_attention();
    }

    /// Minimize the current window at the platform level.
    pub fn minimize_window(&self) {
        self.platform_window.minimize();
    }

    /// Lets the pointer through the window to what is under it, or takes it again, as a panel
    /// that draws only part of itself does where it draws nothing.
    pub fn set_mouse_passthrough(&self, through: bool) {
        self.platform_window.set_mouse_passthrough(through);
    }

    /// Whether the window may become the key window: one that isn't leaves the keyboard with the
    /// app the person is in, though it takes clicks.
    pub fn set_focusable(&self, focusable: bool) {
        self.platform_window.set_focusable(focusable);
    }

    /// Whether the system draws the window's shadow.
    pub fn set_window_shadow(&self, shadow: bool) {
        self.platform_window.set_shadow(shadow);
    }

    /// Hides the window without closing it, or shows it again without activating it: its view,
    /// its state and its place are kept.
    pub fn set_window_visible(&self, visible: bool) {
        self.platform_window.set_visible(visible);
    }

    /// Toggle full screen status on the current window at the platform level.
    pub fn toggle_fullscreen(&self) {
        self.platform_window.toggle_fullscreen();
    }

    /// Toggle simple (borderless) fullscreen, where the window covers the entire
    /// screen including the menu bar and, on notched displays, the area around the
    /// notch. Unlike [`Window::toggle_fullscreen`], this does not move the window
    /// into its own Mission Control space. Only has an effect on macOS.
    pub fn toggle_simple_fullscreen(&self) {
        self.platform_window.toggle_simple_fullscreen();
    }

    /// Updates the IME panel position suggestions for languages like japanese, chinese.
    pub fn invalidate_character_coordinates(&self) {
        self.on_next_frame(|window, cx| {
            if let Some(mut input_handler) = window.platform_window.take_input_handler() {
                if let Some(bounds) = input_handler.selected_bounds(window, cx) {
                    let zoom = window.page_zoom;
                    let bounds = bounds.map(|at| at * zoom);
                    window.platform_window.update_ime_position(bounds);
                }
                window.platform_window.set_input_handler(input_handler);
            }
        });
    }

    /// Present a platform dialog.
    /// The provided message will be presented, along with buttons for each answer.
    /// When a button is clicked, the returned Receiver will receive the index of the clicked button.
    pub fn prompt<T>(
        &mut self,
        level: PromptLevel,
        message: &str,
        detail: Option<&str>,
        answers: &[T],
        cx: &mut App,
    ) -> oneshot::Receiver<usize>
    where
        T: Clone + Into<PromptButton>,
    {
        let prompt_builder = cx.prompt_builder.take();
        let Some(prompt_builder) = prompt_builder else {
            unreachable!("Re-entrant window prompting is not supported by GPUI");
        };

        let answers = answers
            .iter()
            .map(|answer| answer.clone().into())
            .collect::<Vec<_>>();

        let receiver = match &prompt_builder {
            PromptBuilder::Default => self
                .platform_window
                .prompt(level, message, detail, &answers)
                .unwrap_or_else(|| {
                    self.build_custom_prompt(&prompt_builder, level, message, detail, &answers, cx)
                }),
            PromptBuilder::Custom(_) => {
                self.build_custom_prompt(&prompt_builder, level, message, detail, &answers, cx)
            }
        };

        cx.prompt_builder = Some(prompt_builder);

        receiver
    }

    fn build_custom_prompt(
        &mut self,
        prompt_builder: &PromptBuilder,
        level: PromptLevel,
        message: &str,
        detail: Option<&str>,
        answers: &[PromptButton],
        cx: &mut App,
    ) -> oneshot::Receiver<usize> {
        let (sender, receiver) = oneshot::channel();
        let handle = PromptHandle::new(sender);
        let handle = (prompt_builder)(level, message, detail, answers, handle, self, cx);
        self.prompt = Some(handle);
        receiver
    }

    /// Returns whether a prompt rendered by GPUI is currently active in this window.
    ///
    /// This is only true for prompts rendered in the window (see
    /// [`App::set_prompt_builder`]), not for platform-native prompt dialogs.
    pub fn has_active_prompt(&self) -> bool {
        self.prompt.is_some()
    }

    /// Returns the current context stack.
    pub fn context_stack(&self) -> Vec<KeyContext> {
        let node_id = self.focus_node_id_in_rendered_frame(self.focus);
        let dispatch_tree = &self.rendered_frame.dispatch_tree;
        dispatch_tree
            .dispatch_path(node_id)
            .iter()
            .filter_map(move |&node_id| dispatch_tree.node(node_id).context.clone())
            .collect()
    }

    /// Returns all available actions for the focused element.
    pub fn available_actions(&self, cx: &App) -> Vec<Box<dyn Action>> {
        let node_id = self.focus_node_id_in_rendered_frame(self.focus);
        let mut actions = self.rendered_frame.dispatch_tree.available_actions(node_id);
        for action_type in cx.global_action_listeners.keys() {
            if let Err(ix) = actions.binary_search_by_key(action_type, |a| a.as_any().type_id()) {
                let action = cx.actions.build_action_type(action_type).ok();
                if let Some(action) = action {
                    actions.insert(ix, action);
                }
            }
        }
        actions
    }

    /// Returns key bindings that invoke an action on the currently focused element. Bindings are
    /// returned in the order they were added. For display, the last binding should take precedence.
    pub fn bindings_for_action(&self, action: &dyn Action) -> Vec<KeyBinding> {
        self.rendered_frame
            .dispatch_tree
            .bindings_for_action(action, &self.rendered_frame.dispatch_tree.context_stack)
    }

    /// Returns the highest precedence key binding that invokes an action on the currently focused
    /// element. This is more efficient than getting the last result of `bindings_for_action`.
    pub fn highest_precedence_binding_for_action(&self, action: &dyn Action) -> Option<KeyBinding> {
        self.rendered_frame
            .dispatch_tree
            .highest_precedence_binding_for_action(
                action,
                &self.rendered_frame.dispatch_tree.context_stack,
            )
    }

    /// Returns the key bindings for an action in a context.
    pub fn bindings_for_action_in_context(
        &self,
        action: &dyn Action,
        context: KeyContext,
    ) -> Vec<KeyBinding> {
        let dispatch_tree = &self.rendered_frame.dispatch_tree;
        dispatch_tree.bindings_for_action(action, &[context])
    }

    /// Returns the highest precedence key binding for an action in a context. This is more
    /// efficient than getting the last result of `bindings_for_action_in_context`.
    pub fn highest_precedence_binding_for_action_in_context(
        &self,
        action: &dyn Action,
        context: KeyContext,
    ) -> Option<KeyBinding> {
        let dispatch_tree = &self.rendered_frame.dispatch_tree;
        dispatch_tree.highest_precedence_binding_for_action(action, &[context])
    }

    /// Returns any bindings that would invoke an action on the given focus handle if it were
    /// focused. Bindings are returned in the order they were added. For display, the last binding
    /// should take precedence.
    pub fn bindings_for_action_in(
        &self,
        action: &dyn Action,
        focus_handle: &FocusHandle,
    ) -> Vec<KeyBinding> {
        let dispatch_tree = &self.rendered_frame.dispatch_tree;
        let Some(context_stack) = self.context_stack_for_focus_handle(focus_handle) else {
            return vec![];
        };
        dispatch_tree.bindings_for_action(action, &context_stack)
    }

    /// Returns the highest precedence key binding that would invoke an action on the given focus
    /// handle if it were focused. This is more efficient than getting the last result of
    /// `bindings_for_action_in`.
    pub fn highest_precedence_binding_for_action_in(
        &self,
        action: &dyn Action,
        focus_handle: &FocusHandle,
    ) -> Option<KeyBinding> {
        let dispatch_tree = &self.rendered_frame.dispatch_tree;
        let context_stack = self.context_stack_for_focus_handle(focus_handle)?;
        dispatch_tree.highest_precedence_binding_for_action(action, &context_stack)
    }

    /// Find the bindings that can follow the current input sequence for the current context stack.
    pub fn possible_bindings_for_input(&self, input: &[Keystroke]) -> Vec<KeyBinding> {
        self.rendered_frame
            .dispatch_tree
            .possible_next_bindings_for_input(input, &self.context_stack())
    }

    fn context_stack_for_focus_handle(
        &self,
        focus_handle: &FocusHandle,
    ) -> Option<Vec<KeyContext>> {
        let dispatch_tree = &self.rendered_frame.dispatch_tree;
        let node_id = dispatch_tree.focusable_node_id(focus_handle.id)?;
        let context_stack: Vec<_> = dispatch_tree
            .dispatch_path(node_id)
            .into_iter()
            .filter_map(|node_id| dispatch_tree.node(node_id).context.clone())
            .collect();
        Some(context_stack)
    }

    /// Returns a generic event listener that invokes the given listener with the view and context associated with the given view handle.
    pub fn listener_for<T: 'static, E>(
        &self,
        view: &Entity<T>,
        f: impl Fn(&mut T, &E, &mut Window, &mut Context<T>) + 'static,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        let view = view.downgrade();
        move |e: &E, window: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| f(view, e, window, cx)).ok();
        }
    }

    /// Returns a generic handler that invokes the given handler with the view and context associated with the given view handle.
    pub fn handler_for<E: 'static, Callback: Fn(&mut E, &mut Window, &mut Context<E>) + 'static>(
        &self,
        entity: &Entity<E>,
        f: Callback,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let entity = entity.downgrade();
        move |window: &mut Window, cx: &mut App| {
            entity.update(cx, |entity, cx| f(entity, window, cx)).ok();
        }
    }

    /// Register a callback that can interrupt the closing of the current window based the returned boolean.
    /// If the callback returns false, the window won't be closed.
    pub fn on_window_should_close(
        &self,
        cx: &App,
        f: impl Fn(&mut Window, &mut App) -> bool + 'static,
    ) {
        let mut cx = self.to_async(cx);
        self.platform_window.on_should_close(Box::new(move || {
            cx.update(|window, cx| f(window, cx)).unwrap_or(true)
        }))
    }

    /// Register an action listener on this node for the next frame. The type of action
    /// is determined by the first parameter of the given listener. When the next frame is rendered
    /// the listener will be cleared.
    ///
    /// This is a fairly low-level method, so prefer using action handlers on elements unless you have
    /// a specific need to register a listener yourself.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn on_action(
        &mut self,
        action_type: TypeId,
        listener: impl Fn(&dyn Any, DispatchPhase, &mut Window, &mut App) + 'static,
    ) {
        self.invalidator.debug_assert_paint();

        self.next_frame
            .dispatch_tree
            .on_action(action_type, Rc::new(listener));
    }

    /// Register a capturing action listener on this node for the next frame if the condition is true.
    /// The type of action is determined by the first parameter of the given listener. When the next
    /// frame is rendered the listener will be cleared.
    ///
    /// This is a fairly low-level method, so prefer using action handlers on elements unless you have
    /// a specific need to register a listener yourself.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn on_action_when(
        &mut self,
        condition: bool,
        action_type: TypeId,
        listener: impl Fn(&dyn Any, DispatchPhase, &mut Window, &mut App) + 'static,
    ) {
        self.invalidator.debug_assert_paint();

        if condition {
            self.next_frame
                .dispatch_tree
                .on_action(action_type, Rc::new(listener));
        }
    }

    /// Read information about the GPU backing this window.
    /// Currently returns None on Mac and Windows.
    pub fn gpu_specs(&self) -> Option<GpuSpecs> {
        self.platform_window.gpu_specs()
    }

    /// Perform titlebar double-click action.
    /// This is macOS specific.
    pub fn titlebar_double_click(&self) {
        self.platform_window
            .titlebar_double_click(self.is_resizable, self.is_minimizable);
    }

    /// Gets the window's title at the platform level.
    /// This is macOS specific.
    pub fn window_title(&self) -> String {
        self.platform_window.get_title()
    }

    /// Returns a list of all tabbed windows and their titles.
    /// This is macOS specific.
    pub fn tabbed_windows(&self) -> Option<Vec<SystemWindowTab>> {
        self.platform_window.tabbed_windows()
    }

    /// Returns the tab bar visibility.
    /// This is macOS specific.
    pub fn tab_bar_visible(&self) -> bool {
        self.platform_window.tab_bar_visible()
    }

    /// Merges all open windows into a single tabbed window.
    /// This is macOS specific.
    pub fn merge_all_windows(&self) {
        self.platform_window.merge_all_windows()
    }

    /// Moves the tab to a new containing window.
    /// This is macOS specific.
    pub fn move_tab_to_new_window(&self) {
        self.platform_window.move_tab_to_new_window()
    }

    /// Shows or hides the window tab overview.
    /// This is macOS specific.
    pub fn toggle_window_tab_overview(&self) {
        self.platform_window.toggle_window_tab_overview()
    }

    /// Sets the tabbing identifier for the window.
    /// This is macOS specific.
    pub fn set_tabbing_identifier(&self, tabbing_identifier: Option<String>) {
        self.platform_window
            .set_tabbing_identifier(tabbing_identifier)
    }

    /// Request the OS to play an alert sound. On some platforms this is associated
    /// with the window, for others it's just a simple global function call.
    pub fn play_system_bell(&self) {
        self.platform_window.play_system_bell()
    }

    /// Returns whether accessibility support is enabled for this window.
    ///
    /// This is false when the app was created with [`crate::Application::new_inaccessible`].
    /// Unlike [`Self::is_a11y_active`], this does not depend on whether assistive
    /// technology is currently connected, so it can be used to gate subscriptions
    /// that are only needed for accessibility.
    pub fn is_a11y_enabled(&self) -> bool {
        self.a11y.is_enabled()
    }

    /// Returns whether accessibility features are active for this frame,
    /// i.e. whether assistive technology (such as a screen reader) is
    /// connected and an accessibility tree is being built.
    ///
    /// Use this to skip computing data during rendering that is only
    /// observable through the accessibility tree. When accessibility is
    /// activated, a redraw is forced, so gated work is recomputed before the
    /// next tree update is sent to the platform.
    ///
    /// See the [accessibility guide](https://gpui.rs/docs/app/accessibility/) for an overview.
    pub fn is_a11y_active(&self) -> bool {
        self.a11y.is_active()
    }

    /// Whether something reads the whole page, what is scrolled out of sight with it: a screen
    /// reader, but no program that only asks what has the focus ([`crate::A11yReader`]), Tab as the person moves by it, or a test that keeps the text painted. What is drawn only as it nears the view
    /// (a list's rows) is then drawn that much further, as a browser has it on the page.
    pub fn is_read_whole(&self) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        if self.painted_text.is_some() {
            return true;
        }
        self.tabbing || self.a11y.reads_whole()
    }

    /// Words drawn at `bounds`, for assistive technology: called as what draws them is prepainted. GPUI's own text calls
    /// it; what lays out text of its own does too.
    pub fn accessible_text(&mut self, text: &str, bounds: Bounds<Pixels>) {
        if !self.a11y.is_active() {
            return;
        }
        let bounds = self.accessible_bounds(bounds);
        let view = self.current_view();
        self.a11y.nodes.push_text(text, bounds, view);
    }

    /// A line drawn at `bounds` between two groups, for assistive technology, as `role="separator"` is.
    pub fn accessible_separator(&mut self, bounds: Bounds<Pixels>) {
        if self.a11y.is_active() {
            let mut node = accesskit::Node::new(accesskit::Role::Splitter);
            node.set_bounds(self.accessible_bounds(bounds));
            let view = self.current_view();
            self.a11y.nodes.push_part(node, view);
        }
    }

    /// Where what is laid out at `bounds` is, for assistive technology: in the window's device pixels, where the scale it is
    /// painted at ([`Self::with_paint_scale`]) puts it.
    pub(crate) fn accessible_bounds(&self, bounds: Bounds<Pixels>) -> accesskit::Rect {
        let bounds = self.paint_scale.map_bounds(bounds);
        let scale = self.scale_factor();
        accesskit::Rect {
            x0: f64::from(bounds.left().0 * scale),
            y0: f64::from(bounds.top().0 * scale),
            x1: f64::from(bounds.right().0 * scale),
            y1: f64::from(bounds.bottom().0 * scale),
        }
    }

    /// What `prepaint` prepaints is hidden from assistive technology, as `aria-hidden` hides it.
    pub fn accessibility_hidden<R>(&mut self, prepaint: impl FnOnce(&mut Self) -> R) -> R {
        self.a11y.nodes.hide(true);
        let drawn = prepaint(self);
        self.a11y.nodes.hide(false);
        drawn
    }

    /// The element being prepainted has the focus where `focus` does, for assistive technology: a field round the input
    /// that takes the keys, which has no node of its own.
    pub fn accessibility_focus(&mut self, focus: &FocusHandle) {
        if !self.a11y.is_active() {
            return;
        }
        if let Some(node) = self.a11y.nodes.current() {
            self.a11y.set_focusable(node, focus.id);
            if focus.is_focused(self) {
                self.a11y.set_focus(node);
            }
        }
    }

    /// The element being prepainted is the option that a field elsewhere is on: read as the focus while a field has it.
    pub fn accessibility_option(&mut self) {
        if self.a11y.is_active() {
            self.a11y.nodes.set_option();
        }
    }

    /// The element being prepainted is a modal dialog: assistive technology is given nothing drawn before it but what is
    /// live.
    pub fn accessibility_modal(&mut self) {
        if self.a11y.is_active() {
            self.a11y.nodes.set_modal();
        }
    }

    /// Debug representation of the last frame's accessibility information.
    pub fn debug_a11y_tree_json(&self) -> Option<String> {
        self.a11y.debug_tree_json()
    }

    /// All that assistive technology is given of the window as it is now, for a test that holds it: given from then on, as
    /// where a screen reader runs.
    #[cfg(any(test, feature = "test-support"))]
    pub fn read_accessibility_tree(&mut self, cx: &mut App) -> Option<accesskit::TreeUpdate> {
        self.a11y.activate();
        self.refresh();
        self.draw(cx).clear(cx);
        self.a11y.last_tree()
    }

    /// Register a listener for an accessibility action on a specific node.
    /// The listener will be called when a screen reader requests the given
    /// action on the node identified by `node_id`.
    ///
    /// See the [accessibility guide](https://gpui.rs/docs/app/accessibility/) for an overview.
    pub fn on_a11y_action(
        &mut self,
        node_id: accesskit::NodeId,
        action: accesskit::Action,
        listener: impl FnMut(Option<&accesskit::ActionData>, &mut Window, &mut App) + 'static,
    ) {
        self.a11y.add_action(node_id, action, Box::new(listener));
    }

    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn handle_a11y_action(&mut self, request: accesskit::ActionRequest, cx: &mut App) {
        // What it is on may have been put where it is without being drawn there.
        self.settle(cx);
        // Take listeners out temporarily so the closures can borrow Window
        // mutably, then restore them afterward.
        if let Some(mut listeners) = self.a11y.action_listeners.remove(&request.target_node) {
            let extra_data = request.data.as_ref();
            let mut matched = false;
            for (action, listener) in &mut listeners {
                if *action == request.action {
                    crate::touched::begin();
                    listener(extra_data, self, cx);
                    matched = true;
                }
            }
            self.a11y
                .action_listeners
                .insert(request.target_node, listeners);
            if matched {
                return;
            }
        }

        // Fall back to built-in action handling.
        match request.action {
            // By its own keys where it takes the focus, wherever it is scrolled to: where it stands, something else may.
            accesskit::Action::Click
                if let Some(handle) = (self.a11y.focus_ids.get(&request.target_node))
                    .and_then(|focus| FocusHandle::for_id(*focus, &cx.focus_handles)) =>
            {
                self.focus(&handle, cx);
                use accesskit::Role;
                let role = self.a11y.focus_roles.get(&request.target_node).copied();
                let key = match role.unwrap_or(Role::Unknown) {
                    // A press on a field puts the caret in it: Enter would send what it holds.
                    Role::TextInput
                    | Role::MultilineTextInput
                    | Role::SearchInput
                    | Role::EmailInput
                    | Role::NumberInput
                    | Role::PasswordInput
                    | Role::PhoneNumberInput
                    | Role::TimeInput
                    | Role::UrlInput
                    | Role::SpinButton
                    | Role::EditableComboBox => return,
                    // Which take no Enter.
                    Role::CheckBox | Role::RadioButton | Role::Switch => "space",
                    _ => "enter",
                };
                // The keys go to what has the focus as it is drawn.
                self.draw(cx).clear(cx);
                let keystroke = Keystroke::parse(key).expect("a key");
                self.dispatch_event(
                    PlatformInput::KeyDown(KeyDownEvent {
                        keystroke: keystroke.clone(),
                        is_held: false,
                        prefer_character_input: false,
                    }),
                    cx,
                );
                self.dispatch_event(PlatformInput::KeyUp(crate::KeyUpEvent { keystroke }), cx);
            }
            accesskit::Action::Click => {
                if let Some(bounds) = self.a11y.node_bounds.get(&request.target_node).copied() {
                    let center = bounds.center();
                    let mouse_down = PlatformInput::MouseDown(crate::MouseDownEvent {
                        button: MouseButton::Left,
                        position: center,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    });
                    let mouse_up = PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position: center,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    });
                    self.dispatch_event(mouse_down, cx);
                    self.dispatch_event(mouse_up, cx);
                }
            }
            accesskit::Action::Focus => {
                if let Some(focus_id) = self.a11y.focus_ids.get(&request.target_node).copied()
                    && let Some(handle) = FocusHandle::for_id(focus_id, &cx.focus_handles)
                {
                    self.focus(&handle, cx);
                }
            }
            accesskit::Action::Blur => {
                self.blur(cx);
            }
            _ => {
                log::debug!(
                    "Unhandled a11y action: {:?} on {:?}",
                    request.action,
                    request.target_node
                );
            }
        }
    }

    /// Toggles the inspector mode on this window.
    #[cfg(any(feature = "inspector", debug_assertions))]
    pub fn toggle_inspector(&mut self, cx: &mut App) {
        self.inspector = match self.inspector {
            None => Some(cx.new(|_| Inspector::new())),
            Some(_) => {
                self.rendered_frame.next_inspector_instance_ids = FxHashMap::default();
                self.rendered_frame.inspector_hitboxes = FxHashMap::default();
                self.next_frame.next_inspector_instance_ids = FxHashMap::default();
                self.next_frame.inspector_hitboxes = FxHashMap::default();
                None
            }
        };
        self.refresh_whole();
    }

    /// Returns true if the window is in inspector mode.
    pub fn is_inspector_picking(&self, _cx: &App) -> bool {
        #[cfg(any(feature = "inspector", debug_assertions))]
        {
            if let Some(inspector) = &self.inspector {
                return inspector.read(_cx).is_picking();
            }
        }
        false
    }

    /// Executes the provided function with mutable access to an inspector state.
    #[cfg(any(feature = "inspector", debug_assertions))]
    pub fn with_inspector_state<T: 'static, R>(
        &mut self,
        inspector_id: Option<&crate::InspectorElementId>,
        cx: &mut App,
        f: impl FnOnce(&mut Option<T>, &mut Self) -> R,
    ) -> Option<R> {
        let inspector_id = inspector_id?;
        let inspector = self.inspector.as_ref()?;
        if inspector.read(cx).active_element_id() != Some(inspector_id) {
            return None;
        }
        let inspector = inspector.clone();
        Some(inspector.update(cx, |inspector, _cx| {
            inspector.with_active_element_state(self, f)
        }))
    }

    #[cfg(any(feature = "inspector", debug_assertions))]
    pub(crate) fn inspector_enabled(&self) -> bool {
        self.inspector.is_some()
    }

    #[cfg(any(feature = "inspector", debug_assertions))]
    pub(crate) fn build_inspector_element_id(
        &mut self,
        path: crate::InspectorElementPath,
    ) -> crate::InspectorElementId {
        self.invalidator.debug_assert_paint_or_prepaint();
        let path = Rc::new(path);
        let next_instance_id = self
            .next_frame
            .next_inspector_instance_ids
            .entry(path.clone())
            .or_insert(0);
        let instance_id = *next_instance_id;
        *next_instance_id += 1;
        crate::InspectorElementId { path, instance_id }
    }

    #[cfg(any(feature = "inspector", debug_assertions))]
    fn prepaint_inspector(&mut self, inspector_width: Pixels, cx: &mut App) -> Option<AnyElement> {
        if let Some(inspector) = self.inspector.take() {
            let mut inspector_element = AnyView::from(inspector.clone()).into_any_element();
            inspector_element.prepaint_as_root(
                point(self.viewport_size.width - inspector_width, px(0.0)),
                size(inspector_width, self.viewport_size.height).into(),
                self,
                cx,
            );
            self.inspector = Some(inspector);
            Some(inspector_element)
        } else {
            None
        }
    }

    #[cfg(any(feature = "inspector", debug_assertions))]
    fn paint_inspector(&mut self, inspector_element: Option<AnyElement>, cx: &mut App) {
        if let Some(mut inspector_element) = inspector_element {
            inspector_element.paint(self, cx);
        };
    }

    /// Registers a hitbox that can be used for inspector picking mode, allowing users to select and
    /// inspect UI elements by clicking on them.
    #[cfg(any(feature = "inspector", debug_assertions))]
    pub fn insert_inspector_hitbox(
        &mut self,
        hitbox_id: HitboxId,
        inspector_id: Option<&crate::InspectorElementId>,
        cx: &App,
    ) {
        self.invalidator.debug_assert_paint_or_prepaint();
        if !self.is_inspector_picking(cx) {
            return;
        }
        if let Some(inspector_id) = inspector_id {
            self.next_frame
                .inspector_hitboxes
                .insert(hitbox_id, inspector_id.clone());
        }
    }

    #[cfg(any(feature = "inspector", debug_assertions))]
    fn paint_inspector_hitbox(&mut self, cx: &App) {
        if let Some(inspector) = self.inspector.as_ref() {
            let inspector = inspector.read(cx);
            if let Some((hitbox_id, _)) = self.hovered_inspector_hitbox(inspector, &self.next_frame)
                && let Some(hitbox) = self
                    .next_frame
                    .hitboxes
                    .iter()
                    .find(|hitbox| hitbox.id == hitbox_id)
            {
                self.paint_quad(crate::fill(hitbox.bounds, crate::rgba(0x61afef4d)));
            }
        }
    }

    #[cfg(any(feature = "inspector", debug_assertions))]
    fn handle_inspector_mouse_event(&mut self, event: &dyn Any, cx: &mut App) {
        let Some(inspector) = self.inspector.clone() else {
            return;
        };
        if event.downcast_ref::<MouseMoveEvent>().is_some() {
            inspector.update(cx, |inspector, _cx| {
                if let Some((_, inspector_id)) =
                    self.hovered_inspector_hitbox(inspector, &self.rendered_frame)
                {
                    inspector.hover(inspector_id, self);
                }
            });
        } else if event.downcast_ref::<crate::MouseDownEvent>().is_some() {
            inspector.update(cx, |inspector, _cx| {
                if let Some((_, inspector_id)) =
                    self.hovered_inspector_hitbox(inspector, &self.rendered_frame)
                {
                    inspector.select(inspector_id, self);
                }
            });
        } else if let Some(event) = event.downcast_ref::<crate::ScrollEvent>() {
            // This should be kept in sync with SCROLL_LINES in x11 platform.
            const SCROLL_LINES: f32 = 3.0;
            const SCROLL_PIXELS_PER_LAYER: f32 = 36.0;
            let delta_y = event
                .delta
                .pixel_delta(px(SCROLL_PIXELS_PER_LAYER / SCROLL_LINES))
                .y;
            inspector.update(cx, |inspector, _cx| {
                if let Some(depth) = inspector.pick_depth.as_mut() {
                    *depth += f32::from(delta_y) / SCROLL_PIXELS_PER_LAYER;
                    let max_depth = self.mouse_hit_test.ids.len() as f32 - 0.5;
                    if *depth < 0.0 {
                        *depth = 0.0;
                    } else if *depth > max_depth {
                        *depth = max_depth;
                    }
                    if let Some((_, inspector_id)) =
                        self.hovered_inspector_hitbox(inspector, &self.rendered_frame)
                    {
                        inspector.set_active_element_id(inspector_id, self);
                    }
                }
            });
        }
    }

    #[cfg(any(feature = "inspector", debug_assertions))]
    fn hovered_inspector_hitbox(
        &self,
        inspector: &Inspector,
        frame: &Frame,
    ) -> Option<(HitboxId, crate::InspectorElementId)> {
        if let Some(pick_depth) = inspector.pick_depth {
            let depth = (pick_depth as i64).try_into().unwrap_or(0);
            let max_skipped = self.mouse_hit_test.ids.len().saturating_sub(1);
            let skip_count = (depth as usize).min(max_skipped);
            for hitbox_id in self.mouse_hit_test.ids.iter().skip(skip_count) {
                if let Some(inspector_id) = frame.inspector_hitboxes.get(hitbox_id) {
                    return Some((*hitbox_id, inspector_id.clone()));
                }
            }
        }
        None
    }

    /// For testing: set the current modifier keys state.
    /// This does not generate any events.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_modifiers(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
    }

    /// For testing: simulate a mouse move event to the given position.
    /// This dispatches the event through the normal event handling path,
    /// which will trigger hover states and tooltips.
    #[cfg(any(test, feature = "test-support"))]
    pub fn simulate_mouse_move(&mut self, position: Point<Pixels>, cx: &mut App) {
        let event = PlatformInput::MouseMove(MouseMoveEvent {
            position,
            modifiers: self.modifiers,
            pressed_button: None,
        });
        let _ = self.dispatch_event(event, cx);
    }

    /// How many states elements have used in this frame so far.
    pub(crate) fn states_used(&self) -> usize {
        self.next_frame.accessed_element_states.len()
    }

    /// The states used since [`Self::states_used`] gave `from`.
    pub(crate) fn states_used_since(&self, from: usize) -> Vec<(GlobalElementId, TypeId)> {
        self.next_frame.accessed_element_states[from..].to_vec()
    }

    /// Keeps states for another frame, whose elements aren't in this one.
    pub(crate) fn keep_states(&mut self, states: &[(GlobalElementId, TypeId)]) {
        (self.next_frame.accessed_element_states).extend_from_slice(states);
    }

    #[inline(never)]
    fn take_element_state(
        &mut self,
        global_id: &GlobalElementId,
        state_type: TypeId,
    ) -> ((GlobalElementId, TypeId), Option<ElementStateBox>) {
        let key = (global_id.clone(), state_type);
        self.next_frame.accessed_element_states.push(key.clone());
        let state = self
            .next_frame
            .element_states
            .remove(&key)
            .or_else(|| self.rendered_frame.element_states.remove(&key))
            .or_else(|| self.held.take(&key));
        (key, state)
    }

    #[inline(never)]
    fn insert_element_state(
        &mut self,
        key: (GlobalElementId, TypeId),
        state: ElementStateBox,
    ) -> Option<ElementStateBox> {
        self.next_frame.element_states.insert(key, state)
    }

    #[inline(never)]
    fn observe_keyed_state<S: 'static>(state: &Entity<S>, current_view: EntityId, cx: &mut App) {
        cx.observe(state, move |_, cx| {
            cx.notify(current_view);
        })
        .detach();
    }
}

// #[derive(Clone, Copy, Eq, PartialEq, Hash)]
slotmap::new_key_type! {
    /// A unique identifier for a window.
    pub struct WindowId;
}

impl WindowId {
    /// Converts this window ID to a `u64`.
    pub fn as_u64(&self) -> u64 {
        self.0.as_ffi()
    }
}

impl From<u64> for WindowId {
    fn from(value: u64) -> Self {
        WindowId(slotmap::KeyData::from_ffi(value))
    }
}

/// A handle to a window with a specific root view type.
/// Note that this does not keep the window alive on its own.
#[derive(Deref, DerefMut)]
pub struct WindowHandle<V> {
    #[deref]
    #[deref_mut]
    pub(crate) any_handle: AnyWindowHandle,
    state_type: PhantomData<fn(V) -> V>,
}

impl<V> Debug for WindowHandle<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowHandle")
            .field("any_handle", &self.any_handle.id.as_u64())
            .finish()
    }
}

impl<V: 'static + Render> WindowHandle<V> {
    /// Creates a new handle from a window ID.
    /// This does not check if the root type of the window is `V`.
    pub fn new(id: WindowId) -> Self {
        WindowHandle {
            any_handle: AnyWindowHandle {
                id,
                state_type: TypeId::of::<V>(),
                root_entity_type_name: std::any::type_name::<V>(),
            },
            state_type: PhantomData,
        }
    }

    /// Get the root view out of this window.
    ///
    /// This will fail if the window is closed or if the root view's type does not match `V`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn root<C>(&self, cx: &mut C) -> Result<Entity<V>>
    where
        C: AppContext,
    {
        cx.update_window(self.any_handle, |root_view, _, _| {
            root_view
                .downcast::<V>()
                .map_err(|_| anyhow!("the type of the window's root view has changed"))
        })?
    }

    /// Updates the root view of this window.
    ///
    /// This will fail if the window has been closed or if the root view's type does not match
    #[track_caller]
    pub fn update<C, R>(
        &self,
        cx: &mut C,
        update: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> R,
    ) -> Result<R>
    where
        C: AppContext,
    {
        cx.update_window(self.any_handle, |root_view, window, cx| {
            let view = root_view
                .downcast::<V>()
                .map_err(|_| anyhow!("the type of the window's root view has changed"))?;

            Ok(view.update(cx, |view, cx| update(view, window, cx)))
        })?
    }

    /// Read the root view out of this window.
    ///
    /// This will fail if the window is closed or if the root view's type does not match `V`.
    pub fn read<'a>(&self, cx: &'a App) -> Result<&'a V> {
        let x = cx
            .windows
            .get(self.id)
            .and_then(|window| {
                window
                    .as_deref()
                    .and_then(|window| window.root.clone())
                    .map(|root_view| root_view.downcast::<V>())
            })
            .context("window not found")?
            .map_err(|_| anyhow!("the type of the window's root view has changed"))?;

        Ok(x.read(cx))
    }

    /// Read the root view out of this window, with a callback
    ///
    /// This will fail if the window is closed or if the root view's type does not match `V`.
    pub fn read_with<C, R>(&self, cx: &C, read_with: impl FnOnce(&V, &App) -> R) -> Result<R>
    where
        C: AppContext,
    {
        cx.read_window(self, |root_view, cx| read_with(root_view.read(cx), cx))
    }

    /// Read the root view pointer off of this window.
    ///
    /// This will fail if the window is closed or if the root view's type does not match `V`.
    pub fn entity<C>(&self, cx: &C) -> Result<Entity<V>>
    where
        C: AppContext,
    {
        cx.read_window(self, |root_view, _cx| root_view)
    }

    /// Check if this window is 'active'.
    ///
    /// Will return `None` if the window is closed or currently
    /// borrowed.
    pub fn is_active(&self, cx: &mut App) -> Option<bool> {
        cx.update_window(self.any_handle, |_, window, _| window.is_window_active())
            .ok()
    }
}

impl<V> Copy for WindowHandle<V> {}

impl<V> Clone for WindowHandle<V> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<V> PartialEq for WindowHandle<V> {
    fn eq(&self, other: &Self) -> bool {
        self.any_handle == other.any_handle
    }
}

impl<V> Eq for WindowHandle<V> {}

impl<V> Hash for WindowHandle<V> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.any_handle.hash(state);
    }
}

impl<V: 'static> From<WindowHandle<V>> for AnyWindowHandle {
    fn from(val: WindowHandle<V>) -> Self {
        val.any_handle
    }
}

/// A handle to a window with any root view type, which can be downcast to a window with a specific root view type.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct AnyWindowHandle {
    pub(crate) id: WindowId,
    state_type: TypeId,
    root_entity_type_name: &'static str,
}

impl AnyWindowHandle {
    /// Get the ID of this window.
    pub fn window_id(&self) -> WindowId {
        self.id
    }

    /// Returns the name of the window's declared root entity type.
    pub fn root_entity_type_name(&self) -> &'static str {
        self.root_entity_type_name
    }

    /// Attempt to convert this handle to a window handle with a specific root view type.
    /// If the types do not match, this will return `None`.
    pub fn downcast<T: 'static>(&self) -> Option<WindowHandle<T>> {
        if TypeId::of::<T>() == self.state_type {
            Some(WindowHandle {
                any_handle: *self,
                state_type: PhantomData,
            })
        } else {
            None
        }
    }

    /// Updates the state of the root view of this window.
    ///
    /// This will fail if the window has been closed.
    #[track_caller]
    pub fn update<C, R>(
        self,
        cx: &mut C,
        update: impl FnOnce(AnyView, &mut Window, &mut App) -> R,
    ) -> Result<R>
    where
        C: AppContext,
    {
        cx.update_window(self, update)
    }

    /// Read the state of the root view of this window.
    ///
    /// This will fail if the window has been closed.
    pub fn read<T, C, R>(self, cx: &C, read: impl FnOnce(Entity<T>, &App) -> R) -> Result<R>
    where
        C: AppContext,
        T: 'static,
    {
        let view = self
            .downcast::<T>()
            .context("the type of the window's root view has changed")?;

        cx.read_window(&view, read)
    }
}

impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, HandleError> {
        self.platform_window.window_handle()
    }
}

impl HasDisplayHandle for Window {
    fn display_handle(
        &self,
    ) -> std::result::Result<raw_window_handle::DisplayHandle<'_>, HandleError> {
        self.platform_window.display_handle()
    }
}

/// An identifier for an [`Element`].
///
/// Can be constructed with a string, a number, or both, as well
/// as other internal representations.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum ElementId {
    /// The ID of a View element
    View(EntityId),
    /// An integer ID.
    Integer(u64),
    /// A string based ID.
    Name(SharedString),
    /// A UUID.
    Uuid(Uuid),
    /// An ID that's equated with a focus handle.
    FocusHandle(FocusId),
    /// A combination of a name and an integer.
    NamedInteger(SharedString, u64),
    /// A path.
    Path(Arc<std::path::Path>),
    /// A code location.
    CodeLocation(core::panic::Location<'static>),
    /// A labeled child of an element.
    NamedChild(Arc<ElementId>, SharedString),
    /// A byte array ID (used for text-anchors)
    OpaqueId([u8; 20]),
}

impl ElementId {
    /// Constructs an `ElementId::NamedInteger` from a name and `usize`.
    pub fn named_usize(name: impl Into<SharedString>, integer: usize) -> ElementId {
        Self::NamedInteger(name.into(), integer as u64)
    }
}

impl Display for ElementId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ElementId::View(entity_id) => write!(f, "view-{}", entity_id)?,
            ElementId::Integer(ix) => write!(f, "{}", ix)?,
            ElementId::Name(name) => write!(f, "{}", name)?,
            ElementId::FocusHandle(_) => write!(f, "FocusHandle")?,
            ElementId::NamedInteger(s, i) => write!(f, "{}-{}", s, i)?,
            ElementId::Uuid(uuid) => write!(f, "{}", uuid)?,
            ElementId::Path(path) => write!(f, "{}", path.display())?,
            ElementId::CodeLocation(location) => write!(f, "{}", location)?,
            ElementId::NamedChild(id, name) => write!(f, "{}-{}", id, name)?,
            ElementId::OpaqueId(opaque_id) => write!(f, "{:x?}", opaque_id)?,
        }

        Ok(())
    }
}

impl TryInto<SharedString> for ElementId {
    type Error = anyhow::Error;

    fn try_into(self) -> anyhow::Result<SharedString> {
        if let ElementId::Name(name) = self {
            Ok(name)
        } else {
            anyhow::bail!("element id is not string")
        }
    }
}

impl From<u64> for ElementId {
    fn from(id: u64) -> Self {
        ElementId::Integer(id)
    }
}

impl From<usize> for ElementId {
    fn from(id: usize) -> Self {
        ElementId::Integer(id as u64)
    }
}

impl From<i32> for ElementId {
    fn from(id: i32) -> Self {
        Self::Integer(id as u64)
    }
}

impl From<SharedString> for ElementId {
    fn from(name: SharedString) -> Self {
        ElementId::Name(name)
    }
}

impl From<String> for ElementId {
    fn from(name: String) -> Self {
        ElementId::Name(name.into())
    }
}

impl From<Arc<str>> for ElementId {
    fn from(name: Arc<str>) -> Self {
        ElementId::Name(name.into())
    }
}

impl From<Arc<std::path::Path>> for ElementId {
    fn from(path: Arc<std::path::Path>) -> Self {
        ElementId::Path(path)
    }
}

impl From<&'static str> for ElementId {
    fn from(name: &'static str) -> Self {
        ElementId::Name(SharedString::new_static(name))
    }
}

impl<'a> From<&'a FocusHandle> for ElementId {
    fn from(handle: &'a FocusHandle) -> Self {
        ElementId::FocusHandle(handle.id)
    }
}

impl From<(&'static str, EntityId)> for ElementId {
    fn from((name, id): (&'static str, EntityId)) -> Self {
        ElementId::NamedInteger(SharedString::new_static(name), id.as_u64())
    }
}

impl From<(&'static str, usize)> for ElementId {
    fn from((name, id): (&'static str, usize)) -> Self {
        ElementId::NamedInteger(SharedString::new_static(name), id as u64)
    }
}

impl From<(SharedString, usize)> for ElementId {
    fn from((name, id): (SharedString, usize)) -> Self {
        ElementId::NamedInteger(name, id as u64)
    }
}

impl From<(&'static str, u64)> for ElementId {
    fn from((name, id): (&'static str, u64)) -> Self {
        ElementId::NamedInteger(SharedString::new_static(name), id)
    }
}

impl From<Uuid> for ElementId {
    fn from(value: Uuid) -> Self {
        Self::Uuid(value)
    }
}

impl From<(&'static str, u32)> for ElementId {
    fn from((name, id): (&'static str, u32)) -> Self {
        ElementId::NamedInteger(SharedString::new_static(name), u64::from(id))
    }
}

impl<T: Into<SharedString>> From<(ElementId, T)> for ElementId {
    fn from((id, name): (ElementId, T)) -> Self {
        ElementId::NamedChild(Arc::new(id), name.into())
    }
}

impl From<&'static core::panic::Location<'static>> for ElementId {
    fn from(location: &'static core::panic::Location<'static>) -> Self {
        ElementId::CodeLocation(*location)
    }
}

impl From<[u8; 20]> for ElementId {
    fn from(opaque_id: [u8; 20]) -> Self {
        ElementId::OpaqueId(opaque_id)
    }
}

/// A rectangle to be rendered in the window at the given position and size.
/// Passed as an argument [`Window::paint_quad`].
#[derive(Clone)]
pub struct PaintQuad {
    /// The bounds of the quad within the window.
    pub bounds: Bounds<Pixels>,
    /// The radii of the quad's corners.
    pub corner_radii: Corners<Pixels>,
    /// The background color of the quad.
    pub background: Background,
    /// The widths of the quad's borders.
    pub border_widths: Edges<Pixels>,
    /// The color of the quad's borders.
    pub border_color: Hsla,
    /// The style of the quad's borders.
    pub border_style: BorderStyle,
}

/// One thing painted while tracing ([`Window::start_trace`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Traced {
    /// Where it was laid out in the window.
    pub bounds: Bounds<Pixels>,
    /// A box's corner radius, its first corner's.
    pub radius: Pixels,
    /// Whether it is a row of a line of text rather than a box.
    pub text: bool,
}

impl PaintQuad {
    /// Sets the corner radii of the quad.
    pub fn corner_radii(self, corner_radii: impl Into<Corners<Pixels>>) -> Self {
        PaintQuad {
            corner_radii: corner_radii.into(),
            ..self
        }
    }

    /// Sets the border widths of the quad.
    pub fn border_widths(self, border_widths: impl Into<Edges<Pixels>>) -> Self {
        PaintQuad {
            border_widths: border_widths.into(),
            ..self
        }
    }

    /// Sets the border color of the quad.
    pub fn border_color(self, border_color: impl Into<Hsla>) -> Self {
        PaintQuad {
            border_color: border_color.into(),
            ..self
        }
    }

    /// Sets the background color of the quad.
    pub fn background(self, background: impl Into<Background>) -> Self {
        PaintQuad {
            background: background.into(),
            ..self
        }
    }
}

/// Creates a quad with the given parameters.
pub fn quad(
    bounds: Bounds<Pixels>,
    corner_radii: impl Into<Corners<Pixels>>,
    background: impl Into<Background>,
    border_widths: impl Into<Edges<Pixels>>,
    border_color: impl Into<Hsla>,
    border_style: BorderStyle,
) -> PaintQuad {
    PaintQuad {
        bounds,
        corner_radii: corner_radii.into(),
        background: background.into(),
        border_widths: border_widths.into(),
        border_color: border_color.into(),
        border_style,
    }
}

/// Creates a filled quad with the given bounds and background color.
pub fn fill(bounds: impl Into<Bounds<Pixels>>, background: impl Into<Background>) -> PaintQuad {
    PaintQuad {
        bounds: bounds.into(),
        corner_radii: (0.).into(),
        background: background.into(),
        border_widths: (0.).into(),
        border_color: transparent_black(),
        border_style: BorderStyle::default(),
    }
}

/// Creates a rectangle outline with the given bounds, border color, and a 1px border width
pub fn outline(
    bounds: impl Into<Bounds<Pixels>>,
    border_color: impl Into<Hsla>,
    border_style: BorderStyle,
) -> PaintQuad {
    PaintQuad {
        bounds: bounds.into(),
        corner_radii: (0.).into(),
        background: transparent_black().into(),
        border_widths: (1.).into(),
        border_color: border_color.into(),
        border_style,
    }
}

#[inline(never)]
fn with_element_arena_erased(callback: &mut dyn FnMut(&mut Arena)) -> Result<(), AccessError> {
    if let Some(arena_pointer) = CURRENT_ELEMENT_ARENA.try_with(Cell::get)? {
        // SAFETY: The pointer is valid for the duration of the draw operation
        // that set it, and we're being called during that same draw.
        let arena_cell = unsafe { &*arena_pointer };
        callback(&mut arena_cell.borrow_mut());
        Ok(())
    } else {
        ELEMENT_ARENA.try_with(|arena| callback(&mut arena.borrow_mut()))
    }
}

/// A corner's radius in a shadow spread by `spread`, as CSS Backgrounds rounds it: grown by it, but less where the
/// corner is sharper than the spread, so a square corner stays square.
/// <https://drafts.csswg.org/css-backgrounds/#shadow-shape>
fn spread_radius(radius: Pixels, spread: Pixels) -> Pixels {
    if radius <= Pixels::ZERO || radius >= spread {
        return match radius <= Pixels::ZERO {
            true => Pixels::ZERO,
            false => (radius + spread).max(Pixels::ZERO),
        };
    }
    let short = f32::from(radius) / f32::from(spread) - 1.;
    radius + spread * (1. + short.powi(3))
}

/// The whole pixels `bounds` covers any of.
fn every_pixel_of(bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
    let whole = |edge: ScaledPixels, to: fn(f32) -> f32| ScaledPixels(to(edge.0));
    Bounds::from_corners(
        bounds.origin.map(|edge| whole(edge, f32::floor)),
        bounds.bottom_right().map(|edge| whole(edge, f32::ceil)),
    )
}

/// Whether the middle of a box, as large as `middle`, is worth a plain rectangle of its own: a smaller one is drawn as
/// quickly with its edges.
fn worth_splitting(middle: Size<ScaledPixels>) -> bool {
    let (wide, tall) = (middle.width.0, middle.height.0);
    wide > 0. && tall > 0. && wide * tall >= 16. * 16.
}

/// `bounds` less the pixels it covers only part of.
fn whole_pixels_in(bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
    let whole = |edge: ScaledPixels, to: fn(f32) -> f32| ScaledPixels(to(edge.0));
    Bounds::from_corners(
        bounds.origin.map(|edge| whole(edge, f32::ceil)),
        bounds.bottom_right().map(|edge| whole(edge, f32::floor)),
    )
}

#[cfg(test)]
mod tests {
    use std::{
        borrow::Cow,
        cell::{Cell, RefCell},
        path::PathBuf,
        rc::Rc,
        sync::Arc,
        time::Duration,
    };

    use smallvec::SmallVec;

    use super::{FocusId, Took};
    use crate::elements::ScrollHandle;
    use crate::executor::TaskExt as _;
    use crate::window::WindowHandle;
    use crate::{
        AnyWindowHandle, AppContext as _, AtlasKey, BackGestureEvent, BackGesturePhase, Bounds,
        ContentMask, Context, Corners, CursorStyle, DevicePixels, DispatchPhase, DragMoveEvent,
        Empty, Entity, ExternalDragPayload, ExternalPaths, ExternalText, FileDragPaths,
        FileDropEvent, FocusHandle, FontId, GlyphId, InputEvent as _, InteractiveElement as _,
        IntoElement, KeyDownEvent, Keystroke, LongPressEvent, MouseButton, MouseDownEvent,
        MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, PlatformAtlas as _, PlatformInput,
        Point, Render, RenderGlyphParams, RenderImage, RenderSvgParams, RequestFrameOptions,
        ScaledPixels, SharedString, StatefulInteractiveElement as _, Styled, TestAppContext,
        ThermalState, TouchDragEvent, TouchEvent, TouchId, TouchPhase, Underline, UnderlineStyle,
        Window, WindowAppearance, WindowBounds, WindowOptions, canvas, div, hsla, point,
        prelude::FluentBuilder as _, px, size,
    };

    /// What was pressed, hovered or scrolled, by name.
    type Heard = Rc<RefCell<Vec<&'static str>>>;

    /// A box that says it is pressed and scrolled at.
    fn hears(name: &'static str, heard: &Heard) -> crate::Stateful<crate::Div> {
        let (pressed, scrolled) = (heard.clone(), heard.clone());
        div()
            .id(name)
            .on_mouse_down(MouseButton::Left, move |_, _, _| {
                pressed.borrow_mut().push(name)
            })
            .on_scroll_wheel(move |_, _, _| scrolled.borrow_mut().push(name))
    }

    struct Drawn(Rc<dyn Fn(&mut Window, &mut crate::App) -> crate::AnyElement>);

    impl Render for Drawn {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            (self.0)(window, cx)
        }
    }

    fn drawn<E: IntoElement>(
        cx: &mut TestAppContext,
        draw: impl Fn(&mut Window, &mut crate::App) -> E + 'static,
    ) -> &mut crate::VisualTestContext {
        let (_, cx) = cx.add_window_view(|_, _| {
            Drawn(Rc::new(move |window, cx| {
                draw(window, cx).into_any_element()
            }))
        });
        cx.simulate_resize(size(px(200.), px(200.)));
        cx
    }

    /// What hears a press at `at`, and then the wheel there.
    fn heard_at(
        at: Point<Pixels>,
        heard: &Heard,
        cx: &mut crate::VisualTestContext,
    ) -> [Vec<&'static str>; 2] {
        cx.simulate_mouse_move(at, None, crate::Modifiers::none());
        cx.simulate_click(at, crate::Modifiers::none());
        let pressed = heard.take();
        cx.simulate_event(crate::ScrollEvent {
            position: at,
            delta: crate::ScrollDelta::Pixels(point(px(0.), px(-1.))),
            ..Default::default()
        });
        [pressed, heard.take()]
    }

    /// A path isn't turned with what it is painted among, nor is its clip: a ring in a wide footer that clips, drawn
    /// under its own `rotate(-90deg)`, was clipped to the footer stood on its end.
    #[crate::test]
    fn a_path_under_a_turn_is_clipped_where_it_shows(cx: &mut crate::TestAppContext) {
        use crate::{AppContext as _, InteractiveElement as _, ParentElement as _, Styled as _};
        struct Footer;
        impl crate::Render for Footer {
            fn render(
                &mut self,
                _: &mut crate::Window,
                _: &mut crate::Context<Self>,
            ) -> impl crate::IntoElement {
                let ring = crate::canvas(
                    |_, _, _| {},
                    |bounds, _, window, _| {
                        window.with_paint_turn(bounds.center(), |window| {
                            let mut path = crate::PathBuilder::fill();
                            path.move_to(bounds.origin);
                            path.line_to(bounds.top_right());
                            path.line_to(bounds.bottom_right());
                            path.close();
                            window.paint_path(path.build().unwrap(), crate::black());
                        })
                    },
                );
                crate::div()
                    .id("footer")
                    .w(crate::px(400.))
                    .h(crate::px(20.))
                    .overflow_hidden()
                    .child(ring.absolute().left(crate::px(300.)).size(crate::px(20.)))
            }
        }
        let window = cx.add_window(|_, _| Footer);
        cx.run_until_parked();
        let clip = cx.update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            let path = &window.rendered_frame.scene.paths[0];
            let scale = window.scale_factor();
            path.paint
                .content_mask
                .bounds
                .map(|side| crate::px(side.0 / scale))
        });
        assert_eq!(
            clip.unwrap(),
            crate::bounds(
                crate::Point::default(),
                crate::size(crate::px(400.), crate::px(20.))
            )
        );
    }

    #[gpui::test]
    fn a_box_over_another_hears_the_pointer_and_what_it_stands_in_does(cx: &mut TestAppContext) {
        let heard = Heard::default();
        let cx = drawn(cx, {
            let heard = heard.clone();
            move |_, _| {
                hears("page", &heard)
                    .pointer_box(false)
                    .size_full()
                    .child(
                        hears("card", &heard)
                            .pointer_box(false)
                            .absolute()
                            .size(px(100.)),
                    )
                    // It does nothing of its own, and what is in it lies past its edge.
                    .child(
                        hears("strip", &heard)
                            .pointer_box(false)
                            .absolute()
                            .size(px(20.))
                            .child(
                                div()
                                    .absolute()
                                    .pointer_box(true)
                                    .left(px(40.))
                                    .size(px(20.)),
                            ),
                    )
            }
        });
        let at = |x: f32, y: f32| point(px(x), px(y));
        let both = |names: &[&'static str]| [names.to_vec(), names.to_vec()];
        assert_eq!(heard_at(at(50., 50.), &heard, cx), both(&["card", "page"]));
        assert_eq!(heard_at(at(10., 10.), &heard, cx), both(&["strip", "page"]));
        assert_eq!(heard_at(at(50., 10.), &heard, cx), both(&["strip", "page"]));
        assert_eq!(heard_at(at(150., 150.), &heard, cx), both(&["page"]));
    }

    #[gpui::test]
    fn the_wheel_over_a_box_is_for_what_scrolls_around_it_or_behind(cx: &mut TestAppContext) {
        let heard = Heard::default();
        let (page, thread) = (crate::ScrollHandle::new(), crate::ScrollHandle::new());
        let cx = drawn(cx, {
            let (heard, page, thread) = (heard.clone(), page.clone(), thread.clone());
            move |_, _| {
                let scroller = |handle: &crate::ScrollHandle, name: &'static str| {
                    (hears(name, &heard)
                        .pointer_box(false)
                        .absolute()
                        .size_full())
                    .overflow_y_scroll()
                    .track_scroll(handle)
                    .child(div().h(px(1000.)))
                };
                div()
                    .size_full()
                    .child(scroller(&page, "page"))
                    .child(scroller(&thread, "thread"))
                    .child(
                        hears("pill", &heard)
                            .pointer_box(true)
                            .absolute()
                            .size(px(50.)),
                    )
            }
        });
        let at = point(px(10.), px(10.));
        // Pressed, it is pressed alone; the wheel over it is the thread's, and not that of the page behind the thread.
        assert_eq!(
            heard_at(at, &heard, cx),
            [vec!["pill"], vec!["pill", "thread"]]
        );
        assert_eq!((thread.offset().y, page.offset().y), (px(-1.), px(0.)));
        // Scrolled to its end, the thread keeps it all the same.
        cx.simulate_event(crate::ScrollEvent {
            position: at,
            delta: crate::ScrollDelta::Pixels(point(px(0.), px(-9000.))),
            ..Default::default()
        });
        heard.take();
        assert_eq!(heard_at(at, &heard, cx)[1], ["pill", "thread"]);
        assert_eq!(page.offset().y, px(0.));
    }

    #[gpui::test]
    fn a_box_the_pointer_goes_through_lets_it_to_what_is_behind(cx: &mut TestAppContext) {
        let heard = Heard::default();
        let cx = drawn(cx, {
            let heard = heard.clone();
            move |_, _| {
                div()
                    .size_full()
                    .child(
                        hears("card", &heard)
                            .pointer_box(false)
                            .absolute()
                            .size_full(),
                    )
                    .child(
                        hears("veil", &heard)
                            .pointer_box(true)
                            .pointer_events(false)
                            .absolute()
                            .size_full()
                            // An element that isn't hit as a box goes the same way.
                            .child(hears("in", &heard).size(px(50.)))
                            .child(
                                hears("button", &heard)
                                    .pointer_box(false)
                                    .pointer_events(true)
                                    .size(px(50.)),
                            ),
                    )
                    .child(
                        hears("unseen", &heard)
                            .pointer_box(true)
                            .invisible()
                            .absolute()
                            .size_full(),
                    )
            }
        });
        let at = |y: f32| point(px(10.), px(y));
        assert_eq!(heard_at(at(10.), &heard, cx)[0], ["card"]);
        assert_eq!(heard_at(at(60.), &heard, cx)[0], ["button", "veil"]);
        assert_eq!(heard_at(at(150.), &heard, cx)[0], ["card"]);
    }

    #[gpui::test]
    fn a_view_drawn_again_as_it_was_stands_in_what_it_is_in_now(cx: &mut TestAppContext) {
        let (heard, before) = (Heard::default(), Rc::new(Cell::new(0)));
        let view = cx.new({
            let heard = heard.clone();
            |_| {
                Drawn(Rc::new(move |_, _| {
                    (hears("row", &heard).pointer_box(false).size_full())
                        .child(hears("button", &heard).pointer_box(false).size_full())
                        .into_any_element()
                }))
            }
        });
        let cx = drawn(cx, {
            let (heard, before) = (heard.clone(), before.clone());
            move |_, _| {
                div()
                    .size_full()
                    .children((0..before.get()).map(|_| div().absolute().pointer_box(true)))
                    .child(
                        hears("page", &heard).pointer_box(false).size_full().child(
                            crate::AnyView::from(view.clone())
                                .cached(crate::StyleRefinement::default().size_full()),
                        ),
                    )
            }
        });
        for count in [0, 3, 1] {
            before.set(count);
            cx.update(|window, cx| {
                cx.notify(window.root::<Drawn>().flatten().unwrap().entity_id())
            });
            cx.run_until_parked();
            assert_eq!(
                heard_at(point(px(10.), px(10.)), &heard, cx)[0],
                ["button", "row", "page"]
            );
        }
    }

    /// What is as wide as its room was measured to be the frame before, as a container query is.
    struct Measured {
        width: Rc<Cell<Pixels>>,
        drawn: Rc<Cell<Pixels>>,
    }

    impl Render for Measured {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl crate::IntoElement {
            self.drawn.set(self.width.get());
            let width = self.width.clone();
            div().size_full().child(
                canvas(
                    move |bounds, window, _| {
                        if width.replace(bounds.size.width) != bounds.size.width {
                            window.refresh();
                        }
                    },
                    |_, _, _, _| {},
                )
                .size_full(),
            )
        }
    }

    #[gpui::test]
    fn a_redraw_asked_for_as_the_window_is_drawn_comes_after_it(cx: &mut TestAppContext) {
        let drawn = Rc::new(Cell::new(px(0.)));
        let (_, cx) = cx.add_window_view({
            let drawn = drawn.clone();
            move |_, _| Measured {
                width: Rc::default(),
                drawn,
            }
        });
        for width in [px(900.), px(400.)] {
            cx.simulate_resize(size(width, px(300.)));
            cx.run_until_parked();
            // The next frame, which a platform draws of a window that asks for one.
            cx.update(|_, _| {});
            assert_eq!(drawn.get(), width);
        }
    }

    /// A row beside a room `room` wide, itself drawn by how wide that room was last measured to be, in a part kept from
    /// frame to frame or in none.
    struct MeasuredFirst {
        room: Rc<Cell<Pixels>>,
        measured: Rc<Cell<Pixels>>,
        drawn: Rc<RefCell<Vec<Pixels>>>,
        kept: bool,
    }

    impl Render for MeasuredFirst {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl crate::IntoElement {
            let (room, measured, drawn) =
                (self.room.get(), self.measured.clone(), self.drawn.clone());
            let row = move || {
                drawn.borrow_mut().push(measured.get());
                let measured = measured.clone();
                div().size_full().child(
                    canvas(
                        move |bounds, window, _| {
                            if measured.replace(bounds.size.width) != bounds.size.width {
                                window.refresh_before_shown();
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .size_full(),
                )
            };
            let row = match self.kept {
                true => crate::kept("row", (), move |_, _| row()).into_any_element(),
                false => row().into_any_element(),
            };
            div().w(room).h(px(100.)).child(row)
        }
    }

    #[gpui::test]
    fn a_size_known_as_the_window_is_drawn_is_gone_by_before_it_is_shown(cx: &mut TestAppContext) {
        for kept in [false, true] {
            let room = Rc::new(Cell::new(px(300.)));
            let drawn = Rc::<RefCell<Vec<Pixels>>>::default();
            let (view, cx) = cx.add_window_view({
                let (room, drawn) = (room.clone(), drawn.clone());
                move |_, _| MeasuredFirst {
                    room,
                    measured: Rc::default(),
                    drawn,
                    kept,
                }
            });
            assert_eq!(drawn.take().last(), Some(&px(300.)));
            room.set(px(200.));
            let shown = cx.update(|window, cx| {
                window.refresh();
                // One frame as the platform asks for it: what it leaves is shown.
                window.draw(cx).clear(cx);
                drawn.take()
            });
            assert_eq!(shown, [px(300.), px(200.)], "kept: {kept}");
            // Measured as it was, it is drawn once.
            let shown = cx.update(|window, cx| {
                window.refresh_whole();
                window.draw(cx).clear(cx);
                drawn.take()
            });
            assert_eq!(shown, [px(200.)], "kept: {kept}");
            drop(view);
        }
    }

    /// Asks for another frame before each is shown, for as long as it is drawn by a size that isn't `settles` yet.
    struct Unsettled {
        size: Rc<Cell<usize>>,
        settles: usize,
    }

    impl Render for Unsettled {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl crate::IntoElement {
            let (size, settles) = (self.size.clone(), self.settles);
            canvas(
                move |_, window, _| {
                    if size.get() < settles {
                        size.set(size.get() + 1);
                        window.refresh_before_shown();
                    }
                },
                |_, _, _, _| {},
            )
            .size_full()
        }
    }

    #[gpui::test]
    fn a_size_that_does_not_settle_waits_for_the_next_frame(cx: &mut TestAppContext) {
        let size = Rc::new(Cell::new(20));
        let of = size.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Unsettled {
            size: of,
            settles: 20,
        });
        size.set(0);
        cx.update(|window, cx| {
            window.refresh_whole();
            window.draw(cx).clear(cx);
            assert_eq!(size.get(), 5, "a frame is drawn a few times at most");
            assert!(window.invalidator.is_dirty(), "and the next goes on");
        });
    }

    #[gpui::test]
    async fn test_focus_handle_release(cx: &mut TestAppContext) {
        let (handle, survivor) = cx.update(|cx| (cx.focus_handle(), cx.focus_handle()));
        let handle_id = handle.id;
        let weak_handle = handle.downgrade();
        let retained = handle.clone();
        drop(handle);

        cx.update(|_| {});
        cx.read(|cx| {
            let handles = cx.focus_handles.read();
            assert_eq!(handles.handles.len(), 2);
            assert!(handles.dropped_handles.is_empty());
        });
        assert_eq!(weak_handle.upgrade().as_ref(), Some(&retained));

        cx.background_spawn(async move { drop(retained) }).await;
        assert_eq!(weak_handle.upgrade(), None);
        cx.read(|cx| {
            assert_eq!(cx.focus_handles.read().dropped_handles, [handle_id]);
        });
        cx.update(|_| {});
        cx.read(|cx| {
            let handles = cx.focus_handles.read();
            assert_eq!(handles.handles.keys().collect::<Vec<_>>(), [survivor.id]);
            assert!(handles.dropped_handles.is_empty());
        });

        let replacements = cx.update(|cx| [cx.focus_handle(), cx.focus_handle()]);
        assert_eq!(weak_handle.upgrade(), None);
        cx.update(|cx| {
            drop(replacements);
            cx.defer(move |_| drop(survivor));
        });
        cx.read(|cx| {
            let handles = cx.focus_handles.read();
            assert_eq!(handles.handles.len(), 0);
            assert!(handles.dropped_handles.is_empty());
        });
    }

    #[gpui::test]
    fn test_dropped_focus_handle_blurs_only_its_windows(cx: &mut TestAppContext) {
        let windows = [
            cx.add_window(|_, _| EmptyView),
            cx.add_window(|_, _| EmptyView),
            cx.add_window(|_, _| EmptyView),
            cx.add_window(|_, _| EmptyView),
            cx.add_window(|_, _| EmptyView),
        ];
        let (handle, other_handle, survivor) =
            cx.update(|cx| (cx.focus_handle(), cx.focus_handle(), cx.focus_handle()));
        for window in &windows[..2] {
            window
                .update(cx, |_, window, cx| window.focus(&handle, cx))
                .expect("window exists");
        }
        windows[2]
            .update(cx, |_, window, cx| window.focus(&other_handle, cx))
            .expect("window exists");
        windows[3]
            .update(cx, |_, window, cx| window.focus(&survivor, cx))
            .expect("window exists");

        cx.update(|cx| {
            for _ in 0..1_000 {
                drop(cx.focus_handle());
            }
            drop((handle, other_handle));
        });
        for window in &windows[..3] {
            window
                .update(cx, |_, window, _| assert_eq!(window.focus, None))
                .expect("window exists");
        }
        windows[3]
            .update(cx, |_, window, cx| {
                assert_eq!(window.focused(cx).as_ref(), Some(&survivor));
                assert_eq!(window.focus_generation, 1);
            })
            .expect("window exists");
        windows[4]
            .update(cx, |_, window, _| {
                assert_eq!(window.focus, None);
                assert_eq!(window.focus_generation, 0);
            })
            .expect("window exists");
    }

    #[gpui::test]
    fn test_native_close_defers_app_access(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| EmptyView);
        let platform_window = cx.test_window(window.into());
        {
            let app = cx.app.borrow_mut();
            platform_window.simulate_close();
            assert!(app.windows.contains_key(window.window_id()));
        }
        cx.run_until_parked();
        assert!(!cx.app.borrow().windows.contains_key(window.window_id()));
    }

    #[cfg(feature = "profiler")]
    #[gpui::test]
    fn test_frame_requests_and_skips_are_journaled(cx: &mut TestAppContext) {
        use crate::FrameRequestSource;
        use crate::profiler::journal::{
            self, ForegroundJournalEntry, FrameSkipReason, IntervalBoundary,
        };
        use gpui_scheduler::Instant;

        cx.app.borrow_mut().mode = crate::app::GpuiMode::Production;
        let window = cx.add_window(|_, _| EmptyView);
        let platform_window = cx.test_window(window.into());
        platform_window.simulate_frame_request(RequestFrameOptions::default());
        let (journal, _guard) = journal::install_test_foreground_journal(64, 4);
        let mut collector = journal.collector();

        for (signal_at, source) in [
            (Some(Instant::now()), FrameRequestSource::NativeCallback),
            (Some(Instant::now()), FrameRequestSource::LocalSchedule),
            (None, FrameRequestSource::NativeCallback),
        ] {
            platform_window.simulate_frame_request(RequestFrameOptions {
                signal_at,
                signal_source: source,
                require_presentation: true,
                ..Default::default()
            });
            let entries = collector.collect_unseen().entries;
            let signal_index = entries
                .iter()
                .position(|entry| {
                    matches!(
                        entry,
                        ForegroundJournalEntry::PlatformSignal(signal)
                            if signal.window_id == window.window_id()
                                && signal.signal_at == signal_at
                                && signal.source == source
                                && signal_at.is_none_or(|at| signal.handled_at >= at)
                    )
                })
                .expect("frame request metadata");
            let skip_index = entries
                .iter()
                .position(|entry| {
                    matches!(
                        entry,
                        ForegroundJournalEntry::Boundary(IntervalBoundary::FrameSkipped(skipped))
                            if skipped.window_id == window.window_id()
                                && skipped.reason == FrameSkipReason::NoRenderNeeded
                    )
                })
                .expect("completed no-render boundary");
            assert!(signal_index < skip_index);
        }
    }

    #[cfg(feature = "profiler")]
    #[gpui::test]
    fn test_frame_demand_survives_throttling(cx: &mut TestAppContext) {
        use crate::profiler::journal::{
            self, ForegroundJournalEntry, FrameSkipReason, IntervalBoundary,
        };
        use gpui_scheduler::Instant;

        // Test mode draws during effect flushing, bypassing platform frame throttling.
        cx.app.borrow_mut().mode = crate::app::GpuiMode::Production;
        let (journal, _guard) = journal::install_test_foreground_journal(256, 4);
        let mut collector = journal.collector();
        for (initially_dirty, schedule_callback) in [(true, false), (false, true)] {
            // Keep the throttle closed without depending on short wall-clock deadlines.
            let window = cx
                .app
                .borrow_mut()
                .open_window_sync(
                    WindowOptions {
                        inactive_frame_interval: Some(Duration::from_secs(3600)),
                        ..Default::default()
                    },
                    |_, cx| cx.new(|_| EmptyView),
                )
                .expect("open inactive test window");
            let platform_window = cx.test_window(window.into());
            platform_window.simulate_active_status_change(false);
            platform_window.simulate_frame_request(RequestFrameOptions::default());
            let callback_ran = Rc::new(Cell::new(false));
            let draws_before = window
                .update(cx, |_, window, _| {
                    let draws_before = window
                        .frame_duration_snapshot()
                        .draw_duration_histogram
                        .len();
                    if initially_dirty {
                        window.refresh();
                    }
                    if schedule_callback {
                        window.on_next_frame({
                            let callback_ran = callback_ran.clone();
                            move |window, _| {
                                callback_ran.set(true);
                                window.refresh();
                            }
                        });
                    }
                    draws_before
                })
                .expect("schedule throttled frame");
            // Skips only seal retained work, so give the throttled skip some.
            let input_at = Instant::now();
            journal::record_input(journal::InputTiming {
                kind: "test",
                start: input_at,
                end: input_at,
                caused_invalidation: false,
            });
            collector.collect_unseen();
            let wakes_before = platform_window.frame_wake_count();
            platform_window.simulate_frame_request(RequestFrameOptions {
                signal_at: Some(Instant::now()),
                ..Default::default()
            });
            window
                .update(cx, |_, window, _| {
                    assert_eq!(
                        window
                            .frame_duration_snapshot()
                            .draw_duration_histogram
                            .len(),
                        draws_before,
                    );
                })
                .expect("inspect deferred frame");
            assert!(!callback_ran.get());
            assert!(platform_window.frame_scheduled());
            assert!(platform_window.frame_wake_count() > wakes_before);
            assert!(collector.collect_unseen().entries.iter().any(|entry| {
                matches!(
                    entry,
                    ForegroundJournalEntry::Boundary(IntervalBoundary::FrameSkipped(skipped))
                        if skipped.window_id == window.window_id()
                            && skipped.reason == FrameSkipReason::InactiveFrameRateLimit
                )
            }));
            platform_window.simulate_frame_request(RequestFrameOptions {
                signal_at: Some(Instant::now()),
                require_presentation: true,
                ..Default::default()
            });
            window
                .update(cx, |_, window, _| {
                    assert_eq!(
                        window
                            .frame_duration_snapshot()
                            .draw_duration_histogram
                            .len(),
                        draws_before + 1,
                    );
                })
                .expect("inspect presented frame");
            assert_eq!(callback_ran.get(), schedule_callback);
        }
    }

    #[cfg(feature = "profiler")]
    #[gpui::test]
    fn test_throttled_input_records_no_input_latency(cx: &mut TestAppContext) {
        struct NotifiesOnMouseMove;

        impl Render for NotifiesOnMouseMove {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                div()
                    .size_full()
                    .on_mouse_move(cx.listener(|_, _, _, cx| cx.notify()))
            }
        }

        // Test mode draws during effect flushing, bypassing platform frame throttling.
        cx.app.borrow_mut().mode = crate::app::GpuiMode::Production;
        let window = cx
            .app
            .borrow_mut()
            .open_window_sync(
                WindowOptions {
                    // Keep the throttle closed without depending on short
                    // wall-clock deadlines.
                    inactive_frame_interval: Some(Duration::from_secs(3600)),
                    ..Default::default()
                },
                |_, cx| cx.new(|_| NotifiesOnMouseMove),
            )
            .expect("open test window");
        let mut platform_window = cx.test_window(window.into());
        let unthrottled_frame = RequestFrameOptions {
            require_presentation: true,
            ..Default::default()
        };
        let move_mouse = |platform_window: &mut crate::TestWindow, x| {
            platform_window.simulate_input(PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(x), px(10.)),
                pressed_button: None,
                modifiers: Default::default(),
            }));
        };
        // Input latency, dirty-to-present and draw sample counts.
        let samples = |cx: &mut TestAppContext| {
            window
                .update(cx, |_, window, _| {
                    let frames = window.frame_duration_snapshot();
                    (
                        window.input_latency_snapshot().latency_histogram.len(),
                        frames.dirty_to_present_histogram.len(),
                        frames.draw_duration_histogram.len(),
                    )
                })
                .expect("read window profiler")
        };

        platform_window.simulate_active_status_change(false);
        platform_window.simulate_frame_request(unthrottled_frame);
        let (_, dirty_before, draws_before) = samples(cx);

        move_mouse(&mut platform_window, 10.);
        platform_window.simulate_frame_request(RequestFrameOptions::default());
        assert_eq!(
            samples(cx),
            (0, dirty_before, draws_before),
            "the inactive window's frame should be throttled"
        );
        move_mouse(&mut platform_window, 20.);
        platform_window.simulate_frame_request(unthrottled_frame);
        assert_eq!(samples(cx), (0, dirty_before, draws_before + 1));

        platform_window.simulate_active_status_change(true);
        platform_window.simulate_frame_request(unthrottled_frame);
        move_mouse(&mut platform_window, 30.);
        platform_window.simulate_frame_request(RequestFrameOptions::default());
        let (input_samples, dirty_samples, _) = samples(cx);
        assert_eq!(input_samples, 1);
        assert!(dirty_samples > dirty_before);
    }

    /// A stale cache is only visible if the snapshot reports GPUI's cached
    /// value separately from what the platform reports now.
    #[gpui::test]
    fn test_debug_state_reports_cached_and_platform_values(cx: &mut TestAppContext) {
        use crate::WindowVisibility;

        let window = cx.add_window(|_, _| EmptyView);
        let window_id = window.window_id().as_u64();
        let window_state = |cx: &mut TestAppContext| {
            let state = cx.update(|cx| cx.debug_state());
            state["windows"]
                .as_array()
                .and_then(|windows| windows.iter().find(|window| window["id"] == window_id))
                .cloned()
                .expect("the open window is listed")
        };

        let state = window_state(cx);
        assert_eq!(state["visibility"]["cached"], "Visible");
        assert_eq!(state["visibility"]["platform"], "Visible");

        cx.test_window(window.into())
            .simulate_visibility_change(WindowVisibility::Hidden);
        let state = window_state(cx);
        assert_eq!(state["visibility"]["cached"], "Hidden");
        assert_eq!(state["visibility"]["platform"], "Hidden");
    }

    /// Visibility transitions reach observers exactly once each, with the new
    /// state already stored on the window, and never wake the platform for a
    /// frame: the platform requests one itself when it resumes presenting.
    /// What an element keeps from frame to frame stays as others come and go around it, goes with the first frame the element
    /// isn't in, and is made anew as it comes back.
    #[gpui::test]
    fn test_element_states_stay_and_go_with_their_elements(cx: &mut TestAppContext) {
        struct Rows {
            shown: Vec<usize>,
            made: Rc<Cell<usize>>,
            held: Rc<RefCell<Vec<(usize, usize)>>>,
        }
        impl Render for Rows {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let (made, held) = (self.made.clone(), self.held.clone());
                let shown = self.shown.clone();
                canvas(
                    move |_, window, _| {
                        for row in shown {
                            window.with_id(row, |window| {
                                window.with_global_id("state".into(), |id, window| {
                                    window.with_element_state(id, |state, _| {
                                        let state = state.unwrap_or_else(|| {
                                            made.set(made.get() + 1);
                                            made.get()
                                        });
                                        held.borrow_mut().push((row, state));
                                        ((), state)
                                    })
                                })
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
            }
        }
        let held = Rc::new(RefCell::new(Vec::new()));
        let into = held.clone();
        let window = cx.add_window(|_, _| Rows {
            shown: vec![1, 2, 3],
            made: Rc::default(),
            held: into,
        });
        let frame = |shown: &[usize], cx: &mut TestAppContext| {
            held.borrow_mut().clear();
            let drawn = window.update(cx, |rows, window, cx| {
                rows.shown = shown.to_vec();
                cx.notify();
                window.refresh();
            });
            drawn.expect("it is open");
            cx.run_until_parked();
            held.borrow().clone()
        };
        assert_eq!(frame(&[1, 2, 3], cx), [(1, 1), (2, 2), (3, 3)]);
        assert_eq!(frame(&[3, 1, 4], cx), [(3, 3), (1, 1), (4, 4)]);
        assert_eq!(frame(&[1, 2], cx), [(1, 1), (2, 5)]);
        assert_eq!(frame(&[], cx), []);
        assert_eq!(frame(&[1, 2], cx), [(1, 6), (2, 7)]);
        assert_eq!(frame(&[1, 2], cx), [(1, 6), (2, 7)]);
    }

    #[gpui::test]
    fn test_window_visibility(cx: &mut TestAppContext) {
        use crate::WindowVisibility;

        let window = cx.add_window(|_, _| EmptyView);
        let observed = Rc::new(RefCell::new(Vec::new()));
        let _subscription = window
            .update(cx, {
                let observed = observed.clone();
                move |_, window, _| {
                    assert_eq!(window.visibility(), WindowVisibility::Visible);
                    assert!(window.is_visible());
                    window.observe_window_visibility(move |visibility, window, _| {
                        assert_eq!(window.visibility(), visibility);
                        observed.borrow_mut().push(visibility);
                    })
                }
            })
            .unwrap();
        let test_window = cx.test_window(window.into());
        let frame_wake_count = test_window.frame_wake_count();

        test_window.simulate_visibility_change(WindowVisibility::Hidden);
        assert_eq!(*observed.borrow(), [WindowVisibility::Hidden]);
        window
            .update(cx, |_, window, _| assert!(!window.is_visible()))
            .unwrap();

        // Platforms may report the same state again; observers only see changes.
        test_window.simulate_visibility_change(WindowVisibility::Hidden);
        assert_eq!(observed.borrow().len(), 1);

        test_window.simulate_visibility_change(WindowVisibility::Visible);
        assert_eq!(
            *observed.borrow(),
            [WindowVisibility::Hidden, WindowVisibility::Visible]
        );
        window
            .update(cx, |_, window, _| assert!(window.is_visible()))
            .unwrap();
        assert_eq!(test_window.frame_wake_count(), frame_wake_count);
    }

    /// App learns display state from the platform's display notifications,
    /// and a window from the platform's report of which display it is on.
    #[gpui::test]
    fn test_display_tracking(cx: &mut TestAppContext) {
        use crate::{DisplayChanges, DisplayEvent, DisplayId, Subscription};

        let sixty_hertz = Duration::from_secs(1) / 60;
        let one_hundred_twenty_hertz = Duration::from_secs(1) / 120;
        let one_hundred_forty_four_hertz = Duration::from_secs(1) / 144;

        let display_events = Rc::new(RefCell::new(Vec::new()));
        let _display_subscription = cx.update({
            let display_events = display_events.clone();
            move |cx| cx.observe_displays(move |event, _| display_events.borrow_mut().push(event))
        });

        let window = cx.add_window(|window, cx| DisplayTracker {
            refresh_intervals: Vec::new(),
            _subscription: cx.observe_window_display(
                window,
                |tracker: &mut DisplayTracker, window, cx| {
                    tracker.refresh_intervals.push(window.refresh_interval(cx));
                },
            ),
        });
        let window_notifications = Rc::new(RefCell::new(Vec::new()));
        let _window_subscription = window
            .update(cx, {
                let window_notifications = window_notifications.clone();
                move |_, window, cx| {
                    assert_eq!(window.refresh_interval(cx), Some(sixty_hertz));
                    window.observe_window_display(move |window, cx| {
                        window_notifications
                            .borrow_mut()
                            .push((window.display_id, window.refresh_interval(cx)));
                    })
                }
            })
            .unwrap();
        let test_window = cx.test_window(window.into());

        // The window may hear that it moved before App hears the display was
        // connected. App learns about the display before the window's
        // observers run, and the platform's later notification changes
        // nothing.
        cx.test_platform()
            .connect_display(DisplayId(2), Some(one_hundred_twenty_hertz));
        test_window.simulate_move_to_display(DisplayId(2));
        assert_eq!(
            window_notifications.take(),
            [(Some(DisplayId(2)), Some(one_hundred_twenty_hertz))]
        );
        assert_eq!(display_events.take(), [DisplayEvent::Added(DisplayId(2))]);
        cx.simulate_display_refresh_interval_change(DisplayId(2), Some(one_hundred_twenty_hertz));
        assert!(window_notifications.borrow().is_empty());

        // Platforms may report a move that isn't one.
        test_window.simulate_move_to_display(DisplayId(2));
        assert!(window_notifications.borrow().is_empty());

        cx.simulate_display_refresh_interval_change(
            DisplayId(2),
            Some(one_hundred_forty_four_hertz),
        );
        assert_eq!(
            window_notifications.take(),
            [(Some(DisplayId(2)), Some(one_hundred_forty_four_hertz))]
        );

        // Changes to a display the window isn't on don't notify it.
        cx.simulate_display_refresh_interval_change(DisplayId(1), Some(one_hundred_twenty_hertz));
        cx.simulate_display_removed(DisplayId(1));
        assert!(window_notifications.borrow().is_empty());

        assert_eq!(
            display_events.take(),
            [
                DisplayEvent::Changed {
                    id: DisplayId(2),
                    changes: DisplayChanges::REFRESH_INTERVAL,
                },
                DisplayEvent::Changed {
                    id: DisplayId(1),
                    changes: DisplayChanges::REFRESH_INTERVAL,
                },
                DisplayEvent::Removed(DisplayId(1)),
            ]
        );
        window
            .update(cx, |tracker, _, _| {
                assert_eq!(
                    tracker.refresh_intervals,
                    [
                        Some(one_hundred_twenty_hertz),
                        Some(one_hundred_forty_four_hertz)
                    ]
                );
            })
            .unwrap();

        struct DisplayTracker {
            refresh_intervals: Vec<Option<Duration>>,
            _subscription: Subscription,
        }

        impl Render for DisplayTracker {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                Empty
            }
        }
    }

    #[gpui::test]
    async fn test_window_opened_from_bounds_observer_uses_new_bounds(cx: &mut TestAppContext) {
        use crate::Subscription;

        struct BoundsObserver {
            _subscription: Subscription,
        }

        impl Render for BoundsObserver {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                Empty
            }
        }

        let opened_window = Rc::new(Cell::new(None));
        let window = cx.add_window({
            let opened_window = opened_window.clone();
            move |window, cx| BoundsObserver {
                _subscription: cx.observe_window_bounds(window, move |_, _, cx| {
                    opened_window.set(Some(
                        cx.open_window(WindowOptions::default(), |_, cx| cx.new(|_| EmptyView)),
                    ));
                }),
            }
        });
        window
            .update(cx, |_, window, _| window.activate_window())
            .unwrap();

        let new_size = size(px(400.), px(300.));
        cx.simulate_window_resize(window.into(), new_size);

        let opened_window = opened_window
            .take()
            .expect("bounds observer should have requested a window")
            .await
            .expect("requested window should open");
        let opened_size = opened_window
            .update(cx, |_, window, _| window.bounds().size)
            .unwrap();
        assert_eq!(opened_size, new_size);
    }

    #[gpui::test]
    fn test_fully_visible_bounds_preserve_layout_viewport(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| EmptyView);
        let mut platform_window = cx.test_window(window.into());
        platform_window.simulate_resize(size(px(400.), px(800.)));
        window
            .update(cx, |_, window, _| {
                assert_eq!(
                    window.visual_viewport_bounds(),
                    Bounds::new(Point::default(), size(px(400.), px(800.)))
                );
                assert_eq!(
                    window.fully_visible_bounds(),
                    window.visual_viewport_bounds()
                );
            })
            .unwrap();

        platform_window.simulate_frame_request(RequestFrameOptions::default());
        let wakes = platform_window.frame_wake_count();
        let visual_bounds = Bounds::new(point(px(10.), px(40.)), size(px(380.), px(460.)));
        platform_window.simulate_visual_viewport_change(visual_bounds);
        assert!(platform_window.frame_wake_count() > wakes);
        platform_window.simulate_frame_request(RequestFrameOptions::default());
        let wakes = platform_window.frame_wake_count();
        let insets = crate::WindowInsets {
            safe_area: crate::Edges {
                top: px(60.),
                right: px(20.),
                bottom: px(30.),
                left: px(-10.),
            },
            ime: crate::Edges {
                bottom: px(350.),
                ..Default::default()
            },
            ..Default::default()
        };
        platform_window.simulate_insets_change(insets.clone());
        assert!(platform_window.frame_wake_count() > wakes);
        window
            .update(cx, |_, window, cx| {
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                assert_eq!(window.insets(), insets);
                assert_eq!(window.viewport_size(), size(px(400.), px(800.)));
                assert_eq!(window.visual_viewport_bounds(), visual_bounds);
                assert_eq!(
                    window.fully_visible_bounds(),
                    Bounds::new(point(px(10.), px(60.)), size(px(370.), px(390.)))
                );
                window.request_virtual_keyboard();
                window.dismiss_virtual_keyboard();
                assert!(focus.is_focused(window));
                assert_eq!(window.viewport_size(), size(px(400.), px(800.)));
            })
            .unwrap();
        assert_eq!(platform_window.virtual_keyboard_requests(), 1);
        assert_eq!(platform_window.virtual_keyboard_dismissals(), 1);

        platform_window.simulate_insets_change(crate::WindowInsets {
            safe_area: crate::Edges {
                top: px(900.),
                left: px(500.),
                ..Default::default()
            },
            ..Default::default()
        });
        window
            .update(cx, |_, window, _| {
                assert_eq!(
                    window.fully_visible_bounds().size,
                    size(Pixels::ZERO, Pixels::ZERO)
                );
            })
            .unwrap();

        // Some backends update geometry snapshots without delivering inset callbacks.
        use crate::PlatformWindow as _;
        platform_window.on_insets_changed(Box::new(|_| {}));
        platform_window.simulate_insets_change(crate::WindowInsets::default());
        window
            .update(cx, |_, window, _| {
                assert_eq!(window.insets(), crate::WindowInsets::default());
            })
            .unwrap();
    }

    #[test]
    fn frame_throttle_tracks_display_refreshes() {
        let start = super::Instant::now();
        for (elapsed, interval) in [
            (Duration::from_micros(16_666), Duration::from_micros(16_667)),
            (Duration::from_micros(33_332), Duration::from_micros(33_333)),
        ] {
            let mut pacer = super::FramePacer::default();
            assert!(!pacer.should_defer(start, Some(interval)));
            assert!(pacer.should_defer(start + elapsed / 2, Some(interval)));
            assert!(!pacer.should_defer(start + elapsed, Some(interval)));
        }
    }

    #[test]
    fn frame_throttle_preserves_cadence_without_catching_up_after_stalls() {
        let start = super::Instant::now();
        let interval = Duration::from_micros(33_333);
        let mut pacer = super::FramePacer::default();
        assert!(!pacer.should_defer(start, Some(interval)));
        let delayed_frame = start + interval + Duration::from_millis(5);
        assert!(!pacer.should_defer(delayed_frame, Some(interval)));
        assert!(pacer.should_defer(start + interval + interval / 2, Some(interval)));
        assert!(!pacer.should_defer(start + interval * 2, Some(interval)));

        // Even a stall just short of another full interval must not cause a burst.
        let after_stall = start + interval * 4 - Duration::from_millis(1);
        assert!(!pacer.should_defer(after_stall, Some(interval)));
        assert!(pacer.should_defer(after_stall + interval / 2, Some(interval)));
        assert!(!pacer.should_defer(after_stall + interval, Some(interval)));
        // Mandatory presentation bypasses the limit and establishes a fresh cadence.
        let mandatory_frame = after_stall + interval + Duration::from_millis(2);
        assert!(!pacer.should_defer(mandatory_frame, None));
        assert!(pacer.should_defer(mandatory_frame + interval / 2, Some(interval)));
    }

    #[test]
    fn power_modes_preserve_frame_limits() {
        let options = WindowOptions::default();
        for (power_mode, active_interval, thermal_interval) in [
            (
                crate::PowerMode::LowPower,
                Some(Duration::from_micros(33_333)),
                Duration::from_micros(33_333),
            ),
            (
                crate::PowerMode::Unknown,
                None,
                Duration::from_micros(16_667),
            ),
            (
                crate::PowerMode::Balanced,
                None,
                Duration::from_micros(16_667),
            ),
            (
                crate::PowerMode::HighPower,
                None,
                Duration::from_micros(16_667),
            ),
        ] {
            assert_eq!(
                super::minimum_frame_interval(
                    true,
                    false,
                    options.inactive_frame_interval,
                    options.low_power_frame_interval,
                    options.thermal_frame_interval,
                    ThermalState::Nominal,
                    power_mode,
                ),
                active_interval,
            );
            assert_eq!(
                super::minimum_frame_interval(
                    true,
                    false,
                    options.inactive_frame_interval,
                    options.low_power_frame_interval,
                    options.thermal_frame_interval,
                    ThermalState::Serious,
                    power_mode,
                ),
                Some(thermal_interval),
            );
        }
    }

    #[test]
    fn frame_limits_combine_enabled_intervals() {
        let short = Some(Duration::from_millis(10));
        let long = Some(Duration::from_millis(100));
        for (inactive, low_power, thermal, expected) in [
            (long, short, short, long),
            (short, long, short, long),
            (short, short, long, long),
            (long, None, None, long),
            (None, long, None, long),
            (None, None, long, long),
            (None, None, None, None),
        ] {
            assert_eq!(
                super::minimum_frame_interval(
                    true,
                    true,
                    inactive,
                    low_power,
                    thermal,
                    ThermalState::Critical,
                    crate::PowerMode::LowPower,
                ),
                expected,
            );
        }
        assert_eq!(
            super::minimum_frame_interval(
                false,
                true,
                long,
                long,
                long,
                ThermalState::Critical,
                crate::PowerMode::LowPower,
            ),
            None,
        );
    }

    #[test]
    fn glyph_cache_reuses_tiles_until_cleared() {
        use crate::{
            AtlasKey, AtlasTextureId, AtlasTile, DevicePixels, FontId, GlyphId, HeadlessAtlas,
            IsZero as _, PlatformAtlas, RenderGlyphParams, Result, Size, TextSystem,
            WindowTextSystem, text_system::font_resolution_tests::CountingTextSystem,
        };
        use std::{
            borrow::Cow,
            sync::{
                Arc,
                atomic::{AtomicUsize, Ordering},
            },
        };

        struct CountingAtlas {
            inner: HeadlessAtlas,
            lookup_calls: AtomicUsize,
        }

        impl CountingAtlas {
            fn clear(&self) {
                self.inner.remove_where(&mut |_| true);
            }
        }

        impl PlatformAtlas for CountingAtlas {
            fn get_or_insert_with<'a>(
                &self,
                key: AtlasKey,
                build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
            ) -> Result<Option<AtlasTile>> {
                self.lookup_calls.fetch_add(1, Ordering::SeqCst);
                self.inner.get_or_insert_with(key, build)
            }

            fn remove(&self, key: &AtlasKey) {
                self.inner.remove(key);
            }

            fn remove_where(&self, predicate: &mut dyn FnMut(&AtlasKey) -> bool) {
                self.inner.remove_where(predicate);
            }

            fn texture_bytes(&self, texture_id: AtlasTextureId) -> usize {
                self.inner.texture_bytes(texture_id)
            }

            fn take_glyphs_invalidated(&self) -> bool {
                self.inner.take_glyphs_invalidated()
            }
        }

        let platform = Arc::new(CountingTextSystem::new(1));
        let text_system = WindowTextSystem::new(Arc::new(TextSystem::new(platform.clone())));
        let counting_atlas = Arc::new(CountingAtlas {
            inner: HeadlessAtlas::default(),
            lookup_calls: AtomicUsize::new(0),
        });
        let atlas: Arc<dyn PlatformAtlas> = counting_atlas.clone();
        let mut cache = super::WindowGlyphCache::new();

        let visible_glyph = RenderGlyphParams {
            font_id: FontId(1),
            glyph_id: GlyphId(42),
            font_size: px(14.),
            subpixel_variant: Point::default(),
            scale_factor: 2.0,
            is_emoji: false,
            subpixel_rendering: false,
            dilation: 0,
        };
        let empty_glyph = RenderGlyphParams {
            glyph_id: GlyphId(0),
            ..visible_glyph
        };

        let (bounds, tile) = cache
            .resolve_glyph(visible_glyph.clone(), &text_system, &atlas)
            .unwrap();
        assert!(tile.is_some());
        for _ in 0..4 {
            assert_eq!(
                cache
                    .resolve_glyph(visible_glyph.clone(), &text_system, &atlas)
                    .unwrap(),
                (bounds, tile)
            );
        }
        assert_eq!(platform.raster_bounds_calls.load(Ordering::SeqCst), 1);
        assert_eq!(platform.rasterize_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting_atlas.lookup_calls.load(Ordering::SeqCst), 1);
        assert!(!atlas.take_glyphs_invalidated());

        for _ in 0..3 {
            let (empty_bounds, empty_tile) = cache
                .resolve_glyph(empty_glyph.clone(), &text_system, &atlas)
                .unwrap();
            assert!(empty_bounds.is_zero());
            assert!(empty_tile.is_none());
        }
        assert_eq!(platform.raster_bounds_calls.load(Ordering::SeqCst), 2);
        assert_eq!(counting_atlas.lookup_calls.load(Ordering::SeqCst), 1);

        counting_atlas.clear();
        assert!(atlas.take_glyphs_invalidated());
        assert!(!atlas.take_glyphs_invalidated());
        cache.clear();
        let (rechecked_bounds, rechecked_tile) = cache
            .resolve_glyph(visible_glyph.clone(), &text_system, &atlas)
            .unwrap();
        assert_eq!(rechecked_bounds, bounds);
        assert!(rechecked_tile.is_some());
        assert_eq!(platform.raster_bounds_calls.load(Ordering::SeqCst), 2);
        assert_eq!(platform.rasterize_calls.load(Ordering::SeqCst), 2);
        assert_eq!(counting_atlas.lookup_calls.load(Ordering::SeqCst), 2);

        for glyph_index in 1..=(super::MAX_GLYPH_CACHE_ENTRIES as u32 + 16) {
            let params = RenderGlyphParams {
                glyph_id: GlyphId(glyph_index),
                ..visible_glyph
            };
            cache.resolve_glyph(params, &text_system, &atlas).unwrap();
        }
        assert!(cache.entries.len() <= super::MAX_GLYPH_CACHE_ENTRIES);
    }

    struct EmptyView;

    impl Render for EmptyView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    struct OpensWindowOnPaint {
        opened: Rc<Cell<bool>>,
        synchronous: bool,
    }

    impl Render for OpensWindowOnPaint {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let opened = self.opened.clone();
            let synchronous = self.synchronous;
            div()
                .size_full()
                .child(canvas(
                    |_, _, _| {},
                    move |_, _, _window, cx| {
                        if !opened.replace(true) {
                            if synchronous {
                                cx.open_window_sync(WindowOptions::default(), |_, cx| {
                                    cx.new(|_| EmptyView)
                                })
                                .expect("open nested window");
                            } else {
                                cx.open_window(WindowOptions::default(), |_, cx| {
                                    cx.new(|_| EmptyView)
                                })
                                .detach_and_log_err(cx);
                            }
                        }
                    },
                ))
                .child(div().child("after"))
        }
    }

    #[test]
    fn test_window_requested_during_draw() {
        let mut cx = TestAppContext::single();

        let opened = Rc::new(Cell::new(false));
        // add_window draws once, which requests the second window mid-draw.
        let window = cx.add_window({
            let opened = opened.clone();
            move |_, _| OpensWindowOnPaint {
                opened,
                synchronous: false,
            }
        });

        assert!(opened.get());
        assert_eq!(cx.windows().len(), 1);
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 2);

        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
    }

    #[test]
    fn test_window_opened_during_draw_defers_arena_clear() {
        let mut cx = TestAppContext::single();
        let opened = Rc::new(Cell::new(false));
        let window = cx.add_window({
            let opened = opened.clone();
            move |_, _| OpensWindowOnPaint {
                opened,
                synchronous: true,
            }
        });

        assert!(opened.get());
        assert_eq!(cx.windows().len(), 2);
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
    }

    #[gpui::test]
    async fn test_open_window_cascades_after_active_window_update(cx: &mut TestAppContext) {
        let first = cx.open_window(size(px(300.), px(300.)), |_, _| EmptyView);
        first
            .update(cx, |_, window, _| window.activate_window())
            .expect("first window exists");
        let first_bounds = first
            .update(cx, |_, window, _| window.window_bounds())
            .expect("first window exists");
        let task = first
            .update(cx, |_, _, cx| {
                assert_eq!(cx.active_window(), Some(first.into()));
                let task = cx.open_window(WindowOptions::default(), |_, cx| cx.new(|_| EmptyView));
                assert_eq!(cx.windows().len(), 1);
                task
            })
            .expect("first window exists");
        let second = task.await.expect("second window opens");
        assert_eq!(cx.windows().len(), 2);
        let second_bounds = second
            .update(cx, |_, window, _| window.window_bounds())
            .expect("second window exists");

        assert!(matches!(second_bounds, WindowBounds::Windowed(_)));
        assert_eq!(
            second_bounds.get_bounds().size,
            first_bounds.get_bounds().size
        );
        assert_eq!(
            second_bounds.get_bounds().origin,
            first_bounds.get_bounds().origin + point(px(25.), px(25.))
        );
    }

    #[gpui::test]
    fn test_dropped_open_window_task_does_not_create_window(cx: &mut TestAppContext) {
        let task =
            cx.update(|cx| cx.open_window(WindowOptions::default(), |_, cx| cx.new(|_| EmptyView)));
        drop(task);
        cx.run_until_parked();
        assert!(cx.windows().is_empty());
    }

    #[gpui::test]
    fn test_dropping_completed_open_window_task_keeps_window(cx: &mut TestAppContext) {
        let task =
            cx.update(|cx| cx.open_window(WindowOptions::default(), |_, cx| cx.new(|_| EmptyView)));
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
        drop(task);
        assert_eq!(cx.windows().len(), 1);
    }

    #[gpui::test]
    async fn test_async_app_open_window(cx: &mut TestAppContext) {
        let async_app = cx.update(|cx| cx.to_async());
        let task = async_app.open_window(WindowOptions::default(), |_, cx| cx.new(|_| EmptyView));
        drop(async_app);
        assert!(cx.windows().is_empty());
        let window = task.await.expect("window opens without retaining AsyncApp");
        assert_eq!(cx.windows(), vec![window.into()]);
    }

    #[test]
    fn test_scale_factor_change_preserves_bounds_and_survives_resize() {
        let mut cx = TestAppContext::single();
        let window = cx.add_window(|_, _| EmptyView);
        let handle: AnyWindowHandle = window.into();
        let window_state = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, _| {
                (
                    window.scale_factor(),
                    window.bounds(),
                    window.viewport_size(),
                )
            })
            .unwrap()
        };

        let (scale_factor, mut expected_bounds, _) = window_state(&mut cx);
        assert_eq!(scale_factor, 2.0);

        for (scale_factor, resized_size) in [
            (1.0, size(px(800.), px(600.))),
            (1.25, size(px(640.), px(480.))),
            (2.0, size(px(1024.), px(768.))),
        ] {
            cx.simulate_window_scale_factor_change(handle, scale_factor);
            assert_eq!(
                window_state(&mut cx),
                (scale_factor, expected_bounds, expected_bounds.size)
            );

            cx.simulate_window_resize(handle, resized_size);
            expected_bounds.size = resized_size;
            assert_eq!(
                window_state(&mut cx),
                (scale_factor, expected_bounds, resized_size)
            );
        }
    }

    #[gpui::test]
    fn test_fullscreen_toggle_reports_current_bounds(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| EmptyView);
        let handle = AnyWindowHandle::from(window);
        let notifications = Rc::new(Cell::new(0));
        window
            .update(cx, {
                let notifications = notifications.clone();
                |_, window, cx| {
                    cx.observe_window_bounds(window, move |_, _, _| {
                        notifications.set(notifications.get() + 1)
                    })
                    .detach();
                }
            })
            .unwrap();
        let window_state = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, _| {
                (
                    window.is_fullscreen(),
                    window.bounds().size,
                    window.viewport_size(),
                )
            })
            .unwrap()
        };
        let initial_size = window_state(cx).1;

        window
            .update(cx, |_, window, _| window.toggle_fullscreen())
            .unwrap();
        cx.run_until_parked();
        assert_eq!(window_state(cx), (true, initial_size, initial_size));
        assert_eq!(notifications.get(), 1);

        let resized_size = size(px(800.), px(600.));
        window
            .update(cx, |_, window, _| window.toggle_fullscreen())
            .unwrap();
        cx.simulate_window_resize(handle, resized_size);
        cx.run_until_parked();
        assert_eq!(window_state(cx), (false, resized_size, resized_size));
    }

    /// Platforms that stop requesting frames for idle windows (currently web)
    /// rely on the frame waker firing whenever frame demand arises; a demand
    /// source that skips the waker shows up there as a window that silently
    /// stops repainting until unrelated activity wakes it.
    /// What moves is drawn for the moment the frame is seen at, all of it for the same, by a display's own beat though its
    /// ticks come late and what is drawn takes long.
    #[gpui::test]
    fn what_moves_is_drawn_for_when_its_frame_is_seen(cx: &mut TestAppContext) {
        use crate::DisplayTime;
        use gpui_scheduler::Instant;

        struct Moves(Rc<RefCell<Vec<[Instant; 2]>>>);

        impl Render for Moves {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let first = cx.background_executor().now();
                std::thread::sleep(Duration::from_millis(2));
                self.0
                    .borrow_mut()
                    .push([first, cx.background_executor().now()]);
                window.request_animation_frame();
                crate::div()
            }
        }

        cx.app.borrow_mut().mode = crate::app::GpuiMode::Production;
        let drawn = Rc::new(RefCell::new(Vec::new()));
        let window = cx.add_window({
            let drawn = drawn.clone();
            |_, _| Moves(drawn)
        });
        let platform_window = cx.test_window(window.into());
        platform_window.simulate_active_status_change(true);
        let shown = Rc::new(RefCell::new(Vec::new()));
        window
            .update(cx, |_, window, _| {
                let shown = shown.clone();
                window.on_shown(move |showed| shown.borrow_mut().push(showed));
            })
            .unwrap();
        let every = Duration::from_millis(12);
        let started = Instant::now();
        platform_window.simulate_frame_request(RequestFrameOptions::default());
        drawn.borrow_mut().clear();
        shown.borrow_mut().clear();
        for frame in 1..=6_u32 {
            // Each tick comes later than it should, by another amount.
            let tick = started + every * frame;
            let late = Duration::from_micros(u64::from(frame * 5 % 7) * 500);
            std::thread::sleep((tick + late).saturating_duration_since(Instant::now()));
            platform_window.simulate_frame_request(RequestFrameOptions {
                shows: Some(DisplayTime {
                    at: tick + every,
                    every,
                }),
                ..Default::default()
            });
        }
        let drawn = drawn.borrow();
        assert_eq!(drawn.len(), 6);
        let shown = shown.borrow();
        assert_eq!(shown.len(), 6);
        for ([first, last], showed) in drawn.iter().zip(shown.iter()) {
            assert_eq!(Some(*first), showed.display.map(|display| display.at));
            assert!(
                *first > showed.began,
                "it is still to be seen as it is drawn"
            );
            assert_eq!(first, last, "all of a frame is drawn for one moment");
            let since = *first - started;
            assert_eq!(
                since.as_nanos() % every.as_nanos(),
                0,
                "and that is one it shows at"
            );
        }
        assert!(drawn.windows(2).all(|two| two[1][0] >= two[0][0]));
    }

    /// A trackpad's scroll comes to the elements once a frame, to where its fingers were at one moment before it, and as far
    /// as it said in all; a press is heard after all of it.
    #[gpui::test]
    fn a_trackpad_scrolls_a_step_a_frame(cx: &mut TestAppContext) {
        use crate::{DisplayTime, ScrollDelta, ScrollEvent};
        use gpui_scheduler::Instant;

        cx.app.borrow_mut().mode = crate::app::GpuiMode::Production;
        let window = cx.add_window(|_, _| EmptyView);
        let platform_window = cx.test_window(window.into());
        platform_window.simulate_active_status_change(true);
        let every = Duration::from_millis(200);
        let start = Instant::now();
        let frame = |platform_window: &mut crate::TestWindow, seen: Instant| {
            platform_window.simulate_frame_request(RequestFrameOptions {
                shows: Some(DisplayTime { at: seen, every }),
                ..Default::default()
            });
        };
        frame(&mut platform_window.clone(), start + every);
        let scrolled =
            |cx: &mut TestAppContext| window.update(cx, |_, window, _| window.scrolled.y).unwrap();
        let mut pad = platform_window.clone();
        for n in 1..=4_u32 {
            pad.simulate_input(PlatformInput::Scroll(ScrollEvent {
                delta: ScrollDelta::Pixels(point(px(0.), px(10.))),
                felt: Some(start + Duration::from_millis(8) * n),
                ..ScrollEvent::default()
            }));
        }
        assert_eq!(scrolled(cx), px(0.), "held for the frame");
        // Seen a frame and 8 ms after the fingers were halfway through the third.
        window
            .update(cx, |_, window, cx| {
                let steps = window.held_scroll.step(start + Duration::from_millis(20));
                assert_eq!(steps.len(), 1);
                window.scroll_by(steps, cx);
            })
            .unwrap();
        assert!((scrolled(cx) - px(25.)).abs() < px(0.01));
        pad.simulate_input(PlatformInput::MouseDown(MouseDownEvent::default()));
        assert!((scrolled(cx) - px(40.)).abs() < px(0.01), "all of it");
    }

    /// What hears of the frames handed over is told when the display shows each, in its own time however late its tick came,
    /// and not of one shown again.
    #[gpui::test]
    fn a_window_tells_of_each_frame_and_when_it_shows(cx: &mut TestAppContext) {
        use crate::DisplayTime;
        use gpui_scheduler::Instant;

        cx.app.borrow_mut().mode = crate::app::GpuiMode::Production;
        let window = cx.add_window(|_, _| EmptyView);
        let platform_window = cx.test_window(window.into());
        platform_window.simulate_active_status_change(true);
        platform_window.simulate_frame_request(RequestFrameOptions::default());
        let heard = Rc::new(RefCell::new(Vec::new()));
        window
            .update(cx, |_, window, _| {
                let heard = heard.clone();
                window.on_shown(move |showed| heard.borrow_mut().push(showed));
            })
            .unwrap();
        let every = Duration::from_millis(100);
        let shows = DisplayTime {
            at: Instant::now() - Duration::from_millis(40),
            every,
        };
        let asked = RequestFrameOptions {
            shows: Some(shows),
            require_presentation: true,
            ..Default::default()
        };
        platform_window.simulate_frame_request(asked);
        assert!(heard.borrow().is_empty(), "nothing is new in it");
        window
            .update(cx, |_, window, _| window.refresh_whole())
            .unwrap();
        platform_window.simulate_frame_request(asked);
        let heard = heard.borrow();
        let [showed] = heard.as_slice() else {
            panic!("one frame was drawn, not {}", heard.len());
        };
        let display = showed.display.expect("the platform said when");
        assert!(showed.drawn && display.every == every);
        assert!(display.at > showed.began, "it is still to show");
        let since = display.at - shows.at;
        assert_eq!(
            since.as_nanos() % every.as_nanos(),
            0,
            "in the display's time"
        );
        assert_eq!(
            window
                .update(cx, |_, window, _| window.frames_presented())
                .unwrap(),
            showed.frame
        );
    }

    #[test]
    fn a_wait_for_the_display_is_told_by_how_long_it_shows_a_frame() {
        let us = Duration::from_micros;
        let waited = |took, every| super::present_waited(us(took), every);
        assert!(!waited(3_000, None) && waited(4_000, None));
        assert!(!waited(3_000, Some(us(16_667))) && waited(4_000, Some(us(16_667))));
        assert!(!waited(2_000, Some(us(8_333))) && waited(3_000, Some(us(8_333))));
    }

    #[gpui::test]
    fn a_display_that_has_all_it_can_show_is_not_waited_for_again(cx: &mut TestAppContext) {
        cx.app.borrow_mut().mode = crate::app::GpuiMode::Production;
        let window = cx.add_window(|_, _| EmptyView);
        let platform_window = cx.test_window(window.into());
        platform_window.simulate_frame_request(RequestFrameOptions::default());
        window
            .update(cx, |_, window, _| {
                for _ in 0..12 {
                    window.input_rate_tracker.borrow_mut().record_input();
                }
            })
            .unwrap();
        let mut shown = |waited, options| {
            let count =
                |cx: &mut TestAppContext| window.update(cx, |_, window, _| window.presented);
            window
                .update(cx, |_, window, _| window.present_waited.set(waited))
                .unwrap();
            let before = count(cx).unwrap();
            platform_window.simulate_frame_request(options);
            count(cx).unwrap() - before
        };
        let usual = RequestFrameOptions::default;
        assert_eq!(shown(false, usual()), 1, "the display's rate is kept");
        assert_eq!(shown(true, usual()), 0, "it has all it can show");
        assert_eq!(shown(false, usual()), 1, "and is kept again after");
        let asked = RequestFrameOptions {
            require_presentation: true,
            ..usual()
        };
        assert_eq!(shown(true, asked), 1, "one asked for is shown");
    }

    #[gpui::test]
    fn test_frame_waker_fires_on_frame_demand(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| EmptyView);
        let test_window = cx.test_window(window.into());
        // This test exercises idle wakeups, not the inactive-window frame limit.
        test_window.simulate_active_status_change(true);

        // Windows start dirty, and that can predate waker installation;
        // installing the waker must deliver the pending wake or the first
        // frame would never be requested.
        assert!(
            test_window.frame_wake_count() >= 1,
            "opening a window must wake the frame source for the initial frame"
        );

        // Serve outstanding demand (present the frame drawn by `add_window`).
        test_window.simulate_frame_request(RequestFrameOptions::default());

        // An idle window must not wake on clean frames or plain updates, or
        // the frame source could never stop.
        let baseline = test_window.frame_wake_count();
        test_window.simulate_frame_request(RequestFrameOptions::default());
        window.update(cx, |_, _, _| {}).unwrap();
        assert_eq!(
            test_window.frame_wake_count(),
            baseline,
            "clean frames and non-notifying updates must not wake the frame source"
        );

        // Notifying a view in an idle window is the core demand signal.
        window.update(cx, |_, _, cx| cx.notify()).unwrap();
        assert!(
            test_window.frame_wake_count() > baseline,
            "notifying a view in an idle window must wake the frame source"
        );

        // Serving that demand returns to idle without further wakes.
        test_window.simulate_frame_request(RequestFrameOptions::default());
        let baseline = test_window.frame_wake_count();
        test_window.simulate_frame_request(RequestFrameOptions::default());
        assert_eq!(
            test_window.frame_wake_count(),
            baseline,
            "serving demand must return the window to idle"
        );

        // Next-frame callbacks create demand without dirtying the window.
        window
            .update(cx, |_, window, _| window.on_next_frame(|_, _| {}))
            .unwrap();
        assert!(
            test_window.frame_wake_count() > baseline,
            "scheduling a next-frame callback in an idle window must wake the frame source"
        );
    }

    /// A frame request that arrives while next-frame callbacks are pending
    /// must never strand them: either the frame runs them, or (when the
    /// inactive-window frame-rate throttle defers the frame) the waker fires
    /// so another request is delivered.
    #[gpui::test]
    fn test_pending_next_frame_callbacks_are_not_stranded(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| EmptyView);
        let test_window = cx.test_window(window.into());
        // Establish a recent last-frame time so the inactive-window throttle
        // can engage on the next request.
        test_window.simulate_frame_request(RequestFrameOptions::default());

        let callback_ran = Rc::new(Cell::new(false));
        window
            .update(cx, {
                let callback_ran = callback_ran.clone();
                move |_, window, _| {
                    window.on_next_frame(move |_, _| callback_ran.set(true));
                }
            })
            .unwrap();

        let baseline = test_window.frame_wake_count();
        test_window.simulate_frame_request(RequestFrameOptions::default());
        // The test window is inactive, so this request throttles to ~30fps
        // when it lands within the throttle interval of the previous frame
        // (the common case here, but timing-dependent): the callback is
        // deferred and the waker must re-arm the frame source. On a slow run
        // the request instead lands outside the interval and runs the
        // callback directly.
        assert!(
            test_window.frame_wake_count() > baseline || callback_ran.get(),
            "a frame request with pending next-frame callbacks must either run them or re-arm the frame source"
        );
    }

    #[gpui::test]
    fn test_window_reports_no_raw_handle_instead_of_panicking(cx: &mut TestAppContext) {
        use raw_window_handle::{HandleError, HasDisplayHandle as _, HasWindowHandle as _};

        let window = cx.add_window(|_, _| EmptyView);
        window
            .update(cx, |_, window, _| {
                assert!(matches!(
                    window.window_handle(),
                    Err(HandleError::NotSupported)
                ));
                assert!(matches!(
                    window.display_handle(),
                    Err(HandleError::NotSupported)
                ));
            })
            .unwrap();
    }

    #[gpui::test]
    fn test_appearance_change_runs_after_app_update(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| EmptyView);
        let observed_appearance = Rc::new(Cell::new(None));
        let _subscription = window
            .update(cx, {
                let observed_appearance = observed_appearance.clone();
                move |_, window, _| {
                    window.observe_window_appearance(move |window, _| {
                        observed_appearance.set(Some(window.appearance()));
                    })
                }
            })
            .unwrap();
        let test_window = cx.test_window(window.into());

        cx.update(|_| {
            test_window.simulate_appearance_change(WindowAppearance::Dark);
            assert_eq!(observed_appearance.get(), None);
        });
        cx.run_until_parked();

        assert_eq!(observed_appearance.get(), Some(WindowAppearance::Dark));
    }

    #[gpui::test]
    fn queued_frame_callback_wakes_a_parked_render_loop(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| Empty);
        let test_window = cx.test_window(window.into());

        assert!(test_window.simulate_scheduled_frame());
        assert!(test_window.simulate_scheduled_frame());
        assert!(!test_window.frame_scheduled());

        cx.update_window(window.into(), |_, window, _| {
            window.active.set(true);
            window.on_next_frame(|_, _| {});
        })
        .unwrap();
        assert!(
            test_window.frame_scheduled(),
            "queuing work on a parked window must wake the render loop"
        );

        assert!(test_window.simulate_scheduled_frame());
        assert!(
            test_window.frame_scheduled(),
            "presenting the frame must await one compositor callback"
        );
        assert!(test_window.simulate_scheduled_frame());
        assert!(!test_window.frame_scheduled());
    }

    #[gpui::test]
    fn pending_presentation_wakes_a_parked_render_loop(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| Empty);
        let test_window = cx.test_window(window.into());

        assert!(test_window.simulate_scheduled_frame());
        assert!(test_window.simulate_scheduled_frame());
        assert!(!test_window.frame_scheduled());

        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();

        assert!(
            test_window.frame_scheduled(),
            "a rendered scene awaiting presentation must wake the render loop"
        );
    }

    /// A view that asks for a second frame as its first is drawn, as one laid out by a size it has just been told does.
    struct Asks {
        again: Rc<Cell<bool>>,
        drawn: Rc<Cell<usize>>,
    }

    impl Render for Asks {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn.set(self.drawn.get() + 1);
            if self.again.take() {
                window.refresh();
            }
            Empty
        }
    }

    /// A key pressed and let go of before a frame: what the press changed is drawn to hear the key let go of, and is shown
    /// then, before what it asked for is drawn after it, however many keys are let go of.
    #[gpui::test]
    fn what_a_key_pressed_shows_before_what_it_asked_for_is_drawn(cx: &mut TestAppContext) {
        let (again, drawn) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
        let window = cx.add_window({
            let (again, drawn) = (again.clone(), drawn.clone());
            |_, _| Asks { again, drawn }
        });
        // One that isn't in front is shown fewer frames.
        cx.update_window(window.into(), |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        let test_window = cx.test_window(window.into());
        while test_window.simulate_scheduled_frame() {}
        let shown = |cx: &mut TestAppContext| {
            cx.update_window(window.into(), |_, window, _| window.frames_presented())
                .unwrap()
        };
        // As an app runs: a test's own draws each window at the end of an update.
        let mode = cx.update(|cx| std::mem::replace(&mut cx.mode, crate::GpuiMode::Production));
        let was = shown(cx);
        drawn.set(0);
        cx.update_window(window.into(), |_, window, cx| {
            again.set(true);
            window.refresh_whole();
            for key in ["plus", "a"] {
                let keystroke = Keystroke::parse(key).unwrap();
                window.dispatch_event(PlatformInput::KeyUp(crate::KeyUpEvent { keystroke }), cx);
            }
        })
        .unwrap();
        assert_eq!((drawn.get(), shown(cx)), (1, was));
        assert!(test_window.simulate_scheduled_frame());
        assert_eq!((drawn.get(), shown(cx)), (1, was + 1), "shown as it is");
        assert!(test_window.simulate_scheduled_frame());
        assert_eq!((drawn.get(), shown(cx)), (2, was + 2), "then what it asked");
        cx.update(|cx| cx.mode = mode);
    }

    /// Rows to tab through, in a box that shows a few of them.
    struct Rows {
        rows: Vec<(usize, FocusHandle)>,
        scroll: ScrollHandle,
        /// What it keeps clear at its top.
        clear: Pixels,
    }

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("rows")
                .h(px(100.))
                .w(px(100.))
                .overflow_y_scroll()
                .scroll_padding_top(self.clear)
                .track_scroll(&self.scroll)
                .children(
                    self.rows
                        .iter()
                        .map(|(at, focus)| div().id(*at).h(px(40.)).flex_none().track_focus(focus)),
                )
        }
    }

    fn rows(cx: &mut TestAppContext) -> (WindowHandle<Rows>, Vec<FocusHandle>, ScrollHandle) {
        let scroll = ScrollHandle::new();
        let window = cx.add_window({
            let scroll = scroll.clone();
            |_, cx| Rows {
                rows: (0..10)
                    .map(|at| (at, cx.focus_handle().tab_stop(true)))
                    .collect(),
                scroll,
                clear: px(0.),
            }
        });
        let handles = cx
            .update_window(window.into(), |rows, _, cx| {
                let rows = rows.downcast::<Rows>().unwrap();
                rows.read(cx)
                    .rows
                    .iter()
                    .map(|(_, one)| one.clone())
                    .collect()
            })
            .unwrap();
        cx.run_until_parked();
        (window, handles, scroll)
    }

    fn tab(window: WindowHandle<Rows>, back: bool, cx: &mut TestAppContext) -> Option<FocusId> {
        cx.update_window(window.into(), |_, window, cx| {
            match back {
                false => window.focus_next(cx),
                true => window.focus_prev(cx),
            }
            window.focused(cx).map(|focus| focus.id)
        })
        .unwrap()
    }

    #[gpui::test]
    fn tab_goes_on_from_where_what_was_focused_went(cx: &mut TestAppContext) {
        let (window, handles, _) = rows(cx);
        let take_out = |at: &[usize], cx: &mut TestAppContext| {
            window
                .update(cx, |rows, _, cx| {
                    rows.rows.retain(|(row, _)| !at.contains(row));
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
        };
        for _ in 0..4 {
            tab(window, false, cx);
        }
        take_out(&[3], cx);
        // Those around it go too before the key: it is still between those left.
        take_out(&[2, 4], cx);
        assert_eq!(tab(window, false, cx), Some(handles[5].id));
        take_out(&[5], cx);
        assert_eq!(tab(window, true, cx), Some(handles[1].id));
        // Blurred, it goes on from there too; and with nothing to go on from, from the start.
        cx.update_window(window.into(), |_, window, cx| window.blur(cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(tab(window, false, cx), Some(handles[6].id));
    }

    #[gpui::test]
    fn tab_inside_a_box_scrolls_nothing_it_passes(cx: &mut TestAppContext) {
        let (window, handles, scroll) = rows(cx);
        cx.update_window(window.into(), |_, window, cx| {
            window.focus(&handles[0], cx);
            // A box of one: round the window's others, and back to none but its own.
            assert!(!window.focus_next_in(&handles[0], false, cx));
            assert!(!window.focus_next_in(&handles[0], true, cx));
            assert!(handles[0].is_focused(window));
        })
        .unwrap();
        assert_eq!(scroll.offset().y, px(0.));
    }

    /// Two things a press gives the focus, one that keeps it where it is, and room for nothing.
    struct Takers([FocusHandle; 2]);

    impl Render for Takers {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let row = || div().w_full().h(px(20.));
            div()
                .size_full()
                .child(row().id("a").track_focus(&self.0[0]))
                .child(row().id("b").track_focus(&self.0[1]))
                .child(
                    row()
                        .id("keeps")
                        .on_mouse_down(crate::MouseButton::Left, |_, window, _| {
                            window.prevent_default()
                        }),
                )
        }
    }

    /// As Chromium's `:focus-visible`, measured: a key shows the focus, and a press puts that away as it moves the focus.
    #[gpui::test]
    fn a_press_puts_away_what_shows_the_focus_only_as_it_moves_it(cx: &mut TestAppContext) {
        let handles = cx.update(|cx| [cx.focus_handle(), cx.focus_handle()]);
        let given = handles.clone();
        let (_, cx) = cx.add_window_view(|_, _| Takers(given));
        let [a, b] = handles;
        let press = |y: f32, cx: &mut crate::VisualTestContext| {
            cx.simulate_click(point(px(5.), px(y)), crate::Modifiers::none());
            cx.update(|window, _| window.focus_is_visible())
        };
        let by_app = |to: &FocusHandle, cx: &mut crate::VisualTestContext| {
            cx.update(|window, cx| {
                window.focus(to, cx);
                window.focus_is_visible()
            })
        };
        let (first, second, keeps, nothing) = (10., 30., 50., 90.);
        assert!(!press(first, cx), "a press moved it");
        assert!(!press(keeps, cx));
        assert!(
            !by_app(&b, cx),
            "the app's own move shows as what was there did"
        );
        cx.simulate_keystrokes("x");
        assert!(press(keeps, cx), "a press that moves nothing keeps it");
        assert!(by_app(&a, cx));
        assert!(press(first, cx), "on what has it already");
        assert!(!press(second, cx));
        cx.simulate_keystrokes("x");
        assert!(!press(nothing, cx), "a browser takes it away there");
    }

    #[gpui::test]
    fn what_is_focused_by_the_app_scrolls_into_view_when_asked(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_scrollbars(Some(crate::Scrollbars {
                look: Some(crate::ScrollbarLook::Hidden),
                size: crate::ScrollbarSize::Thin,
                color: crate::ScrollbarColor {
                    thumb: crate::black(),
                    track: crate::transparent_black(),
                },
            }));
        });
        let (window, handles, scroll) = rows(cx);
        cx.update_window(window.into(), |_, window, cx| {
            window.focus(&handles[3], cx);
            assert_eq!(scroll.offset().y, px(0.));
            window.reveal_focus(cx);
        })
        .unwrap();
        cx.run_until_parked();
        // As Tab does: one out of view comes to the middle.
        assert_eq!(scroll.offset().y, px(-90.));
    }

    #[gpui::test]
    fn tab_scrolls_what_it_reaches_into_view(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_scrollbars(Some(crate::Scrollbars {
                look: Some(crate::ScrollbarLook::Hidden),
                size: crate::ScrollbarSize::Thin,
                color: crate::ScrollbarColor {
                    thumb: crate::black(),
                    track: crate::transparent_black(),
                },
            }));
        });
        let (window, _, scroll) = rows(cx);
        let mut reach = |times: usize, back: bool| {
            for _ in 0..times {
                tab(window, back, cx);
                cx.run_until_parked();
            }
            -f32::from(scroll.offset().y)
        };
        // Two show whole, and a part of the third: it comes to the nearest edge.
        assert_eq!(reach(2, false), 0.);
        assert_eq!(reach(1, false), 20.);
        // One out of view comes to the middle, and nothing goes past the end.
        assert_eq!(reach(1, false), 90.);
        assert_eq!(reach(6, false), 300.);
        // From the last to the first.
        assert_eq!(reach(1, false), 0.);
        assert_eq!(reach(1, true), 300.);
    }

    /// What a scroller keeps clear at its top is no place for what Tab reaches: `scroll-padding-top`, as under a thread's
    /// fade.
    #[gpui::test]
    fn tab_scrolls_what_it_reaches_clear_of_the_scroll_padding(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_scrollbars(Some(crate::Scrollbars {
                look: Some(crate::ScrollbarLook::Hidden),
                size: crate::ScrollbarSize::Thin,
                color: crate::ScrollbarColor {
                    thumb: crate::black(),
                    track: crate::transparent_black(),
                },
            }));
        });
        // Tab five times and back three, as Chromium leaves the same box: to the edge of what is left, or the middle of it.
        // With 70 kept clear of its 100, each row is taller than what is left.
        let kept = [
            (20., [0., 0., 20., 80., 100., 100., 40., 20.]),
            (70., [0., 0., 10., 55., 95., 55., 15., 0.]),
        ];
        for (clear, stands) in kept {
            let (window, _, scroll) = rows(cx);
            let padded = window.update(cx, |rows, _, cx| {
                rows.clear = px(clear);
                cx.notify();
            });
            padded.unwrap();
            cx.run_until_parked();
            let went: Vec<f32> = (0..8)
                .map(|time| {
                    tab(window, time >= 5, cx);
                    cx.run_until_parked();
                    -f32::from(scroll.offset().y)
                })
                .collect();
            assert_eq!(went, stands, "{clear} kept clear");
        }
    }

    /// A view that takes a while over each press on it, and changes for those that say so.
    struct Slow {
        changes: Rc<Cell<bool>>,
    }

    impl Render for Slow {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().on_mouse_down(
                MouseButton::Left,
                cx.listener(|slow, _, _, cx| {
                    std::thread::sleep(Duration::from_millis(20));
                    if slow.changes.get() {
                        cx.notify();
                    }
                }),
            )
        }
    }

    /// A button in an item, each heard for its clicks.
    struct InItem;

    impl Render for InItem {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let item = div().id("item").role(accesskit::Role::ListItem);
            let button = div().id("button").role(accesskit::Role::Button);
            item.size_full()
                .on_click(|_, _, _| {})
                .child(button.size(px(20.)).on_click(|_, _, _| {}))
        }
    }

    #[gpui::test]
    fn says_what_a_press_was_on_by_the_role_of_the_innermost_that_hears_it(
        cx: &mut TestAppContext,
    ) {
        let window = cx.add_window(|_, _| InItem);
        let test_window = cx.test_window(window.into());
        let heard: Rc<RefCell<Vec<Option<accesskit::Role>>>> = Rc::default();
        cx.update_window(window.into(), |_, window, cx| {
            window.active.set(true);
            window.draw(cx).clear(cx);
            window.present();
            let heard = heard.clone();
            window.on_took(move |took| {
                if let Took::Press { on, .. } = took {
                    heard.borrow_mut().push(on);
                }
            });
        })
        .unwrap();
        for (at, on) in [
            (5., accesskit::Role::Button),
            (60., accesskit::Role::ListItem),
        ] {
            let down = PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: point(px(at), px(at)),
                click_count: 1,
                ..Default::default()
            });
            cx.update_window(window.into(), |_, window, cx| {
                window.dispatch_event(down, cx)
            })
            .unwrap();
            while heard.borrow().is_empty() {
                assert!(test_window.simulate_scheduled_frame());
            }
            assert_eq!(std::mem::take(&mut *heard.borrow_mut()), [Some(on)]);
        }
    }

    #[gpui::test]
    fn says_how_long_a_press_took_with_the_frame_it_changed_and_at_once_where_it_changed_nothing(
        cx: &mut TestAppContext,
    ) {
        let changes = Rc::new(Cell::new(true));
        let window = cx.add_window({
            let changes = changes.clone();
            |_, _| Slow { changes }
        });
        let test_window = cx.test_window(window.into());
        let heard: Rc<RefCell<Vec<Took>>> = Rc::default();
        cx.update_window(window.into(), |_, window, cx| {
            window.active.set(true);
            window.draw(cx).clear(cx);
            window.present();
            let heard = heard.clone();
            window.on_took(move |took| heard.borrow_mut().push(took));
        })
        .unwrap();
        let press = |cx: &mut TestAppContext| {
            let down = PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: point(px(5.), px(5.)),
                click_count: 1,
                ..Default::default()
            });
            cx.update_window(window.into(), |_, window, cx| {
                window.dispatch_event(down, cx);
            })
            .unwrap();
        };
        press(cx);
        assert!(heard.borrow().is_empty(), "its frame hasn't shown");
        // Drawn already, as a test's windows are at the end of each update, and shown with this frame.
        assert!(test_window.simulate_scheduled_frame());
        let frames = std::mem::take(&mut *heard.borrow_mut());
        let Took::Press {
            event: "pointerdown",
            press: 1,
            lasted,
            ..
        } = frames[0]
        else {
            panic!("{frames:?}");
        };
        assert!(lasted >= Duration::from_millis(20));
        test_window.simulate_frame_request(RequestFrameOptions {
            force_render: true,
            ..Default::default()
        });
        let frames = std::mem::take(&mut *heard.borrow_mut());
        assert!(matches!(frames[..], [Took::Frame(_)]), "{frames:?}");
        changes.set(false);
        press(cx);
        let said = std::mem::take(&mut *heard.borrow_mut());
        assert!(
            matches!(said[..], [Took::Press { press: 2, lasted, .. }] if lasted >= Duration::from_millis(20)),
            "{said:?}"
        );
    }

    #[gpui::test]
    fn a_key_takes_as_long_as_the_letter_it_is_given_after_it_takes_to_show(
        cx: &mut TestAppContext,
    ) {
        let window = cx.add_window(|_, _| Slow {
            changes: Rc::default(),
        });
        let test_window = cx.test_window(window.into());
        let heard: Rc<RefCell<Vec<Took>>> = Rc::default();
        cx.update_window(window.into(), |_, window, cx| {
            window.active.set(true);
            window.draw(cx).clear(cx);
            window.present();
            let heard = heard.clone();
            window.on_took(move |took| heard.borrow_mut().push(took));
        })
        .unwrap();
        let key = PlatformInput::KeyDown(KeyDownEvent {
            keystroke: Keystroke::parse("a").unwrap(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.update_window(window.into(), |_, window, cx| {
            window.dispatch_event(key.clone(), cx);
        })
        .unwrap();
        assert!(heard.borrow().is_empty(), "what comes of it isn't known");
        // As a Mac's input method gives the letter, the key's event over.
        std::thread::sleep(Duration::from_millis(20));
        cx.update_window(window.into(), |_, window, _| window.refresh())
            .unwrap();
        cx.run_until_parked();
        assert!(heard.borrow().is_empty(), "its frame hasn't shown");
        assert!(test_window.simulate_scheduled_frame());
        let said = std::mem::take(&mut *heard.borrow_mut());
        assert!(
            matches!(said[0], Took::Press { event: "keydown", press: 1, lasted, .. } if lasted >= Duration::from_millis(20)),
            "{said:?}"
        );
        // One that nothing comes of took as long as it was handled.
        cx.update_window(window.into(), |_, window, cx| {
            window.dispatch_event(key, cx);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(20));
        cx.run_until_parked();
        let said = std::mem::take(&mut *heard.borrow_mut());
        assert!(
            matches!(said[..], [Took::Press { press: 2, lasted, .. }] if lasted < Duration::from_millis(20)),
            "{said:?}"
        );
    }

    /// Words, a button named by its own, one that opens by its keys alone, and a dialog over them where there is one.
    struct Read {
        dialog: bool,
        opened: Rc<Cell<usize>>,
        focus: crate::FocusHandle,
    }

    impl Render for Read {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let opened = self.opened.clone();
            let button = |id: &'static str, name: &'static str| {
                let button = div().id(id).role(accesskit::Role::Button);
                button.aria_label(name).child(name)
            };
            div()
                .child("Words on the page")
                .child(button("save", "Save").on_click(|_, _, _| {}))
                .child(button("open", "Open").track_focus(&self.focus).on_key_down(
                    move |event, _, _| {
                        if event.keystroke.key == "enter" {
                            opened.set(opened.get() + 1);
                        }
                    },
                ))
                .children(self.dialog.then(|| {
                    div()
                        .id("dialog")
                        .role(accesskit::Role::Dialog)
                        .child(crate::canvas(
                            |_, window, _| window.accessibility_modal(),
                            |_, _, _, _| {},
                        ))
                        .child("Words in it")
                }))
        }
    }

    #[gpui::test]
    fn assistive_technology_is_given_the_words_what_can_be_pressed_and_a_modal_dialog_alone(
        cx: &mut TestAppContext,
    ) {
        let opened = Rc::new(Cell::new(0));
        let (read, cx) = cx.add_window_view(|_, cx| Read {
            dialog: false,
            opened: opened.clone(),
            focus: cx.focus_handle(),
        });
        cx.simulate_accessibility_activation();
        let said = |cx: &mut crate::VisualTestContext| {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                let tree = window.debug_a11y_tree_json().expect("a tree");
                let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
                let nodes = tree["nodes"].as_object().unwrap().values();
                let mut said: Vec<(String, String, bool)> = nodes
                    .map(|node| {
                        let aria = &node["aria"];
                        let words = aria["label"].as_str().or(aria["value"].as_str());
                        let presses = (aria["on_action"].as_array().into_iter().flatten())
                            .any(|action| action == "Click");
                        let role = aria["role"].as_str().unwrap().to_owned();
                        (role, words.unwrap_or_default().to_owned(), presses)
                    })
                    .filter(|(role, ..)| role != "Window")
                    .collect();
                said.sort();
                said
            })
        };
        let one = |role: &str, words: &str, presses| (role.to_owned(), words.to_owned(), presses);
        assert_eq!(
            said(cx),
            [
                one("Button", "Open", true),
                one("Button", "Save", true),
                one("Label", "Words on the page", false)
            ]
        );
        cx.update(|window, cx| {
            let ids = &window.a11y.focus_ids;
            let target = *ids.keys().next().expect("the button that takes the focus");
            window.handle_a11y_action(
                accesskit::ActionRequest {
                    action: accesskit::Action::Click,
                    target_tree: accesskit::TreeId::ROOT,
                    target_node: target,
                    data: None,
                },
                cx,
            );
        });
        assert_eq!(opened.get(), 1);
        read.update(cx, |read, cx| {
            read.dialog = true;
            cx.notify();
        });
        assert_eq!(
            said(cx),
            [one("Dialog", "", false), one("Label", "Words in it", false)]
        );
    }

    /// A button there only while the pointer is over the row it is in, and how often it was pressed.
    struct Shows {
        over: bool,
        pressed: Rc<Cell<usize>>,
    }

    impl Render for Shows {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let pressed = self.pressed.clone();
            div()
                .id("row")
                .size(px(100.))
                .on_hover(cx.listener(|this, over: &bool, _, cx| {
                    this.over = *over;
                    cx.notify();
                }))
                .children(self.over.then(|| {
                    div()
                        .id("shown")
                        .size(px(50.))
                        .on_click(move |_, _, _| pressed.set(pressed.get() + 1))
                }))
        }
    }

    #[gpui::test]
    fn a_press_that_comes_with_the_pointer_finds_what_its_coming_shows(cx: &mut TestAppContext) {
        let pressed = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view(|_, _| Shows {
            over: false,
            pressed: pressed.clone(),
        });
        let (position, modifiers) = (crate::point(px(10.), px(10.)), crate::Modifiers::default());
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            // All before a frame is drawn.
            for event in [
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: None,
                    modifiers,
                }),
                PlatformInput::MouseDown(crate::MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                }),
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers,
                    click_count: 1,
                }),
            ] {
                window.dispatch_event(event, cx);
            }
        });
        assert_eq!(pressed.get(), 1);
    }

    /// A part of each kind that takes the focus, and the keys each heard.
    struct Kinds {
        heard: Rc<RefCell<Vec<(&'static str, String)>>>,
        parts: Vec<(&'static str, accesskit::Role, crate::FocusHandle)>,
    }

    impl Render for Kinds {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().children(self.parts.iter().map(|(name, role, focus)| {
                let (name, heard) = (*name, self.heard.clone());
                div()
                    .id(name)
                    .role(*role)
                    .track_focus(focus)
                    .on_key_down(move |event, _, _| {
                        heard.borrow_mut().push((name, event.keystroke.key.clone()));
                    })
            }))
        }
    }

    #[gpui::test]
    fn assistive_technology_presses_a_part_by_the_key_its_kind_takes_and_a_field_by_none(
        cx: &mut TestAppContext,
    ) {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let (pressed, cx) = cx.add_window_view(|_, cx| Kinds {
            heard: heard.clone(),
            parts: vec![
                ("button", accesskit::Role::Button, cx.focus_handle()),
                ("radio", accesskit::Role::RadioButton, cx.focus_handle()),
                ("check", accesskit::Role::CheckBox, cx.focus_handle()),
                (
                    "words",
                    accesskit::Role::MultilineTextInput,
                    cx.focus_handle(),
                ),
            ],
        });
        cx.simulate_accessibility_activation();
        for at in 0..4 {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                let focus = pressed.read(cx).parts[at].2.clone();
                let ids = &window.a11y.focus_ids;
                let target = *ids
                    .iter()
                    .find(|(_, id)| **id == focus.id)
                    .expect("a node")
                    .0;
                let press = accesskit::ActionRequest {
                    action: accesskit::Action::Click,
                    target_tree: accesskit::TreeId::ROOT,
                    target_node: target,
                    data: None,
                };
                window.handle_a11y_action(press, cx);
                assert!(focus.is_focused(window));
            });
        }
        let keys = [("button", "enter"), ("radio", "space"), ("check", "space")];
        assert_eq!(*heard.borrow(), keys.map(|(on, key)| (on, key.to_owned())));
    }

    /// A page that stays as it is, a dialog that opens over it, and a part of it that changes by itself.
    struct Covered {
        page: Entity<Read>,
        dialog: Entity<Read>,
        open: bool,
    }

    impl Render for Covered {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .child(self.page.clone().kept())
                .children(self.open.then(|| self.dialog.clone().kept()))
        }
    }

    #[gpui::test]
    fn a_page_kept_behind_a_dialog_is_given_again_once_the_dialog_closes(cx: &mut TestAppContext) {
        let (covered, cx) = cx.add_window_view(|_, cx| {
            let read = |dialog, cx: &mut Context<Covered>| {
                cx.new(|cx| Read {
                    dialog,
                    opened: Rc::default(),
                    focus: cx.focus_handle(),
                })
            };
            Covered {
                page: read(false, cx),
                dialog: read(true, cx),
                open: false,
            }
        });
        cx.simulate_accessibility_activation();
        // What the platform has, which is held to be whole as each tree is sent.
        let has = |cx: &mut crate::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, _| window.a11y.platform_has())
        };
        let page = has(cx);
        assert_eq!(page, 4, "the window, its words and two buttons");
        for _ in 0..2 {
            covered.update(cx, |covered, cx| {
                covered.open = true;
                cx.notify();
            });
            assert_eq!(has(cx), 3, "the window, the dialog and its words");
            covered.update(cx, |covered, cx| {
                covered.dialog.update(cx, |_, cx| cx.notify())
            });
            assert_eq!(has(cx), 3);
            covered.update(cx, |covered, cx| {
                covered.open = false;
                cx.notify();
            });
            assert_eq!(has(cx), page);
        }
    }

    /// A box twenty from the window's top left, and all that is pressed in it.
    struct Pressed(Rc<RefCell<Vec<Point<Pixels>>>>);

    impl Render for Pressed {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let pressed = self.0.clone();
            div().size_full().p(px(20.)).child(
                div()
                    .size(px(10.))
                    .on_mouse_down(MouseButton::Left, move |event, _, _| {
                        pressed.borrow_mut().push(event.position)
                    }),
            )
        }
    }

    #[gpui::test]
    fn a_zoomed_window_is_laid_out_and_pressed_in_its_own_pixels(cx: &mut TestAppContext) {
        let pressed = Rc::default();
        let window = cx.add_window(|_, _| Pressed(Rc::clone(&pressed)));
        let shown = cx.test_window(window.into());
        let (whole, scale) = cx
            .update_window(window.into(), |_, window, _| {
                (window.viewport_size(), window.scale_factor())
            })
            .unwrap();
        cx.update_window(window.into(), |_, window, cx| window.set_page_zoom(2., cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, _| {
            assert_eq!(window.viewport_size(), whole.map(|side| side / 2.));
            assert_eq!(window.scale_factor(), scale * 2.);
        })
        .unwrap();
        let press = |x: f32, y: f32| {
            let event = MouseDownEvent {
                button: MouseButton::Left,
                position: point(px(x), px(y)),
                click_count: 1,
                ..Default::default()
            };
            shown
                .clone()
                .simulate_input(PlatformInput::MouseDown(event));
        };
        // Where it would be unzoomed, and where it is.
        press(25., 25.);
        press(50., 50.);
        assert_eq!(*pressed.borrow(), [point(px(25.), px(25.))]);
    }

    #[gpui::test]
    fn callback_queued_during_a_frame_requests_a_follow_up(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| Empty);
        let test_window = cx.test_window(window.into());

        let callback_ran = Rc::new(Cell::new(false));
        cx.update_window(window.into(), |_, window, _| {
            // Inactive windows are frame-rate throttled, which would defer the
            // ticks this test drives manually.
            window.active.set(true);
            let callback_ran = callback_ran.clone();
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |_, _| callback_ran.set(true));
            });
        })
        .unwrap();

        assert!(test_window.simulate_scheduled_frame());
        assert!(!callback_ran.get());
        assert!(
            test_window.frame_scheduled(),
            "a callback queued mid-frame must schedule a follow-up before the loop parks"
        );

        assert!(test_window.simulate_scheduled_frame());
        assert!(callback_ran.get());
    }

    struct RootView {
        explicit_size: bool,
        child_bounds: Rc<Cell<Bounds<Pixels>>>,
    }

    impl Render for RootView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let child_bounds = self.child_bounds.clone();
            let root = div().flex().flex_col().child(
                canvas(
                    move |bounds, _, _| child_bounds.set(bounds),
                    |_, _, _, _| {},
                )
                .size_full(),
            );
            if self.explicit_size {
                root.w(px(300.)).h(px(200.))
            } else {
                root
            }
        }
    }

    #[test]
    fn auto_sized_window_root_fills_the_window() {
        let mut cx = TestAppContext::single();
        let child_bounds = Rc::new(Cell::new(Bounds::default()));
        let window = cx.add_window({
            let child_bounds = child_bounds.clone();
            move |_, _| RootView {
                explicit_size: false,
                child_bounds,
            }
        });

        let viewport_size = cx
            .update_window(window.into(), |_, window, cx| {
                window.draw(cx).clear(cx);
                window.viewport_size()
            })
            .unwrap();

        assert_eq!(child_bounds.get().size, viewport_size);
    }

    #[test]
    fn explicitly_sized_window_root_keeps_its_size() {
        let mut cx = TestAppContext::single();
        let child_bounds = Rc::new(Cell::new(Bounds::default()));
        let window = cx.add_window({
            let child_bounds = child_bounds.clone();
            move |_, _| RootView {
                explicit_size: true,
                child_bounds,
            }
        });

        cx.update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
        })
        .unwrap();

        assert_eq!(child_bounds.get().size, size(px(300.), px(200.)));
    }

    struct FileDragView {
        path: PathBuf,
        observed_drag_moves: Rc<RefCell<Vec<Point<Pixels>>>>,
        observed_drops: Rc<RefCell<Vec<PathBuf>>>,
    }

    /// A file dragged in from another app comes with no mouse moves of its own, so what is under it is found though the
    /// last thing the person did was type.
    #[gpui::test]
    fn a_file_is_dropped_after_typing(cx: &mut TestAppContext) {
        struct Target(Rc<RefCell<Vec<PathBuf>>>);

        impl Render for Target {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let dropped = self.0.clone();
                div()
                    .size_full()
                    .on_drop(move |paths: &ExternalPaths, _, _| {
                        dropped.borrow_mut().extend(paths.paths().to_vec());
                    })
            }
        }

        let dropped = Rc::new(RefCell::new(Vec::new()));
        let window = cx.add_window({
            let dropped = dropped.clone();
            move |_, _| Target(dropped)
        });
        let position = point(px(10.), px(10.));
        let path = PathBuf::from("/tmp/notes.md");
        cx.update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            for event in [
                PlatformInput::KeyDown(crate::KeyDownEvent {
                    keystroke: Keystroke::parse("a").unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                }),
                PlatformInput::FileDrop(FileDropEvent::Entered {
                    position,
                    paths: ExternalPaths([path.clone()].into_iter().collect()),
                }),
                PlatformInput::FileDrop(FileDropEvent::Pending { position }),
                PlatformInput::FileDrop(FileDropEvent::Submit { position }),
            ] {
                window.dispatch_event(event, cx);
                window.draw(cx).clear(cx);
            }
        })
        .unwrap();
        assert_eq!(*dropped.borrow(), [path]);
    }

    /// Words dragged in from another app land as files do, and only on what takes words.
    #[gpui::test]
    fn words_are_dropped_from_another_app(cx: &mut TestAppContext) {
        struct Target(Rc<RefCell<Vec<String>>>);

        impl Render for Target {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let (words, files) = (self.0.clone(), self.0.clone());
                div()
                    .size_full()
                    .on_drop(move |text: &ExternalText, _, _| {
                        words.borrow_mut().push(text.0.to_string());
                    })
                    .on_drop(move |_: &ExternalPaths, _, _| {
                        files.borrow_mut().push("files".into());
                    })
            }
        }

        let dropped = Rc::new(RefCell::new(Vec::new()));
        let window = cx.add_window({
            let dropped = dropped.clone();
            move |_, _| Target(dropped)
        });
        let position = point(px(10.), px(10.));
        let entered = || FileDropEvent::TextEntered {
            position,
            text: ExternalText("https://example.com/".into()),
        };
        cx.update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            // Dragged out again, and then let go inside.
            for event in [
                entered(),
                FileDropEvent::Exited,
                entered(),
                FileDropEvent::Pending { position },
                FileDropEvent::Submit { position },
            ] {
                window.dispatch_event(PlatformInput::FileDrop(event), cx);
                window.draw(cx).clear(cx);
            }
            assert!(!cx.has_active_drag());
        })
        .unwrap();
        assert_eq!(*dropped.borrow(), ["https://example.com/"]);
    }

    struct FileDropExitView(Rc<Cell<usize>>);

    impl Render for FileDropExitView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().on_file_drop_exit({
                let observed_file_drop_exit = self.0.clone();
                move |_, _, _| observed_file_drop_exit.set(observed_file_drop_exit.get() + 1)
            })
        }
    }

    impl Render for FileDragView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("file-drag")
                .size_full()
                .on_drag(self.path.clone(), |_, _, _, cx| cx.new(|_| Empty))
                .external_drag_payload(|path: &PathBuf, _, _| {
                    Some(ExternalDragPayload::Files(FileDragPaths::new([(
                        path.clone(),
                        true,
                    )])))
                })
                .on_drag_move({
                    let observed_drag_moves = self.observed_drag_moves.clone();
                    move |event: &DragMoveEvent<PathBuf>, _, _| {
                        observed_drag_moves.borrow_mut().push(event.event.position);
                    }
                })
                .on_drop({
                    let observed_drops = self.observed_drops.clone();
                    move |path: &PathBuf, _, _| observed_drops.borrow_mut().push(path.clone())
                })
        }
    }

    #[gpui::test]
    fn file_drag_is_promoted_once_and_restored_in_source_window(cx: &mut TestAppContext) {
        struct Drag {
            window: AnyWindowHandle,
            observed_drag_moves: Rc<RefCell<Vec<Point<Pixels>>>>,
            observed_drops: Rc<RefCell<Vec<PathBuf>>>,
        }

        fn start_drag(cx: &mut TestAppContext, path: PathBuf, platform_result: bool) -> Drag {
            let observed_drag_moves = Rc::new(RefCell::new(Vec::new()));
            let observed_drops = Rc::new(RefCell::new(Vec::new()));
            let window: AnyWindowHandle = cx
                .add_window({
                    let observed_drag_moves = observed_drag_moves.clone();
                    let observed_drops = observed_drops.clone();
                    move |_, _| FileDragView {
                        path,
                        observed_drag_moves,
                        observed_drops,
                    }
                })
                .into();
            cx.test_window(window)
                .set_start_external_drag_result(platform_result);

            let update_result = cx.update_window(window, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.dispatch_event(
                    MouseDownEvent {
                        position: point(px(10.), px(10.)),
                        button: MouseButton::Left,
                        modifiers: Default::default(),
                        click_count: 1,
                        first_mouse: false,
                    }
                    .to_platform_input(),
                    cx,
                );
                window.dispatch_event(
                    MouseMoveEvent {
                        position: point(px(20.), px(20.)),
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Default::default(),
                    }
                    .to_platform_input(),
                    cx,
                );
                assert!(cx.active_drag.is_some());
            });
            assert!(
                update_result.is_ok(),
                "failed to start drag: {update_result:?}"
            );

            assert!(cx.test_window(window).external_drag_files().is_empty());
            Drag {
                window,
                observed_drag_moves,
                observed_drops,
            }
        }

        let successful_path = PathBuf::from("/tmp/successful-drag");
        let successful = start_drag(cx, successful_path.clone(), true);
        let outside_position = point(px(-1.), px(20.));
        let update_result = cx.update_window(successful.window, |_, window, cx| {
            window.dispatch_event(
                MouseMoveEvent {
                    position: outside_position,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Default::default(),
                }
                .to_platform_input(),
                cx,
            );
            assert!(cx.active_drag.is_none());
        });
        assert!(
            update_result.is_ok(),
            "failed to promote drag: {update_result:?}"
        );
        assert_eq!(
            cx.test_window(successful.window).external_drag_files(),
            [(successful_path.clone(), true)]
        );
        // Views must still see the move that leaves the window, otherwise they never learn to tear
        // down the drag state they built up while the pointer was inside.
        assert_eq!(
            successful.observed_drag_moves.borrow().last(),
            Some(&outside_position)
        );

        let first_destination_exit_count = Rc::new(Cell::new(0));
        let first_destination: AnyWindowHandle = cx
            .add_window({
                let first_destination_exit_count = first_destination_exit_count.clone();
                move |_, _| FileDropExitView(first_destination_exit_count)
            })
            .into();
        let second_destination_exit_count = Rc::new(Cell::new(0));
        let second_destination: AnyWindowHandle = cx
            .add_window({
                let second_destination_exit_count = second_destination_exit_count.clone();
                move |_, _| FileDropExitView(second_destination_exit_count)
            })
            .into();
        let reentry_position = point(px(30.), px(30.));
        let external_paths = || ExternalPaths([successful_path.clone()].into_iter().collect());
        let update_result = cx.update_window(first_destination, |_, window, cx| {
            window.draw(cx).clear(cx);
            window.dispatch_event(
                FileDropEvent::Entered {
                    position: reentry_position,
                    paths: external_paths(),
                }
                .to_platform_input(),
                cx,
            );
            assert!(
                cx.active_drag
                    .as_ref()
                    .is_some_and(|drag| drag.value.downcast_ref::<ExternalPaths>().is_some())
            );
            window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
            assert!(cx.active_drag.is_none());
            assert_eq!(first_destination_exit_count.get(), 1);
            assert_eq!(second_destination_exit_count.get(), 0);
        });
        assert!(
            update_result.is_ok(),
            "failed to handle drag in first destination window: {update_result:?}"
        );

        let update_result = cx.update_window(second_destination, |_, window, cx| {
            window.draw(cx).clear(cx);
            window.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: Keystroke::parse("down").expect("valid keystroke"),
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
            window.dispatch_event(
                FileDropEvent::Entered {
                    position: reentry_position,
                    paths: external_paths(),
                }
                .to_platform_input(),
                cx,
            );
            assert!(
                cx.active_drag
                    .as_ref()
                    .is_some_and(|drag| drag.value.downcast_ref::<ExternalPaths>().is_some())
            );
            assert_eq!(first_destination_exit_count.get(), 1);
            assert_eq!(second_destination_exit_count.get(), 0);

            window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
            assert!(cx.active_drag.is_none());
            assert_eq!(first_destination_exit_count.get(), 1);
            assert_eq!(second_destination_exit_count.get(), 1);
        });
        assert!(
            update_result.is_ok(),
            "failed to handle drag in second destination window: {update_result:?}"
        );

        let update_result = cx.update_window(successful.window, |_, window, cx| {
            window.dispatch_event(
                FileDropEvent::Entered {
                    position: reentry_position,
                    paths: external_paths(),
                }
                .to_platform_input(),
                cx,
            );
            assert!(
                cx.active_drag
                    .as_ref()
                    .is_some_and(|drag| drag.value.downcast_ref::<PathBuf>().is_some())
            );
            assert_eq!(
                successful.observed_drag_moves.borrow().last(),
                Some(&reentry_position)
            );

            window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
            assert!(cx.active_drag.is_none());

            window.dispatch_event(
                FileDropEvent::Entered {
                    position: reentry_position,
                    paths: external_paths(),
                }
                .to_platform_input(),
                cx,
            );
            assert!(
                cx.active_drag
                    .as_ref()
                    .is_some_and(|drag| drag.value.downcast_ref::<PathBuf>().is_some())
            );

            window.dispatch_event(
                FileDropEvent::Submit {
                    position: reentry_position,
                }
                .to_platform_input(),
                cx,
            );
            assert_eq!(
                successful.observed_drops.borrow().as_slice(),
                std::slice::from_ref(&successful_path)
            );
            assert!(cx.active_drag.is_none());

            window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
            assert!(cx.active_drag.is_none());
            window.dispatch_event(FileDropEvent::Ended.to_platform_input(), cx);
            assert!(cx.active_drag.is_none());

            window.dispatch_event(
                FileDropEvent::Entered {
                    position: reentry_position,
                    paths: external_paths(),
                }
                .to_platform_input(),
                cx,
            );
            assert!(
                cx.active_drag
                    .as_ref()
                    .is_some_and(|drag| drag.value.downcast_ref::<ExternalPaths>().is_some())
            );
            window.dispatch_event(FileDropEvent::Exited.to_platform_input(), cx);
        });
        assert!(
            update_result.is_ok(),
            "failed to restore drag in source window: {update_result:?}"
        );

        let cancelled_path = PathBuf::from("/tmp/cancelled-drag");
        let cancelled = start_drag(cx, cancelled_path.clone(), true);
        let update_result = cx.update_window(cancelled.window, |_, window, cx| {
            window.dispatch_event(
                MouseMoveEvent {
                    position: outside_position,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Default::default(),
                }
                .to_platform_input(),
                cx,
            );
            assert!(cx.active_drag.is_none());

            window.dispatch_event(
                FileDropEvent::Entered {
                    position: reentry_position,
                    paths: ExternalPaths([cancelled_path].into_iter().collect()),
                }
                .to_platform_input(),
                cx,
            );
            assert!(
                cx.active_drag
                    .as_ref()
                    .is_some_and(|drag| drag.value.downcast_ref::<PathBuf>().is_some())
            );
            assert!(cx.stop_active_drag(window));
            assert!(cx.active_drag.is_none());
        });
        assert!(
            update_result.is_ok(),
            "failed to cancel restored drag: {update_result:?}"
        );
        assert!(!cx.update(|cx| cx.end_platform_drag(cancelled.window.window_id())));

        let removed_path = PathBuf::from("/tmp/removed-window-drag");
        let removed = start_drag(cx, removed_path, true);
        let removed_window_id = removed.window.window_id();
        let update_result = cx.update_window(removed.window, |_, window, cx| {
            window.dispatch_event(
                MouseMoveEvent {
                    position: outside_position,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Default::default(),
                }
                .to_platform_input(),
                cx,
            );
            assert!(cx.active_drag.is_none());
            window.remove_window();
        });
        assert!(
            update_result.is_ok(),
            "failed to remove drag source window: {update_result:?}"
        );
        assert!(!cx.update(|cx| cx.end_platform_drag(removed_window_id)));

        let failed_path = PathBuf::from("/tmp/failed-drag");
        let failed = start_drag(cx, failed_path.clone(), false);
        let update_result = cx.update_window(failed.window, |_, window, cx| {
            for x_position in [-1., -2.] {
                window.dispatch_event(
                    MouseMoveEvent {
                        position: point(px(x_position), px(20.)),
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Default::default(),
                    }
                    .to_platform_input(),
                    cx,
                );
            }
            assert!(cx.active_drag.is_some());
        });
        assert!(
            update_result.is_ok(),
            "failed to retain drag after platform failure: {update_result:?}"
        );
        assert_eq!(
            cx.test_window(failed.window).external_drag_files(),
            [(failed_path, true)]
        );
    }

    struct FocusForwarder {
        a: FocusHandle,
        b: FocusHandle,
    }

    impl Render for FocusForwarder {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(div().w(px(50.)).h(px(50.)).track_focus(&self.a))
                .child(div().w(px(50.)).h(px(50.)).track_focus(&self.b))
        }
    }

    /// When a focus listener moves focus again (e.g. a dock forwarding focus to its
    /// active panel), the resulting focus events must be dispatched without waiting
    /// for an unrelated redraw of the window.
    #[gpui::test]
    fn test_focus_moved_by_focus_listener_is_dispatched(cx: &mut TestAppContext) {
        let b_focus_count = Rc::new(Cell::new(0));
        let window = cx.add_window({
            let b_focus_count = b_focus_count.clone();
            move |window, cx| {
                let a = cx.focus_handle();
                let b = cx.focus_handle();
                cx.on_focus(&a, window, |this: &mut FocusForwarder, window, cx| {
                    let b = this.b.clone();
                    window.focus(&b, cx);
                })
                .detach();
                cx.on_focus(&b, window, move |_, _, _| {
                    b_focus_count.set(b_focus_count.get() + 1);
                })
                .detach();
                FocusForwarder { a, b }
            }
        });

        window
            .update(cx, |_, window, _| window.activate_window())
            .unwrap();
        cx.executor().run_until_parked();

        window
            .update(cx, |this, window, cx| {
                let a = this.a.clone();
                window.focus(&a, cx);
            })
            .unwrap();
        cx.executor().run_until_parked();

        window
            .update(cx, |this, window, _| {
                assert!(this.b.is_focused(window));
            })
            .unwrap();
        assert_eq!(b_focus_count.get(), 1);
    }

    #[gpui::test]
    fn claimed_touch_drag_receives_movement_and_release(cx: &mut TestAppContext) {
        let events = Rc::new(RefCell::new(Vec::new()));
        let window = cx.add_window({
            let events = events.clone();
            move |_, _| TouchDragListener { events }
        });
        let touch = TouchId(1);

        dispatch_touch(window, cx, touch, TouchPhase::Started, 10.);
        dispatch_touch(window, cx, touch, TouchPhase::Moved, 30.);
        dispatch_touch(window, cx, touch, TouchPhase::Ended, 40.);

        assert_eq!(
            events.borrow().as_slice(),
            [
                (TouchPhase::Started, px(10.)),
                (TouchPhase::Moved, px(30.)),
                (TouchPhase::Ended, px(40.)),
            ]
        );
    }

    #[gpui::test]
    fn back_gesture_is_claimed_by_the_innermost_listener(cx: &mut TestAppContext) {
        let claims = Rc::new(RefCell::new(Vec::new()));
        let window = cx.add_window({
            let claims = claims.clone();
            move |_, _| BackListeners { claims }
        });
        let dispatch_back = |cx: &mut TestAppContext, x: f32| {
            window
                .update(cx, |_, window, cx| {
                    window
                        .dispatch_event(
                            BackGestureEvent {
                                phase: BackGesturePhase::Started,
                                start_position: point(px(x), px(10.)),
                                progress: 0.,
                            }
                            .to_platform_input(),
                            cx,
                        )
                        .default_prevented
                })
                .unwrap()
        };
        assert!(dispatch_back(cx, 10.));
        assert!(dispatch_back(cx, 80.));
        assert!(!dispatch_back(cx, 150.));
        assert_eq!(claims.borrow().as_slice(), ["inner", "outer"]);
    }

    struct BackListeners {
        claims: Rc<RefCell<Vec<&'static str>>>,
    }

    impl Render for BackListeners {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let claim = |name: &'static str| {
                let claims = self.claims.clone();
                move |_: &BackGestureEvent, _: &mut Window, _: &mut crate::App| {
                    claims.borrow_mut().push(name)
                }
            };
            div().size_full().child(
                div()
                    .w(px(100.))
                    .h_full()
                    .on_back_gesture(claim("outer"))
                    .child(div().w(px(50.)).h_full().on_back_gesture(claim("inner"))),
            )
        }
    }

    struct TouchDragListener {
        events: Rc<RefCell<Vec<(TouchPhase, Pixels)>>>,
    }

    impl Render for TouchDragListener {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let events = self.events.clone();
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    window.on_mouse_event(move |event: &TouchDragEvent, phase, window, _cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        events.borrow_mut().push((event.phase, event.position.x));
                        if event.phase == TouchPhase::Started {
                            window.prevent_default();
                        }
                    });
                },
            )
        }
    }

    #[gpui::test]
    fn long_press_is_claimed_only_when_started_prevents_default(cx: &mut TestAppContext) {
        for response in [
            LongPressResponse::PreventDefault,
            LongPressResponse::StopPropagation,
            LongPressResponse::None,
        ] {
            let phases = Rc::new(RefCell::new(Vec::new()));
            let window = cx.add_window({
                let phases = phases.clone();
                move |_, _| LongPressListener { phases, response }
            });
            dispatch_touch(window, cx, TouchId(1), TouchPhase::Started, 0.);
            cx.executor().advance_clock(Duration::from_millis(501));
            cx.executor().run_until_parked();
            window
                .update(cx, |_, window, _| {
                    assert_eq!(
                        window.long_press_capture.is_some(),
                        response == LongPressResponse::PreventDefault
                    );
                })
                .unwrap();
            dispatch_touch(window, cx, TouchId(1), TouchPhase::Moved, 2.);
            dispatch_touch(window, cx, TouchId(1), TouchPhase::Ended, 2.);
            window
                .update(cx, |_, window, _| {
                    assert!(window.long_press_capture.is_none());
                })
                .unwrap();

            let phases = phases.borrow();
            if response == LongPressResponse::PreventDefault {
                assert_eq!(
                    phases.as_slice(),
                    [TouchPhase::Started, TouchPhase::Moved, TouchPhase::Ended]
                );
            } else {
                assert_eq!(phases.as_slice(), [TouchPhase::Started]);
            }
        }
    }

    #[gpui::test]
    fn stale_default_prevention_does_not_claim_long_press(cx: &mut TestAppContext) {
        let phases = Rc::new(RefCell::new(Vec::new()));
        let window = cx.add_window({
            let phases = phases.clone();
            move |_, _| LongPressListener {
                phases,
                response: LongPressResponse::None,
            }
        });
        window
            .update(cx, |_, window, _| {
                window.prevent_default();
            })
            .unwrap();

        dispatch_touch(window, cx, TouchId(1), TouchPhase::Started, 0.);
        cx.executor().advance_clock(Duration::from_millis(501));
        cx.executor().run_until_parked();
        dispatch_touch(window, cx, TouchId(1), TouchPhase::Moved, 2.);

        assert_eq!(phases.borrow().as_slice(), [TouchPhase::Started]);
    }

    #[gpui::test]
    fn resolved_touch_cancels_scheduled_long_press(cx: &mut TestAppContext) {
        for (phase, position) in [
            (TouchPhase::Ended, 0.),
            (TouchPhase::Cancelled, 0.),
            (TouchPhase::Moved, 20.),
        ] {
            let phases = Rc::new(RefCell::new(Vec::new()));
            let window = cx.add_window({
                let phases = phases.clone();
                move |_, _| LongPressListener {
                    phases,
                    response: LongPressResponse::PreventDefault,
                }
            });
            dispatch_touch(window, cx, TouchId(1), TouchPhase::Started, 0.);
            dispatch_touch(window, cx, TouchId(1), phase, position);
            cx.executor().advance_clock(Duration::from_millis(501));
            cx.executor().run_until_parked();

            assert!(phases.borrow().is_empty(), "{phase:?} allowed long press");
        }
    }

    #[gpui::test]
    fn stale_long_press_timer_cannot_affect_replacement_touch(cx: &mut TestAppContext) {
        let phases = Rc::new(RefCell::new(Vec::new()));
        let window = cx.add_window({
            let phases = phases.clone();
            move |_, _| LongPressListener {
                phases,
                response: LongPressResponse::PreventDefault,
            }
        });
        let first_touch = TouchId(1);
        dispatch_touch(window, cx, first_touch, TouchPhase::Started, 0.);
        cx.executor().advance_clock(Duration::from_millis(250));
        dispatch_touch(window, cx, first_touch, TouchPhase::Cancelled, 0.);
        dispatch_touch(window, cx, TouchId(2), TouchPhase::Started, 10.);

        cx.executor().advance_clock(Duration::from_millis(251));
        cx.executor().run_until_parked();
        assert!(phases.borrow().is_empty());

        cx.executor().advance_clock(Duration::from_millis(250));
        cx.executor().run_until_parked();
        assert_eq!(phases.borrow().as_slice(), [TouchPhase::Started]);
    }

    #[gpui::test]
    fn test_underline_exclusions_preserve_device_geometry(cx: &mut TestAppContext) {
        test_paint_at_scales(cx, |window| {
            let (numerator, denominator) = match window.scale_factor() {
                1.0 => (1, 1),
                1.25 => (5, 4),
                1.5 => (3, 2),
                2.0 => (2, 1),
                3.0 => (3, 1),
                scale => panic!("unexpected scale {scale}"),
            };
            let snap = |quarters: i32| {
                let scaled = quarters * numerator;
                let divisor = 4 * denominator;
                let rounded =
                    scaled.abs() / divisor + i32::from(2 * (scaled.abs() % divisor) > divisor);
                ScaledPixels((scaled.signum() * rounded) as f32)
            };
            let stroke = |quarters| {
                if quarters == 0 {
                    ScaledPixels(0.)
                } else {
                    snap(quarters).max(ScaledPixels(1.))
                }
            };

            for origin in [-101, -3, -2, -1, 0, 1, 2, 3, 101] {
                for width in [0, 1, 3, 84] {
                    for thickness in [0, 1, 4, 7] {
                        for wavy in [false, true] {
                            let style = UnderlineStyle {
                                thickness: px(thickness as f32 / 4.),
                                color: Some(hsla(0.25, 0.5, 0.75, 0.5)),
                                wavy,
                                offset: None,
                                line: Default::default(),
                            };
                            let bounds = Bounds::new(
                                point(snap(origin), snap(-origin)),
                                size(
                                    stroke(width),
                                    stroke(thickness) * if wavy { 3. } else { 1. },
                                ),
                            );
                            let origin = point(px(origin as f32 / 4.), px(-origin as f32 / 4.));
                            let width = px(width as f32 / 4.);
                            assert_eq!(window.underline_bounds(origin, width, &style), bounds);
                            let original = paint_test_underlines(window, |window| {
                                window.paint_underline(origin, width, &style);
                            })
                            .to_vec();
                            assert_eq!(original.len(), usize::from(!bounds.is_empty()));
                            if let Some(underline) = original.first() {
                                assert_eq!(underline.bounds, bounds);
                                assert_eq!(underline.thickness, stroke(thickness));
                                assert_eq!(underline.wavy, wavy.into());
                                assert_eq!(underline.color, hsla(0.25, 0.5, 0.75, 0.5));
                            }

                            let underlines = paint_test_underlines(window, |window| {
                                window.paint_underline_with_exclusions(origin, width, &style, &[]);
                            });
                            assert_eq!(underlines.len(), original.len());
                            for (actual, original) in underlines.iter().zip(&original) {
                                assert_same_underline_geometry(actual, original);
                                assert_eq!(actual.content_mask, original.content_mask);
                            }

                            let left = bounds.left().0 as i32;
                            let right = bounds.right().0 as i32;
                            let exclusions = [
                                (15, 25),
                                (3, 7),
                                (5, 10),
                                (10, 12),
                                (0, 0),
                                (4, 2),
                                (-50, -1),
                                (70, 100),
                            ]
                            .map(|(start, end)| {
                                ScaledPixels((left + start) as f32)
                                    ..ScaledPixels((left + end) as f32)
                            });
                            let underlines = paint_test_underlines(window, |window| {
                                window.paint_underline_with_exclusions(
                                    origin,
                                    width,
                                    &style,
                                    &exclusions,
                                );
                            });
                            let expected = (left..right)
                                .filter(|column| {
                                    !bounds.is_empty()
                                        && !exclusions.iter().any(|span| {
                                            span.contains(&ScaledPixels(*column as f32))
                                        })
                                })
                                .collect::<Vec<_>>();
                            assert_eq!(underline_device_columns(underlines), expected);
                            for underline in underlines {
                                assert_same_underline_geometry(underline, &original[0]);
                            }
                        }
                    }
                }
            }
        });
    }

    #[gpui::test]
    fn a_spelling_marks_wave_is_where_chromium_puts_it(cx: &mut TestAppContext) {
        test_paint_at_scales(cx, |window| {
            let scale = window.scale_factor();
            // How far under the baseline the wave's middle is, in device pixels, as
            // Chromium's was seen at each scale.
            let below = match scale {
                1.0 | 1.25 => 3.5,
                1.5 | 2.0 => 4.5,
                3.0 => 6.5,
                scale => panic!("unexpected scale {scale}"),
            };
            let style = UnderlineStyle::spelling_mark(hsla(0., 1., 0.5, 1.));
            let marks = paint_test_underlines(window, |window| {
                window.paint_underline(point(px(8.), px(24.)), px(40.), &style);
            });
            assert_eq!(marks.len(), 1);
            let mark = marks[0];
            assert_eq!(mark.mark, 1);
            assert_eq!(mark.thickness, ScaledPixels(scale));
            assert_eq!(mark.bounds.center().y, ScaledPixels(24. * scale + below));
            // All of the wave is in its box: its height either way, half its stroke and an
            // edge's softness.
            assert!(mark.bounds.size.height.0 / 2. >= scale * (1.35 + 0.5) + 0.5);
        });
    }

    #[gpui::test]
    fn test_underline_exclusions_preserve_helvetica_warning_edge(cx: &mut TestAppContext) {
        test_paint_at_scales(cx, |window| {
            if window.scale_factor() != 2.0 {
                return;
            }
            let style = UnderlineStyle {
                thickness: px(1.),
                color: None,
                wavy: true,
                line: Default::default(),
                offset: None,
            };
            let origin = point(px(2.888_183_8), px(15.357_917));
            let width = px(23.848_145) - origin.x;
            let original = paint_test_underlines(window, |window| {
                window.paint_underline(origin, width, &style);
            })[0];
            assert_eq!(original.bounds.left(), ScaledPixels(6.));
            assert_eq!(original.bounds.right(), ScaledPixels(48.));
            let point_bounds = window.underline_bounds(origin, px(10.829_102), &style);
            assert_eq!(point_bounds.left(), ScaledPixels(6.));
            assert_eq!(point_bounds.right(), ScaledPixels(28.));

            let underlines = paint_test_underlines(window, |window| {
                window.paint_underline_with_exclusions(
                    origin,
                    width,
                    &style,
                    &[point_bounds.left()..point_bounds.right()],
                );
            });
            assert_eq!(underlines.len(), 1);
            assert_same_underline_geometry(&underlines[0], &original);
            assert_eq!(
                underline_device_columns(underlines),
                (28..48).collect::<Vec<_>>()
            );
        });
    }

    #[gpui::test]
    fn test_underline_exclusions_preserve_content_mask_and_opacity(cx: &mut TestAppContext) {
        test_paint_at_scales(cx, |window| {
            let scale = window.scale_factor();
            let original_mask = window.content_mask();
            let original_opacity = window.element_opacity();
            let mask = ContentMask {
                bounds: Bounds::from_corners(point(px(4.), px(10.)), point(px(16.), px(12.))),
            };
            let style = UnderlineStyle {
                thickness: px(2.),
                color: Some(hsla(0.25, 0.5, 0.75, 0.5)),
                wavy: true,
                line: Default::default(),
                offset: None,
            };
            let origin = point(px(-1.25), px(9.25));
            let width = px(24.);
            window.with_content_mask(Some(mask), |window| {
                let faded = |window: &mut Window, paint: &dyn Fn(&mut Window)| {
                    window.with_element_opacity(Some(0.5), |window| {
                        window.with_element_opacity(Some(0.5), |window| paint(window));
                    });
                };
                let original = paint_test_underlines(window, |window| {
                    faded(window, &|window| {
                        window.paint_underline(origin, width, &style)
                    });
                })[0];
                assert_eq!(original.color, hsla(0.25, 0.5, 0.75, 0.125));
                let underlines = paint_test_underlines(window, |window| {
                    faded(window, &|window| {
                        window.paint_underline_with_exclusions(
                            origin,
                            width,
                            &style,
                            &[ScaledPixels(6. * scale)..ScaledPixels(8. * scale)],
                        )
                    });
                });
                assert_eq!(underlines.len(), 2);
                let expected =
                    [(4. * scale, 6. * scale), (8. * scale, 16. * scale)].map(|(left, right)| {
                        Bounds::from_corners(
                            point(
                                ScaledPixels(left),
                                ScaledPixels((10. * scale + 0.5).floor()),
                            ),
                            point(
                                ScaledPixels(right),
                                ScaledPixels((12. * scale + 0.5).floor()),
                            ),
                        )
                    });
                assert_eq!(
                    underlines
                        .iter()
                        .map(|underline| underline.content_mask.bounds)
                        .collect::<Vec<_>>(),
                    expected
                );
                for underline in underlines {
                    assert_same_underline_geometry(underline, &original);
                }
            });
            assert_eq!(window.content_mask(), original_mask);
            assert_eq!(window.element_opacity(), original_opacity);
        });
    }

    #[gpui::test]
    fn test_underline_exclusions_adversarial_permutations(cx: &mut TestAppContext) {
        test_paint_at_scales(cx, |window| {
            let style = UnderlineStyle {
                thickness: px(1.),
                color: None,
                wavy: true,
                line: Default::default(),
                offset: None,
            };
            let origin = point(px(-4.), px(-1.));
            let width = px(8.);
            let left = (-4. * window.scale_factor()) as i32;
            let right = (4. * window.scale_factor()) as i32;
            let endpoints = [-16, -8, -1, 0, 1, 8, 16];
            for first_start in endpoints {
                for first_end in endpoints {
                    for second_start in endpoints {
                        for second_end in endpoints {
                            let exclusions = [first_start..first_end, second_start..second_end];
                            let expected = (left..right)
                                .filter(|column| {
                                    !exclusions.iter().any(|span| span.contains(column))
                                })
                                .collect::<Vec<_>>();
                            let exclusions = exclusions.map(|span| {
                                ScaledPixels(span.start as f32)..ScaledPixels(span.end as f32)
                            });
                            let underlines = paint_test_underlines(window, |window| {
                                window.paint_underline_with_exclusions(
                                    origin,
                                    width,
                                    &style,
                                    &exclusions,
                                );
                            });
                            assert_eq!(
                                underline_device_columns(underlines),
                                expected,
                                "{exclusions:?}"
                            );
                        }
                    }
                }
            }
        });
    }

    #[gpui::test]
    fn test_empty_content_masks_remain_empty_when_snapped(cx: &mut TestAppContext) {
        test_paint_at_scales(cx, |window| {
            let viewport = ContentMask {
                bounds: Bounds::from_corners(point(px(20.), px(20.)), point(px(100.), px(100.))),
            };
            for fraction in [0., 0.25, 0.5, 0.75] {
                for bounds in [
                    Bounds::new(point(px(30.), px(120. + fraction)), size(px(40.), px(20.))),
                    Bounds::new(point(px(120. + fraction), px(30.)), size(px(20.), px(40.))),
                    Bounds::new(
                        point(px(120. + fraction), px(120. + fraction)),
                        size(px(20.), px(20.)),
                    ),
                    Bounds::new(
                        point(px(30. + fraction), px(40. + fraction)),
                        size(px(0.), px(20.)),
                    ),
                    Bounds::new(
                        point(px(30. + fraction), px(40. + fraction)),
                        size(px(20.), px(0.)),
                    ),
                ] {
                    window.with_content_mask(Some(viewport), |window| {
                        window.with_content_mask(Some(ContentMask { bounds }), |window| {
                            assert!(window.content_mask().bounds.is_empty());
                            assert!(
                                window.snapped_content_mask().bounds.is_empty(),
                                "scale={}, bounds={bounds:?}",
                                window.scale_factor(),
                            );
                            let count = window.next_frame.scene.len();
                            window.paint_quad(crate::fill(bounds, crate::red()));
                            window.paint_quad(crate::outline(
                                bounds,
                                crate::red(),
                                Default::default(),
                            ));
                            assert_eq!(window.next_frame.scene.len(), count);
                        });
                    });
                }
            }
        });
    }

    /// Scaled to edges between pixels or not, a box that has no colour is nowhere in the frame.
    #[gpui::test]
    fn a_box_scaled_that_has_no_colour_is_not_painted(cx: &mut TestAppContext) {
        test_paint_at_scales(cx, |window| {
            let bounds = Bounds::new(point(px(30.), px(40.)), size(px(6.), px(6.)));
            for (opacity, painted) in [(0., false), (0.5, true)] {
                let count = window.next_frame.scene.len();
                window.with_paint_scale(1.77, bounds.center(), |window| {
                    window.paint_quad(crate::fill(bounds, crate::red().opacity(opacity)));
                });
                assert_eq!(window.next_frame.scene.len() > count, painted);
            }
        });
    }

    /// Where Chromium's `ToPixelSnappedRect` puts a span from `origin`, `length` long, in
    /// device pixels: each edge rounded, a half up, and a pixel kept by more than 4/64 of one.
    fn chromium_snapped_span(origin: f32, length: f32) -> (f32, f32) {
        let near = (origin + 0.5).floor();
        let far = (origin + length + 0.5).floor();
        if far == near && length * 64. > 4. {
            (near, near + 1.)
        } else {
            (near, far)
        }
    }

    #[gpui::test]
    fn test_nonempty_content_masks_are_snapped_as_chromium_snaps_a_clip(cx: &mut TestAppContext) {
        test_paint_at_scales(cx, |window| {
            let scale = window.scale_factor();
            for bounds in [
                Bounds::new(point(px(30.25), px(40.25)), size(px(0.125), px(0.125))),
                Bounds::new(point(px(30.5), px(40.5)), size(px(20.3), px(10.4))),
            ] {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let snapped = window.snapped_content_mask().bounds;
                    assert!(!snapped.is_empty());
                    let (left, right) = chromium_snapped_span(
                        bounds.origin.x.0 * scale,
                        bounds.size.width.0 * scale,
                    );
                    let (top, bottom) = chromium_snapped_span(
                        bounds.origin.y.0 * scale,
                        bounds.size.height.0 * scale,
                    );
                    let message = format!("scale={scale}, bounds={bounds:?}");
                    assert_eq!(snapped.left().0, left, "{message}");
                    assert_eq!(snapped.right().0, right, "{message}");
                    assert_eq!(snapped.top().0, top, "{message}");
                    assert_eq!(snapped.bottom().0, bottom, "{message}");
                });
            }
        });
    }

    /// A ring of a fraction of a pixel (`box-shadow: 0 0 0 3.5px`) is drawn over the half pixels at all its sides.
    #[gpui::test]
    fn test_a_shadow_is_drawn_over_every_pixel_it_touches(cx: &mut TestAppContext) {
        test_paint_at_scales(cx, |window| {
            let bounds = Bounds::new(point(px(10.), px(20.)), size(px(18.), px(18.)));
            let shadow = crate::BoxShadow::new(px(0.), px(0.), crate::red()).spread_radius(px(3.5));
            window.next_frame.scene.clear();
            window.paint_drop_shadows(bounds, Default::default(), &[shadow]);
            let shadow = &window.next_frame.scene.shadows[0];
            let (drawn, shape) = (shadow.bounds, shadow.shape_bounds);
            assert_eq!(drawn.right().0, shape.right().0.ceil());
            assert_eq!(drawn.bottom().0, shape.bottom().0.ceil());
            assert_eq!(drawn.left().0, shape.left().0.floor());
            assert_eq!(drawn.top().0, shape.top().0.floor());
        });
    }

    /// A box under a `zoom` is on whole pixels where it is drawn, its border too; one a transform draws in it isn't.
    #[gpui::test]
    fn test_a_zoomed_box_is_drawn_on_whole_pixels(cx: &mut TestAppContext) {
        let ran = Rc::new(Cell::new(false));
        let window = cx.add_window(|_, _| {
            let ran = ran.clone();
            PaintTestView(Rc::new(move |window| {
                if window.scale_factor() != 1. {
                    return;
                }
                ran.set(true);
                let bounds = Bounds::new(point(px(20.), px(11.)), size(px(52.), px(14.)));
                let (origin, zoom) = (Point::default(), 0.64);
                window.with_paint_zoom(zoom, origin, |window| {
                    // 12.8 to 46.08, and 7.04 to 16.
                    let drawn = window.drawn_bounds(bounds);
                    assert_eq!((drawn.left().0, drawn.right().0), (13., 46.));
                    assert_eq!((drawn.top().0, drawn.bottom().0), (7., 16.));
                    assert_eq!(window.painted_border_width(px(1.)).0, 1.);
                    // A zoom in a zoom is one.
                    window.with_paint_zoom(0.5, origin, |window| {
                        assert_eq!(window.drawn_bounds(bounds).left().0, 6.);
                    });
                    window.with_paint_scale(0.5, origin, |window| {
                        assert!((window.drawn_bounds(bounds).left().0 - 6.4).abs() < 0.001);
                    });
                    window.with_paint_scale(1., origin, |window| {
                        assert_eq!(window.drawn_bounds(bounds).left().0, 13.);
                    });
                });
                window.with_paint_scale(0.5, origin, |window| {
                    window.with_paint_zoom(zoom, origin, |window| {
                        assert!((window.drawn_bounds(bounds).left().0 - 6.4).abs() < 0.001);
                    });
                });
            }))
        });
        cx.simulate_window_scale_factor_change(window.into(), 1.);
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        assert!(ran.get());
    }

    /// A box in something scaled that is put on pixels from a corner of its own is drawn as it is there, wherever that is.
    #[gpui::test]
    fn test_a_box_is_put_on_pixels_from_the_corner_it_is_said_to_be(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| {
            PaintTestView(Rc::new(|window| {
                let whole = 1. / window.scale_factor();
                let drawn = |window: &mut Window, from: Point<Pixels>, within: f32| {
                    let at = from + point(px(within), px(0.));
                    let bounds = Bounds::new(at, size(px(40.), px(40.)));
                    window.with_paint_scale(0.5, Point::default(), |window| {
                        window.with_paint_from(from, |window| window.drawn_bounds(bounds))
                    })
                };
                for by in [0., 0.2, 0.45, 0.5, 0.7].map(|by| by * whole) {
                    let from = point(px(8. + by), px(6. + by));
                    let corner = from.map(|at| ScaledPixels(at.0 * 0.5 / whole));
                    let bounds = drawn(window, from, 0.);
                    for (at, is) in [
                        (bounds.origin.x, corner.x),
                        (bounds.origin.y, corner.y),
                        (bounds.size.width, ScaledPixels(20. / whole)),
                    ] {
                        assert!((at.0 - is.0).abs() < 0.001, "{at:?} is {is:?}");
                    }
                    // Between pixels there, it is put on the nearest one.
                    let bounds = drawn(window, from, 0.3 * whole);
                    assert!((bounds.origin.x.0 - corner.x.0).abs() < 0.001);
                }
            }))
        });
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
    }

    /// A box with a `transform: scale()` is put on the whole pixel nearest its corner, snapped there, and scaled from
    /// there. The edges are Chromium's, read off how much of its edge pixels it covers.
    #[gpui::test]
    fn test_a_scaled_box_is_scaled_from_a_whole_pixel(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| {
            PaintTestView(Rc::new(|window| {
                if window.scale_factor() != 1. {
                    return;
                }
                for (at, wide, scale, edges) in [
                    ((10.6, 20.5), (28.3, 28.), 0.5, (18.075, 28., 32.075, 42.)),
                    ((10.4, 20.4), (28.5, 28.), 0.5, (17.125, 27., 31.625, 41.)),
                    ((10.6, 20.6), (40., 40.), 0.97, (11.6, 21.6, 50.4, 60.4)),
                ] {
                    let bounds =
                        Bounds::new(point(px(at.0), px(at.1)), size(px(wide.0), px(wide.1)));
                    window.next_frame.scene.clear();
                    window.with_paint_corner(bounds.origin, |window| {
                        window.with_paint_scale(scale, bounds.center(), |window| {
                            window.paint_quad(crate::fill(bounds, crate::black()));
                        })
                    });
                    // Drawn over every pixel it touches, and cut to where it is.
                    let quads = &window.next_frame.scene.quads;
                    let quad = (quads.iter())
                        .find(|quad| quad.rounding != crate::Rounding::default())
                        .expect("its edges");
                    // The pixels all its own are a plain rectangle, which hides what is under it.
                    let plain = quads
                        .iter()
                        .find(|quad| quad.rounding == crate::Rounding::default());
                    let inside = plain.map(|quad| quad.bounds.size);
                    let expected =
                        (scale == 0.97).then(|| size(ScaledPixels(38.), ScaledPixels(38.)));
                    assert_eq!(inside, expected);
                    assert_eq!(quads.len(), if plain.is_some() { 5 } else { 1 });
                    let drawn = quad.rounding.bounds;
                    assert_eq!(quad.bounds.left().0, drawn.left().0.floor());
                    assert_eq!(quad.bounds.bottom().0, drawn.bottom().0.ceil());
                    let (left, top, right, bottom) = edges;
                    for (drawn, chromium) in [
                        (drawn.left(), left),
                        (drawn.top(), top),
                        (drawn.right(), right),
                        (drawn.bottom(), bottom),
                    ] {
                        assert!(
                            (drawn.0 - chromium).abs() < 0.02,
                            "{drawn:?}, not {chromium}"
                        );
                    }
                }
            }))
        });
        cx.simulate_window_scale_factor_change(window.into(), 1.);
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
    }

    /// What is in a scaled box is where it shows for assistive technology too, and is pressed there.
    #[gpui::test]
    fn test_a_scaled_node_says_where_it_shows(cx: &mut TestAppContext) {
        struct Scaled;
        impl Render for Scaled {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let button = div()
                    .id("button")
                    .role(crate::Role::Button)
                    .w(px(100.))
                    .h(px(40.));
                div().child(crate::scaled(div().w(px(100.)).child(button), 0.5))
            }
        }
        let (_, cx) = cx.add_window_view(|_, _| Scaled);
        cx.simulate_accessibility_activation();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let shown = Bounds::new(point(px(25.), px(10.)), size(px(50.), px(20.)));
            let bounds: Vec<_> = window.a11y.node_bounds.values().copied().collect();
            assert!(bounds.contains(&shown), "{bounds:?}");
        });
    }

    /// An icon in a scaled box is as large as the scale makes it and where it puts it, not put on whole pixels again.
    #[gpui::test]
    fn test_a_scaled_icon_is_where_the_scale_puts_it(cx: &mut TestAppContext) {
        const ICON: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' width='16' height='16'><path d='M0 0h16v16z'/></svg>";
        let window = cx.add_window(|_, _| {
            PaintTestView(Rc::new(|window| {
                if window.scale_factor() != 1. {
                    return;
                }
                let bounds = Bounds::new(point(px(10.), px(20.)), size(px(16.), px(16.)));
                let mut places = Vec::new();
                window.with_paint_scale(0.97, bounds.origin, |window| {
                    places.push(window.drawn_bounds(bounds));
                    window.without_paint_scale(|window| places.push(window.drawn_bounds(bounds)));
                });
                let widths = places.iter().map(|place| place.size.width.0);
                assert_eq!(widths.collect::<Vec<_>>(), [16. * 0.97, 16.]);
            }))
        });
        cx.simulate_window_scale_factor_change(window.into(), 1.);
        cx.update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            window.invalidator.set_phase(crate::DrawPhase::Paint);
            let bounds = Bounds::new(point(px(10.), px(20.)), size(px(16.), px(16.)));
            window.with_paint_scale(0.97, bounds.origin, |window| {
                let unit = crate::TransformationMatrix::unit();
                (window.paint_svg(bounds, "icon".into(), Some(ICON), unit, crate::black(), cx))
                    .unwrap();
            });
            window.invalidator.set_phase(crate::DrawPhase::None);
            let sprite = window.next_frame.scene.monochrome_sprites.last().unwrap();
            assert_eq!(sprite.bounds.size.width.0, 16. * 0.97);
        })
        .unwrap();
    }

    /// Its parts, each cut to its own pixels, are together every pixel it touches, and none is drawn twice.
    #[gpui::test]
    fn test_a_scaled_border_is_drawn_on_every_pixel_it_touches(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, _| {
            PaintTestView(Rc::new(|window| {
                if window.scale_factor() != 1. {
                    return;
                }
                for radius in [0., 6.] {
                    let bounds = Bounds::new(point(px(10.), px(20.)), size(px(60.), px(50.)));
                    window.next_frame.scene.clear();
                    window.with_paint_scale(0.93, bounds.center(), |window| {
                        let quad =
                            crate::outline(bounds, crate::black(), crate::BorderStyle::Solid);
                        window.paint_quad(quad.background(crate::white()).corner_radii(px(radius)));
                    });
                    let quads = &window.next_frame.scene.quads;
                    let whole = super::every_pixel_of(quads[0].bounds);
                    let mut drawn = 0;
                    for (x, y) in (0..80).flat_map(|x| (0..80).map(move |y| (x, y))) {
                        let middle = point(x as f32 + 0.5, y as f32 + 0.5).map(ScaledPixels);
                        let parts = (quads.iter())
                            .filter(|quad| quad.content_mask.bounds.contains(&middle))
                            .count();
                        assert_eq!(parts, usize::from(whole.contains(&middle)), "{x}, {y}");
                        drawn += parts;
                    }
                    assert!(drawn > 0);
                }
            }))
        });
        cx.simulate_window_scale_factor_change(window.into(), 1.);
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
    }

    #[gpui::test]
    fn test_quads_are_snapped_as_chromium_snaps_a_box(cx: &mut TestAppContext) {
        test_paint_at_scales(cx, |window| {
            let scale = window.scale_factor();
            // A list after a 10.5px line, a check row 50.8 tall, a sliver, and boxes at
            // each eighth of a pixel.
            let mut cases = vec![
                Bounds::new(point(px(12.), px(32.5)), size(px(405.), px(50.8))),
                Bounds::new(point(px(12.), px(83.3)), size(px(405.), px(0.1))),
            ];
            for eighth in 0..8 {
                let fraction = eighth as f32 / 8.;
                cases.push(Bounds::new(
                    point(px(10. + fraction), px(20. + fraction)),
                    size(px(20.3), px(10.390625)),
                ));
            }
            for bounds in cases {
                window.next_frame.scene.clear();
                window.paint_quad(crate::fill(bounds, crate::red()));
                let quad = window.next_frame.scene.quads[0].bounds;
                let (left, right) =
                    chromium_snapped_span(bounds.origin.x.0 * scale, bounds.size.width.0 * scale);
                let (top, bottom) =
                    chromium_snapped_span(bounds.origin.y.0 * scale, bounds.size.height.0 * scale);
                let message = format!("scale={scale}, bounds={bounds:?}, quad={quad:?}");
                assert_eq!(quad.left().0, left, "{message}");
                assert_eq!(quad.right().0, right, "{message}");
                assert_eq!(quad.top().0, top, "{message}");
                assert_eq!(quad.bottom().0, bottom, "{message}");
            }
        });
    }

    #[gpui::test]
    fn test_empty_shadow_bounds_are_not_painted(cx: &mut TestAppContext) {
        test_paint_at_scales(cx, |window| {
            let shadow = crate::BoxShadow::new(px(0.25), px(0.5), crate::red()).blur_radius(px(4.));
            for origin in [point(px(30.25), px(40.25)), point(px(-30.25), px(-40.25))] {
                for size in [
                    size(px(20.), px(0.)),
                    size(px(0.), px(20.)),
                    size(px(0.), px(0.)),
                ] {
                    let bounds = Bounds::new(origin, size);
                    let count = window.next_frame.scene.len();
                    window.paint_drop_shadows(
                        bounds,
                        Default::default(),
                        std::slice::from_ref(&shadow),
                    );
                    assert_eq!(
                        window.next_frame.scene.len(),
                        count,
                        "scale={}, bounds={bounds:?}",
                        window.scale_factor()
                    );
                    assert!(window.cover_bounds(bounds).is_empty());
                }
            }
            let bounds = Bounds::new(point(px(30.25), px(40.25)), size(px(20.), px(20.)));
            let collapsed_shadow = shadow.clone().spread_radius(px(-10.));
            let shape_bounds =
                (bounds + collapsed_shadow.offset).dilate(collapsed_shadow.spread_radius);
            let count = window.next_frame.scene.len();
            window.paint_drop_shadows(bounds, Default::default(), &[collapsed_shadow]);
            assert_eq!(window.next_frame.scene.len(), count);
            assert!(window.cover_bounds(shape_bounds).is_empty());

            window.paint_drop_shadows(bounds, Default::default(), &[shadow]);
            assert_eq!(window.next_frame.scene.len(), count + 1);
        });
    }

    #[gpui::test]
    fn test_collapsed_inset_shadow_hole_is_an_empty_point_on_the_pixel_grid(
        cx: &mut TestAppContext,
    ) {
        test_paint_at_scales(cx, |window| {
            let bounds = Bounds::new(point(px(30.25), px(40.25)), size(px(20.), px(20.)));
            for blur_radius in [px(0.), px(4.)] {
                for spread_radius in [px(10.), px(12.3), px(15.), px(30.)] {
                    let shadow = crate::BoxShadow::new(px(0.), px(0.), crate::red())
                        .blur_radius(blur_radius)
                        .spread_radius(spread_radius)
                        .inset();
                    window.next_frame.scene.clear();
                    window.paint_inset_shadows(bounds, Default::default(), &[shadow]);
                    let shadows = &window.next_frame.scene.shadows;
                    assert_eq!(shadows.len(), 1);
                    let hole = shadows[0].shape_bounds;
                    let message = format!(
                        "scale={}, blur={blur_radius:?}, spread={spread_radius:?}, hole={hole:?}",
                        window.scale_factor()
                    );
                    assert_eq!(hole.size, crate::Size::default(), "{message}");
                    assert_eq!(hole.origin.x.0.fract(), 0., "{message}");
                    assert_eq!(hole.origin.y.0.fract(), 0., "{message}");
                }
            }
        });
    }

    struct PaintTestView(Rc<dyn Fn(&mut Window)>);

    impl Render for PaintTestView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let paint = self.0.clone();
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    window.content_mask_stack.push(ContentMask {
                        bounds: Bounds::from_corners(
                            point(px(-1000.), px(-1000.)),
                            point(px(1000.), px(1000.)),
                        ),
                    });
                    paint(window);
                    window.content_mask_stack.pop();
                },
            )
            .size_full()
        }
    }

    fn test_paint_at_scales(cx: &mut TestAppContext, paint: impl Fn(&mut Window) + 'static) {
        let window = cx.add_window(move |_, _| PaintTestView(Rc::new(paint)));
        for scale in [1., 1.25, 1.5, 2., 3.] {
            cx.simulate_window_scale_factor_change(window.into(), scale);
            cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
                .unwrap();
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum LongPressResponse {
        PreventDefault,
        StopPropagation,
        None,
    }

    struct LongPressListener {
        phases: Rc<RefCell<Vec<TouchPhase>>>,
        response: LongPressResponse,
    }

    impl Render for LongPressListener {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let entity = cx.entity();
            let phases = self.phases.clone();
            let response = self.response;
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        phases.borrow_mut().push(event.phase);
                        match response {
                            LongPressResponse::PreventDefault => {
                                window.capture_long_press(&entity);
                                window.prevent_default();
                            }
                            LongPressResponse::StopPropagation => cx.stop_propagation(),
                            LongPressResponse::None => {}
                        }
                    });
                },
            )
        }
    }

    fn paint_test_underlines(window: &mut Window, paint: impl FnOnce(&mut Window)) -> &[Underline] {
        window.next_frame.scene.clear();
        paint(window);
        &window.next_frame.scene.underlines
    }

    fn assert_same_underline_geometry(actual: &Underline, expected: &Underline) {
        assert_eq!(actual.bounds, expected.bounds);
        assert_eq!(actual.thickness, expected.thickness);
        assert_eq!(actual.wavy, expected.wavy);
        assert_eq!(actual.color, expected.color);
        assert_eq!(actual.mark, expected.mark);
    }

    fn underline_device_columns(underlines: &[Underline]) -> Vec<i32> {
        underlines
            .iter()
            .flat_map(|underline| {
                let bounds = underline.bounds.intersect(&underline.content_mask.bounds);
                bounds.left().0 as i32..bounds.right().0 as i32
            })
            .collect()
    }

    actions!(window_test, [StandaloneModifierAction]);

    struct StandaloneModifierView {
        focus_handle: FocusHandle,
        action_count: usize,
    }

    impl Render for StandaloneModifierView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context("StandaloneModifier")
                .track_focus(&self.focus_handle)
                .on_action(cx.listener(|this, _: &StandaloneModifierAction, _, _| {
                    this.action_count += 1;
                }))
        }
    }

    #[gpui::test]
    fn test_action_availability_includes_global_listeners(cx: &mut TestAppContext) {
        actions!(window_test, [GlobalListenerAction]);

        let window = cx.add_window(|_, cx| StandaloneModifierView {
            focus_handle: cx.focus_handle(),
            action_count: 0,
        });
        window
            .update(cx, |view, window, cx| window.focus(&view.focus_handle, cx))
            .expect("window exists");
        cx.run_until_parked();

        let assert_available = |expected: bool, cx: &mut TestAppContext| {
            window
                .update(cx, |view, window, cx| {
                    assert_eq!(
                        window.is_action_available(&GlobalListenerAction, cx),
                        expected
                    );
                    assert_eq!(
                        window.is_action_available_in(
                            &GlobalListenerAction,
                            &view.focus_handle,
                            cx
                        ),
                        expected
                    );
                })
                .expect("window exists");
        };
        assert_available(false, cx);

        let handled = Rc::new(Cell::new(0));
        cx.update(|cx| {
            let handled = handled.clone();
            cx.on_action(move |_: &GlobalListenerAction, _| handled.set(handled.get() + 1));
        });
        assert_available(true, cx);

        let unrendered_handle = cx.update(|cx| cx.focus_handle());
        window
            .update(cx, |_, window, cx| {
                assert!(!window.is_action_available_in(
                    &GlobalListenerAction,
                    &unrendered_handle,
                    cx
                ));
            })
            .expect("window exists");

        window
            .update(cx, |_, window, cx| {
                window.dispatch_action(Box::new(GlobalListenerAction), cx)
            })
            .expect("window exists");
        cx.run_until_parked();
        assert_eq!(handled.get(), 1);
    }

    #[gpui::test]
    fn test_standalone_modifier_sequence_timeout_and_recovery(cx: &mut TestAppContext) {
        use crate::{KeyBinding, Modifiers};

        cx.update(|cx| {
            cx.bind_keys([KeyBinding::new(
                "shift shift",
                StandaloneModifierAction,
                Some("StandaloneModifier"),
            )]);
        });
        let (view, cx) = cx.add_window_view(|window, cx| {
            let focus_handle = cx.focus_handle();
            window.focus(&focus_handle, cx);
            StandaloneModifierView {
                focus_handle,
                action_count: 0,
            }
        });
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        cx.simulate_modifiers_change(shift);
        cx.simulate_modifiers_change(Modifiers::default());
        cx.update(|window, _| {
            assert_eq!(
                window.pending_input_keystrokes(),
                Some([Keystroke::parse("shift").expect("valid keystroke")].as_slice())
            );
        });
        cx.background_executor.advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(!window.has_pending_keystrokes());
            assert_eq!(view.read(cx).action_count, 0);
        });

        cx.simulate_modifiers_change(shift);
        cx.simulate_modifiers_change(Modifiers::default());
        cx.update(|window, cx| {
            assert!(window.has_pending_keystrokes());
            assert_eq!(view.read(cx).action_count, 0);
        });

        cx.simulate_modifiers_change(shift);
        cx.simulate_modifiers_change(Modifiers::default());
        cx.update(|window, cx| {
            assert!(!window.has_pending_keystrokes());
            assert_eq!(view.read(cx).action_count, 1);
        });
    }

    #[gpui::test]
    fn test_standalone_modifier_sequence_dispatches_before_timeout(cx: &mut TestAppContext) {
        use crate::{KeyBinding, Modifiers};

        cx.update(|cx| {
            cx.bind_keys([KeyBinding::new(
                "shift shift",
                StandaloneModifierAction,
                Some("StandaloneModifier"),
            )]);
        });
        let (view, cx) = cx.add_window_view(|window, cx| {
            let focus_handle = cx.focus_handle();
            window.focus(&focus_handle, cx);
            StandaloneModifierView {
                focus_handle,
                action_count: 0,
            }
        });
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        cx.simulate_modifiers_change(shift);
        cx.simulate_modifiers_change(Modifiers::default());
        cx.background_executor
            .advance_clock(Duration::from_millis(500));
        cx.update(|window, cx| {
            assert!(window.has_pending_keystrokes());
            assert_eq!(view.read(cx).action_count, 0);
        });
        cx.simulate_modifiers_change(shift);
        cx.simulate_modifiers_change(Modifiers::default());
        cx.update(|window, cx| {
            assert!(!window.has_pending_keystrokes());
            assert_eq!(view.read(cx).action_count, 1);
        });
        cx.background_executor.advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(!window.has_pending_keystrokes());
            assert_eq!(view.read(cx).action_count, 1);
        });
    }

    fn dispatch_touch<T: 'static>(
        window: crate::WindowHandle<T>,
        cx: &mut TestAppContext,
        id: TouchId,
        phase: TouchPhase,
        x: f32,
    ) {
        window
            .update(cx, |_, window, cx| {
                window.dispatch_event(
                    TouchEvent {
                        id,
                        phase,
                        position: point(px(x), px(0.)),
                        predicted_position: None,
                        force: None,
                    }
                    .to_platform_input(),
                    cx,
                );
            })
            .unwrap();
    }

    #[gpui::test]
    fn cached_view_follows_inherited_opacity(cx: &mut TestAppContext) {
        struct Child {
            renders: usize,
        }

        impl Render for Child {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                self.renders += 1;
                div().size_full().bg(crate::rgb(0xff0000))
            }
        }

        struct Root {
            opacity: f32,
            width: Pixels,
            child: crate::Entity<Child>,
        }

        impl Render for Root {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
                    .w(self.width)
                    .h(px(200.))
                    .opacity(self.opacity)
                    .hover(|style| style.opacity(1.))
                    .child(
                        self.child
                            .clone()
                            .cached(crate::StyleRefinement::default().size(px(100.))),
                    )
            }
        }

        /// Updates the root, draws until no more frames are requested, and returns the
        /// child's painted alpha and how many times it has rendered.
        fn update_and_draw(
            window: crate::WindowHandle<Root>,
            child: &crate::Entity<Child>,
            cx: &mut TestAppContext,
            update: impl FnOnce(&mut Root, &mut Window, &mut Context<Root>),
        ) -> (f32, usize) {
            window
                .update(cx, |root, window, cx| {
                    update(root, window, cx);
                    cx.notify();
                })
                .expect("update root");
            for _ in 0..3 {
                let (alpha, renders, requested_frames) = cx
                    .update_window(window.into(), |_, window, cx| {
                        window.draw(cx).clear(cx);
                        let quads = &window.rendered_frame.scene.quads;
                        assert_eq!(quads.len(), 1);
                        let alpha = quads.first().expect("child quad").background.solid.a;
                        (
                            alpha,
                            child.read(cx).renders,
                            window.simulate_next_frame(cx),
                        )
                    })
                    .expect("draw window");
                if requested_frames == 0 {
                    return (alpha, renders);
                }
            }
            panic!("cached child kept requesting frames");
        }

        let child = cx.new(|_| Child { renders: 0 });
        let window = cx.add_window(|_, _| Root {
            opacity: 1.,
            width: px(200.),
            child: child.clone(),
        });
        let outside = point(px(500.), px(500.));
        let inside = point(px(50.), px(50.));
        let beside = point(px(250.), px(50.));

        // Changing the wrapper's opacity redraws the child; unchanged opacity reuses it.
        let move_outside = |_: &mut Root, window: &mut Window, cx: &mut Context<Root>| {
            window.simulate_mouse_move(outside, cx)
        };
        assert_eq!(update_and_draw(window, &child, cx, move_outside), (1., 1));
        assert_eq!(update_and_draw(window, &child, cx, |_, _, _| {}), (1., 1));
        let fade = |root: &mut Root, _: &mut Window, _: &mut Context<Root>| root.opacity = 0.5;
        assert_eq!(update_and_draw(window, &child, cx, fade), (0.5, 2));
        assert_eq!(update_and_draw(window, &child, cx, |_, _, _| {}), (0.5, 2));

        // Hover opacity applies when the mouse enters and leaves.
        let move_inside = |_: &mut Root, window: &mut Window, cx: &mut Context<Root>| {
            window.simulate_mouse_move(inside, cx)
        };
        assert_eq!(update_and_draw(window, &child, cx, move_inside).0, 1.);
        let move_beside = |_: &mut Root, window: &mut Window, cx: &mut Context<Root>| {
            window.simulate_mouse_move(beside, cx)
        };
        assert_eq!(update_and_draw(window, &child, cx, move_beside).0, 0.5);

        // Widening the wrapper puts it under a still mouse, so only paint's hit test sees
        // the hover.
        let widen = |root: &mut Root, _: &mut Window, _: &mut Context<Root>| root.width = px(300.);
        assert_eq!(update_and_draw(window, &child, cx, widen).0, 1.);
    }

    #[gpui::test]
    fn test_drag_cursor_applies_before_next_paint(cx: &mut TestAppContext) {
        struct ResizeHandle;

        impl Render for ResizeHandle {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().size_full().cursor_text().child(
                    div()
                        .id("resize-handle")
                        .w(px(4.))
                        .h_full()
                        .cursor_col_resize()
                        .on_drag((), |_, _, _, cx| cx.new(|_| Empty)),
                )
            }
        }

        let window = cx.add_window(|_, _| ResizeHandle);
        let handle_position = point(px(1.), px(10.));
        let drag_position = point(px(20.), px(10.));
        let cursor_observer = cx.clone();

        let update_result = cx.update_window(window.into(), |_, window, cx| {
            window.hovered.set(true);
            window.active.set(true);
            window.draw(cx).clear(cx);
            window.dispatch_event(
                MouseMoveEvent {
                    position: handle_position,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            window.dispatch_event(
                MouseDownEvent {
                    position: handle_position,
                    button: MouseButton::Left,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            window.dispatch_event(
                MouseMoveEvent {
                    position: drag_position,
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            assert!(cx.has_active_drag());
            // Asserted here because leaving this update flushes effects, which paints a frame.
            assert_eq!(
                cursor_observer.test_platform().cursor_style(),
                CursorStyle::ResizeColumn
            );

            window.draw(cx).clear(cx);
            window.dispatch_event(
                MouseUpEvent {
                    position: drag_position,
                    button: MouseButton::Left,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            window.draw(cx).clear(cx);
        });
        assert!(
            update_result.is_ok(),
            "failed to run drag: {update_result:?}"
        );
        assert_eq!(
            cursor_observer.test_platform().cursor_style(),
            CursorStyle::IBeam
        );
    }

    #[gpui::test]
    fn test_large_animated_image_evicts_inactive_frames(cx: &mut TestAppContext) {
        let animation = make_test_render_image(3, 16, 16);
        let animation_id = animation.id;
        let active_frame = Rc::new(Cell::new(0usize));

        let (view, cx) = cx.add_window_view(|window, _| {
            window.set_max_inactive_image_atlas_bytes(2048);
            AtlasTestView {
                image: Some(animation.clone()),
                frame_index: active_frame.clone(),
                cached_child: None,
            }
        });

        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 0)));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 1)));

        active_frame.set(1);
        view.update(cx, |_, cx| cx.notify());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 0)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 1)));

        active_frame.set(2);
        view.update(cx, |_, cx| cx.notify());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 0)));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 1)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 2)));
    }

    #[gpui::test]
    fn test_small_animated_image_retains_frames_within_budget(cx: &mut TestAppContext) {
        let animation = make_test_render_image(3, 4, 4);
        let animation_id = animation.id;
        let active_frame = Rc::new(Cell::new(0usize));

        let (view, cx) = cx.add_window_view(|window, _| {
            window.set_max_inactive_image_atlas_bytes(4096);
            AtlasTestView {
                image: Some(animation.clone()),
                frame_index: active_frame.clone(),
                cached_child: None,
            }
        });

        for frame_index in 0..3 {
            active_frame.set(frame_index);
            view.update(cx, |_, cx| cx.notify());
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }

        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 0)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 1)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(animation_id, 2)));
    }

    #[gpui::test]
    fn test_inactive_static_images_evict_lru_above_budget(cx: &mut TestAppContext) {
        let image_a = make_test_render_image(1, 16, 16);
        let image_b = make_test_render_image(1, 16, 16);
        let image_c = make_test_render_image(1, 16, 16);
        let frame_index = Rc::new(Cell::new(0usize));

        let (view, cx) = cx.add_window_view(|window, _| {
            window.set_max_inactive_image_atlas_bytes(1024);
            AtlasTestView {
                image: Some(image_a.clone()),
                frame_index: frame_index.clone(),
                cached_child: None,
            }
        });

        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_a.id, 0)));

        view.update(cx, |view, cx| {
            view.image = Some(image_b.clone());
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_a.id, 0)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_b.id, 0)));

        view.update(cx, |view, cx| {
            view.image = Some(image_c.clone());
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(image_a.id, 0)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_b.id, 0)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_c.id, 0)));
    }

    #[gpui::test]
    fn test_dropping_last_render_image_arc_reaps_atlas_entry(cx: &mut TestAppContext) {
        let image = make_test_render_image(1, 8, 8);
        let image_id = image.id;
        let frame_index = Rc::new(Cell::new(0usize));

        let (view, cx) = cx.add_window_view(|_, _| AtlasTestView {
            image: Some(image.clone()),
            frame_index: frame_index.clone(),
            cached_child: None,
        });

        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        view.update(cx, |view, cx| {
            view.image = None;
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        drop(image);
        cx.update(|_, _| {});
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));
    }

    /// A picture's next frame takes its place on show with the view that draws it not drawn again, and stays there as a
    /// frame is copied from the last; the one before leaves the atlas as it is dropped.
    #[gpui::test]
    fn a_picture_s_next_frame_takes_its_place_with_nothing_drawn_again(cx: &mut TestAppContext) {
        let [first, second, larger] = [(8, 8), (8, 8), (9, 8)]
            .map(|(width, height)| make_test_render_image(1, width, height));
        let renders = Rc::new(Cell::new(0usize));
        let (view, cx) = cx.add_window_view(|_, cx| AtlasTestView {
            image: None,
            frame_index: Rc::default(),
            cached_child: Some(cx.new(|_| CachedImageChild {
                image: Some(first.clone()),
                render_count: renders.clone(),
            })),
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let drawn = |window: &Window| -> Vec<crate::AtlasTile> {
            let sprites = window.rendered_frame.scene.polychrome_sprites.iter();
            sprites.map(|sprite| sprite.tile).collect()
        };
        let before = cx.update(|window, _| drawn(window));

        assert!(!cx.update(|window, _| window.swap_image(&first, &larger)));
        assert!(!cx.update(|window, _| window.swap_image(&second, &first)));
        assert_eq!(cx.update(|window, _| drawn(window)), before);

        assert!(cx.update(|window, _| window.swap_image(&first, &second)));
        let after = cx.update(|window, _| drawn(window));
        assert_eq!(after.len(), before.len());
        assert_ne!(after, before);
        assert!(cx.update(|window, _| window.needs_present.get()));
        cx.update(|window, cx| cx.drop_image(first.clone(), Some(window)));
        assert!(!cx.update(|window, _| window.has_image_atlas_entry(&first)));
        assert_eq!(renders.get(), 1);

        // The view it is in is drawn again, and its part copied from the last frame.
        assert!(!cx.update(|window, cx| {
            view.update(cx, |_, cx| cx.notify());
            window.swap_image(&second, &first)
        }));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(renders.get(), 1);
        assert_eq!(cx.update(|window, _| drawn(window)), after);
        assert!(cx.update(|window, _| window.has_image_atlas_entry(&second)));
    }

    #[gpui::test]
    fn test_app_drop_image_with_none_reaches_current_window_and_respects_cached_paint(
        cx: &mut TestAppContext,
    ) {
        let image = make_test_render_image(1, 8, 8);
        let image_id = image.id;
        let frame_index = Rc::new(Cell::new(0usize));
        let child_render_count = Rc::new(Cell::new(0usize));

        let (view, cx) = cx.add_window_view(|_, cx| {
            let cached_child = cx.new(|_| CachedImageChild {
                image: Some(image.clone()),
                render_count: child_render_count.clone(),
            });
            AtlasTestView {
                image: None,
                frame_index: frame_index.clone(),
                cached_child: Some(cached_child),
            }
        });

        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(child_render_count.get(), 1);
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        cx.update(|_, cx| cx.drop_image(image.clone(), None));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        view.update(cx, |_, cx| cx.notify());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(child_render_count.get(), 1);
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        view.update(cx, |view, cx| {
            view.cached_child = None;
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(!cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));
        drop(image);
    }

    #[gpui::test]
    fn test_scale_factor_change_evicts_stale_glyphs_and_svgs(cx: &mut TestAppContext) {
        let image = make_test_render_image(1, 8, 8);
        let image_id = image.id;
        let frame_index = Rc::new(Cell::new(0usize));

        let (_view, cx) = cx.add_window_view(|_, _| AtlasTestView {
            image: Some(image.clone()),
            frame_index: frame_index.clone(),
            cached_child: None,
        });

        let initial_scale = cx.update(|window, _| window.scale_factor());
        let stale_glyph = AtlasKey::Glyph(RenderGlyphParams {
            font_id: FontId(0),
            glyph_id: GlyphId(1),
            font_size: px(14.),
            subpixel_variant: Point::default(),
            scale_factor: initial_scale,
            is_emoji: false,
            subpixel_rendering: false,
            dilation: 0,
        });
        let stale_svg = AtlasKey::Svg(RenderSvgParams {
            path: SharedString::from("icons/test.svg"),
            size: size(DevicePixels(32), DevicePixels(32)),
        });

        cx.update(|window, cx| {
            window
                .sprite_atlas
                .get_or_insert_with(stale_glyph.clone(), &mut || {
                    Ok(Some((
                        size(DevicePixels(8), DevicePixels(8)),
                        Cow::Owned(vec![255; 64]),
                    )))
                })
                .unwrap();
            window
                .sprite_atlas
                .get_or_insert_with(stale_svg.clone(), &mut || {
                    Ok(Some((
                        size(DevicePixels(32), DevicePixels(32)),
                        Cow::Owned(vec![255; 32 * 32]),
                    )))
                })
                .unwrap();
            window.draw(cx).clear(cx);
        });

        assert!(cx.update(|window, _| window.has_atlas_key(&stale_glyph)));
        assert!(cx.update(|window, _| window.has_atlas_key(&stale_svg)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));

        cx.update(|window, cx| {
            window.set_scale_factor(initial_scale + 1.0);
            window.draw(cx).clear(cx);
        });

        assert!(!cx.update(|window, _| window.has_atlas_key(&stale_glyph)));
        assert!(!cx.update(|window, _| window.has_atlas_key(&stale_svg)));
        assert!(cx.update(|window, _| window.has_image_frame_atlas_entry(image_id, 0)));
    }

    #[test]
    fn test_inactive_budget_accounts_for_retained_texture_bytes() {
        const TEXTURE_BYTES: usize = 4 * 1024 * 1024;
        let atlas = FixedTextureBytesAtlas::new(TEXTURE_BYTES);
        let mut cache = super::WindowImageAtlasCache::new(TEXTURE_BYTES);

        let image_a = make_test_render_image(1, 8, 8);
        let image_b = make_test_render_image(1, 8, 8);
        let params_a = crate::RenderImageParams {
            image_id: image_a.id,
            frame_index: 0,
        };
        let params_b = crate::RenderImageParams {
            image_id: image_b.id,
            frame_index: 0,
        };

        let tile_a = atlas
            .insert_image_on_texture(params_a, 0)
            .expect("tile a inserted");
        cache.record_painted(&image_a, 0, tile_a.texture_id, 8 * 8 * 4);
        cache.finish_frame(&atlas, &[params_a]);

        let tile_b = atlas
            .insert_image_on_texture(params_b, 1)
            .expect("tile b inserted");
        cache.record_painted(&image_b, 0, tile_b.texture_id, 8 * 8 * 4);
        cache.finish_frame(&atlas, &[params_b]);

        assert!(atlas.contains(&AtlasKey::from(params_a)));
        assert!(atlas.contains(&AtlasKey::from(params_b)));

        cache.finish_frame(&atlas, &[]);

        assert!(!atlas.contains(&AtlasKey::from(params_a)));
        assert!(atlas.contains(&AtlasKey::from(params_b)));
    }

    struct FixedTextureBytesAtlas {
        texture_bytes: usize,
        keys: parking_lot::Mutex<super::FxHashMap<AtlasKey, crate::AtlasTile>>,
    }

    impl FixedTextureBytesAtlas {
        fn new(texture_bytes: usize) -> Self {
            Self {
                texture_bytes,
                keys: parking_lot::Mutex::new(super::FxHashMap::default()),
            }
        }

        fn insert_image_on_texture(
            &self,
            params: crate::RenderImageParams,
            texture_index: u32,
        ) -> Option<crate::AtlasTile> {
            let tile = crate::AtlasTile {
                texture_id: crate::AtlasTextureId {
                    index: texture_index,
                    kind: crate::AtlasTextureKind::Polychrome,
                },
                tile_id: crate::TileId(texture_index + 1),
                padding: 0,
                bounds: Bounds {
                    origin: Point::default(),
                    size: size(DevicePixels(8), DevicePixels(8)),
                },
            };
            self.keys.lock().insert(AtlasKey::from(params), tile);
            Some(tile)
        }
    }

    impl crate::PlatformAtlas for FixedTextureBytesAtlas {
        fn get_or_insert_with<'a>(
            &self,
            key: AtlasKey,
            _build: &mut dyn FnMut() -> anyhow::Result<
                Option<(crate::Size<DevicePixels>, Cow<'a, [u8]>)>,
            >,
        ) -> anyhow::Result<Option<crate::AtlasTile>> {
            Ok(self.keys.lock().get(&key).copied())
        }

        fn remove(&self, key: &AtlasKey) {
            self.keys.lock().remove(key);
        }

        fn remove_where(&self, predicate: &mut dyn FnMut(&AtlasKey) -> bool) {
            self.keys.lock().retain(|key, _| !predicate(key));
        }

        fn texture_bytes(&self, texture_id: crate::AtlasTextureId) -> usize {
            let has_tile = self
                .keys
                .lock()
                .values()
                .any(|tile| tile.texture_id == texture_id);
            if has_tile { self.texture_bytes } else { 0 }
        }

        fn take_glyphs_invalidated(&self) -> bool {
            false
        }

        fn contains(&self, key: &AtlasKey) -> bool {
            self.keys.lock().contains_key(key)
        }
    }

    struct AtlasTestView {
        image: Option<Arc<RenderImage>>,
        frame_index: Rc<Cell<usize>>,
        cached_child: Option<Entity<CachedImageChild>>,
    }

    impl Render for AtlasTestView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let image = self.image.clone();
            let frame_index = self.frame_index.get();
            div()
                .size(px(64.))
                .when_some(image, |element, image| {
                    element.child(
                        crate::canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                window
                                    .paint_image(
                                        bounds,
                                        bounds,
                                        Corners::default(),
                                        image,
                                        frame_index,
                                        false,
                                    )
                                    .unwrap();
                            },
                        )
                        .size(px(64.)),
                    )
                })
                .when_some(self.cached_child.clone(), |element, child| {
                    element.child(child.cached(crate::StyleRefinement::default().size(px(32.))))
                })
        }
    }

    struct CachedImageChild {
        image: Option<Arc<RenderImage>>,
        render_count: Rc<Cell<usize>>,
    }

    impl Render for CachedImageChild {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            self.render_count.set(self.render_count.get() + 1);
            let image = self.image.clone();
            div().size(px(32.)).when_some(image, |element, image| {
                element.child(
                    crate::canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            window
                                .paint_image(bounds, bounds, Corners::default(), image, 0, false)
                                .unwrap();
                        },
                    )
                    .size(px(32.)),
                )
            })
        }
    }

    fn make_test_render_image(frame_count: usize, width: u32, height: u32) -> Arc<RenderImage> {
        let frames = (0..frame_count)
            .map(|_| image::Frame::new(image::RgbaImage::new(width, height)))
            .collect::<SmallVec<[image::Frame; 1]>>();
        Arc::new(RenderImage::new(frames))
    }
}

#[cfg(all(test, any(feature = "inspector", debug_assertions)))]
mod inspector_tests {
    use super::*;
    use crate::{
        DivInspectorState, InspectorElementId, MouseDownEvent, StyleRefinement, TestAppContext, div,
    };

    #[gpui::test]
    fn inspector_only_tracks_its_open_window(cx: &mut TestAppContext) {
        let windows = [
            cx.add_window(|_, cx| InspectorTestRoot {
                child: cx.new(|_| InspectorTestView::default()),
            }),
            cx.add_window(|_, cx| InspectorTestRoot {
                child: cx.new(|_| InspectorTestView::default()),
            }),
        ];
        for window in windows {
            assert_closed_inspector(window.into(), cx);
        }
        for _ in 0..2 {
            cx.update_window(windows[0].into(), |root, window, cx| {
                let root = root.downcast::<InspectorTestRoot>().expect("test root");
                let child_widths = root.read(cx).child.read(cx).child_widths.clone();
                window.toggle_inspector(cx);
                window.draw(cx).clear(cx);
                assert_eq!(child_widths.borrow().as_slice(), &[px(10.); 3]);
                let path = window
                    .rendered_frame
                    .next_inspector_instance_ids
                    .iter()
                    .find_map(|(path, count)| (*count == 3).then(|| path.clone()))
                    .expect("anonymous siblings share an inspector path");
                let selected_id = InspectorElementId {
                    path,
                    instance_id: 1,
                };
                let position = window
                    .rendered_frame
                    .hitboxes
                    .iter()
                    .find(|hitbox| {
                        window.rendered_frame.inspector_hitboxes.get(&hitbox.id)
                            == Some(&selected_id)
                    })
                    .expect("middle sibling is pickable")
                    .bounds
                    .center();
                window.simulate_mouse_move(position, cx);
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        position,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }),
                    cx,
                );
                assert!(!window.is_inspector_picking(cx));
                assert_eq!(
                    window
                        .inspector
                        .as_ref()
                        .expect("open inspector")
                        .read(cx)
                        .active_element_id(),
                    Some(&selected_id)
                );
                window.draw(cx).clear(cx);
                window.with_inspector_state::<DivInspectorState, _>(
                    Some(&selected_id),
                    cx,
                    |state, _| {
                        let state = state.as_mut().expect("selected div has style state");
                        assert_eq!(
                            state.base_style.size.width,
                            Some(crate::Length::from(px(10.)))
                        );
                        state.base_style.size.width = Some(crate::Length::from(px(25.)));
                    },
                );
                window.refresh();
                window.draw(cx).clear(cx);
                assert_eq!(
                    child_widths.borrow().as_slice(),
                    &[px(10.), px(25.), px(10.)]
                );
            })
            .expect("pick and edit a cached child");
            assert_closed_inspector(windows[1].into(), cx);
            windows[0]
                .update(cx, |_, window, cx| window.toggle_inspector(cx))
                .expect("close inspector");
            assert_closed_inspector(windows[0].into(), cx);
        }
    }

    struct InspectorTestRoot {
        child: Entity<InspectorTestView>,
    }

    impl Render for InspectorTestRoot {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            self.child
                .clone()
                .cached(StyleRefinement::default().size(px(100.)))
        }
    }

    #[derive(Default)]
    struct InspectorTestView {
        child_widths: Rc<RefCell<Vec<Pixels>>>,
    }

    impl Render for InspectorTestView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let child_widths = self.child_widths.clone();
            div()
                .on_children_prepainted(move |bounds, _, _| {
                    *child_widths.borrow_mut() =
                        bounds.iter().map(|bounds| bounds.size.width).collect();
                })
                .with_dynamic_prepaint_order(|_, _| SmallVec::from_iter([2, 0, 1]))
                .id("inspector-root")
                .flex()
                .children((0..3).map(|_| div().size(px(10.)).flex_shrink_0()))
        }
    }

    fn assert_closed_inspector(window: AnyWindowHandle, cx: &mut TestAppContext) {
        cx.update_window(window, |root, window, cx| {
            window.draw(cx).clear(cx);
            window.draw(cx).clear(cx);
            let root = root.downcast::<InspectorTestRoot>().expect("test root");
            assert_eq!(
                root.read(cx)
                    .child
                    .read(cx)
                    .child_widths
                    .borrow()
                    .as_slice(),
                &[px(10.); 3]
            );
            for frame in [&window.rendered_frame, &window.next_frame] {
                assert_eq!(frame.next_inspector_instance_ids.capacity(), 0);
                assert_eq!(frame.inspector_hitboxes.capacity(), 0);
            }
        })
        .expect("closed inspector has no bookkeeping and no style overrides");
    }
}
