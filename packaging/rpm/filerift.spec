Name:           filerift
Version:        %{?version}%{!?version:0.1.0}
Release:        1%{?dist}
Summary:        Dual-pane file manager in Rust inspired by Double Commander

License:        GPL-3.0-or-later
URL:            https://github.com/nightranger73/FileRift
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  gcc
BuildRequires:  gcc-c++
BuildRequires:  pkgconfig
BuildRequires:  nodejs
BuildRequires:  npm
BuildRequires:  gtk3-devel
BuildRequires:  librsvg2-devel

%if 0%{?suse_version}
BuildRequires:  webkit2gtk4-devel
BuildRequires:  libopenssl-devel
Requires:       libwebkit2gtk-4_1-0
Requires:       libgtk-3-0
%else
BuildRequires:  webkit2gtk4.1-devel
BuildRequires:  openssl-devel
Requires:       webkit2gtk4.1
Requires:       gtk3
%endif

%description
FileRift is a cross-platform dual-pane file manager written in Rust, inspired
by Double Commander, with native archive support, F3 Viewer, F4 Editor, and
Ctrl+Q Quick Preview.

%prep
%autosetup -n %{name}-%{version}

%build
npm ci
npm run build
cargo build --release -p filerift --features custom-protocol

%install
install -Dm755 target/release/filerift %{buildroot}%{_bindir}/filerift
install -Dm644 packaging/linux/filerift.desktop %{buildroot}%{_datadir}/applications/filerift.desktop
install -Dm644 src-tauri/icons/icon.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/filerift.png

%files
%license LICENSE
%doc README.md
%{_bindir}/filerift
%{_datadir}/applications/filerift.desktop
%{_datadir}/icons/hicolor/256x256/apps/filerift.png

%changelog
* Wed Dec 30 2026 nightranger73 - 0.1.0-1
- Initial Milestone 1 scaffold for FileRift
