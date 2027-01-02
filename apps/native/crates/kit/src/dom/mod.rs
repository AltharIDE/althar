//! The web kit's DOM helpers (`packages/ui/src/lib/dom`), as a GPUI window has them. Those with a native meaning are
//! here; the rest say below what stands for them, or why nothing need.
//!
//! - [`controlled`] (`controlled.ts`): state a parent may drive, kept here where it doesn't.
//! - [`floats`] (`--composer-floats`): how tall what floats on a composer's edge is, told to the face around it.
//! - [`focus_quietly`] (`focusQuietly.ts`): focus moved without scrolling every scroller around it; the part's own
//!   scroller shows it if need be ([`focus_quietly::reveal_in_scroller`]). GPUI's focus scrolls nothing of itself, so
//!   only the reveal is the helper's.
//! - [`refocus`] (`refocus.ts`): focus given back to a button once what replaced it closes, where it went with it.
//! - [`in_front`] (`z-index`): what is drawn over what comes after it, and read before it.
//! - [`on_screen`] (`onScreen.ts`): whether a part shows in the window, for clocks that run only while seen, read from
//!   where it was drawn and the clip it was drawn in, as an `IntersectionObserver` reads it.
//! - [`unsaid`] (`aria-hidden`): what is drawn and never read.
//! - [`rhythm`] (`rhythm.ts`): how a thread-level part spaces itself against its neighbours.
//! - [`safe_href`] (`safeHref.ts`): a link from outside, as an href only where it is http or https (the WHATWG URL
//!   parser, as the browser's `URL` is).
//! - [`stick`] (`stick.ts`): a scroller kept at its bottom while what it holds grows, unless the reader scrolled up.
//! - [`virtual_thread`] (`virtual.ts`): what a thread drawn in part tells the rest of the window: its stops, and a way
//!   to bring any of its blocks into view. Drawing it in part is GPUI's `list` (`ListState`), which lays out only what
//!   shows and measures what it has drawn, as VirtualBlocks does.
//! - [`drag_over`] (`dragOver.ts`): files held over a part, and dropped on it. GPUI hit-tests the part the pointer is
//!   over itself, so no count of a drag's enters and leaves is kept: `drag_over::<ExternalPaths>` styles it while files
//!   are held over it, and [`drag_over::takes_files`] takes them.
//!
//! What has no native meaning:
//!
//! - `cx.ts` (class names joined) and `cssVars.ts` (custom properties for a style prop): a GPUI part is styled by
//!   its builder's calls, and the tokens are Rust values (`althar_tokens`, [`crate::theme`]); there are no class
//!   names or custom properties to pass.
//! - `props.ts` (`RootProps`, a root element's props spread onto a component): a GPUI part is its own builder, and a
//!   consumer gives it an id, a handler or a style by the builder's own traits (`InteractiveElement`, `Styled`).
//! - `inOrder.ts` (a sentence's parts as one React node, unkeyed): a sentence that places parts is a row of GPUI
//!   elements, or one `StyledText` with its runs (`althar_words`' sentences give the parts in order).
//! - `scroller.ts` (`scrollerOf`, the nearest box that scrolls): a GPUI scroller is its `ScrollHandle` or
//!   `ListState`, which the part that scrolls holds and hands to what needs it; nothing is found by walking up.
//! - `theme.ts` (`useTheme`, the theme from `data-theme`): [`crate::ActiveTheme`] (`cx.theme()`); a part reads it as
//!   it draws, and is drawn again when it changes ([`crate::Theme::set`]).
//! - `overlay.ts`: an overlay's placement and alignment are [`crate::primitives::overlay`]'s (`Placement`, `Align`),
//!   Radix's side names are Radix's; the box its popovers keep within (`OverlayBoundary`) and whether something is
//!   open over the page (`overlaid`) are the overlay layer's to know, as it draws them.

pub mod controlled;
pub mod drag_over;
pub mod floats;
pub mod focus_quietly;
pub mod in_front;
pub mod on_screen;
pub mod refocus;
pub mod rhythm;
pub mod safe_href;
pub mod stick;
pub mod unsaid;
pub mod virtual_thread;

pub use controlled::Controlled;
pub use focus_quietly::{Block, Scroller, focus_quietly, reveal_in_scroller};
pub use in_front::InFront;
pub use on_screen::{OnScreen, on_screen, shows};
pub use refocus::{focus_in_view, refocus, takes_lost_focus};
pub use rhythm::Rhythm;
pub use safe_href::safe_href;
pub use stick::{Stick, stick_to_bottom};
pub use unsaid::Unsaid;
