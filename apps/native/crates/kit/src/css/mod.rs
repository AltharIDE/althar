//! CSS, the kit's style system: the web kit's own modules, compiled, and resolved for each element as a browser
//! resolves them.
//!
//! - [`sheet`]: the modules as `apps/native/scripts/css.ts` compiles them (`compiled.txt`), read a module at a time;
//!   a component names its own once ([`Module`]).
//! - [`select`]: selectors, and whether one matches an element.
//! - [`tree`]: the elements of a part as the engine sees them while it resolves their styles.
//! - [`resolve`]: the cascade, custom properties, `@media` and `@container`, and the styles it has worked out, kept.
//! - [`el`]: what a component's `render` is made of: elements with a module's classes ([`el()`]), drawn as GPUI's.
//! - [`kept`]: a part drawn again only when what it is drawn from isn't the same.
//! - `sticky`: a box kept in sight as what scrolls it scrolls (`position: sticky`).
//! - [`value`]: what declarations come to ([`Css`]): each property an element sets, its values read through the
//!   theme's tokens and the custom properties set above it.

mod coming;
pub mod el;
mod gradient;
pub mod kept;
mod lately;
mod marker;
pub mod near;
#[cfg(feature = "test-support")]
mod reached;
pub mod resolve;
pub mod room;
pub mod select;
pub mod sheet;
pub(crate) mod sticky;
pub mod titled;
pub mod tree;
mod turned;
pub mod value;

pub use coming::Comes;
pub(crate) use el::at_the_root;
pub use el::{El, Environment, colour_here, el, is_a_step, measured_anew};
pub use kept::{Anew, Latest, kept};
pub use marker::Marker;
pub use near::Near;
pub use resolve::{Media, Vars};
pub use room::Room;
pub use select::{State, States};
pub use sheet::{Module, Sheet};
pub(crate) use value::stacked;
pub use value::{Align, Css, Display, Len, LineHeight, ListType, Paint, Reading, Track, mix_inks};
