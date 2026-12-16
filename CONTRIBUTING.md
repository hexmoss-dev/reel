# Contributing

Bugs and ideas go to the [issue tracker](https://github.com/meridian-de/reel/issues).

Before a change goes in:

- `just check` and `just test` pass. CI runs both on Fedora 44, along with `rpmlint` on the Fedora spec and `cargo deny check` on dependencies, for every push and pull request.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/): `fix:`, `feat:`, `perf:`, `docs:`, and so on, with a subject that says what changed for someone using Reel.
- Every string the user sees goes through `tr!` backed by Fluent catalogs in `locale/<lang>/reel.ftl`. `just test` checks catalog parity and variable sets across languages, so a change that adds strings brings their translations along.
- Behavior described in `docs/` changes with the code that implements it.

## Where things are

    src/main.rs             application loop, session states, shortcuts, drag-and-drop, and clipboard
    src/ui.rs               start page, video stage, auto-hiding chrome, drop halo, and Open URL dialog
    src/playback.rs         media extension checks, recursive folder lookup, MPRIS identity, and time formatting
    src/state.rs            recent items, resume positions, volume, and atomic JSON state persistence
    src/url.rs              URL classification and off-thread yt-dlp stream resolution
    src/subtitles.rs        sidecar subtitle discovery and ASS-to-plain-text conversion
    src/subtitles/mkv.rs    embedded Matroska text subtitle track extraction
    src/subtitles/mp4.rs    embedded MP4 text subtitle track extraction
    src/i18n.rs             Fluent catalog loading and the tr! macro
    src/tests.rs            unit and UI tests
    tests/catalog.rs        Fluent catalog key and variable parity checks

Reel runs on `meridian-toolkit` and `meridian-media` with GPU-accelerated video decoding and software fallback, PipeWire audio output, sleep inhibition during playback, and MPRIS2 desktop controls. Web video URLs are resolved off the main thread by spawning `yt-dlp`.

## Running

    just run [PATH|URL...]  # debug build, uninstalled, with translations and icons from this tree
    just check              # rustfmt, clippy -D warnings, desktop and metainfo validation
    just test               # unit, UI, and catalog parity tests
    just deny               # advisories, licenses, and sources of dependencies
    just build              # release build
    just clean              # remove build artifacts

Warnings go to stderr; set `RUST_LOG=debug` for verbose logging.

## Localization

User-visible strings go through `tr!` from `src/i18n.rs`, backed by `meridian-i18n` and the Fluent catalogs in `locale/<lang>/reel.ftl`. English (`locale/en-US/reel.ftl`) is compiled into the binary as the fallback; other languages are loaded at runtime from `locale/<lang>/reel.ftl` under the XDG data folders. Pass dynamic values as named variables so translations can reorder them, and pass numeric counts directly so Fluent selects plural forms. Desktop entry and AppStream metadata translations live inline in `data/io.github.meridian_de.reel.desktop` and `data/io.github.meridian_de.reel.metainfo.xml`.
