//! Adaptive view builders for Reel: responsive start page with Continue
//! Watching spotlight and recents layout, playing video stage with synchronized
//! toolbar/controls auto-hide, concentric HIG drop halo, and Open URL dialog.

mod start;

use std::rc::Rc;

use meridian_toolkit::{
    DIALOG_RADIUS, paint, prelude::*, style, surface::WidgetMaterial, toolbar_height,
    video::video_player,
};

use crate::{
    app::{ActivePlayback, Message, Reel, Session},
    state::MediaSource,
    tr,
};

use start::start_page;

pub(super) const COMPACT_MAX_WIDTH: f32 = 540.0;
const WIDE_MIN_WIDTH: f32 = 900.0;
const SHORT_MAX_HEIGHT: f32 = 420.0;
pub(super) const MEDIUM_MAX_WIDTH: f32 = 680.0;
pub(super) const WIDE_MAX_WIDTH: f32 = 980.0;
const DROP_HALO_INSET: f32 = 8.0;
const DROP_HALO_SQUARE_RADIUS: f32 = 10.0;
const STAGE_BACKGROUND: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Responsive layout tier derived from the window's logical dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutTier {
    Compact,
    Medium,
    Wide,
}

/// Complete layout classification used to rebuild only across real breakpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutClass {
    pub tier: LayoutTier,
    pub short: bool,
}

impl LayoutClass {
    pub fn from_size(width: f32, height: f32) -> Self {
        let tier = if width < COMPACT_MAX_WIDTH {
            LayoutTier::Compact
        } else if width >= WIDE_MIN_WIDTH {
            LayoutTier::Wide
        } else {
            LayoutTier::Medium
        };
        Self {
            tier,
            short: height < SHORT_MAX_HEIGHT,
        }
    }
}

/// Builds the active page for Reel's current session state and window size.
pub fn build_page(reel: &Reel, cx: &Context) -> Page<Message> {
    let layout = reel.layout();
    match &reel.session {
        Session::Start => start_page(reel, cx, layout),
        Session::Loading {
            title,
            resolving_url,
        } => loading_page(reel, cx, title, *resolving_url),
        Session::Error {
            source,
            title,
            message,
        } => error_page(reel, cx, source, title, message),
        Session::Playing(active) => playing_page(reel, cx, active, layout),
    }
}

/// Builds the modal Open URL dialog when open.
pub fn open_url_dialog(url_input: &str) -> View<Message> {
    let trimmed = url_input.trim();
    let has_input = !trimmed.is_empty();
    let invalid = has_input && crate::url::classify_url(trimmed).is_err();
    let confirm = (has_input && !invalid).then_some(Message::SubmitUrlDialog);
    let url_field = entry(url_input)
        .placeholder(tr!("dialog-open-url-placeholder"))
        .accessible_name(tr!("dialog-open-url-field"))
        .autofocus()
        .on_input(Message::UrlInputChanged)
        .on_submit(Message::SubmitUrlDialog)
        .align(Align::Fill, Align::Center)
        .margin(Insets::x(12.0))
        .key("url-entry");
    let field_pill = overlay![url_field]
        .min_size(0.0, 34.0)
        .radius(style::control_radius(34.0))
        .clip()
        .background(Paint::Foreground(0.1))
        .focus_within()
        .expand_width();
    let error_note = invalid.then(|| {
        label(tr!("toast-invalid-url"))
            .font(Font::SMALL)
            .color(paint::ERROR_TEXT)
            .wrap()
    });
    let content = col![
        field_pill,
        ..error_note,
        label(tr!("dialog-open-url-hint"))
            .font(Font::SMALL)
            .opacity(style::DIM)
            .wrap(),
    ]
    .spacing(10.0)
    .align(Align::Fill, Align::Start)
    .margin(Insets::xy(24.0, 16.0));

    form_dialog(tr!("dialog-open-url-title"), content)
        .cancel(tr!("action-cancel"), Message::CloseUrlDialog)
        .confirm(tr!("action-open"), confirm)
        .into()
}

/// Builds the modal confirmation alert before clearing recent history.
pub fn clear_recents_alert(count: usize) -> View<Message> {
    alert(tr!("dialog-clear-recents-title"))
        .body(tr!("dialog-clear-recents-body", count = count))
        .answer(
            tr!("action-cancel"),
            Answer::Plain,
            Message::CancelClearRecents,
        )
        .answer(
            tr!("action-clear-recents-confirm"),
            Answer::Destructive,
            Message::ConfirmClearRecents,
        )
        .escape(Message::CancelClearRecents)
        .into()
}

fn loading_page(reel: &Reel, cx: &Context, title: &str, resolving_url: bool) -> Page<Message> {
    let status = if resolving_url {
        tr!("status-resolving-url")
    } else {
        tr!("status-opening-video")
    };
    let content = col![
        spinner().align(Align::Center, Align::Center),
        label(title.to_owned())
            .font(Font::HEADING)
            .ellipsize()
            .align(Align::Center, Align::Center),
        label(status)
            .font(Font::SMALL)
            .opacity(style::DIM)
            .align(Align::Center, Align::Center),
        button(tr!("action-cancel"))
            .align(Align::Center, Align::Center)
            .on_press(Message::BackToStart),
    ]
    .spacing(12.0)
    .align(Align::Center, Align::Center)
    .center();

    Page::new(wrap_drop_target(content, reel.chrome.drop_hover, cx))
        .key("loading")
        .title(title.to_owned())
        .back(Message::BackToStart)
}

fn error_page(
    reel: &Reel,
    cx: &Context,
    source: &MediaSource,
    title: &str,
    message: &str,
) -> Page<Message> {
    let content = col![
        empty_state("dialog-error-symbolic", tr!("error-open-title"))
            .description(message.to_owned())
            .action(tr!("action-retry"), Message::OpenSource(source.clone())),
        button(tr!("action-back-to-start"))
            .align(Align::Center, Align::Center)
            .on_press(Message::BackToStart),
    ]
    .spacing(12.0)
    .align(Align::Center, Align::Center)
    .center();

    let top_inset = toolbar_height(cx.style().corner_scale);
    Page::new(wrap_drop_target(
        scroll(Axis::Down, content)
            .scroll_insets(top_inset, 0.0)
            .expand(),
        reel.chrome.drop_hover,
        cx,
    ))
    .under_toolbar()
    .key("error")
    .title(title.to_owned())
    .back(Message::BackToStart)
}

fn playing_page(
    reel: &Reel,
    cx: &Context,
    active: &ActivePlayback,
    layout: LayoutClass,
) -> Page<Message> {
    let chrome_hidden = !active.controls_visible && !reel.controls_held();
    let error_card = active
        .state
        .error
        .as_deref()
        .map(|err| playback_error_overlay(&active.source, err, layout.short));
    let stage: View<Message> = overlay![
        video_player(&active.player, Message::Video).expand(),
        ..error_card,
    ]
    .expand()
    .on_double_click(Message::ToggleFullscreen)
    .on_double_tap(Message::ToggleFullscreen)
    .cursor(if chrome_hidden {
        Cursor::Hidden
    } else {
        Cursor::Default
    })
    .into();
    let wrapped = wrap_drop_target(stage, reel.chrome.drop_hover, cx);

    let (fs_icon, fs_label) = if reel.chrome.fullscreen {
        ("view-restore-symbolic", tr!("action-exit-fullscreen"))
    } else {
        ("view-fullscreen-symbolic", tr!("action-enter-fullscreen"))
    };

    // Leading back button + explicit Alt+Left avoids binding Escape to BackToStart
    // during windowed playback so Escape remains reserved for exiting fullscreen.
    let mut page = Page::new(wrapped)
        .key("stage")
        .under_toolbar()
        .background(STAGE_BACKGROUND)
        .toolbar_hidden(chrome_hidden)
        .title(active.title.clone())
        .leading(
            icon_button("go-previous-symbolic", tr!("action-back-to-start"))
                .on_press(Message::BackToStart),
        );
    if layout.tier != LayoutTier::Compact
        && let Some(sub) = stage_subtitle(active)
    {
        page = page.subtitle(sub);
    }
    page.action(
        icon_button(
            "media-view-subtitles-symbolic",
            tr!("action-load-subtitles"),
        )
        .on_press(Message::ChooseSubtitleFile),
    )
    .action(icon_button(fs_icon, fs_label).on_press(Message::ToggleFullscreen))
    .over([toolbar_hover_sensor(reel)])
}

fn toolbar_hover_sensor(reel: &Reel) -> View<Message> {
    let sender = reel.sender();
    let hovered_state = Rc::clone(&reel.chrome.toolbar_hover_sent);
    let toolbar_h = reel.chrome.toolbar_height.get();
    // Placed in the page overlay above both video_player and the toolbar so
    // pointer motion over the video never emits app messages while hovering the
    // visible toolbar stays detected without blocking button clicks or dragging.
    empty()
        .min_size(0.0, toolbar_h)
        .align(Align::Fill, Align::Start)
        .hidden_from_access()
        .on_pointer_direct(move |event| {
            let hovered = !matches!(event, PointerEvent::Leave);
            if hovered_state.replace(hovered) != hovered {
                sender.send(Message::ToolbarHover(hovered));
            }
            false
        })
        .key("stage-toolbar-hover")
}

fn stage_subtitle(active: &ActivePlayback) -> Option<String> {
    let (w, h) = active.state.coded_size;
    if w > 0 && h > 0 {
        return Some(format!("{w} × {h}"));
    }
    let loc = active.source.location_label();
    (!loc.is_empty()).then_some(loc)
}

fn playback_error_overlay(source: &MediaSource, error: &str, short: bool) -> View<Message> {
    let inner = col![
        icon("dialog-error-symbolic", if short { 24.0 } else { 32.0 })
            .color(paint::ERROR)
            .align(Align::Center, Align::Center),
        label(tr!("error-playback-title"))
            .font(Font::HEADING)
            .centered()
            .align(Align::Center, Align::Center),
        label(error.to_owned())
            .font(Font::SMALL)
            .opacity(style::DIM)
            .wrap()
            .centered()
            .max_text_width(340.0)
            .align(Align::Center, Align::Center),
        row![
            button(tr!("action-retry"))
                .suggested()
                .on_press(Message::OpenSource(source.clone())),
            button(tr!("action-back-to-start")).on_press(Message::BackToStart),
        ]
        .spacing(10.0)
        .align(Align::Center, Align::Center),
    ]
    .spacing(if short { 8.0 } else { 10.0 })
    .align(Align::Center, Align::Center)
    .margin(Insets::all(if short { 14.0 } else { 20.0 }));

    overlay![inner]
        .radius(DIALOG_RADIUS)
        .dialog()
        .center()
        .key("playback-error")
        .into()
}

pub(super) fn wrap_drop_target(
    content: impl IntoView<Message>,
    drop_hover: bool,
    cx: &Context,
) -> View<Message> {
    let halo = drop_hover.then(|| drop_halo(cx));
    overlay![content.into(), ..halo]
        .expand()
        .on_drop(handle_drop)
        .into()
}

fn drop_halo(cx: &Context) -> View<Message> {
    let ws = cx.window_state();
    let halo = empty()
        .expand()
        .background(paint::ACCENT_SOFT)
        .border(2.0, paint::ACCENT)
        .margin(Insets::all(DROP_HALO_INSET))
        .fade_transition(Spring::QUICK)
        .hidden_from_access()
        .key("drop-halo");
    if ws.fullscreen || ws.maximized {
        halo.radius(DROP_HALO_SQUARE_RADIUS)
    } else {
        halo.radius_within(style::WINDOW_RADIUS, DROP_HALO_INSET)
    }
}

fn handle_drop(event: DropEvent) -> Option<Message> {
    match event.phase {
        DropPhase::Over => match event.carried {
            DragData::Files | DragData::Text(_) => Some(Message::DropHover(true)),
            _ => None,
        },
        DropPhase::Dropped(DropData::Files(uris)) => {
            let sources: Vec<MediaSource> = uris
                .iter()
                .filter_map(|uri| MediaSource::parse_text(uri))
                .collect();
            if sources.is_empty() {
                Some(Message::DropHover(false))
            } else {
                Some(Message::HandleDroppedSources(sources))
            }
        }
        DropPhase::Dropped(DropData::Text(text)) => MediaSource::parse_text(&text)
            .map(|source| Message::HandleDroppedSources(vec![source]))
            .or(Some(Message::DropHover(false))),
        DropPhase::Left | DropPhase::Dropped(_) => Some(Message::DropHover(false)),
    }
}
