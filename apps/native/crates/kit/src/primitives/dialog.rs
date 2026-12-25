//! `primitives/Dialog`: a short modal question over the window (Radix's `Dialog`): a title, a line or two on what
//! happens, what it needs, and its buttons, the one that does it last.
//!
//! The web mounts it to open it and unmounts it to close it, a still picture of it fading as it goes. So does this: its
//! consumer stops drawing it, or draws it with [`Dialog::open`] false, and what it last showed fades for `--exit`,
//! answering nothing (`motion::leave_behind::modal_part`). One that closes as another opens in its place goes at once.
//!
//! Open, focus goes to its first control (or the dialog itself), Tab goes round inside it, and nothing outside it can
//! be reached. Escape takes its step back where it has one, else closes it, unless the consumer took it; a press on
//! the scrim closes it, unless it is holding. Closing gives focus back to what had it as it opened, where that is still
//! drawn, else to `return_focus`. With `on_submit` it is a form: Enter in a field submits it ([`submit_form`]).

use std::rc::Rc;

use althar_tokens as tokens;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Refineable, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, WeakFocusHandle, Window, div, point,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::primitives::handlers::Then;
use crate::primitives::tabbing::Tabbing as _;
use crate::{
    ActiveTheme,
    control::{focus_handle, shadows},
    motion::{
        Pop,
        leave_behind::{Goes, modal_part},
        page_turn::PageTurn,
        scaled,
    },
    observe::Observe,
    observe::ObservePart as _,
    primitives::{
        back_button::BackButton,
        overlay::{
            EscapeKey, InLayer, Layer, WithOverlay, after_frame, current_layer, focus_first_opened,
            given_back, loop_tab, opener_of,
        },
        provide::{Provide, provided},
    },
    text::{Line, Typed},
    theme::colour,
};

/// What the consumer does with Escape first.
type OnEscapeKey = Rc<dyn Fn(&mut EscapeKey, &mut Window, &mut App)>;
/// Where focus goes as it closes, when what opened it is gone.
type GivesFocusTo = Rc<dyn Fn(&mut Window, &mut App) -> Option<FocusHandle>>;

/// How far up a tall dialog's buttons reach over what scrolls, which goes on to the dialog's foot: their box, 12 over a
/// 30px button and 18 under it.
const UNDER: f32 = 60.;

/// What a story's JSON gives a dialog, beside its children, actions and handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DialogProps {
    pub title: SharedString,
    /// What happens, under the title; the dialog's description.
    pub description: Option<SharedString>,
    /// Something in it is under way: a press outside doesn't close it. Escape still does, or steps back.
    pub holding: bool,
    pub width: f32,
    /// A form longer than a question: it sits higher, and may take more of the window.
    pub tall: bool,
    /// How far down it stands and how tall it may be, as shares of the window's height, where a dialog has its own.
    pub stands: Option<(f32, f32)>,
}

impl Default for DialogProps {
    fn default() -> DialogProps {
        DialogProps {
            title: SharedString::default(),
            description: None,
            holding: false,
            width: 420.,
            tall: false,
            stands: None,
        }
    }
}

type Handler = Then;

/// What a dialog was on the page before, while it turns into the next ([`Dialog::turning`]).
pub struct DialogWas {
    pub title: SharedString,
    /// It had a step back.
    pub back: bool,
    pub tall: bool,
    /// Its buttons, drawn again: nothing presses them.
    pub actions: Vec<AnyElement>,
}

/// A modal question: `Dialog::new("abandon", title, on_close).description(…).actions(…)`.
#[derive(IntoElement)]
pub struct Dialog {
    id: ElementId,
    props: DialogProps,
    open: bool,
    children: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    on_close: Handler,
    on_back: Option<Handler>,
    on_escape_key_down: Option<OnEscapeKey>,
    on_submit: Option<Handler>,
    return_focus: Option<GivesFocusTo>,
    auto_focus: Option<FocusHandle>,
    back: Option<SharedString>,
    /// The description as drawn, where it is more than words (a name in code among them).
    described: Option<AnyElement>,
    turning: Option<(PageTurn, DialogWas)>,
    style: StyleRefinement,
}

impl Dialog {
    /// `on_close`: Escape, a press outside, or the person's Cancel.
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Dialog {
        Dialog {
            id: id.into(),
            props: DialogProps {
                title: title.into(),
                ..DialogProps::default()
            },
            open: true,
            children: Vec::new(),
            actions: Vec::new(),
            on_close: Rc::new(on_close),
            on_back: None,
            on_escape_key_down: None,
            on_submit: None,
            return_focus: None,
            auto_focus: None,
            back: None,
            described: None,
            turning: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: DialogProps) -> Dialog {
        self.props = props;
        self
    }

    /// Whether it is open, for a consumer that goes on drawing it once it has closed.
    pub fn open(mut self, open: bool) -> Dialog {
        self.open = open;
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Dialog {
        self.props.description = Some(description.into());
        self
    }

    /// A description that is more than words, as the web's `description` may be a node (`<Code>` among words):
    /// `words` is what it says to a screen reader, and `drawn` what it shows.
    pub fn description_drawn(
        mut self,
        words: impl Into<SharedString>,
        drawn: impl IntoElement,
    ) -> Dialog {
        self.props.description = Some(words.into());
        self.described = Some(drawn.into_any_element());
        self
    }

    /// Its buttons, the one that does it last.
    pub fn actions(mut self, actions: impl IntoIterator<Item = AnyElement>) -> Dialog {
        self.actions.extend(actions);
        self
    }

    /// A step back, for a dialog that steps through pages of its own: a round chevron before its title, and what
    /// Escape does instead of closing it.
    pub fn on_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Dialog {
        self.on_back = Some(Rc::new(on));
        self
    }

    /// Escape, before it closes the dialog or takes its step back: prevent its default to take it.
    pub fn on_escape_key_down(
        mut self,
        on: impl Fn(&mut EscapeKey, &mut Window, &mut App) + 'static,
    ) -> Dialog {
        self.on_escape_key_down = Some(Rc::new(on));
        self
    }

    pub fn holding(mut self, holding: bool) -> Dialog {
        self.props.holding = holding;
        self
    }

    /// Makes it a form, submitted by Enter in a field.
    pub fn on_submit(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Dialog {
        self.on_submit = Some(Rc::new(on));
        self
    }

    /// What takes focus as it opens in place of its first control, as an `autoFocus` in it does on the web.
    pub fn auto_focus(mut self, focus: &FocusHandle) -> Self {
        self.auto_focus = Some(focus.clone());
        self
    }

    /// Where focus goes as it closes when what had it as it opened is gone by then.
    pub fn return_focus(
        mut self,
        to: impl Fn(&mut Window, &mut App) -> Option<FocusHandle> + 'static,
    ) -> Dialog {
        self.return_focus = Some(Rc::new(to));
        self
    }

    /// One page of it is becoming another: its title and its buttons cross over from what they `was`, and it goes to
    /// where the new page stands. Its page is the consumer's to turn.
    pub fn turning(mut self, turning: Option<(PageTurn, DialogWas)>) -> Dialog {
        self.turning = turning;
        self
    }

    pub fn width(mut self, width: f32) -> Dialog {
        self.props.width = width;
        self
    }

    /// It stands `top` of the window's height down, and takes `most` of it at the most.
    pub fn stands(mut self, top: f32, most: f32) -> Dialog {
        self.props.stands = Some((top, most));
        self
    }

    pub fn tall(mut self, tall: bool) -> Dialog {
        self.props.tall = tall;
        self
    }

    /// The way back's name, in place of the kit's.
    pub fn back_label(mut self, back: impl Into<SharedString>) -> Dialog {
        self.back = Some(back.into());
        self
    }
}

impl ParentElement for Dialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Dialog {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The form a part is in: what submits it.
pub struct Form {
    submit: Handler,
}

impl Form {
    /// A form whose fields submit it by `submit`, as Enter in one does.
    pub fn new(submit: Then) -> Form {
        Form { submit }
    }
}

/// Submits the form the part being drawn is in, if it is in one: a field calls it as Enter goes down in it, as an
/// `<input>` submits its form. Read it as the field renders.
pub fn submit_form() -> Option<Then> {
    provided::<Form>().map(|form| form.submit.clone())
}

/// What the dialog keeps across frames.
#[derive(Default)]
struct DialogKept {
    layer: Option<Layer>,
    /// What had focus as it opened.
    opener: Option<WeakFocusHandle>,
    /// What opened the menu or the popover that was in, which closed as this opened: where focus goes when that is gone.
    before: Option<WeakFocusHandle>,
    /// Where it goes when both are.
    return_focus: Option<GivesFocusTo>,
}

/// Gives focus back as a dialog closes: to what had it as it opened, else to what opened the menu that was in, else to
/// where the consumer says.
fn give_back(
    opener: Option<WeakFocusHandle>,
    before: Option<WeakFocusHandle>,
    return_focus: Option<GivesFocusTo>,
    window: &mut Window,
    cx: &mut App,
) {
    let opener = opener.and_then(|opener| opener.upgrade());
    if opener
        .as_ref()
        .is_none_or(|opener| !opener.is_rendered(window))
        && let Some(before) = before.and_then(|before| before.upgrade())
        && before.is_rendered(window)
    {
        // Without its tip: the web leaves the focus with the page here, and shows none.
        super::hover_card::press_brings_focus(&before, cx);
        before.focus(window, cx);
        return;
    }
    match opener {
        Some(opener) => opener.focus(window, cx),
        None => {
            if let Some(to) = return_focus.and_then(|to| to(window, cx)) {
                to.focus(window, cx);
            }
        }
    }
}

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let props = self.props;
        let open = self.open;
        let kept = window.use_passing_state((id.clone(), "dialog"), cx, |window, cx| {
            // Taken away while open, as a part drawn only while it is asked is, it gives focus back too, as Radix's does
            // as it unmounts: unless what is drawn now has taken it.
            let me = cx.entity();
            window
                .observe_release(&me, cx, |kept: &mut DialogKept, window, cx| {
                    let taken = (window.focused(cx)).is_some_and(|focus| focus.is_rendered(window));
                    if kept.layer.take().is_some() && !taken {
                        let (opener, before) = (kept.opener.take(), kept.before.take());
                        give_back(opener, before, kept.return_focus.take(), window, cx);
                    }
                })
                .detach();
            DialogKept::default()
        });
        kept.update(cx, |kept, _| kept.return_focus = self.return_focus.clone());
        let content = focus_handle(&(id.clone(), "content").into(), window, cx);

        // Escape: what the consumer takes, then the step back, then closing; in a part that takes its own Escape
        // too, as the web's dialog doesn't look for `data-own-escape` (Radix hears Escape first, on the document).
        let on_escape = {
            let (on, back, close) = (
                self.on_escape_key_down.clone(),
                self.on_back.clone(),
                self.on_close.clone(),
            );
            Rc::new(
                move |key: &mut EscapeKey, window: &mut Window, cx: &mut App| {
                    if let Some(on) = &on {
                        on(key, window, cx);
                    }
                    if key.default_prevented() {
                        return true;
                    }
                    match &back {
                        Some(back) => back(window, cx),
                        None => close(window, cx),
                    }
                    true
                },
            )
        };
        let layer = kept.read(cx).layer.clone();
        match (open, layer) {
            (true, None) => {
                let layer = Layer::open(current_layer(), on_escape, window, cx);
                layer.traps_focus(&content, cx);
                let had = window.focused(cx);
                let before = (had.as_ref())
                    .and_then(|had| opener_of(had, window))
                    .or_else(|| given_back(window));
                let opener = had.map(|focus| focus.downgrade());
                kept.update(cx, |kept, _| {
                    kept.layer = Some(layer);
                    kept.opener = opener;
                    kept.before = before;
                });
                let (content, auto_focus) = (content.clone(), self.auto_focus.clone());
                after_frame(window, cx, move |window, cx| match auto_focus {
                    Some(focus) => focus.focus(window, cx),
                    // What took it as it was drawn keeps it, as an `autoFocus` in it does.
                    None if content.contains_focused(window, cx) => {}
                    None => focus_first_opened(&content, window, cx),
                });
            }
            (true, Some(layer)) => layer.on_escape(on_escape, cx),
            (false, Some(_)) => {
                let (opener, before) = kept.update(cx, |kept, _| {
                    kept.layer = None;
                    (kept.opener.take(), kept.before.take())
                });
                let return_focus = self.return_focus.clone();
                after_frame(window, cx, move |window, cx| {
                    give_back(opener, before, return_focus, window, cx);
                });
            }
            (false, None) => {}
        }
        let layer = kept.read(cx).layer.clone();
        if let Some(layer) = &layer {
            let (holding, close) = (props.holding, self.on_close.clone());
            layer.on_outside(Rc::new(move |event: &MouseDownEvent, window, cx| {
                // A right click, or a control click, outside doesn't close it, as Radix's modal dialog prevents it.
                let right = event.button == MouseButton::Right
                    || (event.button == MouseButton::Left && event.modifiers.control);
                if !holding && !right {
                    close(window, cx);
                }
            }));
        }

        let pop = Pop::sample((id.clone(), "pop"), open, window, cx);
        if !open {
            return WithOverlay::new(id.clone(), div().absolute(), None, tokens::Z_DIALOG);
        }
        let (scale, opacity) = (pop.scale, pop.opacity);

        let theme = super::retheme::page(cx);
        let viewport = window.viewport_size();
        let words = &words().kit.primitives.dialog;
        let heading = div()
            .id((id.clone(), "title"))
            .role(Role::Heading)
            .aria_level(2)
            .aria_label(props.title.clone())
            .text_size(px(15.))
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .line_height(Line::Times(1.35))
            .text_color(colour(theme.t_1))
            .child(props.title.clone())
            .observe();
        let head = match self.on_back.clone() {
            None => heading.into_any_element(),
            Some(back) => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .mt(px(-4.))
                .ml(px(-6.))
                .child(
                    BackButton::new(
                        (id.clone(), "back"),
                        self.back.clone().unwrap_or(words.back.into()),
                    )
                    .on_click(move |_, window, cx| back(window, cx)),
                )
                .child(heading)
                .into_any_element(),
        };
        // What was goes before what is comes, each where it stands.
        let (turn, was) = self.turning.unzip();
        let (old_title, was_tall, old_actions) = match was {
            Some(was) => (Some((was.title, was.back)), was.tall, was.actions),
            None => (None, props.tall, Vec::new()),
        };
        let words_show = turn.map_or((0., 1.), |turn| turn.words());
        let head = match old_title {
            None => head,
            Some((title, back)) => {
                let label = self.back.clone().unwrap_or(words.back.into());
                let title = div()
                    .text_size(px(15.))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .line_height(Line::Times(1.35))
                    .text_color(colour(theme.t_1))
                    .child(title);
                let old = match back {
                    false => title,
                    true => div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .mt(px(-4.))
                        .ml(px(-6.))
                        .child(BackButton::new("back", label))
                        .child(title),
                };
                div()
                    .relative()
                    .child(was_drawn("head-was", old, words_show.0).left_0())
                    .child(div().opacity(words_show.1).child(head))
                    .into_any_element()
            }
        };
        let body = (!self.children.is_empty()).then(|| {
            div()
                .mt(px(16.))
                .text_size(px(13.))
                .line_height(Line::Times(1.55))
                .text_color(colour(theme.t_2))
                .children(self.children)
        });
        // `.tall .actions { position: sticky }`: a tall dialog with buttons keeps them in sight, over its foot, as
        // what is above them scrolls.
        let stuck = props.tall && !self.actions.is_empty();
        let scrolled = window
            .use_keyed_state((id.clone(), "scrolled"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        // The bar runs down beside them too, and they end where what is above them does.
        let beside = match stuck && scrolled.max_offset().y > px(0.) {
            true => cx.scrollbar_room(window),
            false => px(0.),
        };
        let actions = (!self.actions.is_empty()).then(|| {
            div()
                .relative()
                .flex()
                .flex_none()
                .justify_end()
                .gap(px(8.))
                .when(!stuck, |actions| actions.mt(px(20.)))
                .when(props.tall, |actions| {
                    actions
                        .pt(px(12.))
                        .pb(px(18.))
                        .mb(px(-18.))
                        .mr(beside)
                        .bg(colour(theme.paper))
                })
                .when(!old_actions.is_empty(), |actions| {
                    let old = div().flex().gap(px(8.)).children(old_actions);
                    actions.child(
                        was_drawn("actions-was", old, words_show.0)
                            .right_0()
                            .when(props.tall, |was| was.top(px(12.))),
                    )
                })
                .children((self.actions.into_iter()).map(|action| match turn {
                    Some(_) => div().opacity(words_show.1).child(action).into_any_element(),
                    None => action,
                }))
        });
        let width = px(props.width).min(viewport.width - px(32.));
        let stands = |tall: bool| match tall {
            true => (0.07, 0.86),
            false => (0.18, 0.7),
        };
        let (mut top, most) = props.stands.unwrap_or(stands(props.tall));
        if let Some(turn) = turn.filter(|_| props.stands.is_none()) {
            top = turn.moves(stands(was_tall).0, top);
        }
        let max_height = viewport.height * most;
        let mut dialog = div()
            .id((id.clone(), "content"))
            .role(Role::Dialog)
            .aria_label(props.title.clone())
            .when_some(props.description.clone(), |dialog, description| {
                dialog.aria_description(description)
            })
            .track_focus(&content)
            // Focus goes round inside, as Radix's `FocusScope` with `loop` and `trapped`. Enter in a field
            // submits through the form it is in ([`Form`]), the field's own way.
            .on_tab(
                {
                    let content = content.clone();
                    move |back, window, cx| {
                        loop_tab(&content, back, window, cx);
                    }
                },
                cx,
            )
            .root_type(cx.theme())
            .flex()
            .flex_col()
            .w(width)
            .max_h(max_height)
            .px(px(22.))
            .pb(px(18.))
            .bg(colour(theme.paper))
            .border_1()
            .border_color(colour(theme.line_2))
            .rounded(px(14.))
            .shadow(shadows(theme.lift_dialog))
            .opacity(opacity);
        let description = props.description.clone().map(|description| {
            let drawn = match self.described {
                Some(drawn) => drawn,
                None => description.into_any_element(),
            };
            div()
                .mt(px(8.))
                .text_size(px(13.))
                .line_height(Line::Times(1.55))
                .text_color(colour(theme.t_2))
                .child(drawn)
        });
        dialog = match stuck {
            // The head and body scroll from the top to under the buttons, which are drawn over them (`UNDER`:
            // their box), and their margin above them scrolls too.
            true => dialog.overflow_hidden().child(
                div()
                    .id((id.clone(), "scroll"))
                    .flex()
                    .flex_col()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(&scrolled)
                    .mb(px(-UNDER))
                    // Out to the dialog's own edges, which are what cuts what scrolls: a control's focus ring at the
                    // end of a row stays whole.
                    .mx(px(-22.))
                    .px(px(22.))
                    .pt(px(20.))
                    .child(head)
                    .children(description)
                    .children(body)
                    .child(div().flex_none().h(px(20. + UNDER))),
            ),
            false => dialog
                .overflow_y_scroll()
                .pt(px(20.))
                // In a box of the same id as a tall one's, so growing tall keeps what is in it, and its focus.
                .child(
                    div()
                        .id((id.clone(), "scroll"))
                        .flex()
                        .flex_col()
                        .flex_none()
                        .child(head)
                        .children(description)
                        .children(body),
                ),
        }
        .children(actions);
        dialog.style().refine(&self.style);
        // `.dialog`'s own transform, which centres it: half its width back.
        let moves = crate::observe::Moves {
            opacity,
            scale,
            shift: [0., 0., -0.5, 0.],
            ..Default::default()
        };
        // Radix's dialog says nothing of being modal (no `aria-modal`): it hides the page instead, as this does.
        crate::observe::say(crate::observe::Said {
            modal: true,
            part: Some("dialog"),
            moves: Some(moves),
            ..Default::default()
        });
        let covers = crate::aria::Aria {
            covers: true,
            ..Default::default()
        };
        let dialog = crate::aria::AriaExt::aria(dialog, covers).observe();
        let goes = Goes {
            scale,
            opacity,
            shrinks: !crate::motion::reduced_motion(cx),
            across: -0.5,
            ..Goes::fading("dialog")
        };
        let dialog = modal_part(id.clone(), goes, dialog).into_any_element();
        let dialog = match self.on_submit.clone() {
            Some(submit) => Provide::new(Rc::new(Form { submit }), dialog).into_any_element(),
            None => dialog,
        };
        let top = viewport.height * top;
        let bounds_of = layer.clone();
        let overlay = div()
            .id((id.clone(), "overlay"))
            .absolute()
            .top_0()
            .left_0()
            .w(viewport.width)
            .h(viewport.height)
            // `.overlay`, the scrim, as the web's motion capture names it.
            .child(modal_part(
                id.clone(),
                Goes {
                    opacity,
                    ..Goes::fading("overlay")
                },
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .bg(colour(theme.scrim))
                    .opacity(opacity)
                    .part("overlay"),
            ))
            .child(
                div()
                    .absolute()
                    .top(top)
                    .left_0()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        scaled(
                            Measure {
                                child: dialog,
                                layer: bounds_of,
                            },
                            scale,
                        )
                        .origin(point(0.5, 0.5)),
                    ),
            )
            // The page under it takes no pointer while it is open.
            .occlude();
        // What opens inside it is opened from its layer.
        let overlay = InLayer::new(layer, overlay);
        // A portal leaves nothing where it was drawn from, nor a gap beside it.
        WithOverlay::new(
            id.clone(),
            div().absolute(),
            Some(overlay.into_any_element()),
            tokens::Z_DIALOG,
        )
    }
}

/// What was there, still, over nothing it could be pressed for: its own layer takes the press.
fn was_drawn(id: &'static str, was: impl IntoElement, shows: f32) -> gpui_kit::Div {
    let copy = div()
        .id(id)
        .relative()
        .opacity(shows)
        .child(was)
        .child(div().absolute().inset_0().occlude());
    div()
        .absolute()
        .top_0()
        .child(crate::observe::still_copy(copy.into_any_element()))
}

/// The dialog's box, kept as its layer's, where a press is inside it.
#[derive(IntoElement)]
struct Measure {
    child: AnyElement,
    layer: Option<Layer>,
}

impl RenderOnce for Measure {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let layer = self.layer;
        div().relative().child(self.child).child(
            gpui_kit::canvas(
                {
                    let layer = layer.clone();
                    move |bounds, window, _| {
                        if let Some(layer) = &layer {
                            layer.set_bounds(window.paint_scale().map_bounds(bounds));
                        }
                    }
                },
                move |_, _, window, _| {
                    if let Some(layer) = &layer {
                        layer.listen(window);
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::Duration;

    use gpui_kit::{
        IntoElement, Modifiers, MouseButton, ParentElement, SharedString, VisualTestContext,
        accesskit, div, point, px,
    };

    use super::Dialog;
    use crate::harness::{Count, after, app, click, frame, keys, nodes, open};
    use crate::primitives::{Button, Field, Select, SelectOption};

    fn named(
        role: accesskit::Role,
        name: &str,
        cx: &mut VisualTestContext,
    ) -> crate::observe::Node {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("a {role:?} named {name}"))
    }

    /// A tall dialog's buttons end where the fields above them do, whether a scrollbar takes room beside those or not.
    #[test]
    fn a_tall_dialogs_buttons_end_where_its_fields_do() {
        use gpui_kit::{ScrollbarLook, Scrollbars, Styled as _, div};
        for (tall, beside) in [(100., false), (4000., true)] {
            let mut app = app();
            app.update(|cx| {
                cx.set_scrollbars(Some(Scrollbars {
                    look: Some(ScrollbarLook::Classic),
                    size: gpui_kit::ScrollbarSize::Auto,
                    color: gpui_kit::ScrollbarColor {
                        thumb: gpui_kit::black(),
                        track: gpui_kit::white(),
                    },
                }));
            });
            let cx = open(&mut app, move |_, _| {
                Dialog::new("dialog", "Report a problem", |_, _| {})
                    .tall(true)
                    .child(Field::area("field").aria_label("What happened"))
                    .child(div().h(px(tall)))
                    .actions([crate::primitives::Button::new("send", "Send").into_any_element()])
                    .into_any_element()
            });
            after(Duration::from_millis(400), cx);
            let mut end = |role, name| named(role, name, cx).bounds.right();
            let send = end(accesskit::Role::Button, "Send");
            let field = end(accesskit::Role::MultilineTextInput, "What happened");
            assert_eq!(send, field, "{tall}");
            let dialog = end(accesskit::Role::Dialog, "Report a problem");
            assert_eq!(dialog - send > px(24.), beside);
        }
    }

    fn value(name: &str, cx: &mut VisualTestContext) -> String {
        named(accesskit::Role::TextInput, name, cx)
            .node
            .value()
            .unwrap_or_default()
            .to_string()
    }

    /// A dialog of two fields, as the app's window shows one, opened and settled.
    fn form(closed: &Count, submitted: &Count) -> &'static mut VisualTestContext {
        let app = Box::leak(Box::new(app()));
        let (closed, submitted) = (closed.clone(), submitted.clone());
        let cx = open(app, move |_, _| {
            let (closed, submitted) = (closed.clone(), submitted.clone());
            Dialog::new("naming", "Name it", move |_, _| closed.bump())
                .on_submit(move |_, _| submitted.bump())
                .child(Field::new("first").aria_label("First"))
                .child(Field::new("last").aria_label("Last"))
                .into_any_element()
        });
        after(Duration::from_secs(1), cx);
        cx
    }

    /// It grows tall as what it holds does, and the field being typed in keeps the focus and its words.
    #[test]
    fn growing_tall_keeps_the_field_in_use() {
        let tall = Count::default();
        let app = Box::leak(Box::new(app()));
        let grows = tall.clone();
        let cx = open(app, move |_, _| {
            Dialog::new("naming", "Name it", |_, _| {})
                .tall(grows.get() > 0)
                .actions([Button::new("go", "Go").into_any_element()])
                .child(Field::new("first").aria_label("First"))
                .into_any_element()
        });
        after(Duration::from_secs(1), cx);
        cx.simulate_input("a");
        tall.bump();
        cx.update(|window, _| window.refresh());
        after(Duration::from_secs(1), cx);
        cx.simulate_input("b");
        after(Duration::ZERO, cx);
        assert_eq!(value("First", cx), "ab");
    }

    /// In the app's window, whose Root binds Tab to its own moves, Tab and Shift-Tab go round inside a modal dialog.
    #[test]
    fn tab_goes_round_inside() {
        let (closed, submitted) = (Count::default(), Count::default());
        let cx = form(&closed, &submitted);
        // Focus is on the first field as it opens.
        cx.simulate_input("a");
        keys("tab", cx);
        cx.simulate_input("b");
        // From the last field, round to the first.
        keys("tab", cx);
        cx.simulate_input("c");
        keys("shift-tab", cx);
        cx.simulate_input("d");
        after(Duration::ZERO, cx);
        // Tab chooses what the field it lands in holds, as a browser's does, so typing replaces it.
        assert_eq!(value("First", cx), "c");
        assert_eq!(value("Last", cx), "d");
        assert_eq!(closed.get(), 0);
    }

    /// A button that says its name as it is pressed, which Enter does to the one that has the focus.
    fn says(
        name: &'static str,
        pressed: &Rc<RefCell<Vec<&'static str>>>,
    ) -> crate::primitives::Button {
        let pressed = pressed.clone();
        crate::primitives::Button::new(name, name)
            .on_click(move |_, _, _| pressed.borrow_mut().push(name))
    }

    /// A button that makes way for what it asked for takes the focus with it: Tab goes on inside, not to the page behind.
    #[test]
    fn tab_stays_inside_once_what_had_the_focus_is_gone() {
        let mut app = app();
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let heard = pressed.clone();
        let cx = open(&mut app, move |_, _| {
            let inside = match heard.borrow().is_empty() {
                true => vec!["Let phones in"],
                false => vec!["Copy", "Stop"],
            };
            let inside = inside.into_iter().map(|name| says(name, &heard));
            div()
                .child(says("Behind", &heard))
                .child(Dialog::new("dialog", "Pair a phone", |_, _| {}).children(inside))
                .into_any_element()
        });
        after(Duration::from_millis(400), cx);
        keys("enter", cx);
        cx.update(|window, _| window.refresh());
        after(Duration::from_millis(100), cx);
        keys("tab enter tab enter tab enter shift-tab enter", cx);
        assert_eq!(
            *pressed.borrow(),
            ["Let phones in", "Copy", "Stop", "Copy", "Stop"]
        );
    }

    /// Opened from a popover, which closes as it opens, it gives focus back to the popover's button.
    #[test]
    fn gives_focus_back_to_what_opened_the_popover_it_came_from() {
        use crate::primitives::{Button, Popover};
        let mut app = app();
        // Whether the popover is open, and the dialog.
        let asked = Rc::new(Cell::new((false, false)));
        let state = asked.clone();
        let cx = open(&mut app, move |_, _| {
            let (panel, dialog) = state.get();
            let (toggles, asks, closes) = (state.clone(), state.clone(), state.clone());
            let report = Button::new("report", "Report").on_click(move |_, window, _| {
                asks.set((false, true));
                window.refresh();
            });
            div()
                .child(
                    Popover::new("panel", Button::new("gear", "Settings"), "Quick settings")
                        .open(panel)
                        .on_open_change(move |open, window, _| {
                            toggles.set((open, toggles.get().1));
                            window.refresh();
                        })
                        .child(report),
                )
                .children(dialog.then(|| {
                    Dialog::new("dialog", "Report a problem", move |window, _| {
                        closes.set((false, false));
                        window.refresh();
                    })
                    .child(Field::new("what").aria_label("What happened"))
                }))
                .into_any_element()
        });
        // The dialog comes with the press, or once what it shows of the window has been read, as the popover goes.
        for waits in [0, 30, 60, 90, 120, 1000] {
            click(
                named(accesskit::Role::Button, "Settings", cx)
                    .bounds
                    .center(),
                cx,
            );
            after(Duration::from_millis(600), cx);
            click(
                named(accesskit::Role::Button, "Report", cx).bounds.center(),
                cx,
            );
            if waits > 0 {
                asked.set((false, false));
                cx.update(|window, _| window.refresh());
                after(Duration::from_millis(waits), cx);
                asked.set((false, true));
                cx.update(|window, _| window.refresh());
            }
            after(Duration::from_millis(600), cx);
            assert_eq!(asked.get(), (false, true));
            keys("escape", cx);
            after(Duration::from_millis(600), cx);
            assert_eq!(asked.get(), (false, false));
            // It has the focus again: Enter opens the popover.
            keys("enter", cx);
            assert_eq!(asked.get(), (true, false), "{waits}");
            keys("escape", cx);
            after(Duration::from_millis(600), cx);
        }
    }

    /// Opened from a menu, it gives focus back to the menu's button, whose tip stays away: the web's has no focus then.
    #[test]
    fn gives_focus_back_to_a_menus_button_without_its_tip() {
        use crate::foundations::IconName;
        use crate::primitives::{IconButton, Menu, MenuItem};
        let mut app = app();
        let asked = Rc::new(Cell::new(false));
        let state = asked.clone();
        let cx = open(&mut app, move |_, _| {
            let (asks, closes) = (state.clone(), state.clone());
            let delete = MenuItem::new("Delete…").on_select(move |_, window, _| {
                asks.set(true);
                window.refresh();
            });
            let button = IconButton::new("more", IconName::More, "More");
            div()
                .child(Menu::new("menu", button, "More").child(delete))
                .children(state.get().then(|| {
                    Dialog::new("dialog", "Delete it?", move |window, _| {
                        closes.set(false);
                        window.refresh();
                    })
                    .child(Field::new("why").aria_label("Why"))
                }))
                .into_any_element()
        });
        let more = named(accesskit::Role::Button, "More", cx).bounds.center();
        click(more, cx);
        after(Duration::from_millis(600), cx);
        let item = named(accesskit::Role::MenuItem, "Delete…", cx);
        click(item.bounds.center(), cx);
        after(Duration::from_millis(600), cx);
        assert!(asked.get());
        keys("escape", cx);
        after(Duration::from_millis(600), cx);
        assert!(!asked.get());
        let has =
            |role, cx: &mut VisualTestContext| nodes(cx).iter().any(|one| one.node.role() == role);
        assert!(!has(accesskit::Role::Tooltip, cx));
        // It has the focus all the same.
        keys("enter", cx);
        after(Duration::from_millis(600), cx);
        assert!(has(accesskit::Role::Menu, cx));
    }

    /// Enter in a field submits the form once (the web story asserts `toHaveBeenCalledOnce`).
    #[test]
    fn enter_in_a_field_submits_once() {
        let (closed, submitted) = (Count::default(), Count::default());
        let cx = form(&closed, &submitted);
        cx.simulate_input("Ada");
        keys("enter", cx);
        assert_eq!(submitted.get(), 1);
    }

    #[test]
    fn escape_closes_it() {
        let (closed, submitted) = (Count::default(), Count::default());
        let cx = form(&closed, &submitted);
        keys("escape", cx);
        assert_eq!(closed.get(), 1);
    }

    /// A press outside closes it; a right click, or a control click, outside doesn't, as Radix's modal dialog's.
    #[test]
    fn a_right_click_outside_leaves_it_open() {
        let (closed, submitted) = (Count::default(), Count::default());
        let cx = form(&closed, &submitted);
        let outside = point(px(4.), px(4.));
        cx.simulate_mouse_down(outside, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(outside, MouseButton::Right, Modifiers::none());
        cx.simulate_click(outside, Modifiers::control());
        after(Duration::ZERO, cx);
        assert_eq!(closed.get(), 0);
        click(outside, cx);
        assert_eq!(closed.get(), 1);
    }

    /// A select's list opened in a dialog and hanging past it is in the dialog's layer: a press on it chooses, and
    /// doesn't close the dialog.
    #[test]
    fn a_press_on_a_list_opened_inside_is_inside() {
        let (closed, chosen) = (Count::default(), Count::default());
        let app = Box::leak(Box::new(app()));
        let (shut, chose) = (closed.clone(), chosen.clone());
        let cx = open(app, move |_, _| {
            let (shut, chose) = (shut.clone(), chose.clone());
            let options = (1..=30)
                .map(|at| SelectOption {
                    value: SharedString::from(format!("{at}")),
                    label: SharedString::from(format!("Choice {at}")),
                    disabled: false,
                })
                .collect();
            Dialog::new("choosing", "Choose", move |_, _| shut.bump())
                .child(
                    Select::new("choice", options, Some("1".into()))
                        .label("Choice")
                        .on_change(move |_, _, _| chose.bump()),
                )
                .into_any_element()
        });
        after(Duration::from_secs(1), cx);
        let dialog = named(accesskit::Role::Dialog, "Choose", cx).bounds;
        let field = named(accesskit::Role::ComboBox, "Choice", cx).bounds;
        click(field.center(), cx);
        after(Duration::from_secs(1), cx);
        let hanging = nodes(cx)
            .into_iter()
            .find(|node| {
                node.node.role() == accesskit::Role::ListBoxOption
                    && node.bounds.top() > dialog.bottom()
            })
            .expect("a choice below the dialog");
        eprintln!(
            "HANG {:?} {:?} dialog {:?}",
            hanging.node.label(),
            hanging.bounds,
            dialog
        );
        click(hanging.bounds.center(), cx);
        after(Duration::from_secs(1), cx);
        for n in nodes(cx) {
            eprintln!(
                "AFTER {:?} {:?} {:?} {:?}",
                n.node.role(),
                n.node.label(),
                n.node.value(),
                n.bounds
            );
        }
        assert_eq!(closed.get(), 0);
        assert_eq!(chosen.get(), 1);
    }

    /// What is drawn of the parts of modals, there or going: how opaque each scrim is, and each box, with its size.
    fn modals(cx: &mut VisualTestContext) -> Vec<(&'static str, f32, f32)> {
        let parts = cx.update(|window, _| crate::observe::parts(window));
        let modal = parts
            .into_iter()
            .filter(|part| ["overlay", "dialog"].contains(&part.name));
        modal
            .map(|part| {
                let scale = part.moves.map_or(1., |moves| moves.scale);
                (part.name, part.opacity, scale)
            })
            .collect()
    }

    fn gone(cx: &mut VisualTestContext) -> usize {
        cx.update(|window, _| window.left_behind().len())
    }

    /// Dialogs that a place draws while they are asked for, and doesn't once they aren't.
    fn asked<'a>(
        app: &'a mut gpui_kit::TestAppContext,
        first: &[&'static str],
    ) -> (Rc<RefCell<Vec<&'static str>>>, &'a mut VisualTestContext) {
        let asked = Rc::new(RefCell::new(first.to_vec()));
        let state = asked.clone();
        let cx = open(app, move |_, _| {
            let dialogs = state.borrow().clone().into_iter().map(|id| {
                let closes = state.clone();
                Dialog::new(id, id, move |window, _| {
                    closes.borrow_mut().retain(|one| *one != id);
                    window.refresh();
                })
                .child(Button::new(id, format!("Do {id}")))
            });
            let page = div().child(Button::new("page", "Page"));
            page.children(dialogs).into_any_element()
        });
        after(Duration::from_millis(600), cx);
        (asked, cx)
    }

    fn change(cx: &mut VisualTestContext) {
        cx.update(|window, _| window.refresh());
        frame(cx);
    }

    /// Its place stops drawing it: its scrim and its box fade, the box back to what it grew from, and then nothing is left.
    /// What was live goes at once.
    #[test]
    fn fades_once_its_place_draws_it_no_more() {
        let mut app = app();
        let (asked, cx) = asked(&mut app, &["one"]);
        asked.borrow_mut().clear();
        change(cx);
        assert_eq!(gone(cx), 2, "its scrim and its box");
        let live = nodes(cx);
        assert!(
            live.iter().all(|node| node.node.label() != Some("Do one")),
            "nothing of it answers"
        );
        after(Duration::from_millis(40), cx);
        for (part, opacity, scale) in modals(cx) {
            assert!(opacity > 0. && opacity < 1., "{part} fades: {opacity}");
            assert_eq!(scale < 1., part == "dialog", "{part}: {scale}");
        }
        assert_eq!(modals(cx).len(), 2);
        after(Duration::from_millis(200), cx);
        assert_eq!(gone(cx), 0);
    }

    /// The page has the pointer while the copy fades over it.
    #[test]
    fn a_press_on_its_scrim_as_it_goes_is_the_pages() {
        let mut app = app();
        let pressed = Count::default();
        let shown = Rc::new(Cell::new(true));
        let (counts, state) = (pressed.clone(), shown.clone());
        let cx = open(&mut app, move |_, _| {
            let counts = counts.clone();
            div()
                .child(Button::new("page", "Page").on_click(move |_, _, _| counts.bump()))
                .children(state.get().then(|| Dialog::new("one", "One", |_, _| {})))
                .into_any_element()
        });
        after(Duration::from_millis(600), cx);
        shown.set(false);
        change(cx);
        after(Duration::from_millis(20), cx);
        assert_eq!(gone(cx), 2);
        let page = named(accesskit::Role::Button, "Page", cx).bounds.center();
        click(page, cx);
        assert_eq!(pressed.get(), 1);
    }

    #[test]
    fn one_handed_to_the_next_goes_at_once() {
        let mut app = app();
        let (asked, cx) = asked(&mut app, &["one"]);
        *asked.borrow_mut() = vec!["two"];
        change(cx);
        assert_eq!(gone(cx), 0);
    }

    #[test]
    fn one_that_opens_takes_the_place_of_one_going() {
        let mut app = app();
        let (asked, cx) = asked(&mut app, &["one"]);
        for next in ["two", "one"] {
            asked.borrow_mut().clear();
            change(cx);
            after(Duration::from_millis(30), cx);
            assert_eq!(gone(cx), 2);
            *asked.borrow_mut() = vec![next];
            change(cx);
            assert_eq!(gone(cx), 0, "{next}");
            after(Duration::from_millis(600), cx);
        }
    }

    #[test]
    fn one_that_goes_from_over_another_that_stays_fades_and_from_under_it_does_not() {
        let mut app = app();
        let (shown, cx) = asked(&mut app, &["under"]);
        for (stays, left) in [("under", 2), ("over", 0)] {
            *shown.borrow_mut() = vec!["under"];
            change(cx);
            after(Duration::from_millis(600), cx);
            *shown.borrow_mut() = vec!["under", "over"];
            change(cx);
            after(Duration::from_millis(600), cx);
            *shown.borrow_mut() = vec![stays];
            change(cx);
            assert_eq!(gone(cx), left, "{stays} stays");
            after(Duration::from_millis(600), cx);
        }
    }

    /// Closed as it still comes in, it goes from what it last showed: not from what was drawn at that very instant and never
    /// shown.
    #[test]
    fn closed_as_it_comes_in_it_goes_from_what_it_showed() {
        let mut app = app();
        let (asked, cx) = asked(&mut app, &[]);
        *asked.borrow_mut() = vec!["one"];
        change(cx);
        after(Duration::from_millis(30), cx);
        let showed = modals(cx);
        assert!(
            showed
                .iter()
                .all(|(_, opacity, _)| *opacity > 0. && *opacity < 1.)
        );
        after(Duration::from_millis(20), cx);
        let never_shown = modals(cx);
        asked.borrow_mut().clear();
        change(cx);
        let goes = modals(cx);
        assert_eq!(goes.len(), 2);
        // The box came in as opaque as the scrim.
        for (part, opacity, _) in goes {
            assert_eq!(opacity, showed[0].1, "{part}");
            assert!(never_shown[0].1 > opacity, "{part}");
        }
    }

    /// With less motion it only fades, as the web's does.
    #[test]
    fn with_less_motion_it_fades_as_large_as_it_is() {
        let mut app = app();
        app.update(|cx| cx.set_reduce_motion(true));
        let (asked, cx) = asked(&mut app, &["one"]);
        asked.borrow_mut().clear();
        change(cx);
        after(Duration::from_millis(40), cx);
        assert_eq!(gone(cx), 2);
        for (part, opacity, scale) in modals(cx) {
            assert!(opacity < 1., "{part}");
            assert_eq!(scale, 1., "{part}");
        }
    }
}
