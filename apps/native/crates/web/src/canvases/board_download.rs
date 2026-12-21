//! One board of a canvas of boards, downloaded on its own: the formats it saves as and the sizes it draws at
//! (`apps/desktop/src/overlay/boardDownload.ts`, which the main process checks a download against).

/// A drawing (PNG, JPG) at a size; a PDF at the board's own; an SVG board's own file, as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BoardFormat {
    Png,
    Jpg,
    Pdf,
    Svg,
}

impl BoardFormat {
    pub fn parse(text: &str) -> Option<BoardFormat> {
        match text {
            "png" => Some(BoardFormat::Png),
            "jpg" => Some(BoardFormat::Jpg),
            "pdf" => Some(BoardFormat::Pdf),
            "svg" => Some(BoardFormat::Svg),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            BoardFormat::Png => "png",
            BoardFormat::Jpg => "jpg",
            BoardFormat::Pdf => "pdf",
            BoardFormat::Svg => "svg",
        }
    }
}

/// How many of the file's pixels to each of the board's: its own size, or twice or three times it.
pub const BOARD_SCALES: [u32; 3] = [1, 2, 3];

/// The most a drawing can be on a side, and in all: what the drawing window's surface holds.
pub const BOARD_MOST_SIDE: f64 = 16_384.0;
pub const BOARD_MOST_PIXELS: f64 = 120_000_000.0;

/// What a board downloads as: an SVG board as its own file too.
pub fn board_formats(file: &str) -> &'static [BoardFormat] {
    use BoardFormat::*;
    if file.to_ascii_lowercase().ends_with(".svg") {
        &[Png, Jpg, Pdf, Svg]
    } else {
        &[Png, Jpg, Pdf]
    }
}

/// Whether a format is drawn at a size: a PDF and an SVG keep the board's own.
pub fn sized(format: BoardFormat) -> bool {
    matches!(format, BoardFormat::Png | BoardFormat::Jpg)
}

/// The pixels a board is drawn at, at a scale (`Math.round`).
pub fn pixels_of(width: f64, height: f64, scale: f64) -> (f64, f64) {
    (
        (width * scale + 0.5).floor(),
        (height * scale + 0.5).floor(),
    )
}

/// Whether a board can be drawn at a scale.
pub fn draws_at(width: f64, height: f64, scale: f64) -> bool {
    let (width, height) = pixels_of(width, height, scale);
    width >= 1.0
        && height >= 1.0
        && width <= BOARD_MOST_SIDE
        && height <= BOARD_MOST_SIDE
        && width * height <= BOARD_MOST_PIXELS
}

/// The file's name: the board's, with its scale where it is drawn larger, as designers name them (`Home@3x`).
pub fn board_file_name(name: &str, format: BoardFormat, scale: u32) -> String {
    if sized(format) && scale != 1 {
        format!("{name}@{scale}x")
    } else {
        name.to_string()
    }
}
