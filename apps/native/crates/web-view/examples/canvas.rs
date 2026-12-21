//! A canvas in its panel in a window of its own, with no runtime behind it: `CanvasPane` over a small artifact store
//! this makes (a page with a stylesheet, reading Althar's tokens), to look at under Xvfb (crates/web/README.md,
//! "Working on it").
//!
//! ```bash
//! ALTHAR_CEF_DIR=… cargo run --release -p althar-web-view --example canvas -- [900x640]
//! ```
//!
//! It needs `althar-web-helper` built beside it (`target/release`).

use std::path::Path;

use althar_web::canvases::manifest::{CanvasFile, CanvasManifest, artifact_path, manifest_bytes};
use althar_web::canvases::shown::Canvases;
use althar_web::canvases::tokens::canvas_tokens;
use althar_web::canvases::views::CanvasTarget;
use althar_web::web::Web;
use althar_web_view::{CanvasPane, OpenCanvas};
use gpui_kit::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use sha2::{Digest, Sha256};

const HTML: &str = "<!doctype html><html><head><meta charset=utf-8><title>Plan</title>\
<link rel=stylesheet href=/.althar/tokens.css><link rel=stylesheet href=style.css></head><body>\
<h1>The plan</h1><p>A canvas, drawn from the artifact store.</p>\
<ol><li>Read the files</li><li>Draw the page</li><li id=third>…</li></ol>\
<script src=fill.js></script></body></html>";
const CSS: &str = "body { font: 15px/1.5 system-ui, sans-serif; margin: 32px; color: var(--t-1, #222); \
background: var(--paper, #fff) } h1 { color: rgb(200, 30, 30) } li { margin: 4px 0 }";
const JS: &str =
    "document.getElementById('third').textContent = 'Its script ran: ' + location.protocol";

fn main() {
    let (width, height) = std::env::args()
        .nth(1)
        .and_then(|given| {
            let (width, height) = given.split_once('x')?;
            Some((width.parse().ok()?, height.parse().ok()?))
        })
        .unwrap_or((900.0, 640.0));
    let cef = std::env::var_os("ALTHAR_CEF_DIR").expect("ALTHAR_CEF_DIR: where CEF is");
    let exe = std::env::current_exe().expect("this program's path");
    let helper = exe
        .parent()
        .and_then(Path::parent)
        .expect("target/release")
        .join(format!("althar-web-helper{}", std::env::consts::EXE_SUFFIX));
    let scratch = std::env::temp_dir().join(format!("althar-canvas-{}", std::process::id()));
    let store = scratch.join("artifacts");
    let keep = |bytes: &[u8]| {
        let digest: String = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let path = artifact_path(&store, &digest);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the store");
        std::fs::write(path, bytes).expect("the store");
        digest
    };
    let file = |name: &str, bytes: &str, kind: &str| {
        CanvasFile::new(name, &keep(bytes.as_bytes()), bytes.len() as u64, kind)
    };
    let manifest = keep(&manifest_bytes(&CanvasManifest {
        entry: "index.html".into(),
        files: vec![
            file("index.html", HTML, "text/html"),
            file("style.css", CSS, "text/css"),
            file("fill.js", JS, "text/javascript"),
        ],
    }));
    let styles = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../packages/ui/src/styles");
    let read = |name: &str| std::fs::read_to_string(styles.join(name)).unwrap_or_default();
    let web = Web::new(
        helper,
        scratch.join("cache"),
        std::process::id().to_string(),
    );
    web.set_cef(cef.into());
    let canvases = Canvases::new(
        web.clone(),
        store.clone(),
        canvas_tokens(&read("tokens.css"), &read("dark.css")),
    );
    let open = OpenCanvas {
        target: CanvasTarget {
            project_id: "proj_0123456789abcdef0123456789abcdef".into(),
            canvas_id: "cnv_0123456789abcdef0123456789abcdef".into(),
            version: 2,
            manifest,
            boards: false,
        },
        title: "Plan".into(),
        versions: Some(3),
    };

    gpui_kit::application().run(move |cx: &mut App| {
        gpui_kit::base::init(cx);
        althar_kit::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(width), px(height)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("A canvas, in its panel".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |_, cx| {
            cx.new(|cx| CanvasPane::new(web, &canvases, open, cx).on_close(|_, cx| cx.quit()))
        })
        .detach();
    });
}
