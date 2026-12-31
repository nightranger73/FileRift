%global debug_package %{nil}

Name:           filerift
Version:        %{?version}%{!?version:0.3.5}
Release:        1%{?dist}
Summary:        Dual-pane file manager in Rust inspired by Double Commander

License:        GPL-3.0-or-later
URL:            https://github.com/nightranger73/FileRift
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  gcc
BuildRequires:  pkgconfig
BuildRequires:  libxkbcommon-devel
BuildRequires:  wayland-devel
BuildRequires:  libX11-devel

%if 0%{?suse_version}
BuildRequires:  Mesa-libGL-devel
Requires:       libxkbcommon0
Requires:       libwayland-client0
%else
BuildRequires:  mesa-libGL-devel
Requires:       libxkbcommon
Requires:       libwayland-client
%endif

%description
FileRift is a fast, cross-platform dual-pane file manager written in pure Rust
with egui/winit, inspired by Double Commander, with native archive support,
F3 Viewer, F4 Editor, and Ctrl+Q Quick Preview.

%prep
%autosetup -n %{name}-%{version}

%build
cargo build --release -p filerift-ui

%install
install -Dm755 target/release/filerift %{buildroot}%{_bindir}/filerift
install -Dm644 packaging/linux/filerift.desktop %{buildroot}%{_datadir}/applications/filerift.desktop
install -Dm644 assets/filerift.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/filerift.png

%files
%license LICENSE
%doc README.md
%{_bindir}/filerift
%{_datadir}/applications/filerift.desktop
%{_datadir}/icons/hicolor/256x256/apps/filerift.png

%changelog
* Thu Dec 31 2026 nightranger73 - 0.3.5-1
- Switch UI host loop to direct winit + glutin + egui_glow with physical Menu/ContextMenu key support
- Make unified context menu (Menu key & right-click) fully keyboard-navigable (Up/Down, Home/End, Enter, Esc)
- Add Shift+Up/Shift+Down file selection, Single Instance mode setting, and viewport-constrained wrapping for MD/HTML/Office previews with optional plain text Word Wrap

* Thu Dec 31 2026 nightranger73 - 0.3.1-1
- Restrict Tab exclusively to switching Left/Right panes and add Ctrl+Down to focus Command Line bar

* Thu Dec 31 2026 nightranger73 - 0.3.0-1
- Fix table row striping on white Paper Sheet in dark mode (MD, HTML, DOCX, ODT, spreadsheets, PDF)
- Expose Wayland app_id and X11 WM_CLASS (filerift) with StartupWMClass desktop entry

* Thu Dec 31 2026 nightranger73 - 0.2.5-1
- Auto-scroll file list to keep keyboard cursor visible and add PageUp/PageDown/Home/End navigation
- Disable debuginfo/debugsource RPMs and add AppImage zsync update metadata

* Wed Dec 30 2026 nightranger73 - 0.2.4-1
- Add Properties & chmod editor (Alt+Enter), folder size calculation (Alt+Shift+Enter), SHA256/MD5 checksums, Command Line bar, and Open Terminal (F9)

* Wed Dec 30 2026 nightranger73 - 0.2.3-1
- Add Multi-Rename Tool (Ctrl+M) with [N]/[E]/[C] templates and Compare Directories (Shift+F2)

* Wed Dec 30 2026 nightranger73 - 0.2.2-1
- Add non-blocking recursive file search (Alt+F7) with glob matching, content grep, and Go to File

* Wed Dec 30 2026 nightranger73 - 0.2.1-1
- Add right-click context menu, open with system app, Shift+F4 new file, and Trash (F8) vs permanent delete (Shift+F8)

* Wed Dec 30 2026 nightranger73 - 0.2.0-1
- Add multi-tabs per pane, menu bar, and persistent Preferences window
- Add Quick Filter (/), navigation history (Alt+Left/Right), Directory Hotlist (Ctrl+D), and session restore

* Wed Dec 30 2026 nightranger73 - 0.1.4-1
- Add native DOCX, ODT, DOC, XLS/XLSX/ODS, PDF, and Video preview in F3 Viewer and Ctrl+Q Quick Preview
- Add built-in F4 Editor with syntax highlighting, line numbers, Ctrl+F Find/Replace, and Ctrl+S Save

* Wed Dec 30 2026 nightranger73 - 0.1.3-1
- Add native F3 Viewer and Ctrl+Q Quick Preview with print-ready TXT, MD, HTML, and image rendering

* Wed Dec 30 2026 nightranger73 - 0.1.2-1
- Add native .7z archive creation and .rar VFS browsing/extraction fallback

* Wed Dec 30 2026 nightranger73 - 0.1.1-1
- Add native multi-format archive VFS browsing, extraction, and packing
- Add Linux Qt6 system color palette integration (qt6ct, kdeglobals, Kvantum)

* Wed Dec 30 2026 nightranger73 - 0.1.0-1
- Pure-Rust egui/eframe dual-pane file manager build
