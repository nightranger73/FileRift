pub mod archive;
pub mod detect;
pub mod error;
pub mod fs;
pub mod inspect;
pub mod media;
pub mod model;
pub mod mounts;
pub mod office;
pub mod ops;
pub mod preview;
pub mod search;
pub mod tools;
pub mod transfer;

pub use archive::{
    ArchiveFormat, PackFormat, create_archive, detect_archive_format, extract_archive_entries,
    format_archive_path, is_supported_archive, list_archive_directory, read_archive_entry_bytes,
    split_archive_path,
};
pub use detect::detect_file_kind;
pub use error::{CoreError, CoreResult};
pub use fs::{default_start_dir, list_directory};
pub use inspect::{
    DirSizeSummary, FileChecksums, FileProperties, ShellOutput, calculate_dir_size,
    compute_file_checksums, inspect_path, open_terminal_in, run_shell_command, set_posix_mode,
};
pub use media::{PdfPreview, VideoPreview, load_pdf_preview, load_video_preview};
pub use model::{DirectoryListing, FileEntry, FileKind, SortField, SortOrder};
pub use mounts::{MountPoint, list_mounts};
pub use office::SheetData;
pub use ops::{
    OpSummary, copy_entries, create_directory, create_file, delete_entries, move_entries,
    open_with_system, rename_entry, trash_entries,
};
pub use preview::{DocBlock, DocSpan, ImagePreview, PreviewContent, PreviewData, load_preview};
pub use search::{SearchHit, SearchQuery, glob_match, run_search};
pub use tools::{
    CaseTransform, MultiRenameConfig, RenamePreviewRow, apply_multi_rename, compare_directories,
    preview_multi_rename,
};
pub use transfer::{
    ConflictPolicy, ConflictResolution, FileConflict, TransferJob, TransferKind, TransferStep,
    TransferSummary,
};
