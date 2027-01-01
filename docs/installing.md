# Installing

## Packages

Fedora 44, 45, and Rawhide, from the Copr project [sachesi/meridian](https://copr.fedorainfracloud.org/coprs/sachesi/meridian/):

    sudo dnf copr enable sachesi/meridian
    sudo dnf install reel

openSUSE Tumbleweed and Slowroll, from the OBS project [home:sachesi:meridian](https://build.opensuse.org/project/show/home:sachesi:meridian) (replace `openSUSE_Tumbleweed` with `openSUSE_Slowroll` for Slowroll, or `openSUSE_Factory_ARM` on aarch64):

    sudo zypper addrepo https://download.opensuse.org/repositories/home:/sachesi:/meridian/openSUSE_Tumbleweed/home:sachesi:meridian.repo
    sudo zypper refresh
    sudo zypper install reel

Arch Linux, from the AUR package [meridian-reel](https://aur.archlinux.org/packages/meridian-reel):

    git clone https://aur.archlinux.org/meridian-reel.git
    cd meridian-reel
    makepkg -si

Vendored source archives and checksums are attached to each [release](https://github.com/hexmoss-dev/reel/releases).

## What you need

To build: Rust 1.92 or newer, `just`, `gcc`, `clang-devel`, `cmake`, `pkg-config`, and the development packages of fontconfig, wayland-client, xkbcommon, libpipewire-0.3, libspa-0.2, and opus. On Fedora that is `gcc clang-devel cmake fontconfig-devel wayland-devel libxkbcommon-devel pipewire-devel opus-devel just`. `just check` also needs `desktop-file-utils` (`desktop-file-validate`) and `appstream` (`appstreamcli`).

To run: a Wayland compositor, PipeWire, and the Vulkan loader (`libvulkan.so.1`). Installing `libdav1d` and `libde265` adds software AV1 and H.265 fallbacks, and installing `yt-dlp` enables web video URL resolution. A session D-Bus is used for MPRIS2 desktop media controls and sleep inhibition.

## Build

    just build              # release
    just build-debug
    just check              # rustfmt, clippy, desktop and metainfo validation
    just test               # unit and catalog tests
    just deny               # advisories, licenses, and sources of dependencies
    just run [PATH|URL...]  # debug build, uninstalled, with tree icons and translations

English strings are compiled into the binary; other languages are loaded at runtime from `locale/<lang>/reel.ftl` under `XDG_DATA_HOME` and `XDG_DATA_DIRS`.

## Install

    sudo just install
    just prefix=$HOME/.local build install
    DESTDIR=/tmp/stage just install

`install` copies what `just build` produced; it never builds. The default prefix is `/usr/local` (overridable via `PREFIX` or `prefix=`). It puts `reel` in `bin`, and the desktop entry, AppStream metainfo, icons, and translations under `share`, then refreshes the desktop and icon caches. With `DESTDIR` set, cache refreshes are skipped for the package manager.

To make Reel the default player for all supported video types for the current user:

    just set-default

## Remove

    sudo just uninstall
    just prefix=$HOME/.local uninstall

Recent items, resume positions, and volume stay in `~/.local/state/org.hexmoss.Reel/state.json`; removing that folder clears them.
