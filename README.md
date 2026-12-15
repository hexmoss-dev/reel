# Reel

The video player of the Meridian desktop, written in Rust on `meridian-toolkit`
and `meridian-media`.

Reel opens local video files, direct HTTP(S) and HLS (`.m3u8`) streams, and web
video links from the start page, the command line, drag-and-drop, or clipboard
paste (`Ctrl+V`). Web page URLs are resolved through `yt-dlp` off the main
thread when installed. Video playback decodes H.264, H.265 (including 10-bit),
and AV1 on the GPU with software fallback, plays audio through PipeWire,
inhibits sleep while playing, and publishes session controls over MPRIS2.

The start page lists recent files and URLs with saved resume timestamps under
`$XDG_STATE_HOME/io.github.meridian_de.reel/state.json`. Reopening a file or
URL resumes from the last watched position and resets once playback finishes
near the end. Transport controls auto-hide while watching, and audio tracks,
subtitle tracks (sidecar `.srt`/`.vtt`/`.ass`, embedded Matroska/MP4 text
tracks, external subtitle files, and remote captions), and playback speed
(`0.5x` through `2.0x`) can be switched during playback. ASS formatting tags
are stripped to plain text.

## Keyboard shortcuts

- `Space` / `K`: Play or pause
- `Left` / `Right`: Seek backward or forward 5 seconds
- `J` / `L`: Jump backward or forward 10 seconds
- `Up` / `Down`: Raise or lower volume
- `M`: Mute or unmute
- `[` / `]`: Decrease or increase playback speed
- `F` / `F11` / double-click: Toggle fullscreen
- `Escape`: Exit fullscreen
- `Alt+Left`: Back to start
- `Ctrl+O`: Open video file
- `Ctrl+L`: Open URL
- `Ctrl+V`: Paste file or URL from clipboard
- `Ctrl+Shift+S`: Load subtitle file

## Installing

On Fedora, install from the `sachesi/meridian` Copr repository:

    sudo dnf copr enable sachesi/meridian
    sudo dnf install reel

## Building from source

    just build
    sudo just install                   # prefix /usr/local
    just prefix=$HOME/.local build install
    just set-default                    # once, per user

Building requires Rust 1.92 or newer, `just`, `gcc`, `clang-devel`, `cmake`,
and development headers for `fontconfig`, `wayland-client`, `xkbcommon`,
`libpipewire-0.3`, `libspa-0.2`, and `opus`. Running requires a Wayland
session, PipeWire, and a Vulkan loader. Installing `libdav1d` and `libde265`
adds software AV1 and H.265 fallbacks, and installing `yt-dlp` enables web
video URL resolution.

The interface is available in English and Ukrainian.

Licensed under GPL-3.0-or-later.
