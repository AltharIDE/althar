//! What is drawn round the whole window, over whatever it shows, its launch too: Quit's question, Report a problem, and,
//! in a build from source, the Feature flags menu.

use std::rc::Rc;

use althar_store::sync::Runtime;
use gpui_kit::{Context, IntoElement, ParentElement as _, Render, Styled as _, Task, Window, div};

use super::live::hears;
use crate::features::feature_flags::{FlagsModel, view::flags};
use crate::features::quit::{QuitModel, view::quit};
use crate::features::report::{model::ReportModel, view::report};
use crate::host::Hosted;

pub struct Around {
    pub quit: Rc<QuitModel>,
    pub report: Rc<ReportModel>,
    pub flags: Rc<FlagsModel>,
    _telling: Task<()>,
}

impl Around {
    pub fn new(runtime: Runtime, host: Hosted, cx: &mut Context<Around>) -> Around {
        let (scope, _telling) = hears(runtime, cx);
        Around {
            quit: Rc::new(QuitModel::new(&scope)),
            report: ReportModel::new(host.clone(), &scope),
            flags: FlagsModel::new(host, &scope),
            _telling,
        }
    }
}

impl Render for Around {
    fn render(&mut self, _: &mut Window, _: &mut Context<Around>) -> impl IntoElement {
        div()
            .absolute()
            .top_0()
            .left_0()
            .children(flags(&self.flags))
            .children(report(&self.report))
            .children(quit(&self.quit))
    }
}
