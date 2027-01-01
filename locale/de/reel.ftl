about-summary = Videos ansehen
translator-credits = sachesi

app-title = Videoplayer
window-title = { $title } — Videoplayer

start-empty-title = Video ansehen
start-empty-description = Öffnen Sie eine lokale Datei, fügen Sie einen Link mit Strg+V ein oder ziehen Sie ein Video in dieses Fenster.

recent-heading = Zuletzt verwendet
recent-count = { $count ->
    [one] { $count } Eintrag
   *[other] { $count } Einträge
}
recent-resume-at = Fortsetzen bei { $time }
continue-watching = Weiter ansehen
quick-open-heading = Video öffnen
quick-open-hint = Ziehen Sie ein Video oder eine Untertiteldatei hierher oder fügen Sie mit Strg+V ein.

action-open = Öffnen
action-play = Abspielen
action-pause = Pause
action-resume = Fortsetzen
action-mute = Stummschalten
action-subtitles-off = Aus
action-open-file = Datei öffnen…
action-open-url = URL öffnen…
action-paste = Link oder Datei einfügen
action-load-subtitles = Untertiteldatei laden…
action-clear-recents = Verlauf löschen
action-clear-recents-confirm = Verlauf löschen
action-remove-recent = Aus Verlauf entfernen
action-back-to-start = Zurück zum Start
action-retry = Erneut versuchen
action-cancel = Abbrechen
action-enter-fullscreen = Vollbild
action-exit-fullscreen = Vollbild beenden

menu-file = Datei
menu-audio = Audio
menu-subtitles = Untertitel
menu-view = Ansicht
menu-playback-speed = Wiedergabegeschwindigkeit
menu-audio-track = Audiospur
menu-quality = Qualität

dialog-open-file-title = Video öffnen
dialog-open-subtitle-title = Untertiteldatei laden
dialog-open-url-title = URL öffnen
dialog-open-url-field = Video- oder Stream-URL
dialog-open-url-placeholder = https://example.org/video.mp4
dialog-open-url-hint = Unterstützt direkte Videodateien, HLS-Wiedergabelisten (.m3u8) und Web-Videolinks, wenn yt-dlp installiert ist.
dialog-clear-recents-title = Verlauf löschen?
dialog-clear-recents-body = { $count ->
    [one] { $count } Eintrag aus dem Verlauf und dessen gespeicherte Wiedergabeposition entfernen?
   *[other] { $count } Einträge aus dem Verlauf und deren gespeicherte Wiedergabepositionen entfernen?
}

filter-video = Videodateien
filter-subtitles = Untertiteldateien

status-resolving-url = URL wird aufgelöst…
status-opening-video = Video wird geöffnet…
error-open-title = Video konnte nicht geöffnet werden
error-playback-title = Wiedergabefehler
error-url-unsupported-scheme = Nicht unterstützte URL: http:// oder https:// erwartet
error-url-missing-host = In der URL fehlt der Hostname
error-yt-dlp-not-installed = yt-dlp ist nicht installiert; installieren Sie yt-dlp, um Web-Videolinks zu öffnen
error-yt-dlp-timeout = Zeitüberschreitung von yt-dlp nach { $seconds } Sekunden
error-url-canceled = URL-Auflösung abgebrochen
error-yt-dlp-failed = yt-dlp fehlgeschlagen: { $error }
error-yt-dlp-invalid-json = Ausgabe von yt-dlp konnte nicht verarbeitet werden: { $error }
error-url-no-playable-stream = Kein abspielbarer Stream für diese URL gefunden
error-url-worker-stopped = URL-Auflösungsdienst wurde beendet
error-subtitle-worker-stopped = Untertitelladedienst wurde beendet

fallback-video-title = Video
fallback-stream-title = Stream
fallback-subtitles-label = Untertitel
fallback-track-label = Spur { $index }

toast-cannot-choose = Dateiauswahl konnte nicht geöffnet werden: { $error }
toast-invalid-url = Geben Sie eine gültige http://- oder https://-URL ein
toast-clipboard-empty = Die Zwischenablage enthält weder eine Videodatei noch eine URL
toast-subtitle-loaded = Untertitel geladen: { $label }
toast-subtitle-failed = Untertitel konnten nicht geladen werden: { $error }
toast-drop-subtitle-no-video = Öffnen Sie zuerst ein Video, bevor Sie Untertitel laden
toast-folder-no-videos = Keine Videodateien im Ordner gefunden
toast-recents-cleared = Verlauf gelöscht

shortcut-section-playback = Wiedergabe
shortcut-section-window = Fenster & Dateien
shortcut-play-pause = Abspielen oder pausieren
shortcut-seek-forward = 5 Sekunden vorspulen
shortcut-seek-backward = 5 Sekunden zurückspulen
shortcut-jump-forward = 10 Sekunden vorspringen
shortcut-jump-backward = 10 Sekunden zurückspringen
shortcut-volume-up = Lautstärke erhöhen
shortcut-volume-down = Lautstärke verringern
shortcut-mute = Stummschalten oder Ton einschalten
shortcut-speed-up = Wiedergabegeschwindigkeit erhöhen
shortcut-speed-down = Wiedergabegeschwindigkeit verringern
shortcut-fullscreen = Vollbild umschalten
shortcut-exit-fullscreen = Vollbild beenden
