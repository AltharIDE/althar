//! On Windows the app's program carries Althar's icon, which the desktop, the taskbar and its own window show, and what
//! its Properties say of it; Electron's package writes both into its own. The icon is made here from the picture the
//! packages use (apps/desktop/resources/icons/cobalt.png), at the sizes Windows asks for. Its manifest is GPUI's own.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    windows::resources();
}

#[cfg(windows)]
mod windows {
    use std::path::Path;

    use image::codecs::ico::{IcoEncoder, IcoFrame};
    use image::imageops::FilterType;

    const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

    pub fn resources() {
        println!("cargo:rerun-if-env-changed=ALTHAR_APP_VERSION");
        let out = std::env::var("OUT_DIR").expect("Cargo says where a build script writes");
        let picture = Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("Cargo says"))
            .join("../../../desktop/resources/icons/cobalt.png");
        println!("cargo:rerun-if-changed={}", picture.display());
        let picture = image::open(&picture).expect("Althar's icon").into_rgba8();
        let frames = SIZES.map(|size| {
            let small = image::imageops::resize(&picture, size, size, FilterType::Lanczos3);
            IcoFrame::as_png(&small, size, size, image::ExtendedColorType::Rgba8)
                .expect("an icon's frame")
        });
        let icon = Path::new(&out).join("althar.ico");
        IcoEncoder::new(std::fs::File::create(&icon).expect("the icon's file"))
            .encode_images(&frames)
            .expect("the icon");

        let version = std::env::var("ALTHAR_APP_VERSION")
            .ok()
            .filter(|version| !version.is_empty())
            .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").expect("Cargo says"));
        // Four numbers, as Windows keeps a version: a prerelease's name isn't among them.
        let mut numbers = version
            .split(['-', '+'])
            .next()
            .unwrap_or_default()
            .split('.')
            .map(|number| number.parse::<u16>().unwrap_or_default())
            .collect::<Vec<_>>();
        numbers.resize(4, 0);
        let numbers = numbers
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(",");
        // Icon 1 is the one GPUI gives its windows, and the first in the program, which the desktop shows.
        let script = format!(
            r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Althar"
      VALUE "FileDescription", "Althar"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "Althar"
      VALUE "LegalCopyright", "Althar"
      VALUE "OriginalFilename", "Althar.exe"
      VALUE "ProductName", "Althar"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
            icon = icon.display().to_string().replace('\\', "/"),
        );
        let file = Path::new(&out).join("althar.rc");
        std::fs::write(&file, script).expect("the resources' script");
        embed_resource::compile_for(&file, ["althar-native"], embed_resource::NONE)
            .manifest_required()
            .expect("the app's resources");
    }
}
