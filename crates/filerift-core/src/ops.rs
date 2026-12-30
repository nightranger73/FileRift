use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpSummary {
    pub processed: usize,
    pub bytes: u64,
}

fn validate_entry_name(name: &str) -> CoreResult<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return Err(CoreError::InvalidName(name.to_string()));
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        return Err(CoreError::InvalidName(name.to_string()));
    }
    Ok(trimmed)
}

fn copy_recursive(src: &Path, dst: &Path, overwrite: bool) -> CoreResult<u64> {
    let meta = fs::symlink_metadata(src)?;
    if meta.is_dir() {
        if !dst.exists() {
            fs::create_dir_all(dst)?;
        }
        let mut total = 0u64;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let child_src = entry.path();
            let child_dst = dst.join(entry.file_name());
            total += copy_recursive(&child_src, &child_dst, overwrite)?;
        }
        Ok(total)
    } else {
        if dst.exists() && !overwrite {
            return Err(CoreError::AlreadyExists(dst.display().to_string()));
        }
        let bytes = fs::copy(src, dst)?;
        Ok(bytes)
    }
}

pub fn copy_entries(
    sources: &[PathBuf],
    dest_dir: &Path,
    overwrite: bool,
) -> CoreResult<OpSummary> {
    if !dest_dir.is_dir() {
        return Err(CoreError::NotADirectory(dest_dir.display().to_string()));
    }

    let mut processed = 0usize;
    let mut bytes = 0u64;

    for src in sources {
        if !src.exists() {
            return Err(CoreError::NotFound(src.display().to_string()));
        }
        let file_name = src
            .file_name()
            .ok_or_else(|| CoreError::InvalidName(src.display().to_string()))?;
        let dst = dest_dir.join(file_name);

        if src == &dst {
            return Err(CoreError::AlreadyExists(dst.display().to_string()));
        }

        bytes += copy_recursive(src, &dst, overwrite)?;
        processed += 1;
    }

    Ok(OpSummary { processed, bytes })
}

pub fn move_entries(
    sources: &[PathBuf],
    dest_dir: &Path,
    overwrite: bool,
) -> CoreResult<OpSummary> {
    if !dest_dir.is_dir() {
        return Err(CoreError::NotADirectory(dest_dir.display().to_string()));
    }

    let mut processed = 0usize;
    let mut bytes = 0u64;

    for src in sources {
        if !src.exists() {
            return Err(CoreError::NotFound(src.display().to_string()));
        }
        let file_name = src
            .file_name()
            .ok_or_else(|| CoreError::InvalidName(src.display().to_string()))?;
        let dst = dest_dir.join(file_name);

        if dst.exists() {
            if !overwrite {
                return Err(CoreError::AlreadyExists(dst.display().to_string()));
            }
            if dst.is_dir() {
                fs::remove_dir_all(&dst)?;
            } else {
                fs::remove_file(&dst)?;
            }
        }

        match fs::rename(src, &dst) {
            Ok(()) => {
                if let Ok(m) = fs::metadata(&dst)
                    && m.is_file()
                {
                    bytes += m.len();
                }
            }
            Err(_) => {
                // Cross-device fallback: copy then remove source
                bytes += copy_recursive(src, &dst, overwrite)?;
                if src.is_dir() {
                    fs::remove_dir_all(src)?;
                } else {
                    fs::remove_file(src)?;
                }
            }
        }

        processed += 1;
    }

    Ok(OpSummary { processed, bytes })
}

pub fn rename_entry(source: &Path, new_name: &str) -> CoreResult<PathBuf> {
    if !source.exists() {
        return Err(CoreError::NotFound(source.display().to_string()));
    }
    let valid = validate_entry_name(new_name)?;
    let parent = source
        .parent()
        .ok_or_else(|| CoreError::InvalidName(source.display().to_string()))?;
    let target = parent.join(valid);
    if target.exists() {
        return Err(CoreError::AlreadyExists(target.display().to_string()));
    }
    fs::rename(source, &target)?;
    Ok(target)
}

pub fn create_directory(parent: &Path, name: &str) -> CoreResult<PathBuf> {
    if !parent.is_dir() {
        return Err(CoreError::NotADirectory(parent.display().to_string()));
    }
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return Err(CoreError::InvalidName(name.to_string()));
    }
    let target = parent.join(trimmed);
    if target.exists() {
        return Err(CoreError::AlreadyExists(target.display().to_string()));
    }
    fs::create_dir_all(&target)?;
    Ok(target)
}

pub fn create_file(parent: &Path, name: &str) -> CoreResult<PathBuf> {
    if !parent.is_dir() {
        return Err(CoreError::NotADirectory(parent.display().to_string()));
    }
    let valid = validate_entry_name(name)?;
    let target = parent.join(valid);
    if target.exists() {
        return Err(CoreError::AlreadyExists(target.display().to_string()));
    }
    fs::File::create(&target)?;
    Ok(target)
}

pub fn open_with_system(path: &Path) -> CoreResult<()> {
    if !path.exists() {
        return Err(CoreError::NotFound(path.display().to_string()));
    }

    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open").arg(path).spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(path).spawn()?;
    }
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .spawn()?;
    }
    Ok(())
}

/// Move entries to the system Trash (FreeDesktop Trash Spec on Linux, Recycle Bin on Windows).
pub fn trash_entries(paths: &[PathBuf]) -> CoreResult<OpSummary> {
    #[cfg(unix)]
    {
        let trash_dir = freedesktop_trash_dir()?;
        trash_entries_to_dir(paths, &trash_dir)
    }

    #[cfg(windows)]
    {
        let mut processed = 0usize;
        for path in paths {
            let meta = fs::symlink_metadata(path)
                .map_err(|_| CoreError::NotFound(path.display().to_string()))?;
            let p_str = path.to_string_lossy().replace('\'', "''");
            let script = if meta.is_dir() {
                format!(
                    "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory('{p_str}','OnlyErrorDialogs','SendToRecycleBin')"
                )
            } else {
                format!(
                    "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('{p_str}','OnlyErrorDialogs','SendToRecycleBin')"
                )
            };
            let status = Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .status()?;
            if !status.success() {
                return Err(CoreError::Io(std::io::Error::other(
                    "Failed to move item to Windows Recycle Bin",
                )));
            }
            processed += 1;
        }
        Ok(OpSummary {
            processed,
            bytes: 0,
        })
    }
}

#[cfg(unix)]
fn freedesktop_trash_dir() -> CoreResult<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return Ok(PathBuf::from(xdg).join("Trash"));
    }
    let home = std::env::var_os("HOME")
        .ok_or_else(|| CoreError::NotFound("HOME environment variable".to_string()))?;
    Ok(PathBuf::from(home).join(".local/share/Trash"))
}

#[cfg(unix)]
fn trash_entries_to_dir(paths: &[PathBuf], trash_dir: &Path) -> CoreResult<OpSummary> {
    let files_dir = trash_dir.join("files");
    let info_dir = trash_dir.join("info");
    fs::create_dir_all(&files_dir)?;
    fs::create_dir_all(&info_dir)?;

    let mut processed = 0usize;
    let deletion_date = Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();

    for path in paths {
        let meta = fs::symlink_metadata(path)
            .map_err(|_| CoreError::NotFound(path.display().to_string()))?;
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let base_name = path
            .file_name()
            .ok_or_else(|| CoreError::InvalidName(path.display().to_string()))?
            .to_string_lossy()
            .into_owned();

        // Pick a unique collision-free name inside Trash/files and Trash/info
        let mut candidate = base_name.clone();
        let mut counter = 1usize;
        while files_dir.join(&candidate).exists()
            || info_dir.join(format!("{candidate}.trashinfo")).exists()
        {
            candidate = format!("{base_name}.{counter}");
            counter += 1;
        }

        let trash_file = files_dir.join(&candidate);
        let trash_info = info_dir.join(format!("{candidate}.trashinfo"));

        let encoded_path = percent_encode_trash_path(&canonical.to_string_lossy());
        let info_content =
            format!("[Trash Info]\nPath={encoded_path}\nDeletionDate={deletion_date}\n");
        fs::write(&trash_info, info_content)?;

        if fs::rename(path, &trash_file).is_err() {
            // Cross-device fallback
            if let Err(err) = copy_recursive(path, &trash_file, true) {
                let _ = fs::remove_file(&trash_info);
                return Err(err);
            }
            if meta.file_type().is_dir() {
                fs::remove_dir_all(path)?;
            } else {
                fs::remove_file(path)?;
            }
        }
        processed += 1;
    }

    Ok(OpSummary {
        processed,
        bytes: 0,
    })
}

#[cfg(unix)]
fn percent_encode_trash_path(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn delete_entries(paths: &[PathBuf]) -> CoreResult<OpSummary> {
    let mut processed = 0usize;
    for path in paths {
        let meta = fs::symlink_metadata(path)
            .map_err(|_| CoreError::NotFound(path.display().to_string()))?;
        if meta.file_type().is_dir() {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
        processed += 1;
    }
    Ok(OpSummary {
        processed,
        bytes: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("filerift_test_{tag}_{nanos}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn mkdir_copy_move_rename_and_delete_roundtrip() {
        let root = make_temp_dir("roundtrip");
        let src_dir = create_directory(&root, "src").expect("mkdir src");
        let dst_dir = create_directory(&root, "dst").expect("mkdir dst");

        let file_a = src_dir.join("hello.txt");
        fs::write(&file_a, b"hello filerift").expect("write");

        // Copy
        let copied = copy_entries(std::slice::from_ref(&file_a), &dst_dir, false).expect("copy");
        assert_eq!(copied.processed, 1);
        assert_eq!(copied.bytes, 14);
        assert!(dst_dir.join("hello.txt").exists());

        // Rename
        let renamed = rename_entry(&dst_dir.join("hello.txt"), "renamed.txt").expect("rename");
        assert!(renamed.exists());
        assert!(!dst_dir.join("hello.txt").exists());

        // Move
        let moved = move_entries(std::slice::from_ref(&renamed), &src_dir, false).expect("move");
        assert_eq!(moved.processed, 1);
        assert!(src_dir.join("renamed.txt").exists());

        // Delete
        let deleted = delete_entries(&[src_dir, dst_dir]).expect("delete");
        assert_eq!(deleted.processed, 2);

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn creates_file_and_moves_to_freedesktop_trash() {
        let root = make_temp_dir("trash");
        let trash_dir = root.join("Trash");
        let file = create_file(&root, "draft note.txt").expect("create file");
        fs::write(&file, b"trash me").expect("write");

        let res = trash_entries_to_dir(std::slice::from_ref(&file), &trash_dir).expect("trash");
        assert_eq!(res.processed, 1);
        assert!(!file.exists());
        assert!(trash_dir.join("files/draft note.txt").exists());
        let info =
            fs::read_to_string(trash_dir.join("info/draft note.txt.trashinfo")).expect("trashinfo");
        assert!(info.contains("[Trash Info]"));
        assert!(info.contains("draft%20note.txt"));

        let _ = fs::remove_dir_all(&root);
    }
}
