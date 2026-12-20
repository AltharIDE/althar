//! The launch card's frame, `TaskLaunch.module.css`' `.launch`, `.head`, `.kicker`, `.title`, `.foot` and `.estimate`:
//! the task's launch draws its card with them, and the automation's card is drawn in the same frame
//! (`AutomationCard.tsx` takes these classes from `TaskLaunch.module.css`). Each is the class alone; a part adds what
//! its own class adds after it, as `cx(l.head, s.keptHead)` does.

use althar_kit::{ActiveTheme, control::edge, fonts::Family, text::Typed, theme::colour};
use althar_tokens as tokens;
use gpui_kit::{App, Div, FontWeight, Styled, div, px};

/// `.launch`: the card, a quiet well with a hairline edge.
pub fn launch(cx: &App) -> Div {
    let theme = cx.theme().tokens;
    div()
        .relative()
        .rounded(px(tokens::R_LG))
        .bg(colour(theme.n_1))
        .shadow(vec![edge(1., colour(theme.line_2))])
}

/// `.head`: the kicker over the title in the first column, and what sits at its end (`.where`) in the second.
///
/// CSS lays it as a grid, `grid-template-columns: minmax(0, 1fr) auto` with a 12px column gap; a part that puts
/// something in its second column lays its children as that grid does.
pub fn head() -> Div {
    div().pt(px(14.)).px(px(16.)).pb(px(10.))
}

/// `.kicker`: the line over the title, small and quiet.
pub fn kicker(cx: &App) -> Div {
    let theme = cx.theme().tokens;
    div().text_size(px(11.5)).text_color(colour(theme.t_3))
}

/// `.title`: the task's or the automation's name.
pub fn title(cx: &App) -> Div {
    let theme = cx.theme().tokens;
    div()
        .mt(px(3.))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colour(theme.t_1))
}

/// `.foot`: the card's last row, under a hairline, its corners the card's.
pub fn foot(cx: &App) -> Div {
    let theme = cx.theme().tokens;
    div()
        .relative()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(px(8.))
        .pt(px(10.))
        .pb(px(10.))
        .pr(px(12.))
        .pl(px(16.))
        .border_t_1()
        .border_color(colour(theme.line))
        .rounded_b(px(tokens::R_LG))
}

/// `.estimate`: what the foot says before its actions, taking the room they leave.
pub fn estimate(cx: &App) -> Div {
    let theme = cx.theme().tokens;
    div()
        .flex_1()
        .min_w(px(0.))
        .text_size(px(12.))
        .text_color(colour(theme.t_3))
        .family(Family::Sans)
}
