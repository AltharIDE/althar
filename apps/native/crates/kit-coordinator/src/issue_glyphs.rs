//! `coordinator/Issue`'s glyphs (`Glyphs.tsx`): an issue tracker's small drawings for workflow state and priority,
//! 12px in the colour of the words round them.

use althar_kit::{
    foundations::{
        picture::Picture,
        vocabulary::{IssuePriority, IssueStatus},
    },
    theme::ActiveTheme as _,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div, px,
};

/// A 12px drawing of `body`, in a 14 by 14 box. `PAPER` in it is the paper's colour, by the theme.
fn glyph(body: &str, cx: &App) -> AnyElement {
    let paper = css_colour(cx.theme().tokens.paper);
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14" width="12" height="12">{}</svg>"#,
        body.replace("PAPER", &paper)
    );
    div()
        .flex_none()
        .size(px(12.))
        .child(Picture::new(svg))
        .into_any_element()
}

fn css_colour(colour: althar_tokens::Rgba) -> String {
    let byte = |part: f32| (part * 255.).round() as u8;
    format!(
        "rgba({},{},{},{})",
        byte(colour.r),
        byte(colour.g),
        byte(colour.b),
        colour.a
    )
}

/// A workflow state's drawing.
#[derive(IntoElement)]
pub struct StatusGlyph {
    status: IssueStatus,
}

impl StatusGlyph {
    pub fn new(status: IssueStatus) -> StatusGlyph {
        StatusGlyph { status }
    }
}

const RING: &str =
    r#"<circle cx="7" cy="7" r="5.5" fill="none" stroke="currentColor" stroke-width="1.5"/>"#;
const DISC: &str = r#"<circle cx="7" cy="7" r="6.25" fill="currentColor"/>"#;

impl RenderOnce for StatusGlyph {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let body = match self.status {
            IssueStatus::Backlog => r#"<circle cx="7" cy="7" r="5.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-dasharray="1.6 1.6"/>"#.to_owned(),
            IssueStatus::Todo => RING.to_owned(),
            IssueStatus::InProgress => format!(r#"{RING}<path d="M7 3.5a3.5 3.5 0 0 1 0 7Z" fill="currentColor"/>"#),
            IssueStatus::Done => format!(r#"{DISC}<path d="m4.5 7.2 1.7 1.7 3.4-3.6" fill="none" stroke="PAPER" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#),
            IssueStatus::Cancelled => format!(r#"{DISC}<path d="m5 5 4 4m0-4-4 4" fill="none" stroke="PAPER" stroke-width="1.4" stroke-linecap="round"/>"#),
        };
        glyph(&body, cx)
    }
}

/// A priority's drawing.
#[derive(IntoElement)]
pub struct PriorityGlyph {
    priority: IssuePriority,
}

impl PriorityGlyph {
    pub fn new(priority: IssuePriority) -> PriorityGlyph {
        PriorityGlyph { priority }
    }
}

/// Three bars, `lit` of them full and the rest faint.
fn bars(lit: usize) -> String {
    [(1.5, 8.), (5.75, 5.), (10., 2.)]
        .iter()
        .enumerate()
        .map(|(at, (x, y))| {
            format!(
                r#"<rect x="{x}" y="{y}" width="2.5" height="{}" rx="0.6" fill="currentColor" opacity="{}"/>"#,
                12.5 - y,
                if at < lit { 1. } else { 0.3 }
            )
        })
        .collect()
}

impl RenderOnce for PriorityGlyph {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let body = match self.priority {
            IssuePriority::None => r#"<path d="M1.5 7h2.5m1.75 0h2.5m1.75 0h2.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#.to_owned(),
            IssuePriority::Urgent => r#"<rect x="1" y="1" width="12" height="12" rx="3" fill="currentColor"/><path d="M7 3.8v4" stroke="PAPER" stroke-width="1.6" stroke-linecap="round"/><circle cx="7" cy="10.1" r="0.95" fill="PAPER"/>"#.to_owned(),
            IssuePriority::High => bars(3),
            IssuePriority::Medium => bars(2),
            IssuePriority::Low => bars(1),
        };
        glyph(&body, cx)
    }
}
