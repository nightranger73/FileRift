# FileRift

A fast, cross-platform **dual-pane file manager** written in pure **Rust** (`egui` / `eframe`), inspired by [Double Commander](https://github.com/doublecmd/doublecmd).

## Current Features (`v0.3.1`)

- **Dual-pane keyboard-first UI with multi-tabs**: independent sortable panes (Name, Ext, Size, Modified), multiple tabs per pane (`Ctrl+T` / `Ctrl+W` / `Ctrl+PgDn`), menu bar (`File`, `View`, `Tabs`, `Settings`, `Help`), mount/drive quick-bars, editable path bars, and Double Commander bottom function-key bar.
- **Persistent Preferences (`Ctrl+,`)**: customize panel colors (or sync from active Qt6/system theme), UI/monospace font sizes, file list font family, and icon size (`12–26 px`), saved automatically to `~/.config/filerift/settings.json`.
- **Flat monochromatic vector icons**: crisp `egui::Painter` icons for toolbar actions and file types that automatically adapt to your active theme.
- **Native system & Linux Qt6 theme integration**: automatically reads your active Qt6 color scheme (`qt6ct`, `kdeglobals`, `Kvantum`) with automatic light/dark detection, plus a manual `System` / `Light` / `Dark` switcher.
- **Full file operations, right-click menu & system Trash**: `Space`/`Insert`/`Ctrl+Click`/`Ctrl+A` multi-selection, right-click context menu (Open, Open with System App, Copy Full Path, View/Edit/Pack/Trash/Delete), `Shift+F4` New File (opens immediately in Editor), `F5` Copy, `F6` Move, `Shift+F6` Rename, `F7` MkDir, `F8` Move to system Trash (FreeDesktop Trash Spec / Windows Recycle Bin), `Shift+F8` Permanent Delete.
- **Magic-byte + extension file detection**: identifies PDF, images (`PNG`, `JPEG`, `GIF`, `WebP`), video, archives, Office/OpenDocument (`DOC`, `DOCX`, `XLS`, `XLSX`, `ODT`, `ODS`), HTML, Markdown, and plain text.
- **Native multi-format Archive VFS**:
  - Browse inside `.zip`, `.tar`, `.tar.gz`/`.tgz`, `.tar.bz2`/`.tbz2`, `.tar.xz`/`.txz`, `.tar.zst`/`.tzst`, `.7z` (native Rust), and `.rar` (via system `7z`/`unrar`/`bsdtar` fallback) like regular directories (`Enter` to enter, `Backspace` / `..` to exit).
  - Extract selected items or full archives to the opposite pane with `F5`.
  - Pack selected files/folders into `.zip`, `.tar.gz`, or `.7z` with `Alt+F5` (or the `Pack` toolbar button).
- **Native `F3` Viewer & `Ctrl+Q` Quick Preview**:
  - Print-ready paper-sheet rendering for `TXT`, `Markdown`, `HTML`, `DOCX`, `ODT`, and legacy `DOC` (headings, lists, blockquotes, code blocks, tables) with `Paper Sheet` / `Raw Source` toggles.
  - Native multi-sheet spreadsheet viewer for `XLS`, `XLSX`, `ODS`, and `CSV` (`calamine`) with sheet tabs and column/row headers.
  - Print-ready multi-page `PDF` viewer (`Prev` / `Next` page, zoom `Fit` / `100%` / `+` / `-`, via `poppler`/`mutool` with text fallback).
  - Native image viewer (`PNG`, `JPEG`, `GIF`, `WebP`) with zoom controls.
  - Video preview (`MP4`, `MKV`, `WebM`, `AVI`, `MOV`) with metadata and interactive timeline scrubbing (`ffmpeg`/`ffprobe`).
  - Automatic hex dump view for binary files, and in-memory preview even for files inside `.zip`, `.tar.*`, and `.7z` archives.
- **Built-in `F4` Editor**:
  - Theme-adaptive syntax highlighting (Rust, C/JS/TS, Python, Shell, HTML/XML, Markdown, JSON, TOML/YAML/INI), line numbers gutter, word wrap toggle.
  - Inline Find & Replace (`Ctrl+F`) with match counter and case-sensitivity toggle, `Ctrl+S` save with automatic pane refresh, and unsaved-changes guard on close (`Esc`).
- **Navigation History, Quick Filter, Hotlist & Session Restore**:
  - Per-tab navigation history (`Alt+Left` / `Alt+Right` + `◀`/`▶` buttons).
  - Instant inline Quick Filter (`/`) to filter entries live as you type.
  - Persistent Directory Hotlist / Bookmarks (`Ctrl+D` + `Bookmarks` menu).
  - Automatic session save/restore (`~/.config/filerift/session.json`) of all open tabs across both panes.
- **Advanced Recursive File Search (`Alt+F7`)**: non-blocking background search with wildcard globs (`*`, `?`) or substring matching, optional full-text content grep (with line numbers and snippets), Stop/cancel support, and one-click `Go to File`, `View (F3)`, or `Edit (F4)`.
- **Multi-Rename Tool (`Ctrl+M`) & Compare Directories (`Shift+F2`)**:
  - Batch rename with `[N]` (name), `[E]` (extension), `[C]` (padded counter) masks, Search & Replace, Case transforms (`lower`/`UPPER`/`Title`), conflict detection, and live preview.
  - Side-by-side directory comparison highlighting unique, differently-sized, or newer files in both panes.
- **Properties, Permissions, Checksums, Folder Sizing & Integrated Command Line**:
  - `Alt+Enter` Properties dialog with interactive POSIX `r/w/x` (`chmod`) permissions editor, symlink target display, recursive folder size calculator, and pure-Rust **SHA-256 & MD5** checksum computation with clipboard copy.
  - `Alt+Shift+Enter` calculates recursive sizes of all folders in the active pane directly in the `Size` column.
  - Integrated Double Commander-style **Command Line bar** at the bottom (`Enter` executes in active directory with captured output viewer) and **`F9` Open Terminal Here**.
- **Packaging & CI workflows**: GitHub Actions for `.deb`, `.rpm` (Fedora & openSUSE), `.AppImage`, Windows NSIS installer, and Arch Linux `PKGBUILD`.

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Tab` | Switch active pane |
| `ArrowUp` / `ArrowDown` | Move cursor |
| `Enter` / Double-click | Open directory, enter archive VFS, or open file with system app |
| `Backspace` | Go to parent directory / exit archive |
| `Space` / `Insert` | Toggle selection on current item |
| `Ctrl+A` / `Esc` | Select all / Clear selection |
| `F3` | Open Native Viewer (`TXT`, `MD`, `HTML`, `PDF`, `DOC`/`DOCX`/`ODT`, `XLS`/`XLSX`/`ODS`, images, video, hex) |
| `F4` / `Shift+F4` | Open Built-in Editor / Create new file & open in Editor |
| `F5` | Copy to opposite pane (or Extract when inside an archive) |
| `Alt+F5` | Pack selected items to `.zip`, `.tar.gz`, or `.7z` |
| `F6` / `Shift+F6` | Move to opposite pane / Rename in place |
| `F7` / `Alt+F7` | Create new directory / Open recursive File Search & Grep |
| `F8` / `Shift+F8` | Move selected item(s) to system Trash / Delete permanently |
| `Ctrl+Q` | Toggle Quick Preview in opposite pane |
| `Ctrl+H` | Toggle hidden files |
| `Ctrl+R` | Refresh active pane |
| `Ctrl+U` | Swap left and right panes |
| `Ctrl+T` / `Ctrl+W` | New tab / Close active tab |
| `Ctrl+PgDn` | Switch to next tab in active pane |
| `Ctrl+M` | Open Multi-Rename Tool for selected items |
| `Shift+F2` | Compare Left & Right directories (select differing/unique files) |
| `Alt+Enter` | Open File/Folder Properties, POSIX `chmod` editor, and SHA-256/MD5 checksums |
| `Alt+Shift+Enter` | Calculate recursive sizes of all folders in active pane |
| `F9` | Open system terminal in active pane directory |
| `Ctrl+Down` | Focus the bottom Command Line bar |
| `Ctrl+,` | Open Preferences / Settings window |
| `Ctrl+D` | Open Directory Hotlist / Bookmarks |
| `Alt+Left` / `Alt+Right` | Navigate back / forward in tab history |
| `/` | Open inline Quick Filter in active pane |

## Roadmap

- [x] **Milestone 1**: Cargo workspace, magic-byte file detection, CI/packaging workflows
- [x] **Milestone 2**: File operations (`F5`–`F8`, `Shift+F6`), multi-selection, mounts, flat monochrome icons, Linux Qt6 theme palette
- [x] **Milestone 3**: Native multi-format archive VFS browsing, extraction, and packing
- [x] **Milestone 4**: `F3` Viewer & `Ctrl+Q` Quick Preview with print-style rendering for `TXT`, `MD`, `HTML`, and images (`GIF`, `JPEG`, `PNG`, `WebP`)
- [x] **Milestone 5**: Native `PDF`, `DOC`/`DOCX`/`ODT`, `XLS`/`XLSX`/`ODS`, and Video preview/playback
- [x] **Milestone 6**: Built-in `F4` Editor with syntax highlighting and save/search
- [x] **Milestone 7**: Multi-tabs, menu bar, Preferences, Quick Filter (`/`), history (`Alt+Left`/`Right`), Directory Hotlist (`Ctrl+D`), and session restore
- [x] **Milestone 8**: Right-click context menu, open with system app, `Shift+F4` new file, Trash (`F8`) vs permanent delete (`Shift+F8`)
- [x] **Milestone 9**: Advanced recursive file search (`Alt+F7` with glob/regex and content grep)
- [x] **Milestone 10**: Multi-Rename Tool (`Ctrl+M`) and Compare Directories (`Shift+F2`)
- [x] **Milestone 11**: File properties & permissions (`Alt+Enter`), folder size calculation, SHA256/MD5 checksums, Command Line bar & Open Terminal (`F9`)

## Building from Source

### Requirements
- Rust toolchain (`cargo`, `rustc`)
- On Linux: OpenGL / Wayland / X11 development libraries (`libxkbcommon`, `wayland`, `libglvnd`, `libx11`)

### Run locally
```bash
cargo run --release
```

### Run tests
```bash
cargo test --workspace
```

### Packaging
- **Arch Linux**: `cd packaging/arch && makepkg -si`
- **Debian / Ubuntu (`.deb`)**: `cargo install cargo-deb && cargo build --release -p filerift-ui && cargo deb -p filerift-ui --no-build`
- **Fedora / openSUSE (`.rpm`)**: see [packaging/rpm/filerift.spec](packaging/rpm/filerift.spec)
- **Windows (NSIS `.exe`)**: see [packaging/windows/filerift.nsi](packaging/windows/filerift.nsi)
- **Automated releases**: push a `v*` tag to trigger [.github/workflows/release.yml](.github/workflows/release.yml)

## License

GNU General Public License v3.0 — see [LICENSE](LICENSE).
