//! What the window of a workspace elsewhere asks of the app: what this computer's window does, but none of this
//! computer's own files, folders and credentials, which are never the workspace's (Electron's `answerLocal`,
//! `main/ipc/ipc.ts`): each is as one that isn't there. A link opens only what the web reaches.

use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use althar_client::elsewhere::model::WorkspaceProject;
use althar_shell::windows::external::remote_external_url;
use althar_window::host::*;
use althar_window::shared::account::cloud_account::Picture;
use althar_window::shared::computers::worker_host::WorkersHost;
use althar_window::shared::items::images::ReadImage;
use althar_window::shared::window::accent::Rgb;
use althar_window::shared::window::preferences::Preferences;
use futures_lite::future::{BoxedLocal, FutureExt as _};
use gpui_kit::http_client::HttpClient;
use gpui_kit::{App, AsyncApp};
use serde_json::Value;

use crate::elsewhere::Elsewhere;
use crate::previews::Previews;
use crate::workers::OutOfReach;

/// This computer's host, as a window on another workspace has it.
pub struct ElsewhereHost {
    /// This computer's.
    pub here: Hosted,
    /// The workspace's id, as its window knows it.
    pub id: String,
    /// Whether the workspace is reached over SSH, whose workers this computer's SSH may reach too.
    pub over_ssh: bool,
    /// What reads that workspace's pictures.
    pub pictures: Arc<dyn HttpClient>,
    pub previews: Rc<Previews>,
    pub cx: AsyncApp,
    /// What the app knows of every workspace: this computer's projects among it.
    pub elsewhere: Rc<Elsewhere>,
}

impl Host for ElsewhereHost {
    fn draws(&self, cx: &mut App) {
        cx.set_http_client(self.pictures.clone());
    }

    /// That workspace's picture, read as this window draws it, saved where the person chooses on this computer.
    fn save_picture(&self, address: &str, name: &str) -> BoxedLocal<PictureKept> {
        crate::save_picture::save(
            address.to_owned(),
            name.to_owned(),
            self.pictures.clone(),
            self.cx.clone(),
        )
        .boxed_local()
    }

    fn platform(&self) -> Platform {
        self.here.platform()
    }

    fn app_version(&self) -> Option<String> {
        self.here.app_version()
    }

    fn licences(&self) -> Option<Rc<dyn Fn()>> {
        self.here.licences()
    }

    fn language(&self) -> Option<String> {
        self.here.language()
    }

    fn clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        self.here.clone_place()
    }

    fn pick_clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        self.here.pick_clone_place()
    }

    fn open_folder_access(&self) {
        self.here.open_folder_access()
    }

    fn read_image(
        &self,
        name: &str,
        from: AddedFrom,
    ) -> BoxedLocal<Result<ReadImage, ImageRefused>> {
        self.here.read_image(name, from)
    }

    fn pick_portrait(&self) -> BoxedLocal<Option<Picture>> {
        self.here.pick_portrait()
    }

    fn read_portrait(&self, path: PathBuf) -> BoxedLocal<Option<Picture>> {
        self.here.read_portrait(path)
    }

    fn open_page(&self, url: &str) {
        // Its host's own addresses are never this computer's.
        if let Some(url) = remote_external_url(url) {
            self.here.open_page(&url);
        }
    }

    fn preferences(&self) -> Preferences {
        self.here.preferences()
    }

    fn set_preference(&self, key: &str, value: Value) -> BoxedLocal<Option<Preferences>> {
        self.here.set_preference(key, value)
    }

    fn clear_pages(&self) -> Option<BoxedLocal<bool>> {
        self.here.clear_pages()
    }

    fn system_accent(&self) -> Option<Rgb> {
        self.here.system_accent()
    }

    fn languages(&self) -> Vec<String> {
        self.here.languages()
    }

    fn sounds(&self) -> Vec<String> {
        self.here.sounds()
    }

    fn play_sound(&self, sound: &str) {
        self.here.play_sound(sound)
    }

    fn awake_refused(&self) -> bool {
        self.here.awake_refused()
    }

    fn notifications(&self) -> Option<NotificationsShown> {
        self.here.notifications()
    }

    fn open_notification_settings(&self) {
        self.here.open_notification_settings()
    }

    fn test_notification(&self) -> bool {
        self.here.test_notification()
    }

    fn storage_places(&self) -> Vec<(StoragePlace, String)> {
        self.here.storage_places()
    }

    fn show_storage(&self, place: StoragePlace) -> BoxedLocal<Result<(), String>> {
        self.here.show_storage(place)
    }

    fn do_not_track(&self) -> bool {
        self.here.do_not_track()
    }

    fn update(&self) -> Option<UpdateGlance> {
        self.here.update()
    }

    fn online(&self) -> bool {
        self.here.online()
    }

    fn hear_update(&self, told: Weak<dyn Fn()>) {
        self.here.hear_update(told)
    }

    fn accounts(&self) -> bool {
        self.here.accounts()
    }

    fn feature(&self, feature: Feature) -> bool {
        self.here.feature(feature)
    }

    fn changes_features(&self) -> bool {
        self.here.changes_features()
    }

    fn set_feature(&self, feature: Feature, on: bool) -> BoxedLocal<bool> {
        self.here.set_feature(feature, on)
    }

    fn open_report(&self, context: Value) -> BoxedLocal<Option<OpenedReport>> {
        self.here.open_report(context)
    }

    fn report_preview(&self, report_id: &str) -> BoxedLocal<Option<Value>> {
        self.here.report_preview(report_id)
    }

    fn send_report(&self, report_id: &str, choices: ReportChoices) -> BoxedLocal<SentReport> {
        self.here.send_report(report_id, choices)
    }

    fn close_report(&self, report_id: &str) {
        self.here.close_report(report_id)
    }

    fn check_update(&self) -> BoxedLocal<()> {
        self.here.check_update()
    }

    fn restart_into_update(&self) -> BoxedLocal<()> {
        self.here.restart_into_update()
    }

    fn edge(&self) -> Option<(EdgeRoom, EdgePlace)> {
        self.here.edge()
    }

    fn set_edge(&self, place: EdgePlace) -> BoxedLocal<bool> {
        self.here.set_edge(place)
    }

    fn app_icon(&self) -> Option<String> {
        self.here.app_icon()
    }

    fn app_icons(&self) -> Vec<AppIconChoice> {
        self.here.app_icons()
    }

    fn set_app_icon(&self, icon: &str) -> BoxedLocal<bool> {
        self.here.set_app_icon(icon)
    }

    fn projects_here(&self) -> Vec<WorkspaceProject> {
        let told = self.elsewhere.controller().projects_of("local");
        told.map(|told| told.list).unwrap_or_default()
    }

    fn shows_pages(&self) -> bool {
        false
    }

    fn open_preview(&self, address: &str, cx: &mut App) -> bool {
        self.previews.open(&self.id, address, cx)
    }

    fn worker_copies(&self) -> Option<Rc<dyn WorkerCopies>> {
        self.here.worker_copies()
    }

    fn task_folders(&self) -> Option<Rc<dyn TaskFoldersHost>> {
        self.here.task_folders()
    }

    fn workers(&self) -> Option<Rc<dyn WorkersHost>> {
        let workers = self.here.workers()?;
        Some(match self.over_ssh {
            true => workers,
            false => Rc::new(OutOfReach(workers)),
        })
    }
}
