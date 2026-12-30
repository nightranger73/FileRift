use std::fs;
use std::path::{Path, PathBuf};

use egui::text::LayoutJob;
use egui::{Color32, Context, FontFamily, FontId, Key, RichText, ScrollArea, TextFormat, Ui, vec2};

const MAX_EDIT_BYTES: u64 = 4 * 1024 * 1024; // 4 MB safety guard

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxLang {
    Rust,
    CLike,
    Python,
    Shell,
    Markup,
    Markdown,
    Json,
    Config,
    Plain,
}

impl SyntaxLang {
    pub fn from_path(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase());
        match ext.as_deref() {
            Some("rs") => Self::Rust,
            Some(
                "c" | "h" | "cpp" | "cc" | "hpp" | "js" | "ts" | "jsx" | "tsx" | "java" | "go",
            ) => Self::CLike,
            Some("py") => Self::Python,
            Some("sh" | "bash" | "zsh") => Self::Shell,
            Some("html" | "htm" | "xhtml" | "xml" | "svg") => Self::Markup,
            Some("md" | "markdown" | "mkd") => Self::Markdown,
            Some("json") => Self::Json,
            Some("toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "spec") => Self::Config,
            _ => Self::Plain,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::CLike => "C/JS/TS",
            Self::Python => "Python",
            Self::Shell => "Shell",
            Self::Markup => "HTML/XML",
            Self::Markdown => "Markdown",
            Self::Json => "JSON",
            Self::Config => "Config",
            Self::Plain => "Plain Text",
        }
    }
}

pub struct EditorState {
    pub open: bool,
    pub path: Option<PathBuf>,
    pub file_name: String,
    pub lang: SyntaxLang,
    pub content: String,
    pub dirty: bool,
    pub word_wrap: bool,
    pub show_find: bool,
    pub find_query: String,
    pub replace_query: String,
    pub case_sensitive: bool,
    pub confirm_close: bool,
    pub status_msg: Option<String>,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            open: false,
            path: None,
            file_name: String::new(),
            lang: SyntaxLang::Plain,
            content: String::new(),
            dirty: false,
            word_wrap: false,
            show_find: false,
            find_query: String::new(),
            replace_query: String::new(),
            case_sensitive: false,
            confirm_close: false,
            status_msg: None,
        }
    }
}

pub enum EditorAction {
    None,
    Saved(String),
}

impl EditorState {
    pub fn open_file(&mut self, path: &Path) -> Result<(), String> {
        let meta = fs::metadata(path).map_err(|e| e.to_string())?;
        if meta.is_dir() {
            return Err("Select a file to open in F4 Editor.".to_string());
        }
        if meta.len() > MAX_EDIT_BYTES {
            return Err(format!(
                "File is too large for built-in editor (> {} MB).",
                MAX_EDIT_BYTES / (1024 * 1024)
            ));
        }

        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        if bytes.iter().take(4096).any(|&b| b == 0) {
            return Err(
                "Binary file cannot be opened in F4 text editor. Use F3 Viewer instead."
                    .to_string(),
            );
        }

        let text =
            String::from_utf8(bytes).map_err(|_| "File is not valid UTF-8 text.".to_string())?;

        self.path = Some(path.to_path_buf());
        self.file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.lang = SyntaxLang::from_path(path);
        self.content = text;
        self.dirty = false;
        self.show_find = false;
        self.confirm_close = false;
        self.status_msg = None;
        self.open = true;
        Ok(())
    }

    pub fn save(&mut self) -> Result<String, String> {
        let Some(path) = &self.path else {
            return Err("No file path set.".to_string());
        };
        fs::write(path, self.content.as_bytes()).map_err(|e| e.to_string())?;
        self.dirty = false;
        self.confirm_close = false;
        let msg = format!("Saved {}", self.file_name);
        self.status_msg = Some(msg.clone());
        Ok(msg)
    }

    pub fn count_matches(&self) -> usize {
        count_occurrences(&self.content, &self.find_query, self.case_sensitive)
    }

    pub fn replace_all(&mut self) -> usize {
        if self.find_query.is_empty() {
            return 0;
        }
        let (replaced, count) = replace_occurrences(
            &self.content,
            &self.find_query,
            &self.replace_query,
            self.case_sensitive,
        );
        if count > 0 {
            self.content = replaced;
            self.dirty = true;
            self.status_msg = Some(format!("Replaced {count} occurrence(s)"));
        }
        count
    }

    pub fn render_window(&mut self, ctx: &Context) -> EditorAction {
        if !self.open {
            return EditorAction::None;
        }

        let mut action = EditorAction::None;

        // Global editor shortcuts
        let (ctrl_s, ctrl_f, esc) = ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            (
                ctrl && i.key_pressed(Key::S),
                ctrl && i.key_pressed(Key::F),
                i.key_pressed(Key::Escape),
            )
        });

        if ctrl_s {
            match self.save() {
                Ok(msg) => action = EditorAction::Saved(msg),
                Err(err) => self.status_msg = Some(format!("Save failed: {err}")),
            }
        }
        if ctrl_f {
            self.show_find = !self.show_find;
        }
        if esc {
            if self.show_find {
                self.show_find = false;
            } else if self.dirty {
                self.confirm_close = true;
            } else {
                self.open = false;
                return action;
            }
        }

        let dirty_mark = if self.dirty { " •" } else { "" };
        let title = format!("FileRift Editor — {}{dirty_mark}", self.file_name);

        let screen = ctx.screen_rect().size();
        let win_size = vec2((screen.x * 0.86).max(560.0), (screen.y * 0.84).max(420.0));

        let mut keep_open = true;
        egui::Window::new(title)
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size(win_size)
            .show(ctx, |ui| {
                // Toolbar
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(self.dirty, egui::Button::new("Save (Ctrl+S)").small())
                        .clicked()
                    {
                        match self.save() {
                            Ok(msg) => action = EditorAction::Saved(msg),
                            Err(err) => self.status_msg = Some(format!("Save failed: {err}")),
                        }
                    }
                    if ui
                        .selectable_label(self.show_find, "Find / Replace (Ctrl+F)")
                        .clicked()
                    {
                        self.show_find = !self.show_find;
                    }
                    ui.checkbox(&mut self.word_wrap, "Word Wrap");

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Close (Esc)").clicked() {
                            if self.dirty {
                                self.confirm_close = true;
                            } else {
                                self.open = false;
                            }
                        }
                    });
                });

                // Unsaved changes confirmation bar
                if self.confirm_close {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.colored_label(ui.visuals().warn_fg_color, "You have unsaved changes:");
                        if ui.small_button("Save & Close").clicked() {
                            match self.save() {
                                Ok(msg) => {
                                    action = EditorAction::Saved(msg);
                                    self.open = false;
                                }
                                Err(err) => self.status_msg = Some(format!("Save failed: {err}")),
                            }
                        }
                        if ui.small_button("Discard").clicked() {
                            self.dirty = false;
                            self.confirm_close = false;
                            self.open = false;
                        }
                        if ui.small_button("Cancel").clicked() {
                            self.confirm_close = false;
                        }
                    });
                }

                // Find & Replace bar
                if self.show_find {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Find:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.find_query)
                                .desired_width(160.0)
                                .font(egui::TextStyle::Monospace),
                        );
                        ui.label("Replace:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.replace_query)
                                .desired_width(160.0)
                                .font(egui::TextStyle::Monospace),
                        );
                        ui.checkbox(&mut self.case_sensitive, "Aa");
                        if ui.small_button("Replace All").clicked() {
                            self.replace_all();
                        }
                        if !self.find_query.is_empty() {
                            let matches = self.count_matches();
                            ui.small(format!("{matches} match(es)"));
                        }
                    });
                }

                ui.separator();

                // Main editor area with line numbers gutter
                let status_h = 24.0;
                let edit_h = (ui.available_height() - status_h).max(160.0);
                let lang = self.lang;
                let is_dark = ui.visuals().dark_mode;
                let default_fg = ui.visuals().text_color();
                let gutter_fg = ui.visuals().weak_text_color();
                let word_wrap = self.word_wrap;

                ScrollArea::both()
                    .id_salt("f4_editor_scroll")
                    .max_height(edit_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            let line_count = self.content.lines().count().max(1);
                            let mut gutter = String::with_capacity(line_count * 5);
                            for n in 1..=line_count {
                                gutter.push_str(&format!("{n:>4}\n"));
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(gutter)
                                        .monospace()
                                        .size(13.0)
                                        .color(gutter_fg),
                                )
                                .selectable(false),
                            );
                            ui.separator();

                            let mut layouter = move |ui: &Ui, text: &str, wrap_width: f32| {
                                let mut job = highlight_syntax(text, lang, is_dark, default_fg);
                                if word_wrap {
                                    job.wrap.max_width = wrap_width;
                                }
                                ui.fonts(|f| f.layout_job(job))
                            };

                            let resp = ui.add_sized(
                                [ui.available_width().max(400.0), edit_h],
                                egui::TextEdit::multiline(&mut self.content)
                                    .font(egui::TextStyle::Monospace)
                                    .code_editor()
                                    .lock_focus(true)
                                    .layouter(&mut layouter),
                            );
                            if resp.changed() {
                                self.dirty = true;
                                self.status_msg = None;
                            }
                        });
                    });

                // Status bar
                ui.separator();
                ui.horizontal(|ui| {
                    let lines = self.content.lines().count().max(1);
                    let chars = self.content.chars().count();
                    let state_str = if self.dirty { "Modified" } else { "Saved" };
                    ui.small(format!(
                        "{}  |  {} lines, {} chars  |  UTF-8  |  {}",
                        self.lang.label(),
                        lines,
                        chars,
                        state_str
                    ));
                    if let Some(msg) = &self.status_msg {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.small(RichText::new(msg).strong());
                        });
                    }
                });
            });

        if !keep_open {
            if self.dirty {
                self.confirm_close = true;
            } else {
                self.open = false;
            }
        }

        action
    }
}

fn highlight_syntax(text: &str, lang: SyntaxLang, is_dark: bool, default_fg: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = FontId::new(13.0, FontFamily::Monospace);

    if lang == SyntaxLang::Plain {
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: font,
                color: default_fg,
                ..Default::default()
            },
        );
        return job;
    }

    let (kw_col, str_col, num_col, comment_col, tag_col) = if is_dark {
        (
            Color32::from_rgb(125, 211, 252), // sky
            Color32::from_rgb(134, 239, 172), // green
            Color32::from_rgb(253, 186, 116), // orange
            Color32::from_rgb(148, 163, 184), // muted slate
            Color32::from_rgb(196, 181, 253), // violet
        )
    } else {
        (
            Color32::from_rgb(3, 105, 161),   // deep blue
            Color32::from_rgb(21, 128, 61),   // deep green
            Color32::from_rgb(194, 65, 12),   // burnt orange
            Color32::from_rgb(100, 116, 139), // slate
            Color32::from_rgb(109, 40, 217),  // deep violet
        )
    };

    let push = |job: &mut LayoutJob, slice: &str, color: Color32| {
        if !slice.is_empty() {
            job.append(
                slice,
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color,
                    ..Default::default()
                },
            );
        }
    };

    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();

        // Full-line comments & Markdown headings / Config section headers
        if matches!(
            lang,
            SyntaxLang::Python | SyntaxLang::Shell | SyntaxLang::Config
        ) && trimmed.starts_with('#')
        {
            push(&mut job, line, comment_col);
            continue;
        }
        if matches!(lang, SyntaxLang::Rust | SyntaxLang::CLike) && trimmed.starts_with("//") {
            push(&mut job, line, comment_col);
            continue;
        }
        if lang == SyntaxLang::Markdown && trimmed.starts_with('#') {
            push(&mut job, line, kw_col);
            continue;
        }
        if lang == SyntaxLang::Config
            && trimmed.starts_with('[')
            && trimmed.trim_end().ends_with(']')
        {
            push(&mut job, line, tag_col);
            continue;
        }

        // Tokenize line
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let rest = &line[i..];
            // Inline comments
            if matches!(lang, SyntaxLang::Rust | SyntaxLang::CLike) && rest.starts_with("//") {
                push(&mut job, rest, comment_col);
                break;
            }
            if matches!(
                lang,
                SyntaxLang::Python | SyntaxLang::Shell | SyntaxLang::Config
            ) && bytes[i] == b'#'
            {
                push(&mut job, rest, comment_col);
                break;
            }

            // Strings ("..." or '...')
            if bytes[i] == b'"' || (bytes[i] == b'\'' && lang != SyntaxLang::Rust) {
                let quote = bytes[i];
                let mut end = i + 1;
                while end < bytes.len() {
                    if bytes[end] == b'\\' && end + 1 < bytes.len() {
                        end += 2;
                        continue;
                    }
                    if bytes[end] == quote {
                        end += 1;
                        break;
                    }
                    end += 1;
                }
                push(&mut job, &line[i..end], str_col);
                i = end;
                continue;
            }

            // Markup tags <...>
            if lang == SyntaxLang::Markup && bytes[i] == b'<' {
                let end = rest.find('>').map(|o| i + o + 1).unwrap_or(bytes.len());
                push(&mut job, &line[i..end], tag_col);
                i = end;
                continue;
            }

            // Numbers
            if bytes[i].is_ascii_digit() {
                let mut end = i + 1;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric()
                        || bytes[end] == b'.'
                        || bytes[end] == b'_')
                {
                    end += 1;
                }
                push(&mut job, &line[i..end], num_col);
                i = end;
                continue;
            }

            // Identifiers / keywords
            if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
                let mut end = i + 1;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                let word = &line[i..end];
                let color = if is_keyword(lang, word) {
                    kw_col
                } else {
                    default_fg
                };
                push(&mut job, word, color);
                i = end;
                continue;
            }

            // Advance by one full UTF-8 char
            let ch_len = rest.chars().next().map(char::len_utf8).unwrap_or(1);
            push(&mut job, &line[i..i + ch_len], default_fg);
            i += ch_len;
        }
    }

    job
}

fn is_keyword(lang: SyntaxLang, word: &str) -> bool {
    match lang {
        SyntaxLang::Rust => matches!(
            word,
            "fn" | "let"
                | "mut"
                | "pub"
                | "struct"
                | "enum"
                | "impl"
                | "trait"
                | "use"
                | "mod"
                | "if"
                | "else"
                | "match"
                | "for"
                | "while"
                | "loop"
                | "return"
                | "break"
                | "continue"
                | "const"
                | "static"
                | "type"
                | "where"
                | "async"
                | "await"
                | "true"
                | "false"
                | "Self"
                | "self"
                | "crate"
                | "super"
        ),
        SyntaxLang::CLike => matches!(
            word,
            "if" | "else"
                | "for"
                | "while"
                | "return"
                | "switch"
                | "case"
                | "break"
                | "continue"
                | "const"
                | "let"
                | "var"
                | "function"
                | "class"
                | "struct"
                | "enum"
                | "import"
                | "export"
                | "from"
                | "async"
                | "await"
                | "true"
                | "false"
                | "null"
                | "void"
                | "int"
                | "bool"
                | "char"
                | "float"
                | "double"
        ),
        SyntaxLang::Python => matches!(
            word,
            "def"
                | "class"
                | "import"
                | "from"
                | "as"
                | "if"
                | "elif"
                | "else"
                | "for"
                | "while"
                | "return"
                | "yield"
                | "with"
                | "try"
                | "except"
                | "finally"
                | "True"
                | "False"
                | "None"
                | "and"
                | "or"
                | "not"
                | "in"
                | "is"
                | "pass"
                | "async"
                | "await"
        ),
        SyntaxLang::Shell => matches!(
            word,
            "if" | "then"
                | "else"
                | "elif"
                | "fi"
                | "for"
                | "in"
                | "do"
                | "done"
                | "while"
                | "case"
                | "esac"
                | "function"
                | "export"
                | "local"
                | "return"
                | "exit"
        ),
        SyntaxLang::Json => matches!(word, "true" | "false" | "null"),
        SyntaxLang::Config => matches!(word, "true" | "false" | "yes" | "no" | "on" | "off"),
        _ => false,
    }
}

fn count_occurrences(haystack: &str, needle: &str, case_sensitive: bool) -> usize {
    if needle.is_empty() {
        return 0;
    }
    if case_sensitive {
        haystack.matches(needle).count()
    } else {
        haystack
            .to_lowercase()
            .matches(&needle.to_lowercase())
            .count()
    }
}

fn replace_occurrences(
    haystack: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
) -> (String, usize) {
    if needle.is_empty() {
        return (haystack.to_string(), 0);
    }
    if case_sensitive {
        let count = haystack.matches(needle).count();
        (haystack.replace(needle, replacement), count)
    } else {
        let lower_hay = haystack.to_lowercase();
        let lower_needle = needle.to_lowercase();
        let mut out = String::with_capacity(haystack.len());
        let mut last = 0usize;
        let mut count = 0usize;
        for (idx, _) in lower_hay.match_indices(&lower_needle) {
            if idx >= last && idx + needle.len() <= haystack.len() {
                out.push_str(&haystack[last..idx]);
                out.push_str(replacement);
                last = idx + needle.len();
                count += 1;
            }
        }
        out.push_str(&haystack[last..]);
        (out, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_syntax_languages_from_extension() {
        assert_eq!(
            SyntaxLang::from_path(Path::new("main.rs")),
            SyntaxLang::Rust
        );
        assert_eq!(
            SyntaxLang::from_path(Path::new("README.md")),
            SyntaxLang::Markdown
        );
        assert_eq!(
            SyntaxLang::from_path(Path::new("Cargo.toml")),
            SyntaxLang::Config
        );
        assert_eq!(
            SyntaxLang::from_path(Path::new("index.html")),
            SyntaxLang::Markup
        );
        assert_eq!(
            SyntaxLang::from_path(Path::new("notes.txt")),
            SyntaxLang::Plain
        );
    }

    #[test]
    fn finds_and_replaces_case_insensitive() {
        assert_eq!(count_occurrences("Foo bar FOO", "foo", false), 2);
        assert_eq!(count_occurrences("Foo bar FOO", "foo", true), 0);
        let (res, count) = replace_occurrences("Hello world, HELLO!", "hello", "Hi", false);
        assert_eq!(count, 2);
        assert_eq!(res, "Hi world, Hi!");
    }
}
