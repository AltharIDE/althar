//! What the window of a workspace elsewhere asks of the app: what this computer's window does, but none of this
//! computer's own files, folders and credentials, which are never the workspace's (Electron's `answerLocal`,
//! `main/ipc/ipc.ts`): each is as one that isn't there. A link opens only what the web reaches.

use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use althar_shell::windows::external::remote_external_url;
use althar_window::host::*;
use althar_window::shared::account::cloud_account::Picture;
use althar_window::shared::computers::worker_host::WorkersHost;
use althar_window::shared::items::images::ReadImage;
use althar_window::shared::window::accent::Rgb;
use althar_window::shared::window::preferences::Preferences;
use futures_lite::future::BoxedLocal;
use gpui_kit::App;
use gpui_kit::http_client::HttpClient;
use serde_json::Value;

use crate::workers::OutOfReach;

/// This computer's host, as a window on another workspace has it.
pub struct ElsewhereHost(
    pub Hosted,
    /// Whether the workspace is reached over SSH, whose workers this computer's SSH may reach too.
    pub bool,
    /// What reads that workspace's pictures.
    pub Arc<dyn HttpClient>,
);

impl Host for ElsewhereHost {
    fn draws(&self, cx: &mut App) {
        cx.set_http_client(self.2.clone());
    }

    fn platform(&self) -> Platform {
        self.0.platform()
    }

    fn app_version(&self) -> Option<String> {
        self.0.app_version()
    }

    fn language(&self) -> Option<String> {
        self.0.language()
    }

    fn clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        self.0.clone_place()
    }

    fn pick_clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        self.0.pick_clone_place()
    }

    fn open_folder_access(&self) {
        self.0.open_folder_access()
    }

    fn read_image(
        &self,
        name: &str,
        from: AddedFrom,
    ) -> BoxedLocal<Result<ReadImage, ImageRefused>> {
        self.0.read_image(name, from)
    }

    fn pick_portrait(&self) -> BoxedLocal<Option<Picture>> {
        self.0.pick_portrait()
    }

    fn read_portrait(&self, path: PathBuf) -> BoxedLocal<Option<Picture>> {
        self.0.read_portrait(path)
    }

    fn open_page(&self, url: &str) {
        // Its host's own addresses are never this computer's.
        if let Some(url) = remote_external_url(url) {
            self.0.open_page(&url);
        }
    }

    fn preferences(&self) -> Preferences {
        self.0.preferences()
    }

    fn set_preference(&self, key: &str, value: Value) -> BoxedLocal<Option<Preferences>> {
        self.0.set_preference(key, value)
    }

    fn clear_pages(&self) -> Option<BoxedLocal<bool>> {
        self.0.clear_pages()
    }

    fn system_accent(&self) -> Option<Rgb> {
        self.0.system_accent()
    }

    fn languages(&self) -> Vec<String> {
        self.0.languages()
    }

    fn sounds(&self) -> Vec<String> {
        self.0.sounds()
    }

    fn play_sound(&self, sound: &str) {
        self.0.play_sound(sound)
    }

    fn awake_refused(&self) -> bool {
        self.0.awake_refused()
    }

    fn notifications(&self) -> Option<NotificationsShown> {
        self.0.notifications()
    }

    fn open_notification_settings(&self) {
        self.0.open_notification_settings()
    }

    fn test_notification(&self) -> bool {
        self.0.test_notification()
    }

    fn storage_places(&self) -> Vec<(StoragePlace, String)> {
        self.0.storage_places()
    }

    fn show_storage(&self, place: StoragePlace) -> Result<(), String> {
        self.0.show_storage(place)
    }

    fn do_not_track(&self) -> bool {
        self.0.do_not_track()
    }

    fn update(&self) -> Option<UpdateGlance> {
        self.0.update()
    }

    fn online(&self) -> bool {
        self.0.online()
    }

    fn hear_update(&self, told: Weak<dyn Fn()>) {
        self.0.hear_update(told)
    }

    fn accounts(&self) -> bool {
        self.0.accounts()
    }

    fn feature(&self, feature: Feature) -> bool {
        self.0.feature(feature)
    }

    fn changes_features(&self) -> bool {
        self.0.changes_features()
    }

    fn set_feature(&self, feature: Feature, on: bool) -> BoxedLocal<bool> {
        self.0.set_feature(feature, on)
    }

    fn open_report(&self, context: Value) -> BoxedLocal<Option<OpenedReport>> {
        self.0.open_report(context)
    }

    fn report_preview(&self, report_id: &str) -> BoxedLocal<Option<Value>> {
        self.0.report_preview(report_id)
    }

    fn send_report(&self, report_id: &str, choices: ReportChoices) -> BoxedLocal<SentReport> {
        self.0.send_report(report_id, choices)
    }

    fn close_report(&self, report_id: &str) {
        self.0.close_report(report_id)
    }

    fn check_update(&self) -> BoxedLocal<()> {
        self.0.check_update()
    }

    fn restart_into_update(&self) -> BoxedLocal<()> {
        self.0.restart_into_update()
    }

    fn edge(&self) -> Option<(EdgeRoom, EdgePlace)> {
        self.0.edge()
    }

    fn set_edge(&self, place: EdgePlace) -> BoxedLocal<bool> {
        self.0.set_edge(place)
    }

    fn app_icon(&self) -> Option<String> {
        self.0.app_icon()
    }

    fn app_icons(&self) -> Vec<AppIconChoice> {
        self.0.app_icons()
    }

    fn set_app_icon(&self, icon: &str) -> BoxedLocal<bool> {
        self.0.set_app_icon(icon)
    }

    fn worker_copies(&self) -> Option<Rc<dyn WorkerCopies>> {
        self.0.worker_copies()
    }

    fn task_folders(&self) -> Option<Rc<dyn TaskFoldersHost>> {
        self.0.task_folders()
    }

    fn workers(&self) -> Option<Rc<dyn WorkersHost>> {
        let workers = self.0.workers()?;
        Some(match self.1 {
            true => workers,
            false => Rc::new(OutOfReach(workers)),
        })
    }
}
