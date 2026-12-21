//! Althar's tokens as a canvas reads them at `/.althar/tokens.css`: `canvasTokens` of
//! `apps/desktop/src/main/canvases/tokens.ts`.
//!
//! Electron imported the kit's CSS (`packages/ui/src/styles/tokens.css` and `dark.css`) as raw text. The tokens crate
//! (`althar_tokens::Theme`) holds the values as Rust data, not CSS, so the CSS is not reachable from Rust: this ports
//! the function that makes the file from the two stylesheets, and the helper is handed their text.

/// The kit's tokens, light, with its dark set where the scheme is dark.
pub fn canvas_tokens(tokens: &str, night: &str) -> String {
    format!(
        "{tokens}\n@media (prefers-color-scheme: dark) {{\n{}\n}}\n",
        night.replace(":root[data-theme='dark']", ":root")
    )
}
