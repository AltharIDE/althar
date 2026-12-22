//! A CSV or TSV beside the thread, as a table (the renderer's `shared/thread/TableDocument.tsx`): its first page as it
//! opens, as it is now, and each page after it as the person scrolls near the end of those read, never the whole file at
//! once; how many rows it has, counted apart; and its source, read only once it is asked for, or where it doesn't read as
//! a table, under what is wrong. Each is read again at a new version, as the agent changes it, what it showed standing
//! until the new one is read.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::reads::{Again, Read, Watch, keys};
use althar_client::{Failed, Workspace};
use althar_contract::{
    CodeFileContent, CodeFound, CodeText, CountTableRowsSuccess, ErrorCode, Lane, TablePage,
    TablePlace,
};
use althar_kit_reads::shell::{DocRef, TableRef};
use althar_kit_thread::table_panel::{TablePanel, TablePanelProps, TableWay};
use gpui_kit::{App, SharedString, Window};

use crate::model::{Scope, State};
use crate::shared::code::finds::text_read;
use crate::shared::code::view::{CodeBeside, FoundWatch, read_of};

/// How many rows a page of a table is (the contract's `TABLE_PAGE`).
const TABLE_PAGE: usize = 200;

/// How many cells the panel holds, in so many rows at most: past them it says how many rows there are, and the editor has
/// the rest.
const HELD_CELLS: usize = 150_000;
const HELD_ROWS: usize = 5_000;

/// How many rows of a table so many columns wide the panel holds: as many as [`HELD_CELLS`] make, up to [`HELD_ROWS`],
/// and a page at least.
fn held_of(columns: usize) -> usize {
    (HELD_CELLS / columns.max(1)).clamp(TABLE_PAGE, HELD_ROWS)
}

/// A table's head and rows as the kit draws them, up to `rows` of them.
pub fn table_of<'a>(
    head: &[String],
    pages: impl Iterator<Item = &'a TablePage>,
    rows: usize,
    total: Option<usize>,
) -> TableRef {
    let cells = |row: &[String]| -> Vec<SharedString> {
        row.iter().map(|cell| cell.clone().into()).collect()
    };
    TableRef {
        head: cells(head),
        rows: pages
            .flat_map(|page| page.rows.iter())
            .take(rows)
            .map(|row| cells(row))
            .collect(),
        total,
    }
}

/// Whether a read was refused as no table: one that doesn't read as one, or, with `large`, one too large to.
pub fn no_table(failed: &Failed, large: bool) -> bool {
    matches!(
        &failed.error().code,
        Some(ErrorCode::TableRefused(refused))
            if refused.why.as_str() == "broken" || (large && refused.why.as_str() == "too_large")
    )
}

/// What the panel reads of the file as it was last changed.
#[derive(Default)]
struct Reading {
    version: Option<String>,
    pages: Vec<Watch<TablePage>>,
    counted: Option<Watch<CountTableRowsSuccess>>,
    /// Where the file is, and its source, once asked for.
    found: Option<FoundWatch>,
    text: Option<Watch<CodeText>>,
}

/// A table drawn, and what it was made of: how many pages, and the count under them.
type Drawn = (usize, Option<usize>, Rc<TableRef>);

pub struct TableDocument {
    workspace: Rc<Workspace>,
    code: CodeBeside,
    thread_id: String,
    path: SharedString,
    /// Which file it is.
    source: String,
    reading: RefCell<Reading>,
    drawn: RefCell<Option<Drawn>>,
    /// What it showed last, standing while a new version's first page and count are read: at first, what its card read.
    shown: RefCell<Option<Rc<TableRef>>>,
    opened: Cell<bool>,
    way: State<TableWay>,
    scope: Scope,
}

impl TableDocument {
    pub fn new(
        workspace: Rc<Workspace>,
        code: CodeBeside,
        thread_id: &str,
        doc: &DocRef,
        source: String,
        scope: &Scope,
    ) -> TableDocument {
        TableDocument {
            workspace,
            code,
            thread_id: thread_id.to_owned(),
            path: doc.path.clone().unwrap_or_else(|| source.clone().into()),
            source,
            reading: RefCell::default(),
            drawn: RefCell::default(),
            shown: RefCell::new(doc.table.clone().map(Rc::new)),
            opened: Cell::new(false),
            way: State::new(TableWay::Table, scope),
            scope: scope.clone(),
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    fn watch<T: 'static>(&self, read: &Read<T>) -> Watch<T> {
        let told = self.scope.clone();
        self.workspace
            .reads()
            .watch(read, true, move || told.changed())
    }

    fn page(&self, version: &str, after: Option<TablePlace>) -> Watch<TablePage> {
        self.watch(&keys::table(&self.thread_id, &self.source, version, after))
    }

    /// Starts over at a new version, from its first page: read again as it opens, whatever was read before.
    fn at(&self, version: &str) {
        if self.reading.borrow().version.as_deref() == Some(version) {
            return;
        }
        let first = self.page(version, None);
        if !self.opened.replace(true) {
            self.workspace.reads().invalidate(
                &keys::table(&self.thread_id, &self.source, version, None).key,
                Again::Shown,
                Lane::Immediate,
            );
        }
        *self.reading.borrow_mut() = Reading {
            version: Some(version.to_owned()),
            pages: vec![first],
            ..Reading::default()
        };
        self.drawn.take();
    }

    /// Its source, as written: absent while it is found and read, none where it can't be.
    fn written(&self, version: &str) -> Option<Option<althar_kit_reads::code::CodeRead>> {
        if self.reading.borrow().found.is_none() {
            let found = self.code.find(&self.source);
            self.reading.borrow_mut().found = Some(found);
        }
        let file = {
            let reading = self.reading.borrow();
            let found = reading.found.as_ref()?;
            if found.failed().is_some() {
                return Some(None);
            }
            // Found as no file it can read (too large to show as written, or gone), it has no source to show.
            match found.data()?.get(&self.source) {
                Some(CodeFound::CodeFile(file)) if file.content == CodeFileContent::Text => {
                    file.path.clone()
                }
                _ => return Some(None),
            }
        };
        if self.reading.borrow().text.is_none() {
            let mut read = text_read(&self.thread_id, &file, None, None);
            read.key = read.key.of(version.to_owned());
            let text = self.watch(&read);
            self.reading.borrow_mut().text = Some(text);
        }
        let reading = self.reading.borrow();
        let text = reading.text.as_ref()?;
        match (text.failed(), text.data()) {
            (Some(_), _) => Some(None),
            (None, Some(text)) => Some(Some(read_of(&text))),
            (None, None) => None,
        }
    }

    /// The panel, with the file as it was last changed at `version`.
    pub fn panel(
        self: &Rc<Self>,
        version: &str,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> TablePanel {
        self.at(version);
        let read: Vec<Rc<TablePage>> = {
            let reading = self.reading.borrow();
            reading.pages.iter().map_while(|page| page.data()).collect()
        };
        let first = read.first().cloned();
        if first.as_ref().is_some_and(|first| first.next.is_some())
            && self.reading.borrow().counted.is_none()
        {
            let counted = self.watch(&keys::table_rows(&self.thread_id, &self.source, version));
            self.reading.borrow_mut().counted = Some(counted);
        }
        let reading = self.reading.borrow();
        let whole = read.len() == reading.pages.len();
        let next = read
            .last()
            .filter(|_| whole)
            .and_then(|page| page.next.clone());
        let rows: usize = read.iter().map(|page| page.rows.len()).sum();
        let held = held_of(first.as_ref().map_or(0, |first| first.head.len()));
        let counting = reading
            .counted
            .as_ref()
            .is_some_and(|counted| counted.data().is_none() && counted.failed().is_none());
        // Read to its end, it has the rows read; otherwise as many as were counted.
        let total = match whole && next.is_none() {
            true => Some(rows),
            false => reading
                .counted
                .as_ref()
                .and_then(|counted| counted.data())
                .map(|counted| counted.rows.get() as usize),
        }
        .or_else(|| {
            let shown = self.shown.borrow();
            shown.as_ref().filter(|_| counting)?.total
        });
        if let Some(first) = &first {
            let mut drawn = self.drawn.borrow_mut();
            let stands =
                matches!(&*drawn, Some((pages, was, _)) if *pages == read.len() && *was == total);
            if !stands {
                let table = Rc::new(table_of(
                    &first.head,
                    read.iter().map(Rc::as_ref),
                    held,
                    total,
                ));
                *drawn = Some((read.len(), total, table.clone()));
                *self.shown.borrow_mut() = Some(table);
            }
        }
        // Its first rows may read while a later one doesn't, which a later page or counting them finds.
        let error = reading
            .pages
            .iter()
            .find_map(|page| page.failed())
            .or_else(|| {
                let failed = reading.counted.as_ref()?.failed()?;
                no_table(&failed, false).then_some(failed)
            })
            .map(|failed| SharedString::from(failed.words()));
        // A page still being read is more to come: nothing says the rows stop there while it is.
        let pending = reading
            .pages
            .iter()
            .any(|page| page.data().is_none() && page.failed().is_none());
        let more = (next.is_some() || pending) && rows < held;
        drop(reading);
        let way = *self.way.get();
        let source = (way == TableWay::Source || error.is_some())
            .then(|| self.written(version))
            .flatten();
        let props = TablePanelProps {
            path: self.path.clone(),
            table: self.shown.borrow().as_deref().cloned(),
            more,
            error,
            source,
            way: Some(way),
            default_way: None,
        };
        let id = SharedString::from(format!("table:{}", self.source));
        let (reads, chosen, version) = (self.clone(), self.clone(), version.to_owned());
        TablePanel::new(id, props, on_close)
            .on_more(move |_, _| {
                if let Some(next) = next.clone() {
                    reads.more(&version, next);
                }
            })
            .on_way_change(move |way, _, _| chosen.way.set(way))
    }

    /// Reads the page after those read, once.
    fn more(&self, version: &str, next: TablePlace) {
        {
            let reading = self.reading.borrow();
            let asked = reading.pages.last().is_none_or(|page| {
                page.data()
                    .is_none_or(|page| page.next.as_ref() != Some(&next))
            });
            if asked || reading.version.as_deref() != Some(version) {
                return;
            }
        }
        let page = self.page(version, Some(next));
        self.reading.borrow_mut().pages.push(page);
        self.scope.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_holds_fewer_rows_of_a_wide_table_and_a_page_at_least() {
        assert_eq!(held_of(0), HELD_ROWS);
        assert_eq!(held_of(30), 5_000);
        assert_eq!(held_of(100), 1_500);
        assert_eq!(held_of(10_000), TABLE_PAGE);
    }

    #[test]
    fn its_pages_are_one_table_up_to_what_it_holds() {
        let page = |rows: &[&str]| TablePage {
            head: vec!["name".into()],
            rows: rows.iter().map(|cell| vec![(*cell).to_owned()]).collect(),
            ..TablePage::default()
        };
        let pages = [page(&["a", "b"]), page(&["c", "d"])];
        let table = table_of(&pages[0].head, pages.iter(), 3, Some(9));
        assert_eq!(table.head, ["name"]);
        assert_eq!(table.rows, [["a"], ["b"], ["c"]]);
        assert_eq!(table.total, Some(9));
    }
}
