use std::{cell::Cell, rc::Rc, sync::OnceLock, time::Duration};

use meridian_toolkit::{TOOLBAR, prelude::*, toolbar_height, video::VideoEvent};

use crate::{tr, ui};

use super::{Message, Reel, Session};

const DEFAULT_WIDTH: f32 = 960.0;
const DEFAULT_HEIGHT: f32 = 600.0;
const JUMP_SEEK_STEP: Duration = Duration::from_secs(10);
static SHORTCUT_SECTIONS: OnceLock<Vec<ShortcutSection>> = OnceLock::new();

pub(crate) struct StageChrome {
    pub fullscreen: bool,
    pub window_width: f32,
    pub window_height: f32,
    pub toolbar_height: Cell<f32>,
    pub drop_hover: bool,
    pub pointer_in_toolbar: bool,
    pub toolbar_hover_sent: Rc<Cell<bool>>,
    #[cfg(test)]
    pub pointer_messages: u64,
}

impl Default for StageChrome {
    fn default() -> Self {
        Self {
            fullscreen: false,
            window_width: DEFAULT_WIDTH,
            window_height: DEFAULT_HEIGHT,
            toolbar_height: Cell::new(TOOLBAR),
            drop_hover: false,
            pointer_in_toolbar: false,
            toolbar_hover_sent: Rc::new(Cell::new(false)),
            #[cfg(test)]
            pointer_messages: 0,
        }
    }
}

impl Reel {
    pub(crate) fn layout(&self) -> ui::LayoutClass {
        ui::LayoutClass::from_size(self.chrome.window_width, self.chrome.window_height)
    }

    pub(crate) fn controls_held(&self) -> bool {
        self.chrome.pointer_in_toolbar || self.url_dialog_open || self.confirm_clear_recents
    }

    pub(super) fn sync_controls_hold(&mut self) {
        let held = self.controls_held();
        if let Session::Playing(active) = &mut self.session {
            active.player.hold_controls(held);
            active.controls_visible = active.player.controls_visible();
        }
    }

    pub(super) fn set_pointer_in_toolbar(&mut self, in_toolbar: bool) -> bool {
        if self.chrome.pointer_in_toolbar == in_toolbar {
            return false;
        }
        let was_held = self.controls_held();
        self.chrome.pointer_in_toolbar = in_toolbar;
        if self.controls_held() != was_held {
            self.sync_controls_hold();
        }
        true
    }

    pub(super) fn set_url_dialog_open(&mut self, open: bool) {
        let was_held = self.controls_held();
        self.url_dialog_open = open;
        if open {
            self.confirm_clear_recents = false;
        }
        if self.controls_held() != was_held {
            self.sync_controls_hold();
        }
    }

    pub(super) fn set_fullscreen(&mut self, fullscreen: bool) {
        self.chrome.fullscreen = fullscreen;
        self.sender.fullscreen(fullscreen);
    }

    fn menu(&self) -> Vec<Vec<MenuItem<Message>>> {
        let mut open_section = vec![
            MenuItem::new(tr!("action-open-file"), Message::ChooseFile),
            MenuItem::new(tr!("action-open-url"), Message::ShowUrlDialog),
            MenuItem::new(tr!("action-paste"), Message::Paste),
        ];
        if matches!(self.session, Session::Playing(_)) {
            open_section.push(MenuItem::new(
                tr!("action-load-subtitles"),
                Message::ChooseSubtitleFile,
            ));
        }
        let mut sections = vec![open_section];
        if matches!(self.session, Session::Playing(_)) {
            sections.push(vec![MenuItem::new(
                tr!("action-back-to-start"),
                Message::BackToStart,
            )]);
        } else if !self.state.recents.is_empty() {
            sections.push(vec![
                MenuItem::new(tr!("action-clear-recents"), Message::ClearRecents).destructive(),
            ]);
        }
        sections
    }

    fn shortcuts() -> Vec<ShortcutSection> {
        SHORTCUT_SECTIONS
            .get_or_init(|| {
                let pair = |label: String, keys: &[&str]| {
                    (
                        label,
                        keys.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>(),
                    )
                };
                vec![
                    ShortcutSection {
                        title: tr!("shortcut-section-playback"),
                        shortcuts: vec![
                            pair(tr!("shortcut-play-pause"), &["space", "k"]),
                            pair(tr!("shortcut-seek-forward"), &["Right"]),
                            pair(tr!("shortcut-seek-backward"), &["Left"]),
                            pair(tr!("shortcut-jump-forward"), &["l"]),
                            pair(tr!("shortcut-jump-backward"), &["j"]),
                            pair(tr!("shortcut-volume-up"), &["Up"]),
                            pair(tr!("shortcut-volume-down"), &["Down"]),
                            pair(tr!("shortcut-mute"), &["m"]),
                            pair(tr!("shortcut-speed-up"), &["bracketright"]),
                            pair(tr!("shortcut-speed-down"), &["bracketleft"]),
                        ],
                    },
                    ShortcutSection {
                        title: tr!("shortcut-section-window"),
                        shortcuts: vec![
                            pair(tr!("shortcut-fullscreen"), &["f", "F11"]),
                            pair(tr!("shortcut-exit-fullscreen"), &["Escape"]),
                            pair(tr!("action-back-to-start"), &["<Alt>Left"]),
                            pair(tr!("action-open-file"), &["<Control>o"]),
                            pair(tr!("action-open-url"), &["<Control>l"]),
                            pair(tr!("action-paste"), &["<Control>v"]),
                            pair(tr!("action-load-subtitles"), &["<Control><Shift>s"]),
                        ],
                    },
                ]
            })
            .clone()
    }
}

impl App for Reel {
    type Message = Message;

    fn update(&mut self, message: Message) {
        let _ = self.apply(message);
    }

    fn update_changed(&mut self, message: Message) -> bool {
        self.apply(message)
    }

    fn subscriptions(&self, _cx: &Context) -> Vec<Subscription<Message>> {
        match &self.session {
            Session::Playing(active) => vec![active.player.updates().map(Message::PlayerState)],
            _ => Vec::new(),
        }
    }

    fn body(&self, cx: &Context) -> Body<Message> {
        self.chrome
            .toolbar_height
            .set(toolbar_height(cx.style().corner_scale));
        let window_title = match &self.session {
            Session::Start => tr!("app-title"),
            Session::Loading { title, .. } | Session::Error { title, .. } => {
                tr!("window-title", title = title.clone())
            }
            Session::Playing(active) => tr!("window-title", title = active.title.clone()),
        };

        let mut body = Body::page(ui::build_page(self, cx))
            .window_title(window_title)
            .menu(self.menu())
            .shortcuts(Self::shortcuts())
            .on_window_change(Message::WindowChanged)
            .on_close(Message::CloseRequested);

        if self.url_dialog_open {
            body = body.over([ui::open_url_dialog(&self.url_input)]);
        } else if self.confirm_clear_recents && !self.state.recents.is_empty() {
            body = body.over([ui::clear_recents_alert(self.state.recents.len())]);
        } else {
            body = body
                .shortcut("<Control>o", Message::ChooseFile)
                .shortcut("<Control>l", Message::ShowUrlDialog)
                .shortcut("<Control>v", Message::Paste)
                .shortcut("F11", Message::ToggleFullscreen);
            if matches!(self.session, Session::Playing(_)) {
                body = body
                    .shortcut("f", Message::ToggleFullscreen)
                    .shortcut("<Alt>Left", Message::BackToStart)
                    .shortcut("<Control><Shift>s", Message::ChooseSubtitleFile)
                    .shortcut("k", Message::Video(VideoEvent::TogglePlay))
                    .shortcut(
                        "j",
                        Message::SeekRelative(-JUMP_SEEK_STEP.as_secs().cast_signed()),
                    )
                    .shortcut(
                        "l",
                        Message::SeekRelative(JUMP_SEEK_STEP.as_secs().cast_signed()),
                    )
                    .shortcut("bracketleft", Message::StepRate(-1))
                    .shortcut("bracketright", Message::StepRate(1));
            }
            if self.chrome.fullscreen {
                body = body.shortcut("Escape", Message::ExitFullscreen);
            }
        }
        body
    }
}
