//! Report a problem and Quit's question, over whatever the window shows (`apps/desktop/src/main/report`,
//! `main/quit`): the shell's reports behind the window's dialog, with a picture of the window as it was, and what
//! quitting would stop, asked in the kit's own dialog.

use std::rc::Rc;
use std::sync::Arc;

use althar_shell::quit::{QuitAnswer, QuitQuestion};
use althar_shell::report::bundle::Picture;
use althar_shell::report::{Sent, Via, WIDEST_SENT};
use althar_shell::services::Services;
use althar_window::features::quit::{QuitAsked, QuitDialog, QuitSaid, QuitWorkCounts};
use althar_window::features::report::model::{self, Opened, ReportHost};
use althar_window::features::report::report_words::ProblemAbout;
use althar_window::features::report::view::ReportDialog;
use althar_window::navigation::At;
use althar_window::views::frame::Above;
use base64::Engine as _;
use futures_lite::future::{BoxedLocal, FutureExt};
use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp};
use serde_json::Value;

use crate::Shell;

/// The window a report is from: there is one, whose report another takes the place of.
const FROM: u64 = 1;

struct AppReports {
    services: Arc<Services>,
    window: AnyWindowHandle,
    cx: AsyncApp,
}

impl AppReports {
    fn behind<A: Send + 'static>(
        &self,
        work: impl FnOnce(&Services) -> A + Send + 'static,
    ) -> BoxedLocal<A> {
        let services = self.services.clone();
        let doing = self
            .cx
            .background_executor()
            .spawn(async move { work(&services) });
        doing.boxed_local()
    }
}

/// The window's pixels as they go with a report: a PNG, no wider than one is sent.
fn picture_of(image: image::RgbaImage) -> Option<Picture> {
    let (width, height) = image.dimensions();
    let image = if width > WIDEST_SENT {
        let height = (u64::from(height) * u64::from(WIDEST_SENT) / u64::from(width)) as u32;
        image::imageops::resize(
            &image,
            WIDEST_SENT,
            height.max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        image
    };
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(image.as_raw()))
        .ok()?;
    Some(Picture {
        bytes,
        kind: "image/png",
    })
}

impl ReportHost for AppReports {
    fn open(&self, context: Value) -> BoxedLocal<Option<Opened>> {
        let (services, window, mut cx) = (self.services.clone(), self.window, self.cx.clone());
        async move {
            // Where this system's renderer reads its frame back, which is a Mac's alone so far; without it there is no
            // screenshot, and the dialog offers none.
            let shot = window
                .update(&mut cx, |_, window, _| window.render_to_image().ok())
                .ok()
                .flatten();
            let opened = cx
                .background_executor()
                .spawn(async move {
                    let picture = shot.and_then(picture_of);
                    let address = picture.as_ref().map(|picture| {
                        let bytes =
                            base64::engine::general_purpose::STANDARD.encode(&picture.bytes);
                        format!("data:{};base64,{bytes}", picture.kind)
                    });
                    let opened = services.reports().open(FROM, &context, picture);
                    Opened {
                        report_id: opened.report_id,
                        email: opened.email,
                        by_mail: matches!(opened.via, Via::Mail),
                        screenshot: address,
                    }
                })
                .await;
            Some(opened)
        }
        .boxed_local()
    }

    fn preview(&self, report_id: &str) -> BoxedLocal<Option<Value>> {
        let id = report_id.to_owned();
        self.behind(move |services| services.reports().preview(&id).ok())
    }

    fn send(&self, report_id: &str, choices: Value) -> BoxedLocal<model::Sent> {
        let id = report_id.to_owned();
        self.behind(
            move |services| match services.reports().send(&id, &choices) {
                Sent::Sent => model::Sent::Sent,
                Sent::Saved { file } => model::Sent::Saved { file },
                Sent::Failed { reason } => model::Sent::Failed { reason },
            },
        )
    }

    fn close(&self, report_id: &str) {
        self.services.reports().close(report_id);
    }
}

impl Shell {
    /// Opens Report a problem over the window, whatever it shows.
    pub(crate) fn report_problem(self: &Rc<Shell>, about: ProblemAbout, at: At, cx: &mut App) {
        let Some(frame) = self.frame.borrow().clone() else {
            return;
        };
        let Some(window) = self.window.borrow().as_ref().map(|(window, _)| *window) else {
            return;
        };
        let kept = self.report.borrow().clone();
        let dialog = kept.unwrap_or_else(|| {
            let host = Rc::new(AppReports {
                services: self.services.clone(),
                window,
                cx: cx.to_async(),
            });
            let stores = self.stores.clone();
            let made = cx.new(|cx| ReportDialog::new(host, stores, cx));
            *self.report.borrow_mut() = Some(made.clone());
            made
        });
        dialog.read(cx).open(about, at);
        frame.update(cx, |frame, cx| {
            frame.show_above(Above::Report, Some(dialog.into()), cx);
        });
    }

    /// Asks before quitting stops work, over the window, which is in front by now.
    pub(crate) fn ask_in_window(
        self: &Rc<Shell>,
        asked: &QuitQuestion,
        answered: Box<dyn FnOnce(QuitAnswer) + Send>,
        cx: &mut App,
    ) {
        let Some(frame) = self.frame.borrow().clone() else {
            return answered(QuitAnswer::Cancel);
        };
        // Asked again over one not answered: that one is let go.
        if let Some(before) = self.quit_asked.borrow_mut().take() {
            before.update(cx, |before, cx| before.leave(cx));
        }
        let work = asked.work;
        let count = |count: u64| u32::try_from(count).unwrap_or(u32::MAX);
        let asked = QuitAsked {
            work: QuitWorkCounts {
                leads: count(work.leads),
                reviews: count(work.reviews),
                runs: count(work.runs),
                left: count(work.left),
                terminals: count(work.terminals),
            },
            background: asked.background,
            update: asked.update.clone(),
        };
        let shell = Rc::downgrade(self);
        let dialog = cx.new(|_| {
            QuitDialog::new(asked, move |said, cx| {
                if let Some(shell) = shell.upgrade() {
                    shell.quit_asked.borrow_mut().take();
                    if let Some(frame) = shell.frame.borrow().clone() {
                        cx.defer(move |cx| {
                            frame.update(cx, |frame, cx| {
                                frame.show_above(Above::Quit, None, cx);
                            });
                        });
                    }
                }
                answered(match said {
                    QuitSaid::Quit => QuitAnswer::Quit,
                    QuitSaid::Background => QuitAnswer::Background,
                    QuitSaid::Cancel => QuitAnswer::Cancel,
                });
            })
        });
        *self.quit_asked.borrow_mut() = Some(dialog.clone());
        frame.update(cx, |frame, cx| {
            frame.show_above(Above::Quit, Some(dialog.into()), cx);
        });
    }
}
