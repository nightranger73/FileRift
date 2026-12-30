use egui::text::LayoutJob;
use egui::{
    Color32, ColorImage, Context, FontFamily, FontId, Frame, Margin, RichText, ScrollArea, Stroke,
    TextFormat, TextureHandle, TextureOptions, Ui, vec2,
};
use filerift_core::{DocBlock, DocSpan, PreviewContent, PreviewData, load_preview};

use crate::icons::format_bytes;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImageZoom {
    Fit,
    Scale(f32),
}

pub struct ViewerState {
    pub current_path: Option<String>,
    pub data: Option<PreviewData>,
    pub error: Option<String>,
    pub texture: Option<TextureHandle>,
    pub print_page: bool,
    pub show_raw: bool,
    pub zoom: ImageZoom,
}

impl Default for ViewerState {
    fn default() -> Self {
        Self {
            current_path: None,
            data: None,
            error: None,
            texture: None,
            print_page: true,
            show_raw: false,
            zoom: ImageZoom::Fit,
        }
    }
}

impl ViewerState {
    pub fn load_if_needed(&mut self, ctx: &Context, path: &str, texture_id: &str) {
        if self.current_path.as_deref() == Some(path) {
            return;
        }
        self.current_path = Some(path.to_string());
        self.data = None;
        self.error = None;
        self.texture = None;
        self.show_raw = false;
        self.zoom = ImageZoom::Fit;

        match load_preview(path) {
            Ok(preview) => {
                if let PreviewContent::Image(ref img) = preview.content {
                    let color_img = ColorImage::from_rgba_unmultiplied(
                        [img.width as usize, img.height as usize],
                        &img.rgba,
                    );
                    let handle = ctx.load_texture(
                        format!("{texture_id}:{path}"),
                        color_img,
                        TextureOptions::LINEAR,
                    );
                    self.texture = Some(handle);
                }
                self.data = Some(preview);
            }
            Err(err) => {
                self.error = Some(err.to_string());
            }
        }
    }

    pub fn clear(&mut self) {
        self.current_path = None;
        self.data = None;
        self.error = None;
        self.texture = None;
    }

    pub fn render(&mut self, ui: &mut Ui, id_salt: &str) {
        if let Some(err) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, format!("Preview error: {err}"));
            return;
        }
        let Some(data) = self.data.clone() else {
            ui.label("No item selected.");
            return;
        };

        // Header / controls bar
        ui.horizontal_wrapped(|ui| {
            ui.strong(&data.file_name);
            ui.separator();
            ui.small(format!("{:?} • {}", data.kind, format_bytes(data.size)));

            match &data.content {
                PreviewContent::Document { .. } => {
                    ui.separator();
                    ui.selectable_value(&mut self.show_raw, false, "Print View");
                    ui.selectable_value(&mut self.show_raw, true, "Raw Source");
                    if !self.show_raw {
                        ui.checkbox(&mut self.print_page, "Paper Sheet");
                    }
                }
                PreviewContent::PlainText { truncated, .. } => {
                    ui.separator();
                    ui.checkbox(&mut self.print_page, "Paper Sheet");
                    if *truncated {
                        ui.small("(truncated at 1 MB)");
                    }
                }
                PreviewContent::Image(img) => {
                    ui.separator();
                    ui.small(format!("{}×{} {}", img.width, img.height, img.format_label));
                    if ui.small_button("Fit").clicked() {
                        self.zoom = ImageZoom::Fit;
                    }
                    if ui.small_button("100%").clicked() {
                        self.zoom = ImageZoom::Scale(1.0);
                    }
                    if ui.small_button("-").clicked() {
                        let cur = match self.zoom {
                            ImageZoom::Fit => 1.0,
                            ImageZoom::Scale(s) => s,
                        };
                        self.zoom = ImageZoom::Scale((cur / 1.25).max(0.1));
                    }
                    if ui.small_button("+").clicked() {
                        let cur = match self.zoom {
                            ImageZoom::Fit => 1.0,
                            ImageZoom::Scale(s) => s,
                        };
                        self.zoom = ImageZoom::Scale((cur * 1.25).min(8.0));
                    }
                }
                PreviewContent::HexDump { total_bytes, .. } => {
                    ui.separator();
                    ui.small(format!("Hex Dump ({} total)", format_bytes(*total_bytes)));
                }
                PreviewContent::Unsupported { .. } => {}
            }
        });
        ui.separator();

        // Body
        match &data.content {
            PreviewContent::PlainText { text, .. } => {
                self.render_text_body(ui, id_salt, text);
            }
            PreviewContent::Document {
                title,
                blocks,
                raw_source,
            } => {
                if self.show_raw {
                    self.render_text_body(ui, id_salt, raw_source);
                } else {
                    self.render_document_body(ui, id_salt, title.as_deref(), blocks);
                }
            }
            PreviewContent::Image(img) => {
                self.render_image_body(ui, id_salt, img.width, img.height);
            }
            PreviewContent::HexDump { dump, .. } => {
                ScrollArea::both()
                    .id_salt((id_salt, "hex"))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(dump).monospace().size(12.0))
                                .selectable(true),
                        );
                    });
            }
            PreviewContent::Unsupported { message } => {
                ui.add_space(12.0);
                ui.label(message);
            }
        }
    }

    fn render_text_body(&self, ui: &mut Ui, id_salt: &str, text: &str) {
        ScrollArea::both()
            .id_salt((id_salt, "txt"))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.print_page {
                    render_paper_sheet(ui, |ui, ink| {
                        ui.add(
                            egui::Label::new(RichText::new(text).monospace().size(12.5).color(ink))
                                .selectable(true),
                        );
                    });
                } else {
                    ui.add(
                        egui::Label::new(RichText::new(text).monospace().size(12.5))
                            .selectable(true),
                    );
                }
            });
    }

    fn render_document_body(
        &self,
        ui: &mut Ui,
        id_salt: &str,
        title: Option<&str>,
        blocks: &[DocBlock],
    ) {
        let use_paper = self.print_page;
        ScrollArea::vertical()
            .id_salt((id_salt, "doc"))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if use_paper {
                    render_paper_sheet(ui, |ui, ink| {
                        render_doc_blocks(ui, title, blocks, ink, Color32::from_rgb(241, 245, 249));
                    });
                } else {
                    let ink = ui.visuals().text_color();
                    let code_bg = ui.visuals().faint_bg_color;
                    render_doc_blocks(ui, title, blocks, ink, code_bg);
                }
            });
    }

    fn render_image_body(&self, ui: &mut Ui, id_salt: &str, width: u32, height: u32) {
        let Some(tex) = &self.texture else {
            ui.label("Image texture unavailable.");
            return;
        };
        let avail = ui.available_size();
        let nat = vec2(width as f32, height as f32);
        let draw_size = match self.zoom {
            ImageZoom::Fit => {
                let scale = (avail.x / nat.x.max(1.0))
                    .min(avail.y / nat.y.max(1.0))
                    .min(1.0);
                nat * scale
            }
            ImageZoom::Scale(s) => nat * s,
        };

        ScrollArea::both()
            .id_salt((id_salt, "img"))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.image((tex.id(), draw_size));
                });
            });
    }
}

fn render_paper_sheet(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui, Color32)) {
    let paper_bg = Color32::from_rgb(255, 255, 255);
    let ink = Color32::from_rgb(17, 24, 39);
    let border = Color32::from_rgb(203, 213, 225);

    let max_page_w = ui.available_width().clamp(260.0, 780.0);
    ui.vertical_centered(|ui| {
        ui.set_max_width(max_page_w);
        Frame::new()
            .fill(paper_bg)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(3.0)
            .inner_margin(Margin::symmetric(28, 24))
            .outer_margin(Margin::symmetric(6, 10))
            .show(ui, |ui| {
                ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    add_contents(ui, ink);
                });
            });
    });
}

fn render_doc_blocks(
    ui: &mut Ui,
    title: Option<&str>,
    blocks: &[DocBlock],
    ink: Color32,
    code_bg: Color32,
) {
    let muted = Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), 175);
    let accent = Color32::from_rgb(2, 132, 199);

    if let Some(t) = title {
        let first_is_h1 = matches!(blocks.first(), Some(DocBlock::Heading { level: 1, .. }));
        if !first_is_h1 && !t.is_empty() {
            ui.label(RichText::new(t).size(20.0).strong().color(ink));
            ui.add_space(6.0);
        }
    }

    for (idx, block) in blocks.iter().enumerate() {
        match block {
            DocBlock::Heading { level, text } => {
                let size = match level {
                    1 => 22.0,
                    2 => 18.5,
                    3 => 16.0,
                    4 => 14.5,
                    _ => 13.5,
                };
                ui.add_space(if *level <= 2 { 10.0 } else { 6.0 });
                ui.label(RichText::new(text).size(size).strong().color(ink));
                if *level <= 2 {
                    ui.separator();
                }
                ui.add_space(4.0);
            }
            DocBlock::Paragraph(spans) => {
                ui.add(egui::Label::new(build_spans_job(spans, ink, code_bg)).wrap());
                ui.add_space(6.0);
            }
            DocBlock::ListItem {
                ordered,
                index,
                spans,
            } => {
                ui.horizontal_top(|ui| {
                    ui.add_space(12.0);
                    let marker = if *ordered {
                        format!("{index}.")
                    } else {
                        "•".to_string()
                    };
                    ui.label(RichText::new(marker).strong().color(accent));
                    ui.add(egui::Label::new(build_spans_job(spans, ink, code_bg)).wrap());
                });
                ui.add_space(3.0);
            }
            DocBlock::Quote(text) => {
                Frame::new()
                    .fill(code_bg)
                    .stroke(Stroke::new(1.0_f32, accent))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.label(RichText::new(text).italics().color(muted));
                    });
                ui.add_space(6.0);
            }
            DocBlock::CodeBlock { lang, code } => {
                if let Some(l) = lang {
                    ui.label(RichText::new(l).small().monospace().color(muted));
                }
                Frame::new()
                    .fill(code_bg)
                    .corner_radius(3.0)
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(code.trim_end())
                                    .monospace()
                                    .size(12.0)
                                    .color(ink),
                            )
                            .selectable(true),
                        );
                    });
                ui.add_space(6.0);
            }
            DocBlock::Table { headers, rows } => {
                Frame::new()
                    .stroke(Stroke::new(1.0_f32, muted))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        egui::Grid::new(("doc_table", idx))
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                if !headers.is_empty() {
                                    for h in headers {
                                        ui.label(RichText::new(h).strong().color(ink));
                                    }
                                    ui.end_row();
                                }
                                for row in rows {
                                    for cell in row {
                                        ui.label(RichText::new(cell).color(ink));
                                    }
                                    ui.end_row();
                                }
                            });
                    });
                ui.add_space(8.0);
            }
            DocBlock::Rule => {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
            }
        }
    }
}

fn build_spans_job(spans: &[DocSpan], ink: Color32, code_bg: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for span in spans {
        let family = if span.code {
            FontFamily::Monospace
        } else {
            FontFamily::Proportional
        };
        let mut fmt = TextFormat {
            font_id: FontId::new(if span.code { 12.5 } else { 13.5 }, family),
            color: ink,
            italics: span.italic,
            background: if span.code {
                code_bg
            } else {
                Color32::TRANSPARENT
            },
            ..Default::default()
        };
        if span.bold {
            // Subtle emphasis via color + slight size bump since egui default font shares one weight
            fmt.font_id.size += 0.5;
            fmt.underline = Stroke::NONE;
        }
        job.append(&span.text, 0.0, fmt);
    }
    job
}
