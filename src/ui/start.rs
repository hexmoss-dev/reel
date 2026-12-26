//! Start page and recent-items views for Reel.

use std::time::Duration;

use meridian_toolkit::{
    paint, prelude::*, progress, style, surface::WidgetMaterial, toolbar_height,
};

use crate::{
    app::{Message, Reel},
    playback::format_duration,
    state::{MediaSource, RecentItem},
    tr,
};

use super::{
    COMPACT_MAX_WIDTH, LayoutClass, LayoutTier, MEDIUM_MAX_WIDTH, WIDE_MAX_WIDTH, wrap_drop_target,
};

const QUICK_CARD_WIDTH: f32 = 250.0;
const EMPTY_ACTIONS_WIDTH: f32 = 260.0;

pub(super) fn start_page(reel: &Reel, cx: &Context, layout: LayoutClass) -> Page<Message> {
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
