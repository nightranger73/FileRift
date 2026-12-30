use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use egui::{Context, Key, RichText, ScrollArea, vec2};
use filerift_core::{SearchHit, SearchQuery, run_search};

use crate::icons::format_bytes;

pub enum SearchAction {
    None,
    GoToFile {
        parent_dir: String,
        file_path: String,
    },
    ViewFile(String),
    EditFile(String),
}

enum SearchMsg {
    Hit(SearchHit),
    Done(usize),
}

pub struct SearchUiState {
    pub open: bool,
    pub root_input: String,
    pub name_pattern: String,
    pub content_query: String,
    pub case_sensitive: bool,
    pub include_hidden: bool,
    pub results: Vec<SearchHit>,
    pub selected_idx: Option<usize>,
    pub running: bool,
    pub status: String,
    focus_pattern: bool,
    cancel: Option<Arc<AtomicBool>>,
    rx: Option<Receiver<SearchMsg>>,
}

impl Default for SearchUiState {
    fn default() -> Self {
        Self {
            open: false,
            root_input: String::new(),
            name_pattern: "*".to_string(),
            content_query: String::new(),
            case_sensitive: false,
            include_hidden: false,
            results: Vec::new(),
            selected_idx: None,
            running: false,
            status: String::new(),
            focus_pattern: false,
            cancel: None,
            rx: None,
        }
    }
}

impl SearchUiState {
    pub fn open_for_dir(&mut self, dir: String, include_hidden: bool) {
        self.root_input = dir;
        self.include_hidden = include_hidden;
        self.open = true;
        self.focus_pattern = true;
    }

    pub fn stop(&mut self) {
        if let Some(flag) = &self.cancel {
            flag.store(true, Ordering::Relaxed);
        }
        self.running = false;
        self.rx = None;
        self.status = format!("Stopped ({} match(es))", self.results.len());
    }

    fn start_search(&mut self, ctx: Context) {
        self.stop();
        self.results.clear();
        self.selected_idx = None;

        let root = PathBuf::from(self.root_input.trim());
        if !root.is_dir() {
            self.status = format!("Directory not found: {}", root.display());
            return;
        }

        let query = SearchQuery {
            root,
            name_pattern: self.name_pattern.clone(),
            content_query: self.content_query.clone(),
            case_sensitive: self.case_sensitive,
            include_hidden: self.include_hidden,
            max_results: 2000,
        };

        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);
        let (tx, rx) = mpsc::channel();

        self.cancel = Some(cancel);
        self.rx = Some(rx);
        self.running = true;
        self.status = "Searching...".to_string();

        thread::spawn(move || {
            let total = run_search(&query, &cancel_worker, |hit| {
                let _ = tx.send(SearchMsg::Hit(hit));
                ctx.request_repaint();
            });
            let _ = tx.send(SearchMsg::Done(total));
            ctx.request_repaint();
        });
    }

    fn poll_results(&mut self) {
        let mut finished: Option<usize> = None;
        if let Some(rx) = &self.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    SearchMsg::Hit(hit) => self.results.push(hit),
                    SearchMsg::Done(total) => finished = Some(total),
                }
            }
        }
        if let Some(total) = finished {
            self.running = false;
            self.rx = None;
            self.status = format!("Found {total} match(es)");
        } else if self.running {
            self.status = format!("Searching... ({} found)", self.results.len());
        }
    }

    pub fn render_window(&mut self, ctx: &Context) -> SearchAction {
        if !self.open {
            return SearchAction::None;
        }

        self.poll_results();

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.stop();
            self.open = false;
            return SearchAction::None;
        }

        let mut action = SearchAction::None;
        let mut open = self.open;
        let mut trigger_start = false;
        let mut trigger_stop = false;

        let screen = ctx.screen_rect().size();
        let win_size = vec2((screen.x * 0.78).max(560.0), (screen.y * 0.74).max(400.0));

        egui::Window::new("Find Files (Alt+F7)")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size(win_size)
            .show(ctx, |ui| {
                egui::Grid::new("search_form_grid")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Search in:");
                        ui.add_sized(
                            [ui.available_width(), 22.0],
                            egui::TextEdit::singleline(&mut self.root_input)
                                .font(egui::TextStyle::Monospace),
                        );
                        ui.end_row();

                        ui.label("File name / glob:");
                        let pat_resp = ui.add_sized(
                            [ui.available_width(), 22.0],
                            egui::TextEdit::singleline(&mut self.name_pattern)
                                .hint_text("e.g. *.rs, report_202?.*, or substring")
                                .font(egui::TextStyle::Monospace),
                        );
                        if self.focus_pattern {
                            pat_resp.request_focus();
                            self.focus_pattern = false;
                        }
                        if pat_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            trigger_start = true;
                        }
                        ui.end_row();

                        ui.label("Find text (grep):");
                        let grep_resp = ui.add_sized(
                            [ui.available_width(), 22.0],
                            egui::TextEdit::singleline(&mut self.content_query)
                                .hint_text("optional text inside files")
                                .font(egui::TextStyle::Monospace),
                        );
                        if grep_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            trigger_start = true;
                        }
                        ui.end_row();
                    });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.case_sensitive, "Case sensitive");
                    ui.checkbox(&mut self.include_hidden, "Include hidden");

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.running {
                            if ui.button("Stop").clicked() {
                                trigger_stop = true;
                            }
                        } else if ui.button("Start Search (Enter)").clicked() {
                            trigger_start = true;
                        }
                    });
                });

                ui.separator();

                // Results list
                let footer_h = 30.0;
                let list_h = (ui.available_height() - footer_h).max(140.0);

                ScrollArea::vertical()
                    .id_salt("search_results_scroll")
                    .max_height(list_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.results.is_empty() {
                            if self.running {
                                ui.small("Scanning directories...");
                            } else {
                                ui.small(
                                    "Enter a filename pattern or text and click Start Search.",
                                );
                            }
                            return;
                        }

                        for (idx, hit) in self.results.iter().enumerate() {
                            let selected = self.selected_idx == Some(idx);
                            let size_str = if hit.is_dir {
                                "<DIR>".to_string()
                            } else {
                                format_bytes(hit.size)
                            };
                            let label = match &hit.match_line {
                                Some((line_no, snippet)) => format!(
                                    "{}   [{}]   {}   (L{}: {})",
                                    hit.name, size_str, hit.parent_dir, line_no, snippet
                                ),
                                None => {
                                    format!("{}   [{}]   {}", hit.name, size_str, hit.parent_dir)
                                }
                            };
                            let resp = ui.selectable_label(
                                selected,
                                RichText::new(label).monospace().small(),
                            );
                            if resp.clicked() {
                                self.selected_idx = Some(idx);
                            }
                            if resp.double_clicked() {
                                self.selected_idx = Some(idx);
                                action = SearchAction::GoToFile {
                                    parent_dir: hit.parent_dir.clone(),
                                    file_path: hit.path.to_string_lossy().into_owned(),
                                };
                            }
                        }
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    ui.small(&self.status);
                    let selected_hit = self.selected_idx.and_then(|i| self.results.get(i));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                selected_hit.is_some(),
                                egui::Button::new("Go to File").small(),
                            )
                            .clicked()
                            && let Some(hit) = selected_hit
                        {
                            action = SearchAction::GoToFile {
                                parent_dir: hit.parent_dir.clone(),
                                file_path: hit.path.to_string_lossy().into_owned(),
                            };
                        }
                        if ui
                            .add_enabled(
                                selected_hit.is_some_and(|h| !h.is_dir),
                                egui::Button::new("Edit (F4)").small(),
                            )
                            .clicked()
                            && let Some(hit) = selected_hit
                        {
                            action =
                                SearchAction::EditFile(hit.path.to_string_lossy().into_owned());
                        }
                        if ui
                            .add_enabled(
                                selected_hit.is_some_and(|h| !h.is_dir),
                                egui::Button::new("View (F3)").small(),
                            )
                            .clicked()
                            && let Some(hit) = selected_hit
                        {
                            action =
                                SearchAction::ViewFile(hit.path.to_string_lossy().into_owned());
                        }
                    });
                });
            });

        if trigger_start {
            self.start_search(ctx.clone());
        } else if trigger_stop {
            self.stop();
        }

        if !open {
            self.stop();
            self.open = false;
        }

        action
    }
}
