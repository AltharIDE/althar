//! The picture files the stories import (`fixtures/thread/recording.gif`), which Storybook serves and the export names by
//! their path in the repository: served here by an address of Althar's own, as the app serves the ones it keeps.

use std::{path::Path, pin::Pin, sync::Arc};

use gpui_kit::{
    App, SharedString,
    http_client::{AsyncBody, HttpClient, Request, Response, StatusCode, Url, http::HeaderValue},
};

/// Before the path of one, in its address.
const HOST: &str = "althar-picture://fixture/";

/// Where the exported stories' picture files are.
const FIXTURES: &str = "packages/ui/src/fixtures/";

/// The address a story's picture is drawn by: its file's, where it is one of the repository's.
pub fn address(src: SharedString) -> SharedString {
    match src.starts_with(FIXTURES) {
        true => format!("{HOST}{src}").into(),
        false => src,
    }
}

/// Serves them from now on.
pub fn serve(cx: &mut App) {
    cx.set_http_client(Arc::new(Files));
}

struct Files;

impl HttpClient for Files {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        request: Request<AsyncBody>,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<Response<AsyncBody>>> + Send>> {
        let file = read(&request.uri().to_string());
        Box::pin(async move {
            let status = match file {
                Some(_) => StatusCode::OK,
                None => StatusCode::NOT_FOUND,
            };
            Ok(Response::builder()
                .status(status)
                .body(AsyncBody::from(file.unwrap_or_default()))?)
        })
    }
}

/// The file an address names: one of the fixtures', and nothing outside them.
fn read(address: &str) -> Option<Vec<u8>> {
    let path = address.strip_prefix(HOST)?;
    if !path.starts_with(FIXTURES) || path.contains("..") {
        return None;
    }
    let repository = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../.."));
    std::fs::read(repository.join(path)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixture_is_served_by_its_path_and_nothing_else_is() {
        let gif = address("packages/ui/src/fixtures/thread/recording.gif".into());
        assert!(read(&gif).is_some_and(|bytes| bytes.starts_with(b"GIF8")));
        assert_eq!(
            address("data:image/svg+xml,x".into()),
            "data:image/svg+xml,x"
        );
        assert_eq!(read(&format!("{HOST}package.json")), None);
        assert_eq!(read(&format!("{HOST}{FIXTURES}../../package.json")), None);
    }
}
