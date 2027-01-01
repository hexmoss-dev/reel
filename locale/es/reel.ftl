about-summary = Ver vídeos
translator-credits = sachesi

app-title = Reproductor de vídeo
window-title = { $title } — Reproductor de vídeo

start-empty-title = Ver un vídeo
start-empty-description = Abra un archivo local, pegue un enlace con Ctrl+V o arrastre un vídeo a esta ventana.

recent-heading = Recientes
recent-count = { $count ->
    [one] { $count } elemento
   *[other] { $count } elementos
}
recent-resume-at = Reanudar en { $time }
continue-watching = Seguir viendo
quick-open-heading = Abrir vídeo
quick-open-hint = Arrastre un vídeo o archivo de subtítulos aquí, o pegue con Ctrl+V.

action-open = Abrir
action-play = Reproducir
action-pause = Pausar
action-resume = Reanudar
action-mute = Silenciar
action-subtitles-off = Desactivados
action-open-file = Abrir archivo…
action-open-url = Abrir URL…
action-paste = Pegar enlace o archivo
action-load-subtitles = Cargar archivo de subtítulos…
action-clear-recents = Borrar recientes
action-clear-recents-confirm = Borrar historial
action-remove-recent = Quitar de recientes
action-back-to-start = Volver al inicio
action-retry = Reintentar
action-cancel = Cancelar
action-enter-fullscreen = Pantalla completa
action-exit-fullscreen = Salir de pantalla completa

menu-file = Archivo
menu-audio = Audio
menu-subtitles = Subtítulos
menu-view = Ver
menu-playback-speed = Velocidad de reproducción
menu-audio-track = Pista de audio
menu-quality = Calidad

dialog-open-file-title = Abrir vídeo
dialog-open-subtitle-title = Cargar archivo de subtítulos
dialog-open-url-title = Abrir URL
dialog-open-url-field = URL del vídeo o transmisión
dialog-open-url-placeholder = https://example.org/video.mp4
dialog-open-url-hint = Admite archivos de vídeo directos, listas HLS (.m3u8) y enlaces de vídeo web cuando yt-dlp está instalado.
dialog-clear-recents-title = ¿Borrar el historial reciente?
dialog-clear-recents-body = { $count ->
    [one] ¿Eliminar { $count } elemento reciente y su posición de reproducción guardada?
   *[other] ¿Eliminar { $count } elementos recientes y sus posiciones de reproducción guardadas?
}

filter-video = Archivos de vídeo
filter-subtitles = Archivos de subtítulos

status-resolving-url = Resolviendo URL…
status-opening-video = Abriendo vídeo…
error-open-title = No se pudo abrir el vídeo
error-playback-title = Error de reproducción
error-url-unsupported-scheme = URL no compatible: se esperaba http:// o https://
error-url-missing-host = Falta el nombre de host en la URL
error-yt-dlp-not-installed = yt-dlp no está instalado; instale yt-dlp para abrir enlaces de vídeo web
error-yt-dlp-timeout = Tiempo de espera agotado para yt-dlp tras { $seconds } segundos
error-url-canceled = Resolución de URL cancelada
error-yt-dlp-failed = Error de yt-dlp: { $error }
error-yt-dlp-invalid-json = No se pudo analizar la salida de yt-dlp: { $error }
error-url-no-playable-stream = No se encontró ninguna transmisión reproducible para esta URL
error-url-worker-stopped = El proceso de resolución de URL se detuvo
error-subtitle-worker-stopped = El proceso de carga de subtítulos se detuvo

fallback-video-title = Vídeo
fallback-stream-title = Transmisión
fallback-subtitles-label = Subtítulos
fallback-track-label = Pista { $index }

toast-cannot-choose = No se pudo abrir el selector de archivos: { $error }
toast-invalid-url = Introduzca una URL http:// o https:// válida
toast-clipboard-empty = El portapapeles no contiene un archivo de vídeo ni una URL
toast-subtitle-loaded = Subtítulos cargados: { $label }
toast-subtitle-failed = No se pudieron cargar los subtítulos: { $error }
toast-drop-subtitle-no-video = Abra un vídeo antes de cargar subtítulos
toast-folder-no-videos = No se encontraron archivos de vídeo en la carpeta
toast-recents-cleared = Historial reciente borrado

shortcut-section-playback = Reproducción
shortcut-section-window = Ventana y archivos
shortcut-play-pause = Reproducir o pausar
shortcut-seek-forward = Avanzar 5 segundos
shortcut-seek-backward = Retroceder 5 segundos
shortcut-jump-forward = Avanzar 10 segundos
shortcut-jump-backward = Retroceder 10 segundos
shortcut-volume-up = Subir volumen
shortcut-volume-down = Bajar volumen
shortcut-mute = Silenciar o activar sonido
shortcut-speed-up = Aumentar velocidad de reproducción
shortcut-speed-down = Reducir velocidad de reproducción
shortcut-fullscreen = Alternar pantalla completa
shortcut-exit-fullscreen = Salir de pantalla completa
