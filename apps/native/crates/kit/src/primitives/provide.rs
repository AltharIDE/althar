//! What a part gives the parts inside it, as a React context does: a menu its items, a radio group its choices, a
//! disclosure its trigger and fold. GPUI makes a part's children as it lays it out, so [`Provide`] puts its value where
//! they find it ([`provided`]) while its child is laid out, prepainted and painted; a part reads it once, as it renders.

use std::{
    any::{Any, TypeId},
    cell::RefCell,
    rc::Rc,
};

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};

thread_local! {
    /// What is given to the parts being made, the innermost last.
    static PROVIDED: RefCell<Vec<Rc<dyn Any>>> = const { RefCell::new(Vec::new()) };
    /// What each kept part being drawn read of it so far, the innermost last (`css::kept`).
    static READ: RefCell<Vec<Read>> = const { RefCell::new(Vec::new()) };
}

/// The kinds of what is given that a part asked for, whether there was one or not.
pub(crate) type Read = Rc<RefCell<Vec<TypeId>>>;

/// The innermost of a kind in `all`, and where.
pub(crate) fn innermost(all: &[Rc<dyn Any>], kind: TypeId) -> Option<(usize, &Rc<dyn Any>)> {
    (all.iter().enumerate().rev()).find(|(_, value)| (***value).type_id() == kind)
}

/// The innermost `T` given to the part being made, if any.
pub fn provided<T: 'static>() -> Option<Rc<T>> {
    let kind = TypeId::of::<T>();
    READ.with(|read| {
        if let Some(read) = read.borrow().last() {
            let mut read = read.borrow_mut();
            if !read.contains(&kind) {
                read.push(kind);
            }
        }
    });
    PROVIDED.with(|provided| {
        let provided = provided.borrow();
        let (_, value) = innermost(&provided, kind)?;
        value.clone().downcast::<T>().ok()
    })
}

/// All that is given to the part being made, the innermost last.
/// Out of all that gives, after a panic in it ([`crate::panicked`]).
pub(crate) fn forget() {
    PROVIDED.take();
    READ.take();
}

pub(crate) fn all() -> Vec<Rc<dyn Any>> {
    PROVIDED.with(|provided| provided.borrow().clone())
}

/// Runs `f` with `all` given to what it makes, and nothing else, and what it asks for of it said in `read`.
pub(crate) fn providing_all<R>(all: Vec<Rc<dyn Any>>, read: Read, f: impl FnOnce() -> R) -> R {
    let around = PROVIDED.with(|provided| provided.replace(all));
    READ.with(|reads| reads.borrow_mut().push(read));
    let made = f();
    READ.with(|reads| reads.borrow_mut().pop());
    PROVIDED.with(|provided| provided.replace(around));
    made
}

/// Runs `f` with `value` given to what it makes, however it ends.
pub fn providing<R>(value: Rc<dyn Any>, f: impl FnOnce() -> R) -> R {
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            PROVIDED.with(|provided| provided.borrow_mut().pop());
        }
    }
    PROVIDED.with(|provided| provided.borrow_mut().push(value));
    let _off = Off;
    f()
}

/// `child`, laid out as it is, with `value` given to every part made inside it.
pub struct Provide {
    value: Rc<dyn Any>,
    child: AnyElement,
}

impl Provide {
    pub fn new<T: 'static>(value: Rc<T>, child: impl IntoElement) -> Provide {
        Provide {
            value,
            child: child.into_any_element(),
        }
    }
}

impl Element for Provide {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = &mut self.child;
        (
            providing(self.value.clone(), || child.request_layout(window, cx)),
            (),
        )
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        providing(self.value.clone(), || child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        providing(self.value.clone(), || child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::{provided, providing};

    #[test]
    fn the_innermost_of_a_kind_is_found() {
        assert!(provided::<u32>().is_none());
        providing(Rc::new(1u32), || {
            providing(Rc::new("words"), || {
                providing(Rc::new(2u32), || {
                    assert_eq!(*provided::<u32>().unwrap(), 2);
                    assert_eq!(*provided::<&str>().unwrap(), "words");
                });
                assert_eq!(*provided::<u32>().unwrap(), 1);
            });
        });
        assert!(provided::<u32>().is_none());
    }
}
