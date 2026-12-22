//! A story's tree, drawn as React renders it (crates/kit/PORTING.md, "How the gallery draws a story"):
//!
//! - an HTML element by the gallery itself ([`html`]), its inline `style` read as CSS ([`css`]);
//! - a kit component by what its area registered for its module and export ([`Registry::component`]), given its
//!   props ([`Props`]);
//! - a CSS module's class by [`Registry::class`];
//! - a story's own component by [`Registry::local`], or, until one is written, from its first render;
//! - a story drawn by hand by [`Registry::story`].
//!
//! A part that puts its ARIA, focus handle and handlers on what it is given (Radix's `asChild`) takes it as a
//! [`SlotNode`] ([`Props::slottable`]), which a story's HTML element takes on itself (`althar_kit::slot`).
//!
//! Each node is drawn as it is laid out, inside its parent ([`Node`]): so it inherits its parent's type as CSS
//! passes it down, and a part made in a `States` cell is made where the cell forces its state
//! (`althar_kit::forced`).

mod css;
mod draw;
mod handler;
pub mod html;
mod props;
mod registry;
mod scope;
mod selector;

pub use css::Reading;
pub use handler::{CallLog, Handler};
pub use props::{Node, Props, SlotNode};
pub use registry::{Registry, registry};
pub use scope::{Content, Drawing, Frame, Scope};
pub use selector::{CELL, CellForcer, Counts, Pseudo};
