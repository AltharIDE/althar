//! A file put on a Linear issue: Linear says where it goes, it is sent there without Linear's credential, and what was sent is
//! linked from the issue.

use std::time::Duration;

use bytes::Bytes;
use serde_json::json;
use url::Url;

use crate::credentials::AdapterOptions;
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Headers, Redirects, Request, Response};
use crate::json::Fields;
use crate::model::Product;
use crate::service_api::{ApiRequest, ApiResponse, ServiceApi};
use crate::shape::{Shape as _, shape};

/// How long a file is given to go.
const SENT_WITHIN: Duration = Duration::from_secs(30);

const PREPARE: &str = "mutation($name: String!, $type: String!, $size: Int!) { result: fileUpload(filename: $name, contentType: $type, size: $size) { success uploadFile { uploadUrl assetUrl headers { key value } } } }";

const LINK: &str = "mutation($input: AttachmentCreateInput!) { result: attachmentCreate(input: $input) { success attachment { id title url } } }";

shape! {
    struct Header {
        key: String,
        value: String,
    }

    struct UploadFile {
        upload_url("uploadUrl"): String,
        asset_url("assetUrl"): String,
        headers: Vec<Header>,
    }

    struct Destination {
        success: bool,
        file("uploadFile"): Option<UploadFile>,
    }

    struct Prepared { result: Destination }
}

althar_kit::js::patterns! {
    /// Where Linear keeps files.
    STORAGE = new(r"(?:^|\.)(?:linear\.app|amazonaws\.com|googleapis\.com)$");
    /// What a storage is told of a file.
    TOLD = any_case(r"^(?:content-type|cache-control|content-disposition|x-amz-[a-z0-9-]+|x-goog-[a-z0-9-]+)$");
}

fn failed(message: &str) -> ConnectorFailed {
    ConnectorFailed::new(Product::Linear, Reason::InvalidResponse, message)
}

fn asking(
    query: &str,
    variables: impl IntoIterator<Item = (&'static str, serde_json::Value)>,
) -> ApiRequest {
    let variables = variables.into_iter();
    let variables: Fields = variables
        .map(|(name, one)| (name.to_owned(), one))
        .collect();
    ApiRequest {
        query: Some(query.to_owned()),
        variables: Some(variables),
        ..ApiRequest::default()
    }
}

/// Uploads a file of an issue's, and links it.
pub async fn upload_to_linear(
    api: &dyn ServiceApi,
    options: &AdapterOptions,
    issue: &str,
    filename: &str,
    media_type: &str,
    bytes: &[u8],
) -> Result<ApiResponse, ConnectorFailed> {
    let prepare = asking(
        PREPARE,
        [
            ("name", json!(filename)),
            ("type", json!(media_type)),
            ("size", json!(bytes.len())),
        ],
    );
    let prepared = api.request(&prepare).await?;
    let prepared = Prepared::fits(&prepared.body);
    let prepared =
        prepared.ok_or_else(|| failed("Linear did not return an upload destination."))?;
    let file = prepared.result.file.filter(|_| prepared.result.success);
    let file = file.ok_or_else(|| failed("Linear did not prepare the attachment upload."))?;
    let request = sending(&file, media_type, bytes)?;
    tokio::select! {
        biased;
        sent = options.fetch.fetch(request) => {
            // What it answers is let go of unread.
            let ok = sent.is_ok_and(|Response { status, .. }| (200..300).contains(&status));
            if !ok {
                return Err(failed(
                    "The attachment upload did not finish; it has not been linked to the issue.",
                ));
            }
        }
        () = options.clock.sleep(SENT_WITHIN) => {
            return Err(failed("The attachment upload timed out."));
        }
    }
    let input = json!({ "issueId": issue, "title": filename, "url": file.asset_url });
    api.request(&asking(LINK, [("input", input)])).await
}

/// The file, on its way to where Linear said: a storage it is known to use, and no other place, with nothing of Linear's
/// credential, and redirected nowhere.
fn sending(file: &UploadFile, media_type: &str, bytes: &[u8]) -> Result<Request, ConnectorFailed> {
    let url = Url::parse(&file.upload_url);
    let url = url.map_err(|_| failed("Linear returned an invalid upload URL."))?;
    let plain = url.scheme() == "https" && url.username().is_empty() && url.password().is_none();
    if !plain || !url.host_str().is_some_and(|host| STORAGE.test(host)) {
        return Err(failed("Linear returned an unsupported upload destination."));
    }
    let mut headers = Headers::new();
    headers.set("content-type", media_type);
    for Header { key, value } in &file.headers {
        if !TOLD.test(key) {
            return Err(failed("Linear returned an unsupported upload header."));
        }
        headers.set(key, value.clone());
    }
    Ok(Request {
        method: "PUT".to_owned(),
        url: url.into(),
        authorization: None,
        headers,
        body: Some(Bytes::copy_from_slice(bytes)),
        redirects: Redirects::Manual,
    })
}
