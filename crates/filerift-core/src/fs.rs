use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::detect::detect_file_kind;
use crate::error::{CoreError, CoreResult};
use crate::model::{DirectoryListing, FileEntry, FileKind, SortField, SortOrder};

pub fn default_start_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn list_directory(
    path: &Path,
    show_hidden: bool,
    sort_field: SortField,
    sort_order: SortOrder,
) -> CoreResult<DirectoryListing> {
    if !path.exists() {
        return Err(CoreError::NotFound(path.display().to_string()));
    }
    if !path.is_dir() {
        return Err(CoreError::NotADirectory(path.display().to_string()));
    }

    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let parent = canonical.parent().map(|p| p.to_string_lossy().into_owned());

    let mut items = Vec::new();
    let mut total_dirs = 0usize;
    let mut total_files = 0usize;
    let mut total_bytes = 0u64;

    for dir_entry in std::fs::read_dir(&canonical)? {
        let dir_entry = match dir_entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = dir_entry.file_name().to_string_lossy().into_owned();
        let is_hidden = name.starts_with('.');
        if !show_hidden && is_hidden {
            continue;
        }

        let entry_path = dir_entry.path();
        let symlink_meta = std::fs::symlink_metadata(&entry_path);
        let is_symlink = symlink_meta
            .as_ref()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);

        let meta = std::fs::metadata(&entry_path).or(symlink_meta);
        let (is_dir, size, modified_iso, attributes) = match meta {
            Ok(m) => {
                let is_dir = m.is_dir();
                let size = if is_dir { 0 } else { m.len() };
                let modified_iso = m.modified().ok().map(|t| {
                    let dt: DateTime<Utc> = t.into();
                    dt.format("%Y-%m-%d %H:%M").to_string()
                });
                let attributes = format_attributes(&m, is_dir, is_symlink);
                (is_dir, size, modified_iso, attributes)
            }
            Err(_) => (false, 0, None, "----------".to_string()),
        };

        if is_dir {
            total_dirs += 1;
        } else {
            total_files += 1;
            total_bytes += size;
        }

        let extension = if is_dir {
            None
        } else {
            entry_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
        };

        let kind = detect_file_kind(&entry_path, is_dir);

        items.push(FileEntry {
            name,
            path: entry_path.to_string_lossy().into_owned(),
            is_dir,
            is_parent: false,
            is_symlink,
            is_hidden,
            size,
            modified_iso,
            attributes,
            extension,
            kind,
        });
    }

    items.sort_by(|a, b| {
        // Double Commander behavior: directories always stay grouped above files
        match (a.is_dir, b.is_dir) {
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }

        let ord = match sort_field {
            SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortField::Extension => a
                .extension
                .as_deref()
                .unwrap_or("")
                .cmp(b.extension.as_deref().unwrap_or(""))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SortField::Size => a
                .size
                .cmp(&b.size)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SortField::Modified => a
                .modified_iso
                .as_deref()
                .unwrap_or("")
                .cmp(b.modified_iso.as_deref().unwrap_or(""))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        };

        match sort_order {
            SortOrder::Asc => ord,
            SortOrder::Desc => ord.reverse(),
        }
    });

    let mut entries = Vec::with_capacity(items.len() + usize::from(parent.is_some()));
    if let Some(ref parent_path) = parent {
        entries.push(FileEntry {
            name: "..".to_string(),
            path: parent_path.clone(),
            is_dir: true,
            is_parent: true,
            is_symlink: false,
            is_hidden: false,
            size: 0,
            modified_iso: None,
            attributes: String::new(),
            extension: None,
            kind: FileKind::Directory,
        });
    }
    entries.extend(items);

    Ok(DirectoryListing {
        path: canonical.to_string_lossy().into_owned(),
        parent,
        entries,
        total_dirs,
        total_files,
        total_bytes,
    })
}

fn format_attributes(meta: &std::fs::Metadata, is_dir: bool, is_symlink: bool) -> String {
    let lead = if is_symlink {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    };

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode();
        let bit = |mask: u32, ch: char| if mode & mask != 0 { ch } else { '-' };
        format!(
            "{lead}{}{}{}{}{}{}{}{}{}",
            bit(0o400, 'r'),
            bit(0o200, 'w'),
            bit(0o100, 'x'),
            bit(0o040, 'r'),
            bit(0o020, 'w'),
            bit(0o010, 'x'),
            bit(0o004, 'r'),
            bit(0o002, 'w'),
            bit(0o001, 'x'),
        )
    }

    #[cfg(not(unix))]
    {
        let ro = if meta.permissions().readonly() {
            'r'
        } else {
            'w'
        };
        format!("{lead}-{ro}-------")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_current_workspace_directory() {
        let cwd = std::env::current_dir().expect("cwd");
        let listing = list_directory(&cwd, true, SortField::Name, SortOrder::Asc).expect("list");
        assert!(!listing.entries.is_empty());
        assert_eq!(listing.entries[0].name, "..");
        assert!(listing.entries[0].is_parent);
    }
}
