//! Reel: video player of the Meridian desktop with hardware-accelerated decode,
//! HTTP/HLS and `yt-dlp` streaming, sidecar and embedded subtitles, resume
//! history, MPRIS2 controls, and playback sleep inhibition.

mod app;
mod i18n;
mod playback;
mod state;
mod subtitles;
mod ui;
mod url;

use std::{path::PathBuf, process::ExitCode};

use meridian_toolkit::prelude::*;

use crate::{
    app::{Message, Reel},
    state::MediaSource,
};

pub(crate) const ID: &str = "org.hexmoss.Reel";

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::builder()
                .with_default_directive(tracing_subscriber::filter::LevelFilter::WARN.into())
                .from_env_lossy(),
        )
        .with_writer(std::io::stderr)
        .init();

    Program::new(ID)
        .name(tr!("app-title"))
        .size(960, 600)
        .min_size(400, 320)
        .about(app_about())
        .on_open(targets_to_messages)
        .run(|sender| Reel::new(sender, default_state_file(), true))
}

pub(crate) fn app_about() -> About {
    let translators = tr!("translator-credits");
    let translators = if translators == "translator-credits" {
        String::new()
    } else {
        translators
    };
    About::default()
        .name(tr!("app-title"))
        .icon(ID)
        .version(env!("CARGO_PKG_VERSION"))
        .website("https://github.com/hexmoss-dev/reel")
        .issues("https://github.com/hexmoss-dev/reel/issues")
        .license("GPL-3.0-or-later")
        .copyright("© sachesi")
        .comments(tr!("about-summary"))
        .translators(translators)
}

/// Maps CLI arguments and second-instance `Program::on_open` targets into messages.
pub(crate) fn targets_to_messages(targets: &[OpenTarget]) -> Vec<Message> {
    let sources: Vec<MediaSource> = targets
        .iter()
        .filter_map(MediaSource::from_open_target)
        .collect();
    if sources.is_empty() {
        Vec::new()
    } else {
        vec![Message::HandleDroppedSources(sources)]
    }
}

fn default_state_file() -> PathBuf {
    meridian_dirs::state_home().join(ID).join("state.json")
}

#[cfg(test)]
mod tests;
