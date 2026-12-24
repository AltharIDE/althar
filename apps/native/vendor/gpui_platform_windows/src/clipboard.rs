use std::{os::windows::ffi::OsStrExt as _, sync::LazyLock};

use anyhow::Result;
use gpui_util::collections::FxHashMap;
use itertools::Itertools;
use windows::Win32::{
    Foundation::{HANDLE, HGLOBAL},
    System::{
        DataExchange::{
            CloseClipboard, CountClipboardFormats, EmptyClipboard, EnumClipboardFormats,
            GetClipboardData, GetClipboardFormatNameW, OpenClipboard, RegisterClipboardFormatW,
            SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT},
    },
    UI::Shell::{DROPFILES, DragQueryFileW, HDROP},
};
use windows::core::{Owned, PCWSTR};

use gpui::{
    ClipboardEntry, ClipboardItem, ClipboardString, ExternalDragPayload, ExternalPaths, Image,
    ImageFormat, hash,
};

const DRAGDROP_GET_FILES_COUNT: u32 = 0xFFFFFFFF;

static CLIPBOARD_HASH_FORMAT: LazyLock<u32> =
    LazyLock::new(|| register_clipboard_format(windows::core::w!("GPUI internal text hash")));
static CLIPBOARD_METADATA_FORMAT: LazyLock<u32> =
    LazyLock::new(|| register_clipboard_format(windows::core::w!("GPUI internal metadata")));
static CLIPBOARD_HTML_FORMAT: LazyLock<u32> =
    LazyLock::new(|| register_clipboard_format(windows::core::w!("HTML Format")));
static LINK_FORMAT: LazyLock<u32> =
    LazyLock::new(|| register_clipboard_format(windows::core::w!("UniformResourceLocatorW")));
static FILES_FORMAT: LazyLock<u32> =
    LazyLock::new(|| register_clipboard_format(windows::core::w!("FileGroupDescriptorW")));
/// What a file named in [`FILES_FORMAT`] holds, asked for by its place there.
pub(crate) static CONTENTS_FORMAT: LazyLock<u32> =
    LazyLock::new(|| register_clipboard_format(windows::core::w!("FileContents")));
static CLIPBOARD_SVG_FORMAT: LazyLock<u32> =
    LazyLock::new(|| register_clipboard_format(windows::core::w!("image/svg+xml")));
static CLIPBOARD_GIF_FORMAT: LazyLock<u32> =
    LazyLock::new(|| register_clipboard_format(windows::core::w!("GIF")));
static CLIPBOARD_PNG_FORMAT: LazyLock<u32> =
    LazyLock::new(|| register_clipboard_format(windows::core::w!("PNG")));
static CLIPBOARD_JPG_FORMAT: LazyLock<u32> =
    LazyLock::new(|| register_clipboard_format(windows::core::w!("JFIF")));

static IMAGE_FORMATS_MAP: LazyLock<FxHashMap<u32, ImageFormat>> = LazyLock::new(|| {
    let mut map = FxHashMap::default();
    map.insert(*CLIPBOARD_PNG_FORMAT, ImageFormat::Png);
    map.insert(*CLIPBOARD_GIF_FORMAT, ImageFormat::Gif);
    map.insert(*CLIPBOARD_JPG_FORMAT, ImageFormat::Jpeg);
    map.insert(*CLIPBOARD_SVG_FORMAT, ImageFormat::Svg);
    map
});

fn register_clipboard_format(format: PCWSTR) -> u32 {
    let ret = unsafe { RegisterClipboardFormatW(format) };
    if ret == 0 {
        panic!(
            "Error when registering clipboard format: {}",
            std::io::Error::last_os_error()
        );
    }
    log::debug!(
        "Registered clipboard format {} as {}",
        unsafe { format.display() },
        ret
    );
    ret
}

fn get_clipboard_data(format: u32) -> Option<LockedGlobal> {
    let global = HGLOBAL(unsafe { GetClipboardData(format).ok() }?.0);
    LockedGlobal::lock(global)
}

pub(crate) fn write_to_clipboard(item: ClipboardItem) {
    let Some(_clip) = ClipboardGuard::open() else {
        return;
    };

    let result: Result<()> = (|| {
        unsafe { EmptyClipboard()? };
        for entry in item.entries() {
            match entry {
                ClipboardEntry::String(string) => write_string(string)?,
                ClipboardEntry::Image(image) => write_image(image)?,
                ClipboardEntry::ExternalPaths(_) => {}
            }
        }
        Ok(())
    })();

    if let Err(e) = result {
        log::error!("Failed to write to clipboard: {e}");
    }
}

pub(crate) fn read_from_clipboard() -> Option<ClipboardItem> {
    let _clip = ClipboardGuard::open()?;

    let mut entries = Vec::new();
    let mut have_text = false;
    let mut have_image = false;
    let mut have_files = false;

    let count = unsafe { CountClipboardFormats() };
    let mut format = 0;
    for _ in 0..count {
        format = unsafe { EnumClipboardFormats(format) };

        if !have_text && format == CF_UNICODETEXT.0 as u32 {
            if let Some(entry) = read_string() {
                entries.push(entry);
                have_text = true;
            }
        } else if !have_image && is_image_format(format) {
            if let Some(entry) = read_image(format) {
                entries.push(entry);
                have_image = true;
            }
        } else if !have_files && format == CF_HDROP.0 as u32 {
            if let Some(entry) = read_files() {
                entries.push(entry);
                have_files = true;
            }
        }
    }

    if entries.is_empty() {
        log_unsupported_clipboard_formats();
        return None;
    }
    Some(ClipboardItem { entries })
}

pub(crate) fn with_file_names<F>(hdrop: HDROP, mut f: F)
where
    F: FnMut(String),
{
    let file_count = unsafe { DragQueryFileW(hdrop, DRAGDROP_GET_FILES_COUNT, None) };
    for file_index in 0..file_count {
        let filename_length = unsafe { DragQueryFileW(hdrop, file_index, None) } as usize;
        let mut buffer = vec![0u16; filename_length + 1];
        let ret = unsafe { DragQueryFileW(hdrop, file_index, Some(buffer.as_mut_slice())) };
        if ret == 0 {
            log::error!("unable to read file name of dragged file");
            continue;
        }
        match String::from_utf16(&buffer[0..filename_length]) {
            Ok(file_name) => f(file_name),
            Err(e) => log::error!("dragged file name is not UTF-16: {}", e),
        }
    }
}

/// Memory of the system's own with a copy of `data`, whose the caller is.
fn global_of<T>(data: &[T]) -> Result<Owned<HGLOBAL>> {
    unsafe {
        let global = Owned::new(GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(data))?);
        let ptr = GlobalLock(*global);
        anyhow::ensure!(!ptr.is_null(), "GlobalLock returned null");
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr as _, data.len());
        GlobalUnlock(*global).ok();
        Ok(global)
    }
}

fn set_clipboard_bytes<T>(data: &[T], format: u32) -> Result<()> {
    let global = global_of(data)?;
    unsafe { SetClipboardData(format, Some(HANDLE(global.0)))? };
    // SetClipboardData succeeded — the system now owns the memory.
    std::mem::forget(global);
    Ok(())
}

/// The name a link's shortcut is given: the words it was shown with, or its address, less what no file's name may hold.
fn shortcut_name(html: Option<&str>, link: &str) -> String {
    let mut words = String::new();
    let mut in_tag = false;
    for letter in html.unwrap_or_default().chars() {
        match letter {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => words.push(letter),
            _ => {}
        }
    }
    let words = (words.replace("&lt;", " ").replace("&gt;", " "))
        .replace("&quot;", " ")
        .replace("&nbsp;", " ")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    let clean = |words: &str| -> String {
        let kept: String = (words.chars())
            .map(|letter| match letter {
                '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
                letter if letter.is_control() => ' ',
                letter => letter,
            })
            .collect();
        let kept = kept.split_whitespace().join(" ");
        let short: String = kept.chars().take(80).collect();
        short.trim_matches([' ', '.']).to_owned()
    };
    let (_, address) = link.split_once("://").unwrap_or(("", link));
    [clean(&words), clean(address)]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| "Link".into())
}

/// A link as a file a folder keeps, which Explorer makes of nothing else: its shortcut's name and size
/// (`FILEGROUPDESCRIPTORW`, of one), and what is in it. `None` for an address that would write more lines there than its own.
fn shortcut_of(name: &str, link: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    const HAS_SIZE: u32 = 0x40;
    const NAME_UNITS: usize = 260;
    if !link.is_ascii() || link.chars().any(char::is_control) {
        return None;
    }
    let contents = format!("[InternetShortcut]\r\nURL={link}\r\n").into_bytes();
    // Named so no device is (`CON`): a file's name before its ending is what Windows reads as one.
    let mut units: Vec<u16> = format!("{name}.url").encode_utf16().collect();
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")))
    {
        units.insert(0, u16::from(b'_'));
    }
    units.resize(NAME_UNITS, 0);
    let mut files = Vec::new();
    files.extend(1u32.to_le_bytes());
    files.extend(HAS_SIZE.to_le_bytes());
    // Its class, icon, place, attributes and dates, none of them said, and the upper half of its size.
    files.extend([0u8; 16 + 8 + 8 + 4 + 24 + 4]);
    files.extend((contents.len() as u32).to_le_bytes());
    files.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
    Some((files, contents))
}

/// What a drag out offers other apps, each by its format: its files, its link's address and shortcut, its HTML and its words.
pub(crate) fn dragged_out(payload: &ExternalDragPayload) -> Result<Vec<(u16, HGLOBAL)>> {
    let item = payload.item();
    let mut formats = Vec::new();
    let mut offer = |format: u32, global: Owned<HGLOBAL>| {
        // The data object's to free, once it is set.
        formats.push((format as u16, *global));
        std::mem::forget(global);
    };
    let mut names: Vec<u16> = (item.entries().iter())
        .filter_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) => Some(paths.paths()),
            _ => None,
        })
        .flatten()
        .flat_map(|path| path.as_os_str().encode_wide().chain(Some(0)))
        .collect();
    if !names.is_empty() {
        // Ended by a name that is empty, after a head that says where the names start and that they are wide.
        names.push(0);
        let head = [size_of::<DROPFILES>() as u32, 0, 0, 0, 1];
        let mut list: Vec<u8> = head.iter().flat_map(|part| part.to_le_bytes()).collect();
        list.extend(names.iter().flat_map(|unit| unit.to_le_bytes()));
        offer(CF_HDROP.0 as u32, global_of(&list)?);
    }
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() };
    if let Some(link) = payload.link() {
        offer(*LINK_FORMAT, global_of(&wide(&link))?);
        if let Some((files, contents)) = shortcut_of(&shortcut_name(item.html(), &link), &link) {
            offer(*FILES_FORMAT, global_of(&files)?);
            offer(*CONTENTS_FORMAT, global_of(&contents)?);
        }
    }
    if let Some(html) = item.html() {
        offer(
            *CLIPBOARD_HTML_FORMAT,
            global_of(html_format(html).as_bytes())?,
        );
    }
    if let Some(text) = payload.words() {
        let text = text
            .replace('\0', " ")
            .replace("\r\n", "\n")
            .replace('\n', "\r\n");
        offer(CF_UNICODETEXT.0 as u32, global_of(&wide(&text))?);
    }
    Ok(formats)
}

fn get_clipboard_string(format: u32) -> Option<String> {
    let locked = get_clipboard_data(format)?;
    let bytes = locked.as_bytes();
    let words_len = bytes.len() / std::mem::size_of::<u16>();
    if words_len == 0 {
        return Some(String::new());
    }
    let slice = unsafe { std::slice::from_raw_parts(bytes.as_ptr() as *const u16, words_len) };
    let actual_len = slice.iter().position(|&c| c == 0).unwrap_or(words_len);
    Some(String::from_utf16_lossy(&slice[..actual_len]))
}

fn is_image_format(format: u32) -> bool {
    IMAGE_FORMATS_MAP.contains_key(&format) || format == CF_DIB.0 as u32
}

fn write_string(item: &ClipboardString) -> Result<()> {
    // CF_UNICODETEXT is null-terminated, so replace embedded NUL characters with spaces.
    let text = item.text.replace('\0', " ").replace("\r\n", "\n");
    // Windows applications expect CRLF line endings in CF_UNICODETEXT.
    let wide: Vec<u16> = text
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain(Some(0))
        .collect_vec();
    set_clipboard_bytes(&wide, CF_UNICODETEXT.0 as u32)?;

    if let Some(html) = item.html.as_ref() {
        set_clipboard_bytes(html_format(html).as_bytes(), *CLIPBOARD_HTML_FORMAT)?;
    }

    if let Some(metadata) = item.metadata.as_ref() {
        let hash_bytes = ClipboardString::text_hash(&text).to_ne_bytes();
        set_clipboard_bytes(&hash_bytes, *CLIPBOARD_HASH_FORMAT)?;

        let wide: Vec<u16> = metadata.encode_utf16().chain(Some(0)).collect_vec();
        set_clipboard_bytes(&wide, *CLIPBOARD_METADATA_FORMAT)?;
    }
    Ok(())
}

/// HTML as Windows' clipboard has it: a head that says where the page and the fragment copied start
/// and end, in bytes from its own start, each number as wide whatever it is, then the page.
fn html_format(fragment: &str) -> String {
    const START: &str = "<html>\r\n<body>\r\n<!--StartFragment-->";
    const END: &str = "<!--EndFragment-->\r\n</body>\r\n</html>";
    let head = |page: usize, page_end: usize, copied: usize, copied_end: usize| {
        format!(
            "Version:0.9\r\nStartHTML:{page:010}\r\nEndHTML:{page_end:010}\r\n\
             StartFragment:{copied:010}\r\nEndFragment:{copied_end:010}\r\n"
        )
    };
    let fragment = fragment.replace('\0', "");
    let page = head(0, 0, 0, 0).len();
    let copied = page + START.len();
    let copied_end = copied + fragment.len();
    let head = head(page, copied_end + END.len(), copied, copied_end);
    // Ended by a zero, as Chromium ends it.
    format!("{head}{START}{fragment}{END}\0")
}

fn write_image(item: &Image) -> Result<()> {
    let native_format = match item.format {
        ImageFormat::Svg => Some(*CLIPBOARD_SVG_FORMAT),
        ImageFormat::Gif => Some(*CLIPBOARD_GIF_FORMAT),
        ImageFormat::Png => Some(*CLIPBOARD_PNG_FORMAT),
        ImageFormat::Jpeg => Some(*CLIPBOARD_JPG_FORMAT),
        _ => None,
    };
    if let Some(format) = native_format {
        set_clipboard_bytes(item.bytes(), format)?;
    }

    // Also provide a PNG copy for broad compatibility.
    // SVG can't be rasterized by the image crate, so skip it.
    if item.format != ImageFormat::Svg && native_format != Some(*CLIPBOARD_PNG_FORMAT) {
        if let Some(png_bytes) = convert_to_png(item.bytes(), item.format) {
            set_clipboard_bytes(&png_bytes, *CLIPBOARD_PNG_FORMAT)?;
        }
    }
    Ok(())
}

fn convert_to_png(bytes: &[u8], format: ImageFormat) -> Option<Vec<u8>> {
    let img_format = gpui_to_image_format(format)?;
    let image = image::load_from_memory_with_format(bytes, img_format)
        .map_err(|e| log::warn!("Failed to decode image for PNG conversion: {e}"))
        .ok()?;
    let mut buf = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .map_err(|e| log::warn!("Failed to encode PNG: {e}"))
        .ok()?;
    Some(buf)
}

fn read_string() -> Option<ClipboardEntry> {
    // Normalize to LF so that apps the same line endings on every platform.
    let text = get_clipboard_string(CF_UNICODETEXT.0 as u32)?.replace("\r\n", "\n");
    let metadata = read_clipboard_metadata(&text);
    Some(ClipboardEntry::String(ClipboardString {
        text,
        metadata,
        html: None,
    }))
}

fn read_clipboard_metadata(text: &str) -> Option<String> {
    let locked = get_clipboard_data(*CLIPBOARD_HASH_FORMAT)?;
    let hash_bytes: [u8; 8] = locked.as_bytes().get(..8)?.try_into().ok()?;
    let hash = u64::from_ne_bytes(hash_bytes);
    if hash != ClipboardString::text_hash(text) {
        return None;
    }
    get_clipboard_string(*CLIPBOARD_METADATA_FORMAT)
}

fn read_image(format: u32) -> Option<ClipboardEntry> {
    let locked = get_clipboard_data(format)?;
    let (bytes, image_format) = if format == CF_DIB.0 as u32 {
        (convert_dib_to_bmp(locked.as_bytes())?, ImageFormat::Bmp)
    } else {
        let image_format = *IMAGE_FORMATS_MAP.get(&format)?;
        (locked.as_bytes().to_vec(), image_format)
    };
    let id = hash(&bytes);
    Some(ClipboardEntry::Image(Image {
        format: image_format,
        bytes,
        id,
    }))
}

fn read_files() -> Option<ClipboardEntry> {
    let locked = get_clipboard_data(CF_HDROP.0 as u32)?;
    let hdrop = HDROP(locked.ptr as *mut _);
    let mut filenames = Vec::new();
    with_file_names(hdrop, |name| filenames.push(std::path::PathBuf::from(name)));
    Some(ClipboardEntry::ExternalPaths(ExternalPaths(
        filenames.into(),
    )))
}

/// DIB is BMP without the 14-byte BITMAPFILEHEADER. Prepend one.
fn convert_dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }

    let header_size = u32::from_le_bytes(dib[0..4].try_into().ok()?);
    let bit_count = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(dib[16..20].try_into().ok()?);

    let color_table_size = if bit_count <= 8 {
        let colors_used = u32::from_le_bytes(dib[32..36].try_into().ok()?);
        (if colors_used == 0 {
            1u32 << bit_count
        } else {
            colors_used
        }) * 4
    } else if compression == 3 {
        12 // BI_BITFIELDS
    } else {
        0
    };

    let pixel_offset = 14 + header_size + color_table_size;
    let file_size = 14 + dib.len() as u32;

    let mut bmp = Vec::with_capacity(file_size as usize);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&file_size.to_le_bytes());
    bmp.extend_from_slice(&[0u8; 4]); // reserved
    bmp.extend_from_slice(&pixel_offset.to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(bmp)
}

fn log_unsupported_clipboard_formats() {
    let count = unsafe { CountClipboardFormats() };
    let mut format = 0;
    for _ in 0..count {
        format = unsafe { EnumClipboardFormats(format) };
        let mut buffer = [0u16; 64];
        unsafe { GetClipboardFormatNameW(format, &mut buffer) };
        let format_name = String::from_utf16_lossy(&buffer);
        log::warn!(
            "Try to paste with unsupported clipboard format: {}, {}.",
            format,
            format_name
        );
    }
}

fn gpui_to_image_format(value: ImageFormat) -> Option<image::ImageFormat> {
    match value {
        ImageFormat::Png => Some(image::ImageFormat::Png),
        ImageFormat::Jpeg => Some(image::ImageFormat::Jpeg),
        ImageFormat::Webp => Some(image::ImageFormat::WebP),
        ImageFormat::Gif => Some(image::ImageFormat::Gif),
        ImageFormat::Bmp => Some(image::ImageFormat::Bmp),
        ImageFormat::Tiff => Some(image::ImageFormat::Tiff),
        other => {
            log::warn!("No image crate equivalent for format: {other:?}");
            None
        }
    }
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Option<Self> {
        match unsafe { OpenClipboard(None) } {
            Ok(()) => Some(Self),
            Err(e) => {
                log::error!("Failed to open clipboard: {e}");
                None
            }
        }
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        if let Err(e) = unsafe { CloseClipboard() } {
            log::error!("Failed to close clipboard: {e}");
        }
    }
}

/// The words of a `CF_UNICODETEXT`, as another app drags them in.
pub(crate) fn text_of(global: HGLOBAL) -> Option<String> {
    let locked = LockedGlobal::lock(global)?;
    let units: Vec<u16> = locked
        .as_bytes()
        .chunks_exact(2)
        .map(|unit| u16::from_ne_bytes([unit[0], unit[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    let text = String::from_utf16_lossy(&units).replace("\r\n", "\n");
    (!text.is_empty()).then_some(text)
}

struct LockedGlobal {
    global: HGLOBAL,
    ptr: *const u8,
    size: usize,
}

impl LockedGlobal {
    fn lock(global: HGLOBAL) -> Option<Self> {
        let size = unsafe { GlobalSize(global) };
        let ptr = unsafe { GlobalLock(global) };
        if ptr.is_null() {
            return None;
        }
        Some(Self {
            global,
            ptr: ptr as *const u8,
            size,
        })
    }

    fn as_bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.size) }
    }
}

impl Drop for LockedGlobal {
    fn drop(&mut self) {
        unsafe { GlobalUnlock(self.global).ok() };
    }
}

#[cfg(test)]
pub(crate) fn read_raw_clipboard_text() -> Option<String> {
    let _clip = ClipboardGuard::open()?;
    get_clipboard_string(CF_UNICODETEXT.0 as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_dragged_to_a_folder_is_a_shortcut_named_by_its_words() {
        use super::{shortcut_name, shortcut_of};
        let link = "https://example.com/refunds?of=1";
        let html = "<a href=\"https://example.com/\"><b>Refunds &amp; returns</b>: how?</a>";
        let name = shortcut_name(Some(html), link);
        assert_eq!(name, "Refunds & returns how");
        assert_eq!(shortcut_name(None, link), "example.com refunds of=1");
        let (files, contents) = shortcut_of(&name, link).unwrap();
        // As the system lays it out: how many, then what is said of the one, its name last.
        use windows::Win32::UI::Shell::{FILEDESCRIPTORW, FILEGROUPDESCRIPTORW};
        assert_eq!(files.len(), size_of::<FILEGROUPDESCRIPTORW>());
        assert_eq!(size_of::<FILEDESCRIPTORW>(), files.len() - 4);
        // SAFETY: as long as what is read, and read without asking that it be aligned.
        let read = unsafe { std::ptr::read_unaligned(files.as_ptr().cast::<FILEGROUPDESCRIPTORW>()) };
        let (count, one) = (read.cItems, read.fgd[0]);
        let (size, units) = (one.nFileSizeLow, one.cFileName);
        assert_eq!((count, size as usize), (1, contents.len()));
        let ends = units.iter().position(|unit| *unit == 0).unwrap();
        assert_eq!(String::from_utf16_lossy(&units[..ends]), "Refunds & returns how.url");
        assert_eq!(
            String::from_utf8(contents).unwrap(),
            "[InternetShortcut]\r\nURL=https://example.com/refunds?of=1\r\n"
        );
        // No page writes lines of its own there, nor names a device.
        assert!(shortcut_of("Refunds", "https://example.com/\r\nIconFile=x").is_none());
        let (files, _) = shortcut_of("con", link).unwrap();
        assert_eq!(files[76..80], [b'_', 0, b'c', 0]);
    }

    #[test]
    fn html_says_where_what_was_copied_starts_and_ends() {
        let html = html_format("Größe <strong>once</strong>");
        let at = |name: &str| -> usize {
            let line = html.lines().find_map(|line| line.strip_prefix(name));
            line.unwrap().parse().unwrap()
        };
        assert_eq!(
            &html[at("StartFragment:")..at("EndFragment:")],
            "Größe <strong>once</strong>"
        );
        let page = &html[at("StartHTML:")..at("EndHTML:")];
        assert!(page.starts_with("<html>") && page.ends_with("</html>"));
        assert_eq!(&html[at("EndHTML:")..], "\0");
    }
}
