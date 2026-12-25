//! Adaptive view builders for Reel: responsive start page with Continue
//! Watching spotlight and recents layout, playing video stage with synchronized
//! toolbar/controls auto-hide, concentric HIG drop halo, and Open URL dialog.

use std::{rc::Rc, time::Duration};

use meridian_toolkit::{
    DIALOG_RADIUS, paint, prelude::*, progress, style, surface::WidgetMaterial, toolbar_height,
    video::video_player,
};

use crate::{
    app::{ActivePlayback, Message, Reel, Session},
    playback::format_duration,
    state::{MediaSource, RecentItem},
    tr,
};

const COMPACT_MAX_WIDTH: f32 = 540.0;
const WIDE_MIN_WIDTH: f32 = 900.0;
const SHORT_MAX_HEIGHT: f32 = 420.0;
const MEDIUM_MAX_WIDTH: f32 = 680.0;
const WIDE_MAX_WIDTH: f32 = 980.0;
const QUICK_CARD_WIDTH: f32 = 250.0;
const EMPTY_ACTIONS_WIDTH: f32 = 260.0;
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

fn start_page(reel: &Reel, cx: &Context, layout: LayoutClass) -> Page<Message> {
    let top_inset = toolbar_height(cx.style().corner_scale);
    let inner = if reel.state.recents.is_empty() {
        empty_start_view(layout, top_inset)
    } else {
        recents_start_view(&reel.state.recents, layout, top_inset)
    };
    let wrapped = wrap_drop_target(inner, reel.chrome.drop_hover, cx);
    Page::new(wrapped)
        .under_toolbar()
        .key("start")
        .action(
            icon_button("document-open-symbolic", tr!("action-open-file"))
                .on_press(Message::ChooseFile),
        )
        .action(
            icon_button("insert-link-symbolic", tr!("action-open-url"))
                .on_press(Message::ShowUrlDialog),
        )
}

fn empty_start_view(layout: LayoutClass, top_inset: f32) -> View<Message> {
    let open_file = button(tr!("action-open-file"))
        .icon("document-open-symbolic")
        .suggested()
        .on_press(Message::ChooseFile);
    let open_url = button(tr!("action-open-url"))
        .icon("insert-link-symbolic")
        .on_press(Message::ShowUrlDialog);
    let actions: View<Message> = if layout.tier == LayoutTier::Compact {
        col![open_file.expand_width(), open_url.expand_width()]
            .spacing(8.0)
            .clamp(EMPTY_ACTIONS_WIDTH, EMPTY_ACTIONS_WIDTH)
            .align(Align::Fill, Align::Center)
            .into()
    } else {
        row![open_file, open_url]
            .spacing(10.0)
            .align(Align::Center, Align::Center)
            .into()
    };

    let desc = (!layout.short).then(|| {
        label(tr!("start-empty-description"))
            .wrap()
            .centered()
            .opacity(style::DIM)
            .max_text_width(400.0)
            .align(Align::Center, Align::Center)
    });
    let icon_size = if layout.short { 44.0 } else { 56.0 };
    let body = col![
        icon("video-x-generic-symbolic", icon_size)
            .opacity(0.45)
            .align(Align::Center, Align::Center),
        label(tr!("start-empty-title"))
            .font(Font::TITLE)
            .centered()
            .align(Align::Center, Align::Center),
        ..desc,
        actions,
    ]
    .spacing(if layout.short { 10.0 } else { 14.0 })
    .align(Align::Fill, Align::Center)
    .margin(Insets::xy(20.0, if layout.short { 16.0 } else { 28.0 }));

    scroll(Axis::Down, body)
        .scroll_insets(top_inset, 0.0)
        .expand()
        .into()
}

fn recents_start_view(
    recents: &[RecentItem],
    layout: LayoutClass,
    top_inset: f32,
) -> View<Message> {
    let spotlight = recents
        .first()
        .filter(|item| item.resume_position().is_some());
    let rest = if spotlight.is_some() {
        &recents[1..]
    } else {
        recents
    };

    let mut sections: Vec<View<Message>> = Vec::new();
    match (layout.tier, spotlight) {
        (LayoutTier::Wide, Some(hero)) => {
            sections.push(
                row![
                    spotlight_card(hero, layout).expand_width(),
                    quick_open_card(layout, false),
                ]
                .spacing(16.0)
                .align(Align::Fill, Align::Fill)
                .into(),
            );
        }
        (_, Some(hero)) => {
            sections.push(spotlight_card(hero, layout));
            sections.push(quick_actions_row(layout, false));
        }
        (_, None) => {
            sections.push(quick_actions_row(layout, true));
        }
    }

    if rest.is_empty() {
        sections.push(spotlight_history_footer(recents.len()));
    } else {
        sections.push(recents_header(rest.len()));
        sections.push(recents_collection(rest, layout));
    }

    let (max_w, margin) = match layout.tier {
        LayoutTier::Compact => (COMPACT_MAX_WIDTH, Insets::xy(14.0, 12.0)),
        LayoutTier::Medium => (MEDIUM_MAX_WIDTH, Insets::xy(22.0, 16.0)),
        LayoutTier::Wide => (WIDE_MAX_WIDTH, Insets::xy(28.0, 20.0)),
    };
    let body = column(sections)
        .spacing(if layout.short { 12.0 } else { 16.0 })
        .clamp(max_w, 340.0)
        .margin(margin);

    scroll(Axis::Down, body)
        .scroll_insets(top_inset, 0.0)
        .expand()
        .into()
}

fn quick_actions_row(layout: LayoutClass, primary_open: bool) -> View<Message> {
    let mut open_file = button(tr!("action-open-file"))
        .icon("document-open-symbolic")
        .on_press(Message::ChooseFile);
    if primary_open {
        open_file = open_file.suggested();
    }
    let open_url = button(tr!("action-open-url"))
        .icon("insert-link-symbolic")
        .on_press(Message::ShowUrlDialog);
    if layout.tier == LayoutTier::Compact {
        row![open_file.expand_width(), open_url.expand_width()]
            .spacing(8.0)
            .align(Align::Fill, Align::Center)
            .into()
    } else {
        let paste_btn = (layout.tier == LayoutTier::Wide).then(|| {
            button(tr!("action-paste"))
                .icon("edit-paste-symbolic")
                .flat()
                .on_press(Message::Paste)
        });
        row![open_file, open_url, ..paste_btn]
            .spacing(10.0)
            .align(Align::Start, Align::Center)
            .into()
    }
}

fn quick_open_card(layout: LayoutClass, primary_open: bool) -> View<Message> {
    let hint = (!layout.short).then(|| {
        label(tr!("quick-open-hint"))
            .font(Font::SMALL)
            .opacity(style::DIM)
            .wrap()
    });
    let mut open_file = button(tr!("action-open-file"))
        .icon("document-open-symbolic")
        .expand_width()
        .on_press(Message::ChooseFile);
    if primary_open {
        open_file = open_file.suggested();
    }
    let inner = col![
        label(tr!("quick-open-heading"))
            .font(Font::HEADING)
            .align(Align::Start, Align::Center),
        ..hint,
        open_file,
        button(tr!("action-open-url"))
            .icon("insert-link-symbolic")
            .expand_width()
            .on_press(Message::ShowUrlDialog),
    ]
    .spacing(10.0)
    .align(Align::Fill, Align::Start)
    .margin(Insets::all(16.0));

    overlay![inner]
        .min_size(QUICK_CARD_WIDTH, 0.0)
        .max_width(QUICK_CARD_WIDTH)
        .radius(12.0)
        .background(paint::CARD)
        .border(1.0, paint::CARD_RIM)
        .into()
}

fn spotlight_card(item: &RecentItem, layout: LayoutClass) -> View<Message> {
    let subtitle = recent_subtitle(item, layout.tier == LayoutTier::Compact);
    let progress = progress_bar(item);
    let play_label = if item.resume_position().is_some() {
        tr!("action-resume")
    } else {
        tr!("action-play")
    };
    let badge = overlay![
        icon(source_icon(&item.source), 22.0)
            .color(paint::ACCENT_TEXT)
            .align(Align::Center, Align::Center)
    ]
    .min_size(44.0, 44.0)
    .radius(10.0)
    .background(paint::ACCENT_SOFT);

    let title_block = col![
        label(tr!("continue-watching"))
            .font(Font::SMALL)
            .color(paint::ACCENT_TEXT)
            .align(Align::Start, Align::Center),
        label(item.title.clone())
            .font(Font::HEADING)
            .ellipsize()
            .align(Align::Start, Align::Center),
        label(subtitle)
            .font(Font::SMALL)
            .opacity(style::DIM)
            .ellipsize()
            .align(Align::Start, Align::Center),
    ]
    .spacing(2.0)
    .expand_width();

    let action_row = row![
        button(play_label)
            .icon("media-playback-start-symbolic")
            .suggested()
            .on_press(Message::OpenSource(item.source.clone())),
        empty().expand_width(),
        icon_button("list-remove-symbolic", tr!("action-remove-recent"))
            .flat()
            .on_press(Message::RemoveRecent(item.source.clone())),
    ]
    .spacing(8.0)
    .align(Align::Fill, Align::Center);

    let top = row![badge, title_block]
        .spacing(14.0)
        .align(Align::Fill, Align::Center)
        .on_press(Message::OpenSource(item.source.clone()))
        .cursor(Cursor::Pointer);

    let inner = col![top, ..progress, action_row]
        .spacing(if layout.short { 8.0 } else { 12.0 })
        .align(Align::Fill, Align::Start)
        .margin(Insets::all(16.0));

    overlay![inner]
        .radius(12.0)
        .background(paint::CARD)
        .border(1.0, paint::CARD_RIM)
        .into()
}

fn spotlight_history_footer(total_count: usize) -> View<Message> {
    row![
        label(tr!("recent-count", count = total_count))
            .font(Font::SMALL)
            .opacity(style::DIM)
            .align(Align::Start, Align::Center)
            .expand_width(),
        button(tr!("action-clear-recents"))
            .flat()
            .on_press(Message::ClearRecents),
    ]
    .spacing(8.0)
    .align(Align::Fill, Align::Center)
    .into()
}

fn recents_header(item_count: usize) -> View<Message> {
    row![
        col![
            label(tr!("recent-heading"))
                .font(Font::HEADING)
                .align(Align::Start, Align::Center),
            label(tr!("recent-count", count = item_count))
                .font(Font::SMALL)
                .opacity(style::DIM)
                .align(Align::Start, Align::Center),
        ]
        .spacing(2.0)
        .expand_width(),
        button(tr!("action-clear-recents"))
            .flat()
            .on_press(Message::ClearRecents),
    ]
    .spacing(8.0)
    .align(Align::Fill, Align::Center)
    .into()
}

fn recents_collection(items: &[RecentItem], layout: LayoutClass) -> View<Message> {
    if layout.tier == LayoutTier::Wide && items.len() >= 2 {
        let mut grid_rows: Vec<View<Message>> = Vec::with_capacity(items.len().div_ceil(2));
        for pair in items.chunks(2) {
            let left = recent_card(&pair[0]);
            let right = pair
                .get(1)
                .map_or_else(|| empty().expand_width(), recent_card);
            grid_rows.push(
                row![left, right]
                    .spacing(12.0)
                    .homogeneous()
                    .align(Align::Fill, Align::Fill)
                    .into(),
            );
        }
        return column(grid_rows)
            .spacing(12.0)
            .align(Align::Fill, Align::Start)
            .into();
    }
    let compact = layout.tier == LayoutTier::Compact;
    let rows: Vec<View<Message>> = items.iter().map(|item| recent_row(item, compact)).collect();
    card_list(rows).into()
}

fn recent_card(item: &RecentItem) -> View<Message> {
    let body = recent_row_inner(item, false);
    overlay![body]
        .radius(12.0)
        .clip()
        .background(paint::CARD)
        .border(1.0, paint::CARD_RIM)
        .expand_width()
        .into()
}

fn recent_row(item: &RecentItem, compact: bool) -> View<Message> {
    recent_row_inner(item, compact)
}

fn recent_row_inner(item: &RecentItem, compact: bool) -> View<Message> {
    let subtitle = recent_subtitle(item, compact);
    let progress = progress_bar(item);

    let info_col = col![
        label(item.title.clone())
            .font(Font::HEADING)
            .ellipsize()
            .align(Align::Start, Align::Center),
        label(subtitle)
            .font(Font::SMALL)
            .opacity(style::DIM)
            .ellipsize()
            .align(Align::Start, Align::Center),
        ..progress,
    ]
    .spacing(3.0)
    .expand_width();

    let open_area = overlay![
        row![
            icon(source_icon(&item.source), 20.0).opacity(style::DIM),
            info_col,
        ]
        .spacing(12.0)
        .align(Align::Fill, Align::Center)
        .margin(Insets::xy(14.0, 10.0))
    ]
    .expand_width()
    .on_press(Message::OpenSource(item.source.clone()))
    .flat_control()
    .cursor(Cursor::Pointer);

    row![
        open_area,
        icon_button("list-remove-symbolic", tr!("action-remove-recent"))
            .flat()
            .margin(Insets::new(0.0, 10.0, 0.0, 4.0))
            .on_press(Message::RemoveRecent(item.source.clone())),
    ]
    .align(Align::Fill, Align::Center)
    .into()
}

fn progress_bar(item: &RecentItem) -> Option<View<Message>> {
    if item.position_ms == 0 || item.duration_ms == 0 {
        return None;
    }
    let frac = (item.position_ms as f32 / item.duration_ms as f32).clamp(0.02, 1.0);
    Some(
        progress(paint::ACCENT, frac)
            .expand_width()
            .hidden_from_access(),
    )
}

fn recent_subtitle(item: &RecentItem, compact: bool) -> String {
    let location = if compact {
        compact_location(&item.source)
    } else {
        item.source.location_label()
    };
    let resume = item.resume_position().map(|pos| {
        let base = tr!("recent-resume-at", time = format_duration(pos));
        if item.duration_ms > 0 {
            format!(
                "{base} / {}",
                format_duration(Duration::from_millis(item.duration_ms))
            )
        } else {
            base
        }
    });
    match (resume, location.is_empty()) {
        (Some(res), false) => format!("{res} · {location}"),
        (Some(res), true) => res,
        (None, false) => location,
        (None, true) if item.duration_ms > 0 => {
            format_duration(Duration::from_millis(item.duration_ms))
        }
        (None, true) => String::new(),
    }
}

fn compact_location(source: &MediaSource) -> String {
    match source {
        MediaSource::File { path } => path
            .parent()
            .and_then(|dir| dir.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        MediaSource::Url { .. } => source.location_label(),
    }
}

fn source_icon(source: &MediaSource) -> &'static str {
    if source.is_url() {
        "insert-link-symbolic"
    } else {
        "video-x-generic-symbolic"
    }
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

fn wrap_drop_target(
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
