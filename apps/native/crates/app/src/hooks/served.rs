//! What the app serves and draws for others, for the specs (e2e/driver/served.ts):
//!
//! - `served picture <address>`: a picture by its address of Althar's own, as the windows read it: its bytes and their
//!   kind, its size, and the still a moving one shows until it is played, a PNG of the frame it stands at, as base64;
//! - `served shot <shot>`: a screenshot as an agent asks for one, a JSON of the runtime's `Shot`: its picture, its size and
//!   its title;
//! - `served listener <port>`: a port of Althar's own from now on, as the runtime says each it listens on.

use althar_shell::places::pictures::Kind;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::{AsyncApp, RenderImage};
use serde_json::{Value, json};

pub(super) async fn answer(line: &str, cx: &mut AsyncApp) -> Result<Value, String> {
    let said = line.trim().strip_prefix("served ").unwrap_or_default();
    match said.split_once(' ').unwrap_or((said, "")) {
        ("picture", address) => picture(address, cx).await,
        ("shot", shot) => {
            let shot = serde_json::from_str(shot).map_err(|why| why.to_string())?;
            // A thread of its own: it waits on a page, and on the engine the first time.
            let (tell, told) = async_channel::bounded(1);
            std::thread::spawn(move || tell.send_blocking(crate::pages::shoot(shot)));
            let taken = told.recv().await.map_err(|why| why.to_string())?;
            Ok(match taken {
                Ok(taken) => json!({ "taken": taken }),
                Err(why) => json!({ "refused": why }),
            })
        }
        ("listener", port) => {
            let port = port.parse().map_err(|_| "which port, by its number")?;
            crate::pages::listens(port);
            Ok(json!({}))
        }
        (what, _) => Err(format!("nothing served is {what}")),
    }
}

async fn picture(address: &str, cx: &mut AsyncApp) -> Result<Value, String> {
    let client = cx.update(|cx| cx.http_client());
    let bytes = (crate::save_picture::original(address, client).await)
        .ok_or_else(|| format!("no picture is served at {address}"))?;
    let kind = match Kind::of(&bytes).ok_or("what is served there is no picture")? {
        Kind::Png => "image/png",
        Kind::Jpeg => "image/jpeg",
        Kind::Gif => "image/gif",
        Kind::Webp => "image/webp",
    };
    let read = RenderImage::read(&bytes).map_err(|why| why.to_string())?;
    let size = read.size(0);
    let (width, height) = (i32::from(size.width) as u32, i32::from(size.height) as u32);
    // Drawn blue first, as the window's pixels are.
    let mut still = read.as_bytes(0).ok_or("no frame of it")?.into_owned();
    for pixel in still.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let still = image::RgbaImage::from_raw(width, height, still).ok_or("a frame cut short")?;
    let mut png = std::io::Cursor::new(Vec::new());
    (still.write_to(&mut png, image::ImageFormat::Png)).map_err(|why| why.to_string())?;
    Ok(json!({ "picture": {
        "type": kind,
        "bytes": STANDARD.encode(bytes),
        "width": width,
        "height": height,
        "still": STANDARD.encode(png.into_inner()),
    } }))
}
