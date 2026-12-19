# Used by .github/workflows/release.yml. The files come from `make install`
# (staged in %{stagedir}), so the RPM has the same layout as every other package.
#
#   rpmbuild -bb --define "_topdir $PWD/rpmbuild" \
#            --define "pkgversion 0.5.0" --define "stagedir $PWD/stage" \
#            packaging/rpm/nazra.spec
%global debug_package %{nil}
%global app_id io.github.ahmed_x86.Nazra

Name:           nazra
Version:        %{pkgversion}
Release:        1%{?dist}
Summary:        Minimal image viewer for Linux
License:        MIT
URL:            https://github.com/ahmed-x86/nazra
Requires:       hicolor-icon-theme
Requires:       shared-mime-info

%description
Nazra (Arabic for "a glance") is a minimal image viewer with a classic
photo-viewer look, built with Rust and Slint. It detects the format from the
file contents and applies the EXIF orientation. It registers itself in the
application menu and in the "Open With" list of file managers.

%prep

%build

%install
cp -a %{stagedir}/. %{buildroot}/

%files
%license %{_datadir}/licenses/nazra/LICENSE
%doc %{_datadir}/doc/nazra/README.md
%doc %{_datadir}/doc/nazra/CHANGELOG.md
%{_bindir}/nazra
%{_datadir}/applications/%{app_id}.desktop
%{_datadir}/metainfo/%{app_id}.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/%{app_id}.*
%{_mandir}/man1/nazra.1*
%dir %{_datadir}/licenses/nazra
%dir %{_datadir}/doc/nazra
