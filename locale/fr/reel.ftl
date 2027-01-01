about-summary = Regarder des vidéos
translator-credits = sachesi

app-title = Lecteur vidéo
window-title = { $title } — Lecteur vidéo

start-empty-title = Regarder une vidéo
start-empty-description = Ouvrez un fichier local, collez un lien avec Ctrl+V ou déposez une vidéo dans cette fenêtre.

recent-heading = Récents
recent-count = { $count ->
    [one] { $count } élément
   *[other] { $count } éléments
}
recent-resume-at = Reprendre à { $time }
continue-watching = Reprendre la lecture
quick-open-heading = Ouvrir une vidéo
quick-open-hint = Déposez une vidéo ou un fichier de sous-titres n’importe où, ou collez avec Ctrl+V.

action-open = Ouvrir
action-play = Lire
action-pause = Pause
action-resume = Reprendre
action-mute = Couper le son
action-subtitles-off = Désactivés
action-open-file = Ouvrir un fichier…
action-open-url = Ouvrir une URL…
action-paste = Coller un lien ou un fichier
action-load-subtitles = Charger un fichier de sous-titres…
action-clear-recents = Effacer l’historique
action-clear-recents-confirm = Effacer l’historique
action-remove-recent = Retirer des récents
action-back-to-start = Retour à l’accueil
action-retry = Réessayer
action-cancel = Annuler
action-enter-fullscreen = Plein écran
action-exit-fullscreen = Quitter le plein écran

menu-file = Fichier
menu-audio = Audio
menu-subtitles = Sous-titres
menu-view = Affichage
menu-playback-speed = Vitesse de lecture
menu-audio-track = Piste audio
menu-quality = Qualité

dialog-open-file-title = Ouvrir une vidéo
dialog-open-subtitle-title = Charger un fichier de sous-titres
dialog-open-url-title = Ouvrir une URL
dialog-open-url-field = URL de la vidéo ou du flux
dialog-open-url-placeholder = https://example.org/video.mp4
dialog-open-url-hint = Prend en charge les fichiers vidéo directs, les listes HLS (.m3u8) et les liens vidéo web lorsque yt-dlp est installé.
dialog-clear-recents-title = Effacer l’historique récent ?
dialog-clear-recents-body = { $count ->
    [one] Supprimer { $count } élément récent et sa position de lecture enregistrée ?
   *[other] Supprimer { $count } éléments récents et leurs positions de lecture enregistrées ?
}

filter-video = Fichiers vidéo
filter-subtitles = Fichiers de sous-titres

status-resolving-url = Résolution de l’URL…
status-opening-video = Ouverture de la vidéo…
error-open-title = Impossible d’ouvrir la vidéo
error-playback-title = Erreur de lecture
error-url-unsupported-scheme = URL non prise en charge : http:// ou https:// attendu
error-url-missing-host = L’URL ne contient pas de nom d’hôte
error-yt-dlp-not-installed = yt-dlp n’est pas installé ; installez yt-dlp pour ouvrir des liens vidéo web
error-yt-dlp-timeout = Délai dépassé pour yt-dlp après { $seconds } secondes
error-url-canceled = Résolution de l’URL annulée
error-yt-dlp-failed = Échec de yt-dlp : { $error }
error-yt-dlp-invalid-json = Impossible d’analyser la sortie de yt-dlp : { $error }
error-url-no-playable-stream = Aucun flux lisible trouvé pour cette URL
error-url-worker-stopped = Le processus de résolution d’URL s’est arrêté
error-subtitle-worker-stopped = Le processus de chargement des sous-titres s’est arrêté

fallback-video-title = Vidéo
fallback-stream-title = Flux
fallback-subtitles-label = Sous-titres
fallback-track-label = Piste { $index }

toast-cannot-choose = Impossible d’ouvrir le sélecteur de fichiers : { $error }
toast-invalid-url = Saisissez une URL http:// ou https:// valide
toast-clipboard-empty = Le presse-papiers ne contient ni fichier vidéo ni URL
toast-subtitle-loaded = Sous-titres chargés : { $label }
toast-subtitle-failed = Impossible de charger les sous-titres : { $error }
toast-drop-subtitle-no-video = Ouvrez une vidéo avant de charger des sous-titres
toast-folder-no-videos = Aucun fichier vidéo trouvé dans le dossier
toast-recents-cleared = Historique récent effacé

shortcut-section-playback = Lecture
shortcut-section-window = Fenêtre et fichiers
shortcut-play-pause = Lire ou mettre en pause
shortcut-seek-forward = Avancer de 5 secondes
shortcut-seek-backward = Reculer de 5 secondes
shortcut-jump-forward = Avancer de 10 secondes
shortcut-jump-backward = Reculer de 10 secondes
shortcut-volume-up = Augmenter le volume
shortcut-volume-down = Diminuer le volume
shortcut-mute = Couper ou rétablir le son
shortcut-speed-up = Augmenter la vitesse de lecture
shortcut-speed-down = Réduire la vitesse de lecture
shortcut-fullscreen = Basculer en plein écran
shortcut-exit-fullscreen = Quitter le plein écran
