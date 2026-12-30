use std::path::PathBuf;

use egui::{Context, Key, RichText, ScrollArea, vec2};
use filerift_core::{CaseTransform, MultiRenameConfig, apply_multi_rename, preview_multi_rename};

pub enum RenameUiAction {
    None,
    Renamed(usize),
    Error(String),
}

#[derive(Default)]
pub struct MultiRenameUiState {
    pub open: bool,
    pub sources: Vec<PathBuf>,
    pub config: MultiRenameConfig,
}

impl MultiRenameUiState {
    pub fn open_with(&mut self, sources: Vec<PathBuf>) {
        self.sources = sources;
        self.config = MultiRenameConfig::default();
        self.open = true;
    }

    pub fn render_window(&mut self, ctx: &Context) -> RenameUiAction {
        if !self.open {
            return RenameUiAction::None;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.open = false;
            return RenameUiAction::None;
        }

        let mut action = RenameUiAction::None;
        let mut open = self.open;
        let preview = preview_multi_rename(&self.sources, &self.config);
        let has_conflicts = preview.iter().any(|r| r.conflict);
        let changed_count = preview.iter().filter(|r| r.old_name != r.new_name).count();

        let screen = ctx.screen_rect().size();
        let win_size = vec2((screen.x * 0.78).max(580.0), (screen.y * 0.74).max(420.0));

        egui::Window::new(format!(
            "Multi-Rename Tool (Ctrl+M) — {} item(s)",
            self.sources.len()
        ))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .default_size(win_size)
        .show(ctx, |ui| {
            egui::Grid::new("multi_rename_grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label("File name mask:");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.config.name_mask)
                                .desired_width(220.0)
                                .font(egui::TextStyle::Monospace),
                        );
                        if ui
                            .small_button("[N]")
                            .on_hover_text("Original name")
                            .clicked()
                        {
                            self.config.name_mask.push_str("[N]");
                        }
                        if ui.small_button("[C]").on_hover_text("Counter").clicked() {
                            self.config.name_mask.push_str("[C]");
                        }
                        if ui.small_button("[E]").on_hover_text("Extension").clicked() {
                            self.config.name_mask.push_str("[E]");
                        }
                    });
                    ui.end_row();

                    ui.label("Extension mask:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.config.ext_mask)
                            .desired_width(140.0)
                            .font(egui::TextStyle::Monospace),
                    );
                    ui.end_row();

                    ui.label("Search & Replace:");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.config.find)
                                .desired_width(140.0)
                                .hint_text("find")
                                .font(egui::TextStyle::Monospace),
                        );
                        ui.label("→");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.config.replace)
                                .desired_width(140.0)
                                .hint_text("replace")
                                .font(egui::TextStyle::Monospace),
                        );
                        ui.checkbox(&mut self.config.case_sensitive, "Aa");
                    });
                    ui.end_row();

                    ui.label("Case:");
                    ui.horizontal(|ui| {
                        ui.radio_value(
                            &mut self.config.case_transform,
                            CaseTransform::Unchanged,
                            "Unchanged",
                        );
                        ui.radio_value(
                            &mut self.config.case_transform,
                            CaseTransform::Lowercase,
                            "lowercase",
                        );
                        ui.radio_value(
                            &mut self.config.case_transform,
                            CaseTransform::Uppercase,
                            "UPPERCASE",
                        );
                        ui.radio_value(
                            &mut self.config.case_transform,
                            CaseTransform::TitleCase,
                            "Title Case",
                        );
                    });
                    ui.end_row();

                    ui.label("Counter [C]:");
                    ui.horizontal(|ui| {
                        ui.label("Start:");
                        ui.add(
                            egui::DragValue::new(&mut self.config.counter_start).range(0..=99999),
                        );
                        ui.label("Step:");
                        ui.add(egui::DragValue::new(&mut self.config.counter_step).range(1..=100));
                        ui.label("Digits:");
                        ui.add(egui::DragValue::new(&mut self.config.counter_digits).range(1..=8));
                    });
                    ui.end_row();
                });

            ui.separator();
            ui.strong("Live Preview (Old Name → New Name)");

            let footer_h = 34.0;
            let list_h = (ui.available_height() - footer_h).max(120.0);
            ScrollArea::vertical()
                .id_salt("multi_rename_preview")
                .max_height(list_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("multi_rename_table")
                        .num_columns(3)
                        .striped(true)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong("Old Name");
                            ui.strong("→");
                            ui.strong("New Name");
                            ui.end_row();

                            for row in &preview {
                                ui.monospace(&row.old_name);
                                ui.weak("→");
                                if row.conflict {
                                    ui.colored_label(
                                        ui.visuals().error_fg_color,
                                        format!("{}  (CONFLICT)", row.new_name),
                                    );
                                } else if row.old_name != row.new_name {
                                    ui.label(RichText::new(&row.new_name).monospace().strong());
                                } else {
                                    ui.weak(&row.new_name);
                                }
                                ui.end_row();
                            }
                        });
                });

            ui.separator();
            ui.horizontal(|ui| {
                if has_conflicts {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "Duplicate or invalid target names detected.",
                    );
                } else {
                    ui.small(format!("{changed_count} file(s) will be renamed"));
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !has_conflicts && changed_count > 0,
                            egui::Button::new("Rename!"),
                        )
                        .clicked()
                    {
                        match apply_multi_rename(&preview) {
                            Ok(n) => {
                                self.open = false;
                                action = RenameUiAction::Renamed(n);
                            }
                            Err(err) => action = RenameUiAction::Error(err.to_string()),
                        }
                    }
                    if ui.button("Reset").clicked() {
                        self.config = MultiRenameConfig::default();
                    }
                });
            });
        });

        if !open {
            self.open = false;
        }
        action
    }
}
