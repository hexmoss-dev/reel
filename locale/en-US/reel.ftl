about-summary = Watch videos
translator-credits = translator-credits

app-title = Video Player
window-title = { $title } — Video Player

start-empty-title = Watch a Video
start-empty-description = Open a local file, paste a link with Ctrl+V, or drop a video onto this window.

recent-heading = Recent
recent-count = { $count ->
    [one] { $count } item
   *[other] { $count } items
}
recent-resume-at = Resume at { $time }
continue-watching = Continue Watching
quick-open-heading = Open Video
quick-open-hint = Drop a video or subtitle file anywhere, or paste with Ctrl+V.

action-open = Open
action-play = Play
action-pause = Pause
action-resume = Resume
action-mute = Mute
action-subtitles-off = Off
action-open-file = Open File…
action-open-url = Open URL…
action-paste = Paste Link or File
action-load-subtitles = Load Subtitle File…
action-clear-recents = Clear Recent
action-clear-recents-confirm = Clear History
action-remove-recent = Remove from Recent
action-back-to-start = Back to Start
action-retry = Try Again
action-cancel = Cancel
action-enter-fullscreen = Fullscreen
action-exit-fullscreen = Exit Fullscreen

menu-file = File
menu-audio = Audio
menu-subtitles = Subtitles
menu-view = View
menu-playback-speed = Playback Speed
menu-audio-track = Audio Track
menu-quality = Quality

dialog-open-file-title = Open Video
dialog-open-subtitle-title = Load Subtitle File
dialog-open-url-title = Open URL
dialog-open-url-field = Video or stream URL
dialog-open-url-placeholder = https://example.org/video.mp4
dialog-open-url-hint = Supports direct video files, HLS playlists (.m3u8), and web video links when yt-dlp is installed.
dialog-clear-recents-title = Clear Recent History?
dialog-clear-recents-body = { $count ->
    [one] Remove { $count } recent item and its saved playback position?
   *[other] Remove { $count } recent items and their saved playback positions?
}

filter-video = Video Files
filter-subtitles = Subtitle Files

status-resolving-url = Resolving URL…
status-opening-video = Opening video…
error-open-title = Could Not Open Video
error-playback-title = Playback Error
error-url-unsupported-scheme = Unsupported URL: expected http:// or https://
error-url-missing-host = URL is missing a host name
error-yt-dlp-not-installed = yt-dlp is not installed; install yt-dlp to open web video links
error-yt-dlp-timeout = yt-dlp timed out after { $seconds } seconds
error-url-canceled = URL resolution canceled
error-yt-dlp-failed = yt-dlp failed: { $error }
error-yt-dlp-invalid-json = Could not parse yt-dlp output: { $error }
error-url-no-playable-stream = No playable stream found for this URL
error-url-worker-stopped = URL resolution worker stopped
error-subtitle-worker-stopped = Subtitle loader worker stopped

fallback-video-title = Video
fallback-stream-title = Stream
fallback-subtitles-label = Subtitles
fallback-track-label = Track { $index }

toast-cannot-choose = Could not open file chooser: { $error }
toast-invalid-url = Enter a valid http:// or https:// URL
toast-clipboard-empty = Clipboard does not contain a video file or URL
toast-subtitle-loaded = Loaded subtitles: { $label }
toast-subtitle-failed = Could not load subtitles: { $error }
toast-drop-subtitle-no-video = Open a video before loading subtitles
toast-folder-no-videos = No video files found in folder
toast-recents-cleared = Recent history cleared

shortcut-section-playback = Playback
shortcut-section-window = Window & Files
shortcut-play-pause = Play or Pause
shortcut-seek-forward = Seek Forward 5 Seconds
shortcut-seek-backward = Seek Backward 5 Seconds
shortcut-jump-forward = Jump Forward 10 Seconds
shortcut-jump-backward = Jump Backward 10 Seconds
shortcut-volume-up = Increase Volume
shortcut-volume-down = Decrease Volume
shortcut-mute = Mute or Unmute
shortcut-speed-up = Increase Playback Speed
shortcut-speed-down = Decrease Playback Speed
shortcut-fullscreen = Toggle Fullscreen
shortcut-exit-fullscreen = Exit Fullscreen
