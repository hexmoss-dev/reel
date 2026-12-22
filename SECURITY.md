# Security

Please report a vulnerability privately rather than in a public issue: through
[a private advisory](https://github.com/hexmoss-dev/reel/security/advisories/new) on
GitHub, or by mail to sachesi <xsachesi@pm.me>. Say what you found, how to reproduce it,
and which version you ran; a fix is worked out with you before anything is published.

Only the latest release gets fixes.

## What counts

Reel opens local video files, sidecar and embedded subtitles, and network streams, and
invokes `yt-dlp` when resolving web page URLs. The parts where a mistake matters most:

- Video, audio, container, HLS manifest, and subtitle parsing. A crafted media file,
  playlist, or subtitle stream that causes code execution, crashes Reel, or exhausts
  memory is a vulnerability.
- Web URL resolution through `yt-dlp`, where a crafted URL or returned metadata must not
  inject command flags, execute unintended programs, or read local files when a remote
  URL was requested.
- State writes for recent videos and resume positions, which must stay inside Reel's own
  config directory and must not follow crafted links to overwrite other files.

A video that stutters or drops a subtitle line is a bug; please file it as an ordinary
issue.
