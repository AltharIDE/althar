//! `thread/Code`: the code an agent names, as the host found it ([`code`], `code.ts`), and the parts that show it: its
//! lines (`CodeLines`), a chip naming it in a message (`CodeRef`), and the peek and the panel that read it
//! (`CodeView`).

#[allow(clippy::module_inception)]
mod code;
mod code_lines;
mod code_panel;
mod code_ref;
mod code_view;

pub use code_lines::{CodeLines, shown_lines};
pub use code_panel::{CodePanel, ModeOption, Nav, OnStep, modes_of};
pub use code_ref::{CodeRef, code_ref, where_of};
pub use code_view::{CodePeek, Editor, OnGo, OnMode, Then, code_title};

pub use code::{
    Changed, CodeMode, CodeRead, CodeWhere, Content, FoundCode, FoundFile, LinesNow, PLAIN_PATH,
    Since, WhereKind, code_key, copy_of, first_mode, folder_of, is_markdown, is_markdown_path,
    is_written, line_to_open, lines_of, mark_of, may_be_code, name_of, panel_mode, plain_paths,
    size_of, without_lines,
};
