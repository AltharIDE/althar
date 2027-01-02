//! What a file is shown as, by its name (`lib/files/formats.ts`): the one place that says which files Althar shows,
//! wherever one opens.

/// What a file shows as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileFormat {
    Pdf,
    Word,
    Sheet,
    Slides,
    Notebook,
    Table,
    Picture,
    /// A phone's photo, which no browser draws: shown where the system can make a JPEG of it.
    Photo,
    Video,
    Audio,
}

impl FileFormat {
    /// Its name as the web's `FileFormat` spells it.
    pub fn name(self) -> &'static str {
        match self {
            FileFormat::Pdf => "pdf",
            FileFormat::Word => "word",
            FileFormat::Sheet => "sheet",
            FileFormat::Slides => "slides",
            FileFormat::Notebook => "notebook",
            FileFormat::Table => "table",
            FileFormat::Picture => "picture",
            FileFormat::Photo => "photo",
            FileFormat::Video => "video",
            FileFormat::Audio => "audio",
        }
    }
}

const FORMATS: &[(&str, FileFormat)] = &[
    ("pdf", FileFormat::Pdf),
    ("docx", FileFormat::Word),
    ("xlsx", FileFormat::Sheet),
    ("pptx", FileFormat::Slides),
    ("ipynb", FileFormat::Notebook),
    ("csv", FileFormat::Table),
    ("tsv", FileFormat::Table),
    ("png", FileFormat::Picture),
    ("jpg", FileFormat::Picture),
    ("jpeg", FileFormat::Picture),
    ("gif", FileFormat::Picture),
    ("webp", FileFormat::Picture),
    ("svg", FileFormat::Picture),
    ("avif", FileFormat::Picture),
    ("bmp", FileFormat::Picture),
    ("ico", FileFormat::Picture),
    ("heic", FileFormat::Photo),
    ("heif", FileFormat::Photo),
    ("mp4", FileFormat::Video),
    ("m4v", FileFormat::Video),
    ("mov", FileFormat::Video),
    ("webm", FileFormat::Video),
    ("mp3", FileFormat::Audio),
    ("wav", FileFormat::Audio),
    ("m4a", FileFormat::Audio),
    ("ogg", FileFormat::Audio),
    ("flac", FileFormat::Audio),
];

/// Its extension, lowercased, as `/\.([a-z0-9]+)$/i` reads it: ASCII letters and digits after the last dot.
fn extension_of(path: &str) -> Option<String> {
    let tail = path.rsplit_once('.')?.1;
    let ascii = !tail.is_empty() && tail.bytes().all(|byte| byte.is_ascii_alphanumeric());
    ascii.then(|| tail.to_ascii_lowercase())
}

/// What a file shows as, or None where Althar doesn't show it: it opens in an app of its own.
pub fn format_of(path: &str) -> Option<FileFormat> {
    let extension = extension_of(path)?;
    FORMATS
        .iter()
        .find(|(name, _)| *name == extension)
        .map(|(_, format)| *format)
}

/// Whether a file that is text shows as something else first: a drawing, a table, a notebook. These formats are kept
/// as text, which a diff reads too.
pub fn is_written_format(path: &str) -> bool {
    extension_of(path)
        .is_some_and(|extension| matches!(extension.as_str(), "svg" | "csv" | "tsv" | "ipynb"))
}

/// Whether a file shows only as what it is, never as its text: a PDF or a photo, which git may take for text all the
/// same.
pub fn is_shown_format(path: &str) -> bool {
    format_of(path).is_some() && !is_written_format(path)
}

/// A file's own name, without the folders it is in.
pub fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_a_file_shows_as_by_its_extension_whatever_its_case() {
        assert_eq!(format_of("docs/Plan.PDF"), Some(FileFormat::Pdf));
        assert_eq!(format_of("a/b/report.docx"), Some(FileFormat::Word));
        assert_eq!(format_of("photo.HEIC"), Some(FileFormat::Photo));
        assert_eq!(format_of("clip.m4v"), Some(FileFormat::Video));
        assert_eq!(format_of("song.flac"), Some(FileFormat::Audio));
        assert_eq!(format_of("data.tsv").map(FileFormat::name), Some("table"));
        // What Althar doesn't show, and names with no extension it reads.
        assert_eq!(format_of("main.rs"), None);
        assert_eq!(format_of("Makefile"), None);
        assert_eq!(format_of("odd.p-df"), None);
        assert_eq!(format_of("trailing."), None);
        assert_eq!(format_of("café.é"), None);
    }

    #[test]
    fn tells_a_written_format_from_one_only_shown() {
        assert!(
            is_written_format("logo.svg")
                && is_written_format("rows.CSV")
                && is_written_format("n.ipynb")
        );
        assert!(!is_written_format("photo.png"));
        assert!(is_shown_format("photo.png") && is_shown_format("doc.pdf"));
        assert!(!is_shown_format("logo.svg") && !is_shown_format("main.rs"));
    }

    #[test]
    fn names_a_file_without_its_folders() {
        assert_eq!(name_of("a/b/c.txt"), "c.txt");
        assert_eq!(name_of("c.txt"), "c.txt");
        assert_eq!(name_of("a/b/"), "");
    }
}
