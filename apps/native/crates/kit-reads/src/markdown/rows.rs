//! The rows of a table written as HTML, for a screen reader. The table is one grid of its cells, as a cell may stand in
//! several rows, so nothing of the layout holds a row's: here a row is an empty part across its line of the grid, and
//! draws the cells that start in it, which the grid has laid out.

use std::{cell::RefCell, rc::Rc};

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::El,
    observe::Observe as _,
};
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId,
    InteractiveElement as _, IntoElement, LayoutId, ParentElement as _, Pixels, Role,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};

/// The cells of a row, laid out by the table's grid and drawn by the row.
#[derive(Clone)]
pub(super) struct Row {
    id: ElementId,
    cells: Rc<RefCell<Vec<AnyElement>>>,
}

impl Row {
    pub(super) fn new(id: ElementId) -> Row {
        Row {
            id,
            cells: Rc::default(),
        }
    }

    /// The row itself, on the grid's line `line`: before its cells among what the grid holds.
    pub(super) fn part(&self, line: usize) -> El {
        let cells = self.clone();
        El::new()
            .tag("tr")
            .style("grid-column", "1 / -1")
            .style("grid-row", line.to_string())
            .on(div().id(self.id.clone()).role(Role::Row))
            .finish(move |row| row.child(Cells(cells)).observe().into_any_element())
    }

    /// `cell`, which the grid lays out where it stands among what it holds, for the row to draw.
    pub(super) fn holds(&self, cell: El) -> El {
        let row = self.clone();
        cell.around(move |cell| {
            Held {
                cell: Some(cell),
                row,
            }
            .into_any_element()
        })
    }
}

/// What a row holds, drawn where the grid laid it out.
struct Cells(Row);

impl Element for Cells {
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
        let mut nothing = div().absolute().size_0().into_any_element();
        (nothing.request_layout(window, cx), ())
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
        for cell in self.0.cells.borrow_mut().iter_mut() {
            cell.prepaint(window, cx);
        }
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
        for cell in self.0.cells.borrow_mut().iter_mut() {
            cell.paint(window, cx);
        }
    }
}

/// A cell among what the grid holds: laid out there, and drawn by its row.
struct Held {
    cell: Option<AnyElement>,
    row: Row,
}

impl Element for Held {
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
        let mut cell = self.cell.take().expect("a cell is laid out once");
        // It is known by where it is drawn: in the row.
        let laid = window.with_id(self.row.id.clone(), |window| {
            cell.request_layout(window, cx)
        });
        self.row.cells.borrow_mut().push(cell);
        (laid, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

/// A cell's host, which says how many rows and columns it stands in.
pub(super) fn cell(td: El, down: usize, across: usize) -> El {
    td.finish(move |cell| {
        let spans = Aria {
            row_span: (down > 1).then_some(down),
            column_span: (across > 1).then_some(across),
            ..Aria::default()
        };
        cell.aria(spans).observe().into_any_element()
    })
}
