//! Dedicated transient operation directories. Never scans or deletes the legacy cache.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) const CRASH_TTL_SECS: u64 = 120;
#[derive(Deserialize, Serialize)]
struct Lease {
    deadline: u64,
}
pub(crate) fn unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub(crate) fn valid_account(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn valid_operation(value: &str) -> bool {
    value.strip_prefix("operation_").is_some_and(|id| {
        id.len() == 36
            && id.bytes().enumerate().all(|(i, b)| {
                if [8, 13, 18, 23].contains(&i) {
                    b == b'-'
                } else {
                    b.is_ascii_digit() || matches!(b, b'a'..=b'f')
                }
            })
    })
}
fn ensure_plain_directory(path: &Path) -> Result<(), &'static str> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let kind = fs::symlink_metadata(path)
                .map_err(|_| "storage_unavailable")?
                .file_type();
            if kind.is_dir() {
                Ok(())
            } else {
                Err("storage_unavailable")
            }
        }
        Err(_) => Err("storage_unavailable"),
    }
}
pub(crate) fn create(root: &Path, account: &str) -> Result<(String, PathBuf), &'static str> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| "random_unavailable")?;
    random[6] = (random[6] & 0x0f) | 0x40;
    random[8] = (random[8] & 0x3f) | 0x80;
    let hex = crate::domain::hex(&random);
    let id = format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    );
    let owner = root.join(account);
    fs::create_dir_all(root.parent().ok_or("storage_unavailable")?)
        .map_err(|_| "storage_unavailable")?;
    ensure_plain_directory(root)?;
    ensure_plain_directory(&owner)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root, fs::Permissions::from_mode(0o700))
            .map_err(|_| "storage_unavailable")?;
        fs::set_permissions(&owner, fs::Permissions::from_mode(0o700))
            .map_err(|_| "storage_unavailable")?;
    }
    let directory = owner.join(format!("operation_{id}"));
    fs::create_dir(&directory).map_err(|_| "storage_unavailable")?;
    let lease = serde_json::to_vec(&Lease {
        deadline: unix() + CRASH_TTL_SECS,
    })
    .map_err(|_| "storage_unavailable")?;
    if fs::write(directory.join("lease.json"), lease).is_err() {
        if fs::remove_dir_all(&directory).is_err() {
            eprintln!("dwg-mcp: atomic cleanup_failed");
        }
        return Err("storage_unavailable");
    }
    Ok((id, directory))
}
pub(crate) fn cleanup(directory: &Path) -> Result<(), &'static str> {
    match fs::remove_dir_all(directory) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("cleanup_failed"),
    }
}
/// A crash can leave an incomplete lease. Such a directory is eligible only after its age bound.
pub(crate) fn sweep(root: &Path, now: u64) -> Result<(), &'static str> {
    match fs::symlink_metadata(root) {
        Ok(metadata) if !metadata.file_type().is_dir() => return Err("janitor_failed"),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err("janitor_failed"),
    }
    let owners = match fs::read_dir(root) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err("janitor_failed"),
    };
    for owner in owners {
        let owner = owner.map_err(|_| "janitor_failed")?;
        if !owner.file_type().map_err(|_| "janitor_failed")?.is_dir()
            || !owner.file_name().to_str().is_some_and(valid_account)
        {
            continue;
        }
        for entry in fs::read_dir(owner.path()).map_err(|_| "janitor_failed")? {
            let entry = entry.map_err(|_| "janitor_failed")?;
            if !entry.file_type().map_err(|_| "janitor_failed")?.is_dir()
                || !entry.file_name().to_str().is_some_and(valid_operation)
            {
                continue;
            }
            let lease = fs::read(entry.path().join("lease.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Lease>(&bytes).ok());
            let expired = match lease {
                Some(lease) => now >= lease.deadline,
                None => entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .is_some_and(|t| now.saturating_sub(t.as_secs()) >= CRASH_TTL_SECS),
            };
            if expired {
                cleanup(&entry.path())?;
            }
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    /* REQ-MCP-259: transient storage refuses symlink owners and janitor never follows symlinks into unrelated files */
    #[test]
    fn symlink_storage_never_writes_or_deletes_outside_operation_root() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("sentinel"), b"preserve").unwrap();
        let atomic = root.path().join("atomic-operations");
        symlink(outside.path(), &atomic).unwrap();
        assert!(create(&atomic, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").is_err());
        assert!(sweep(&atomic, u64::MAX).is_err());
        fs::remove_file(&atomic).unwrap();
        fs::create_dir(&atomic).unwrap();
        symlink(
            outside.path(),
            atomic.join("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        )
        .unwrap();
        assert!(create(&atomic, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").is_err());
        sweep(&atomic, u64::MAX).unwrap();
        assert_eq!(
            fs::read(outside.path().join("sentinel")).unwrap(),
            b"preserve"
        );
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
    }
}
