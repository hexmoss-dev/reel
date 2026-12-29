about-summary = Дивіться відео
translator-credits = sachesi

app-title = Відеопрогравач
window-title = { $title } — Відеопрогравач

start-empty-title = Перегляд відео
start-empty-description = Відкрийте локальний файл, вставте посилання через Ctrl+V або перетягніть відео у це вікно.

recent-heading = Нещодавні
recent-count = { $count ->
    [one] { $count } запис
    [few] { $count } записи
   *[other] { $count } записів
}
recent-resume-at = Продовжити з { $time }
continue-watching = Продовжити перегляд
quick-open-heading = Відкрити відео
quick-open-hint = Перетягніть відео чи субтитри сюди або вставте через Ctrl+V.

action-open = Відкрити
action-play = Відтворити
action-pause = Пауза
action-resume = Продовжити
action-mute = Вимкнути звук
action-subtitles-off = Вимк.
action-open-file = Відкрити файл…
action-open-url = Відкрити URL…
action-paste = Вставити посилання або файл
action-load-subtitles = Завантажити субтитри…
action-clear-recents = Очистити історію
action-clear-recents-confirm = Очистити
action-remove-recent = Прибрати зі списку
action-back-to-start = На стартову
action-retry = Спробувати ще раз
action-cancel = Скасувати
action-enter-fullscreen = На весь екран
action-exit-fullscreen = Вийти з повноекранного режиму

menu-file = Файл
menu-audio = Аудіо
menu-subtitles = Субтитри
menu-view = Перегляд
menu-playback-speed = Швидкість відтворення
menu-audio-track = Звукова доріжка
menu-quality = Якість

dialog-open-file-title = Відкрити відео
dialog-open-subtitle-title = Завантажити файл субтитрів
dialog-open-url-title = Відкрити URL
dialog-open-url-field = Адреса відео або потоку
dialog-open-url-placeholder = https://example.org/video.mp4
dialog-open-url-hint = Підтримуються прямі відеофайли, списки HLS (.m3u8) та вебпосилання за наявності yt-dlp.
dialog-clear-recents-title = Очистити історію перегляду?
dialog-clear-recents-body = { $count ->
    [one] Видалити { $count } запис з історії та його збережену позицію відтворення?
    [few] Видалити { $count } записи з історії та їхні збережені позиції відтворення?
   *[other] Видалити { $count } записів з історії та їхні збережені позиції відтворення?
}

filter-video = Відеофайли
filter-subtitles = Файли субтитрів

status-resolving-url = Розв'язання посилання…
status-opening-video = Відкриття відео…
error-open-title = Не вдалося відкрити відео
error-playback-title = Помилка відтворення
error-url-unsupported-scheme = Непідтримуване посилання: очікується http:// або https://
error-url-missing-host = У посиланні відсутнє ім'я вузла
error-yt-dlp-not-installed = yt-dlp не встановлено; встановіть yt-dlp для відкриття вебпосилань на відео
error-yt-dlp-timeout = Перевищено час очікування yt-dlp ({ $seconds } с)
error-url-canceled = Розв'язання посилання скасовано
error-yt-dlp-failed = Помилка yt-dlp: { $error }
error-yt-dlp-invalid-json = Не вдалося розібрати відповідь yt-dlp: { $error }
error-url-no-playable-stream = Для цього посилання не знайдено відтворюваного потоку
error-url-worker-stopped = Потік розв'язання посилання зупинився
error-subtitle-worker-stopped = Потік завантаження субтитрів зупинився

fallback-video-title = Відео
fallback-stream-title = Потік
fallback-subtitles-label = Субтитри
fallback-track-label = Доріжка { $index }

toast-cannot-choose = Не вдалося відкрити вибір файлу: { $error }
toast-invalid-url = Введіть коректну адресу http:// або https://
toast-clipboard-empty = У буфері обміну немає відеофайлу або посилання
toast-subtitle-loaded = Субтитри завантажено: { $label }
toast-subtitle-failed = Не вдалося завантажити субтитри: { $error }
toast-drop-subtitle-no-video = Спочатку відкрийте відео, щоб завантажити субтитри
toast-folder-no-videos = У теці не знайдено відеофайлів
toast-recents-cleared = Історію перегляду очищено

shortcut-section-playback = Відтворення
shortcut-section-window = Вікно та файли
shortcut-play-pause = Відтворити або призупинити
shortcut-seek-forward = Перемотати вперед на 5 секунд
shortcut-seek-backward = Перемотати назад на 5 секунд
shortcut-jump-forward = Перемотати вперед на 10 секунд
shortcut-jump-backward = Перемотати назад на 10 секунд
shortcut-volume-up = Збільшити гучність
shortcut-volume-down = Зменшити гучність
shortcut-mute = Вимкнути або ввімкнути звук
shortcut-speed-up = Прискорити відтворення
shortcut-speed-down = Сповільнити відтворення
shortcut-fullscreen = Повноекранний режим
shortcut-exit-fullscreen = Вийти з повноекранного режиму
