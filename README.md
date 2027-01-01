# Reel

The video player of the Meridian desktop, written in Rust on `meridian-toolkit` and `meridian-media`.

![Reel playing a 720p video with subtitles and playback controls](data/screenshots/playback.png)

## What it does

- Plays H.264, H.265 (including 10-bit), and AV1 in MP4, Matroska, WebM, and HLS streams on the GPU with software fallback and PipeWire audio.
- Opens local video files, folders, direct HTTP(S)/HLS streams, and web video URLs (resolved off the main thread through `yt-dlp` when installed) from the start page, command line, drag-and-drop, or clipboard paste (`Ctrl+V`).
- Keeps recent files and URLs with saved resume timestamps on the start page and resets progress once playback finishes.
- Loads sidecar `.srt`, `.vtt`, `.ass`, and `.ssa` subtitles, embedded Matroska and MP4 text tracks, external subtitle files, and remote captions, rendering ASS formatting as plain text.
- Provides auto-hiding controls, fullscreen playback, audio and subtitle track switching, playback speed presets (`0.5x` through `2.0x`), sleep inhibition while playing, and MPRIS2 controls.

> [!NOTE]
> Reel runs natively on Wayland and requires PipeWire and a Vulkan loader. Installing `libdav1d` and `libde265` adds software AV1 and H.265 fallbacks, and installing `yt-dlp` enables web video URL resolution.

## Packages

Fedora 44, 45, and Rawhide, from [Copr](https://copr.fedorainfracloud.org/coprs/sachesi/meridian/):

    sudo dnf copr enable sachesi/meridian
    sudo dnf install reel

openSUSE Tumbleweed and Slowroll, from [OBS](https://build.opensuse.org/project/show/home:sachesi:meridian) (replace `openSUSE_Tumbleweed` with `openSUSE_Slowroll` for Slowroll, or `openSUSE_Factory_ARM` on aarch64):

    sudo zypper addrepo https://download.opensuse.org/repositories/home:/sachesi:/meridian/openSUSE_Tumbleweed/home:sachesi:meridian.repo
    sudo zypper refresh
    sudo zypper install reel

Arch Linux, from the AUR package [meridian-reel](https://aur.archlinux.org/packages/meridian-reel):

    git clone https://aur.archlinux.org/meridian-reel.git
    cd meridian-reel
    makepkg -si

Vendored source archives and checksums are attached to each [release](https://github.com/hexmoss-dev/reel/releases).

## Building

    just build
    sudo just install                   # prefix /usr/local
    just prefix=$HOME/.local build install
    just set-default                    # once, per user

Building requires Rust 1.92 or newer, `just`, `gcc`, `clang-devel`, `cmake`, and development packages for `fontconfig`, `wayland-client`, `xkbcommon`, `libpipewire-0.3`, `libspa-0.2`, and `opus`. [docs/installing.md](docs/installing.md) covers dependencies, staging with `DESTDIR`, and removal.

## Documentation

- [Installing](docs/installing.md)
- [Using Reel](docs/usage.md)
- [Contributing](CONTRIBUTING.md)

The interface is available in English, Russian, and Ukrainian.

Reel is free software under the GNU General Public License, version 3 or later; see [LICENSE](LICENSE).
