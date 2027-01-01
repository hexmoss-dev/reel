about-summary = Oglądaj wideo
translator-credits = sachesi

app-title = Odtwarzacz wideo
window-title = { $title } — Odtwarzacz wideo

start-empty-title = Obejrzyj wideo
start-empty-description = Otwórz plik lokalny, wklej odnośnik za pomocą Ctrl+V lub przeciągnij wideo do tego okna.

recent-heading = Ostatnie
recent-count = { $count ->
    [one] { $count } pozycja
    [few] { $count } pozycje
    [many] { $count } pozycji
   *[other] { $count } pozycji
}
recent-resume-at = Wznów od { $time }
continue-watching = Oglądaj dalej
quick-open-heading = Otwórz wideo
quick-open-hint = Przeciągnij plik wideo lub napisy w dowolne miejsce albo wklej przez Ctrl+V.

action-open = Otwórz
action-play = Odtwórz
action-pause = Wstrzymaj
action-resume = Wznów
action-mute = Wycisz
action-subtitles-off = Wyłączone
action-open-file = Otwórz plik…
action-open-url = Otwórz adres URL…
action-paste = Wklej odnośnik lub plik
action-load-subtitles = Wczytaj plik napisów…
action-clear-recents = Wyczyść ostatnie
action-clear-recents-confirm = Wyczyść historię
action-remove-recent = Usuń z ostatnich
action-back-to-start = Wróć do ekranu startowego
action-retry = Spróbuj ponownie
action-cancel = Anuluj
action-enter-fullscreen = Pełny ekran
action-exit-fullscreen = Opuść pełny ekran

menu-file = Plik
menu-audio = Dźwięk
menu-subtitles = Napisy
menu-view = Widok
menu-playback-speed = Prędkość odtwarzania
menu-audio-track = Ścieżka dźwiękowa
menu-quality = Jakość

dialog-open-file-title = Otwórz wideo
dialog-open-subtitle-title = Wczytaj plik napisów
dialog-open-url-title = Otwórz adres URL
dialog-open-url-field = Adres URL wideo lub strumienia
dialog-open-url-placeholder = https://example.org/video.mp4
dialog-open-url-hint = Obsługuje bezpośrednie pliki wideo, listy HLS (.m3u8) oraz odnośniki do wideo w sieci, gdy zainstalowano yt-dlp.
dialog-clear-recents-title = Wyczyścić ostatnią historię?
dialog-clear-recents-body = { $count ->
    [one] Usunąć { $count } ostatnią pozycję i jej zapisaną pozycję odtwarzania?
    [few] Usunąć { $count } ostatnie pozycje i ich zapisane pozycje odtwarzania?
    [many] Usunąć { $count } ostatnich pozycji i ich zapisane pozycje odtwarzania?
   *[other] Usunąć { $count } ostatnich pozycji i ich zapisane pozycje odtwarzania?
}

filter-video = Pliki wideo
filter-subtitles = Pliki napisów

status-resolving-url = Rozwiązywanie adresu URL…
status-opening-video = Otwieranie wideo…
error-open-title = Nie udało się otworzyć wideo
error-playback-title = Błąd odtwarzania
error-url-unsupported-scheme = Nieobsługiwany adres URL: oczekiwano http:// lub https://
error-url-missing-host = Brak nazwy hosta w adresie URL
error-yt-dlp-not-installed = Nie zainstalowano yt-dlp; zainstaluj yt-dlp, aby otwierać odnośniki do wideo w sieci
error-yt-dlp-timeout = Przekroczono limit czasu yt-dlp po { $seconds } s
error-url-canceled = Anulowano rozwiązywanie adresu URL
error-yt-dlp-failed = Błąd yt-dlp: { $error }
error-yt-dlp-invalid-json = Nie udało się przetworzyć wyjścia yt-dlp: { $error }
error-url-no-playable-stream = Nie znaleziono odtwarzalnego strumienia dla tego adresu URL
error-url-worker-stopped = Proces rozwiązywania adresu URL został zatrzymany
error-subtitle-worker-stopped = Proces wczytywania napisów został zatrzymany

fallback-video-title = Wideo
fallback-stream-title = Strumień
fallback-subtitles-label = Napisy
fallback-track-label = Ścieżka { $index }

toast-cannot-choose = Nie udało się otworzyć okna wyboru pliku: { $error }
toast-invalid-url = Wpisz prawidłowy adres http:// lub https://
toast-clipboard-empty = Schowek nie zawiera pliku wideo ani adresu URL
toast-subtitle-loaded = Wczytano napisy: { $label }
toast-subtitle-failed = Nie udało się wczytać napisów: { $error }
toast-drop-subtitle-no-video = Otwórz wideo przed wczytaniem napisów
toast-folder-no-videos = Nie znaleziono plików wideo w folderze
toast-recents-cleared = Wyczyszczono ostatnią historię

shortcut-section-playback = Odtwarzanie
shortcut-section-window = Okno i pliki
shortcut-play-pause = Odtwórz lub wstrzymaj
shortcut-seek-forward = Przewiń do przodu o 5 sekund
shortcut-seek-backward = Przewiń do tyłu o 5 sekund
shortcut-jump-forward = Skocz do przodu o 10 sekund
shortcut-jump-backward = Skocz do tyłu o 10 sekund
shortcut-volume-up = Zwiększ głośność
shortcut-volume-down = Zmniejsz głośność
shortcut-mute = Wycisz lub włącz dźwięk
shortcut-speed-up = Zwiększ prędkość odtwarzania
shortcut-speed-down = Zmniejsz prędkość odtwarzania
shortcut-fullscreen = Przełącz pełny ekran
shortcut-exit-fullscreen = Opuść pełny ekran
