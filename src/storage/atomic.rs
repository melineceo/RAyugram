use std::{
    ffi::{OsStr, OsString},
    fs::OpenOptions,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(not(windows))]
use std::fs::File;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;

    let temporary_path = temporary_path(path, parent);
    let mut temporary = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary_path)?;
    let guard = TemporaryGuard {
        path: temporary_path,
        armed: true,
    };

    temporary.write_all(contents)?;
    temporary.flush()?;
    temporary.sync_all()?;
    drop(temporary);

    replace_file(&guard.path, path)?;
    sync_directory(parent)?;
    guard.disarm();
    Ok(())
}

fn temporary_path(path: &Path, parent: &Path) -> PathBuf {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut name = OsString::from(".");
    name.push(path.file_name().unwrap_or_else(|| OsStr::new("atomic")));
    name.push(format!(
        ".{}.{}.{}.tmp",
        std::process::id(),
        timestamp,
        sequence
    ));
    parent.join(name)
}

struct TemporaryGuard {
    path: PathBuf,
    armed: bool,
}

impl TemporaryGuard {
    fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for TemporaryGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn move_new_file(temporary: &Path, destination: &Path) -> io::Result<()> {
    std::fs::hard_link(temporary, destination)?;
    let _ = std::fs::remove_file(temporary);
    Ok(())
}

#[cfg(windows)]
pub(crate) fn move_new_file(temporary: &Path, destination: &Path) -> io::Result<()> {
    windows::move_new_file(temporary, destination)
}

#[cfg(not(windows))]
pub(crate) fn replace_file(temporary: &Path, destination: &Path) -> io::Result<()> {
    std::fs::rename(temporary, destination)
}

#[cfg(windows)]
pub(crate) fn replace_file(temporary: &Path, destination: &Path) -> io::Result<()> {
    windows::replace_file(temporary, destination)
}

#[cfg(not(windows))]
fn sync_directory(parent: &Path) -> io::Result<()> {
    File::open(parent)?.sync_all()
}

#[cfg(windows)]
fn sync_directory(_parent: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(windows)]
mod windows {
    use std::{ffi::OsStr, io, os::windows::ffi::OsStrExt, path::Path};

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        #[link_name = "MoveFileExW"]
        fn move_file_ex_w(existing: *const u16, replacement: *const u16, flags: u32) -> i32;
    }

    pub fn move_new_file(temporary: &Path, destination: &Path) -> io::Result<()> {
        let temporary = wide(temporary.as_os_str());
        let destination = wide(destination.as_os_str());
        let result = unsafe {
            move_file_ex_w(
                temporary.as_ptr(),
                destination.as_ptr(),
                MOVEFILE_WRITE_THROUGH,
            )
        };
        if result == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub fn replace_file(temporary: &Path, destination: &Path) -> io::Result<()> {
        let temporary = wide(temporary.as_os_str());
        let destination = wide(destination.as_os_str());
        // The strings are NUL-terminated and remain alive for the synchronous call.
        let result = unsafe {
            move_file_ex_w(
                temporary.as_ptr(),
                destination.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if result == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn wide(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain(Some(0)).collect()
    }
}
