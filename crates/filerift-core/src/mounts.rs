use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::fs::default_start_dir;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MountPoint {
    pub label: String,
    pub path: String,
}

pub fn list_mounts() -> Vec<MountPoint> {
    let mut mounts = Vec::new();
    let home = default_start_dir();
    mounts.push(MountPoint {
        label: "Home".to_string(),
        path: home.to_string_lossy().into_owned(),
    });

    #[cfg(unix)]
    {
        mounts.push(MountPoint {
            label: "/".to_string(),
            path: "/".to_string(),
        });

        if let Ok(content) = std::fs::read_to_string("/proc/mounts") {
            for line in content.lines() {
                let mut parts = line.split_whitespace();
                let _dev = parts.next();
                let Some(target) = parts.next() else {
                    continue;
                };
                let target = target.replace("\\040", " ");
                if (target.starts_with("/mnt/")
                    || target.starts_with("/media/")
                    || target.starts_with("/run/media/"))
                    && PathBuf::from(&target).is_dir()
                    && !mounts.iter().any(|m| m.path == target)
                {
                    let label = PathBuf::from(&target)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| target.clone());
                    mounts.push(MountPoint {
                        label,
                        path: target,
                    });
                }
            }
        }
    }

    #[cfg(windows)]
    {
        for letter in b'A'..=b'Z' {
            let root = format!("{}:\\", letter as char);
            if PathBuf::from(&root).exists() {
                mounts.push(MountPoint {
                    label: format!("{}:", letter as char),
                    path: root,
                });
            }
        }
    }

    mounts
}
