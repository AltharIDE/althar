//! Every story the gallery renders, by Storybook's id. Each module mirrors one of the web kit's `*.stories.tsx`,
//! under the same area: `stories/primitives/kbd.rs` is `packages/ui/src/primitives/Kbd/Kbd.stories.tsx`, its stories
//! written out with the same arguments, in the same order.

mod primitives;

use gpui_kit::{AnyElement, App, Pixels, Window};

/// How Storybook lays a story out in its frame (`parameters.layout`); the kit's default is padded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// 16 px around, the story as wide as the frame.
    Padded,
    /// In the middle of the frame, 16 px around.
    #[allow(dead_code)] // for the first story laid out so
    Centered,
    /// The whole frame.
    #[allow(dead_code)] // for the first story laid out so
    Fullscreen,
}

impl Layout {
    /// As `case.json` names it.
    pub fn name(self) -> &'static str {
        match self {
            Layout::Padded => "padded",
            Layout::Centered => "centered",
            Layout::Fullscreen => "fullscreen",
        }
    }
}

/// What a story is drawn into: how wide its frame lets it be, for what lays itself out by its width as CSS's
/// `auto-fill` does.
pub struct Frame {
    pub width: Pixels,
}

/// One story: Storybook's id for it (`primitives-kbd--all-states`), its layout, and what it draws.
pub struct Story {
    pub id: &'static str,
    pub layout: Layout,
    pub render: fn(&Frame, &mut Window, &mut App) -> AnyElement,
}

/// Every story, in Storybook's order within each file.
pub fn all() -> impl Iterator<Item = &'static Story> {
    [primitives::heading::STORIES, primitives::kbd::STORIES]
        .into_iter()
        .flatten()
}

/// Whether `id` matches a `--stories` pattern, where `*` is any run of characters.
pub fn matches(pattern: &str, id: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == id,
        Some((head, rest)) => {
            let Some(tail) = id.strip_prefix(head) else {
                return false;
            };
            (0..=tail.len()).any(|skip| tail.is_char_boundary(skip) && matches(rest, &tail[skip..]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn matches_globs_as_the_web_capture_does() {
        assert!(matches("primitives-*", "primitives-kbd--all-states"));
        assert!(matches("*--all-states", "primitives-kbd--all-states"));
        assert!(matches(
            "primitives-kbd--all-states",
            "primitives-kbd--all-states"
        ));
        assert!(!matches("primitives-kbd", "primitives-kbd--all-states"));
        assert!(matches("*", "anything"));
        assert!(matches("p*-k*", "primitives-kbd--all-states"));
    }
}
