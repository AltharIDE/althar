//! The pure parts of Electron's HTML canvases (ADR-104; `apps/desktop/src/main/canvases`), by what each does:
//!
//! - [`address`]: where a canvas's files are served, and what an address names (`@althar/contracts`' `canvases.ts`).
//! - [`manifest`]: a version's manifest in the artifact store, its limits and its kinds (`contracts`, `artifactFiles.ts`,
//!   `serve.ts`).
//! - [`serve`]: the answer to a request for a canvas's file (`serve.ts`).
//! - [`views`]: where a view loads, and where a navigation in it may go (`views.ts`).
//! - [`boards`]: a canvas of boards, and what the window and its ground say to each other about it (`boards.ts`).
//! - [`ground`]: the ground's script run in the page, and what goes between it and the window (`views.ts`).
//! - [`pan`]: the middle button on a canvas of boards (`boards.ts`).
//! - [`board_download`]: what one board downloads as, and at what size (`overlay/boardDownload.ts`).
//! - [`download_files`]: the names and the print document of a download (`downloadFiles.ts`).
//! - [`download`]: the settings a download draws with (`download.ts`).
//! - [`tokens`]: Althar's tokens as a canvas reads them (`tokens.ts`).
//! - [`shown`]: a canvas drawn in the helper, its requests answered from the artifact store (`views.ts`).

pub mod address;
pub mod board_download;
pub mod boards;
pub mod download;
pub mod download_files;
pub mod drawn;
pub mod ground;
pub mod manifest;
pub mod pan;
pub mod serve;
pub mod shown;
pub mod tokens;
pub mod views;
