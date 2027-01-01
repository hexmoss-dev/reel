about-summary = Guarda video
translator-credits = sachesi

app-title = Riproduttore video
window-title = { $title } — Riproduttore video

start-empty-title = Guarda un video
start-empty-description = Apri un file locale, incolla un collegamento con Ctrl+V o trascina un video in questa finestra.

recent-heading = Recenti
recent-count = { $count ->
    [one] { $count } elemento
   *[other] { $count } elementi
}
recent-resume-at = Riprendi da { $time }
continue-watching = Continua a guardare
quick-open-heading = Apri video
quick-open-hint = Trascina un video o un file di sottotitoli qui, oppure incolla con Ctrl+V.

action-open = Apri
action-play = Riproduci
action-pause = Pausa
action-resume = Riprendi
action-mute = Disattiva audio
action-subtitles-off = Disattivati
action-open-file = Apri file…
action-open-url = Apri URL…
action-paste = Incolla collegamento o file
action-load-subtitles = Carica file sottotitoli…
action-clear-recents = Cancella recenti
action-clear-recents-confirm = Cancella cronologia
action-remove-recent = Rimuovi dai recenti
action-back-to-start = Torna all’inizio
action-retry = Riprova
action-cancel = Annulla
action-enter-fullscreen = Schermo intero
action-exit-fullscreen = Esci da schermo intero

menu-file = File
menu-audio = Audio
menu-subtitles = Sottotitoli
menu-view = Visualizza
menu-playback-speed = Velocità di riproduzione
menu-audio-track = Traccia audio
menu-quality = Qualità

dialog-open-file-title = Apri video
dialog-open-subtitle-title = Carica file sottotitoli
dialog-open-url-title = Apri URL
dialog-open-url-field = URL del video o dello streaming
dialog-open-url-placeholder = https://example.org/video.mp4
dialog-open-url-hint = Supporta file video diretti, playlist HLS (.m3u8) e collegamenti video web se yt-dlp è installato.
dialog-clear-recents-title = Cancellare la cronologia recente?
dialog-clear-recents-body = { $count ->
    [one] Rimuovere { $count } elemento recente e la relativa posizione di riproduzione salvata?
   *[other] Rimuovere { $count } elementi recenti e le relative posizioni di riproduzione salvate?
}

filter-video = File video
filter-subtitles = File sottotitoli

status-resolving-url = Risoluzione dell’URL…
status-opening-video = Apertura del video…
error-open-title = Impossibile aprire il video
error-playback-title = Errore di riproduzione
error-url-unsupported-scheme = URL non supportato: atteso http:// o https://
error-url-missing-host = Nome host mancante nell’URL
error-yt-dlp-not-installed = yt-dlp non è installato; installa yt-dlp per aprire collegamenti video web
error-yt-dlp-timeout = Tempo scaduto per yt-dlp dopo { $seconds } secondi
error-url-canceled = Risoluzione dell’URL annullata
error-yt-dlp-failed = Errore di yt-dlp: { $error }
error-yt-dlp-invalid-json = Impossibile analizzare l’output di yt-dlp: { $error }
error-url-no-playable-stream = Nessun flusso riproducibile trovato per questo URL
error-url-worker-stopped = Il processo di risoluzione URL si è arrestato
error-subtitle-worker-stopped = Il processo di caricamento sottotitoli si è arrestato

fallback-video-title = Video
fallback-stream-title = Flusso
fallback-subtitles-label = Sottotitoli
fallback-track-label = Traccia { $index }

toast-cannot-choose = Impossibile aprire il selettore file: { $error }
toast-invalid-url = Inserisci un URL http:// o https:// valido
toast-clipboard-empty = Gli appunti non contengono un file video o un URL
toast-subtitle-loaded = Sottotitoli caricati: { $label }
toast-subtitle-failed = Impossibile caricare i sottotitoli: { $error }
toast-drop-subtitle-no-video = Apri un video prima di caricare i sottotitoli
toast-folder-no-videos = Nessun file video trovato nella cartella
toast-recents-cleared = Cronologia recente cancellata

shortcut-section-playback = Riproduzione
shortcut-section-window = Finestra e file
shortcut-play-pause = Riproduci o metti in pausa
shortcut-seek-forward = Avanti di 5 secondi
shortcut-seek-backward = Indietro di 5 secondi
shortcut-jump-forward = Avanti di 10 secondi
shortcut-jump-backward = Indietro di 10 secondi
shortcut-volume-up = Alza volume
shortcut-volume-down = Abbassa volume
shortcut-mute = Attiva o disattiva audio
shortcut-speed-up = Aumenta velocità di riproduzione
shortcut-speed-down = Riduci velocità di riproduzione
shortcut-fullscreen = Attiva o disattiva schermo intero
shortcut-exit-fullscreen = Esci da schermo intero
