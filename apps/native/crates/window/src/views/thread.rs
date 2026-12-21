//! A task's conversation (the renderer's `features/task`, its Talk face): its title, its thread's items as text in a
//! list that draws only what is on show, the earlier pages read as the person scrolls back to the top, and a composer
//! that sends to the task's lead, its message shown at once as on its way, and given back where it doesn't go.
//!
//! Kept hidden, it reads nothing as the store moves: only while it shows, and once as it comes back, and then only
//! where what it reads of the store (its thread, its task's card, the presses held) is not the same as last time.

use std::sync::Arc;

use althar_store::screens::Thread;
use althar_store::store::Shown;
use althar_store::wire::CollectionKey;
use althar_words::{args::KitComposerComposerKeys, words};
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ListAlignment, ListOffset, ListScrollEvent, ListState,
    ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled, Subscription,
    Task, TestSupportExt, WeakEntity, Window, div, list, px,
};
use indexmap::IndexSet;

use althar_client::reads::keys;
use althar_contract::ThreadSnapshot;

use super::live::{Holds, Live, scope};
use super::style::{self, EDGE, GAP, colour, theme};
use crate::models::{
    Composer, Earlier, ItemRow, Row, Rows, ThreadView, Who, task_of_thread, thread_view, title_of,
};
use crate::shared::conversation::{Conversation, ConversationOf};

/// What the view was made of, the same `Arc`s the store's selectors gave while it is the same.
type Read = (
    Arc<Thread>,
    Arc<IndexSet<String>>,
    Option<Arc<Vec<Option<Shown>>>>,
);

/// How far beyond what shows the list draws, so a row scrolled to is already laid out.
const OVERDRAW: f32 = 400.0;

pub struct ThreadScreen {
    thread_id: String,
    live: Entity<Live>,
    holds: Holds,
    shown: bool,
    view: ThreadView,
    /// What the view was made of: made again only where one of them isn't the same.
    read: Option<Read>,
    /// The thread's task, by its card's id, once found among the cards.
    task: Option<String>,
    /// Each row, made once for its item.
    made: Rows,
    /// How many times its view was made: once each time what it reads moved while it shows.
    views_made: u64,
    list: ListState,
    earlier: Earlier,
    /// The top of the thread is on show: the next earlier page is read, where there is one.
    at_top: bool,
    composer: Composer,
    /// What shows beside the conversation (a page, ADR-100), drawn to its right; none fills the screen with it.
    beside: Option<AnyView>,
    /// The thread's head and what the person does in it: the one conversation model.
    conversation: Conversation<ThreadSnapshot>,
    focus: FocusHandle,
    _observing: Subscription,
    _telling: Task<()>,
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
        let (scope, telling) = scope(&workspace, cx);
        let conversation = Conversation::new(
            workspace.clone(),
            ConversationOf {
                head: keys::thread(&thread_id),
                thread_id: Some(thread_id.clone()),
                pick_starts: true,
            },
            &scope,
            false,
        );
        let mut screen = ThreadScreen {
            thread_id,
            live,
            holds: Holds::new(workspace),
            shown: false,
            view: ThreadView::default(),
            read: None,
            task: None,
            made: Rows::default(),
            views_made: 0,
            list,
            earlier: Earlier::default(),
            at_top: false,
            composer: Composer::default(),
            beside: None,
            conversation,
            focus: cx.focus_handle(),
            _observing: observing,
            _telling: telling,
            _reading: None,
        };
        screen.refresh(cx);
        screen
    }

    pub fn thread_id(&self) -> &str {
        &self.thread_id
    }

    /// The thread's task, once found among the cards: whose page shows beside it.
    pub fn task(&self) -> Option<&str> {
        self.task.as_deref()
    }

    fn key(&self) -> CollectionKey {
        CollectionKey::items(self.thread_id.clone())
    }

    /// It shows, or no longer does: it holds its thread while it shows, and lets it go as it hides, kept as it was.
    /// Coming back, it reads the store as it is now.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<ThreadScreen>) {
        self.shown = shown;
        self.conversation.set_shown(shown);
        let wanted = if shown { vec![self.key()] } else { Vec::new() };
        self.holds.set(wanted);
        self.refresh(cx);
    }

    /// Whether it draws as itself: its thread read, or failed, or missing.
    /// Shows `view` beside the conversation, or nothing.
    pub fn set_beside(&mut self, view: Option<AnyView>, cx: &mut Context<ThreadScreen>) {
        self.beside = view;
        cx.notify();
    }

    /// What shows beside the conversation.
    pub fn beside(&self) -> Option<&AnyView> {
        self.beside.as_ref()
    }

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

    /// How many times its view was made: what a test reads to see it made nothing while hidden.
    pub fn views_made(&self) -> u64 {
        self.views_made
    }

    /// What its composer holds, and why its last message didn't go.
    pub fn composer(&self) -> &Composer {
        &self.composer
    }

    pub fn rows(&self) -> usize {
        self.view.rows.len()
    }

    pub fn list(&self) -> &ListState {
        &self.list
    }

    /// The view again, from the store as it is now, while it shows, or as it is first made (read ahead, it is ready
    /// to show): the list told which rows changed. Nothing is made where what it reads of the store is what it read
    /// last time.
    fn refresh(&mut self, cx: &mut Context<ThreadScreen>) {
        if !self.shown && self.read.is_some() {
            return;
        }
        let workspace = self.live.read(cx).workspace().clone();
        let synced = workspace.synced();
        let snapshot = synced.snapshot();
        if self.task.is_none() {
            self.task = task_of_thread(&self.thread_id, &snapshot.cards);
        }
        let read: Read = {
            let store = synced.store();
            let screens = store.screens();
            (
                screens.thread(&self.thread_id).read(&snapshot),
                screens.presses_held().read(&snapshot),
                self.task.as_ref().map(|task| {
                    screens
                        .cards_by_id(std::slice::from_ref(task))
                        .read(&snapshot)
                }),
            )
        };
        if self.read.as_ref().is_some_and(|was| same(was, &read)) {
            return;
        }
        let (thread, pressed, card) = &read;
        let title = card
            .as_ref()
            .and_then(|cards| cards.first()?.as_deref().and_then(title_of));
        let view = thread_view(thread, title, pressed, &mut self.made);
        self.views_made += 1;
        self.read = Some(read);
        if view == self.view {
            return;
        }
        self.splice(&view.rows);
        self.view = view;
        cx.notify();
    }

    /// Tells the list which rows changed: those between the same first and last rows as before.
    fn splice(&mut self, rows: &[Row]) {
        let old = &self.view.rows;
        let same = |a: &Row, b: &Row| Arc::ptr_eq(a, b) || a == b;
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
        let body = self.composer.text().trim().to_owned();
        if body.is_empty() {
            return;
        }
        self.composer.clear();
        // Shown in this frame, its own row at the end, and on its way until the thread's head is read again after it:
        // the list follows it there.
        let sent = self.conversation.send_now(&body, self.view.last_sequence);
        self.refresh(cx);
        self.list.scroll_to_end();
        cx.notify();
        cx.spawn(async move |this: WeakEntity<ThreadScreen>, cx| {
            // Whatever went wrong, its words come back to the field, with why, as the conversation says it; the store
            // takes back a message that never left, and shows one that may have gone as on its way until it arrives.
            if !sent.await {
                let _ = this.update(cx, |this, cx| {
                    let why = this.conversation.error().unwrap_or_default();
                    this.conversation.dismiss_error();
                    this.composer.given_back(&body, &why);
                    this.refresh(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The thread's conversation: its head, what is under way, and the person's presses in it.
    pub fn conversation(&self) -> &Conversation<ThreadSnapshot> {
        &self.conversation
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<ThreadScreen>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        match keystroke.key.as_str() {
            "enter" if !modifiers.shift => self.send(cx),
            "enter" => self.composer.insert("\n"),
            "backspace" => self.composer.backspace(),
            // The window's: the keys' focus moves on.
            "tab" => return,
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
        let rows = self.view.rows.clone();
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
        let conversation = div()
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
                        .map(|row| ThreadScreen::row(row))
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
            );
        match self.beside.clone() {
            // The page takes the right half, the conversation keeps the left (Electron's pane beside it).
            Some(beside) => div()
                .size_full()
                .flex()
                .flex_row()
                .child(div().flex_1().min_w_0().h_full().child(conversation))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .border_l_1()
                        .border_color(colour(theme.line))
                        .child(beside),
                )
                .into_any_element(),
            None => conversation.into_any_element(),
        }
    }
}

/// Whether two reads of the store are the same: each the very one its selector gave.
fn same(a: &Read, b: &Read) -> bool {
    Arc::ptr_eq(&a.0, &b.0)
        && Arc::ptr_eq(&a.1, &b.1)
        && match (&a.2, &b.2) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
}
