//! Accessibility support, provided by [AccessKit][accesskit].
//!
//! For a guide to making your app accessible, see the
//! [Accessibility chapter](https://gpui.rs/docs/app/accessibility/) of the GPUI
//! documentation.
//!
//! ## Architecture
//!
//! ```text
//!                              ┌────────────────────────────────┐   ┌─────────────────────┐
//!                           ┌─▶│ AccessKit Adapter (MacOS)      │◀─▶│ MacOS System APIs   │
//!                           │  └────────────────────────────────┘   └─────────────────────┘
//!                           │
//! ┌──────┐   ┌───────────┐  │  ┌────────────────────────────────┐   ┌─────────────────────┐
//! │ GPUI │◀─▶│ AccessKit │◀─┼─▶│ AccessKit Adapter (Windows)    │◀─▶│ Windows System APIs │
//! └──────┘   └───────────┘  │  └────────────────────────────────┘   └─────────────────────┘
//!                           │
//!                           │  ┌────────────────────────────────┐   ┌─────────────────────┐
//!                           └─▶│ AccessKit Adapter (Linux)      │◀─▶│ dbus                │
//!                              └────────────────────────────────┘   └─────────────────────┘
//! ```
//!
//! In order for GPUI apps to be usable for people using assistive technology,
//! we must do a few things:
//! - Inform the system when the UI changes meaningfully. This includes:
//!   - Reporting new/removed/changed UI elements
//!   - *Not* reporting irrelevant UI changes, e.g. an invisible `div()` being
//!     added.
//!   - Reporting the appearance and capabilities of each UI element. For example:
//!     - What does this piece of text say?
//!     - How far along is this progress bar?
//!     - Can this node be focused?
//!     - Can this node have a value directly assigned? (e.g. a slider)
//! - Allowing the system to interact with the UI by dispatching actions to
//!   nodes. Note that AccessKit has its own [`Action`] type, which is not the
//!   [`crate::Action`] trait.
//! - Activate and deactivate accessibility features when requested by the
//!   system.
//!
//! Activating and deactivating at the right time is trivial, so I won't go into
//! detail here. The other two are almost orthogonal in implementation.
//!
//! The state for both lives in the [`A11y`] struct in this module.
//!
//! ### Reporting UI changes
//!
//! Every frame, we build a [`TreeUpdate`] and send it to the platform-specific
//! adapter. A [`TreeUpdate`] is a representation of a subset of the UI tree.
//! When the adapter receives the update, it diffs it against the previous
//! update, and calls platform-specific APIs to inform screen readers about the
//! changes. Nodes may have been created, destroyed, or updated.
//!
//! Each node has an ID, and this ID *should* be stable across frames. If a
//! node's ID changes, then, from AccessKit's point of view, it is a different
//! node.
//!
//! We derive the node ID from the [`GlobalElementId`] in
//! [`GlobalElementId::accesskit_node_id`]. Nodes without [`GlobalElementId`]s
//! cannot produce an AccessKit [`NodeId`], and so are not included in the
//! accessibility tree. We try to warn when using accessibility APIs on
//! [`div()`] without setting an ID.
//!
//! This all happens in [`Drawable::prepaint`]. The [`A11y`] struct maintains a
//! stack of nodes during prepainting, which we can use to calculate the
//! [`NodeId`]s, and record parent-child relationships. Once all [`Element`]s in
//! a frame have been prepainted, we send the resulting [`TreeUpdate`] object to
//! the adapter and the screen reader can announce the changes.
//!
//! #### Synthetic children
//!
//! Additionally, some nodes can register "synthetic children" using
//! [`Element::a11y_synthetic_children`]. Normally, one accesskit node is pushed
//! for every [`Element`] with a role and id. However, sometimes a single
//! element may want to produce many accesskit nodes. These extra nodes are
//! referred to as "synthetic children" of the element providing a non-default
//! [`Element::a11y_synthetic_children`] implementation.
//!
//! The user is provided a builder-style API using [`A11ySubtreeBuilder`], which
//! allows them to create push nodes that are children of the current node, as
//! well as modify the current node itself.
//!
//! GPUI calls this callback *after* prepainting (and just before popping the
//! corresponding element), since this step may need prepaint information to be
//! available. In the future, we may want to add prepaint information more
//! generally to [`Element::write_a11y_info`], but for now that's not necessary.
//!
//! ### Responding to actions
//!
//! On adapter creation, we provide a callback to the adapter, which can be used
//! to dispatch actions. This callback forwards to [`A11y::action_listeners`], a
//! mapping from [`NodeId`]s to action handlers (basically just `Box<dyn
//! Fn()>`).
//!
//! This is populated in:
//! - [`Window::on_a11y_action`], which is called by:
//! - [`Interactivity::paint`], which is called by:
//! - [`StatefulInteractiveElement::on_a11y_action`], which is a public-facing API
//!
//! These are cleared at the start of a frame, and re-populated during painting.
//!
//! [`NodeId`]: accesskit::NodeId

use crate::*;

pub(crate) mod debug;

use crate::{App, Bounds, FocusId, Pixels, SharedString, Window};
use accesskit::{Action, NodeId, Role, TreeUpdate};
use gpui_util::collections::{FxHashMap, FxHashSet};
use smallvec::SmallVec;
use std::hash::{Hash, Hasher};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// The fixed AccessKit node ID used for the root of every window's a11y tree.
pub(crate) const ROOT_NODE_ID: NodeId = NodeId(0);

/// A listener for an accessibility action on a specific node.
pub(crate) type A11yActionListener =
    Box<dyn FnMut(Option<&accesskit::ActionData>, &mut Window, &mut App) + 'static>;

/// Per-window accessibility state.
///
/// Manages the AccessKit tree that is built each frame and the mappings
/// needed to dispatch incoming action requests back to the right elements.
pub(crate) struct A11y {
    /// Whether accessibility has been [forcibly disabled] for this window.
    ///
    /// [forcibly disabled]: crate::Application::new_inaccessible
    force_disabled: bool,
    /// Whether a11y features have been requested by the system.
    ///
    /// Updated by AccessKit using callbacks provided to the adapter. Can change
    /// halfway through a frame.
    active_flag: Arc<AtomicBool>,
    /// Whether a11y features are active for *this specific frame*.
    ///
    /// At the start of each frame, we load [`Self::active_flag`] (using
    /// [`Self::sync_active_flag`]) and use this to determine whether we
    /// should construct a [`TreeUpdate`] for this frame. It's important that
    /// this value is stable within a frame, because the builder API exposed by
    /// this type maintains a stack of nodes and each must be pushed and popped
    /// exactly once.
    ///
    /// At the end of the frame, we re-call [`Self::sync_active_flag`] to
    /// determine whether we should actually send the finished [`TreeUpdate`].
    active_this_frame: bool,
    /// Whether what reads the tree reads the whole page ([`crate::A11yReader::whole`]).
    whole: bool,
    /// Whether a test reads it, which is told of the whole for good.
    tested: bool,
    /// Whether who reads it is asked after ([`crate::Window::follow_a11y_reader`]).
    pub(crate) followed: bool,
    /// Whether the last frame was read, and its tree sent: what [`Self::replay`] takes from.
    was_sent: bool,
    pub(crate) nodes: A11yNodeBuilder,
    pub(crate) focus_ids: FxHashMap<NodeId, FocusId>,
    /// What each of those is, which says how it is pressed.
    pub(crate) focus_roles: FxHashMap<NodeId, Role>,
    pub(crate) node_bounds: FxHashMap<NodeId, Bounds<Pixels>>,
    pub(crate) action_listeners: FxHashMap<NodeId, Vec<(Action, A11yActionListener)>>,
    /// The last frame's, for what is drawn from it.
    last_action_listeners: FxHashMap<NodeId, Vec<(Action, A11yActionListener)>>,
    /// The nodes that were given listeners this frame, in the order they were, and the last frame's.
    actions: Vec<NodeId>,
    last_actions: Vec<NodeId>,
    /// The window's title, used to label the root node so assistive
    /// technology can tell windows apart.
    window_title: Option<SharedString>,
    /// The focus id we most recently reported as having no accessibility node,
    /// used to log at most once per focus change rather than every frame.
    last_focus_without_node: Option<FocusId>,
    /// Retains the last tree update (and, in debug builds, per-node provenance)
    /// so it can be dumped via [`crate::Window::debug_a11y_tree_json`].
    debug: debug::A11yDebug,
    /// The nodes the platform has, and what each holds, as AccessKit keeps them.
    #[cfg(test)]
    platform: FxHashMap<NodeId, Vec<NodeId>>,
    /// Maps a view's [`EntityId`] to its `Render` type name
    #[cfg(debug_assertions)]
    pub(crate) view_type_names: FxHashMap<EntityId, &'static str>,
}

/// How long nothing asks for the tree of a page not read whole before it is let go of, as Chromium lets go of its own.
const FORGOTTEN: std::time::Duration = std::time::Duration::from_secs(30);

impl A11y {
    pub(crate) fn new(
        active_flag: Arc<AtomicBool>,
        force_disabled: bool,
        window_title: Option<SharedString>,
    ) -> Self {
        Self {
            force_disabled,
            active_flag,
            active_this_frame: false,
            whole: true,
            tested: false,
            followed: false,
            was_sent: false,
            nodes: A11yNodeBuilder::new(),
            focus_ids: FxHashMap::default(),
            focus_roles: FxHashMap::default(),
            node_bounds: FxHashMap::default(),
            action_listeners: FxHashMap::default(),
            last_action_listeners: FxHashMap::default(),
            actions: Vec::new(),
            last_actions: Vec::new(),
            window_title,
            last_focus_without_node: None,
            debug: debug::A11yDebug::default(),
            #[cfg(test)]
            platform: FxHashMap::default(),
            #[cfg(debug_assertions)]
            view_type_names: FxHashMap::default(),
        }
    }

    /// Logs (once per focus change) that the focused element is not exposed to
    /// assistive technology because it has no accessibility node. When this
    /// happens, screen readers fall back to announcing the whole window instead
    /// of the focused element. The fix is to give the element both an
    /// `.id(...)` and a `.role(...)`.
    pub(crate) fn note_focus_without_node(&mut self, focus_id: FocusId, reason: &str) {
        if self.last_focus_without_node != Some(focus_id) {
            self.last_focus_without_node = Some(focus_id);
            log::info!(
                "a11y: focused element ({focus_id:?}) has no accessibility node \
                 ({reason}); assistive technology will announce the whole window \
                 instead. Give it both an `.id(...)` and a `.role(...)` to expose it."
            );
        }
    }

    pub(crate) fn set_window_title(&mut self, title: impl Into<SharedString>) {
        self.window_title = Some(title.into());
    }

    /// Ensures that [`Self::is_active`] returns up to date information.
    ///
    /// See the docs for [`Self::active_flag`] and [`Self::active_this_frame`]
    /// for more commentary.
    pub(crate) fn sync_active_flag(&mut self) {
        self.active_this_frame = self.is_enabled() && self.active_flag.load(Ordering::SeqCst);
    }

    /// Whether this frame's tree has to be read whole: nothing the last frame's tree said can stand for a part of it.
    pub(crate) fn starts_over(&self) -> bool {
        self.active_this_frame && !self.was_sent
    }

    /// Whether the frame's tree, read, was sent. One that says more than what each node is in, what a dialog covers or
    /// which option a field is on, can't stand for a part of the next: the platform hasn't what was left out.
    pub(crate) fn sent(&mut self, sent: bool) {
        self.was_sent = sent && !self.nodes.says_of_all();
    }

    /// Whether the frame's tree can't be made of what was read, as some of it is the last frame's and what is said of all
    /// of it reaches only what was drawn anew: it is drawn whole in its place.
    pub(crate) fn needs_the_whole(&self) -> bool {
        self.nodes.has_replayed && self.nodes.says_of_all()
    }

    /// Has the nodes logged in `range` of the last frame in this one's tree, where they are now: the platform has them, so
    /// they aren't sent again.
    /// `focused` is where the focus is now, and `by` how far what they are of went from where it was drawn: the platform
    /// is told as it is drawn there, once it rests.
    pub(crate) fn replay(
        &mut self,
        range: std::ops::Range<usize>,
        focused: Option<FocusId>,
        by: Point<Pixels>,
    ) {
        for at in range {
            let logged = self.nodes.last_log[at];
            match logged {
                Logged::Push(id, bounds) => {
                    let bounds = bounds + by;
                    self.node_bounds.insert(id, bounds);
                    self.nodes.replay_push(id, bounds);
                }
                Logged::Leaf(id) => self.nodes.replay_leaf(id),
                Logged::Part(id, view) => self.nodes.replay_part(id, view),
                Logged::Pop => self.nodes.replay_pop(),
                Logged::Focusable(id, focus, role) => {
                    self.set_focusable_as(id, focus, role);
                    if focused == Some(focus) && self.nodes.has_node(id) {
                        self.nodes.set_focus(id);
                    }
                }
                // Said again as the part of the tree that takes the focus is, wherever it is now.
                Logged::Focus(_) => {}
                Logged::ActiveDescendant(id) => self.nodes.set_active_descendant(id),
            }
        }
    }

    pub(crate) fn actions_logged(&self) -> usize {
        self.actions.len()
    }

    /// Has the listeners the last frame gave nodes in `range` hear them in this one.
    pub(crate) fn replay_actions(&mut self, range: std::ops::Range<usize>) {
        for at in range {
            let id = self.last_actions[at];
            self.actions.push(id);
            if let Some(listeners) = self.last_action_listeners.remove(&id) {
                self.action_listeners.insert(id, listeners);
            }
        }
    }

    pub(crate) fn add_action(&mut self, id: NodeId, action: Action, listener: A11yActionListener) {
        self.actions.push(id);
        self.action_listeners
            .entry(id)
            .or_default()
            .push((action, listener));
    }

    /// The node `id` is laid out in `bounds`: whether it is in the tree, and was opened there.
    pub(crate) fn push(
        &mut self,
        id: NodeId,
        node: accesskit::Node,
        bounds: Bounds<Pixels>,
    ) -> bool {
        self.node_bounds.insert(id, bounds);
        self.nodes.push_at(id, node, bounds)
    }

    pub(crate) fn is_enabled(&self) -> bool {
        !self.force_disabled
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active_this_frame
    }

    /// Whether it is read, and the whole page with it.
    pub(crate) fn reads_whole(&self) -> bool {
        self.active_this_frame && (self.whole || self.tested)
    }

    /// Whether assistive technology asked for the tree, whatever this frame says.
    pub(crate) fn is_wanted(&self) -> bool {
        self.active_flag.load(Ordering::SeqCst)
    }

    /// Who reads it, as the system says now: whether that moves what is drawn.
    pub(crate) fn read_by(&mut self, reader: Option<crate::A11yReader>) -> bool {
        let whole = reader.is_none_or(|reader| reader.whole);
        std::mem::replace(&mut self.whole, whole) != whole && !self.tested
    }

    /// Whether nothing has asked for the tree in a while, and it isn't read whole.
    pub(crate) fn is_forgotten(&self, reader: Option<crate::A11yReader>) -> bool {
        !self.tested && reader.is_some_and(|reader| !reader.whole && reader.quiet >= FORGOTTEN)
    }

    /// Nothing reads it any more: what it held goes, and the next frame makes none.
    pub(crate) fn let_go(&mut self) {
        self.active_flag.store(false, Ordering::SeqCst);
        self.active_this_frame = false;
        self.was_sent = false;
        self.nodes = A11yNodeBuilder::new();
        self.focus_ids = FxHashMap::default();
        self.focus_roles = FxHashMap::default();
        self.node_bounds = FxHashMap::default();
        self.action_listeners = FxHashMap::default();
        self.last_action_listeners = FxHashMap::default();
        self.actions = Vec::new();
        self.last_actions = Vec::new();
        self.debug = debug::A11yDebug::default();
        #[cfg(test)]
        {
            self.platform = FxHashMap::default();
        }
    }

    pub(crate) fn set_focusable(&mut self, node_id: NodeId, focus_id: FocusId) {
        let role = self.nodes.role_at(node_id).unwrap_or(Role::Unknown);
        self.set_focusable_as(node_id, focus_id, role);
    }

    fn set_focusable_as(&mut self, node_id: NodeId, focus_id: FocusId, role: Role) {
        self.focus_ids.insert(node_id, focus_id);
        self.focus_roles.insert(node_id, role);
        self.nodes
            .log
            .push(Logged::Focusable(node_id, focus_id, role));
    }

    /// Report `node_id` as the currently-focused node, if it is present in the
    /// tree.
    ///
    /// Must only be called once per frame.
    pub(crate) fn set_focus(&mut self, node_id: NodeId) {
        // A focused node must have been registered as focusable this frame.
        if !self.focus_ids.contains_key(&node_id) {
            if cfg!(debug_assertions) {
                panic!("set_focus called for a node that was not registered with set_focusable");
            } else {
                log::warn!(
                    "a11y: set_focus called for a node that was not registered with \
                     set_focusable ({node_id:?})"
                );
            }
        }
        if self.nodes.has_node(node_id) {
            // The focused element is properly exposed; reset the dedup so a
            // later focus on a node-less element logs again.
            self.last_focus_without_node = None;
            self.nodes.set_focus(node_id);
        } else {
            // The element registered a focus handle and an id, but never got a
            // node because it has no role.
            if let Some(focus_id) = self.focus_ids.get(&node_id).copied() {
                self.note_focus_without_node(focus_id, "it has an id but no role");
            }
        }
    }

    pub(crate) fn set_active_descendant(&mut self, node_id: NodeId) {
        // The active descendant must be a descendant of the focused container,
        // not the focused node itself.
        if self.nodes.node_is_focused(node_id) {
            if cfg!(debug_assertions) {
                panic!("set_active_descendant called on the focused node");
            } else {
                log::warn!("a11y: set_active_descendant called on the focused node ({node_id:?})");
            }
            return;
        }
        if self.nodes.has_node(node_id) && self.nodes.focus_is_ancestor_of_current() {
            self.nodes.set_active_descendant(node_id);
        }
    }

    /// Clear per-frame state and push the root node to start a new frame.
    pub(crate) fn begin_frame(&mut self) {
        self.focus_ids.clear();
        self.focus_roles.clear();
        self.node_bounds.clear();
        self.last_action_listeners.clear();
        std::mem::swap(&mut self.action_listeners, &mut self.last_action_listeners);
        self.last_actions.clear();
        std::mem::swap(&mut self.actions, &mut self.last_actions);
        self.nodes.begin_frame(self.window_title.as_ref());
    }

    /// Finalize the tree and produce a [`TreeUpdate`] for the platform adapter.
    pub(crate) fn end_frame(&mut self, frame: debug::FrameDebugInfo) -> TreeUpdate {
        let update = self.nodes.finalize();
        self.debug.capture(
            &update,
            &self.nodes.seen_ids,
            self.nodes.focus,
            self.nodes.active_descendant,
            self.window_title.as_ref(),
            frame,
        );
        #[cfg(debug_assertions)]
        self.debug.capture_node_info(&self.nodes.node_info);
        update
    }

    /// Holds an update to what AccessKit does, which panics on one that names a node the platform hasn't: it lets go of
    /// what nothing holds any more.
    #[cfg(test)]
    pub(crate) fn given(&mut self, update: &TreeUpdate) {
        for (id, node) in &update.nodes {
            self.platform.insert(*id, node.children().to_vec());
        }
        let mut held = FxHashMap::default();
        let mut reached = vec![ROOT_NODE_ID];
        while let Some(id) = reached.pop() {
            let children = (self.platform.remove(&id))
                .unwrap_or_else(|| panic!("{id:?} is named, and the platform hasn't it"));
            reached.extend(&children);
            held.insert(id, children);
        }
        self.platform = held;
    }

    #[cfg(test)]
    pub(crate) fn platform_has(&self) -> usize {
        self.platform.len()
    }

    /// What the last tree says of each node, in the order of their ids: for a test to compare with another's.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn said(&self) -> Vec<String> {
        self.debug.said()
    }

    /// As where assistive technology asks for the tree.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn activate(&mut self) {
        self.tested = true;
        self.active_flag.store(true, Ordering::SeqCst);
    }

    /// The last frame's whole tree.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn last_tree(&self) -> Option<TreeUpdate> {
        self.debug.last_tree()
    }

    pub(crate) fn debug_tree_json(&self) -> Option<String> {
        self.debug.to_json()
    }
}

/// Builder API for synthetic children. See the docs for
/// [`Element::a11y_synthetic_children`].
pub struct A11ySubtreeBuilder<'a> {
    parent_id: NodeId,
    nodes: &'a mut A11yNodeBuilder,
    /// Provenance of the real element whose `a11y_synthetic_children` is
    /// running.
    #[cfg(debug_assertions)]
    creator: debug::NodeCreator,
}

impl<'a> A11ySubtreeBuilder<'a> {
    pub(crate) fn new(parent_id: NodeId, nodes: &'a mut A11yNodeBuilder) -> Self {
        Self {
            parent_id,
            nodes,
            #[cfg(debug_assertions)]
            creator: debug::NodeCreator::default(),
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn with_creator(mut self, creator: debug::NodeCreator) -> Self {
        self.creator = creator;
        self
    }

    /// Derive a [`NodeId`] for a synthetic child.
    ///
    /// The generated ID is based on the hash of `key`, as well as the parent's
    /// ID. This means that `key`s must be unique within the same
    /// [`Element::a11y_synthetic_children`] call, but may be duplicated across
    /// different calls.
    pub fn synthetic_node_id(&self, key: impl Hash) -> NodeId {
        let mut hasher = std::hash::DefaultHasher::default();
        self.parent_id.0.hash(&mut hasher);
        key.hash(&mut hasher);
        NodeId(hasher.finish())
    }

    /// Append a synthetic leaf node as a child of this element's node.
    ///
    /// Returns `false` if a node with this id is already present in the tree,
    /// in which case the node is discarded.
    pub fn push_child(&mut self, id: NodeId, node: accesskit::Node) -> bool {
        let pushed = self.nodes.push_leaf(id, node);
        #[cfg(debug_assertions)]
        if pushed {
            self.nodes.record_node_info(
                id,
                debug::NodeDebugInfo {
                    synthetic: true,
                    view: self.creator.view,
                    element_id: self.creator.element_id.clone(),
                    source_location: self.creator.source_location,
                },
            );
        }
        pushed
    }

    /// A mutable reference to the parent node.
    pub fn parent_node(&mut self) -> &mut accesskit::Node {
        self.nodes
            .current_node_mut()
            .expect("A11ySubtreeBuilder exists only while its element's node is on the stack")
    }
}

/// What was said of the tree as a frame was drawn, in order.
#[derive(Clone, Copy, Debug)]
enum Logged {
    /// A node opened, and where it is.
    Push(NodeId, Bounds<Pixels>),
    Leaf(NodeId),
    /// One with no id of its own, and the view that drew it where it is in a node of another.
    Part(NodeId, Option<EntityId>),
    Pop,
    Focusable(NodeId, FocusId, Role),
    Focus(NodeId),
    ActiveDescendant(NodeId),
}

pub(crate) struct A11yNodeBuilder {
    /// What was said of the tree this frame, and the last.
    log: Vec<Logged>,
    last_log: Vec<Logged>,
    /// Which of the nodes open now are the last frame's, which the platform has.
    replayed: SmallVec<[NodeId; 16]>,
    /// Whether any node this frame was the last frame's.
    has_replayed: bool,
    /// Those open around a part drawn anew in them ([`Self::begin_alone`]).
    around: SmallVec<[NodeId; 16]>,
    ids_stack: SmallVec<[NodeId; 16]>,
    nodes_stack: SmallVec<[accesskit::Node; 16]>,
    /// This is the exact type required by accesskit, so we can't just make it a
    /// `FxHashMap<NodeId, Node>` to remove the need for `seen_ids`
    all_nodes: Vec<(NodeId, accesskit::Node)>,
    seen_ids: FxHashSet<NodeId>,
    /// The node that GPUI considers focused. Note that this may be different to
    /// what is reported to accesskit - see [`Self::active_descendant`]
    focus: Option<NodeId>,
    /// If a node calls `.aria_active_descendant()`, AND an ancestor is focused,
    /// override it as the focused node. This supports the "active descendant"
    /// pattern, which allows a focused container to act as if a descendant is
    /// focused.
    active_descendant: Option<NodeId>,
    /// Which view opened each node on the stack, and how many texts and other parts with no id it drew in it, which their
    /// ids are made of.
    texts: SmallVec<[(Option<EntityId>, usize); 16]>,
    /// How many of those each view drew in nodes others opened. Known by the view alone, as such a node can come and go
    /// around a view that is drawn from the last frame, and isn't at hand where it is the view that is drawn alone.
    loose: FxHashMap<EntityId, usize>,
    /// How many of what is being drawn say they are hidden from assistive technology.
    hidden: usize,
    /// The option the field that has the focus is on, of a list it stands apart from.
    option: Option<NodeId>,
    /// The modal dialogs drawn, in order: what came before the last is out of reach.
    modals: SmallVec<[NodeId; 2]>,
    #[cfg(debug_assertions)]
    node_info: FxHashMap<NodeId, debug::NodeDebugInfo>,
}

impl A11yNodeBuilder {
    fn new() -> Self {
        Self {
            log: Vec::new(),
            last_log: Vec::new(),
            replayed: SmallVec::new(),
            has_replayed: false,
            around: SmallVec::new(),
            ids_stack: SmallVec::new(),
            nodes_stack: SmallVec::new(),
            all_nodes: Vec::new(),
            seen_ids: FxHashSet::default(),
            focus: None,
            active_descendant: None,
            texts: SmallVec::new(),
            loose: FxHashMap::default(),
            hidden: 0,
            option: None,
            modals: SmallVec::new(),
            #[cfg(debug_assertions)]
            node_info: FxHashMap::default(),
        }
    }

    /// Records provenance for a node already pushed this frame. Debug builds only.
    #[cfg(debug_assertions)]
    pub(crate) fn record_node_info(&mut self, id: NodeId, info: debug::NodeDebugInfo) {
        self.node_info.insert(id, info);
    }

    #[must_use]
    fn can_push(&mut self, id: NodeId) -> bool {
        debug_assert!(!self.ids_stack.is_empty(), "node pushed before push_root");

        if !self.seen_ids.insert(id) {
            debug_assert!(
                false,
                "Duplicate a11y node id: {id:?}. In a release build, this node would be silently discarded from the a11y tree."
            );
            return false;
        }

        true
    }

    #[cfg(test)]
    fn push(&mut self, id: NodeId, node: accesskit::Node) -> bool {
        self.push_at(id, node, Bounds::default())
    }

    /// Push a new node onto the stack. It becomes a child of the current
    /// top-of-stack node.
    ///
    /// Returns `true` if the node was successfully pushed.
    fn push_at(&mut self, id: NodeId, node: accesskit::Node, bounds: Bounds<Pixels>) -> bool {
        if !self.can_push(id) {
            return false;
        }
        self.log.push(Logged::Push(id, bounds));

        if let Some(parent) = self.nodes_stack.last_mut() {
            parent.push_child(id);
        }
        self.ids_stack.push(id);
        self.nodes_stack.push(node);
        self.texts.push((None, 0));
        true
    }

    /// What the node `id` is, while it is open.
    fn role_at(&self, id: NodeId) -> Option<Role> {
        let at = self.ids_stack.iter().rposition(|open| *open == id)?;
        self.nodes_stack.get(at).map(|node| node.role())
    }

    /// Add a leaf node as a child of the current top-of-stack node, without
    /// pushing it onto the stack. Semantically equivalent to a [`Self::push`]
    /// followed by a [`Self::pop`].
    ///
    /// Returns `true` if the node was successfully pushed.
    pub(crate) fn push_leaf(&mut self, id: NodeId, node: accesskit::Node) -> bool {
        let added = self.add_leaf(id, node);
        if added {
            self.log.push(Logged::Leaf(id));
        }
        added
    }

    fn add_leaf(&mut self, id: NodeId, node: accesskit::Node) -> bool {
        if !self.can_push(id) {
            return false;
        }

        if let Some(parent) = self.nodes_stack.last_mut() {
            parent.push_child(id);
        }
        self.all_nodes.push((id, node));
        true
    }

    /// The current node was opened by `view`.
    pub(crate) fn opened_by(&mut self, view: Option<EntityId>) {
        if let Some((opened, _)) = self.texts.last_mut() {
            *opened = view;
        }
    }

    /// How much was said of the tree so far this frame.
    pub(crate) fn logged(&self) -> usize {
        self.log.len()
    }

    /// Forgets what was said since `len`, all of it closed: the nodes are said again.
    pub(crate) fn truncate(&mut self, len: usize) {
        let mut depth = 0usize;
        let mut gone = FxHashSet::default();
        for logged in self.log.drain(len..) {
            match logged {
                Logged::Push(id, _) | Logged::Leaf(id) | Logged::Part(id, _) => {
                    self.seen_ids.remove(&id);
                    if depth == 0 {
                        gone.insert(id);
                        if let (Logged::Part(_, None), Some((_, count))) =
                            (logged, self.texts.last_mut())
                        {
                            *count = count.saturating_sub(1);
                        }
                    }
                    if let Logged::Part(_, Some(view)) = logged
                        && let Some(count) = self.loose.get_mut(&view)
                    {
                        *count = count.saturating_sub(1);
                    }
                    depth += usize::from(matches!(logged, Logged::Push(..)));
                }
                Logged::Pop => depth = depth.saturating_sub(1),
                Logged::Focus(id) if self.focus == Some(id) => self.focus = None,
                Logged::ActiveDescendant(id) if self.active_descendant == Some(id) => {
                    self.active_descendant = None;
                }
                Logged::Focusable(..) | Logged::Focus(_) | Logged::ActiveDescendant(_) => {}
            }
        }
        if gone.is_empty() {
            return;
        }
        let seen = &self.seen_ids;
        self.all_nodes.retain(|(id, _)| seen.contains(id));
        if let Some(parent) = self.nodes_stack.last_mut() {
            let left: Vec<NodeId> = (parent.children().iter().copied())
                .filter(|child| !gone.contains(child))
                .collect();
            parent.set_children(left);
        }
    }

    /// Whether `id` can stand in this frame's tree: said to the node it is in, unless that is the last frame's too, which
    /// has it already.
    fn replay_child(&mut self, id: NodeId) {
        self.has_replayed = true;
        if !self.can_push(id) {
            return;
        }
        if self.replayed.is_empty()
            && let Some(parent) = self.nodes_stack.last_mut()
        {
            parent.push_child(id);
        }
    }

    fn replay_push(&mut self, id: NodeId, bounds: Bounds<Pixels>) {
        self.log.push(Logged::Push(id, bounds));
        self.replay_child(id);
        self.replayed.push(id);
    }

    fn replay_leaf(&mut self, id: NodeId) {
        self.log.push(Logged::Leaf(id));
        self.replay_child(id);
    }

    fn replay_part(&mut self, id: NodeId, view: Option<EntityId>) {
        self.log.push(Logged::Part(id, view));
        if let Some(view) = view {
            *self.loose.entry(view).or_default() += 1;
        }
        self.replay_child(id);
    }

    fn replay_pop(&mut self) {
        self.log.push(Logged::Pop);
        self.replayed.pop();
    }

    /// Something is drawn anew among nodes of the last frame's, until [`Self::end_alone`].
    pub(crate) fn begin_alone(&mut self) -> (SmallVec<[NodeId; 16]>, usize) {
        // Hears the nodes it has: the one it is in is the last frame's.
        self.nodes_stack
            .push(accesskit::Node::new(accesskit::Role::Unknown));
        if let Some(holder) = self.replayed.last().or(self.ids_stack.last()).copied() {
            self.ids_stack.push(holder);
        }
        self.texts.push((None, 0));
        let around = self.around.len();
        self.around.extend(self.replayed.iter().copied());
        (std::mem::take(&mut self.replayed), around)
    }

    /// What was drawn anew is over: whether the node it is in has the nodes it had, as said of them in `was` of the last
    /// frame. If not that node, which the platform has, isn't true.
    pub(crate) fn end_alone(
        &mut self,
        (replayed, around): (SmallVec<[NodeId; 16]>, usize),
        was: std::ops::Range<usize>,
    ) -> bool {
        self.replayed = replayed;
        self.around.truncate(around);
        self.ids_stack.pop();
        self.texts.pop();
        let Some(heard) = self.nodes_stack.pop() else {
            return true;
        };
        if self.replayed.is_empty() {
            if let Some(parent) = self.nodes_stack.last_mut() {
                for child in heard.children() {
                    parent.push_child(*child);
                }
            }
            return true;
        }
        let mut depth = 0usize;
        let mut had = Vec::new();
        for logged in &self.last_log[was] {
            match logged {
                Logged::Push(id, _) => {
                    had.extend((depth == 0).then_some(*id));
                    depth += 1;
                }
                Logged::Leaf(id) | Logged::Part(id, _) => {
                    had.extend((depth == 0).then_some(*id));
                }
                Logged::Pop => depth = depth.saturating_sub(1),
                Logged::Focusable(..) | Logged::Focus(_) | Logged::ActiveDescendant(_) => {}
            }
        }
        heard.children() == had
    }

    pub(crate) fn current_node_mut(&mut self) -> Option<&mut accesskit::Node> {
        self.nodes_stack.last_mut()
    }

    /// Pop the current node off the stack and finalize it into the all_nodes
    /// list.
    pub(crate) fn pop(&mut self) {
        debug_assert!(self.ids_stack.len() > 1, "pop would remove the root node");

        self.texts.pop();
        if let (Some(id), Some(node)) = (self.ids_stack.pop(), self.nodes_stack.pop()) {
            self.all_nodes.push((id, node));
            self.log.push(Logged::Pop);
        }
    }

    /// Words drawn in the current node, as a node of their own: nothing where they have no letter or digit, where what
    /// is drawn is hidden from assistive technology, or in what is read by its name, or its value, alone.
    pub(crate) fn push_text(&mut self, text: &str, bounds: accesskit::Rect, view: EntityId) {
        if self.hidden > 0 || !text.contains(char::is_alphanumeric) {
            return;
        }
        // Words its name doesn't say are read in it, as a shortcut at a menu item's end is.
        let plain = |words: &str| {
            let mut plain: String = words.split_whitespace().collect::<Vec<_>>().join(" ");
            plain.make_ascii_lowercase();
            plain
        };
        let said = |node: &accesskit::Node| match node.role() {
            role if named_by_what_it_holds(role) => {
                (node.label()).is_some_and(|name| plain(name).contains(&plain(text)))
            }
            role => holds_no_words(role),
        };
        if self.nodes_stack.iter().any(said) {
            return;
        }
        let mut node = accesskit::Node::new(accesskit::Role::Label);
        node.set_value(text);
        node.set_bounds(bounds);
        self.push_part(node, view);
    }

    /// A node of what has no id, in the current one: known from frame to frame by how many such `view`, which draws it, drew
    /// before it there.
    pub(crate) fn push_part(&mut self, node: accesskit::Node, view: EntityId) {
        if self.hidden > 0 {
            return;
        }
        let (Some(holder), Some((opened, held))) = (self.ids_stack.last(), self.texts.last_mut())
        else {
            return;
        };
        let its_own = *opened == Some(view);
        let count = match its_own {
            true => held,
            false => self.loose.entry(view).or_default(),
        };
        let mut hasher = std::hash::DefaultHasher::default();
        let holder = its_own.then_some(holder.0);
        (holder, "part", view.as_u64(), *count).hash(&mut hasher);
        *count += 1;
        let id = NodeId(hasher.finish());
        self.add_leaf(id, node);
        self.log.push(Logged::Part(id, (!its_own).then_some(view)));
    }

    /// Whether what is drawn from now on is hidden from assistive technology, until as many say it isn't.
    pub(crate) fn hide(&mut self, hidden: bool) {
        self.hidden = match hidden {
            true => self.hidden + 1,
            false => self.hidden.saturating_sub(1),
        };
    }

    /// The node being drawn, where it isn't the window.
    pub(crate) fn current(&self) -> Option<NodeId> {
        self.ids_stack
            .last()
            .copied()
            .filter(|id| *id != ROOT_NODE_ID)
    }

    /// The current node is the option a field elsewhere is on, which its keys move and Enter takes.
    pub(crate) fn set_option(&mut self) {
        self.option = self.current();
    }

    /// Whether something drawn says what the tree is beyond it: a modal dialog, or the option a field is on.
    fn says_of_all(&self) -> bool {
        !self.modals.is_empty() || self.option.is_some()
    }

    pub(crate) fn is_hidden(&self) -> bool {
        self.hidden > 0
    }

    /// The current node is a modal dialog.
    pub(crate) fn set_modal(&mut self) {
        if let Some(id) = self.current() {
            self.modals.push(id);
        }
    }

    /// Takes from the tree what stands before the last modal dialog, as a page's is hidden while one is open: all but
    /// the live regions, which still speak. What comes after it, as a menu opened in it, stays.
    fn leave_the_modal(&self, nodes: &mut Vec<(NodeId, accesskit::Node)>) {
        let Some(modal) = self.modals.last().copied() else {
            return;
        };
        let mut all: FxHashMap<NodeId, accesskit::Node> = nodes.drain(..).collect();
        let parents: FxHashMap<NodeId, NodeId> = (all.iter())
            .flat_map(|(id, node)| node.children().iter().map(move |child| (*child, *id)))
            .collect();
        if let Some(node) = all.get_mut(&modal) {
            node.set_modal();
        }
        let mut within = modal;
        while let Some(around) = parents.get(&within).copied() {
            let children =
                (all.get(&around)).map_or_else(Vec::new, |node| node.children().to_vec());
            let before = children.iter().position(|child| *child == within);
            let mut at = 0..;
            let left = (children.into_iter())
                .flat_map(|child| match at.next() >= before {
                    true => vec![child],
                    false => what_is_live(child, &mut all),
                })
                .collect::<Vec<_>>();
            if let Some(node) = all.get_mut(&around) {
                node.set_children(left);
            }
            within = around;
        }
        // Only what can still be reached goes to the platform, which refuses what nothing holds.
        let mut reached = vec![ROOT_NODE_ID];
        while let Some(id) = reached.pop() {
            if let Some(node) = all.remove(&id) {
                reached.extend(node.children());
                nodes.push((id, node));
            }
        }
    }

    /// Push the root node to start a new frame.
    fn begin_frame(&mut self, window_title: Option<&SharedString>) {
        self.last_log.clear();
        std::mem::swap(&mut self.log, &mut self.last_log);
        self.replayed.clear();
        self.has_replayed = false;
        self.around.clear();
        self.all_nodes.clear();
        self.ids_stack.clear();
        self.nodes_stack.clear();
        self.seen_ids.clear();
        #[cfg(debug_assertions)]
        self.node_info.clear();
        let mut root_node = accesskit::Node::new(accesskit::Role::Window);
        if let Some(title) = window_title {
            root_node.set_label(title.to_string());
        }

        self.ids_stack.push(ROOT_NODE_ID);
        self.nodes_stack.push(root_node);
        self.texts.clear();
        self.texts.push((None, 0));
        self.loose.clear();
        self.hidden = 0;
        self.option = None;
        self.modals.clear();
        self.focus = None;
        self.active_descendant = None;
    }

    /// Returns whether a node with the given ID has been pushed in this frame.
    pub(crate) fn has_node(&self, id: NodeId) -> bool {
        id == ROOT_NODE_ID || self.seen_ids.contains(&id)
    }

    /// Returns whether `id` is the node currently reported as focused.
    pub(crate) fn node_is_focused(&self, id: NodeId) -> bool {
        self.focus == Some(id)
    }

    pub(crate) fn focus_is_ancestor_of_current(&self) -> bool {
        let Some(focus) = self.focus else {
            return false;
        };

        // The current node is on top of the stack; everything below it is an
        // ancestor.
        let ancestor_count = self.ids_stack.len().saturating_sub(1);
        self.ids_stack[..ancestor_count].contains(&focus) || self.around.contains(&focus)
    }

    pub(crate) fn set_active_descendant(&mut self, id: NodeId) {
        if self
            .active_descendant
            .is_some_and(|existing| existing != id)
        {
            if cfg!(debug_assertions) {
                panic!("active descendant claimed by multiple nodes in one frame");
            } else {
                log::warn!(
                    "a11y: multiple nodes claimed the active descendant this frame; \
                     using last-wins ({id:?})"
                );
            }
        }
        self.active_descendant = Some(id);
        self.log.push(Logged::ActiveDescendant(id));
    }

    pub(crate) fn set_focus(&mut self, id: NodeId) {
        if self.focus.is_some() {
            if cfg!(debug_assertions) {
                panic!("set_focus called more than once in a single frame");
            } else {
                log::warn!(
                    "a11y: set_focus called more than once in a single frame; \
                     using last-wins ({id:?})"
                );
            }
        }
        self.focus = Some(id);
        self.log.push(Logged::Focus(id));
    }

    fn finalize(&mut self) -> TreeUpdate {
        // Stack should contain only the root node
        debug_assert_eq!(self.ids_stack.len(), 1);
        debug_assert_eq!(self.ids_stack[0], ROOT_NODE_ID);

        if self.ids_stack.len() != 1 {
            log::error!(
                "a11y: Stack imbalance at end of frame: expected 1 (root), got {}. \
                 Some elements may have pushed without popping.",
                self.ids_stack.len()
            );
        }

        // Pop remaining nodes (should just be the root).
        while !self.ids_stack.is_empty() {
            if let (Some(id), Some(node)) = (self.ids_stack.pop(), self.nodes_stack.pop()) {
                self.all_nodes.push((id, node));
            }
        }

        // Read as the focus while a field has it, as `aria-activedescendant` has it.
        if let (Some(option), Some(focus), None) = (self.option, self.focus, self.active_descendant)
            && (self.all_nodes.iter()).any(|(id, node)| *id == focus && is_a_field(node.role()))
        {
            self.active_descendant = Some(option);
        }

        let focus = match self.active_descendant {
            Some(id) if self.has_node(id) => id,
            Some(id) => {
                if cfg!(debug_assertions) {
                    panic!("active_descendant set to {id:?}, which is not in the tree");
                } else {
                    log::warn!("active_descendant set to {id:?}, which is not in the tree");
                    self.focus.unwrap_or(ROOT_NODE_ID)
                }
            }

            _ => self.focus.unwrap_or(ROOT_NODE_ID),
        };

        let mut nodes = std::mem::take(&mut self.all_nodes);
        self.leave_the_modal(&mut nodes);
        if !self.modals.is_empty() {
            self.seen_ids = nodes.iter().map(|(id, _)| *id).collect();
        }
        // Left behind what the dialog covers, or gone with what had it in the dialog, focus is on the dialog.
        let focus = match self.modals.last() {
            Some(modal) if focus == ROOT_NODE_ID || !nodes.iter().any(|(id, _)| *id == focus) => {
                *modal
            }
            _ => focus,
        };
        let update = TreeUpdate {
            nodes,
            tree: Some(accesskit::Tree::new(ROOT_NODE_ID)),
            tree_id: accesskit::TreeId::ROOT,
            focus,
        };

        self.seen_ids.insert(ROOT_NODE_ID);
        Self::repair_tree_update(update, &self.seen_ids)
    }

    /// Accesskit panics on invalid [`TreeUpdate`]s. This function defensively
    /// checks invariants that accesskit panics on, and tries to fix them.
    /// `node_ids` are the tree's: those sent, and those the platform has from before.
    fn repair_tree_update(mut update: TreeUpdate, node_ids: &FxHashSet<NodeId>) -> TreeUpdate {
        // Focus must point to a node in the tree.
        if !node_ids.contains(&update.focus) {
            log::error!(
                "a11y: Focused node {:?} is not in the tree ({} nodes). \
                 Falling back to root. This is a bug in the a11y tree builder.",
                update.focus,
                update.nodes.len()
            );
            update.focus = ROOT_NODE_ID;
        }

        // Every child reference must point to a node in the tree.
        for (id, node) in &mut update.nodes {
            let has_invalid_child = node
                .children()
                .iter()
                .any(|child_id| !node_ids.contains(child_id));
            if has_invalid_child {
                let children = node.children();
                let invalid_count = children
                    .iter()
                    .filter(|child_id| !node_ids.contains(child_id))
                    .count();
                log::error!(
                    "a11y: Node {:?} references {} children not present in the tree. \
                     Stripping invalid child references.",
                    id,
                    invalid_count
                );
                let valid: Vec<NodeId> = children
                    .iter()
                    .copied()
                    .filter(|child_id| node_ids.contains(child_id))
                    .collect();
                node.set_children(valid);
            }
        }

        update
    }
}

/// Roles read by their name, which what they hold gives them: a button's words aren't read again in it.
fn named_by_what_it_holds(role: accesskit::Role) -> bool {
    use accesskit::Role::*;
    matches!(
        role,
        Button
            | DefaultButton
            | CheckBox
            | RadioButton
            | Switch
            | Link
            | Heading
            | MenuItem
            | MenuItemCheckBox
            | MenuItemRadio
            | ListBoxOption
            | Tab
            | TreeItem
            | Tooltip
            | Image
            | DisclosureTriangle
    )
}

/// Roles read by their value, or that are words themselves: what is drawn in them says nothing more.
fn holds_no_words(role: accesskit::Role) -> bool {
    use accesskit::Role::*;
    matches!(
        role,
        Label
            | TextRun
            | TextInput
            | MultilineTextInput
            | SearchInput
            | PasswordInput
            | EmailInput
            | NumberInput
            | UrlInput
            | EditableComboBox
            | Slider
            | SpinButton
            | ProgressIndicator
            | Meter
            | Splitter
    )
}

/// Roles typed in.
fn is_a_field(role: accesskit::Role) -> bool {
    use accesskit::Role::*;
    matches!(
        role,
        TextInput | MultilineTextInput | SearchInput | ComboBox | EditableComboBox
    )
}

/// What a role says of how what changes in it is read out, as ARIA has it: a status politely, an alert at once.
pub(crate) fn live_by_role(role: accesskit::Role) -> Option<accesskit::Live> {
    match role {
        accesskit::Role::Status => Some(accesskit::Live::Polite),
        accesskit::Role::Alert => Some(accesskit::Live::Assertive),
        _ => None,
    }
}

/// What of `id` is live, in what holds it: none of it where nothing is. What can be pressed isn't kept for what is live in
/// it, which is then read alone.
fn what_is_live(id: NodeId, all: &mut FxHashMap<NodeId, accesskit::Node>) -> Vec<NodeId> {
    let Some(node) = all.get(&id) else {
        return Vec::new();
    };
    if node.live().is_some_and(|live| live != accesskit::Live::Off) {
        return vec![id];
    }
    let pressed = node.supports_action(accesskit::Action::Click);
    let left: Vec<NodeId> = (node.children().to_vec().into_iter())
        .flat_map(|child| what_is_live(child, all))
        .collect();
    if left.is_empty() || pressed {
        return left;
    }
    if let Some(node) = all.get_mut(&id) {
        node.set_children(left);
    }
    vec![id]
}

#[cfg(test)]
mod tests {
    // Import specific items rather than glob-importing `super`, which would pull
    // in gpui's own `test` attribute macro and shadow the standard one.
    use super::{A11y, A11yNodeBuilder, ROOT_NODE_ID, live_by_role};
    use crate::FocusId;
    use accesskit::{NodeId, Role};
    use std::sync::{Arc, atomic::AtomicBool};

    fn test_node() -> accesskit::Node {
        accesskit::Node::new(Role::GenericContainer)
    }

    fn new_builder() -> A11yNodeBuilder {
        let mut builder = A11yNodeBuilder::new();
        builder.begin_frame(None);
        builder
    }

    fn new_a11y() -> A11y {
        let mut a11y = A11y::new(Arc::new(AtomicBool::new(true)), false, None);
        a11y.begin_frame();
        a11y
    }

    #[test]
    fn accessibility_enabled_is_independent_of_activation() {
        for force_disabled in [false, true] {
            for active in [false, true] {
                let mut a11y = A11y::new(Arc::new(AtomicBool::new(active)), force_disabled, None);
                a11y.sync_active_flag();

                assert_eq!(a11y.is_enabled(), !force_disabled);
                assert_eq!(a11y.is_active(), !force_disabled && active);
            }
        }
    }

    #[test]
    fn active_descendant_honored_when_container_focused() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let item = NodeId(2);

        assert!(builder.push(container, test_node()));
        builder.set_focus(container);
        assert!(builder.push(item, test_node()));

        // The item is on top of the stack; the focused container is its
        // ancestor, so the claim is honored.
        assert!(builder.focus_is_ancestor_of_current());
        builder.set_active_descendant(item);

        builder.pop(); // item
        builder.pop(); // container
        let update = builder.finalize();
        assert_eq!(update.focus, item);
    }

    #[test]
    fn active_descendant_honored_for_deep_descendant() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let group = NodeId(2);
        let item = NodeId(3);

        assert!(builder.push(container, test_node()));
        builder.set_focus(container);
        assert!(builder.push(group, test_node()));
        assert!(builder.push(item, test_node()));

        // The item is a grandchild of the focused container; depth doesn't
        // matter, the focused ancestor is still on the stack.
        assert!(builder.focus_is_ancestor_of_current());
        builder.set_active_descendant(item);

        builder.pop(); // item
        builder.pop(); // group
        builder.pop(); // container
        let update = builder.finalize();
        assert_eq!(update.focus, item);
    }

    #[test]
    fn active_descendant_ignored_when_focus_in_other_subtree() {
        let mut builder = new_builder();
        let focused_container = NodeId(1);
        let focused_leaf = NodeId(2);
        let other_container = NodeId(3);
        let other_item = NodeId(4);

        // First subtree holds real focus.
        assert!(builder.push(focused_container, test_node()));
        assert!(builder.push(focused_leaf, test_node()));
        builder.set_focus(focused_leaf);
        builder.pop(); // focused_leaf
        builder.pop(); // focused_container

        // Second subtree: its item would claim the active descendant, but the
        // focus is not on any of its ancestors, so the gate rejects it.
        assert!(builder.push(other_container, test_node()));
        assert!(builder.push(other_item, test_node()));
        assert!(!builder.focus_is_ancestor_of_current());
        builder.pop(); // other_item
        builder.pop(); // other_container

        let update = builder.finalize();
        assert_eq!(update.focus, focused_leaf);
    }

    #[test]
    fn active_descendant_ignored_when_nothing_focused() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let item = NodeId(2);

        assert!(builder.push(container, test_node()));
        assert!(builder.push(item, test_node()));

        // Nothing is focused (focus defaults to the root window node), so the
        // gate rejects the claim.
        assert!(!builder.focus_is_ancestor_of_current());
        builder.pop();
        builder.pop();

        let update = builder.finalize();
        assert_eq!(update.focus, ROOT_NODE_ID);
    }

    #[test]
    fn regular_focus_used_when_no_active_descendant() {
        let mut builder = new_builder();
        let focused = NodeId(1);

        assert!(builder.push(focused, test_node()));
        builder.set_focus(focused);
        builder.pop();

        let update = builder.finalize();
        assert_eq!(update.focus, focused);
    }

    #[test]
    fn focus_is_ancestor_excludes_self_and_non_ancestors() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let item = NodeId(2);

        assert!(builder.push(container, test_node()));
        builder.set_focus(container);

        // With the focused container itself on top, it is not its own (strict)
        // ancestor, so the gate is false.
        assert!(!builder.focus_is_ancestor_of_current());

        assert!(builder.push(item, test_node()));
        // Now the focused container is a strict ancestor of the item on top.
        assert!(builder.focus_is_ancestor_of_current());

        builder.pop();
        builder.pop();
    }

    // The double-claim guard panics only in debug builds; in release it falls
    // back to last-wins with a warning.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "active descendant claimed by multiple nodes")
    )]
    fn multiple_active_descendant_claims_panic_in_debug() {
        let mut builder = new_builder();
        builder.set_active_descendant(NodeId(1));
        builder.set_active_descendant(NodeId(2));
    }

    // Setting focus twice in one frame means two elements both claimed window
    // focus; that panics in debug and falls back to last-wins in release.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "set_focus called more than once")
    )]
    fn setting_focus_twice_panics_in_debug() {
        let mut builder = new_builder();
        builder.set_focus(NodeId(1));
        builder.set_focus(NodeId(2));
    }

    // Focusing a node that was never registered as focusable is a bug: panic in
    // debug, warn in release.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "was not registered with set_focusable")
    )]
    fn set_focus_without_set_focusable() {
        let mut a11y = new_a11y();
        let node = NodeId(1);
        assert!(a11y.nodes.push(node, test_node()));
        // set_focusable was never called for `node`.
        a11y.set_focus(node);
    }

    // The focused node cannot also be its own active descendant: panic in
    // debug, warn in release.
    #[test]
    #[cfg_attr(debug_assertions, should_panic(expected = "on the focused node"))]
    fn set_active_descendant_on_focused_node() {
        let mut a11y = new_a11y();
        let node = NodeId(1);
        assert!(a11y.nodes.push(node, test_node()));
        a11y.set_focusable(node, FocusId::default());
        a11y.set_focus(node);
        a11y.set_active_descendant(node);
    }

    // Two sibling children of a focused container both claim the active
    // descendant (both pass the focus gate). The second claim is a bug: panic
    // in debug, last-wins + warn in release.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "active descendant claimed by multiple nodes")
    )]
    fn two_siblings_claiming_active_descendant() {
        let mut a11y = new_a11y();
        let container = NodeId(1);
        let first = NodeId(2);
        let second = NodeId(3);

        assert!(a11y.nodes.push(container, test_node()));
        a11y.set_focusable(container, FocusId::default());
        a11y.set_focus(container);

        assert!(a11y.nodes.push(first, test_node()));
        a11y.set_active_descendant(first);
        a11y.nodes.pop(); // first

        assert!(a11y.nodes.push(second, test_node()));
        a11y.set_active_descendant(second);
        a11y.nodes.pop(); // second

        a11y.nodes.pop(); // container
    }

    // Node A is focused; node C (a child of the unfocused node B) claims the
    // active descendant. The final tree must still report A as focused.
    #[test]
    fn active_descendant_in_unfocused_subtree_keeps_real_focus() {
        let mut a11y = new_a11y();
        let a = NodeId(1);
        let b = NodeId(2);
        let c = NodeId(3);

        assert!(a11y.nodes.push(a, test_node()));
        a11y.set_focusable(a, FocusId::default());
        a11y.set_focus(a);
        a11y.nodes.pop(); // a

        assert!(a11y.nodes.push(b, test_node()));
        assert!(a11y.nodes.push(c, test_node()));
        a11y.set_active_descendant(c);
        a11y.nodes.pop(); // c
        a11y.nodes.pop(); // b

        let update = a11y.end_frame(Default::default());
        assert_eq!(update.focus, a);
    }

    /// Behind a modal dialog what is live still speaks, in what holds it, but for what can be pressed: that is out of
    /// reach, and what is live in it is read alone.
    #[test]
    fn behind_a_modal_what_is_live_is_kept_without_the_button_it_is_in() {
        let [article, words, copy, copied, dialog] = [1, 2, 3, 4, 5].map(NodeId);
        let mut builder = new_builder();
        builder.push(article, accesskit::Node::new(Role::Article));
        builder.push(words, accesskit::Node::new(Role::Label));
        builder.pop();
        let mut button = accesskit::Node::new(Role::Button);
        button.add_action(accesskit::Action::Click);
        builder.push(copy, button);
        let mut region = accesskit::Node::new(Role::Label);
        region.set_live(accesskit::Live::Polite);
        builder.push(copied, region);
        builder.pop();
        builder.pop();
        builder.pop();
        builder.push(dialog, accesskit::Node::new(Role::Dialog));
        builder.set_modal();
        builder.pop();
        let update = builder.finalize();
        let held = |of: NodeId| {
            (update.nodes.iter())
                .find(|(id, _)| *id == of)
                .map(|(_, node)| node.children().to_vec())
        };
        assert_eq!(held(ROOT_NODE_ID), Some(vec![article, dialog]));
        assert_eq!(held(article), Some(vec![copied]));
        assert_eq!((held(words), held(copy)), (None, None));
        // Nothing in it has the focus: it is on the dialog, not on the window.
        assert_eq!(update.focus, dialog);
    }

    #[test]
    fn a_status_is_read_out_politely_and_an_alert_at_once() {
        assert_eq!(live_by_role(Role::Status), Some(accesskit::Live::Polite));
        assert_eq!(live_by_role(Role::Alert), Some(accesskit::Live::Assertive));
        assert_eq!(live_by_role(Role::Group), None);
    }
}
