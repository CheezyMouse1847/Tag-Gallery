Name:           tag-gallery
Version:        1.2.0
Release:        1%{?dist}
Summary:        Tag Gallery — lokalna galeria wielu zrodel booru (18+)
License:        MIT
URL:            https://github.com/CheezyMouse1847/Tag-Gallery
BuildArch:      x86_64
Source0:        tag-gallery
Requires:       webkit2gtk4.1
Requires:       gtk3

%description
Tag Gallery to lokalna aplikacja (serwer Rust + natywne okno GTK/WebKit)
do wyszukiwania i przegladania tresci z wielu publicznych zrodel booru,
z tlumaczem tagow PL->EN i lokalna biblioteka plikow. Wylacznie dla osob
pelnoletnich.

%prep
# Binarka jest dostarczana gotowa (Source0) przez scripts/package-linux.sh.

%build

%install
mkdir -p %{buildroot}%{_bindir}
mkdir -p %{buildroot}%{_datadir}/icons/hicolor/scalable/apps
mkdir -p %{buildroot}%{_datadir}/applications
install -m 0755 %{_sourcedir}/tag-gallery %{buildroot}%{_bindir}/tag-gallery
install -m 0644 %{_sourcedir}/icon.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/tag-gallery.svg
install -m 0644 %{_sourcedir}/tag-gallery.desktop %{buildroot}%{_datadir}/applications/tag-gallery.desktop

%files
%{_bindir}/tag-gallery
%{_datadir}/icons/hicolor/scalable/apps/tag-gallery.svg
%{_datadir}/applications/tag-gallery.desktop

%changelog
* Sun Dec 27 2026 Tag Gallery packager - 1.2.0-1
- Pierwsze wydanie pakietowe (binarka prebuilt z scripts/package-linux.sh).
