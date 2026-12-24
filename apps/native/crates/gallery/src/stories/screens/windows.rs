//! `screens/Windows`: whole windows put together from the kit's pieces, as the desktop draws them. Every piece is its own
//! area's; what is here is the frame they stand in (`Windows.stories.module.css`).

use crate::tree::Registry;

pub fn register(registry: &mut Registry) {
    for (class, css) in [
        (
            // `position: fixed; inset: 0`, in a story that fills the frame.
            "src/screens/Windows/Windows.stories.module.css#window",
            "position: relative; width: 100vw; height: 100vh; display: flex; flex-direction: column; background: var(--n-2)",
        ),
        (
            "src/screens/Windows/Windows.stories.module.css#face",
            "display: flex; flex: 1; flex-direction: column; min-height: 0",
        ),
        (
            "src/screens/Windows/Windows.stories.module.css#graph",
            "display: flex; flex: 1; flex-direction: column; min-height: 0; border-top: 1px solid var(--line)",
        ),
        (
            "src/screens/Windows/Windows.stories.module.css#room",
            "flex: 1; min-height: 0; overflow-y: auto",
        ),
    ] {
        registry.class(class, css);
    }
    registry.within(
        "src/screens/Windows/Windows.stories.module.css#face",
        "height: 100%",
    );
    registry.within(
        "src/screens/Windows/Windows.stories.module.css#graph",
        "flex: 1; min-height: 0",
    );
}
