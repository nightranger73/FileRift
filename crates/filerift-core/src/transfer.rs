use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use chrono::{DateTime, Local};

use crate::archive::{
    extract_single_archive_entry, format_archive_path, plan_archive_extract_entries,
    prepare_overwrite_target,
};
use crate::error::{CoreError, CoreResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferKind {
    Copy,
    Move,
    Extract,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    Ask,
    OverwriteAll,
    OverwriteOlder,
    SkipAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictResolution {
    Overwrite,
    OverwriteAll,
    OverwriteOlder,
    Skip,
    SkipAll,
    Cancel,
}

#[derive(Debug, Clone)]
pub struct FileConflict {
    pub source_label: String,
    pub dest_path: PathBuf,
    pub src_size: u64,
    pub src_modified_iso: Option<String>,
    pub dst_size: u64,
    pub dst_modified_iso: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TransferSummary {
    pub kind: TransferKind,
    pub processed: usize,
    pub overwritten: usize,
    pub skipped: usize,
    pub bytes: u64,
    pub cancelled: bool,
}

#[derive(Debug, Clone)]
pub enum TransferStep {
    Conflict(FileConflict),
    Finished(TransferSummary),
    Error(String),
}

#[derive(Debug, Clone)]
enum TransferItem {
    CreateDir {
        dst: PathBuf,
    },
    FsFile {
        src: PathBuf,
        dst: PathBuf,
        is_move: bool,
        src_size: u64,
        src_modified_unix: Option<i64>,
        src_modified_iso: Option<String>,
    },
    ArchiveFile {
        archive_path: PathBuf,
        internal_path: String,
        dst: PathBuf,
        src_size: u64,
        src_modified_unix: Option<i64>,
        src_modified_iso: Option<String>,
    },
}

pub struct TransferJob {
    kind: TransferKind,
    items: Vec<TransferItem>,
    cursor: usize,
    policy: ConflictPolicy,
    cleanup_dirs: Vec<PathBuf>,
    processed: usize,
    overwritten: usize,
    skipped: usize,
    bytes: u64,
}

fn metadata_timestamp(meta: &fs::Metadata) -> (Option<i64>, Option<String>) {
    let Ok(mtime) = meta.modified() else {
        return (None, None);
    };
    let unix = match mtime.duration_since(UNIX_EPOCH) {
        Ok(d) => Some(d.as_secs() as i64),
        Err(e) => Some(-(e.duration().as_secs() as i64)),
    };
    let dt: DateTime<Local> = mtime.into();
    (unix, Some(dt.format("%Y-%m-%d %H:%M").to_string()))
}

fn collect_fs_items(
    src: &Path,
    dst: &Path,
    is_move: bool,
    items: &mut Vec<TransferItem>,
    cleanup_dirs: &mut Vec<PathBuf>,
) -> CoreResult<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.is_dir() {
        items.push(TransferItem::CreateDir {
            dst: dst.to_path_buf(),
        });
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let child_src = entry.path();
            let child_dst = dst.join(entry.file_name());
            collect_fs_items(&child_src, &child_dst, is_move, items, cleanup_dirs)?;
        }
        if is_move {
            cleanup_dirs.push(src.to_path_buf());
        }
    } else {
        let (src_modified_unix, src_modified_iso) = metadata_timestamp(&meta);
        items.push(TransferItem::FsFile {
            src: src.to_path_buf(),
            dst: dst.to_path_buf(),
            is_move,
            src_size: meta.len(),
            src_modified_unix,
            src_modified_iso,
        });
    }
    Ok(())
}

impl TransferJob {
    pub fn plan_copy(sources: &[PathBuf], dest_dir: &Path) -> CoreResult<Self> {
        Self::plan_fs(sources, dest_dir, false)
    }

    pub fn plan_move(sources: &[PathBuf], dest_dir: &Path) -> CoreResult<Self> {
        Self::plan_fs(sources, dest_dir, true)
    }

    fn plan_fs(sources: &[PathBuf], dest_dir: &Path, is_move: bool) -> CoreResult<Self> {
        if !dest_dir.is_dir() {
            return Err(CoreError::NotADirectory(dest_dir.display().to_string()));
        }
        let mut items = Vec::new();
        let mut cleanup_dirs = Vec::new();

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
            collect_fs_items(src, &dst, is_move, &mut items, &mut cleanup_dirs)?;
        }

        Ok(Self {
            kind: if is_move {
                TransferKind::Move
            } else {
                TransferKind::Copy
            },
            items,
            cursor: 0,
            policy: ConflictPolicy::Ask,
            cleanup_dirs,
            processed: 0,
            overwritten: 0,
            skipped: 0,
            bytes: 0,
        })
    }

    pub fn plan_extract(
        archive_path: &Path,
        internal_paths: &[String],
        dest_dir: &Path,
    ) -> CoreResult<Self> {
        let planned = plan_archive_extract_entries(archive_path, internal_paths, dest_dir)?;
        let mut items = Vec::with_capacity(planned.len());
        for entry in planned {
            if entry.is_dir {
                items.push(TransferItem::CreateDir { dst: entry.dst });
            } else {
                items.push(TransferItem::ArchiveFile {
                    archive_path: archive_path.to_path_buf(),
                    internal_path: entry.internal_path,
                    dst: entry.dst,
                    src_size: entry.size,
                    src_modified_unix: entry.modified_unix,
                    src_modified_iso: entry.modified_iso,
                });
            }
        }
        Ok(Self {
            kind: TransferKind::Extract,
            items,
            cursor: 0,
            policy: ConflictPolicy::Ask,
            cleanup_dirs: Vec::new(),
            processed: 0,
            overwritten: 0,
            skipped: 0,
            bytes: 0,
        })
    }

    pub fn kind(&self) -> TransferKind {
        self.kind
    }

    pub fn step(&mut self) -> TransferStep {
        while self.cursor < self.items.len() {
            let item = self.items[self.cursor].clone();
            match item {
                TransferItem::CreateDir { dst } => {
                    if let Err(err) = fs::create_dir_all(&dst) {
                        return TransferStep::Error(err.to_string());
                    }
                    self.cursor += 1;
                }
                TransferItem::FsFile {
                    ref src,
                    ref dst,
                    src_size,
                    src_modified_unix,
                    ref src_modified_iso,
                    ..
                } => {
                    if dst.exists() {
                        match self.policy {
                            ConflictPolicy::Ask => {
                                return TransferStep::Conflict(build_conflict(
                                    src.display().to_string(),
                                    dst,
                                    src_size,
                                    src_modified_iso.clone(),
                                ));
                            }
                            ConflictPolicy::SkipAll => {
                                self.skipped += 1;
                                self.cursor += 1;
                                continue;
                            }
                            ConflictPolicy::OverwriteOlder => {
                                if !is_source_newer(src_modified_unix, dst) {
                                    self.skipped += 1;
                                    self.cursor += 1;
                                    continue;
                                }
                            }
                            ConflictPolicy::OverwriteAll => {}
                        }
                        if let Err(err) = self.execute_item(&item, true) {
                            return TransferStep::Error(err.to_string());
                        }
                        self.overwritten += 1;
                        self.cursor += 1;
                    } else {
                        if let Err(err) = self.execute_item(&item, false) {
                            return TransferStep::Error(err.to_string());
                        }
                        self.cursor += 1;
                    }
                }
                TransferItem::ArchiveFile {
                    ref archive_path,
                    ref internal_path,
                    ref dst,
                    src_size,
                    src_modified_unix,
                    ref src_modified_iso,
                } => {
                    if dst.exists() {
                        match self.policy {
                            ConflictPolicy::Ask => {
                                return TransferStep::Conflict(build_conflict(
                                    format_archive_path(archive_path, internal_path),
                                    dst,
                                    src_size,
                                    src_modified_iso.clone(),
                                ));
                            }
                            ConflictPolicy::SkipAll => {
                                self.skipped += 1;
                                self.cursor += 1;
                                continue;
                            }
                            ConflictPolicy::OverwriteOlder => {
                                if !is_source_newer(src_modified_unix, dst) {
                                    self.skipped += 1;
                                    self.cursor += 1;
                                    continue;
                                }
                            }
                            ConflictPolicy::OverwriteAll => {}
                        }
                        if let Err(err) = self.execute_item(&item, true) {
                            return TransferStep::Error(err.to_string());
                        }
                        self.overwritten += 1;
                        self.cursor += 1;
                    } else {
                        if let Err(err) = self.execute_item(&item, false) {
                            return TransferStep::Error(err.to_string());
                        }
                        self.cursor += 1;
                    }
                }
            }
        }

        self.cleanup_empty_source_dirs();
        TransferStep::Finished(self.summary(false))
    }

    pub fn resolve_conflict(&mut self, resolution: ConflictResolution) -> TransferStep {
        if self.cursor >= self.items.len() {
            return TransferStep::Finished(self.summary(false));
        }
        match resolution {
            ConflictResolution::Cancel => {
                self.cleanup_empty_source_dirs();
                return TransferStep::Finished(self.summary(true));
            }
            ConflictResolution::Skip => {
                self.skipped += 1;
                self.cursor += 1;
            }
            ConflictResolution::SkipAll => {
                self.policy = ConflictPolicy::SkipAll;
                self.skipped += 1;
                self.cursor += 1;
            }
            ConflictResolution::Overwrite => {
                let item = self.items[self.cursor].clone();
                if let Err(err) = self.execute_item(&item, true) {
                    return TransferStep::Error(err.to_string());
                }
                self.overwritten += 1;
                self.cursor += 1;
            }
            ConflictResolution::OverwriteAll => {
                self.policy = ConflictPolicy::OverwriteAll;
                let item = self.items[self.cursor].clone();
                if let Err(err) = self.execute_item(&item, true) {
                    return TransferStep::Error(err.to_string());
                }
                self.overwritten += 1;
                self.cursor += 1;
            }
            ConflictResolution::OverwriteOlder => {
                self.policy = ConflictPolicy::OverwriteOlder;
                // Re-evaluate current item under OverwriteOlder policy in step()
            }
        }
        self.step()
    }

    fn execute_item(&mut self, item: &TransferItem, overwrite: bool) -> CoreResult<()> {
        match item {
            TransferItem::CreateDir { dst } => {
                fs::create_dir_all(dst)?;
            }
            TransferItem::FsFile {
                src, dst, is_move, ..
            } => {
                if let Some(parent) = dst.parent() {
                    fs::create_dir_all(parent)?;
                }
                if overwrite {
                    prepare_overwrite_target(dst)?;
                }
                if *is_move {
                    match fs::rename(src, dst) {
                        Ok(()) => {
                            if let Ok(m) = fs::metadata(dst) {
                                self.bytes += m.len();
                            }
                        }
                        Err(_) => {
                            let copied = fs::copy(src, dst)?;
                            fs::remove_file(src)?;
                            self.bytes += copied;
                        }
                    }
                } else {
                    let copied = fs::copy(src, dst)?;
                    self.bytes += copied;
                }
                self.processed += 1;
            }
            TransferItem::ArchiveFile {
                archive_path,
                internal_path,
                dst,
                ..
            } => {
                let written = extract_single_archive_entry(archive_path, internal_path, dst)?;
                self.bytes += written;
                self.processed += 1;
            }
        }
        Ok(())
    }

    fn cleanup_empty_source_dirs(&self) {
        for dir in &self.cleanup_dirs {
            // fs::remove_dir only removes empty directories, so any directory
            // that still contains skipped files is safely preserved.
            let _ = fs::remove_dir(dir);
        }
    }

    fn summary(&self, cancelled: bool) -> TransferSummary {
        TransferSummary {
            kind: self.kind,
            processed: self.processed,
            overwritten: self.overwritten,
            skipped: self.skipped,
            bytes: self.bytes,
            cancelled,
        }
    }
}

fn build_conflict(
    source_label: String,
    dst: &Path,
    src_size: u64,
    src_modified_iso: Option<String>,
) -> FileConflict {
    let (dst_size, dst_modified_iso) = match fs::symlink_metadata(dst) {
        Ok(meta) => {
            let (_, iso) = metadata_timestamp(&meta);
            (meta.len(), iso)
        }
        Err(_) => (0, None),
    };
    FileConflict {
        source_label,
        dest_path: dst.to_path_buf(),
        src_size,
        src_modified_iso,
        dst_size,
        dst_modified_iso,
    }
}

fn is_source_newer(src_modified_unix: Option<i64>, dst: &Path) -> bool {
    let Some(src_ts) = src_modified_unix else {
        return false;
    };
    let Ok(meta) = fs::metadata(dst) else {
        return true;
    };
    let (dst_ts_opt, _) = metadata_timestamp(&meta);
    let Some(dst_ts) = dst_ts_opt else {
        return false;
    };
    src_ts > dst_ts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{PackFormat, create_archive};
    use std::time::SystemTime;

    fn make_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("filerift_transfer_{tag}_{nanos}"));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn zip_extract_overwrite_and_skip_work_per_file() {
        let root = make_temp_dir("zip_conflict");
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir_all(&src_dir).expect("src");
        fs::create_dir_all(&dst_dir).expect("dst");

        fs::write(src_dir.join("a.txt"), b"NEW_A").expect("a");
        fs::write(src_dir.join("b.txt"), b"NEW_B").expect("b");
        fs::write(src_dir.join("c.txt"), b"NEW_C").expect("c");

        let zip_path = root.join("pack.zip");
        create_archive(
            &[
                src_dir.join("a.txt"),
                src_dir.join("b.txt"),
                src_dir.join("c.txt"),
            ],
            &zip_path,
            PackFormat::Zip,
        )
        .expect("create zip");

        // Pre-populate destination with older content
        fs::write(dst_dir.join("a.txt"), b"OLD_A").expect("old a");
        fs::write(dst_dir.join("b.txt"), b"OLD_B").expect("old b");

        let mut job = TransferJob::plan_extract(&zip_path, &[], &dst_dir).expect("plan");
        // First conflict: a.txt -> Overwrite
        match job.step() {
            TransferStep::Conflict(c) => {
                assert_eq!(c.dest_path.file_name().unwrap(), "a.txt");
            }
            other => panic!("expected conflict on a.txt, got {other:?}"),
        }
        // Resolve a.txt with Overwrite -> should hit b.txt conflict next
        match job.resolve_conflict(ConflictResolution::Overwrite) {
            TransferStep::Conflict(c) => {
                assert_eq!(c.dest_path.file_name().unwrap(), "b.txt");
            }
            other => panic!("expected conflict on b.txt, got {other:?}"),
        }
        // Resolve b.txt with Skip -> should copy c.txt and finish
        match job.resolve_conflict(ConflictResolution::Skip) {
            TransferStep::Finished(summary) => {
                assert!(!summary.cancelled);
                assert_eq!(summary.processed, 2); // a.txt overwritten + c.txt new
                assert_eq!(summary.overwritten, 1);
                assert_eq!(summary.skipped, 1);
            }
            other => panic!("expected finished, got {other:?}"),
        }

        assert_eq!(fs::read(dst_dir.join("a.txt")).unwrap(), b"NEW_A");
        assert_eq!(fs::read(dst_dir.join("b.txt")).unwrap(), b"OLD_B");
        assert_eq!(fs::read(dst_dir.join("c.txt")).unwrap(), b"NEW_C");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_overwrite_all_and_skip_all_and_cancel() {
        let root = make_temp_dir("copy_policies");
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir_all(&src_dir).expect("src");
        fs::create_dir_all(&dst_dir).expect("dst");

        fs::write(src_dir.join("one.txt"), b"NEW_1").expect("1");
        fs::write(src_dir.join("two.txt"), b"NEW_2").expect("2");
        fs::write(dst_dir.join("one.txt"), b"OLD_1").expect("old 1");
        fs::write(dst_dir.join("two.txt"), b"OLD_2").expect("old 2");

        // SkipAll leaves both untouched
        let mut job = TransferJob::plan_copy(
            &[src_dir.join("one.txt"), src_dir.join("two.txt")],
            &dst_dir,
        )
        .expect("plan");
        assert!(matches!(job.step(), TransferStep::Conflict(_)));
        match job.resolve_conflict(ConflictResolution::SkipAll) {
            TransferStep::Finished(s) => {
                assert_eq!(s.skipped, 2);
                assert_eq!(s.processed, 0);
            }
            other => panic!("expected finished, got {other:?}"),
        }
        assert_eq!(fs::read(dst_dir.join("one.txt")).unwrap(), b"OLD_1");
        assert_eq!(fs::read(dst_dir.join("two.txt")).unwrap(), b"OLD_2");

        // OverwriteAll replaces both
        let mut job2 = TransferJob::plan_copy(
            &[src_dir.join("one.txt"), src_dir.join("two.txt")],
            &dst_dir,
        )
        .expect("plan 2");
        assert!(matches!(job2.step(), TransferStep::Conflict(_)));
        match job2.resolve_conflict(ConflictResolution::OverwriteAll) {
            TransferStep::Finished(s) => {
                assert_eq!(s.overwritten, 2);
                assert_eq!(s.processed, 2);
                assert_eq!(s.skipped, 0);
            }
            other => panic!("expected finished, got {other:?}"),
        }
        assert_eq!(fs::read(dst_dir.join("one.txt")).unwrap(), b"NEW_1");
        assert_eq!(fs::read(dst_dir.join("two.txt")).unwrap(), b"NEW_2");

        // Cancel stops immediately
        let mut job3 = TransferJob::plan_copy(
            &[src_dir.join("one.txt"), src_dir.join("two.txt")],
            &dst_dir,
        )
        .expect("plan 3");
        assert!(matches!(job3.step(), TransferStep::Conflict(_)));
        match job3.resolve_conflict(ConflictResolution::Cancel) {
            TransferStep::Finished(s) => {
                assert!(s.cancelled);
                assert_eq!(s.processed, 0);
            }
            other => panic!("expected cancelled finish, got {other:?}"),
        }

        let _ = fs::remove_dir_all(&root);
    }
}
