//! The middle button on a canvas of boards: `middlePan` of `apps/desktop/src/main/canvases/boards.ts`. It is heard
//! before any page in the view, so a board, a page inside one, or one a board went to on the web never hears the
//! press; how far it has gone is told by where it is on the screen. Electron's `MouseInputEvent` is `Mouse` here.

/// A mouse button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// What a mouse event of the view is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseKind {
    Down,
    Move,
    Up,
    /// Any other event (a wheel, entering, leaving): none is kept.
    Other,
}

/// A mouse event: its place in the view, and on the screen where known.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mouse {
    pub kind: MouseKind,
    pub button: Option<Button>,
    pub x: f64,
    pub y: f64,
    pub global_x: Option<f64>,
    pub global_y: Option<f64>,
}

/// How far the middle button has dragged, in the view's pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hold {
    pub x: f64,
    pub y: f64,
}

/// What is done with a mouse event of a canvas of boards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MiddlePan {
    /// Kept from its pages or not.
    pub take: bool,
    /// `None` where nothing changed; `Some(None)` as it is let go; else how far it has dragged.
    pub hold: Option<Option<Hold>>,
}

/// A middle-button pan, one to a view.
#[derive(Debug, Default)]
pub struct Panning {
    from: Option<(f64, f64)>,
}

impl Panning {
    pub fn new() -> Panning {
        Panning::default()
    }

    /// What is done with `mouse`, the view's zoom being `zoom`.
    pub fn event(&mut self, mouse: &Mouse, zoom: f64) -> MiddlePan {
        let at = (
            mouse.global_x.unwrap_or(mouse.x),
            mouse.global_y.unwrap_or(mouse.y),
        );
        let middle = mouse.button == Some(Button::Middle);
        if mouse.kind == MouseKind::Down && middle {
            self.from = Some(at);
            return MiddlePan {
                take: true,
                hold: Some(Some(Hold { x: 0.0, y: 0.0 })),
            };
        }
        let Some(from) = self.from else {
            return MiddlePan {
                take: false,
                hold: None,
            };
        };
        if mouse.kind == MouseKind::Move {
            // Let go where it wasn't heard.
            if !middle {
                self.from = None;
                return MiddlePan {
                    take: false,
                    hold: Some(None),
                };
            }
            return MiddlePan {
                take: false,
                hold: Some(Some(Hold {
                    x: (at.0 - from.0) / zoom,
                    y: (at.1 - from.1) / zoom,
                })),
            };
        }
        if mouse.kind == MouseKind::Up && middle {
            self.from = None;
            return MiddlePan {
                take: true,
                hold: Some(None),
            };
        }
        // Another button pressed while it drags presses nothing.
        MiddlePan {
            take: matches!(mouse.kind, MouseKind::Down | MouseKind::Up),
            hold: None,
        }
    }
}
