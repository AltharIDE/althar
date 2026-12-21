//! A page with its bar in a window of its own, with no runtime behind it: `PagePane` over a real page, to look at and
//! press under Xvfb (crates/web/README.md, "Working on it").
//!
//! ```bash
//! ALTHAR_CEF_DIR=… cargo run --release -p althar-web-view --example pane -- http://127.0.0.1:8000/ [800x600]
//! ```
//!
//! It needs `althar-web-helper` built beside it (`target/release`), and Electron's in-page driver
//! (`apps/desktop/dist/overlay/overlay.js`, or `ALTHAR_OVERLAY`).

use std::path::{Path, PathBuf};

use althar_web::beside::Beside;
use althar_web::cookies::OwnerKind;
use althar_web::web::Web;
use althar_web_view::PagePane;
use gpui_kit::{
    App, AppContext, AsyncApp, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};

/// The task the page is beside: any id a task has.
const OWNER: &str = "task_00000000000000000000000000000001";

fn main() {
    let mut args = std::env::args().skip(1);
    let url = args.next().unwrap_or_else(|| "example.com".to_owned());
    let (width, height) = args
        .next()
        .and_then(|given| {
            let (width, height) = given.split_once('x')?;
            Some((width.parse().ok()?, height.parse().ok()?))
        })
        .unwrap_or((900.0, 640.0));
    let cef =
        PathBuf::from(std::env::var_os("ALTHAR_CEF_DIR").expect("ALTHAR_CEF_DIR: where CEF is"));
    let exe = std::env::current_exe().expect("this program's path");
    let helper = exe
        .parent()
        .and_then(Path::parent)
        .expect("target/release")
        .join(format!("althar-web-helper{}", std::env::consts::EXE_SUFFIX));
    let overlay = std::env::var_os("ALTHAR_OVERLAY")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/overlay/overlay.js")
        });
    let overlay = std::fs::read_to_string(overlay).expect("the in-page driver (overlay.js)");
    let cache = std::env::temp_dir().join(format!("althar-pane-{}", std::process::id()));
    let web = Web::new(helper, cache, std::process::id().to_string());
    web.set_cef(cef);
    let beside = Beside::new(web, overlay);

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
                title: Some("A page, with its bar".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let shown = beside.clone();
        let opening = gpui_kit::open_window(options, cx, move |_, cx| {
            cx.new(|cx| {
                PagePane::new(shown, OWNER.to_owned(), OwnerKind::Task, cx)
                    .on_close(|_, cx| cx.quit())
            })
        });
        cx.spawn(async move |cx: &mut AsyncApp| {
            let Ok((_, pane)) = opening.await else { return };
            let opened = cx
                .background_executor()
                .spawn(async move { beside.person_open(OWNER, &url) })
                .await;
            if let Err(why) = opened {
                eprintln!("{why}");
            }
            cx.update(|cx| pane.update(cx, |pane, cx| pane.watch(cx)));
            println!("opened");
        })
        .detach();
    });
}
