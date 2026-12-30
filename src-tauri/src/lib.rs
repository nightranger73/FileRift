use std::path::PathBuf;

use filerift_core::{DirectoryListing, SortField, SortOrder, default_start_dir, list_directory};

#[tauri::command]
fn get_start_dir() -> String {
    default_start_dir().to_string_lossy().into_owned()
}

#[tauri::command]
fn list_dir(
    path: String,
    show_hidden: Option<bool>,
    sort_field: Option<SortField>,
    sort_order: Option<SortOrder>,
) -> Result<DirectoryListing, String> {
    let target = PathBuf::from(&path);
    list_directory(
        &target,
        show_hidden.unwrap_or(false),
        sort_field.unwrap_or_default(),
        sort_order.unwrap_or_default(),
    )
    .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![get_start_dir, list_dir])
        .run(tauri::generate_context!())
        .expect("error while running FileRift");
}
