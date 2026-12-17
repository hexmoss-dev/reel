# Using Reel

## Opening videos and streams

    reel                                        # start page with recent files and URLs
    reel movie.mkv                              # play a local video file
    reel ~/Videos/Season1                       # play the first video in a folder
    reel https://example.com/stream.m3u8        # play a direct HTTP(S) or HLS stream
    reel https://example.com/watch?v=example    # resolve a web video URL via yt-dlp

You can also open a file with `Ctrl+O`, open a URL with `Ctrl+L`, or paste a file path or URL from the clipboard with `Ctrl+V`.

Dropping a video file, URL, or folder onto the window opens it. Dropping a folder scans it recursively up to 8 levels deep (skipping hidden entries and symlink cycles) and opens the first playable video in natural name order. Dropping a subtitle file (`.srt`, `.vtt`, `.ass`, or `.ssa`) while a video is playing loads it as an active subtitle track.

Video playback decodes H.264, H.265 (including 10-bit), VP8, VP9, and AV1 in MP4, Matroska, WebM, and HLS streams on the GPU with software and runtime container fallback for formats such as AVI, MPEG-TS, FLV, OGV, WMV, and MPEG, plays audio through PipeWire, inhibits sleep while playing, and publishes session controls over MPRIS2. Web page URLs are resolved off the main thread through `yt-dlp` when installed, pairing split high-resolution video and audio streams when no single muxed stream matches.

## Playback, tracks, and subtitles

- Transport controls and the toolbar hide automatically while watching and reappear on pointer movement.
- Reopening a recent file or URL resumes from the last watched position and resets once playback reaches the end.
- Audio tracks, stream quality (when available), subtitle tracks, and playback speed (`0.5x`, `0.75x`, `1.0x`, `1.25x`, `1.5x`, `2.0x`) can be switched during playback.
- Sidecar subtitle files (`.srt`, `.vtt`, `.ass`, `.ssa`) beside a local video, embedded Matroska and MP4 text tracks, and remote captions from `yt-dlp` are loaded automatically. Additional subtitle files can be loaded with `Ctrl+Shift+S` or by dropping them on the window. ASS and SSA formatting tags are stripped to plain text.

## Keyboard shortcuts

| Action | Shortcut |
| --- | --- |
| Play or pause | `Space`, `K` |
| Seek forward 5 seconds | `Right` |
| Seek backward 5 seconds | `Left` |
| Jump forward 10 seconds | `L` |
| Jump backward 10 seconds | `J` |
| Raise volume | `Up` |
| Lower volume | `Down` |
| Mute or unmute | `M` |
| Increase playback speed | `]` |
| Decrease playback speed | `[` |
| Toggle fullscreen | `F`, `F11`, double-click |
| Exit fullscreen | `Escape` |
| Back to start page | `Alt+Left` |
| Open video file | `Ctrl+O` |
| Open URL | `Ctrl+L` |
| Paste file or URL from clipboard | `Ctrl+V` |
| Load subtitle file | `Ctrl+Shift+S` |

## State path

Recent files and URLs, saved resume timestamps, and volume are stored in `$XDG_STATE_HOME/io.github.meridian_de.reel/state.json` (defaults to `~/.local/state/io.github.meridian_de.reel/state.json`). Set `RUST_LOG=debug` to enable diagnostic logging on stderr.
