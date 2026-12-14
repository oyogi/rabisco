%global app_id io.github.oyogi.Rabisco
%global model_id siglip2-b32-256-w8
%global model_url https://github.com/oyogi/rabisco/releases/download/model-%{model_id}

Name:           rabisco
Version:        0.5.1
Release:        1%{?dist}
Summary:        Find pictures by sketching what you remember
License:        MIT
URL:            https://github.com/oyogi/rabisco
Source0:        %{url}/archive/v%{version}/%{name}-%{version}.tar.gz
Source1:        %{model_url}/model.json
Source2:        %{model_url}/image.onnx
Source3:        %{model_url}/text.onnx
Source4:        %{model_url}/tokens.bin
Source5:        %{model_url}/tokenizer.bin
Source6:        %{model_url}/NOTICE

BuildRequires:  cargo
BuildRequires:  rust >= 1.92
BuildRequires:  gcc
BuildRequires:  meson
BuildRequires:  blueprint-compiler
BuildRequires:  desktop-file-utils
BuildRequires:  appstream
BuildRequires:  gettext
BuildRequires:  pkgconfig(gtk4)
BuildRequires:  pkgconfig(libadwaita-1)
BuildRequires:  pkgconfig(libnautilus-extension-4)

Requires:       %{name}-model = %{version}-%{release}
Requires:       onnxruntime
Recommends:     %{name}-nautilus

%description
Rabisco finds the pictures in your folders that match a rough sketch: outlines
where they were, colours where they were and, optionally, a few words in any
language. It adds menu items to GNOME Files and searches from the Activities
overview, entirely offline.

%package        nautilus
Summary:        GNOME Files menu items for Rabisco
License:        MIT

%description    nautilus
Adds "Find Similar Pictures" to pictures and "Search by Sketch…" to folders in
GNOME Files. It works with Rabisco from this repository or from Flathub.

%package        model
Summary:        SigLIP 2 encoder used by Rabisco
License:        Apache-2.0
BuildArch:      noarch

%description    model
SigLIP 2 ViT-B/32 (256 px) image and text encoders with 8-bit weights,
exported for ONNX Runtime.

%prep
%autosetup -n %{name}-%{version}
mkdir -p models/%{model_id}
cp -p %{SOURCE1} %{SOURCE2} %{SOURCE3} %{SOURCE4} %{SOURCE5} %{SOURCE6} models/%{model_id}/

%build
%meson -Dprofile=release -Dmodel=models/%{model_id}
%meson_build

%install
%meson_install
%find_lang %{name}
%find_lang %{name}-nautilus

%check
%meson_test

%files -f %{name}.lang
%license LICENSE
%doc README.md
%{_bindir}/rabisco
%{_bindir}/rabisco-cli
%{_datadir}/applications/%{app_id}.desktop
%{_datadir}/metainfo/%{app_id}.metainfo.xml
%{_datadir}/dbus-1/services/%{app_id}.service
%{_datadir}/glib-2.0/schemas/%{app_id}.gschema.xml
%{_datadir}/gnome-shell/search-providers/%{app_id}.search-provider.ini
%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
%{_datadir}/icons/hicolor/symbolic/apps/%{app_id}-symbolic.svg

%files nautilus -f %{name}-nautilus.lang
%license LICENSE
%{_libdir}/nautilus/extensions-4/librabisco-nautilus.so

%files model
%license models/%{model_id}/NOTICE
%dir %{_datadir}/rabisco
%dir %{_datadir}/rabisco/models
%{_datadir}/rabisco/models/%{model_id}/

%changelog
* Mon Dec 14 2026 Yogi Nam - 0.5.1-1
- A picture is always 100% similar to itself

* Mon Dec 14 2026 Yogi Nam - 0.5.0-1
- Ten more languages, hyphenated words in text search, MCP server for AI agents

* Mon Dec 14 2026 Yogi Nam - 0.4.0-1
- GNOME Files extension packaged apart, also for the Flatpak

* Mon Dec 14 2026 Yogi Nam - 0.3.0-1
- Paper option, hide unrelated results, Flatpak support

* Mon Dec 14 2026 Yogi Nam - 0.2.0-1
- Search with a picture from the app, with similarity on each result
- Getting started tour, new icon, accessibility and runtime fixes

* Mon Dec 14 2026 Yogi Nam - 0.1.0-1
- First release
