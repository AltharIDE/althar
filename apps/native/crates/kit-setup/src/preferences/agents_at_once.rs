//! `AgentsAtOnce`: how many tasks' agents work at once on this machine, and why.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    control::{Pointer, focus_handle},
    css::{El, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, device::device},
    observe::{Observe as _, ObservePart as _},
    primitives::{AgentsWhy, LinkButton, fewer_words},
};
use althar_words::{args::Machine, words};
use gpui_kit::{
    AnyElement, App, Bounds, DispatchPhase, ElementId, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::{
    STYLES,
    rows::{SettingRow, SettingRows},
};
use crate::{
    said::{Bit, Said},
    setting_parts::in_settings_page,
};

/// The machine the default comes from: how many it runs at once by default, its memory in GB and its cores.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct AtOnceMachine {
    pub count: u32,
    pub memory: f64,
    pub cores: f64,
}

/// Fewer may work for now than the number says, and why.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FewerForNow {
    pub at_once: u32,
    pub why: AgentsWhy,
}

/// What a story's JSON gives the setting, beside its handler.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentsAtOnceProps {
    /// How many tasks' agents work at once now: the person's number, else the default.
    pub count: u32,
    /// Whether the person's own number is kept, as it may be the default's number too. Without it, a number other
    /// than the default is.
    #[serde(default)]
    pub own: Option<bool>,
    /// The default, and the machine it comes from.
    pub machine: AtOnceMachine,
    /// The most the person can choose.
    #[serde(default = "AgentsAtOnceProps::most")]
    pub most: u32,
    /// Fewer may work for now than the number says, while this computer is under load, and why.
    #[serde(default)]
    pub fewer: Option<FewerForNow>,
    /// Alone on a sheet of its own, as the quick settings have it: one plain line under its name, a step on the
    /// track for each number, and no scale under it, the default only its mark.
    #[serde(default)]
    pub compact: bool,
    /// Shown as it stands, unchangeable. Nothing moves or sends.
    #[serde(default)]
    pub disabled: bool,
}

impl AgentsAtOnceProps {
    fn most() -> u32 {
        16
    }
}

type Change = Rc<dyn Fn(Option<u32>, &mut Window, &mut App)>;

/// What is said of a number.
type Says = Rc<dyn Fn(u32) -> String>;

/// What the slider keeps: the number the thumb is held on, how many times it clicked into the default, and where its
/// track was drawn.
#[derive(Default)]
struct Kept {
    held: Option<u32>,
    clicks: u32,
    track: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// How many tasks' agents work at once on this machine, and why: a stepped track from one to the most, the default
/// from its memory and cores marked on it. The thumb clicks into the default as it passes; past it the track, the
/// number and the row's glyph warm, and the glyph breathes faster, the further it goes. A drag goes out once it is let
/// go. Of what runs now it says only that fewer may work for a while, and why, while that is so.
#[derive(IntoElement)]
pub struct AgentsAtOnce {
    id: ElementId,
    props: AgentsAtOnceProps,
    /// The machine it is about, as its lines name it: this computer, or the workspace's.
    machine: SharedString,
    /// What its line says of a number, where that isn't the kit's.
    note: Option<Says>,
    /// What the default's mark says, and what is said of a number beside it, where they aren't the kit's.
    mark: Option<(SharedString, Says)>,
    on_change: Option<Change>,
}

impl AgentsAtOnce {
    pub fn new(id: impl Into<ElementId>, props: AgentsAtOnceProps) -> AgentsAtOnce {
        AgentsAtOnce {
            id: id.into(),
            props,
            machine: device().this.into(),
            note: None,
            mark: None,
            on_change: None,
        }
    }

    /// What its line says of a number, in place of the kit's.
    pub fn note(mut self, note: impl Fn(u32) -> String + 'static) -> AgentsAtOnce {
        self.note = Some(Rc::new(note));
        self
    }

    /// What the default's mark says, and what a screen reader is told of a number, in place of the kit's.
    pub fn mark(
        mut self,
        mark: impl Into<SharedString>,
        value: impl Fn(u32) -> String + 'static,
    ) -> AgentsAtOnce {
        self.mark = Some((mark.into(), Rc::new(value)));
        self
    }

    /// About another machine than this computer: a workspace's, by its name.
    pub fn about(mut self, machine: impl Into<SharedString>) -> AgentsAtOnce {
        self.machine = machine.into();
        self
    }

    /// A number of their own; `None` goes back to the default, as does the default's own number.
    pub fn on_change(
        mut self,
        on: impl Fn(Option<u32>, &mut Window, &mut App) + 'static,
    ) -> AgentsAtOnce {
        self.on_change = Some(Rc::new(on));
        self
    }
}

fn js(number: f64) -> String {
    format!("{number}")
}

impl AgentsAtOnce {
    fn row(self, window: &mut Window, cx: &mut App) -> SettingRow {
        let t = words().kit.setup.agents_at_once(&self.machine);
        let id = self.id;
        let AgentsAtOnceProps {
            count,
            own: kept_own,
            machine,
            most,
            fewer,
            compact,
            disabled,
        } = self.props;
        let (on_change, own_note, own_mark) = (self.on_change, self.note, self.mark);
        let kept = window.use_keyed_state((id.clone(), "slider"), cx, |_, _| Kept::default());
        let (held, clicks, track) = {
            let kept = kept.read(cx);
            (kept.held, kept.clicks, kept.track.clone())
        };
        let n = held.unwrap_or(count);
        let own = match held {
            None => kept_own.unwrap_or(n != machine.count),
            Some(_) => n != machine.count,
        };
        let heat = (f64::from(n) - f64::from(machine.count))
            / f64::from(most.saturating_sub(machine.count).max(1));
        let heat = heat.clamp(0., 1.);
        let words_machine = Machine {
            count: f64::from(machine.count),
            memory: machine.memory,
            cores: machine.cores,
        };
        // At the number, not while the thumb is held: fewer for now, where it is fewer than this number.
        let now = fewer
            .filter(|fewer| held.is_none() && fewer.at_once < count)
            .map(|fewer| fewer_words(fewer.at_once, fewer.why));
        let at = move |v: u32| {
            format!(
                "{}%",
                js((f64::from(v) - 1.) / f64::from(most.saturating_sub(1).max(1)) * 100.)
            )
        };
        let clamp = move |v: i64| v.clamp(1, i64::from(most)) as u32;
        // The thumb clicks as it comes into the default from another number.
        let show = {
            let kept = kept.clone();
            move |next: u32, n: u32, cx: &mut App| {
                if next == machine.count && n != machine.count {
                    kept.update(cx, |kept, _| kept.clicks += 1);
                }
            }
        };
        let send = {
            let on_change = on_change.clone();
            move |next: u32, window: &mut Window, cx: &mut App| {
                if (next != count || (next == machine.count && kept_own == Some(true)))
                    && let Some(on) = &on_change
                {
                    on((next != machine.count).then_some(next), window, cx);
                }
            }
        };
        let from = {
            let track = track.clone();
            move |x: Pixels, n: u32| {
                let Some(bounds) = track
                    .get()
                    .filter(|bounds| bounds.size.width > Pixels::ZERO)
                else {
                    return n;
                };
                let raw = 1.
                    + f64::from(f32::from(x - bounds.origin.x) / f32::from(bounds.size.width))
                        * f64::from(most.saturating_sub(1));
                // The default pulls the thumb in as it passes.
                if (raw - f64::from(machine.count)).abs() < 0.6 {
                    return machine.count;
                }
                clamp(raw.round() as i64)
            }
        };
        let hold = {
            let (kept, show) = (kept.clone(), show.clone());
            move |next: u32, cx: &mut App| {
                let n = kept.read(cx).held.unwrap_or(count);
                show(next, n, cx);
                kept.update(cx, |kept, cx| {
                    kept.held = Some(next);
                    cx.notify();
                });
            }
        };

        let heat_style = js(heat);
        let said = now.unwrap_or_else(|| match compact {
            true => t.short.clone(),
            false => match &own_note {
                Some(note) => note(n),
                None => t.note(f64::from(n), &words_machine),
            },
        });
        let note = match own && held.is_none() && !disabled {
            false => Said::Words(said.into()),
            true => {
                let (show, on_change) = (show.clone(), on_change.clone());
                Said::Line(vec![
                    Bit::Words(format!("{said} ").into()),
                    Bit::Inline(
                        el(&STYLES, "reset")
                            .tag("button")
                            // `.reset { font-size: inherit }`: the line's own size (`.rowLine`'s 12px), which a
                            // style given to a component can't say, as it only sets what it names.
                            .style("font-size", "12px")
                            .styling(
                                LinkButton::new((id.clone(), "reset"), t.reset.clone()).on_click(
                                    move |_, window, cx| {
                                        show(machine.count, n, cx);
                                        if let Some(on) = &on_change {
                                            on(None, window, cx);
                                        }
                                    },
                                ),
                            )
                            .into_any_element(),
                    ),
                ])
            }
        };

        // The fill's gradient and the thumb's edge mix their colours by the heat, in `calc()`s of `var(--heat)` the
        // kit's CSS doesn't work out inside a gradient's stop or a border's colour: they are worked out here, from the
        // module's own formulas, and given as each element's own style.
        let fill = match heat > 0. {
            false => "var(--ink-fill)".to_owned(),
            true => format!(
                "linear-gradient(90deg, var(--ink-fill) 0%, var(--ink-fill) {}%, color-mix(in srgb, var(--warm) {}%, var(--danger)) 100%)",
                js(100. - heat * 100.),
                js(45. + heat * 55.),
            ),
        };
        // `.clicked`'s ink edge, which this style, given to the thumb itself, would otherwise cover.
        let clicked = !own && clicks > 0;
        let edge = match heat > 0. {
            false if clicked => "1px solid var(--ink-fill)".to_owned(),
            false => "1px solid var(--line-3)".to_owned(),
            true => format!(
                "1px solid color-mix(in srgb, var(--warm) {}%, var(--line-3))",
                js(heat * 100.)
            ),
        };
        // `.fill`'s `transition: width 120ms ease-out` and `.thumb`'s `left 120ms ease-out`, between shares of the
        // track: the engine eases neither a share of a width nor an inset, so where they are on the way to the
        // number is worked out here, on the kit's clock (and at once with less motion).
        let glided = at(n);
        let track_id: ElementId = (id.clone(), "track").into();
        let focus = focus_handle(&track_id, window, cx);
        let pointer = Pointer::read(
            &track_id,
            &focus,
            forced::take(Kind::new("div").role("slider")),
            window,
            cx,
        );
        // Follows the pointer while the thumb is held, wherever it goes, and lets go where the button does.
        let follow = {
            let (kept, hold, from, send, track) = (
                kept.clone(),
                hold.clone(),
                from.clone(),
                send.clone(),
                track.clone(),
            );
            canvas(
                move |bounds, _, _| track.set(Some(bounds)),
                move |_, _, window, _| {
                    let (moving, hold, from) = (kept.clone(), hold.clone(), from.clone());
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        if let Some(held) = moving.read(cx).held {
                            hold(from(event.position.x, held), cx);
                        }
                    });
                    let (ending, send) = (kept.clone(), send.clone());
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                            return;
                        }
                        let Some(held) = ending.read(cx).held else {
                            return;
                        };
                        ending.update(cx, |kept, cx| {
                            kept.held = None;
                            cx.notify();
                        });
                        send(held, window, cx);
                    });
                },
            )
            .absolute()
            .size_full()
        };
        let mut host = div()
            .id(track_id.clone())
            .role(Role::Slider)
            .aria_label(t.title.clone())
            .aria_min_numeric_value(1.)
            .aria_max_numeric_value(f64::from(most))
            // Its value is its number, as Chromium's tree gives a slider's; what the web says of it beside
            // (`aria-valuetext`: the number and that it is the default) has no place of its own in AccessKit's node.
            .aria_numeric_value(f64::from(n));
        if !disabled {
            let (press_hold, press_from) = (hold.clone(), from.clone());
            let (key_kept, key_show, key_send) = (kept.clone(), show.clone(), send.clone());
            host = host
                .track_focus(&focus.clone().tab_stop(true))
                .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                    press_hold(press_from(event.position.x, n), cx);
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let n = i64::from(key_kept.read(cx).held.unwrap_or(count));
                    let next = match event.keystroke.key.as_str() {
                        "right" | "up" => n + 1,
                        "left" | "down" => n - 1,
                        "home" => 1,
                        "end" => i64::from(most),
                        _ => return,
                    };
                    cx.stop_propagation();
                    let next = clamp(next);
                    key_show(next, n as u32, cx);
                    key_send(next, window, cx);
                    window.refresh();
                });
        }
        let mut track = el(&STYLES, "track")
            .attr("role", "slider")
            // What the web says of its value beside the number: read by what asks for the attribute.
            .attr(
                "aria-valuetext",
                match &own_mark {
                    Some((_, value)) => value(n),
                    None => t.value(f64::from(n), &words_machine),
                },
            )
            .when(disabled, |track| {
                track
                    .attr("aria-disabled", "true")
                    .attr("data-disabled", "")
            })
            .id(track_id)
            .pointer(pointer)
            .on(host)
            .finish(|track| track.observe().into_any_element())
            .child(
                el(&STYLES, "rail").child(
                    el(&STYLES, "fill")
                        .on(div().id((id.clone(), "fill")))
                        // Named as the web's motion names it, by its class: it grows and shrinks to the number.
                        .finish(|fill| fill.part("fill").into_any_element())
                        .style("width", glided.clone())
                        .style("background", fill),
                ),
            );
        if compact {
            track = track.child(
                el(&STYLES, "steps")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .children((1..=most).map(|step| {
                        el(&STYLES, "step")
                            .tag("i")
                            .when(step <= n, |one| one.class(&STYLES, "stepIn"))
                            .style("left", at(step))
                    })),
            );
        }
        track = track
            .child(
                el(&STYLES, "atDefault")
                    .tag("span")
                    .style("left", at(machine.count)),
            )
            .child(
                // Made anew at each click, as the web's `key={clicks}`: its click plays again.
                el(&STYLES, "thumb")
                    .tag("span")
                    .when(held.is_some(), |thumb| thumb.class(&STYLES, "held"))
                    .when(clicked, |thumb| thumb.class(&STYLES, "clicked"))
                    .on(div().id((id.clone(), SharedString::from(format!("thumb-{clicks}")))))
                    // The web lists the one made anew as its own, not as the one before it moved.
                    .finish(move |thumb| {
                        thumb
                            .keyed_part("thumb", &clicks.to_string())
                            .into_any_element()
                    })
                    .style("left", glided)
                    .style("border", edge),
            )
            .element(follow);
        let mut slider = el(&STYLES, "slider")
            .style("--heat", heat_style.clone())
            .child(track);
        if !compact {
            // The default at an end of the scale stands for that end's number.
            let end = |shown: bool, number: u32| {
                let end = El::new().tag("span");
                match shown {
                    true => end.text(number.to_string()),
                    false => end,
                }
            };
            slider = slider.child(
                el(&STYLES, "scale")
                    .attr("aria-hidden", "true")
                    .child(end(machine.count != 1, 1))
                    .child(
                        el(&STYLES, "mark")
                            .tag("span")
                            .when(machine.count == 1, |mark| mark.class(&STYLES, "markStart"))
                            .when(machine.count == most, |mark| mark.class(&STYLES, "markEnd"))
                            .style("left", at(machine.count))
                            .text(match &own_mark {
                                Some((mark, _)) => mark.clone(),
                                None => t.mark(&words_machine).into(),
                            }),
                    )
                    .child(end(machine.count != most, most)),
            );
        }
        let glyph = el(&STYLES, "breathe")
            .tag("span")
            .on(div().id((id.clone(), "breathe")))
            // Named as the web's motion names it, by its class: its colour warms and cools with the number.
            .finish(|glyph| glyph.part("breathe").into_any_element())
            .style("--heat", heat_style.clone())
            .style("--speed", format!("{}s", js(2.8 - heat * 2.1)))
            // At the default and under it the breath draws nothing (a shadow no wider than 0, of no colour), so it
            // isn't run: an animation that never ends asks for a frame for ever.
            .when(heat <= 0., |glyph| glyph.style("animation", "none"))
            .glyph(Icon::new(IconName::Agents).size(15.));
        let value: AnyElement = el(&STYLES, "value")
            .tag("span")
            .style("--heat", heat_style)
            // `.value { min-width: 2ch }`: the engine reads no `ch`, so the same measure in px (2 × the 0 of its
            // font at 22px, semibold, as "11" is wide).
            .style("min-width", "28.34px")
            // `.value`'s colour, mixed by the heat as the fill's and the thumb's edge are.
            .when(heat > 0., |value| {
                value.style(
                    "color",
                    format!(
                        "color-mix(in srgb, var(--warm) {}%, var(--t-1))",
                        js(heat * 100.)
                    ),
                )
            })
            .attr("aria-hidden", "true")
            .text(n.to_string())
            .into_any_element();
        let mut row = SettingRow::new(id, t.title.clone(), move |_, _, _| value)
            .note(note)
            .glyph(glyph)
            .under(slider);
        if compact {
            row = row.class(&STYLES, "compact");
        }
        row
    }
}

impl RenderOnce for AgentsAtOnce {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.row(window, cx).into_el(in_settings_page(), window, cx)
    }
}

impl SettingRows for AgentsAtOnce {
    fn rows(self: Box<Self>, page: bool, window: &mut Window, cx: &mut App) -> Vec<El> {
        vec![self.row(window, cx).into_el(page, window, cx)]
    }
}

// Not said here, from `AgentsAtOnce.test.tsx` and `PreferencesEdges.test.tsx`:
// - "lets go of a drag that is cancelled without sending it": the web's `pointercancel`, which GPUI's windows have
//   no event for (a press ends where its button is let go).
// - "keeps the number it has under a press, and sends nothing for it" (before its track is laid out): jsdom's
//   element with no box; a track GPUI can press has been drawn, and so measured.
// - "TaskFolders where only the person removes them" is `TaskFolders`' own, beside it.
#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::{foundations::device::device, observe::Node};
    use gpui_kit::{
        IntoElement, Modifiers, MouseButton, ParentElement as _, Pixels, Point, Role, Styled as _,
        VisualTestContext, div, point, px,
    };
    use serde_json::json;

    use super::{AgentsAtOnce, AgentsAtOnceProps};
    use crate::harness::{app, click, frame, keys, nodes, open};

    type Heard = Rc<RefCell<Vec<Option<u32>>>>;

    /// The setting for a machine whose default is four, of 16 GB and ten cores, with `more` over a count of four.
    fn props(more: serde_json::Value) -> AgentsAtOnceProps {
        let mut props = json!({ "count": 4, "machine": { "count": 4, "memory": 16, "cores": 10 } });
        for (key, value) in more.as_object().expect("an object") {
            props[key] = value.clone();
        }
        serde_json::from_value(props).expect("the setting's props read")
    }

    fn shown(
        app: &mut gpui_kit::TestAppContext,
        props: AgentsAtOnceProps,
    ) -> (&mut VisualTestContext, Heard) {
        // The keys that move focus (Tab) are the kit's own bindings.
        let heard = Heard::default();
        let said = heard.clone();
        let cx = open(app, move |_, _| {
            let said = said.clone();
            div()
                .w(px(420.))
                .child(
                    AgentsAtOnce::new("at-once", props.clone())
                        .on_change(move |count, _, _| said.borrow_mut().push(count)),
                )
                .into_any_element()
        });
        (cx, heard)
    }

    fn slider(cx: &mut VisualTestContext) -> Node {
        nodes(cx)
            .into_iter()
            .find(|node| {
                node.node.role() == Role::Slider && node.node.label() == Some("Agents at once")
            })
            .expect("the slider")
    }

    fn now(cx: &mut VisualTestContext) -> Option<f64> {
        slider(cx).node.numeric_value()
    }

    /// Where the web's tests press: `x` of a 150px track from 0, so the number is 1 + x/10.
    fn at(x: f32, cx: &mut VisualTestContext) -> Point<Pixels> {
        let bounds = slider(cx).bounds;
        point(
            bounds.origin.x + bounds.size.width * (x / 150.),
            bounds.center().y,
        )
    }

    fn down(x: f32, cx: &mut VisualTestContext) {
        let at = at(x, cx);
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        frame(cx);
    }

    fn drag(x: f32, cx: &mut VisualTestContext) {
        let at = at(x, cx);
        cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::none());
        frame(cx);
    }

    fn up(cx: &mut VisualTestContext) {
        let at = at(75., cx);
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        frame(cx);
    }

    fn button(cx: &mut VisualTestContext, name: &str) -> Option<Node> {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.label() == Some(name) && node.node.role() != Role::Slider)
    }

    /// The words the last frame painted, one line each.
    fn painted(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        })
    }

    // "shows the number under the pointer while dragging and sends it once the pointer is let go"
    // (`AgentsAtOnce.test.tsx`).
    #[test]
    fn shows_the_number_under_the_pointer_while_dragging_and_sends_it_once_the_pointer_is_let_go() {
        let mut app = app();
        let (cx, heard) = shown(&mut app, props(json!({})));
        down(100., cx);
        assert_eq!(now(cx), Some(11.));
        drag(150., cx);
        assert_eq!(now(cx), Some(16.));
        assert!(heard.borrow().is_empty());
        up(cx);
        assert_eq!(*heard.borrow(), [Some(16)]);
    }

    // "pulls the thumb into the default as it passes, and sends null for it".
    #[test]
    fn pulls_the_thumb_into_the_default_as_it_passes_and_sends_none_for_it() {
        let mut app = app();
        let (cx, heard) = shown(&mut app, props(json!({ "count": 8 })));
        down(33., cx);
        assert_eq!(now(cx), Some(4.));
        up(cx);
        assert_eq!(*heard.borrow(), [None]);
    }

    // "stays within one and the most, and sends nothing when the number did not change". The web's press lands on
    // the slider wherever it is said to be; here it lands on the track's start, and is dragged out past it.
    #[test]
    fn stays_within_one_and_the_most_and_sends_nothing_when_the_number_did_not_change() {
        let mut app = app();
        let (cx, heard) = shown(&mut app, props(json!({})));
        down(0., cx);
        drag(-40., cx);
        assert_eq!(now(cx), Some(1.));
        drag(30., cx);
        drag(400., cx);
        assert_eq!(now(cx), Some(16.));
        drag(33., cx);
        up(cx);
        assert!(heard.borrow().is_empty());
    }

    // "offers the way back to the default, and sends null for it", and "says nothing of it when the default is what
    // is in use".
    #[test]
    fn kept_at_the_defaults_own_number_offers_the_way_back_to_the_default_and_sends_none_for_it() {
        let mut app = app();
        let (cx, heard) = shown(&mut app, props(json!({ "own": true })));
        let reset = button(cx, "Use the default").expect("the way back");
        click(reset.bounds.center(), cx);
        assert_eq!(*heard.borrow(), [None]);

        let mut app = crate::harness::app();
        let (cx, _) = shown(&mut app, props(json!({ "own": false })));
        assert!(button(cx, "Use the default").is_none());
    }

    // "sends null for a release on the same number".
    #[test]
    fn sends_none_for_a_release_on_the_same_number() {
        let mut app = app();
        let (cx, heard) = shown(&mut app, props(json!({ "own": true })));
        down(33., cx);
        up(cx);
        assert_eq!(*heard.borrow(), [None]);
    }

    // "says one plain line whatever the number, a step for each number, and no scale", and "still says which number
    // is the default, to a screen reader".
    #[test]
    fn compact_says_one_plain_line_whatever_the_number_a_step_for_each_number_and_no_scale() {
        let mut app = app();
        let (cx, _) = shown(&mut app, props(json!({ "compact": true, "count": 9 })));
        let said = painted(cx);
        assert!(said.iter().any(|line| line == "The rest wait their turn"));
        assert!(
            said.iter()
                .all(|line| !line.contains("well past") && !line.contains("a little more"))
        );
        let mark = format!("4 · {}", device().this);
        assert!(said.iter().all(|line| *line != mark));
        let classed = |cx: &mut VisualTestContext, class: &str| {
            cx.update(|window, _| althar_kit::observe::dom(window))
                .iter()
                .filter(|element| element.classes.iter().any(|one| one == class))
                .count()
        };
        assert_eq!(classed(cx, "step"), 16);
        // The steps filled are the ones up to the number.
        assert_eq!(classed(cx, "stepIn"), 9);

        let mut app = crate::harness::app();
        let (cx, _) = shown(&mut app, props(json!({ "compact": true })));
        let said = cx
            .update(|window, _| althar_kit::observe::dom(window))
            .into_iter()
            .find_map(|element| {
                element
                    .attrs
                    .iter()
                    .find(|(name, _)| name == "aria-valuetext")
                    .map(|(_, value)| value.to_string())
            });
        assert_eq!(said, Some(format!("4, {}’s default", device().this)));
    }

    // "offers the way back to the default, after its line".
    #[test]
    fn compact_offers_the_way_back_to_the_default_after_its_line() {
        let mut app = app();
        let (cx, heard) = shown(&mut app, props(json!({ "compact": true, "count": 7 })));
        let reset = button(cx, "Use the default").expect("the way back");
        click(reset.bounds.center(), cx);
        assert_eq!(*heard.borrow(), [None]);
    }

    // "names the default at an end of the scale once, not that end’s number too".
    #[test]
    fn names_the_default_at_an_end_of_the_scale_once_not_that_ends_number_too() {
        for count in [1, 16] {
            let mut app = app();
            let (cx, _) = shown(
                &mut app,
                props(
                    json!({ "count": count, "machine": { "count": count, "memory": 8, "cores": 8 } }),
                ),
            );
            let said = painted(cx);
            let mark = format!("{count} · {}", device().this);
            assert_eq!(said.iter().filter(|line| **line == mark).count(), 1);
            // Only the big number shows it; the scale's end is left empty.
            let number = count.to_string();
            assert_eq!(said.iter().filter(|line| **line == number).count(), 1);
        }
    }

    // "takes no focus, key or press, and offers no reset, where the machine it is about takes no change from here".
    #[test]
    fn unchangeable_takes_no_focus_key_or_press_and_offers_no_reset() {
        let mut app = app();
        let (cx, heard) = shown(
            &mut app,
            props(json!({ "count": 6, "own": true, "disabled": true })),
        );
        let disabled = cx
            .update(|window, _| althar_kit::observe::dom(window))
            .iter()
            .any(|element| {
                element
                    .attrs
                    .iter()
                    .any(|(name, value)| name == "aria-disabled" && value == "true")
            });
        assert!(disabled);
        // Neither Tab nor a press gives it the focus an arrow would move it from.
        keys("tab right", cx);
        down(100., cx);
        up(cx);
        keys("right", cx);
        assert_eq!(now(cx), Some(6.));
        assert!(heard.borrow().is_empty());
        assert!(nodes(cx).iter().all(|node| {
            !node
                .node
                .label()
                .is_some_and(|name| name.to_lowercase().contains("default"))
        }));
    }

    // "takes no move or release that a press didn’t start, and no key that isn’t a step" (`PreferencesEdges.test.tsx`).
    #[test]
    fn takes_no_move_or_release_that_a_press_didnt_start_and_no_key_that_isnt_a_step() {
        let mut app = app();
        let (cx, heard) = shown(&mut app, props(json!({ "count": 6 })));
        drag(140., cx);
        up(cx);
        // A press let go on the number it has gives it the focus, and sends nothing.
        down(50., cx);
        up(cx);
        keys("pageup", cx);
        assert_eq!(now(cx), Some(6.));
        assert!(heard.borrow().is_empty());
        // A step is taken, so the key before it reached the slider and was passed over.
        keys("right", cx);
        assert_eq!(*heard.borrow(), [Some(7)]);
    }
}
