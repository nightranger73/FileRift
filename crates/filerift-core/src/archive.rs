use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use bzip2::read::BzDecoder;
use chrono::{DateTime, Utc};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use xz2::read::XzDecoder;
use zip::write::SimpleFileOptions;

use crate::detect::detect_from_bytes_and_ext;
use crate::error::{CoreError, CoreResult};
use crate::model::{DirectoryListing, FileEntry, FileKind, SortField, SortOrder};
use crate::ops::OpSummary;

pub const ARCHIVE_SEP: &str = "::";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
    SevenZ,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackFormat {
    Zip,
    TarGz,
}

impl PackFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::TarGz => "tar.gz",
        }
    }
}

#[derive(Debug, Clone)]
struct RawEntry {
    path: String,
    is_dir: bool,
    size: u64,
    modified_iso: Option<String>,
}

pub fn detect_archive_format(path: &Path) -> Option<ArchiveFormat> {
    let lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_ascii_lowercase())?;

    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        return Some(ArchiveFormat::TarGz);
    }
    if lower.ends_with(".tar.bz2") || lower.ends_with(".tbz2") || lower.ends_with(".tbz") {
        return Some(ArchiveFormat::TarBz2);
    }
    if lower.ends_with(".tar.xz") || lower.ends_with(".txz") {
        return Some(ArchiveFormat::TarXz);
    }
    if lower.ends_with(".tar.zst") || lower.ends_with(".tzst") {
        return Some(ArchiveFormat::TarZst);
    }
    if lower.ends_with(".tar") {
        return Some(ArchiveFormat::Tar);
    }
    if lower.ends_with(".zip") {
        return Some(ArchiveFormat::Zip);
    }
    if lower.ends_with(".7z") {
        return Some(ArchiveFormat::SevenZ);
    }
    None
}

pub fn is_supported_archive(path: &Path) -> bool {
    path.is_file() && detect_archive_format(path).is_some()
}

pub fn split_archive_path(raw: &str) -> Option<(PathBuf, String)> {
    let (archive_part, inner_part) = raw.split_once(ARCHIVE_SEP)?;
    let archive_path = PathBuf::from(archive_part);
    if detect_archive_format(&archive_path).is_some() {
        Some((archive_path, normalize_internal_path(inner_part)))
    } else {
        None
    }
}

pub fn format_archive_path(archive_path: &Path, internal_dir: &str) -> String {
    let norm = normalize_internal_path(internal_dir);
    format!("{}{}{}", archive_path.display(), ARCHIVE_SEP, norm)
}

fn normalize_internal_path(raw: &str) -> String {
    raw.replace('\\', "/")
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect::<Vec<_>>()
        .join("/")
}

fn sanitize_relative_path(raw: &str) -> Option<PathBuf> {
    let norm = normalize_internal_path(raw);
    if norm.is_empty() {
        return None;
    }
    let mut out = PathBuf::new();
    for comp in Path::new(&norm).components() {
        match comp {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn read_all_raw_entries(archive_path: &Path) -> CoreResult<Vec<RawEntry>> {
    let format = detect_archive_format(archive_path).ok_or_else(|| {
        CoreError::Archive(format!("Unsupported archive: {}", archive_path.display()))
    })?;

    match format {
        ArchiveFormat::Zip => read_zip_entries(archive_path),
        ArchiveFormat::Tar => {
            let file = File::open(archive_path)?;
            read_tar_entries(file)
        }
        ArchiveFormat::TarGz => {
            let file = File::open(archive_path)?;
            read_tar_entries(GzDecoder::new(file))
        }
        ArchiveFormat::TarBz2 => {
            let file = File::open(archive_path)?;
            read_tar_entries(BzDecoder::new(file))
        }
        ArchiveFormat::TarXz => {
            let file = File::open(archive_path)?;
            read_tar_entries(XzDecoder::new(file))
        }
        ArchiveFormat::TarZst => {
            let file = File::open(archive_path)?;
            let decoder = zstd::stream::read::Decoder::new(file)
                .map_err(|e| CoreError::Archive(e.to_string()))?;
            read_tar_entries(decoder)
        }
        ArchiveFormat::SevenZ => read_7z_entries(archive_path),
    }
}

fn read_zip_entries(archive_path: &Path) -> CoreResult<Vec<RawEntry>> {
    let file = File::open(archive_path)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| CoreError::Archive(e.to_string()))?;
    let mut out = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let entry = zip
            .by_index(i)
            .map_err(|e| CoreError::Archive(e.to_string()))?;
        let raw_name = entry.name().to_string();
        let is_dir = entry.is_dir() || raw_name.ends_with('/');
        let norm = normalize_internal_path(&raw_name);
        if norm.is_empty() {
            continue;
        }
        let modified_iso = entry.last_modified().map(|dt| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                dt.year(),
                dt.month(),
                dt.day(),
                dt.hour(),
                dt.minute()
            )
        });
        out.push(RawEntry {
            path: norm,
            is_dir,
            size: entry.size(),
            modified_iso,
        });
    }
    Ok(out)
}

fn read_tar_entries<R: Read>(reader: R) -> CoreResult<Vec<RawEntry>> {
    let mut archive = tar::Archive::new(reader);
    let mut out = Vec::new();
    for entry in archive
        .entries()
        .map_err(|e| CoreError::Archive(e.to_string()))?
    {
        let entry = entry.map_err(|e| CoreError::Archive(e.to_string()))?;
        let path_cow = entry
            .path()
            .map_err(|e| CoreError::Archive(e.to_string()))?;
        let norm = normalize_internal_path(&path_cow.to_string_lossy());
        if norm.is_empty() {
            continue;
        }
        let is_dir = entry.header().entry_type().is_dir();
        let size = entry.header().size().unwrap_or(0);
        let modified_iso = entry
            .header()
            .mtime()
            .ok()
            .and_then(|secs| DateTime::<Utc>::from_timestamp(secs as i64, 0))
            .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string());
        out.push(RawEntry {
            path: norm,
            is_dir,
            size,
            modified_iso,
        });
    }
    Ok(out)
}

fn read_7z_entries(archive_path: &Path) -> CoreResult<Vec<RawEntry>> {
    let file = File::open(archive_path)?;
    let len = file.metadata()?.len();
    let reader = sevenz_rust::SevenZReader::new(file, len, sevenz_rust::Password::empty())
        .map_err(|e| CoreError::Archive(e.to_string()))?;
    let mut out = Vec::new();
    for entry in &reader.archive().files {
        let norm = normalize_internal_path(entry.name());
        if norm.is_empty() {
            continue;
        }
        out.push(RawEntry {
            path: norm,
            is_dir: entry.is_directory(),
            size: entry.size(),
            modified_iso: None,
        });
    }
    Ok(out)
}

pub fn list_archive_directory(
    archive_path: &Path,
    internal_dir: &str,
    sort_field: SortField,
    sort_order: SortOrder,
) -> CoreResult<DirectoryListing> {
    if !archive_path.is_file() {
        return Err(CoreError::NotFound(archive_path.display().to_string()));
    }

    let norm_dir = normalize_internal_path(internal_dir);
    let prefix = if norm_dir.is_empty() {
        String::new()
    } else {
        format!("{norm_dir}/")
    };

    let raw_entries = read_all_raw_entries(archive_path)?;
    let mut direct_children: BTreeMap<String, FileEntry> = BTreeMap::new();

    for raw in raw_entries {
        if !raw.path.starts_with(&prefix) {
            continue;
        }
        let rest = &raw.path[prefix.len()..];
        if rest.is_empty() {
            continue;
        }

        if let Some((dir_name, _)) = rest.split_once('/') {
            let child_internal = if prefix.is_empty() {
                dir_name.to_string()
            } else {
                format!("{prefix}{dir_name}")
            };
            direct_children
                .entry(dir_name.to_string())
                .or_insert_with(|| FileEntry {
                    name: dir_name.to_string(),
                    path: format_archive_path(archive_path, &child_internal),
                    is_dir: true,
                    is_parent: false,
                    is_symlink: false,
                    is_hidden: dir_name.starts_with('.'),
                    size: 0,
                    modified_iso: None,
                    extension: None,
                    kind: FileKind::Directory,
                });
        } else {
            let child_internal = raw.path.clone();
            let extension = if raw.is_dir {
                None
            } else {
                Path::new(rest)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
            };
            let kind = if raw.is_dir {
                FileKind::Directory
            } else {
                detect_from_bytes_and_ext(&[], extension.as_deref())
            };

            direct_children.insert(
                rest.to_string(),
                FileEntry {
                    name: rest.to_string(),
                    path: format_archive_path(archive_path, &child_internal),
                    is_dir: raw.is_dir,
                    is_parent: false,
                    is_symlink: false,
                    is_hidden: rest.starts_with('.'),
                    size: if raw.is_dir { 0 } else { raw.size },
                    modified_iso: raw.modified_iso,
                    extension,
                    kind,
                },
            );
        }
    }

    let mut items: Vec<FileEntry> = direct_children.into_values().collect();
    let mut total_dirs = 0usize;
    let mut total_files = 0usize;
    let mut total_bytes = 0u64;
    for item in &items {
        if item.is_dir {
            total_dirs += 1;
        } else {
            total_files += 1;
            total_bytes += item.size;
        }
    }

    items.sort_by(|a, b| {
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

    let parent_path = if norm_dir.is_empty() {
        archive_path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "/".to_string())
    } else if let Some((parent_inner, _)) = norm_dir.rsplit_once('/') {
        format_archive_path(archive_path, parent_inner)
    } else {
        format_archive_path(archive_path, "")
    };

    let mut entries = Vec::with_capacity(items.len() + 1);
    entries.push(FileEntry {
        name: "..".to_string(),
        path: parent_path.clone(),
        is_dir: true,
        is_parent: true,
        is_symlink: false,
        is_hidden: false,
        size: 0,
        modified_iso: None,
        extension: None,
        kind: FileKind::Directory,
    });
    entries.extend(items);

    Ok(DirectoryListing {
        path: format_archive_path(archive_path, &norm_dir),
        parent: Some(parent_path),
        entries,
        total_dirs,
        total_files,
        total_bytes,
    })
}

fn matches_selection(entry_norm: &str, selected: &[String]) -> Option<String> {
    if selected.is_empty() {
        return Some(entry_norm.to_string());
    }
    for sel in selected {
        if entry_norm == sel {
            let file_name = sel.rsplit('/').next().unwrap_or(sel);
            return Some(file_name.to_string());
        }
        let dir_prefix = format!("{sel}/");
        if let Some(sub) = entry_norm.strip_prefix(&dir_prefix) {
            let base = sel.rsplit('/').next().unwrap_or(sel);
            return Some(format!("{base}/{sub}"));
        }
    }
    None
}

pub fn extract_archive_entries(
    archive_path: &Path,
    internal_paths: &[String],
    dest_dir: &Path,
    overwrite: bool,
) -> CoreResult<OpSummary> {
    if !dest_dir.is_dir() {
        return Err(CoreError::NotADirectory(dest_dir.display().to_string()));
    }
    let format = detect_archive_format(archive_path).ok_or_else(|| {
        CoreError::Archive(format!("Unsupported archive: {}", archive_path.display()))
    })?;

    let selected: Vec<String> = internal_paths
        .iter()
        .map(|s| normalize_internal_path(s))
        .filter(|s| !s.is_empty())
        .collect();

    match format {
        ArchiveFormat::Zip => extract_zip(archive_path, &selected, dest_dir, overwrite),
        ArchiveFormat::Tar => {
            extract_tar(File::open(archive_path)?, &selected, dest_dir, overwrite)
        }
        ArchiveFormat::TarGz => extract_tar(
            GzDecoder::new(File::open(archive_path)?),
            &selected,
            dest_dir,
            overwrite,
        ),
        ArchiveFormat::TarBz2 => extract_tar(
            BzDecoder::new(File::open(archive_path)?),
            &selected,
            dest_dir,
            overwrite,
        ),
        ArchiveFormat::TarXz => extract_tar(
            XzDecoder::new(File::open(archive_path)?),
            &selected,
            dest_dir,
            overwrite,
        ),
        ArchiveFormat::TarZst => {
            let decoder = zstd::stream::read::Decoder::new(File::open(archive_path)?)
                .map_err(|e| CoreError::Archive(e.to_string()))?;
            extract_tar(decoder, &selected, dest_dir, overwrite)
        }
        ArchiveFormat::SevenZ => extract_7z(archive_path, &selected, dest_dir, overwrite),
    }
}

fn extract_zip(
    archive_path: &Path,
    selected: &[String],
    dest_dir: &Path,
    overwrite: bool,
) -> CoreResult<OpSummary> {
    let mut zip = zip::ZipArchive::new(File::open(archive_path)?)
        .map_err(|e| CoreError::Archive(e.to_string()))?;
    let mut processed = 0usize;
    let mut bytes = 0u64;

    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| CoreError::Archive(e.to_string()))?;
        let norm = normalize_internal_path(entry.name());
        let Some(rel_str) = matches_selection(&norm, selected) else {
            continue;
        };
        let Some(rel_path) = sanitize_relative_path(&rel_str) else {
            continue;
        };
        let target = dest_dir.join(rel_path);
        if entry.is_dir() || entry.name().ends_with('/') {
            fs::create_dir_all(&target)?;
        } else {
            if target.exists() && !overwrite {
                return Err(CoreError::AlreadyExists(target.display().to_string()));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target)?;
            bytes += io::copy(&mut entry, &mut out)?;
            processed += 1;
        }
    }

    Ok(OpSummary { processed, bytes })
}

fn extract_tar<R: Read>(
    reader: R,
    selected: &[String],
    dest_dir: &Path,
    overwrite: bool,
) -> CoreResult<OpSummary> {
    let mut archive = tar::Archive::new(reader);
    let mut processed = 0usize;
    let mut bytes = 0u64;

    for entry in archive
        .entries()
        .map_err(|e| CoreError::Archive(e.to_string()))?
    {
        let mut entry = entry.map_err(|e| CoreError::Archive(e.to_string()))?;
        let raw_path = entry
            .path()
            .map_err(|e| CoreError::Archive(e.to_string()))?
            .to_string_lossy()
            .into_owned();
        let norm = normalize_internal_path(&raw_path);
        let Some(rel_str) = matches_selection(&norm, selected) else {
            continue;
        };
        let Some(rel_path) = sanitize_relative_path(&rel_str) else {
            continue;
        };
        let target = dest_dir.join(rel_path);
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if target.exists() && !overwrite {
                return Err(CoreError::AlreadyExists(target.display().to_string()));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target)?;
            bytes += io::copy(&mut entry, &mut out)?;
            processed += 1;
        }
    }

    Ok(OpSummary { processed, bytes })
}

fn extract_7z(
    archive_path: &Path,
    selected: &[String],
    dest_dir: &Path,
    overwrite: bool,
) -> CoreResult<OpSummary> {
    let file = File::open(archive_path)?;
    let len = file.metadata()?.len();
    let mut reader = sevenz_rust::SevenZReader::new(file, len, sevenz_rust::Password::empty())
        .map_err(|e| CoreError::Archive(e.to_string()))?;

    let mut processed = 0usize;
    let mut bytes = 0u64;

    reader
        .for_each_entries(|entry, data| {
            let norm = normalize_internal_path(entry.name());
            let Some(rel_str) = matches_selection(&norm, selected) else {
                return Ok(true);
            };
            let Some(rel_path) = sanitize_relative_path(&rel_str) else {
                return Ok(true);
            };
            let target = dest_dir.join(rel_path);
            if entry.is_directory() {
                fs::create_dir_all(&target)?;
            } else {
                if target.exists() && !overwrite {
                    return Err(sevenz_rust::Error::Other(
                        format!("Target already exists: {}", target.display()).into(),
                    ));
                }
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out = File::create(&target)?;
                bytes += io::copy(data, &mut out)?;
                processed += 1;
            }
            Ok(true)
        })
        .map_err(|e| CoreError::Archive(e.to_string()))?;

    Ok(OpSummary { processed, bytes })
}

pub fn create_archive(
    sources: &[PathBuf],
    output_path: &Path,
    format: PackFormat,
) -> CoreResult<OpSummary> {
    if sources.is_empty() {
        return Err(CoreError::Archive("No source files selected.".to_string()));
    }
    if output_path.exists() {
        return Err(CoreError::AlreadyExists(output_path.display().to_string()));
    }

    match format {
        PackFormat::Zip => pack_zip(sources, output_path),
        PackFormat::TarGz => pack_tar_gz(sources, output_path),
    }
}

fn pack_zip(sources: &[PathBuf], output_path: &Path) -> CoreResult<OpSummary> {
    let file = File::create(output_path)?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut processed = 0usize;
    let mut bytes = 0u64;

    for src in sources {
        let base_name = src
            .file_name()
            .ok_or_else(|| CoreError::InvalidName(src.display().to_string()))?
            .to_string_lossy()
            .into_owned();
        append_zip_recursive(&mut zip, src, &base_name, opts, &mut processed, &mut bytes)?;
    }

    zip.finish()
        .map_err(|e| CoreError::Archive(e.to_string()))?;
    Ok(OpSummary { processed, bytes })
}

fn append_zip_recursive<W: Write + io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    src: &Path,
    rel: &str,
    opts: SimpleFileOptions,
    processed: &mut usize,
    bytes: &mut u64,
) -> CoreResult<()> {
    if src.is_dir() {
        let dir_name = format!("{rel}/");
        zip.add_directory(dir_name, opts)
            .map_err(|e| CoreError::Archive(e.to_string()))?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let child_name = entry.file_name().to_string_lossy().into_owned();
            let child_rel = format!("{rel}/{child_name}");
            append_zip_recursive(zip, &entry.path(), &child_rel, opts, processed, bytes)?;
        }
    } else {
        zip.start_file(rel, opts)
            .map_err(|e| CoreError::Archive(e.to_string()))?;
        let mut f = File::open(src)?;
        *bytes += io::copy(&mut f, zip)?;
        *processed += 1;
    }
    Ok(())
}

fn pack_tar_gz(sources: &[PathBuf], output_path: &Path) -> CoreResult<OpSummary> {
    let file = File::create(output_path)?;
    let enc = GzEncoder::new(file, Compression::default());
    let mut builder = tar::Builder::new(enc);
    let mut processed = 0usize;
    let mut bytes = 0u64;

    for src in sources {
        let base_name = src
            .file_name()
            .ok_or_else(|| CoreError::InvalidName(src.display().to_string()))?
            .to_string_lossy()
            .into_owned();
        append_tar_recursive(&mut builder, src, &base_name, &mut processed, &mut bytes)?;
    }

    let enc = builder
        .into_inner()
        .map_err(|e| CoreError::Archive(e.to_string()))?;
    enc.finish()
        .map_err(|e| CoreError::Archive(e.to_string()))?;
    Ok(OpSummary { processed, bytes })
}

fn append_tar_recursive<W: Write>(
    builder: &mut tar::Builder<W>,
    src: &Path,
    rel: &str,
    processed: &mut usize,
    bytes: &mut u64,
) -> CoreResult<()> {
    if src.is_dir() {
        builder
            .append_dir(rel, src)
            .map_err(|e| CoreError::Archive(e.to_string()))?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let child_name = entry.file_name().to_string_lossy().into_owned();
            let child_rel = format!("{rel}/{child_name}");
            append_tar_recursive(builder, &entry.path(), &child_rel, processed, bytes)?;
        }
    } else {
        builder
            .append_path_with_name(src, rel)
            .map_err(|e| CoreError::Archive(e.to_string()))?;
        *bytes += fs::metadata(src)?.len();
        *processed += 1;
    }
    Ok(())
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
        let dir = std::env::temp_dir().join(format!("filerift_archive_{tag}_{nanos}"));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn pack_browse_and_extract_zip_and_targz() {
        let root = make_temp_dir("roundtrip");
        let src = root.join("src");
        let nested = src.join("sub");
        fs::create_dir_all(&nested).expect("nested");
        fs::write(src.join("alpha.txt"), b"alpha content").expect("write alpha");
        fs::write(nested.join("beta.md"), b"# beta").expect("write beta");

        for (filename, fmt) in [
            ("bundle.zip", PackFormat::Zip),
            ("bundle.tar.gz", PackFormat::TarGz),
        ] {
            let archive_path = root.join(filename);
            let packed =
                create_archive(std::slice::from_ref(&src), &archive_path, fmt).expect("pack");
            assert_eq!(packed.processed, 2);
            assert!(is_supported_archive(&archive_path));

            let root_list =
                list_archive_directory(&archive_path, "", SortField::Name, SortOrder::Asc)
                    .expect("list root");
            assert_eq!(root_list.entries[0].name, "..");
            assert!(
                root_list
                    .entries
                    .iter()
                    .any(|e| e.name == "src" && e.is_dir)
            );

            let sub_list =
                list_archive_directory(&archive_path, "src/sub", SortField::Name, SortOrder::Asc)
                    .expect("list sub");
            assert!(
                sub_list
                    .entries
                    .iter()
                    .any(|e| e.name == "beta.md" && !e.is_dir)
            );

            let out_dir = root.join(format!("out_{filename}"));
            fs::create_dir_all(&out_dir).expect("out dir");
            let extracted =
                extract_archive_entries(&archive_path, &["src/sub".to_string()], &out_dir, false)
                    .expect("extract");
            assert_eq!(extracted.processed, 1);
            assert_eq!(
                fs::read_to_string(out_dir.join("sub/beta.md")).expect("read beta"),
                "# beta"
            );
        }

        let _ = fs::remove_dir_all(&root);
    }
}
