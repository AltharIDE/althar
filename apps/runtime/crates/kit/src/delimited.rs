//! CSV and TSV as RFC 4180 reads them, from their bytes, a row at a time (packages/contracts/src/tables/delimited.ts): so a
//! long file is read a piece at a time, and a page of it never waits for the rest. A cell in quotes holds separators, line
//! ends and doubled quotes; a quote inside a cell that isn't quoted is a character like any other, as spreadsheets read it.
//! A row ends at LF, CRLF or a CR alone, and a blank line is no row. What can't be a table stops it, at the line the row
//! that breaks it starts on: a quote never closed, more after a closing quote than a separator or a line's end, or a NUL,
//! which text never holds. Every byte that means something here is ASCII, which no byte of a longer UTF-8 character is, so
//! the bytes are read as they are and only a cell's own are decoded.

const QUOTE: u8 = b'"';
const CR: u8 = b'\r';
const LF: u8 = b'\n';
const NUL: u8 = 0;

const MARK: &[u8] = b"\xEF\xBB\xBF";

/// The most of a cell kept, in characters as JavaScript counts them: a table shows no more of one, and its source has it
/// whole.
pub const CELL_KEPT: usize = 4096;

/// As many bytes as a cell kept can take: a character takes at most four, and a doubled quote two.
const CELL_BYTES: usize = CELL_KEPT * 4;

/// The separator a file's name says: a comma for .csv, a tab for .tsv; none for any other.
pub fn separator_of(path: &str) -> Option<u8> {
    let (_, extension) = path.rsplit_once('.')?;
    if extension.eq_ignore_ascii_case("csv") {
        Some(b',')
    } else if extension.eq_ignore_ascii_case("tsv") {
        Some(b'\t')
    } else {
        None
    }
}

/// How many bytes a byte order mark takes at the start of `bytes`: 3 where there is one, else none.
pub fn mark_of(bytes: &[u8]) -> usize {
    if bytes.starts_with(MARK) {
        MARK.len()
    } else {
        0
    }
}

/// The rows read from a run of bytes, and where they stopped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    /// The rows read whole, each its cells; none where only counted.
    pub rows: Vec<Vec<String>>,
    /// How many were read whole.
    pub count: usize,
    /// The bytes they took, blank lines after them too: where the next row starts.
    pub used: usize,
    /// The line the next row starts on.
    pub line: usize,
    /// Where it stopped being a table: the line the row that broke it starts on.
    pub broken: Option<usize>,
}

/// How rows are read.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub separator: u8,
    /// At most how many.
    pub most: usize,
    /// These bytes are the file's last: a row they end inside is its last row, or, inside a quote, where it breaks.
    /// Otherwise such a row is left for the bytes that follow.
    pub last: bool,
    /// Whether the rows are kept, or only counted.
    pub keep: bool,
}

/// A cell's text: a quoted one without its quotes, its doubled quotes made one; one longer than [`CELL_KEPT`] cut short
/// with …, decoded no further than that, so a cell of megabytes is never read whole into a row.
fn cell_of(bytes: &[u8], doubled: bool) -> String {
    let kept = &bytes[..bytes.len().min(CELL_BYTES)];
    let read = String::from_utf8_lossy(&kept[mark_of(kept)..]);
    let text = if doubled {
        read.replace("\"\"", "\"")
    } else {
        read.into_owned()
    };
    // Never half of a character two units long.
    let mut units = 0;
    let cut = text.char_indices().find(|(_, character)| {
        units += character.len_utf16();
        units > CELL_KEPT
    });
    match cut {
        None => text,
        Some((end, _)) => format!("{}…", &text[..end]),
    }
}

/// Where one row ends: past its line's end, with its cells and the line ends it took; or why it couldn't.
enum RowEnd {
    Row {
        next: usize,
        lines: usize,
        cells: Vec<String>,
        blank: bool,
    },
    More,
    Broken,
}

/// One row from `at`.
fn row_at(bytes: &[u8], at: usize, reading: Reading) -> RowEnd {
    let Reading {
        separator,
        last,
        keep,
        ..
    } = reading;
    let mut cells = Vec::new();
    let mut lines = 0;
    let mut on = at;
    let whole = |next, lines, cells| RowEnd::Row {
        next,
        lines,
        cells,
        blank: false,
    };
    loop {
        // A cell from `on`.
        let mut end = on;
        if bytes.get(on) == Some(&QUOTE) {
            end += 1;
            let mut doubled = false;
            loop {
                match bytes.get(end) {
                    None => return if last { RowEnd::Broken } else { RowEnd::More },
                    Some(&QUOTE) => match bytes.get(end + 1) {
                        None if !last => return RowEnd::More,
                        Some(&QUOTE) => {
                            doubled = true;
                            end += 2;
                        }
                        _ => break,
                    },
                    Some(&NUL) => return RowEnd::Broken,
                    Some(&byte) => {
                        if byte == LF || (byte == CR && bytes.get(end + 1) != Some(&LF)) {
                            lines += 1;
                        }
                        end += 1;
                    }
                }
            }
            if keep {
                cells.push(cell_of(&bytes[on + 1..end], doubled));
            }
            end += 1;
        } else {
            loop {
                match bytes.get(end) {
                    None if !last => return RowEnd::More,
                    None => break,
                    Some(&byte) if byte == separator || byte == CR || byte == LF => break,
                    Some(&NUL) => return RowEnd::Broken,
                    Some(_) => end += 1,
                }
            }
            if keep {
                cells.push(cell_of(&bytes[on..end], false));
            }
        }
        on = end;
        match bytes.get(on) {
            None => return whole(on, lines, cells),
            Some(&byte) if byte == separator => on += 1,
            Some(&(CR | LF)) => break,
            Some(_) => return RowEnd::Broken,
        }
    }
    // The row's line ends here: a CR alone, CRLF or LF. A CR the bytes end on may be half of a CRLF. A line with nothing on
    // it is blank.
    let blank = on == at;
    let mut next = on + 1;
    if bytes[on] == CR {
        match bytes.get(next) {
            None if !last => return RowEnd::More,
            Some(&LF) => next += 1,
            _ => {}
        }
    }
    RowEnd::Row {
        next,
        lines: lines + 1,
        cells,
        blank,
    }
}

/// The rows in `bytes`, which start where a row does, on line `line`.
pub fn rows_in(bytes: &[u8], line: usize, reading: Reading) -> Rows {
    let mut read = Rows {
        line,
        ..Rows::default()
    };
    while read.used < bytes.len() && read.count < reading.most {
        match row_at(bytes, read.used, reading) {
            RowEnd::More => break,
            RowEnd::Broken => {
                read.broken = Some(read.line);
                return read;
            }
            RowEnd::Row {
                next,
                lines,
                cells,
                blank,
            } => {
                read.used = next;
                read.line += lines;
                if blank {
                    continue;
                }
                read.count += 1;
                if reading.keep {
                    read.rows.push(cells);
                }
            }
        }
    }
    // The blank lines after the last row read are no row of the next.
    while let Some(&byte @ (CR | LF)) = bytes.get(read.used) {
        let after = bytes.get(read.used + 1);
        if byte == CR && after.is_none() && !reading.last {
            break;
        }
        read.line += usize::from(byte == LF || after != Some(&LF));
        read.used += 1;
    }
    read
}
