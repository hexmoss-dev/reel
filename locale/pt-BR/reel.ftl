about-summary = Assistir a vídeos
translator-credits = sachesi

app-title = Reprodutor de vídeo
window-title = { $title } — Reprodutor de vídeo

start-empty-title = Assistir a um vídeo
start-empty-description = Abra um arquivo local, cole um link com Ctrl+V ou arraste um vídeo para esta janela.

recent-heading = Recentes
recent-count = { $count ->
    [one] { $count } item
   *[other] { $count } itens
}
recent-resume-at = Retomar em { $time }
continue-watching = Continuar assistindo
quick-open-heading = Abrir vídeo
quick-open-hint = Arraste um vídeo ou arquivo de legenda para qualquer lugar ou cole com Ctrl+V.

action-open = Abrir
action-play = Reproduzir
action-pause = Pausar
action-resume = Retomar
action-mute = Silenciar
action-subtitles-off = Desativadas
action-open-file = Abrir arquivo…
action-open-url = Abrir URL…
action-paste = Colar link ou arquivo
action-load-subtitles = Carregar arquivo de legenda…
action-clear-recents = Limpar recentes
action-clear-recents-confirm = Limpar histórico
action-remove-recent = Remover dos recentes
action-back-to-start = Voltar ao início
action-retry = Tentar novamente
action-cancel = Cancelar
action-enter-fullscreen = Tela cheia
action-exit-fullscreen = Sair da tela cheia

menu-file = Arquivo
menu-audio = Áudio
menu-subtitles = Legendas
menu-view = Visualizar
menu-playback-speed = Velocidade de reprodução
menu-audio-track = Faixa de áudio
menu-quality = Qualidade

dialog-open-file-title = Abrir vídeo
dialog-open-subtitle-title = Carregar arquivo de legenda
dialog-open-url-title = Abrir URL
dialog-open-url-field = URL do vídeo ou transmissão
dialog-open-url-placeholder = https://example.org/video.mp4
dialog-open-url-hint = Compatível com arquivos de vídeo diretos, listas HLS (.m3u8) e links de vídeo da web quando o yt-dlp está instalado.
dialog-clear-recents-title = Limpar histórico recente?
dialog-clear-recents-body = { $count ->
    [one] Remover { $count } item recente e sua posição de reprodução salva?
   *[other] Remover { $count } itens recentes e suas posições de reprodução salvas?
}

filter-video = Arquivos de vídeo
filter-subtitles = Arquivos de legenda

status-resolving-url = Resolvendo URL…
status-opening-video = Abrindo vídeo…
error-open-title = Não foi possível abrir o vídeo
error-playback-title = Erro de reprodução
error-url-unsupported-scheme = URL não compatível: esperado http:// ou https://
error-url-missing-host = A URL não possui um nome de host
error-yt-dlp-not-installed = yt-dlp não está instalado; instale o yt-dlp para abrir links de vídeo da web
error-yt-dlp-timeout = Tempo limite do yt-dlp excedido após { $seconds } segundos
error-url-canceled = Resolução da URL cancelada
error-yt-dlp-failed = Falha no yt-dlp: { $error }
error-yt-dlp-invalid-json = Não foi possível interpretar a saída do yt-dlp: { $error }
error-url-no-playable-stream = Nenhuma transmissão reproduzível encontrada para esta URL
error-url-worker-stopped = O processo de resolução de URL foi interrompido
error-subtitle-worker-stopped = O processo de carregamento de legendas foi interrompido

fallback-video-title = Vídeo
fallback-stream-title = Transmissão
fallback-subtitles-label = Legendas
fallback-track-label = Faixa { $index }

toast-cannot-choose = Não foi possível abrir o seletor de arquivos: { $error }
toast-invalid-url = Insira uma URL http:// ou https:// válida
toast-clipboard-empty = A área de transferência não contém um arquivo de vídeo ou URL
toast-subtitle-loaded = Legendas carregadas: { $label }
toast-subtitle-failed = Não foi possível carregar as legendas: { $error }
toast-drop-subtitle-no-video = Abra um vídeo antes de carregar legendas
toast-folder-no-videos = Nenhum arquivo de vídeo encontrado na pasta
toast-recents-cleared = Histórico recente limpo

shortcut-section-playback = Reprodução
shortcut-section-window = Janela e arquivos
shortcut-play-pause = Reproduzir ou pausar
shortcut-seek-forward = Avançar 5 segundos
shortcut-seek-backward = Voltar 5 segundos
shortcut-jump-forward = Avançar 10 segundos
shortcut-jump-backward = Voltar 10 segundos
shortcut-volume-up = Aumentar volume
shortcut-volume-down = Diminuir volume
shortcut-mute = Silenciar ou ativar som
shortcut-speed-up = Aumentar velocidade de reprodução
shortcut-speed-down = Diminuir velocidade de reprodução
shortcut-fullscreen = Alternar tela cheia
shortcut-exit-fullscreen = Sair da tela cheia
