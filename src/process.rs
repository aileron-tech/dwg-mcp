//! Gateway-authenticated atomic uploads; response bytes are sent only after deletion.
use crate::{
    domain::{has_drawing_extension, resolve_options},
    process_contract::*,
    process_runner, process_store,
};
use axum::{
    body::to_bytes,
    extract::{Query, Request, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::{oneshot, Semaphore};

pub struct Processor {
    root: PathBuf,
    font: String,
    gate: Arc<Semaphore>,
}
impl Processor {
    pub fn new(cache: PathBuf, font: String) -> Self {
        Self {
            root: cache.join("atomic-operations"),
            font,
            gate: Arc::new(Semaphore::new(1)),
        }
    }
    pub fn start_janitor(self: &Arc<Self>) {
        let state = self.clone();
        tokio::spawn(async move {
            loop {
                if state.sweep_once().await.is_err() {
                    eprintln!("dwg-mcp: atomic janitor_failed");
                }
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        });
    }
    async fn sweep_once(&self) -> Result<(), &'static str> {
        let Ok(_permit) = self.gate.clone().try_acquire_owned() else {
            return Ok(());
        };
        let root = self.root.clone();
        tokio::task::spawn_blocking(move || process_store::sweep(&root, process_store::unix()))
            .await
            .map_err(|_| "janitor_failed")?
    }
    async fn dispatch(
        self: &Arc<Self>,
        account: String,
        query: ProcessQuery,
        bytes: Vec<u8>,
        url: Option<String>,
    ) -> Result<Vec<u8>, &'static str> {
        let permit = self.gate.clone().try_acquire_owned().map_err(|_| "busy")?;
        self.dispatch_with_permit(account, query, bytes, url, permit)
            .await
    }
    async fn dispatch_with_permit(
        self: &Arc<Self>,
        account: String,
        query: ProcessQuery,
        bytes: Vec<u8>,
        url: Option<String>,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> Result<Vec<u8>, &'static str> {
        let (mut sender, receiver) = oneshot::channel();
        let state = self.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let result = state
                .supervise(account, query, bytes, url, &mut sender)
                .await;
            if let Err(code) = &result {
                eprintln!("dwg-mcp: atomic {code}");
            }
            // A disconnected requester has no receiver; cleanup has already finished.
            let _ = sender.send(result);
        });
        receiver.await.map_err(|_| "supervisor_failed")?
    }
    async fn supervise(
        &self,
        account: String,
        query: ProcessQuery,
        bytes: Vec<u8>,
        url: Option<String>,
        sender: &mut oneshot::Sender<Result<Vec<u8>, &'static str>>,
    ) -> Result<Vec<u8>, &'static str> {
        let (operation_id, directory) = process_store::create(&self.root, &account)?;
        let work = async {
            if url.is_none() {
                tokio::fs::write(directory.join(&query.filename), bytes)
                    .await
                    .map_err(|_| "upload_write")?;
            }
            let executable = std::env::current_exe().map_err(|_| "worker_start")?;
            let input = WorkerInput {
                operation_id,
                directory: directory.clone(),
                query,
                url,
            };
            match process_runner::execute(&executable, &self.font, &input, sender).await? {
                WorkerOutput::Completed { response } => {
                    let output = serde_json::to_vec(&response).map_err(|_| "worker_output")?;
                    if output.len() > MAX_RESPONSE_BYTES {
                        return Err("worker_output_limit");
                    }
                    Ok(output)
                }
                WorkerOutput::Failed { code } => Err(match code.as_str() {
                    "invalid_argument" => "invalid_argument",
                    "not_found" => "not_found",
                    "unsupported_file" => "unsupported_file",
                    "too_large" => "too_large",
                    "parse_failed" => "parse_failed",
                    "download_failed" => "download_failed",
                    _ => "worker_failed",
                }),
            }
        }
        .await;
        // Cleanup failure overrides success. Never claim deletion before it completed.
        process_store::cleanup(&directory)?;
        work
    }
    pub async fn public_url(
        self: &Arc<Self>,
        account: String,
        input: crate::contract::ParseUrlInput,
    ) -> Result<Vec<u8>, &'static str> {
        let query = ProcessQuery {
            filename: "remote.dwg".into(),
            size: input.size,
            tiles: input.tiles,
            mode: Some(crate::contract::ResultMode::PageImage),
            page: Some(0),
            row: None,
            col: None,
            layer: None,
            query: None,
            limit: None,
            cursor: None,
        };
        self.dispatch(account, query, Vec::new(), Some(input.url))
            .await
    }
}

fn error(code: &'static str) -> Response {
    let status = match code {
        "invalid_argument" | "invalid_account" | "invalid_filename" => StatusCode::BAD_REQUEST,
        "unsupported_file" | "parse_failed" | "not_found" => StatusCode::UNPROCESSABLE_ENTITY,
        "too_large" | "worker_output_limit" => StatusCode::PAYLOAD_TOO_LARGE,
        "body_timeout" | "worker_timeout" => StatusCode::GATEWAY_TIMEOUT,
        "unsupported_media_type" => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    };
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({"error":{"code":code}})),
    )
        .into_response()
}
fn owner(request: &Request) -> Option<String> {
    let headers = request.headers();
    if headers.get_all("x-dwg-account").iter().count() != 1 {
        return None;
    }
    headers
        .get("x-dwg-account")
        .and_then(|value| value.to_str().ok())
        .filter(|value| process_store::valid_account(value))
        .map(str::to_string)
}
pub async fn upload(
    State(state): State<Arc<Processor>>,
    Query(query): Query<ProcessQuery>,
    request: Request,
) -> Response {
    let Some(account) = owner(&request) else {
        return error("invalid_account");
    };
    if query.filename.len() > 200
        || query.filename.contains(['/', '\\', ':'])
        || query.filename.chars().any(char::is_control)
        || !has_drawing_extension(&query.filename)
    {
        return error("invalid_filename");
    }
    if resolve_options(query.size, query.tiles).is_err() {
        return error("invalid_argument");
    }
    if request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        != Some("application/octet-stream")
    {
        return error("unsupported_media_type");
    }
    if request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .is_some_and(|n| n > MAX_UPLOAD_BYTES as u64)
    {
        return error("too_large");
    }
    let Ok(permit) = state.gate.clone().try_acquire_owned() else {
        return error("busy");
    };
    let bytes = match tokio::time::timeout(
        Duration::from_secs(10),
        to_bytes(request.into_body(), MAX_UPLOAD_BYTES),
    )
    .await
    {
        Ok(Ok(bytes)) if !bytes.is_empty() => bytes.to_vec(),
        Ok(Ok(_)) => return error("unsupported_file"),
        Ok(Err(_)) => return error("too_large"),
        Err(_) => return error("body_timeout"),
    };
    match state
        .dispatch_with_permit(account, query, bytes, None, permit)
        .await
    {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        Err(code) => error(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /* REQ-MCP-258: the crash janitor never removes active work even when its lease is already aged */
    #[tokio::test]
    async fn janitor_skips_active_operation_until_gate_released() {
        let root = tempfile::tempdir().unwrap();
        let state = Processor::new(root.path().to_path_buf(), "unused".into());
        let (_id, directory) =
            process_store::create(&state.root, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").unwrap();
        std::fs::write(directory.join("lease.json"), br#"{"deadline":0}"#).unwrap();
        std::fs::write(directory.join("original.svg"), b"active synthetic file").unwrap();
        let permit = state.gate.clone().acquire_owned().await.unwrap();
        state.sweep_once().await.unwrap();
        assert!(directory.join("original.svg").exists());
        drop(permit);
        state.sweep_once().await.unwrap();
        assert!(!directory.exists());
    }
}
