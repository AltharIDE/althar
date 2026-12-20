//! A story's functions (`$fn`) as handlers a component is given: each records its calls, with their arguments, in
//! the story's call log, where a play asserts on them (`expect(args.onClick).toHaveBeenCalledWith(…)`).

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{App, Window};
use serde::Serialize;

use crate::data::FnRef;

/// One call of a story's function.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    /// The function's name: a mock's is the arg it stands for (`onClick`).
    pub name: Rc<str>,
    pub mock: bool,
    /// What it was called with, one value for each argument.
    pub args: Vec<serde_json::Value>,
}

/// Every call of a story's functions, in order.
#[derive(Clone, Default)]
pub struct CallLog(Rc<RefCell<Vec<Call>>>);

impl CallLog {
    /// Every call, in order.
    #[allow(dead_code, reason = "for plays, once the gallery runs them")]
    pub fn calls(&self) -> Vec<Call> {
        self.0.borrow().clone()
    }

    /// The calls of one function, by its name.
    #[allow(dead_code, reason = "for plays, once the gallery runs them")]
    pub fn of(&self, name: &str) -> Vec<Call> {
        self.0
            .borrow()
            .iter()
            .filter(|call| &*call.name == name)
            .cloned()
            .collect()
    }

    fn record(&self, call: Call) {
        self.0.borrow_mut().push(call);
    }
}

/// A story's function, given to a component as its handler.
#[derive(Clone)]
pub struct Handler {
    function: Rc<FnRef>,
    log: CallLog,
}

impl Handler {
    pub(super) fn new(function: Rc<FnRef>, log: CallLog) -> Handler {
        Handler { function, log }
    }

    pub fn name(&self) -> &str {
        &self.function.name
    }

    /// Whether it is a mock (`fn()`), which a play asserts on.
    #[allow(dead_code, reason = "for plays, once the gallery runs them")]
    pub fn is_mock(&self) -> bool {
        self.function.mock
    }

    /// Records a call with `args`: a tuple for several (`(id, true)`), `()` for none, or one value.
    pub fn call(&self, args: impl Serialize) {
        let args = match serde_json::to_value(args) {
            Ok(serde_json::Value::Null) => Vec::new(),
            Ok(serde_json::Value::Array(args)) => args,
            Ok(one) => vec![one],
            Err(error) => vec![serde_json::Value::String(format!("unrecordable: {error}"))],
        };
        self.log.record(Call {
            name: self.function.name.clone(),
            mock: self.function.mock,
            args,
        });
    }

    /// A GPUI listener that records a call with no arguments: `.on_click(handler.listener())`.
    pub fn listener<Event>(&self) -> impl Fn(&Event, &mut Window, &mut App) + 'static {
        let handler = self.clone();
        move |_, _, _| handler.call(())
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::{CallLog, Handler};
    use crate::data::FnRef;

    #[test]
    fn records_each_call_with_its_arguments() {
        let log = CallLog::default();
        let handler = Handler::new(
            Rc::new(FnRef {
                name: "onClick".into(),
                mock: true,
                module: None,
            }),
            log.clone(),
        );
        handler.call(());
        handler.call(("task-1", true));
        handler.call("one");
        let calls = log.of("onClick");
        assert_eq!(calls.len(), 3);
        assert!(calls[0].args.is_empty() && calls[0].mock);
        assert_eq!(
            calls[1].args,
            [serde_json::json!("task-1"), serde_json::json!(true)]
        );
        assert_eq!(calls[2].args, [serde_json::json!("one")]);
    }
}
