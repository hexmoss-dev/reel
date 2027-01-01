# Link against Fedora's shared libopus by dropping opusic-sys's bundled default.
%bcond system_opus 1

%global app_id org.hexmoss.Reel
# Line-table debuginfo preserves -debuginfo/-debugsource packages with half the link memory.
%global rustflags_debuginfo 1

Name:           reel
# The release workflow and Copr set Version to the tag they build.
Version:        0.5.2
Release:        1%{?dist}
Summary:        Watch videos

# Own crate: GPL-3.0-or-later.
# Statically linked dependency breakdown is installed in LICENSE.dependencies.
License:        (0BSD OR Apache-2.0 OR MIT) AND Apache-2.0 AND (Apache-2.0 OR Apache-2.0 WITH LLVM-exception OR MIT) AND (Apache-2.0 OR GPL-2.0-only) AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR MIT) AND (Apache-2.0 OR MIT OR Zlib) AND BSD-2-Clause AND BSD-3-Clause AND GPL-3.0-or-later AND ISC AND MIT AND (MIT OR Unlicense) AND MPL-2.0 AND Unicode-3.0 AND Zlib
URL:            https://github.com/hexmoss-dev/reel
Source0:        %{url}/archive/refs/tags/v%{version}.tar.gz#/%{name}-%{version}.tar.gz
# Offline vendored crate sources produced for each tagged release.
Source1:        %{url}/releases/download/v%{version}/%{name}-%{version}-vendor.tar.xz

# Matches the architectures supported by the meridian runtime packages.
ExclusiveArch:  x86_64 aarch64 riscv64

BuildRequires:  appstream
BuildRequires:  cargo-rpm-macros >= 24
BuildRequires:  clang-devel
BuildRequires:  desktop-file-utils
BuildRequires:  gcc
BuildRequires:  rust >= 1.92
BuildRequires:  pkgconfig(fontconfig)
BuildRequires:  pkgconfig(libpipewire-0.3)
BuildRequires:  pkgconfig(libspa-0.2)
BuildRequires:  pkgconfig(wayland-client)
BuildRequires:  pkgconfig(xkbcommon)
%if %{with system_opus}
BuildRequires:  pkgconfig(opus) >= 1.5.0
BuildRequires:  python3
%else
BuildRequires:  cmake
%endif

# Reel runs in a meridian session with Vulkan rendering and optional software
# video decoders plus yt-dlp for web video URLs.
Requires:       meridian
Requires:       meridian-picture-loader%{?_isa}
Requires:       vulkan-loader%{?_isa}
Requires:       hicolor-icon-theme
Recommends:     libdav1d%{?_isa}
Recommends:     libde265%{?_isa}
Suggests:       yt-dlp

%description
Reel is the video player of the Meridian desktop, written in Rust. Open local
video files or network streams, switch audio and subtitle tracks, adjust
playback speed, and resume watching from the start page.

Reel plays H.264, H.265, and AV1 video in MP4, Matroska, WebM, and HLS streams
with GPU decoding and software fallback, loads sidecar and embedded text
subtitles, resolves web video URLs through yt-dlp when installed, inhibits
sleep while playing, and publishes playback controls over MPRIS2.

%prep
%autosetup -n %{name}-%{version} -b 1
%cargo_prep -v vendor
# Upstream crates occasionally ship executable source files whose #![...]
# attributes trip brp-mangle-shebangs when copied into debugsource.
find vendor -type f \( -name '*.rs' -o -name '*.c' -o -name '*.h' \) -perm /111 -exec chmod -x {} +
%if %{with system_opus}
# opus 0.4 enables opusic-sys's bundled default unconditionally; drop it and
# remove the bundled C tree so pkg-config resolves Fedora's shared libopus.
python3 - <<'PY'
import glob, hashlib, json, pathlib, shutil
manifests = sorted(glob.glob("vendor/opusic-sys*/Cargo.toml"))
if not manifests:
    raise SystemExit("no vendored opusic-sys crate found")
for manifest_str in manifests:
    manifest = pathlib.Path(manifest_str)
    original = manifest.read_text(encoding="utf-8")
    updated = original.replace('default = ["bundled"]', "default = []", 1)
    if updated == original:
        raise SystemExit(f"expected bundled default feature in {manifest}")
    manifest.write_text(updated, encoding="utf-8")
    bundled_dir = manifest.parent / "opus"
    if bundled_dir.is_dir():
        shutil.rmtree(bundled_dir)
    checksum_path = manifest.parent / ".cargo-checksum.json"
    checksum = json.loads(checksum_path.read_text(encoding="utf-8"))
    files = {k: v for k, v in checksum["files"].items() if not k.startswith("opus/")}
    files["Cargo.toml"] = hashlib.sha256(updated.encode("utf-8")).hexdigest()
    checksum["files"] = files
    checksum_path.write_text(json.dumps(checksum, separators=(",", ":")), encoding="utf-8")
PY
%endif

%build
%{cargo_build}

%cargo_license_summary
%{cargo_license} > LICENSE.dependencies
%cargo_vendor_manifest
chmod 0644 LICENSE.dependencies cargo-vendor.txt

%install
install -Dpm 0755 target/rpm/reel %{buildroot}%{_bindir}/reel

install -Dpm 0644 data/%{app_id}.desktop \
  %{buildroot}%{_datadir}/applications/%{app_id}.desktop
install -Dpm 0644 data/%{app_id}.metainfo.xml \
  %{buildroot}%{_metainfodir}/%{app_id}.metainfo.xml
install -Dpm 0644 data/icons/hicolor/scalable/apps/%{app_id}.svg \
  %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
install -Dpm 0644 data/icons/hicolor/symbolic/apps/%{app_id}-symbolic.svg \
  %{buildroot}%{_datadir}/icons/hicolor/symbolic/apps/%{app_id}-symbolic.svg

# English strings are compiled in; tag runtime Fluent catalogs with %%lang.
: > %{name}.lang
for catalog in locale/*/reel.ftl; do
  lang=$(basename "$(dirname "$catalog")")
  [ "$lang" = "en-US" ] && continue
  rpm_lang="${lang//-/_}"
  install -Dpm 0644 "$catalog" "%{buildroot}%{_datadir}/locale/${lang}/reel.ftl"
  echo "%%lang(${rpm_lang}) %{_datadir}/locale/${lang}/reel.ftl" >> %{name}.lang
done
sort -u -o %{name}.lang %{name}.lang
# Clear inherited setgid or default ACL bits on staged directories.
find %{buildroot} -type d -exec chmod 00755 {} +

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.desktop
appstreamcli validate --no-net --pedantic %{buildroot}%{_metainfodir}/%{app_id}.metainfo.xml
test -x %{buildroot}%{_bindir}/reel

%files -f %{name}.lang
%license LICENSE
%license LICENSE.dependencies
%license cargo-vendor.txt
%doc README.md docs
%{_bindir}/reel
%{_datadir}/applications/%{app_id}.desktop
%{_metainfodir}/%{app_id}.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
%{_datadir}/icons/hicolor/symbolic/apps/%{app_id}-symbolic.svg

%changelog
* Fri Jan 01 2027 sachesi <xsachesi@pm.me> - 0.5.2-1
- Build against meridian-toolkit, meridian-media, and meridian crates 0.12.1 with runtime VA-API hardware video decoding
- Add openSUSE OBS and Arch AUR packaging

* Wed Dec 30 2026 sachesi <xsachesi@pm.me> - 0.5.1-1
- Build against meridian-toolkit and meridian-media 0.11.2 for touch video control hit-testing and inline submenu alignment

* Wed Dec 30 2026 sachesi <xsachesi@pm.me> - 0.5.0-1
- Publish File, Playback, Audio, Subtitles, and View menus through the global menu bar and fold them into the window menu when inactive
- Build against meridian-toolkit, meridian-media, meridian-desktop, meridian-dirs, meridian-loop, and meridian-i18n 0.11.0

* Tue Dec 29 2026 sachesi <xsachesi@pm.me> - 0.4.4-1
- Register video/matroska MIME type and require meridian-picture-loader
- Bound subtitle extraction and folder discovery, terminate yt-dlp process groups on cancel, and guard atomic state saves
- Build against meridian-toolkit and meridian-media 0.10.0

* Sat Dec 26 2026 sachesi <xsachesi@pm.me> - 0.4.3-1
- Confirm before clearing recent history, stop periodic progress saves while paused or ended, and bound state and MP4 subtitle reads
- Build against meridian-toolkit and meridian-media 0.9.0

* Thu Dec 24 2026 sachesi <xsachesi@pm.me> - 0.4.2-1
- Build against meridian-toolkit and meridian-media 0.8.3

* Thu Dec 24 2026 sachesi <xsachesi@pm.me> - 0.4.1-1
- Add Russian translations to the desktop entry
- Build against meridian-toolkit and meridian-media 0.8.2

* Thu Dec 24 2026 sachesi <xsachesi@pm.me> - 0.4.0-1
- Switch application ID to org.hexmoss.Reel and show the localized Video Player name
- Build against meridian-toolkit and meridian-media 0.8.1

* Tue Dec 22 2026 sachesi <xsachesi@pm.me> - 0.3.0-1
- Release 0.3.0 against meridian-toolkit and meridian-media 0.7.0 crates
- Scroll start and error pages beneath the floating toolbar, add Russian catalog, and redraw icon in sculpted satin

* Fri Dec 18 2026 sachesi <xsachesi@pm.me> - 0.2.1-1
- Release 0.2.1 against meridian-toolkit and meridian-media 0.6.1 crates
- Handle MPRIS Raise requests and keep playback controls visible while hovering the toolbar or opening URLs

* Thu Dec 17 2026 sachesi <xsachesi@pm.me> - 0.2.0-1
- Release 0.2.0 with split yt-dlp stream pairing, broader video container support, and Meridian 0.6.0 crates

* Thu Dec 17 2026 sachesi <xsachesi@pm.me> - 0.1.1-1
- Release 0.1.1 with compact empty-state action buttons filling their column width

* Thu Dec 17 2026 sachesi <xsachesi@pm.me> - 0.1.0-1
- Initial standalone Fedora package for Reel under io.github.meridian_de.reel
- Build with cargo-rpm-macros against Meridian crates and Fluent catalogs
