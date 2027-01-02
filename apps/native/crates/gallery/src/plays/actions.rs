//! Actions as a person makes them (`data/README.md`, "Actions"), through the window as the platform hands it input:
//! the pointer moved to the middle of what it presses, pressed and let go; keys pressed, held and let go, and the
//! browser's own Tab where nothing took it; the wheel turned over a scroller. Nothing calls a part's handlers itself.
//! What a person can't do to the window (give a file input its files, fire an event no input makes) fails the step,
//! saying so.

use std::{collections::HashSet, path::PathBuf, time::Duration};

use gpui_kit::{
    ExternalPaths, FileDropEvent, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, ScrollSource, TouchPhase, point, px,
};
use serde_json::Value;

use super::{
    driver::{Driver, PATIENCE, Run, Stop, fails},
    host::{Held, Host, Op},
    keys::{self, Key},
    script::{Action, Caret, Choice, Measure, Pointing, Spy, Target},
    targets::{self, Element},
};
use crate::{
    data::{ElementKind, Value as Data},
    tree::Content,
};

/// Where a mock's calls are read.
pub(super) enum Mock {
    /// Under this name in the story's log, and only its own are.
    Own(String),
    /// Under this name, among those of other functions the args have under the same key.
    Among(String),
    /// Nowhere the gallery reaches: the stories file's own, which nothing drawn stands for.
    Unreached,
    /// The story has no such mock.
    Missing,
}

/// Whether a value of a story (its render, a decorator, its args) holds a function of this name, however deep.
fn has_function(value: &Data, name: &str) -> bool {
    let among = |entries: &[(std::rc::Rc<str>, Data)]| {
        entries.iter().any(|(_, value)| has_function(value, name))
    };
    match value {
        Data::Fn(function) => &*function.name == name,
        Data::Array(items) => items.iter().any(|item| has_function(item, name)),
        Data::Object(entries) | Data::Opaque(entries) => among(entries),
        Data::Story(entries) => entries.as_ref().is_some_and(|entries| among(entries)),
        Data::Element(element) => {
            has_function(&element.props, name)
                || matches!(&element.kind, ElementKind::Local(Some(renders)) if has_function(renders, name))
        }
        Data::Instance(instance) => instance
            .fields
            .as_ref()
            .is_some_and(|fields| has_function(fields, name)),
        _ => false,
    }
}

/// How many Tab stops `focus()` walks before it gives up on reaching an element.
/// How far a wheel goes to be at the top of a thread wherever it was, in px: over any story's.
const TOP_OF_A_THREAD: f32 = 1e6;
const STOPS: usize = 200;

/// A scroller moved to show what is pressed in it: how far it was scrolled, and how far it was set to.
struct Scrolled {
    scroller: usize,
    was: Point<Pixels>,
    set: Point<Pixels>,
}

impl<H: Host> Driver<'_, H> {
    pub(super) fn act(&mut self, action: &Action) -> Run<()> {
        match action {
            Action::Click { target, count } => {
                let element = self.one(target)?;
                self.press(&element, *count)
            }
            Action::Hover(target) => {
                let element = self.one(target)?;
                let at = self.spot(&element)?;
                self.pointer_to(at)
            }
            Action::Unhover(target) => {
                self.one(target)?;
                // Where the web's runner leaves it: the page's corner.
                self.pointer_to(point(px(0.), px(0.)))
            }
            Action::Type {
                target,
                text,
                skip_click,
                selection,
            } => {
                let element = self.one(target)?;
                if !skip_click {
                    self.press(&element, 1)?;
                }
                match selection {
                    Some((start, end)) => self.select(Caret::At(*start), Caret::At(*end))?,
                    // user-event types at the end of what the field holds, wherever the press put the caret.
                    None if self.in_words()? => self.caret_to_end(false)?,
                    None => {}
                }
                self.keys(text)
            }
            Action::Keyboard(keys) => self.keys(keys),
            Action::Clear(target) => {
                let element = self.one(target)?;
                self.focus(&element)?;
                self.press_with("a", secondary())?;
                self.press_with("backspace", Modifiers::none())
            }
            Action::Tab { shift } => match shift {
                true => self.press_with("tab", Modifiers::shift()),
                false => self.press_with("tab", Modifiers::none()),
            },
            Action::Paste(text) => self.paste(text),
            Action::Select { options } => {
                for option in options {
                    match option {
                        Choice::Target(target) => {
                            let element = self.one(target)?;
                            self.press(&element, 1)?;
                            self.after_action()?;
                        }
                        Choice::Value(value) => {
                            return fails(format!(
                                "native has no select element to choose “{value}” in by its value"
                            ));
                        }
                    }
                }
                Ok(())
            }
            // What the system's dialog answers once files are picked in it: the input is on the page, not drawn.
            Action::Upload {
                target,
                files: given,
            } => {
                self.one(target)?;
                let paths = files(given).map_err(|error| Stop::Play(format!("{error:#}")))?;
                if !self.op(Op::GiveFiles(paths))?.propagated {
                    return fails("the page has no file input that takes them");
                }
                self.after_action()
            }
            Action::Focus(target) => {
                let element = self.one(target)?;
                self.focus(&element)
            }
            Action::Blur(target) => {
                let element = self.one(target)?;
                self.blur(&element)
            }
            Action::Fire {
                event,
                target,
                init,
            } => self.fire(event, target, init),
            Action::Scroll {
                target,
                top,
                left,
                into,
                centre,
            } => match *into {
                true => self
                    .one(target)
                    .and_then(|one| self.scroll_into_view(&one, *centre)),
                false => self.scroll(target, top.as_ref(), left.as_ref()),
            },
            Action::Pointer(actions) => actions.iter().try_for_each(|one| self.point(one)),
            Action::SelectWords(target) => {
                let element = self.one(target)?;
                self.select_words(&element)
            }
            Action::Natural {
                target,
                width,
                height,
            } => {
                let element = self.one(target)?;
                self.natural(&element, *width, *height)
            }
            Action::Caret { target, start, end } => {
                let element = self.one(target)?;
                self.focus(&element)?;
                self.select(*start, *end)
            }
            Action::Wait { ms, frames } => {
                if let Some(ms) = ms {
                    self.advance(Duration::from_millis(*ms))?;
                }
                for _ in 0..frames.unwrap_or(0) {
                    self.op(Op::Tick(self.window.next_frame()))?;
                    self.frame()?;
                }
                Ok(())
            }
            Action::ClearCalls(spy) => {
                match self.mock(spy) {
                    Mock::Own(name) | Mock::Among(name) => {
                        let made = self.drawing.calls.of(&name).len();
                        self.cleared.insert(name, made);
                    }
                    // Nothing of it is read, so nothing is there to forget.
                    Mock::Unreached => {}
                    Mock::Missing => {
                        return fails(format!("the story has no mock {}", spy.path));
                    }
                }
                Ok(())
            }
        }
    }

    /// Where a mock's calls are, in the story's log, which names each call by its function's key (`$fn`).
    pub(super) fn mock(&self, spy: &Spy) -> Mock {
        if let Some(prop) = &spy.prop {
            // The story's own, handed to a component as this prop, alone under that name among what the story draws
            // (so not its args, which aren't drawn where they have one): its calls are that prop's, where the story as
            // the gallery draws it has such a function, or something recorded a call by that name.
            let drawing = &self.drawing;
            let drawn = match &drawing.content {
                Content::Tree(tree) => has_function(tree, prop),
                Content::Drawn(_) => false,
            };
            let there = drawn
                || drawing.decorators.iter().any(|one| has_function(one, prop))
                || !drawing.calls.of(prop).is_empty();
            return match there {
                true => Mock::Own(prop.clone()),
                false => Mock::Unreached,
            };
        }
        let mut at = Some(&self.drawing.args);
        for key in spy.path.split('.') {
            at = at.and_then(|value| match value {
                Data::Array(items) => items.get(key.parse::<usize>().ok()?),
                Data::Element(element) if key == "props" => Some(&element.props),
                value => value.get(key),
            });
        }
        match at {
            Some(Data::Fn(function)) if spy.local => Mock::Among(function.name.to_string()),
            Some(Data::Fn(function)) => Mock::Own(function.name.to_string()),
            _ if spy.local => Mock::Unreached,
            _ => Mock::Missing,
        }
    }

    /// Where a person presses an element: the middle of its box, where the pixels' window must have drawn its part
    /// too (`Op::Aim`). A press outside the viewport, which a person couldn't make, is counted (`synthetic`).
    fn spot(&mut self, element: &Element) -> Run<Point<Pixels>> {
        let page = self.page()?;
        let Some(bounds) = targets::bounds(page, element) else {
            return fails("it isn't there to press");
        };
        let part = match element {
            Element::Node(id) => Some(*id),
            Element::Text(at) => at.node,
            Element::Root | Element::Body | Element::Dom(_) => None,
        };
        let aim = part
            .and_then(|id| page.node(id))
            .map(|node| (node.id, node.bounds));
        let centre = bounds.center();
        if !page.viewport.contains(&centre) {
            self.played.synthetic += 1;
        }
        if let Some((node, bounds)) = aim {
            // Found in the other window by its path, whose views are that app's own.
            let path = self
                .window
                .published()
                .nodes
                .iter()
                .find(|drawn| drawn.id == node)
                .map(|drawn| drawn.path.clone())
                .unwrap_or_default();
            self.op(Op::Aim { path, bounds })?;
        }
        Ok(centre)
    }

    /// A press as a person makes it: the pointer moved to the middle of the element, then pressed and let go, `count`
    /// times over (a double press, a triple).
    fn press(&mut self, element: &Element, count: usize) -> Run<()> {
        // What takes no room (a button folded away with what holds it) has no place a pointer is on, and the web's
        // scripted click is given to the element itself all the same: here, its key presses it.
        if let Some(bounds) = targets::bounds(self.page()?, element)
            && (bounds.size.width <= px(0.) || bounds.size.height <= px(0.))
            && self.held(element)?.is_some()
        {
            self.focus(element)?;
            return (0..count.max(1)).try_for_each(|_| self.press_with("enter", Modifiers::none()));
        }
        let focused = targets::focused(self.page()?, element);
        let shown = self.show(element)?;
        let raised = self.raise(element)?;
        // What is moved out of what clips it, with nothing to scroll it back by (a wheel's strip), has no place for a
        // pointer either.
        let page = self.page()?;
        let clipped = targets::dom_of(page, element).is_some_and(|at| !page.dom[at].visible);
        let role = match element {
            Element::Node(id) => page.node(*id).and_then(|node| node.role),
            _ => None,
        };
        // Nor has what is on its way into a panel, still past its edge: a pointer there would press what is outside.
        let outside = match element {
            Element::Node(id) => page.past_its_panel(*id),
            _ => false,
        };
        if (clipped || outside) && self.held(element)?.is_some() {
            let key = match role {
                Some("radio" | "checkbox") => "space",
                _ => "enter",
            };
            // A click's focus, not the keyboard's: no tip opens on it.
            match self.held(element)? {
                Some(held) => {
                    self.op(Op::ClickFocus(held))?;
                    self.settle_input()?;
                }
                None => self.focus(element)?,
            }
            return (0..count.max(1)).try_for_each(|_| self.press_with(key, Modifiers::none()));
        }
        let at = self.spot(element)?;
        self.pointer_to(at)?;
        self.op(Op::PressX(Some(0.)))?;
        let pressed = (1..=count.max(1)).try_for_each(|click| {
            self.button(at, click, true)?;
            self.button(at, click, false)
        });
        self.op(Op::PressX(None))?;
        pressed?;
        if raised {
            self.op(Op::Raise(px(0.)))?;
            self.settle_input()?;
        }
        // Scrolled back where it was, unless the press itself scrolled it, or gave focus to what it is on: a browser
        // scrolls to what takes focus.
        let focuses = !shown.is_empty() && !focused && targets::focused(self.page()?, element);
        if focuses {
            self.unscroll_sideways(element, &shown)?;
        }
        for Scrolled { scroller, was, set } in shown.into_iter().filter(|_| !focuses) {
            let page = self.page()?;
            // What took the focus stays in view, as a browser scrolls to what it focuses.
            if targets::focused(page, element) {
                break;
            }
            let now = targets::scroll_of(page, scroller).map(|(far, _)| far);
            if now == Some(set) {
                self.op(Op::ScrollTo(Held::Dom(scroller), was))?;
                self.settle_input()?;
            }
        }
        Ok(())
    }

    /// Scrolls back sideways what was moved to show an element that has taken the focus: Chromium scrolls to one sideways
    /// only where none of it shows, though down or up to the nearest edge of one that shows in part.
    fn unscroll_sideways(&mut self, element: &Element, shown: &[Scrolled]) -> Run<()> {
        for Scrolled { scroller, was, set } in shown {
            let page = self.page()?;
            let (Some(now), Some((far, _))) = (
                targets::bounds(page, element),
                targets::scroll_of(page, *scroller),
            ) else {
                continue;
            };
            let room = page.dom[*scroller].bounds;
            let left = now.left() + far.x - was.x;
            let showed = left < room.right() && left + now.size.width > room.left();
            if showed && far.x == set.x && far.x != was.x {
                let to = point(was.x, far.y);
                self.op(Op::ScrollTo(Held::Dom(*scroller), to))?;
                self.settle_input()?;
            }
        }
        Ok(())
    }

    /// Moves the page up where the element's middle is past the window's foot, with nothing left to scroll: whether it
    /// did.
    fn raise(&mut self, element: &Element) -> Run<bool> {
        let page = self.page()?;
        let foot = page.viewport.bottom();
        let Some(centre) = targets::bounds(page, element).map(|bounds| bounds.center()) else {
            return Ok(false);
        };
        // What floats over the page is placed in the window, and doesn't move with it.
        let floats = match element {
            Element::Node(id) => page.node(*id).is_some_and(|node| node.layer != 0),
            _ => false,
        };
        if centre.y < foot || floats {
            return Ok(false);
        }
        let by = centre.y - page.viewport.center().y;
        self.op(Op::Raise(by))?;
        self.settle_input()?;
        Ok(true)
    }

    /// Scrolls into view an element whose middle is scrolled out of what holds it: user-event sends a press to the
    /// element wherever it is, and here it goes where the pointer is. The scrollers moved for it.
    fn show(&mut self, element: &Element) -> Run<Vec<Scrolled>> {
        let page = self.page()?;
        let Some(centre) = targets::bounds(page, element).map(|bounds| bounds.center()) else {
            return Ok(Vec::new());
        };
        let scrollers = targets::scrollers(page, element);
        if (scrollers.iter()).all(|(at, ..)| page.dom[*at].bounds.contains(&centre)) {
            return Ok(Vec::new());
        }
        let before: Vec<(usize, Point<Pixels>)> = (scrollers.iter())
            .filter_map(|(at, ..)| Some((*at, targets::scroll_of(page, *at)?.0)))
            .collect();
        self.scroll_into_view(element, true)?;
        let page = self.page()?;
        Ok((before.into_iter())
            .filter_map(|(scroller, was)| {
                let set = targets::scroll_of(page, scroller)?.0;
                Some(Scrolled { scroller, was, set })
            })
            .filter(|scrolled| scrolled.was != scrolled.set)
            .collect())
    }

    /// The pointer's button pressed, or let go, where it is; then a frame.
    fn button(&mut self, at: Point<Pixels>, click_count: usize, down: bool) -> Run<()> {
        let (button, position, modifiers) = (MouseButton::Left, at, self.modifiers);
        let event = match down {
            true => PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                modifiers,
                click_count,
                first_mouse: false,
            }),
            false => PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                modifiers,
                click_count,
            }),
        };
        self.pressing = down;
        self.op(Op::Input(event))?;
        self.moved = true;
        self.settle_input()
    }

    /// One thing `user.pointer([…])` does: the pointer moved to where it says, or to the element, then its button
    /// pressed or let go there.
    fn point(&mut self, pointing: &Pointing) -> Run<()> {
        let target = match &pointing.target {
            Some(target) => Some(self.one(target)?),
            None => None,
        };
        let at = match (&pointing.coords, target) {
            (Some(said), _) => {
                let names = self.names.clone();
                let coords = self.work(said, &names)?.json();
                match place(&coords) {
                    Some(at) => at,
                    None => return fails(format!("no place in the window: {coords}")),
                }
            }
            (None, Some(element)) => self.spot(&element)?,
            // Where it is.
            (None, None) => self.pointer,
        };
        if at != self.pointer {
            self.pointer_to(at)?;
        }
        if pointing.down {
            self.button(at, 1, true)?;
        }
        if pointing.up {
            self.button(at, 1, false)?;
        }
        Ok(())
    }

    /// An element's words selected, as a person selects them: pressed where the first starts, dragged to where the
    /// last ends and let go.
    fn select_words(&mut self, element: &Element) -> Run<()> {
        let page = self.page()?;
        let lines = targets::lines(page, element);
        let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
            return fails("it has no words to select");
        };
        let start = point(first.left() + px(0.5), first.center().y);
        let end = point(last.right() - px(0.5), last.center().y);
        self.pointer_to(start)?;
        self.button(start, 1, true)?;
        self.pointer_to(end)?;
        self.button(end, 1, false)
    }

    /// The pointer moved to `to`, then a frame: what it is over now shows so.
    pub(super) fn pointer_to(&mut self, to: Point<Pixels>) -> Run<()> {
        self.pointer = to;
        self.op(Op::Input(PlatformInput::MouseMove(MouseMoveEvent {
            position: to,
            pressed_button: self.pressing.then_some(MouseButton::Left),
            modifiers: self.modifiers,
        })))?;
        self.moved = true;
        self.settle_input()
    }

    /// What one piece of input set going done, and a frame drawn, so what it moved (focus, a field's input handler,
    /// a part's place) is where the next piece finds it.
    fn settle_input(&mut self) -> Run<()> {
        self.op(Op::Park)?;
        self.frame()?;
        Ok(())
    }

    /// Where an element that takes focus is found in either app's window, by the handle it takes it with.
    fn held(&mut self, element: &Element) -> Run<Option<Held>> {
        let page = self.page()?;
        let drawn = targets::drawn_as(page, element);
        if let Some(at) = drawn
            && let Some(kept) = &page.dom[at].interactive
            && kept.focus.is_some()
        {
            return Ok(Some(Held::Dom(at)));
        }
        let id = match element {
            Element::Node(id) => Some(*id),
            _ => drawn.and_then(|at| page.dom[at].node),
        };
        Ok((self.window.published().nodes.iter())
            .find(|node| Some(node.id) == id)
            .filter(|node| node.said.as_ref().is_some_and(|said| said.focus.is_some()))
            .map(|node| Held::Node(node.path.clone())))
    }

    /// What `focus()` does: focus put on the element, by the handle it takes it with; where it has none the gallery
    /// can read, as a person's keys do it, Tab from stop to stop until focus is on it. One no Tab stop reaches native
    /// can't put focus on.
    fn focus(&mut self, element: &Element) -> Run<()> {
        if targets::focused(self.page()?, element) {
            return Ok(());
        }
        if let Some(held) = self.held(element)? {
            self.op(Op::Focus(held))?;
            return self.settle_input();
        }
        let Element::Node(id) = *element else {
            return fails("only a part of the page takes focus");
        };
        let mut seen = HashSet::new();
        loop {
            let page = self.page()?;
            if page.focus.is_some_and(|focus| page.holds(id, focus)) {
                return Ok(());
            }
            if !seen.insert(page.focus) || seen.len() > STOPS {
                return fails(
                    "native can't put focus on it as `focus()` does: no Tab stop reaches it",
                );
            }
            self.op(Op::FocusNext)?;
            self.settle_input()?;
        }
    }

    /// What `blur()` does: focus put down, where it is on the element.
    fn blur(&mut self, element: &Element) -> Run<()> {
        let page = self.page()?;
        let on = targets::focused(page, element)
            || matches!(*element, Element::Node(id)
                if page.focus.is_some_and(|focus| page.holds(id, focus)));
        if on {
            self.op(Op::Blur)?;
        }
        Ok(())
    }

    /// Whether focus is in words a person types into, holding some already: a field with a value.
    fn in_words(&mut self) -> Run<bool> {
        let page = self.page()?;
        Ok(page.focus.and_then(|id| page.node(id)).is_some_and(|node| {
            matches!(node.role, Some("textbox" | "searchbox" | "combobox"))
                && node.value.as_deref().is_some_and(|value| !value.is_empty())
        }))
    }

    /// The caret to the start of a field's words, or its end, by keys; selecting on the way where `selecting`.
    fn caret_to_start(&mut self, selecting: bool) -> Run<()> {
        let (key, modifiers) = match cfg!(target_os = "macos") {
            true => ("up", Modifiers::command()),
            false => ("home", Modifiers::control()),
        };
        self.press_with(key, with_shift(modifiers, selecting))
    }

    fn caret_to_end(&mut self, selecting: bool) -> Run<()> {
        let (key, modifiers) = match cfg!(target_os = "macos") {
            true => ("down", Modifiers::command()),
            false => ("end", Modifiers::control()),
        };
        self.press_with(key, with_shift(modifiers, selecting))
    }

    /// `setSelectionRange(start, end)`, by keys: to the start, along to `start`, then selecting along to `end`.
    fn select(&mut self, start: Caret, end: Caret) -> Run<()> {
        let Caret::At(start) = start else {
            return self.caret_to_end(false);
        };
        self.caret_to_start(false)?;
        for _ in 0..start {
            self.press_with("right", Modifiers::none())?;
        }
        match end {
            Caret::End => self.caret_to_end(true),
            Caret::At(end) => {
                for _ in start..end {
                    self.press_with("right", Modifiers::shift())?;
                }
                Ok(())
            }
        }
    }

    /// user-event's keys, each pressed as a person presses it, a frame after each.
    fn keys(&mut self, text: &str) -> Run<()> {
        let keys = keys::parse(text).map_err(|error| Stop::Play(format!("{error:#}")))?;
        for key in keys {
            match key {
                Key::Char(char) => self.typed(char)?,
                Key::Press(name) if keys::modifier(&name).is_some() => {
                    self.modifier(&name, true)?;
                    self.modifier(&name, false)?;
                }
                Key::Press(name) => match typed_by(&name) {
                    Some(char) => self.typed(char)?,
                    None => {
                        self.key_down(&name, Modifiers::none())?;
                        self.key_up(&name)?;
                    }
                },
                Key::Down(name) => {
                    match keys::modifier(&name) {
                        Some(_) => self.modifier(&name, true)?,
                        None => {
                            self.key_down(&name, Modifiers::none())?;
                        }
                    }
                    if !self.held.contains(&name) {
                        self.held.push(name);
                    }
                }
                Key::Up(name) => {
                    match keys::modifier(&name) {
                        Some(_) => self.modifier(&name, false)?,
                        None => self.key_up(&name)?,
                    }
                    self.held.retain(|held| *held != name);
                }
            }
            self.settle_input()?;
        }
        Ok(())
    }

    /// Every key still held let go, the last held first: what the play's end does.
    pub(super) fn let_go(&mut self) -> Run<()> {
        for key in std::mem::take(&mut self.held).into_iter().rev() {
            match keys::modifier(&key) {
                Some(_) => self.modifier(&key, false)?,
                None => self.key_up(&key)?,
            }
        }
        Ok(())
    }

    /// A character typed: its key pressed with its text, which goes to what has focus where nothing takes the key.
    fn typed(&mut self, char: char) -> Run<()> {
        match char {
            '\t' => return self.press_with("tab", Modifiers::none()),
            '\n' | '\r' => return self.press_with("enter", Modifiers::none()),
            _ => {}
        }
        let mut modifiers = self.modifiers;
        modifiers.shift |= char.is_uppercase();
        let plain =
            !(modifiers.control || modifiers.platform || modifiers.alt || modifiers.function);
        let key = match char {
            ' ' => "space".to_owned(),
            char => char.to_lowercase().collect(),
        };
        let keystroke = Keystroke {
            modifiers,
            key,
            key_char: plain.then(|| char.to_string()),
        };
        self.op(Op::Keystroke(keystroke.clone()))?;
        self.op(Op::Input(PlatformInput::KeyUp(KeyUpEvent { keystroke })))?;
        Ok(())
    }

    /// A key pressed and let go with `extra` modifiers held for it alone (a shortcut), then a frame.
    fn press_with(&mut self, key: &str, extra: Modifiers) -> Run<()> {
        self.key_down(key, extra)?;
        self.key_up(key)?;
        self.settle_input()
    }

    /// A key pressed down; whether nothing took it. A Tab nothing took moves focus as the browser's own does.
    fn key_down(&mut self, key: &str, extra: Modifiers) -> Run<bool> {
        let modifiers = self.modifiers | extra;
        let done = self.op(Op::Input(PlatformInput::KeyDown(KeyDownEvent {
            keystroke: Keystroke {
                modifiers,
                key: key.to_owned(),
                key_char: None,
            },
            is_held: self.held.iter().any(|held| held == key),
            prefer_character_input: false,
        })))?;
        let plain = !(modifiers.control || modifiers.platform || modifiers.alt);
        if key == "tab" && done.propagated && plain {
            self.op(match modifiers.shift {
                true => Op::FocusPrev,
                false => Op::FocusNext,
            })?;
        }
        Ok(done.propagated)
    }

    fn key_up(&mut self, key: &str) -> Run<()> {
        self.op(Op::Input(PlatformInput::KeyUp(KeyUpEvent {
            keystroke: Keystroke {
                modifiers: self.modifiers,
                key: key.to_owned(),
                key_char: None,
            },
        })))?;
        Ok(())
    }

    /// A modifier held down, or let go.
    fn modifier(&mut self, name: &str, down: bool) -> Run<()> {
        let held = match name {
            "shift" => &mut self.modifiers.shift,
            "control" => &mut self.modifiers.control,
            "alt" => &mut self.modifiers.alt,
            _ => &mut self.modifiers.platform,
        };
        *held = down;
        self.op(Op::Input(PlatformInput::ModifiersChanged(
            ModifiersChangedEvent {
                modifiers: self.modifiers,
                ..Default::default()
            },
        )))?;
        Ok(())
    }

    /// A paste, as a person pastes: the text on the clipboard, and the shortcut. Where nothing takes it, the text
    /// goes in as typed, as the web's runner inserts it.
    fn paste(&mut self, text: &str) -> Run<()> {
        self.op(Op::Clipboard(text.to_owned()))?;
        let untaken = self.key_down("v", secondary())?;
        self.key_up("v")?;
        self.settle_input()?;
        if untaken {
            for char in text.chars() {
                self.typed(char)?;
                self.settle_input()?;
            }
        }
        Ok(())
    }

    /// A scroller's `scrollTop` or `scrollLeft` set, as a person sets it: the wheel turned over it by as far as it is
    /// from there. Where the wheel can't reach it (its middle outside the window, another scroller under the pointer),
    /// it is set there itself. `scrollIntoView()` scrolls what holds the element until it is at its start.
    fn scroll(
        &mut self,
        target: &Target,
        top: Option<&Measure>,
        left: Option<&Measure>,
    ) -> Run<()> {
        let before = self.named();
        self.scroll_to(target, top, left)?;
        self.frame()?;
        if self.named() != before {
            // What a scroll brings or takes away does so in the frame after it, when a browser says that it scrolled; what
            // the play does then, it does from there.
            self.frame_after(self.window.next_frame())?;
        }
        Ok(())
    }

    fn scroll_to(
        &mut self,
        target: &Target,
        top: Option<&Measure>,
        left: Option<&Measure>,
    ) -> Run<()> {
        let element = self.one(target)?;
        // Chromium keeps what is set at a whole pixel, and a script reads it back so.
        let top = (top.map(|top| self.measure(top)).transpose()?).map(f64::round);
        let left = (left.map(|left| self.measure(left)).transpose()?).map(f64::round);
        let page = self.page()?;
        let Some(bounds) = targets::bounds(page, &element) else {
            return fails("it isn't there to scroll");
        };
        let centre = bounds.center();
        let reached = page.viewport.contains(&centre);
        if let Some((at, far, most)) = targets::scrolls(page, &element) {
            let to = point(
                px(left.map_or(f32::from(far.x), |left| left as f32)).clamp(px(0.), most.x),
                px(top.map_or(f32::from(far.y), |top| top as f32)).clamp(px(0.), most.y),
            );
            if reached {
                self.wheel(centre, far - to)?;
            }
            let now = targets::scrolls(self.page()?, &element).map(|(_, far, _)| far);
            if now.is_some_and(|now| now != to) {
                self.op(Op::ScrollTo(Held::Dom(at), to))?;
                self.settle_input()?;
            }
            return Ok(());
        }
        let Element::Node(id) = element else {
            // A thread drawn in part is scrolled by its list, which says where it is in no box: its very top is as far
            // up as a wheel takes it.
            let thread = (targets::dom_of(page, &element)).is_some_and(|at| {
                page.dom[at]
                    .classes
                    .iter()
                    .any(|class| &**class == "scroll")
            });
            if thread && top == Some(0.) {
                self.wheel(centre, point(px(0.), px(TOP_OF_A_THREAD)))?;
            }
            // Setting `scrollTop` on what doesn't scroll does nothing on the web either.
            return Ok(());
        };
        let (was_top, was_left) = self.scrolled.get(&id).copied().unwrap_or_default();
        let (top, left) = (
            top.map_or(was_top, |top| top as f32),
            left.map_or(was_left, |left| left as f32),
        );
        self.wheel(centre, point(px(was_left - left), px(was_top - top)))?;
        self.scrolled.insert(id, (top, left));
        Ok(())
    }

    /// `scrollIntoView()`: each scroller holding the element, the innermost first, scrolled until the element's start
    /// is at its own, as far as it goes.
    fn scroll_into_view(&mut self, element: &Element, centre: bool) -> Run<()> {
        for (at, _, _) in targets::scrollers(self.page()?, element) {
            let page = self.page()?;
            let (Some(bounds), Some((far, most))) =
                (targets::bounds(page, element), targets::scroll_of(page, at))
            else {
                continue;
            };
            // Within what the scroller keeps clear at its top (`scroll-padding-top`).
            let kept = (page.dom[at].computed.iter())
                .find(|(name, _)| name.as_ref() == "scroll-padding-top")
                .and_then(|(_, top)| top.trim_end_matches("px").parse::<f32>().ok());
            let mut from = page.dom[at].bounds.origin;
            from.y += px(kept.unwrap_or_default());
            if centre {
                let room = page.dom[at].bounds.bottom() - from.y;
                from.y += (room - bounds.size.height) / 2.;
            }
            // To a whole pixel of the display, half of one up, as Chromium's goes.
            let scale = page.scale;
            let whole = |to: Pixels| (to * scale + px(0.5)).floor() / scale;
            let to = point(
                whole(far.x + bounds.left() - from.x).clamp(px(0.), most.x),
                whole(far.y + bounds.top() - from.y).clamp(px(0.), most.y),
            );
            if to != far {
                self.op(Op::ScrollTo(Held::Dom(at), to))?;
                self.settle_input()?;
            }
        }
        Ok(())
    }

    /// The wheel turned over `at`: by `delta` as GPUI has it, the content moving down where it is positive.
    fn wheel(&mut self, at: Point<Pixels>, delta: Point<Pixels>) -> Run<()> {
        self.op(Op::Input(PlatformInput::Scroll(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(delta),
            modifiers: self.modifiers,
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
            felt: None,
        })))?;
        self.moved = true;
        self.settle_input()
    }

    /// What a play says a picture's own size is, held to the picture: the window reads the size of it itself.
    fn natural(&mut self, element: &Element, width: Option<f64>, height: Option<f64>) -> Run<()> {
        let Some(src) = self.attribute(element, "src")? else {
            return fails("native draws no picture there");
        };
        #[cfg(feature = "reads")]
        let own = (althar_kit_reads::lightbox::svg_of(&src))
            .and_then(|svg| althar_kit_reads::lightbox::natural_size(&svg));
        #[cfg(not(feature = "reads"))]
        let own: Option<(f32, f32)> = {
            let _ = src;
            None
        };
        let Some((across, down)) = own else {
            return fails(
                "native can't be told a picture's size, and this one gives none of its own",
            );
        };
        let same = |said: Option<f64>, own: f32| said.is_none_or(|said| said == f64::from(own));
        if same(width, across) && same(height, down) {
            return Ok(());
        }
        fails(format!(
            "native can't be told a picture's size: this one is {across} by {down}"
        ))
    }

    /// `fireEvent[event](target, init)`, as the input that makes the event: a press, the pointer over it or off it,
    /// the wheel, a key, focus, files dragged over it and dropped, or copied and pasted into it. An animation or a
    /// transition said to have ended is let end.
    fn fire(&mut self, event: &str, target: &Target, init: &Value) -> Run<()> {
        let element = self.one(target)?;
        let worked;
        let init = match init.get("js") {
            Some(said) => {
                let names = self.names.clone();
                worked = self.work(said, &names)?.json();
                &worked
            }
            None => init,
        };
        match event {
            // What only a script says happened, which nothing need do: the scroller has scrolled already.
            "scroll" => Ok(()),
            // A picture is loaded by the time it is drawn.
            "load" if self.attribute(&element, "src")?.is_some() => Ok(()),
            "click" => {
                let at = self.spot(&element)?;
                self.button(at, 1, true)?;
                self.button(at, 1, false)
            }
            "mouseDown" | "pointerDown" | "mouseUp" | "pointerUp" => {
                let at = match place(init) {
                    Some(at) => at,
                    None => self.spot(&element)?,
                };
                self.button(at, 1, event.ends_with("Down"))
            }
            "mouseMove" | "mouseOver" | "mouseEnter" | "pointerMove" | "pointerOver"
            | "pointerEnter" => {
                let at = match place(init) {
                    Some(at) => at,
                    None => self.spot(&element)?,
                };
                // Moved with no button down, though its release never came.
                let released = init["buttons"].as_u64() == Some(0);
                if released {
                    self.pressing = false;
                }
                self.pointer_to(at)?;
                // Told to the element wherever it is said to be, the web's own pointer never went there: what it is
                // over there takes no hover, nor opens its tip.
                let elsewhere = targets::bounds(self.page()?, &element)
                    .is_some_and(|bounds| !bounds.contains(&at));
                if released && elsewhere {
                    self.pointer_to(point(px(-1.), px(-1.)))?;
                }
                Ok(())
            }
            "mouseLeave" | "mouseOut" | "pointerLeave" | "pointerOut" => {
                self.pointer_to(point(px(-1.), px(-1.)))
            }
            "wheel" => {
                let at = self.spot(&element)?;
                let delta = |key: &str| -(init[key].as_f64().unwrap_or(0.) as f32);
                self.wheel(at, point(px(delta("deltaX")), px(delta("deltaY"))))
            }
            "keyDown" | "keyUp" => {
                if init["isComposing"] == Value::Bool(true) {
                    // The input method's own, by which it takes or drops what it composes: the system gives it to
                    // no app, so nothing hears it here.
                    return Ok(());
                }
                let key = keys::named(init["key"].as_str().unwrap_or_default())
                    .map_err(|error| Stop::Play(format!("{error:#}")))?;
                let flag = |key: &str| init[key] == Value::Bool(true);
                let extra = Modifiers {
                    control: flag("ctrlKey"),
                    alt: flag("altKey"),
                    shift: flag("shiftKey"),
                    platform: flag("metaKey"),
                    function: false,
                };
                match event {
                    "keyDown" => self.key_down(&key, extra).map(|_| ())?,
                    _ => self.key_up(&key)?,
                }
                self.settle_input()
            }
            "focus" | "focusIn" => self.focus(&element),
            "blur" | "focusOut" => self.blur(&element),
            "transitionEnd" => {
                self.op(Op::TransitionEnd)?;
                self.after_action()
            }
            "animationEnd" => {
                let until = self.elapsed + PATIENCE;
                while self.elapsed < until {
                    self.op(Op::Tick(self.window.next_frame()))?;
                    if self.frame()? == 0 {
                        break;
                    }
                }
                Ok(())
            }
            "dragEnter" | "dragOver" | "drop" | "dragLeave" => self.drag(event, &element, init),
            // A paste of files, as a person makes it: the files copied, the element given focus, and the shortcut.
            // One that carries no files and no text pastes nothing a play can read back, so it is words of none.
            "paste" => {
                let carried = &init["clipboardData"];
                if carried.get("getData").is_some() {
                    return fails(
                        "native can't paste what a play's own getData answers: the clipboard holds text or files",
                    );
                }
                let paths =
                    files(&carried["files"]).map_err(|error| Stop::Play(format!("{error:#}")))?;
                self.focus(&element)?;
                self.op(match paths.is_empty() {
                    true => Op::Clipboard(String::new()),
                    false => Op::ClipboardFiles(paths),
                })?;
                self.key_down("v", secondary())?;
                self.key_up("v")?;
                self.settle_input()
            }
            other => fails(format!(
                "native can't fire {other}: no input a person makes is that event alone"
            )),
        }
    }

    /// Files dragged over the element from outside the window, and dropped, or taken away.
    fn drag(&mut self, event: &str, element: &Element, init: &Value) -> Run<()> {
        let at = self.spot(element)?;
        // A drag that carries no files (text, say) reaches no window as a drag of files: nothing hears it.
        let carries_files = (init["dataTransfer"]["types"].as_array())
            .is_none_or(|types| types.iter().any(|kind| kind == "Files"));
        if !self.dragging && !carries_files {
            return Ok(());
        }
        if !self.dragging && event != "dragLeave" {
            let paths = files(&init["dataTransfer"]["files"])
                .map_err(|error| Stop::Play(format!("{error:#}")))?;
            self.op(Op::Input(PlatformInput::FileDrop(FileDropEvent::Entered {
                position: at,
                paths: ExternalPaths(paths.into()),
            })))?;
            self.dragging = true;
        }
        let event = match event {
            "dragEnter" | "dragOver" => FileDropEvent::Pending { position: at },
            "drop" => FileDropEvent::Submit { position: at },
            _ => FileDropEvent::Exited,
        };
        if matches!(event, FileDropEvent::Submit { .. } | FileDropEvent::Exited) {
            self.dragging = false;
        }
        let gone = matches!(event, FileDropEvent::Submit { .. } | FileDropEvent::Exited);
        self.op(Op::Input(PlatformInput::FileDrop(event)))?;
        // The web's synthetic drag moves no pointer: once it is over, the pointer is on nothing again.
        if gone {
            self.pointer_to(point(px(-1.), px(-1.)))?;
        }
        self.moved = true;
        self.settle_input()
    }
}

/// Where an event says it is in the window (`clientX`, `clientY`), where it says.
fn place(said: &Value) -> Option<Point<Pixels>> {
    let at = |key: &str| Some(px(said.get(key)?.as_f64()? as f32));
    Some(point(at("clientX")?, at("clientY")?))
}

/// The modifier a shortcut takes on this platform: ⌘ on a Mac, Ctrl elsewhere (Playwright's `ControlOrMeta`).
fn secondary() -> Modifiers {
    match cfg!(target_os = "macos") {
        true => Modifiers::command(),
        false => Modifiers::control(),
    }
}

fn with_shift(mut modifiers: Modifiers, shift: bool) -> Modifiers {
    modifiers.shift |= shift;
    modifiers
}

/// The character a key named alone types (`{a}`, `{Space}`), where it types one.
fn typed_by(name: &str) -> Option<char> {
    let mut chars = name.chars();
    match (name, chars.next(), chars.next()) {
        ("space", _, _) => Some(' '),
        (_, Some(one), None) => Some(one),
        _ => None,
    }
}

/// The files a drag or a paste carries (`dataTransfer.files`, `clipboardData.files`), each made on disk with its
/// name and size, as a person drags or copies real files from the system's.
fn files(carried: &Value) -> anyhow::Result<Vec<PathBuf>> {
    let folder = std::env::temp_dir().join("althar-gallery-drops");
    std::fs::create_dir_all(&folder)?;
    let Some(files) = carried.as_array() else {
        return Ok(Vec::new());
    };
    files
        .iter()
        .map(|file| {
            let name = file["$file"].as_str().unwrap_or("file");
            let path = folder.join(name);
            let size = file["size"].as_u64().unwrap_or(0) as usize;
            std::fs::write(&path, vec![b'x'; size])?;
            Ok(path)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::has_function;
    use crate::data::{Element, ElementKind, FnRef, Value};

    #[test]
    fn finds_a_function_a_story_hands_on_however_deep() {
        let function = |name: &str| {
            Value::Fn(Rc::new(FnRef {
                name: name.into(),
                mock: false,
                module: None,
            }))
        };
        let element = |kind: ElementKind, props: Value| {
            Value::Element(Rc::new(Element {
                name: "Example".into(),
                kind,
                props,
                display: None,
                placing: None,
            }))
        };
        // A story's own component, followed to what it renders: the finder it gives `onOpen`.
        let finder = element(
            ElementKind::Component("src/chrome/Finder/Finder.tsx".into()),
            Value::object(vec![("onOpen".into(), function("onOpen"))]),
        );
        let story = element(
            ElementKind::Local(Some(Value::Array([Value::Null, finder].into()))),
            Value::object(Vec::new()),
        );
        assert!(has_function(&story, "onOpen"));
        assert!(!has_function(&story, "onClose"));
    }
}
