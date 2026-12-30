pub mod detect;
pub mod error;
pub mod fs;
pub mod model;
pub mod mounts;
pub mod ops;

pub use detect::detect_file_kind;
pub use error::{CoreError, CoreResult};
pub use fs::{default_start_dir, list_directory};
pub use model::{DirectoryListing, FileEntry, FileKind, SortField, SortOrder};
pub use mounts::{MountPoint, list_mounts};
pub use ops::{
    OpSummary, copy_entries, create_directory, delete_entries, move_entries, rename_entry,
};
