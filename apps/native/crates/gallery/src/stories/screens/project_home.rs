//! `screens/ProjectHome`: a project's home put together from the kit's pieces, as the desktop opens it. Every piece is its
//! own area's; what is here is the frame they stand in (`ProjectHome.stories.module.css`).

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    for (class, css) in [
        (
            // `position: fixed; inset: 0`, in a story that fills the frame.
            "src/screens/ProjectHome/ProjectHome.stories.module.css#window",
            "position: relative; width: 100vw; height: 100vh; display: flex; flex-direction: column; background: var(--n-2)",
        ),
        (
            "src/screens/ProjectHome/ProjectHome.stories.module.css#rooms",
            "display: flex; flex: 1; min-height: 0",
        ),
        (
            // `clamp(560px, 38vw, 660px)`, the frame 900 wide.
            "src/screens/ProjectHome/ProjectHome.stories.module.css#talk",
            "position: relative; --face-surface: var(--n-1); display: flex; flex: none; flex-direction: column; width: 560px; min-width: 0; background: var(--n-1); border-right: 1px solid var(--line)",
        ),
        (
            "src/screens/ProjectHome/ProjectHome.stories.module.css#face",
            "flex: 1; min-height: 0",
        ),
        (
            "src/screens/ProjectHome/ProjectHome.stories.module.css#board",
            "--lane-min: 186px; display: flex; flex: 1; flex-direction: column; min-width: 0; overflow: clip; padding: 0 0 0 16px",
        ),
    ] {
        registry.class(class, css);
    }
}
