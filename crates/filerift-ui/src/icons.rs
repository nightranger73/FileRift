use egui::{Color32, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use filerift_core::FileKind;

#[derive(Debug, Clone, Copy)]
pub enum IconKind {
    // File types
    Parent,
    Directory,
    Symlink,
    Text,
    Markdown,
    Html,
    Pdf,
    Image,
    Video,
    Archive,
    Document,
    Spreadsheet,
    Binary,
    // Toolbar & actions
    Refresh,
    Eye,
    EyeOff,
    Swap,
    FolderPlus,
    QuickView,
    ThemeAuto,
    Sun,
    Moon,
    Home,
    Drive,
    View,
    Edit,
    Copy,
    Move,
    Trash,
    Settings,
    Star,
}

impl IconKind {
    pub fn for_file(kind: FileKind, is_parent: bool, is_symlink: bool) -> Self {
        if is_parent {
            return Self::Parent;
        }
        if is_symlink && kind != FileKind::Directory {
            return Self::Symlink;
        }
        match kind {
            FileKind::Directory => Self::Directory,
            FileKind::Text => Self::Text,
            FileKind::Markdown => Self::Markdown,
            FileKind::Html => Self::Html,
            FileKind::Pdf => Self::Pdf,
            FileKind::Image => Self::Image,
            FileKind::Video => Self::Video,
            FileKind::Archive => Self::Archive,
            FileKind::Document => Self::Document,
            FileKind::Spreadsheet => Self::Spreadsheet,
            FileKind::Binary => Self::Binary,
        }
    }
}

pub fn draw_icon(ui: &mut Ui, kind: IconKind, size: f32, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_icon(ui.painter(), rect, kind, color);
    }
    response
}

pub fn icon_button(
    ui: &mut Ui,
    icon: IconKind,
    label: &str,
    active: bool,
    tooltip: &str,
) -> Response {
    let visuals = ui.visuals().clone();
    let fg = if active {
        visuals.selection.stroke.color
    } else {
        visuals.text_color()
    };
    let fill = if active {
        visuals.selection.bg_fill
    } else {
        visuals.widgets.inactive.weak_bg_fill
    };
    let stroke = if active {
        visuals.selection.stroke
    } else {
        visuals.widgets.inactive.bg_stroke
    };

    let padding = vec2(8.0, 4.0);
    let icon_size = 14.0;
    let gap = 5.0;
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::TextStyle::Button.resolve(ui.style()),
        fg,
    );
    let desired = vec2(
        padding.x * 2.0 + icon_size + gap + galley.size().x,
        (galley.size().y.max(icon_size)) + padding.y * 2.0,
    );

    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let bg = if hovered && !active {
            visuals.widgets.hovered.weak_bg_fill
        } else {
            fill
        };
        let border = if hovered {
            visuals.widgets.hovered.bg_stroke
        } else {
            stroke
        };
        ui.painter()
            .rect(rect, 4.0, bg, border, egui::StrokeKind::Inside);

        let icon_rect = Rect::from_min_size(
            pos2(rect.left() + padding.x, rect.center().y - icon_size * 0.5),
            vec2(icon_size, icon_size),
        );
        paint_icon(ui.painter(), icon_rect, icon, fg);

        let text_pos = pos2(
            icon_rect.right() + gap,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, fg);
    }

    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

fn p(rect: Rect, x: f32, y: f32) -> Pos2 {
    pos2(
        rect.left() + rect.width() * (x / 16.0),
        rect.top() + rect.height() * (y / 16.0),
    )
}

fn paint_icon(painter: &egui::Painter, rect: Rect, kind: IconKind, color: Color32) {
    let sw = (rect.width() * 0.095).max(1.25);
    let stroke = Stroke::new(sw, color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([p(rect, a.0, a.1), p(rect, b.0, b.1)], stroke);
    };
    let box_rect = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        painter.rect_stroke(
            Rect::from_min_max(p(rect, x0, y0), p(rect, x1, y1)),
            r,
            stroke,
            egui::StrokeKind::Middle,
        );
    };
    let poly = |pts: &[(f32, f32)]| {
        let mapped: Vec<Pos2> = pts.iter().map(|&(x, y)| p(rect, x, y)).collect();
        painter.add(egui::Shape::line(mapped, stroke));
    };

    match kind {
        IconKind::Parent => {
            line((8.0, 12.5), (8.0, 3.8));
            poly(&[(4.5, 7.2), (8.0, 3.8), (11.5, 7.2)]);
            line((3.0, 13.5), (13.0, 13.5));
        }
        IconKind::Directory => {
            poly(&[
                (2.0, 4.0),
                (6.0, 4.0),
                (7.5, 5.5),
                (14.0, 5.5),
                (14.0, 13.0),
                (2.0, 13.0),
                (2.0, 4.0),
            ]);
        }
        IconKind::Symlink => {
            line((5.5, 10.5), (10.5, 5.5));
            box_rect(2.5, 7.5, 8.5, 13.5, 2.0);
            box_rect(7.5, 2.5, 13.5, 8.5, 2.0);
        }
        IconKind::Text | IconKind::Document => {
            poly(&[
                (3.2, 2.0),
                (9.6, 2.0),
                (12.8, 5.2),
                (12.8, 14.0),
                (3.2, 14.0),
                (3.2, 2.0),
            ]);
            poly(&[(9.6, 2.0), (9.6, 5.2), (12.8, 5.2)]);
            line((5.2, 8.0), (10.8, 8.0));
            line((5.2, 10.8), (9.6, 10.8));
        }
        IconKind::Markdown => {
            box_rect(1.8, 3.2, 14.2, 12.8, 1.5);
            poly(&[(4.0, 10.5), (4.0, 5.8), (6.0, 8.2), (8.0, 5.8), (8.0, 10.5)]);
            line((11.4, 5.8), (11.4, 10.4));
            poly(&[(9.9, 8.8), (11.4, 10.4), (12.9, 8.8)]);
        }
        IconKind::Html => {
            poly(&[(5.4, 4.4), (2.2, 8.0), (5.4, 11.6)]);
            poly(&[(10.6, 4.4), (13.8, 8.0), (10.6, 11.6)]);
            line((9.0, 3.4), (7.0, 12.6));
        }
        IconKind::Pdf => {
            poly(&[
                (3.2, 2.0),
                (9.6, 2.0),
                (12.8, 5.2),
                (12.8, 14.0),
                (3.2, 14.0),
                (3.2, 2.0),
            ]);
            poly(&[(9.6, 2.0), (9.6, 5.2), (12.8, 5.2)]);
            box_rect(5.0, 7.6, 11.0, 11.6, 0.5);
        }
        IconKind::Image => {
            box_rect(2.0, 2.8, 14.0, 13.2, 1.5);
            painter.circle_stroke(p(rect, 5.8, 6.2), rect.width() * 0.08, stroke);
            poly(&[
                (2.4, 11.8),
                (6.0, 8.2),
                (8.8, 10.8),
                (11.0, 8.8),
                (13.6, 11.8),
            ]);
        }
        IconKind::Video => {
            box_rect(2.0, 3.0, 14.0, 13.0, 1.5);
            painter.add(egui::Shape::convex_polygon(
                vec![p(rect, 6.5, 5.6), p(rect, 11.2, 8.0), p(rect, 6.5, 10.4)],
                color,
                Stroke::NONE,
            ));
        }
        IconKind::Archive => {
            box_rect(2.4, 2.4, 13.6, 13.6, 1.5);
            line((8.0, 2.4), (8.0, 13.6));
            line((6.4, 4.8), (8.0, 4.8));
            line((8.0, 7.0), (9.6, 7.0));
            line((6.4, 9.2), (8.0, 9.2));
            line((8.0, 11.4), (9.6, 11.4));
        }
        IconKind::Spreadsheet => {
            box_rect(2.2, 2.6, 13.8, 13.4, 1.5);
            line((2.2, 6.2), (13.8, 6.2));
            line((2.2, 9.8), (13.8, 9.8));
            line((6.6, 6.2), (6.6, 13.4));
        }
        IconKind::Binary => {
            box_rect(2.6, 2.6, 13.4, 13.4, 1.5);
            box_rect(5.2, 5.2, 7.2, 7.2, 0.5);
            box_rect(8.8, 8.8, 10.8, 10.8, 0.5);
            line((9.8, 5.2), (9.8, 7.2));
            line((6.2, 8.8), (6.2, 10.8));
        }
        IconKind::Refresh => {
            painter.circle_stroke(p(rect, 8.0, 8.0), rect.width() * 0.32, stroke);
            poly(&[(10.6, 2.6), (13.4, 2.6), (13.4, 5.4)]);
        }
        IconKind::Eye => {
            poly(&[
                (1.8, 8.0),
                (5.0, 4.4),
                (11.0, 4.4),
                (14.2, 8.0),
                (11.0, 11.6),
                (5.0, 11.6),
                (1.8, 8.0),
            ]);
            painter.circle_filled(p(rect, 8.0, 8.0), rect.width() * 0.11, color);
        }
        IconKind::EyeOff => {
            poly(&[
                (1.8, 8.0),
                (5.0, 4.4),
                (11.0, 4.4),
                (14.2, 8.0),
                (11.0, 11.6),
                (5.0, 11.6),
                (1.8, 8.0),
            ]);
            line((2.2, 2.2), (13.8, 13.8));
        }
        IconKind::Swap => {
            line((2.5, 5.4), (13.5, 5.4));
            poly(&[(10.5, 3.0), (13.5, 5.4), (10.5, 7.8)]);
            line((13.5, 10.6), (2.5, 10.6));
            poly(&[(5.5, 8.2), (2.5, 10.6), (5.5, 13.0)]);
        }
        IconKind::FolderPlus => {
            poly(&[
                (2.0, 4.0),
                (6.0, 4.0),
                (7.5, 5.5),
                (14.0, 5.5),
                (14.0, 13.0),
                (2.0, 13.0),
                (2.0, 4.0),
            ]);
            line((8.0, 7.4), (8.0, 11.2));
            line((6.1, 9.3), (9.9, 9.3));
        }
        IconKind::QuickView => {
            box_rect(1.8, 2.6, 14.2, 13.4, 1.5);
            line((8.0, 2.6), (8.0, 13.4));
            line((9.8, 6.2), (12.4, 6.2));
            line((9.8, 9.2), (12.4, 9.2));
        }
        IconKind::ThemeAuto => {
            painter.circle_stroke(p(rect, 8.0, 8.0), rect.width() * 0.34, stroke);
            painter.rect_filled(
                Rect::from_min_max(p(rect, 8.0, 2.8), p(rect, 13.2, 13.2)),
                0.0,
                Color32::TRANSPARENT,
            );
            line((8.0, 2.6), (8.0, 13.4));
            line((9.8, 5.0), (12.2, 5.0));
            line((9.8, 8.0), (12.8, 8.0));
            line((9.8, 11.0), (12.2, 11.0));
        }
        IconKind::Sun => {
            painter.circle_stroke(p(rect, 8.0, 8.0), rect.width() * 0.18, stroke);
            line((8.0, 1.8), (8.0, 3.4));
            line((8.0, 12.6), (8.0, 14.2));
            line((1.8, 8.0), (3.4, 8.0));
            line((12.6, 8.0), (14.2, 8.0));
            line((3.6, 3.6), (4.8, 4.8));
            line((11.2, 11.2), (12.4, 12.4));
            line((12.4, 3.6), (11.2, 4.8));
            line((4.8, 11.2), (3.6, 12.4));
        }
        IconKind::Moon => {
            poly(&[
                (10.5, 2.8),
                (6.8, 3.6),
                (4.2, 6.4),
                (4.2, 10.0),
                (6.8, 12.6),
                (10.6, 13.0),
                (13.0, 10.8),
                (9.6, 10.2),
                (8.2, 7.8),
                (9.2, 5.0),
                (10.5, 2.8),
            ]);
        }
        IconKind::Home => {
            poly(&[(2.2, 7.6), (8.0, 2.6), (13.8, 7.6)]);
            poly(&[(3.8, 6.6), (3.8, 13.4), (12.2, 13.4), (12.2, 6.6)]);
        }
        IconKind::Drive => {
            box_rect(2.0, 4.6, 14.0, 11.4, 1.5);
            line((4.4, 8.0), (8.2, 8.0));
            painter.circle_filled(p(rect, 11.4, 8.0), rect.width() * 0.06, color);
        }
        IconKind::View => {
            painter.circle_stroke(p(rect, 7.0, 7.0), rect.width() * 0.27, stroke);
            line((10.2, 10.2), (13.8, 13.8));
        }
        IconKind::Edit => {
            poly(&[
                (3.0, 13.0),
                (3.4, 10.2),
                (10.6, 3.0),
                (13.0, 5.4),
                (5.8, 12.6),
                (3.0, 13.0),
            ]);
        }
        IconKind::Copy => {
            box_rect(5.4, 5.4, 13.4, 13.6, 1.2);
            poly(&[
                (3.8, 10.6),
                (2.6, 10.6),
                (2.6, 2.4),
                (10.6, 2.4),
                (10.6, 3.8),
            ]);
        }
        IconKind::Move => {
            line((2.6, 8.0), (13.2, 8.0));
            poly(&[(9.6, 4.6), (13.2, 8.0), (9.6, 11.4)]);
            line((2.6, 3.6), (2.6, 12.4));
        }
        IconKind::Trash => {
            line((2.8, 4.4), (13.2, 4.4));
            poly(&[(6.0, 4.4), (6.0, 2.6), (10.0, 2.6), (10.0, 4.4)]);
            poly(&[(4.2, 4.4), (4.8, 13.4), (11.2, 13.4), (11.8, 4.4)]);
        }
        IconKind::Settings => {
            painter.circle_stroke(p(rect, 8.0, 8.0), rect.width() * 0.16, stroke);
            painter.circle_stroke(p(rect, 8.0, 8.0), rect.width() * 0.34, stroke);
            line((8.0, 1.8), (8.0, 3.2));
            line((8.0, 12.8), (8.0, 14.2));
            line((1.8, 8.0), (3.2, 8.0));
            line((12.8, 8.0), (14.2, 8.0));
        }
        IconKind::Star => {
            poly(&[
                (8.0, 2.0),
                (9.8, 5.8),
                (14.0, 6.3),
                (10.9, 9.2),
                (11.7, 13.4),
                (8.0, 11.4),
                (4.3, 13.4),
                (5.1, 9.2),
                (2.0, 6.3),
                (6.2, 5.8),
                (8.0, 2.0),
            ]);
        }
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut val = bytes as f64 / 1024.0;
    let mut idx = 0;
    while val >= 1024.0 && idx < units.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    format!("{val:.1} {}", units[idx])
}

#[allow(dead_code)]
pub fn icon_size_vec() -> Vec2 {
    vec2(15.0, 15.0)
}
