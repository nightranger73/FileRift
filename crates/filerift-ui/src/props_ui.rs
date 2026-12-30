use std::path::Path;

use egui::{Context, Key, RichText};
use filerift_core::{
    DirSizeSummary, FileChecksums, FileProperties, calculate_dir_size, compute_file_checksums,
    inspect_path, set_posix_mode,
};

use crate::icons::format_bytes;

pub enum PropsAction {
    None,
    PermissionsChanged,
}

#[derive(Default)]
pub struct PropertiesUiState {
    pub open: bool,
    pub props: Option<FileProperties>,
    pub edit_mode: u32,
    pub dir_size: Option<DirSizeSummary>,
    pub checksums: Option<FileChecksums>,
    pub status_msg: Option<String>,
}

impl PropertiesUiState {
    pub fn open_for(&mut self, path: &Path) -> Result<(), String> {
        let props = inspect_path(path).map_err(|e| e.to_string())?;
        self.edit_mode = props.mode;
        self.props = Some(props);
        self.dir_size = None;
        self.checksums = None;
        self.status_msg = None;
        self.open = true;
        Ok(())
    }

    pub fn render_window(&mut self, ctx: &Context) -> PropsAction {
        if !self.open {
            return PropsAction::None;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.open = false;
            return PropsAction::None;
        }

        let Some(props) = self.props.clone() else {
            self.open = false;
            return PropsAction::None;
        };

        let mut action = PropsAction::None;
        let mut open = self.open;

        egui::Window::new(format!("Properties — {}", props.name))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([480.0, 400.0])
            .show(ctx, |ui| {
                egui::Grid::new("props_info_grid")
                    .num_columns(2)
                    .spacing([12.0, 5.0])
                    .show(ui, |ui| {
                        ui.strong("Path:");
                        ui.monospace(props.path.to_string_lossy().as_ref());
                        ui.end_row();

                        ui.strong("Type:");
                        ui.label(format!("{:?}", props.kind));
                        ui.end_row();

                        if let Some(target) = &props.symlink_target {
                            ui.strong("Symlink target:");
                            ui.monospace(target);
                            ui.end_row();
                        }

                        ui.strong("Size:");
                        if props.is_dir {
                            ui.horizontal(|ui| {
                                if let Some(ds) = self.dir_size {
                                    ui.monospace(format!(
                                        "{} ({} files, {} dirs)",
                                        format_bytes(ds.bytes),
                                        ds.files,
                                        ds.dirs
                                    ));
                                } else if ui.small_button("Calculate Folder Size").clicked() {
                                    match calculate_dir_size(&props.path) {
                                        Ok(ds) => self.dir_size = Some(ds),
                                        Err(e) => self.status_msg = Some(e.to_string()),
                                    }
                                }
                            });
                        } else {
                            ui.monospace(format!(
                                "{} ({} bytes)",
                                format_bytes(props.size),
                                props.size
                            ));
                        }
                        ui.end_row();

                        if let Some(m) = &props.modified_iso {
                            ui.strong("Modified:");
                            ui.monospace(m);
                            ui.end_row();
                        }
                        if let Some(c) = &props.created_iso {
                            ui.strong("Created:");
                            ui.monospace(c);
                            ui.end_row();
                        }
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    ui.strong("Permissions (POSIX chmod)");
                    ui.monospace(format!("0{:03o}", self.edit_mode & 0o777));
                });

                egui::Grid::new("props_chmod_grid")
                    .num_columns(4)
                    .spacing([18.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("");
                        ui.strong("Read (r)");
                        ui.strong("Write (w)");
                        ui.strong("Exec (x)");
                        ui.end_row();

                        for (row_label, r_bit, w_bit, x_bit) in [
                            ("Owner", 0o400u32, 0o200u32, 0o100u32),
                            ("Group", 0o040u32, 0o020u32, 0o010u32),
                            ("Other", 0o004u32, 0o002u32, 0o001u32),
                        ] {
                            ui.label(row_label);
                            for bit in [r_bit, w_bit, x_bit] {
                                let mut on = (self.edit_mode & bit) != 0;
                                if ui.checkbox(&mut on, "").changed() {
                                    if on {
                                        self.edit_mode |= bit;
                                    } else {
                                        self.edit_mode &= !bit;
                                    }
                                }
                            }
                            ui.end_row();
                        }
                    });

                if ui.small_button("Apply Permissions").clicked() {
                    match set_posix_mode(&props.path, self.edit_mode) {
                        Ok(()) => {
                            self.status_msg = Some(format!(
                                "Permissions updated to 0{:03o}",
                                self.edit_mode & 0o777
                            ));
                            action = PropsAction::PermissionsChanged;
                        }
                        Err(e) => self.status_msg = Some(format!("chmod failed: {e}")),
                    }
                }

                if !props.is_dir {
                    ui.separator();
                    ui.strong("Checksums (SHA-256 & MD5)");
                    if let Some(hashes) = &self.checksums {
                        ui.horizontal(|ui| {
                            ui.label("SHA-256:");
                            if ui.small_button("Copy").clicked() {
                                ctx.copy_text(hashes.sha256.clone());
                                self.status_msg = Some("SHA-256 copied to clipboard.".to_string());
                            }
                        });
                        ui.add(
                            egui::Label::new(RichText::new(&hashes.sha256).monospace().small())
                                .selectable(true),
                        );

                        ui.horizontal(|ui| {
                            ui.label("MD5:");
                            if ui.small_button("Copy").clicked() {
                                ctx.copy_text(hashes.md5.clone());
                                self.status_msg = Some("MD5 copied to clipboard.".to_string());
                            }
                        });
                        ui.add(
                            egui::Label::new(RichText::new(&hashes.md5).monospace().small())
                                .selectable(true),
                        );
                    } else if ui.small_button("Compute SHA-256 & MD5").clicked() {
                        match compute_file_checksums(&props.path) {
                            Ok(h) => self.checksums = Some(h),
                            Err(e) => self.status_msg = Some(format!("Checksum failed: {e}")),
                        }
                    }
                }

                if let Some(msg) = &self.status_msg {
                    ui.separator();
                    ui.small(RichText::new(msg).strong());
                }
            });

        if !open {
            self.open = false;
        }
        action
    }
}
