use std::path::PathBuf;

use filerift_core::{
    DirectoryListing, MountPoint, OpSummary, SortField, SortOrder, copy_entries, create_directory,
    default_start_dir, delete_entries, list_directory, list_mounts, move_entries, rename_entry,
};

#[tauri::command]
fn get_start_dir() -> String {
    default_start_dir().to_string_lossy().into_owned()
}

#[tauri::command]
fn get_mounts() -> Vec<MountPoint> {
    list_mounts()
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

#[tauri::command]
fn copy_items(
    sources: Vec<String>,
    dest_dir: String,
    overwrite: Option<bool>,
) -> Result<OpSummary, String> {
    let src_paths: Vec<PathBuf> = sources.into_iter().map(PathBuf::from).collect();
    copy_entries(
        &src_paths,
        &PathBuf::from(dest_dir),
        overwrite.unwrap_or(false),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn move_items(
    sources: Vec<String>,
    dest_dir: String,
    overwrite: Option<bool>,
) -> Result<OpSummary, String> {
    let src_paths: Vec<PathBuf> = sources.into_iter().map(PathBuf::from).collect();
    move_entries(
        &src_paths,
        &PathBuf::from(dest_dir),
        overwrite.unwrap_or(false),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn rename_item(source: String, new_name: String) -> Result<String, String> {
    rename_entry(&PathBuf::from(source), &new_name)
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_dir(parent: String, name: String) -> Result<String, String> {
    create_directory(&PathBuf::from(parent), &name)
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_items(paths: Vec<String>) -> Result<OpSummary, String> {
    let targets: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    delete_entries(&targets).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_start_dir,
            get_mounts,
            list_dir,
            copy_items,
            move_items,
            rename_item,
            create_dir,
            delete_items
        ])
        .run(tauri::generate_context!())
        .expect("error while running FileRift");
}
