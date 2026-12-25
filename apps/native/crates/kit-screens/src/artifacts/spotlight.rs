//! The field, and as you type, the best matches dropped under it: ↑ and ↓ move through them, Return opens the one lit,
//! Escape puts them away (and, with them away, clears the words). The cards behind narrow as it is typed in too. ⌘F,
//! Ctrl+F elsewhere, comes to it from anywhere on the view.

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _, HasPopup},
    css::{El, State, el},
    fonts::{Family, input_width},
    foundations::{Icon, IconName, keys, mod_key},
    observe::Observe as _,
    primitives::{Kbd, LineInput},
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, Entity, FocusHandle, Focusable as _, InteractiveElement as _, KeyDownEvent,
    MouseButton, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window,
    base::input::{InputEditorStyle, InputEvent, InputState},
    deferred, div,
    prelude::FluentBuilder as _,
};

use super::{
    Opens, STYLES, State as Kept, button, marked,
    rows::{ArtifactRow, glyph_of},
};

/// The field's own state: what is typed in it is the view's too.
pub(super) fn field(
    id: &ElementId,
    kept: &Entity<Kept>,
    window: &mut Window,
    cx: &mut App,
) -> (Entity<InputState>, FocusHandle) {
    let search: SharedString = words().kit.screens.artifacts.search.into();
    let line = window.use_keyed_state((id.clone(), "find"), cx, move |window, cx| {
        InputState::new(window, cx).placeholder(search)
    });
    let theme = cx.theme().tokens;
    line.update(cx, |input, cx| {
        input.set_editor_style(InputEditorStyle {
            foreground: colour(theme.t_1),
            muted_foreground: colour(theme.t_3),
            caret: colour(theme.t_1),
            selection: colour(theme.selection),
            ..InputEditorStyle::default()
        });
        input.set_disabled(false, cx);
    });
    if kept.read(cx).listening.is_none() {
        let weak = kept.downgrade();
        let listening = window.subscribe(&line, cx, move |line, event, window, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let typed = line.read(cx).value();
            if let Some(kept) = weak.upgrade() {
                kept.update(cx, |kept, cx| {
                    kept.typed = typed;
                    kept.away = false;
                    (kept.lit, kept.lit_on) = (0, None);
                    // A search started afresh puts the best match first again.
                    if kept.typed.trim().is_empty() {
                        kept.best_first = true;
                    }
                    cx.notify();
                });
            }
            window.refresh();
        });
        kept.update(cx, |kept, _| kept.listening = Some(listening));
    }
    let focus = line.read(cx).focus_handle(cx);
    (line, focus)
}

pub(super) fn spotlight(
    id: &ElementId,
    kept: &Entity<Kept>,
    line: &Entity<InputState>,
    found: &[ArtifactRow],
    open: Opens,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let t = &words().kit.screens.artifacts;
    let last = found.len().saturating_sub(1);
    let (typed, away, lit) = kept.update(cx, |kept, _| {
        let moved =
            (kept.lit_on.as_ref()).and_then(|on| found.iter().position(|row| row.id == *on));
        if moved.is_none() {
            kept.lit_on = None;
        }
        kept.lit = moved.unwrap_or(kept.lit).min(last);
        (kept.typed.clone(), kept.away, kept.lit)
    });
    let focus = &line.read(cx).focus_handle(cx);
    let focused = focus.contains_focused(window, cx);
    let typing = !typed.trim().is_empty();
    // Nothing found drops nothing: the cards say so, once.
    let dropped = focused && typing && !away && !found.is_empty();

    let on_key = {
        let (kept, line, open) = (kept.clone(), line.clone(), open.clone());
        let chosen = found.get(lit).cloned();
        let ids: Vec<SharedString> = found.iter().map(|row| row.id.clone()).collect();
        let light = move |kept: &Entity<Kept>, to: usize, cx: &mut App| {
            let on = ids.get(to).cloned();
            kept.update(cx, |kept, _| (kept.lit, kept.lit_on) = (to, on));
        };
        move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            match event.keystroke.key.as_str() {
                "escape" if dropped => kept.update(cx, |kept, _| kept.away = true),
                "escape" if !line.read(cx).value().is_empty() => {
                    line.update(cx, |line, cx| line.set_value("", window, cx));
                }
                "down" if dropped => light(&kept, (lit + 1).min(last), cx),
                "down" if typing => kept.update(cx, |kept, _| kept.away = false),
                "up" if dropped => light(&kept, lit.saturating_sub(1), cx),
                "enter" if dropped => {
                    if let Some(row) = &chosen {
                        open(row, window, cx);
                    }
                }
                _ => return,
            }
            window.prevent_default();
            cx.stop_propagation();
            window.refresh();
        }
    };
    let field = div()
        .id((id.clone(), "find-field"))
        .track_focus(focus)
        .role(Role::ComboBox)
        .aria_label(t.search)
        .aria_expanded(dropped)
        .when(!typed.is_empty(), |field| field.aria_value(typed.clone()))
        .aria_placeholder(t.search)
        .flex()
        .w_full()
        .items_center()
        .h_full()
        .cursor_text()
        .capture_key_down(on_key)
        .child(LineInput::new(line).spell_check(false))
        .aria(Aria {
            has_popup: Some(HasPopup::Listbox),
            ..Aria::default()
        })
        .observe();

    let to_field = focus.clone();
    let wide = input_width(Family::Sans, 20, 12.5, window.scale_factor());
    let mut search = el(&STYLES, "search")
        .tag("label")
        .state(State::FocusWithin, focused)
        .on(div()
            .id((id.clone(), "find-label"))
            .on_click(move |_, window, cx| window.focus(&to_field, cx)))
        .child(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Search).size(13.)),
        )
        .child(
            // An `<input>` is one line high, its own size's.
            El::new()
                .tag("input")
                .attr("type", "search")
                .style("height", "1.45em")
                // And as wide as twenty letters where nothing says how wide it is.
                .style("flex", format!("1 1 {wide}px"))
                .style("width", format!("{wide}px"))
                .element(field),
        );
    if !typed.is_empty() {
        let (line, to_field) = (line.clone(), focus.clone());
        search = search.child(
            button(
                el(&STYLES, "clear"),
                (id.clone(), "clear").into(),
                t.clear.into(),
                move |window, cx| {
                    cx.stop_propagation();
                    line.update(cx, |line, cx| line.set_value("", window, cx));
                    window.focus(&to_field, cx);
                },
                window,
                cx,
            )
            .glyph(Icon::new(IconName::Close).size(11.)),
        );
    } else if !focused {
        search = search.child(el(&STYLES, "searchKey").styling(Kbd::new(mod_key("F"))));
    }

    let mut spot = el(&STYLES, "spot").tag("span").child(search);
    if dropped {
        let mut list = el(&STYLES, "found")
            .on(div()
                .id((id.clone(), "found"))
                .role(Role::ListBox)
                .aria_label(t.found)
                .occlude())
            .observed();
        for (at, row) in found.iter().enumerate() {
            let on = at == lit;
            let (over, open, chosen) = (kept.clone(), open.clone(), row.clone());
            let pointed = row.id.clone();
            let mut facts = el(&STYLES, "foundFacts").tag("span");
            if !row.by.is_empty() {
                facts = facts.child(el(&STYLES, "foundBy").tag("span").text(row.by.clone()));
            }
            list = list.child(
                el(&STYLES, "foundRow")
                    .attr("aria-selected", if on { "true" } else { "false" })
                    .on(div()
                        .id((id.clone(), SharedString::from(format!("found-{}", row.id))))
                        .role(Role::ListBoxOption)
                        .aria_label(row.title.clone())
                        .aria_selected(on)
                        .on_mouse_move(move |_, window, cx| {
                            if over.read(cx).lit != at {
                                over.update(cx, |kept, _| {
                                    (kept.lit, kept.lit_on) = (at, Some(pointed.clone()));
                                });
                                window.refresh();
                            }
                        })
                        // A press opens; focus stays in the field, which owns the keys.
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(move |_, window, cx| open(&chosen, window, cx)))
                    .observed()
                    .child(
                        el(&STYLES, "foundGlyph")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .glyph(Icon::new(glyph_of(row.kind)).size(13.)),
                    )
                    .child(marked(
                        el(&STYLES, "foundTitle").tag("span"),
                        &row.title,
                        &typed,
                    ))
                    .child(facts.child(el(&STYLES, "foundWhen").tag("span").text(row.when.clone())))
                    .child(el(&STYLES, "foundKey").styling(Kbd::new(keys().enter))),
            );
        }
        // Over the cards under it, which are drawn after it.
        spot = spot.element(deferred(list).with_priority(althar_tokens::Z_POPOVER as usize));
    }
    spot
}
