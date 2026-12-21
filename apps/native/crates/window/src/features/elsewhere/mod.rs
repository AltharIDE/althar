//! Bringing in what other tools left (`apps/desktop/src/renderer/features/elsewhere`, docs/decisions/folders-and-runs.md,
//! "Bringing in other tools' work"): what was found for a project's welcome step or a new project's tab, picked on the
//! tiles, brought in by the project once it is made, and, where the runtime never got a bringing in or couldn't bring all
//! of it in, said in the project's conversation with Try again.
//!
//! One module for each of the renderer's files: `tiles` (`tiles.tsx`), `model` (`useElsewhere.ts`), `unsent`
//! (`unsent.ts`), `not_brought_in` (`NotBroughtInOf.tsx`) and `unsent_bring_in` (`UnsentBringIn.tsx`).
//!
//! Not ported: the views (the kit's `OtherToolTile` and `NotBroughtIn`, which draw what these give), and the welcome's
//! step that stands on them (`features/start`, ported with its own feature). A tile's icons (the pull request's, the
//! upward arrow) are said as the kind of fact it is, for the view to draw.

pub mod model;
pub mod not_brought_in;
pub mod tiles;
pub mod unsent;
pub mod unsent_bring_in;
