about-summary = Смотрите видео
translator-credits = sachesi

app-title = Видеопроигрыватель
window-title = { $title } — Видеопроигрыватель

start-empty-title = Просмотр видео
start-empty-description = Откройте локальный файл, вставьте ссылку через Ctrl+V или перетащите видео в это окно.

recent-heading = Недавние
recent-count = { $count ->
    [one] { $count } запись
    [few] { $count } записи
   *[other] { $count } записей
}
recent-resume-at = Продолжить с { $time }
continue-watching = Продолжить просмотр
quick-open-heading = Открыть видео
quick-open-hint = Перетащите видео или субтитры сюда либо вставьте через Ctrl+V.

action-open = Открыть
action-play = Воспроизвести
action-pause = Пауза
action-resume = Продолжить
action-mute = Выключить звук
action-subtitles-off = Выкл.
action-open-file = Открыть файл…
action-open-url = Открыть URL…
action-paste = Вставить ссылку или файл
action-load-subtitles = Загрузить субтитры…
action-clear-recents = Очистить историю
action-clear-recents-confirm = Очистить
action-remove-recent = Убрать из списка
action-back-to-start = На стартовую
action-retry = Повторить попытку
action-cancel = Отмена
action-enter-fullscreen = На весь экран
action-exit-fullscreen = Выйти из полноэкранного режима

menu-file = Файл
menu-audio = Аудио
menu-subtitles = Субтитры
menu-view = Вид
menu-playback-speed = Скорость воспроизведения
menu-audio-track = Звуковая дорожка
menu-quality = Качество

dialog-open-file-title = Открыть видео
dialog-open-subtitle-title = Загрузить файл субтитров
dialog-open-url-title = Открыть URL
dialog-open-url-field = Адрес видео или потока
dialog-open-url-placeholder = https://example.org/video.mp4
dialog-open-url-hint = Поддерживаются прямые видеофайлы, списки HLS (.m3u8) и веб-ссылки при наличии yt-dlp.
dialog-clear-recents-title = Очистить историю просмотров?
dialog-clear-recents-body = { $count ->
    [one] Удалить { $count } запись из истории и её сохранённую позицию воспроизведения?
    [few] Удалить { $count } записи из истории и их сохранённые позиции воспроизведения?
   *[other] Удалить { $count } записей из истории и их сохранённые позиции воспроизведения?
}

filter-video = Видеофайлы
filter-subtitles = Файлы субтитров

status-resolving-url = Разрешение ссылки…
status-opening-video = Открытие видео…
error-open-title = Не удалось открыть видео
error-playback-title = Ошибка воспроизведения
error-url-unsupported-scheme = Неподдерживаемая ссылка: ожидается http:// или https://
error-url-missing-host = В ссылке отсутствует имя узла
error-yt-dlp-not-installed = yt-dlp не установлен; установите yt-dlp для открытия веб-ссылок на видео
error-yt-dlp-timeout = Превышено время ожидания yt-dlp ({ $seconds } с)
error-url-canceled = Разрешение ссылки отменено
error-yt-dlp-failed = Ошибка yt-dlp: { $error }
error-yt-dlp-invalid-json = Не удалось разобрать ответ yt-dlp: { $error }
error-url-no-playable-stream = Для этой ссылки не найден воспроизводимый поток
error-url-worker-stopped = Поток разрешения ссылки остановился
error-subtitle-worker-stopped = Поток загрузки субтитров остановился

fallback-video-title = Видео
fallback-stream-title = Поток
fallback-subtitles-label = Субтитры
fallback-track-label = Дорожка { $index }

toast-cannot-choose = Не удалось открыть выбор файла: { $error }
toast-invalid-url = Введите корректный адрес http:// или https://
toast-clipboard-empty = В буфере обмена нет видеофайла или ссылки
toast-subtitle-loaded = Субтитры загружены: { $label }
toast-subtitle-failed = Не удалось загрузить субтитры: { $error }
toast-drop-subtitle-no-video = Сначала откройте видео, чтобы загрузить субтитры
toast-folder-no-videos = В папке не найдено видеофайлов
toast-recents-cleared = История просмотров очищена

shortcut-section-playback = Воспроизведение
shortcut-section-window = Окно и файлы
shortcut-play-pause = Воспроизвести или приостановить
shortcut-seek-forward = Перемотать вперёд на 5 секунд
shortcut-seek-backward = Перемотать назад на 5 секунд
shortcut-jump-forward = Перемотать вперёд на 10 секунд
shortcut-jump-backward = Перемотать назад на 10 секунд
shortcut-volume-up = Увеличить громкость
shortcut-volume-down = Уменьшить громкость
shortcut-mute = Выключить или включить звук
shortcut-speed-up = Ускорить воспроизведение
shortcut-speed-down = Замедлить воспроизведение
shortcut-fullscreen = Полноэкранный режим
shortcut-exit-fullscreen = Выйти из полноэкранного режима
