use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use crate::error::{CoreError, CoreResult};
use crate::model::FileEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaseTransform {
    #[default]
    Unchanged,
    Lowercase,
    Uppercase,
    TitleCase,
}

#[derive(Debug, Clone)]
pub struct MultiRenameConfig {
    pub name_mask: String,
    pub ext_mask: String,
    pub find: String,
    pub replace: String,
    pub case_sensitive: bool,
    pub case_transform: CaseTransform,
    pub counter_start: usize,
    pub counter_step: usize,
    pub counter_digits: usize,
}

impl Default for MultiRenameConfig {
    fn default() -> Self {
        Self {
            name_mask: "[N]".to_string(),
            ext_mask: "[E]".to_string(),
            find: String::new(),
            replace: String::new(),
            case_sensitive: false,
            case_transform: CaseTransform::Unchanged,
            counter_start: 1,
            counter_step: 1,
            counter_digits: 3,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RenamePreviewRow {
    pub source: PathBuf,
    pub old_name: String,
    pub new_name: String,
    pub conflict: bool,
}

pub fn preview_multi_rename(sources: &[PathBuf], cfg: &MultiRenameConfig) -> Vec<RenamePreviewRow> {
    let mut rows = Vec::with_capacity(sources.len());
    let mut seen_targets: HashMap<(PathBuf, String), usize> = HashMap::new();

    for (i, src) in sources.iter().enumerate() {
        let old_name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let is_dir = src.is_dir();

        let (stem, ext) = if is_dir {
            (old_name.clone(), String::new())
        } else {
            let s = src
                .file_stem()
                .map(|v| v.to_string_lossy().into_owned())
                .unwrap_or_else(|| old_name.clone());
            let e = src
                .extension()
                .map(|v| v.to_string_lossy().into_owned())
                .unwrap_or_default();
            (s, e)
        };

        let counter_val = cfg.counter_start + i * cfg.counter_step.max(1);
        let digits = cfg.counter_digits.clamp(1, 8);
        let counter_str = format!("{counter_val:0digits$}");

        let expand = |mask: &str| -> String {
            mask.replace("[N]", &stem)
                .replace("[E]", &ext)
                .replace("[C]", &counter_str)
        };

        let mut new_stem = expand(&cfg.name_mask);
        let mut new_ext = if is_dir {
            String::new()
        } else {
            expand(&cfg.ext_mask)
        };

        if !cfg.find.is_empty() {
            new_stem = replace_str(&new_stem, &cfg.find, &cfg.replace, cfg.case_sensitive);
            new_ext = replace_str(&new_ext, &cfg.find, &cfg.replace, cfg.case_sensitive);
        }

        new_stem = apply_case(&new_stem, cfg.case_transform);
        new_ext = apply_case(&new_ext, cfg.case_transform);

        let new_name = if new_ext.is_empty() {
            new_stem
        } else {
            format!("{new_stem}.{new_ext}")
        };

        let invalid = new_name.trim().is_empty()
            || new_name == "."
            || new_name == ".."
            || new_name.contains('/')
            || new_name.contains('\\');

        let parent = src.parent().map(PathBuf::from).unwrap_or_default();
        let key = (parent, new_name.clone());
        let count = seen_targets.entry(key).or_insert(0);
        *count += 1;

        rows.push(RenamePreviewRow {
            source: src.clone(),
            old_name,
            new_name,
            conflict: invalid,
        });
    }

    // Mark duplicate target names as conflicts
    for row in &mut rows {
        let parent = row.source.parent().map(PathBuf::from).unwrap_or_default();
        if let Some(&cnt) = seen_targets.get(&(parent, row.new_name.clone()))
            && cnt > 1
        {
            row.conflict = true;
        }
    }

    rows
}

pub fn apply_multi_rename(rows: &[RenamePreviewRow]) -> CoreResult<usize> {
    if rows.iter().any(|r| r.conflict) {
        return Err(CoreError::InvalidName(
            "Resolve filename conflicts before renaming.".to_string(),
        ));
    }

    let mut renamed = 0usize;
    for row in rows {
        if row.old_name == row.new_name {
            continue;
        }
        let parent = row
            .source
            .parent()
            .ok_or_else(|| CoreError::InvalidName(row.source.display().to_string()))?;
        let target = parent.join(&row.new_name);
        if target.exists() {
            return Err(CoreError::AlreadyExists(target.display().to_string()));
        }
        fs::rename(&row.source, &target)?;
        renamed += 1;
    }

    Ok(renamed)
}

/// Compare two directory listings (Double Commander `Shift+F2`):
/// Returns `(left_diff_paths, right_diff_paths)` containing files that are missing
/// on the opposite side or have a different size / newer modification timestamp.
pub fn compare_directories(
    left: &[FileEntry],
    right: &[FileEntry],
) -> (HashSet<String>, HashSet<String>) {
    let left_map: HashMap<&str, &FileEntry> = left
        .iter()
        .filter(|e| !e.is_parent && !e.is_dir)
        .map(|e| (e.name.as_str(), e))
        .collect();
    let right_map: HashMap<&str, &FileEntry> = right
        .iter()
        .filter(|e| !e.is_parent && !e.is_dir)
        .map(|e| (e.name.as_str(), e))
        .collect();

    let mut left_sel = HashSet::new();
    let mut right_sel = HashSet::new();

    for (name, le) in &left_map {
        match right_map.get(name) {
            None => {
                left_sel.insert(le.path.clone());
            }
            Some(re) => {
                if le.size != re.size || le.modified_iso > re.modified_iso {
                    left_sel.insert(le.path.clone());
                }
            }
        }
    }

    for (name, re) in &right_map {
        match left_map.get(name) {
            None => {
                right_sel.insert(re.path.clone());
            }
            Some(le) => {
                if re.size != le.size || re.modified_iso > le.modified_iso {
                    right_sel.insert(re.path.clone());
                }
            }
        }
    }

    (left_sel, right_sel)
}

fn apply_case(s: &str, mode: CaseTransform) -> String {
    match mode {
        CaseTransform::Unchanged => s.to_string(),
        CaseTransform::Lowercase => s.to_lowercase(),
        CaseTransform::Uppercase => s.to_uppercase(),
        CaseTransform::TitleCase => {
            let mut out = String::with_capacity(s.len());
            let mut cap_next = true;
            for ch in s.chars() {
                if ch.is_alphanumeric() {
                    if cap_next {
                        for uc in ch.to_uppercase() {
                            out.push(uc);
                        }
                        cap_next = false;
                    } else {
                        for lc in ch.to_lowercase() {
                            out.push(lc);
                        }
                    }
                } else {
                    out.push(ch);
                    cap_next = true;
                }
            }
            out
        }
    }
}

fn replace_str(haystack: &str, needle: &str, replacement: &str, case_sensitive: bool) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    if case_sensitive {
        return haystack.replace(needle, replacement);
    }
    let lower_hay = haystack.to_lowercase();
    let lower_needle = needle.to_lowercase();
    let mut out = String::with_capacity(haystack.len());
    let mut last = 0usize;
    for (idx, _) in lower_hay.match_indices(&lower_needle) {
        if idx >= last && idx + needle.len() <= haystack.len() {
            out.push_str(&haystack[last..idx]);
            out.push_str(replacement);
            last = idx + needle.len();
        }
    }
    out.push_str(&haystack[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FileKind;

    #[test]
    fn multi_rename_expands_tokens_and_detects_conflicts() {
        let sources = vec![
            PathBuf::from("/tmp/photo_a.JPG"),
            PathBuf::from("/tmp/photo_b.JPG"),
        ];
        let cfg = MultiRenameConfig {
            name_mask: "trip_[C]_[N]".to_string(),
            ext_mask: "[E]".to_string(),
            find: "photo_".to_string(),
            replace: "".to_string(),
            case_sensitive: false,
            case_transform: CaseTransform::Lowercase,
            counter_start: 1,
            counter_step: 1,
            counter_digits: 2,
        };
        let rows = preview_multi_rename(&sources, &cfg);
        assert_eq!(rows[0].new_name, "trip_01_a.jpg");
        assert_eq!(rows[1].new_name, "trip_02_b.jpg");
        assert!(!rows[0].conflict);

        let conflict_cfg = MultiRenameConfig {
            name_mask: "same".to_string(),
            ext_mask: "txt".to_string(),
            ..Default::default()
        };
        let conflict_rows = preview_multi_rename(&sources, &conflict_cfg);
        assert!(conflict_rows[0].conflict && conflict_rows[1].conflict);
    }

    #[test]
    fn compares_directories_for_missing_and_different_files() {
        let mk = |name: &str, path: &str, size: u64, date: &str| FileEntry {
            name: name.to_string(),
            path: path.to_string(),
            is_dir: false,
            is_parent: false,
            is_symlink: false,
            is_hidden: false,
            size,
            modified_iso: Some(date.to_string()),
            attributes: "-rw-r--r--".to_string(),
            extension: Some("txt".to_string()),
            kind: FileKind::Text,
        };
        let left = vec![
            mk("same.txt", "/l/same.txt", 10, "2026-01-01 10:00"),
            mk("only_left.txt", "/l/only_left.txt", 5, "2026-01-01 10:00"),
            mk("diff.txt", "/l/diff.txt", 20, "2026-01-02 10:00"),
        ];
        let right = vec![
            mk("same.txt", "/r/same.txt", 10, "2026-01-01 10:00"),
            mk("only_right.txt", "/r/only_right.txt", 5, "2026-01-01 10:00"),
            mk("diff.txt", "/r/diff.txt", 15, "2026-01-01 10:00"),
        ];

        let (l_sel, r_sel) = compare_directories(&left, &right);
        assert!(l_sel.contains("/l/only_left.txt"));
        assert!(l_sel.contains("/l/diff.txt"));
        assert!(!l_sel.contains("/l/same.txt"));
        assert!(r_sel.contains("/r/only_right.txt"));
        assert!(r_sel.contains("/r/diff.txt"));
        assert!(!r_sel.contains("/r/same.txt"));
    }
}
