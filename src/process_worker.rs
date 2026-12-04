//! Isolated synchronous renderer entrypoint; only the HTTP supervisor invokes this.
use crate::{
    contract::ParseFileInput,
    domain::ToolError,
    process_contract::*,
    service::{Now, Service},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn execute(input: WorkerInput, font: &str) -> Result<ProcessResponse, ToolError> {
    let original = input.directory.join(&input.query.filename);
    let font = dwg2png::text::load_font(font).map_err(ToolError::Internal)?;
    let service = Service::for_http(input.directory.join("cache"), Arc::new(font))?;
    let instant = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let now = Now {
        unix: instant.as_secs(),
        nanos: instant.as_nanos(),
    };
    let parsed = match &input.url {
        Some(url) => service.parse_url(
            crate::contract::ParseUrlInput {
                url: url.clone(),
                size: input.query.size,
                tiles: input.query.tiles,
            },
            now,
        )?,
        None => service.parse_file(
            ParseFileInput {
                path: original.display().to_string(),
                size: input.query.size,
                tiles: input.query.tiles,
            },
            now,
        )?,
    };
    let original = match &input.url {
        Some(url) => crate::store::Store::open(input.directory.join("cache"))?.download_file(url),
        None => original,
    };
    let (result, _) = service.get_result(input.query.selection(parsed.job.job_id), now)?;
    let mut artifacts = Vec::new();
    if let Some(image) = &result.image {
        if image.bytes > (MAX_RESPONSE_BYTES / 4 * 3 - 1024) as u64 {
            return Err(ToolError::TooLarge(
                "selected artifact exceeds response limit".into(),
            ));
        }
        let bytes =
            fs::read(&image.path).map_err(|_| ToolError::Internal("read artifact".into()))?;
        artifacts.push(Artifact {
            name: Path::new(&image.path)
                .file_name()
                .and_then(|v| v.to_str())
                .unwrap_or("preview")
                .to_string(),
            mime_type: image.mime_type.clone(),
            data_base64: STANDARD.encode(bytes),
        });
    }
    let file = ProcessFile {
        name: parsed.summary.file_name.clone(),
        sha256: parsed.job.sha256,
        bytes: fs::metadata(original)
            .map_err(|_| ToolError::Internal("read input metadata".into()))?
            .len(),
    };
    Ok(ProcessResponse {
        operation_id: input.operation_id.clone(),
        file,
        summary: parsed.summary,
        result: ProcessResult::from_output(result, input.operation_id),
        artifacts,
        retention: Retention::Deleted,
    })
}

/// The hosted worker alone receives hard resource limits; local CLI behavior is unchanged.
fn set_worker_limits() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    unsafe {
        let address_space = libc::rlimit {
            rlim_cur: 512 * 1024 * 1024,
            rlim_max: 512 * 1024 * 1024,
        };
        let cpu = libc::rlimit {
            rlim_cur: 75,
            rlim_max: 75,
        };
        if libc::setrlimit(libc::RLIMIT_AS, &address_space) != 0
            || libc::setrlimit(libc::RLIMIT_CPU, &cpu) != 0
        {
            return Err("worker_limits".into());
        }
    }
    Ok(())
}

/// The watchdog also bounds a worker whose supervising HTTP process crashes.
pub fn run(font: &str) -> Result<(), String> {
    set_worker_limits()?;
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(75));
        std::process::exit(124);
    });
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(16 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "worker_input")?;
    if bytes.len() > 16 * 1024 {
        return Err("worker_input_limit".into());
    }
    let input: WorkerInput = serde_json::from_slice(&bytes).map_err(|_| "worker_input")?;
    let output = match execute(input, font) {
        Ok(response) => WorkerOutput::Completed {
            response: Box::new(response),
        },
        Err(error) => WorkerOutput::Failed {
            code: error.code().to_string(),
        },
    };
    let bytes = serde_json::to_vec(&output).map_err(|_| "worker_output")?;
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err("worker_output_limit".into());
    }
    std::io::stdout()
        .write_all(&bytes)
        .map_err(|_| "worker_output")
        .map_err(str::to_string)
}
