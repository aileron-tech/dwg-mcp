//! Wire DTOs for the gateway-only atomic upload. No filesystem paths are returned.
use crate::contract::{GetResultInput, GetResultOutput, Index, Label, ResultMode, Summary};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProcessQuery {
    pub filename: String,
    pub size: Option<u32>,
    pub tiles: Option<bool>,
    pub mode: Option<ResultMode>,
    pub page: Option<u32>,
    pub row: Option<u32>,
    pub col: Option<u32>,
    pub layer: Option<String>,
    pub query: Option<String>,
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}
impl ProcessQuery {
    pub fn selection(&self, job_id: String) -> GetResultInput {
        GetResultInput {
            job_id,
            mode: self.mode,
            page: self.page,
            row: self.row,
            col: self.col,
            layer: self.layer.clone(),
            query: self.query.clone(),
            limit: self.limit,
            cursor: self.cursor.clone(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct WorkerInput {
    pub operation_id: String,
    pub directory: std::path::PathBuf,
    pub query: ProcessQuery,
    pub url: Option<String>,
}
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ProcessFile {
    pub name: String,
    pub sha256: String,
    pub bytes: u64,
}
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Artifact {
    pub name: String,
    pub mime_type: String,
    pub data_base64: String,
}
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ProcessImage {
    pub page: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub col: Option<u32>,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub mime_type: String,
    pub bytes: u64,
    pub inline: bool,
}
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ProcessResult {
    pub job_id: String,
    pub mode: ResultMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<Summary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<Index>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<Label>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ProcessImage>,
}
impl ProcessResult {
    pub fn from_output(output: GetResultOutput, operation_id: String) -> Self {
        Self {
            job_id: operation_id,
            mode: output.mode,
            summary: output.summary,
            index: output.index,
            labels: output.labels,
            total: output.total,
            next_cursor: output.next_cursor,
            image: output.image.map(|i| ProcessImage {
                page: i.page,
                row: i.row,
                col: i.col,
                x: i.x,
                y: i.y,
                width: i.width,
                height: i.height,
                mime_type: i.mime_type,
                bytes: i.bytes,
                inline: true,
            }),
        }
    }
}
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Retention {
    Deleted,
}
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ProcessResponse {
    pub operation_id: String,
    pub file: ProcessFile,
    pub summary: Summary,
    pub result: ProcessResult,
    pub artifacts: Vec<Artifact>,
    pub retention: Retention,
}
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum WorkerOutput {
    Completed { response: Box<ProcessResponse> },
    Failed { code: String },
}
