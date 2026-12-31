use std::path::Path;

use egui::text::LayoutJob;
use egui::{
    Color32, ColorImage, Context, FontFamily, FontId, Frame, Margin, RichText, ScrollArea, Stroke,
    TextFormat, TextureHandle, TextureOptions, Ui, vec2,
};
use filerift_core::{
    DocBlock, DocSpan, ImagePreview, PreviewContent, PreviewData, SheetData, load_pdf_preview,
    load_preview, load_video_preview,
};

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
    pub word_wrap: bool,
    pub zoom: ImageZoom,
    pub active_sheet: usize,
    pub video_seek_secs: f64,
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
            word_wrap: true,
            zoom: ImageZoom::Fit,
            active_sheet: 0,
            video_seek_secs: 1.0,
        }
    }
}

impl ViewerState {
    fn upload_image_texture(ctx: &Context, texture_id: &str, img: &ImagePreview) -> TextureHandle {
        let color_img = ColorImage::from_rgba_unmultiplied(
            [img.width as usize, img.height as usize],
            &img.rgba,
        );
        ctx.load_texture(texture_id, color_img, TextureOptions::LINEAR)
    }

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
        self.active_sheet = 0;
        self.video_seek_secs = 1.0;

        match load_preview(path) {
            Ok(preview) => {
                match &preview.content {
                    PreviewContent::Image(img) => {
                        self.texture = Some(Self::upload_image_texture(
                            ctx,
                            &format!("{texture_id}:{path}"),
                            img,
                        ));
                    }
                    PreviewContent::Pdf(pdf) => {
                        if let Some(img) = &pdf.page_image {
                            self.texture = Some(Self::upload_image_texture(
                                ctx,
                                &format!("{texture_id}:pdf:{path}:{}", pdf.current_page),
                                img,
                            ));
                        }
                    }
                    PreviewContent::Video(vid) => {
                        self.video_seek_secs = vid.current_secs;
                        if let Some(img) = &vid.frame {
                            self.texture = Some(Self::upload_image_texture(
                                ctx,
                                &format!("{texture_id}:vid:{path}"),
                                img,
                            ));
                        }
                    }
                    _ => {}
                }
                self.data = Some(preview);
            }
            Err(err) => {
                self.error = Some(err.to_string());
            }
        }
    }

    fn reload_pdf_page(&mut self, ctx: &Context, id_salt: &str, page: usize) {
        let Some(path) = self.current_path.clone() else {
            return;
        };
        if let Ok(pdf) = load_pdf_preview(Path::new(&path), page) {
            self.texture = pdf.page_image.as_ref().map(|img| {
                Self::upload_image_texture(
                    ctx,
                    &format!("{id_salt}:pdf:{path}:{}", pdf.current_page),
                    img,
                )
            });
            if let Some(data) = &mut self.data {
                data.content = PreviewContent::Pdf(pdf);
            }
        }
    }

    fn reload_video_frame(&mut self, ctx: &Context, id_salt: &str, seek_secs: f64) {
        let Some(path) = self.current_path.clone() else {
            return;
        };
        if let Ok(vid) = load_video_preview(Path::new(&path), seek_secs) {
            self.video_seek_secs = vid.current_secs;
            self.texture = vid.frame.as_ref().map(|img| {
                Self::upload_image_texture(
                    ctx,
                    &format!("{id_salt}:vid:{path}:{:.2}", vid.current_secs),
                    img,
                )
            });
            if let Some(data) = &mut self.data {
                data.content = PreviewContent::Video(vid);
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

        let mut pending_pdf_page: Option<usize> = None;
        let mut pending_video_seek: Option<f64> = None;

        // Header / controls bar
        ui.horizontal_wrapped(|ui| {
            ui.strong(&data.file_name);
            ui.separator();
            ui.small(format!("{:?} • {}", data.kind, format_bytes(data.size)));

            match &data.content {
                PreviewContent::Document { raw_source, .. } => {
                    ui.separator();
                    if !raw_source.is_empty() {
                        ui.selectable_value(&mut self.show_raw, false, "Print View");
                        ui.selectable_value(&mut self.show_raw, true, "Raw Source");
                    }
                    if self.show_raw {
                        ui.checkbox(&mut self.word_wrap, "Word Wrap");
                    } else {
                        ui.checkbox(&mut self.print_page, "Paper Sheet");
                    }
                }
                PreviewContent::Spreadsheet { sheets } => {
                    ui.separator();
                    ui.checkbox(&mut self.print_page, "Paper Sheet");
                    ui.small(format!("{} sheet(s)", sheets.len()));
                }
                PreviewContent::PlainText { truncated, .. } => {
                    ui.separator();
                    ui.checkbox(&mut self.print_page, "Paper Sheet");
                    ui.checkbox(&mut self.word_wrap, "Word Wrap");
                    if *truncated {
                        ui.small("(truncated at 1 MB)");
                    }
                }
                PreviewContent::Image(img) => {
                    ui.separator();
                    ui.small(format!("{}×{} {}", img.width, img.height, img.format_label));
                    self.render_zoom_controls(ui);
                }
                PreviewContent::Pdf(pdf) => {
                    ui.separator();
                    if ui
                        .add_enabled(pdf.current_page > 1, egui::Button::new("◀ Prev").small())
                        .clicked()
                    {
                        pending_pdf_page = Some(pdf.current_page - 1);
                    }
                    ui.small(format!("Page {} / {}", pdf.current_page, pdf.page_count));
                    if ui
                        .add_enabled(
                            pdf.current_page < pdf.page_count,
                            egui::Button::new("Next ▶").small(),
                        )
                        .clicked()
                    {
                        pending_pdf_page = Some(pdf.current_page + 1);
                    }
                    if pdf.page_image.is_some() {
                        ui.separator();
                        self.render_zoom_controls(ui);
                    }
                }
                PreviewContent::Video(vid) => {
                    ui.separator();
                    if vid.width > 0 && vid.height > 0 {
                        ui.small(format!(
                            "{}×{} • {} • {}",
                            vid.width,
                            vid.height,
                            vid.codec,
                            format_duration(vid.duration_secs)
                        ));
                    }
                    if ui.small_button("-10s").clicked() {
                        pending_video_seek = Some((vid.current_secs - 10.0).max(0.0));
                    }
                    if ui.small_button("+10s").clicked() {
                        pending_video_seek = Some(vid.current_secs + 10.0);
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

        if let Some(page) = pending_pdf_page {
            self.reload_pdf_page(ui.ctx(), id_salt, page);
            return;
        }
        if let Some(seek) = pending_video_seek {
            self.reload_video_frame(ui.ctx(), id_salt, seek);
            return;
        }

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
                if self.show_raw && !raw_source.is_empty() {
                    self.render_text_body(ui, id_salt, raw_source);
                } else {
                    self.render_document_body(ui, id_salt, title.as_deref(), blocks);
                }
            }
            PreviewContent::Spreadsheet { sheets } => {
                self.render_spreadsheet_body(ui, id_salt, sheets);
            }
            PreviewContent::Image(img) => {
                self.render_image_body(ui, id_salt, img.width, img.height);
            }
            PreviewContent::Pdf(pdf) => {
                if let Some(img) = &pdf.page_image {
                    self.render_image_body(ui, id_salt, img.width, img.height);
                } else if let Some(text) = &pdf.fallback_text {
                    self.render_text_body(ui, id_salt, text);
                }
            }
            PreviewContent::Video(vid) => {
                if vid.duration_secs > 0.0 {
                    let mut seek = self.video_seek_secs;
                    ui.horizontal(|ui| {
                        ui.small(format_duration(seek));
                        let slider = ui.add(
                            egui::Slider::new(&mut seek, 0.0..=vid.duration_secs).show_value(false),
                        );
                        ui.small(format_duration(vid.duration_secs));
                        if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                            self.video_seek_secs = seek;
                            pending_video_seek = Some(seek);
                        } else if slider.changed() {
                            self.video_seek_secs = seek;
                        }
                    });
                    if let Some(s) = pending_video_seek {
                        self.reload_video_frame(ui.ctx(), id_salt, s);
                        return;
                    }
                    ui.separator();
                }
                if let Some(img) = &vid.frame {
                    self.render_image_body(ui, id_salt, img.width, img.height);
                } else if let Some(note) = &vid.info_note {
                    ui.add_space(12.0);
                    ui.label(note);
                }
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

    fn render_zoom_controls(&mut self, ui: &mut Ui) {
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

    fn render_spreadsheet_body(&mut self, ui: &mut Ui, id_salt: &str, sheets: &[SheetData]) {
        if sheets.is_empty() {
            ui.label("Empty workbook.");
            return;
        }
        if self.active_sheet >= sheets.len() {
            self.active_sheet = 0;
        }

        if sheets.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for (i, sheet) in sheets.iter().enumerate() {
                    ui.selectable_value(&mut self.active_sheet, i, &sheet.name);
                }
            });
            ui.separator();
        }

        let sheet = &sheets[self.active_sheet];
        let col_count = sheet
            .rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(sheet.total_cols)
            .min(64);

        let use_paper = self.print_page;
        let bg = if use_paper {
            Color32::from_rgb(255, 255, 255)
        } else {
            ui.visuals().extreme_bg_color
        };
        let ink = if use_paper {
            Color32::from_rgb(17, 24, 39)
        } else {
            ui.visuals().text_color()
        };
        let header_ink = if use_paper {
            Color32::from_rgb(71, 85, 105)
        } else {
            ui.visuals().weak_text_color()
        };

        if sheet.total_rows > sheet.rows.len() {
            ui.small(format!(
                "Showing first {} of {} rows ({} columns)",
                sheet.rows.len(),
                sheet.total_rows,
                sheet.total_cols
            ));
        }

        ScrollArea::both()
            .id_salt((id_salt, "sheet", self.active_sheet))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::new()
                    .fill(bg)
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        if use_paper {
                            ui.visuals_mut().faint_bg_color = Color32::from_rgb(241, 245, 249);
                            ui.visuals_mut().widgets.noninteractive.bg_stroke =
                                Stroke::new(1.0_f32, Color32::from_rgb(203, 213, 225));
                        }
                        egui::Grid::new((id_salt, "sheet_grid", self.active_sheet))
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new("#").small().strong().color(header_ink));
                                for c in 0..col_count {
                                    ui.label(
                                        RichText::new(excel_col_name(c))
                                            .small()
                                            .strong()
                                            .color(header_ink),
                                    );
                                }
                                ui.end_row();

                                for (r_idx, row) in sheet.rows.iter().enumerate() {
                                    ui.label(
                                        RichText::new((r_idx + 1).to_string())
                                            .small()
                                            .monospace()
                                            .color(header_ink),
                                    );
                                    for c in 0..col_count {
                                        let val = row.get(c).map(String::as_str).unwrap_or("");
                                        ui.label(RichText::new(val).color(ink));
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            });
    }

    fn render_text_body(&self, ui: &mut Ui, id_salt: &str, text: &str) {
        let view_w = (ui.available_width() - 14.0).max(160.0);
        if self.word_wrap {
            ScrollArea::vertical()
                .id_salt((id_salt, "txt_wrap"))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.print_page {
                        render_paper_sheet(ui, view_w, |ui, ink, _content_w| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(text).monospace().size(12.5).color(ink),
                                )
                                .wrap()
                                .selectable(true),
                            );
                        });
                    } else {
                        ui.set_max_width(view_w);
                        ui.add(
                            egui::Label::new(RichText::new(text).monospace().size(12.5))
                                .wrap()
                                .selectable(true),
                        );
                    }
                });
        } else {
            ScrollArea::both()
                .id_salt((id_salt, "txt_nowrap"))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.print_page {
                        let paper_bg = Color32::from_rgb(255, 255, 255);
                        let ink = Color32::from_rgb(17, 24, 39);
                        let border = Color32::from_rgb(203, 213, 225);
                        Frame::new()
                            .fill(paper_bg)
                            .stroke(Stroke::new(1.0_f32, border))
                            .corner_radius(3.0)
                            .inner_margin(Margin::symmetric(20, 16))
                            .outer_margin(Margin::symmetric(4, 6))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(text).monospace().size(12.5).color(ink),
                                    )
                                    .extend()
                                    .selectable(true),
                                );
                            });
                    } else {
                        ui.add(
                            egui::Label::new(RichText::new(text).monospace().size(12.5))
                                .extend()
                                .selectable(true),
                        );
                    }
                });
        }
    }

    fn render_document_body(
        &self,
        ui: &mut Ui,
        id_salt: &str,
        title: Option<&str>,
        blocks: &[DocBlock],
    ) {
        let use_paper = self.print_page;
        let view_w = (ui.available_width() - 14.0).max(160.0);
        ScrollArea::vertical()
            .id_salt((id_salt, "doc"))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if use_paper {
                    render_paper_sheet(ui, view_w, |ui, ink, content_w| {
                        render_doc_blocks(
                            ui,
                            id_salt,
                            title,
                            blocks,
                            ink,
                            Color32::from_rgb(241, 245, 249),
                            content_w,
                        );
                    });
                } else {
                    let ink = ui.visuals().text_color();
                    let code_bg = ui.visuals().faint_bg_color;
                    let content_w = (view_w - 8.0).max(120.0);
                    ui.set_max_width(content_w);
                    render_doc_blocks(ui, id_salt, title, blocks, ink, code_bg, content_w);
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

fn render_paper_sheet(ui: &mut Ui, view_w: f32, add_contents: impl FnOnce(&mut Ui, Color32, f32)) {
    let paper_bg = Color32::from_rgb(255, 255, 255);
    let ink = Color32::from_rgb(17, 24, 39);
    let border = Color32::from_rgb(203, 213, 225);
    let stripe_bg = Color32::from_rgb(241, 245, 249);

    let pad_x: i8 = if view_w < 420.0 { 14 } else { 24 };
    let outer_x: i8 = 6;
    let max_page_w = (view_w - f32::from(outer_x) * 2.0).clamp(140.0, 780.0);
    let content_w = (max_page_w - f32::from(pad_x) * 2.0 - 2.0).max(100.0);

    ui.vertical_centered(|ui| {
        ui.set_max_width(max_page_w + f32::from(outer_x) * 2.0);
        Frame::new()
            .fill(paper_bg)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(3.0)
            .inner_margin(Margin::symmetric(pad_x, 20))
            .outer_margin(Margin::symmetric(outer_x, 8))
            .show(ui, |ui| {
                // Ensure striped tables and separators stay legible on white paper even in dark mode
                ui.visuals_mut().faint_bg_color = stripe_bg;
                ui.visuals_mut().widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border);
                ui.set_width(content_w);
                ui.set_max_width(content_w);
                ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.set_max_width(content_w);
                    add_contents(ui, ink, content_w);
                });
            });
    });
}

fn render_doc_blocks(
    ui: &mut Ui,
    id_salt: &str,
    title: Option<&str>,
    blocks: &[DocBlock],
    ink: Color32,
    code_bg: Color32,
    content_w: f32,
) {
    let muted = Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), 175);
    let accent = Color32::from_rgb(2, 132, 199);

    if let Some(t) = title {
        let first_is_h1 = matches!(blocks.first(), Some(DocBlock::Heading { level: 1, .. }));
        if !first_is_h1 && !t.is_empty() {
            ui.add(egui::Label::new(RichText::new(t).size(20.0).strong().color(ink)).wrap());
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
                ui.add(egui::Label::new(RichText::new(text).size(size).strong().color(ink)).wrap());
                if *level <= 2 {
                    ui.separator();
                }
                ui.add_space(4.0);
            }
            DocBlock::Paragraph(spans) => {
                let job = build_spans_job(spans, ink, code_bg, content_w);
                ui.add(egui::Label::new(job).wrap());
                ui.add_space(6.0);
            }
            DocBlock::ListItem {
                ordered,
                index,
                spans,
            } => {
                let item_w = (content_w - 28.0).max(80.0);
                ui.horizontal_top(|ui| {
                    ui.add_space(10.0);
                    let marker = if *ordered {
                        format!("{index}.")
                    } else {
                        "•".to_string()
                    };
                    ui.label(RichText::new(marker).strong().color(accent));
                    ui.vertical(|ui| {
                        ui.set_max_width(item_w);
                        let job = build_spans_job(spans, ink, code_bg, item_w);
                        ui.add(egui::Label::new(job).wrap());
                    });
                });
                ui.add_space(3.0);
            }
            DocBlock::Quote(text) => {
                Frame::new()
                    .fill(code_bg)
                    .stroke(Stroke::new(1.0_f32, accent))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_max_width((content_w - 22.0).max(80.0));
                        ui.add(egui::Label::new(RichText::new(text).italics().color(muted)).wrap());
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
                        let inner_code_w = (content_w - 20.0).max(80.0);
                        ui.set_max_width(inner_code_w);
                        ScrollArea::horizontal()
                            .id_salt((id_salt, "code", idx))
                            .max_width(inner_code_w)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(code.trim_end())
                                            .monospace()
                                            .size(12.0)
                                            .color(ink),
                                    )
                                    .extend()
                                    .selectable(true),
                                );
                            });
                    });
                ui.add_space(6.0);
            }
            DocBlock::Table { headers, rows } => {
                Frame::new()
                    .stroke(Stroke::new(1.0_f32, muted))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        let inner_tbl_w = (content_w - 14.0).max(80.0);
                        ui.set_max_width(inner_tbl_w);
                        ScrollArea::horizontal()
                            .id_salt((id_salt, "tbl", idx))
                            .max_width(inner_tbl_w)
                            .show(ui, |ui| {
                                egui::Grid::new((id_salt, "doc_table", idx))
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

fn build_spans_job(spans: &[DocSpan], ink: Color32, code_bg: Color32, max_width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width;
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

fn excel_col_name(mut idx: usize) -> String {
    let mut chars = Vec::new();
    loop {
        chars.push((b'A' + (idx % 26) as u8) as char);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    chars.into_iter().rev().collect()
}

fn format_duration(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}
