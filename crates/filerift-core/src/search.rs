use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_GREP_BYTES: u64 = 8 * 1024 * 1024; // 8 MB per file

#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub root: PathBuf,
    pub name_pattern: String,
    pub content_query: String,
    pub case_sensitive: bool,
    pub include_hidden: bool,
    pub max_results: usize,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub path: PathBuf,
    pub name: String,
    pub parent_dir: String,
    pub is_dir: bool,
    pub size: u64,
    pub match_line: Option<(usize, String)>,
}

/// Recursively search `query.root` for matching files/directories and optional text content.
/// Streams matches via `on_hit` and stops early if `cancel` is set or `max_results` is reached.
pub fn run_search(
    query: &SearchQuery,
    cancel: &AtomicBool,
    mut on_hit: impl FnMut(SearchHit),
) -> usize {
    if !query.root.is_dir() {
        return 0;
    }

    let name_pat = query.name_pattern.trim();
    let has_wildcards = name_pat.contains('*') || name_pat.contains('?');
    let name_pat_cmp = if query.case_sensitive {
        name_pat.to_string()
    } else {
        name_pat.to_ascii_lowercase()
    };

    let content_q = query.content_query.trim();
    let has_content = !content_q.is_empty();
    let content_q_cmp = if query.case_sensitive {
        content_q.to_string()
    } else {
        content_q.to_ascii_lowercase()
    };

    let mut stack = vec![query.root.clone()];
    let mut found = 0usize;

    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) || found >= query.max_results {
            break;
        }
        let Ok(read_dir) = fs::read_dir(&dir) else {
            continue;
        };

        for entry in read_dir.flatten() {
            if cancel.load(Ordering::Relaxed) || found >= query.max_results {
                break;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !query.include_hidden && name.starts_with('.') {
                continue;
            }

            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let is_symlink = meta.file_type().is_symlink();
            let is_dir = meta.is_dir();

            if is_dir && !is_symlink {
                stack.push(path.clone());
            }

            // Skip directories when searching for text content
            if has_content && is_dir {
                continue;
            }

            // 1. Name check
            let name_ok = if name_pat_cmp.is_empty() {
                true
            } else {
                let candidate = if query.case_sensitive {
                    name.clone()
                } else {
                    name.to_ascii_lowercase()
                };
                if has_wildcards {
                    glob_match(&name_pat_cmp, &candidate)
                } else {
                    candidate.contains(&name_pat_cmp)
                }
            };
            if !name_ok {
                continue;
            }

            // 2. Optional content grep check
            let size = if is_dir { 0 } else { meta.len() };
            let match_line = if has_content {
                if size == 0 || size > MAX_GREP_BYTES {
                    continue;
                }
                match grep_file(&path, &content_q_cmp, query.case_sensitive) {
                    Some(hit_line) => Some(hit_line),
                    None => continue,
                }
            } else {
                None
            };

            let parent_dir = path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();

            on_hit(SearchHit {
                path,
                name,
                parent_dir,
                is_dir,
                size,
                match_line,
            });
            found += 1;
        }
    }

    found
}

fn grep_file(path: &Path, query_cmp: &str, case_sensitive: bool) -> Option<(usize, String)> {
    let mut file = File::open(path).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;

    // Skip binary files containing NUL bytes in the first 4 KB
    if buf.iter().take(4096).any(|&b| b == 0) {
        return None;
    }

    let text = String::from_utf8_lossy(&buf);
    for (idx, line) in text.lines().enumerate() {
        let matched = if case_sensitive {
            line.contains(query_cmp)
        } else {
            line.to_ascii_lowercase().contains(query_cmp)
        };
        if matched {
            let trimmed = line.trim();
            let snippet = if trimmed.chars().count() > 100 {
                let s: String = trimmed.chars().take(100).collect();
                format!("{s}...")
            } else {
                trimmed.to_string()
            };
            return Some((idx + 1, snippet));
        }
    }
    None
}

/// Wildcard glob matcher supporting `*` (any sequence) and `?` (single char).
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }

    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn glob_matches_wildcards() {
        assert!(glob_match("*.rs", "main.rs"));
        assert!(!glob_match("*.rs", "main.toml"));
        assert!(glob_match("report_202?.md", "report_2026.md"));
        assert!(glob_match("*core*", "filerift-core"));
    }

    #[test]
    fn searches_recursively_with_content_grep() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("filerift_search_{nanos}"));
        let sub = root.join("nested");
        fs::create_dir_all(&sub).expect("mkdir");
        fs::write(root.join("alpha.txt"), "hello world\n").expect("write");
        fs::write(
            sub.join("beta.rs"),
            "fn main() {\n    println!(\"FileRift\");\n}\n",
        )
        .expect("write");

        let query = SearchQuery {
            root: root.clone(),
            name_pattern: "*.rs".to_string(),
            content_query: "filerift".to_string(),
            case_sensitive: false,
            include_hidden: false,
            max_results: 100,
        };
        let cancel = AtomicBool::new(false);
        let mut hits = Vec::new();
        let count = run_search(&query, &cancel, |h| hits.push(h));
        assert_eq!(count, 1);
        assert_eq!(hits[0].name, "beta.rs");
        assert_eq!(hits[0].match_line.as_ref().map(|(l, _)| *l), Some(2));

        let _ = fs::remove_dir_all(&root);
    }
}
