//! The kit's foundations (`packages/ui/src/foundations`, `@althar/ui/foundations`): icons, brand and project marks,
//! Althar's light and its halftone mark, the keys of the system it runs on, and the domain's vocabularies and their
//! words. One module per folder or file, exported here as its `index.ts` exports them; and [`picture`], what draws
//! their SVG as a browser draws an inline `<svg>`.

pub mod blurred;
pub mod brands;
pub mod code_host;
pub mod device;
pub mod halftone_mark;
pub mod icon;
pub(crate) mod kept;
pub mod keys;
pub mod light;
pub mod logo;
pub mod looped;
pub mod loops;
pub mod marks;
pub mod merge_line;
pub mod picture;
pub mod project_mark;
pub mod turning;
pub mod usage;
#[rustfmt::skip]
pub mod vocabulary;
pub mod vocabulary_text;

pub use blurred::{Blurred, Blurring, Blurs};
pub use brands::{Brand, BrandDrawing, BrandPath};
pub use code_host::CodeHost;
pub use halftone_mark::{HalftoneMark, HalftoneMarkProps};
pub use icon::{Icon, IconName, IconProps};
pub use keys::{Keys, chord, command_down, is_mac, keys, mod_key, primary_down};
pub use light::{Light, LightFrame, LightMotion, LightProps};
pub use logo::{LOGO_BORE, LOGO_SECTION, Logo, LogoProps};
pub use looped::{ByScene, Flipped, Inking, MovedByScene, Moving};
pub use marks::{BrandChip, BrandChipProps, BrandMark, BrandMarkProps};
pub use project_mark::{ProjectInk, ProjectMark, ProjectMarkProps};
pub use turning::Turning;
pub use vocabulary::*;
pub use vocabulary_text::*;
