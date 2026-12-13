//! View builders for Reel: start page with recent files and URLs, active video
//! stage, track popovers, and the Open URL form dialog.

use meridian_toolkit::{paint, prelude::*, style, video::video_player};

use crate::{
    ActivePlayback, Message, Reel, Session,
    playback::format_duration,
    state::{MediaSource, RecentItem},
    tr,
};

const START_MAX_WIDTH: f32 = 640.0;
const STAGE_BACKGROUND: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Builds the active page for Reel's current session state.
pub fn build_page(reel: &Reel) -> Page<Message> {
    match &reel.session {
        Session::Start => start_page(reel),
        Session::Loading {
            title,
            resolving_url,
            ..
        } => loading_page(title, *resolving_url),
        Session::Error {
            source,
            title,
            message,
        } => error_page(source, title, message),
        Session::Playing(active) => playing_page(reel, active),
    }
}

/// Builds the modal Open URL dialog when open.
pub fn open_url_dialog(url_input: &str) -> View<Message> {
    let valid = !url_input.trim().is_empty();
    let confirm = valid.then_some(Message::SubmitUrlDialog);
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
        .min_size(0.0, 36.0)
        .radius(10.0)
        .clip()
        .background(Paint::Foreground(0.1))
        .focus_within()
        .expand_width();
    let content = col![
        field_pill,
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

fn start_page(reel: &Reel) -> Page<Message> {
    let inner = if reel.state.recents.is_empty() {
        empty_start_view()
    } else {
        recents_start_view(&reel.state.recents)
    };
    let wrapped = wrap_drop_target(inner);
    Page::new(wrapped)
        .action(
            icon_button("document-open-symbolic", tr!("action-open-file"))
                .on_press(Message::ChooseFile),
        )
        .action(
            icon_button("insert-link-symbolic", tr!("action-open-url"))
                .on_press(Message::ShowUrlDialog),
        )
}

fn empty_start_view() -> View<Message> {
    col![
        empty_state("video-x-generic-symbolic", tr!("start-empty-title"))
            .description(tr!("start-empty-description"))
            .action(tr!("action-open-file"), Message::ChooseFile),
        button(tr!("action-open-url"))
            .icon("insert-link-symbolic")
            .align(Align::Center, Align::Center)
            .on_press(Message::ShowUrlDialog),
    ]
    .spacing(12.0)
    .align(Align::Center, Align::Center)
    .center()
    .into()
}

fn recents_start_view(recents: &[RecentItem]) -> View<Message> {
    let actions = row![
        button(tr!("action-open-file"))
            .icon("document-open-symbolic")
            .suggested()
            .on_press(Message::ChooseFile),
        button(tr!("action-open-url"))
            .icon("insert-link-symbolic")
            .align(Align::Center, Align::Center)
            .on_press(Message::ShowUrlDialog),
    ]
    .spacing(10.0)
    .align(Align::Start, Align::Center);

    let header = row![
        col![
            label(tr!("recent-heading"))
                .font(Font::HEADING)
                .align(Align::Start, Align::Center),
            label(tr!("recent-count", count = recents.len()))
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
    .align(Align::Fill, Align::Center);

    let rows: Vec<View<Message>> = recents.iter().map(recent_row).collect();
    let list = card_list(rows);

    let body = col![actions, header, list]
        .spacing(16.0)
        .clamp(START_MAX_WIDTH, 400.0)
        .margin(Insets::xy(24.0, 20.0));

    scroll(Axis::Down, body).expand().into()
}

fn recent_row(item: &RecentItem) -> View<Message> {
    let kind_icon = if item.source.is_url() {
        "insert-link-symbolic"
    } else {
        "video-x-generic-symbolic"
    };
    let location = item.source.location_label();
    let subtitle = match item.resume_position() {
        Some(pos) if !location.is_empty() => format!(
            "{} · {location}",
            tr!("recent-resume-at", time = format_duration(pos))
        ),
        Some(pos) => tr!("recent-resume-at", time = format_duration(pos)),
        None => location,
    };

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
    ]
    .spacing(2.0)
    .expand_width()
    .on_press(Message::OpenSource(item.source.clone()))
    .cursor(Cursor::Pointer);

    row![
        icon(kind_icon, 20.0).opacity(style::DIM),
        info_col,
        icon_button("list-remove-symbolic", tr!("action-remove-recent"))
            .flat()
            .on_press(Message::RemoveRecent(item.source.clone())),
    ]
    .spacing(12.0)
    .align(Align::Fill, Align::Center)
    .margin(Insets::xy(14.0, 10.0))
    .into()
}

fn loading_page(title: &str, resolving_url: bool) -> Page<Message> {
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

    Page::new(wrap_drop_target(content))
        .title(title.to_owned())
        .back(Message::BackToStart)
}

fn error_page(source: &MediaSource, title: &str, message: &str) -> Page<Message> {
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

    Page::new(wrap_drop_target(content))
        .title(title.to_owned())
        .back(Message::BackToStart)
}

fn playing_page(reel: &Reel, active: &ActivePlayback) -> Page<Message> {
    let state = &active.state;
    let player_view: View<Message> =
        overlay![video_player(&active.player, Message::Video).expand()]
            .expand()
            .on_double_click(Message::ToggleFullscreen)
            .on_double_tap(Message::ToggleFullscreen)
            .into();
    let wrapped = wrap_drop_target(player_view);

    let (fs_icon, fs_label) = if reel.fullscreen {
        ("view-restore-symbolic", tr!("action-exit-fullscreen"))
    } else {
        ("view-fullscreen-symbolic", tr!("action-enter-fullscreen"))
    };

    Page::new(wrapped)
        .under_toolbar()
        .background(STAGE_BACKGROUND)
        .toolbar_hidden(reel.fullscreen && state.playing)
        .title(active.title.clone())
        .back(Message::BackToStart)
        .action(icon_button(fs_icon, fs_label).on_press(Message::ToggleFullscreen))
}

fn wrap_drop_target(content: impl IntoView<Message>) -> View<Message> {
    overlay([content.into()])
        .expand()
        .drop_background(paint::ACCENT_SOFT)
        .drop_border(2.0, paint::ACCENT)
        .on_drop(handle_drop)
        .into()
}

fn handle_drop(event: DropEvent) -> Option<Message> {
    match event.phase {
        DropPhase::Over => match event.carried {
            DragData::Files | DragData::Text(_) => Some(Message::DropHover),
            _ => None,
        },
        DropPhase::Dropped(DropData::Files(uris)) => {
            let sources: Vec<MediaSource> = uris
                .iter()
                .filter_map(|uri| MediaSource::parse_text(uri))
                .collect();
            (!sources.is_empty()).then_some(Message::HandleDroppedSources(sources))
        }
        DropPhase::Dropped(DropData::Text(text)) => {
            let source = MediaSource::parse_text(&text)?;
            Some(Message::HandleDroppedSources(vec![source]))
        }
        _ => None,
    }
}
