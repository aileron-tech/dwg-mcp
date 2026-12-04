//! Bounded owned worker process. Parent cancellation never leaves a renderer running.
use crate::process_contract::{WorkerInput, WorkerOutput, MAX_RESPONSE_BYTES};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::oneshot,
};

struct ProcessGroup(u32);
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe {
            libc::kill(-(self.0 as i32), libc::SIGKILL);
        }
    }
}
async fn bounded_read(
    reader: impl AsyncRead + Unpin,
    limit: usize,
) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    reader
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| "worker_pipe")?;
    if bytes.len() > limit {
        return Err("worker_output_limit");
    }
    Ok(bytes)
}

pub(crate) async fn execute(
    executable: &Path,
    font: &str,
    input: &WorkerInput,
    cancel: &mut oneshot::Sender<Result<Vec<u8>, &'static str>>,
) -> Result<WorkerOutput, &'static str> {
    execute_with_deadline(executable, font, input, cancel, Duration::from_secs(75)).await
}

async fn execute_with_deadline(
    executable: &Path,
    font: &str,
    input: &WorkerInput,
    cancel: &mut oneshot::Sender<Result<Vec<u8>, &'static str>>,
    deadline: Duration,
) -> Result<WorkerOutput, &'static str> {
    let body = serde_json::to_vec(input).map_err(|_| "worker_input")?;
    let mut command = Command::new(executable);
    command
        .arg("--process-worker")
        .env("DWG2PNG_FONT", font)
        .env("TMPDIR", &input.directory)
        .env("TMP", &input.directory)
        .env("TEMP", &input.directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    {
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|_| "worker_start")?;
    let group = child.id().map(ProcessGroup);
    let outcome = match (child.stdin.take(), child.stdout.take(), child.stderr.take()) {
        (Some(mut stdin), Some(stdout), Some(stderr)) => {
            let work = async {
                stdin.write_all(&body).await.map_err(|_| "worker_pipe")?;
                stdin.shutdown().await.map_err(|_| "worker_pipe")?;
                drop(stdin);
                let (output, _, status) = tokio::try_join!(
                    bounded_read(stdout, MAX_RESPONSE_BYTES),
                    bounded_read(stderr, 64 * 1024),
                    async { child.wait().await.map_err(|_| "worker_wait") }
                )?;
                if !status.success() {
                    return Err("worker_failed");
                }
                serde_json::from_slice(&output).map_err(|_| "worker_output")
            };
            tokio::select! {
                result = tokio::time::timeout(deadline, work) => result.unwrap_or(Err("worker_timeout")),
                _ = cancel.closed() => Err("request_cancelled"),
            }
        }
        _ => Err("worker_pipe"),
    };
    drop(group);
    if child.try_wait().map_err(|_| "worker_wait")?.is_none() {
        child.start_kill().map_err(|_| "worker_kill")?;
    }
    tokio::time::timeout(Duration::from_secs(3), child.wait())
        .await
        .map_err(|_| "worker_reap_timeout")?
        .map_err(|_| "worker_wait")?;
    outcome
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::process_contract::ProcessQuery;
    use std::{fs, os::unix::fs::PermissionsExt};
    fn fixture(script: &str) -> (tempfile::TempDir, std::path::PathBuf, WorkerInput) {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("worker");
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let input = WorkerInput {
            operation_id: "synthetic-operation".into(),
            directory: root.path().into(),
            url: None,
            query: ProcessQuery {
                filename: "plan.svg".into(),
                size: Some(512),
                tiles: None,
                mode: None,
                page: None,
                row: None,
                col: None,
                layer: None,
                query: None,
                limit: None,
                cursor: None,
            },
        };
        (root, path, input)
    }
    /* REQ-MCP-253: an overflowing child stdout or stderr is killed and reaped without blocking on full pipes */
    #[tokio::test]
    async fn overflowing_worker_pipes_finish_with_original_error() {
        for script in [
            "cat >/dev/null; head -c 20000000 /dev/zero",
            "cat >/dev/null; head -c 10000000 /dev/zero >&2",
        ] {
            let (_root, path, input) = fixture(script);
            let (mut sender, _receiver) = oneshot::channel();
            let result = tokio::time::timeout(
                Duration::from_secs(5),
                execute_with_deadline(&path, "unused", &input, &mut sender, Duration::from_secs(2)),
            )
            .await
            .unwrap();
            assert!(matches!(result, Err("worker_output_limit")), "{result:?}");
        }
    }
    /* REQ-MCP-254: timeout and caller cancellation kill the owned worker process group and permit later work */
    #[tokio::test]
    async fn deadlines_and_cancellation_reap_stubborn_worker_and_child() {
        for cancel in [false, true] {
            let (root, path, input) = fixture(
                "cat >/dev/null; trap '' TERM; sleep 60 & echo $! > \"$TMPDIR/child.pid\"; wait",
            );
            let (mut sender, receiver) = oneshot::channel();
            let work = execute_with_deadline(
                &path,
                "unused",
                &input,
                &mut sender,
                Duration::from_millis(200),
            );
            let cancellation = async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                if cancel {
                    drop(receiver);
                } else {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            };
            let (result, _) = tokio::time::timeout(Duration::from_secs(4), async {
                tokio::join!(work, cancellation)
            })
            .await
            .unwrap();
            assert!(
                matches!(result, Err("worker_timeout") | Err("request_cancelled")),
                "{result:?}"
            );
            let pid = fs::read_to_string(root.path().join("child.pid")).unwrap();
            // A reparented zombie is terminated; it cannot execute or hold a file open.
            let output = std::process::Command::new("ps")
                .args(["-o", "stat=", "-p", pid.trim()])
                .output()
                .unwrap();
            let state = String::from_utf8_lossy(&output.stdout);
            assert!(
                state.trim().is_empty() || state.trim().starts_with('Z'),
                "worker descendant still executing: {state}"
            );
        }
    }
}
