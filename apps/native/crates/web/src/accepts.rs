//! What a file input takes, as its `accept` says it (HTML's): extensions (`.pdf`), types (`application/pdf`) and whole
//! families of them (`image/*`), read into the kinds of file the system's picker shows first. A hint alone: the person
//! can choose any file, and what isn't known here is passed over, as Chromium passes over a type it has no extension for.

/// A kind of file: what it is called by, and its extension, without the point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Accepted {
    pub family: Family,
    pub extension: String,
}

/// What a kind is called by: its family where the input takes the whole of one, else its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Pictures,
    Sounds,
    Videos,
    Own,
}

const PICTURES: &[(&str, &[&str])] = &[
    ("image/png", &["png"]),
    ("image/jpeg", &["jpg", "jpeg", "jfif", "pjpeg", "pjp"]),
    ("image/gif", &["gif"]),
    ("image/webp", &["webp"]),
    ("image/svg+xml", &["svg", "svgz"]),
    ("image/avif", &["avif"]),
    ("image/bmp", &["bmp"]),
    ("image/heic", &["heic"]),
    ("image/heif", &["heif"]),
    ("image/tiff", &["tif", "tiff"]),
    ("image/x-icon", &["ico"]),
    ("image/vnd.microsoft.icon", &["ico"]),
];
const SOUNDS: &[(&str, &[&str])] = &[
    ("audio/mpeg", &["mp3"]),
    ("audio/mp3", &["mp3"]),
    ("audio/wav", &["wav"]),
    ("audio/x-wav", &["wav"]),
    ("audio/ogg", &["ogg", "oga", "opus"]),
    ("audio/flac", &["flac"]),
    ("audio/mp4", &["m4a"]),
    ("audio/x-m4a", &["m4a"]),
    ("audio/aac", &["aac"]),
    ("audio/webm", &["weba"]),
];
const VIDEOS: &[(&str, &[&str])] = &[
    ("video/mp4", &["mp4", "m4v"]),
    ("video/webm", &["webm"]),
    ("video/ogg", &["ogv"]),
    ("video/quicktime", &["mov"]),
    ("video/x-matroska", &["mkv"]),
    ("video/x-msvideo", &["avi"]),
    ("video/mpeg", &["mpg", "mpeg"]),
];
const OTHERS: &[(&str, &[&str])] = &[
    ("application/pdf", &["pdf"]),
    ("application/json", &["json"]),
    ("application/xml", &["xml"]),
    ("text/xml", &["xml"]),
    ("application/zip", &["zip"]),
    ("application/x-zip-compressed", &["zip"]),
    ("application/gzip", &["gz"]),
    ("application/msword", &["doc"]),
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        &["docx"],
    ),
    ("application/vnd.ms-excel", &["xls"]),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        &["xlsx"],
    ),
    ("application/vnd.ms-powerpoint", &["ppt"]),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        &["pptx"],
    ),
    ("application/rtf", &["rtf"]),
    ("application/yaml", &["yaml", "yml"]),
    ("text/yaml", &["yaml", "yml"]),
    ("text/plain", &["txt", "text"]),
    ("text/csv", &["csv"]),
    ("text/html", &["html", "htm"]),
    ("text/css", &["css"]),
    ("text/markdown", &["md", "markdown"]),
    ("text/javascript", &["js", "mjs"]),
    ("application/javascript", &["js", "mjs"]),
    ("text/calendar", &["ics"]),
];

/// The kinds an `accept` says, each extension once; none where it says nothing known, or that any file will do.
pub fn accepted(accept: &str) -> Vec<Accepted> {
    let mut kinds: Vec<Accepted> = Vec::new();
    let mut add = |family: Family, extension: &str| {
        if !kinds.iter().any(|kind| kind.extension == extension) {
            kinds.push(Accepted {
                family,
                extension: extension.to_owned(),
            });
        }
    };
    for said in accept.split(',') {
        let said = said.trim().to_ascii_lowercase();
        if let Some(extension) = said.strip_prefix('.') {
            // Nothing that would be more than an extension to a picker's filter.
            let plain = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '+' | '.');
            if !extension.is_empty() && extension.chars().all(plain) {
                add(Family::Own, extension);
            }
            continue;
        }
        let family = match said.as_str() {
            "*/*" | "*" => return Vec::new(),
            "image/*" => Some((Family::Pictures, PICTURES)),
            "audio/*" => Some((Family::Sounds, SOUNDS)),
            "video/*" => Some((Family::Videos, VIDEOS)),
            _ => None,
        };
        if let Some((family, all)) = family {
            for extension in all.iter().flat_map(|(_, extensions)| *extensions) {
                add(family, extension);
            }
            continue;
        }
        let known = [PICTURES, SOUNDS, VIDEOS, OTHERS].into_iter().flatten();
        for (_, extensions) in known.filter(|(named, _)| *named == said) {
            for extension in *extensions {
                add(Family::Own, extension);
            }
        }
    }
    kinds
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extensions(accept: &str) -> Vec<String> {
        let kinds = accepted(accept).into_iter();
        kinds.map(|kind| kind.extension).collect()
    }

    #[test]
    fn an_input_takes_its_extensions_and_those_of_its_types_each_once() {
        assert_eq!(
            extensions(" .PDF, application/pdf,text/csv , .tar.gz"),
            ["pdf", "csv", "tar.gz"]
        );
        let pictures = accepted("image/*,.pdf");
        assert_eq!(pictures[0].family, Family::Pictures);
        assert!(pictures.iter().any(|kind| kind.extension == "webp"));
        let last = pictures.last().unwrap();
        assert_eq!((last.family, &*last.extension), (Family::Own, "pdf"));
    }

    #[test]
    fn one_that_says_nothing_known_or_that_any_will_do_has_no_kinds() {
        for accept in [
            "",
            " , ",
            "*/*",
            "image/png,*/*",
            "chemical/x-pdb",
            ".*",
            ".a;b",
            ".",
        ] {
            assert_eq!(extensions(accept), [""; 0], "{accept}");
        }
    }
}
