//! One skill, held in memory: its files, what its `SKILL.md` says, and whether it may be installed.

mod files;
mod frontmatter;
mod validate;
mod yaml;

pub(crate) use files::hex;
pub use files::{Files, looks_executable, sha256};
pub use frontmatter::{Frontmatter, parse_frontmatter};
pub use validate::{Checked, Finding, LIMITS, Level, Limits, is_safe_path, validate_skill};
pub(crate) use validate::{is_name, text_of};
pub use yaml::{Value, load as load_yaml};
