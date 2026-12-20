//! A task's conversation (the renderer's `features/task`, its Talk face): its title, its thread's items as text in a
//! list that draws only what is on show, the earlier pages read as the person scrolls back to the top, and a composer
//! that sends to the task's lead, its message shown at once as on its way.

use std::rc::Rc;

use althar_store::wire::{CollectionKey, Failure};
use althar_words::{args::KitComposerComposerKeys, words};
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, ListAlignment, ListOffset, ListScrollEvent, ListState, ParentElement, Render,
    Role, SharedString, StatefulInteractiveElement, Styled, Subscription, Task, TestSupportExt,
    WeakEntity, Window, div, list, px,
};

use super::live::{Holds, Live};
use super::style::{self, EDGE, GAP, colour, theme};
use crate::models::{Composer, Earlier, ItemRow, ThreadView, Who, thread_view};

/// How far beyond what shows the list draws, so a row scrolled to is already laid out.
const OVERDRAW: f32 = 400.0;

pub struct ThreadScreen {
    thread_id: String,
    live: Entity<Live>,
    holds: Holds,
    shown: bool,
    view: ThreadView,
    /// The rows as the list was last told them, to tell it only what changed.
    rows: Rc<Vec<ItemRow>>,
    list: ListState,
    earlier: Earlier,
    /// The top of the thread is on show: the next earlier page is read, where there is one.
    at_top: bool,
    composer: Composer,
    focus: FocusHandle,
    _observing: Subscription,
    _reading: Option<Task<()>>,
}

impl ThreadScreen {
    pub fn new(
        thread_id: String,
        live: Entity<Live>,
        cx: &mut Context<ThreadScreen>,
    ) -> ThreadScreen {
        let workspace = live.read(cx).workspace().clone();
        let list = ListState::new(0, ListAlignment::Bottom, px(OVERDRAW));
        let me = cx.entity().downgrade();
        list.set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
            let at_top = event.visible_range.start == 0;
            let _ = me.update(cx, |this: &mut ThreadScreen, cx| this.scrolled(at_top, cx));
        });
        let observing = cx.observe(&live, |this: &mut ThreadScreen, _, cx| this.refresh(cx));
        let mut screen = ThreadScreen {
            thread_id,
            live,
            holds: Holds::new(workspace),
            shown: false,
            view: ThreadView::default(),
            rows: Rc::new(Vec::new()),
            list,
            earlier: Earlier::default(),
            at_top: false,
            composer: Composer::default(),
            focus: cx.focus_handle(),
            _observing: observing,
            _reading: None,
        };
        screen.refresh(cx);
        screen
    }

    pub fn thread_id(&self) -> &str {
        &self.thread_id
    }

    fn key(&self) -> CollectionKey {
        CollectionKey::items(self.thread_id.clone())
    }

    /// It shows, or no longer does: it holds its thread while it shows, and lets it go as it hides, kept as it was.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<ThreadScreen>) {
        self.shown = shown;
        let wanted = if shown { vec![self.key()] } else { Vec::new() };
        self.holds.set(wanted, cx);
        self.refresh(cx);
    }

    /// Read ahead, as the person reaches for it: held until read, then let go, and kept.
    pub fn read_ahead(&mut self, cx: &mut Context<ThreadScreen>) {
        if self.shown {
            return;
        }
        let workspace = self.live.read(cx).workspace().clone();
        let key = self.key();
        let hold = workspace.synced().hold(key.clone());
        cx.spawn(async move |_, _| {
            hold.await;
            workspace.synced().release(&key);
        })
        .detach();
    }

    /// Whether it draws as itself: its thread read, or failed, or missing.
    pub fn ready(&self) -> bool {
        self.view.ready
    }

    /// Whether all of the thread is held, and the earliest page isn't being read.
    pub fn whole(&self) -> bool {
        self.view.whole
    }

    pub fn reading_earlier(&self) -> bool {
        self.earlier.reading()
    }

    /// Whether the last earlier page failed to read.
    pub fn earlier_failed(&self) -> bool {
        self.earlier.failed().is_some()
    }

    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    pub fn list(&self) -> &ListState {
        &self.list
    }

    /// The view again, from the store as it is now: the list told what changed.
    fn refresh(&mut self, cx: &mut Context<ThreadScreen>) {
        let workspace = self.live.read(cx).workspace().clone();
        let synced = workspace.synced();
        let snapshot = synced.snapshot();
        let (thread, pressed) = {
            let store = synced.store();
            let screens = store.screens();
            (
                screens.thread(&self.thread_id).read(&snapshot),
                screens.presses_held().read(&snapshot),
            )
        };
        let view = thread_view(&self.thread_id, &thread, &snapshot, &pressed);
        if view == self.view {
            return;
        }
        self.splice(&view.rows);
        self.view = view;
        cx.notify();
    }

    /// Tells the list which rows changed: those between the same first and last rows as before.
    fn splice(&mut self, rows: &[ItemRow]) {
        let old = &self.rows;
        let same = |a: &ItemRow, b: &ItemRow| a == b;
        let prefix = old.iter().zip(rows).take_while(|(a, b)| same(a, b)).count();
        let suffix = old[prefix..]
            .iter()
            .rev()
            .zip(rows[prefix..].iter().rev())
            .take_while(|(a, b)| same(a, b))
            .count();
        let removed = prefix..old.len() - suffix;
        let added = rows.len() - prefix - suffix;
        if !removed.is_empty() || added > 0 {
            self.list.splice(removed, added);
        }
        self.rows = Rc::new(rows.to_vec());
    }

    /// The person scrolled: at the top, the next earlier page is read, where there is one.
    /// A page that failed is read again only once the person scrolls back to the top.
    fn scrolled(&mut self, at_top: bool, cx: &mut Context<ThreadScreen>) {
        let arrived = at_top && !self.at_top;
        self.at_top = at_top;
        let again = self.earlier.failed().is_none() || arrived;
        if again && self.earlier.wants(at_top, self.view.whole) && self.view.ready {
            self.read_earlier(cx).detach();
        }
    }

    /// Reads the next earlier page: done once read, or failed with why, for the screen to say.
    pub fn read_earlier(&mut self, cx: &mut Context<ThreadScreen>) -> Task<()> {
        let workspace = self.live.read(cx).workspace().clone();
        self.earlier.begin();
        cx.notify();
        let older = workspace.synced().older(&self.key());
        cx.spawn(async move |this: WeakEntity<ThreadScreen>, cx| {
            let failed = older
                .await
                .err()
                .map(|refusal| refusal.map(|refusal| refusal.name).unwrap_or_default());
            let _ = this.update(cx, |this, cx| {
                this.earlier.end(failed);
                this.refresh(cx);
                cx.notify();
            });
        })
    }

    /// Scrolls to the thread's first row.
    pub fn scroll_to_top(&self) {
        self.list.scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
    }

    fn send(&mut self, cx: &mut Context<ThreadScreen>) {
        let Some((press, body)) = self.composer.send(&self.thread_id, self.view.last_sequence)
        else {
            return;
        };
        let workspace = self.live.read(cx).workspace().clone();
        // Shown in this frame, its own row at the end: the list follows it there.
        let sent = workspace.press(press);
        self.refresh(cx);
        self.list.scroll_to_end();
        cx.notify();
        cx.spawn(async move |this: WeakEntity<ThreadScreen>, cx| {
            if let Err(failed) = sent.await {
                let words = failed.words().to_owned();
                // Taken back where the workspace took nothing; else it may have gone, and shows as on its way.
                let taken_back = failed
                    .refusal()
                    .is_some_and(|refusal| refusal.took_nothing());
                let _ = this.update(cx, |this, cx| {
                    if taken_back {
                        this.composer.refused(&body, &words);
                    } else {
                        this.composer.lost(&words);
                    }
                    this.refresh(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<ThreadScreen>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        match keystroke.key.as_str() {
            "enter" if !modifiers.shift => self.send(cx),
            "enter" => self.composer.insert("\n"),
            "backspace" => self.composer.backspace(),
            _ if modifiers.control || modifiers.platform => return,
            _ => match &keystroke.key_char {
                Some(typed) => self.composer.insert(typed),
                None => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Focuses the composer, as a click on it does.
    pub fn focus_composer(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    fn row(row: &ItemRow) -> AnyElement {
        let theme = theme();
        let who: Option<&'static str> = match row.who {
            Who::You => Some(words().kit.thread.you.you),
            Who::Agent => Some(words().app.task.view.lead),
            Who::Thinking => Some(words().kit.thread.reasoning.thinking),
            Who::Tool | Who::Althar => None,
        };
        let ink = if row.pending || row.who == Who::Tool || row.who == Who::Thinking {
            theme.t_3
        } else {
            theme.t_1
        };
        // As wide as the list, which the measure narrows: a row's words wrap at a width it knows as it is measured.
        div()
            .w_full()
            .px(px(EDGE))
            .py(px(GAP / 2.))
            .flex()
            .flex_col()
            .children(who.map(|who| {
                div()
                    .text_size(style::text())
                    .line_height(style::line())
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colour(theme.t_2))
                    .child(who)
            }))
            .child(
                div()
                    .w_full()
                    .text_size(if row.who == Who::Tool {
                        style::text()
                    } else {
                        style::prose()
                    })
                    .line_height(style::prose_line())
                    .text_color(colour(ink))
                    .child(SharedString::from(row.text.clone())),
            )
            .into_any_element()
    }
}

impl Render for ThreadScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ThreadScreen>) -> impl IntoElement {
        let theme = theme();
        let rows = self.rows.clone();
        let reading = self.earlier.reading().then(|| {
            div()
                .px(px(EDGE))
                .py(px(GAP / 2.))
                .text_size(style::text())
                .text_color(colour(theme.t_3))
                .child(words().app.shared.pending.thread)
        });
        // An earlier page that didn't read: read again as the person asks.
        let again = self.earlier.failed().is_some().then(|| {
            div()
                .id("earlier-again")
                .role(Role::Button)
                .aria_label(words().app.shared.read_failed.again)
                .on_click(cx.listener(|this, _, _, cx| this.read_earlier(cx).detach()))
                .px(px(EDGE))
                .py(px(GAP / 2.))
                .text_size(style::text())
                .text_color(colour(theme.signal_ink))
                .child(words().app.shared.read_failed.again)
                .test_support()
        });
        let placeholder = words().app.task.view.placeholder("");
        let written = self.composer.text().to_owned();
        let empty = written.is_empty();
        let send_word = words()
            .kit
            .composer
            .composer(&KitComposerComposerKeys::default())
            .send;
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(colour(theme.n_2))
            .child(
                div()
                    .px(px(EDGE))
                    .py(px(GAP))
                    .border_b_1()
                    .border_color(colour(theme.line))
                    .text_size(style::lede())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colour(theme.t_1))
                    .child(SharedString::from(
                        self.view.title.clone().unwrap_or_default(),
                    )),
            )
            .children(reading)
            .children(again)
            .child(
                list(self.list.clone(), move |ix, _, _| {
                    rows.get(ix)
                        .map(ThreadScreen::row)
                        .unwrap_or_else(|| div().into_any_element())
                })
                .flex_1()
                .min_h_0()
                .w_full()
                .max_w(style::measure()),
            )
            .children(self.composer.failed().map(|why| {
                div()
                    .px(px(EDGE))
                    .text_size(style::text())
                    .text_color(colour(theme.danger))
                    .child(SharedString::from(why.to_owned()))
            }))
            .child(
                div()
                    .p(px(GAP))
                    .border_t_1()
                    .border_color(colour(theme.line))
                    .flex()
                    .gap(px(GAP))
                    .child(
                        div()
                            .id("composer")
                            .role(Role::TextInput)
                            .aria_label(SharedString::from(placeholder.clone()))
                            .track_focus(&self.focus)
                            .on_key_down(cx.listener(Self::key_down))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.focus_composer(window, cx)),
                            )
                            .flex_1()
                            .min_h(px(style::BAR))
                            .px(px(GAP))
                            .py(px(GAP / 2.))
                            .rounded(px(althar_tokens::R))
                            .bg(colour(theme.paper))
                            .border_1()
                            .border_color(colour(theme.line_2))
                            .text_size(style::prose())
                            .line_height(style::prose_line())
                            .text_color(colour(if empty { theme.t_3 } else { theme.t_1 }))
                            .child(SharedString::from(if empty {
                                placeholder
                            } else {
                                written
                            }))
                            .test_support(),
                    )
                    .child(
                        div()
                            .id("send")
                            .role(Role::Button)
                            .aria_label(SharedString::from(send_word.clone()))
                            .on_click(cx.listener(|this, _, _, cx| this.send(cx)))
                            .px(px(EDGE))
                            .py(px(GAP / 2.))
                            .rounded(px(althar_tokens::R))
                            .bg(colour(theme.ink_fill))
                            .text_color(colour(theme.on_ink))
                            .text_size(style::text())
                            .font_weight(FontWeight::MEDIUM)
                            .child(SharedString::from(send_word))
                            .test_support(),
                    ),
            )
    }
}
