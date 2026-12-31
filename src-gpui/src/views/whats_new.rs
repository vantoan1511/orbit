use gpui::component::text::TextView;
use gpui::{AnyElement, App, FontWeight, Window, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_ui::{
    Alert, AlertSize, Badge, BadgeSize, Button, ButtonSize, ButtonVariant, Spinner, SpinnerSize,
    StatusTone,
};

use crate::icons::render_icon;
use crate::state::{WhatsNewLoadStatus, WhatsNewState};
use crate::theme::{OrbitTheme, apply_text_step};

const GITHUB_RELEASES_TAG_BASE: &str = "https://github.com/vantoan1511/orbit/releases/tag";

fn normalize_version(version: &str) -> &str {
    version.trim().trim_start_matches('v')
}

/// Builds the GitHub Releases tag URL for a given Orbit version.
pub fn release_tag_url(version: &str) -> String {
    let normalized = normalize_version(version);
    format!("{GITHUB_RELEASES_TAG_BASE}/v{normalized}")
}

/// Builds the header subtitle for the What's New view.
pub fn build_whats_new_subtitle(previous_version: Option<&str>) -> String {
    match previous_version
        .map(normalize_version)
        .filter(|v| !v.is_empty())
    {
        Some(prev) => format!("Updated from v{prev} · Release notes from GitHub Releases"),
        None => "Release notes from GitHub Releases".to_string(),
    }
}

pub fn render_whats_new_view(
    state: &WhatsNewState,
    theme: &OrbitTheme,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
    on_retry: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let version = normalize_version(state.current_version()).to_string();
    let heading = format!("What's new in {version}");
    let version_badge = format!("v{version}");
    let subtitle = build_whats_new_subtitle(state.previous_version());
    let github_url = release_tag_url(&version);
    let is_unavailable = matches!(
        state.status(),
        WhatsNewLoadStatus::Unavailable | WhatsNewLoadStatus::Idle
    );

    let body_block = match state.status() {
        WhatsNewLoadStatus::Loading => theme
            .style_card(div())
            .p_6()
            .bg(theme.surface.bg_panel)
            .flex()
            .items_center()
            .gap_3()
            .child(Spinner::new().id("whats-new-loading-spinner").size(SpinnerSize::Sm))
            .child(
                apply_text_step(div(), theme.typography.size_sm)
                    .text_color(theme.text.secondary)
                    .child(format!("Loading release notes for v{version}...")),
            )
            .into_any_element(),
        WhatsNewLoadStatus::Loaded(markdown) => theme
            .style_card(div())
            .p_6()
            .bg(theme.surface.bg_panel)
            .child(TextView::markdown("whats-new-markdown-body", markdown.clone()).selectable(true))
            .into_any_element(),
        WhatsNewLoadStatus::Unavailable | WhatsNewLoadStatus::Idle => Alert::info(
            "whats-new-unavailable-alert",
            format!(
                "Could not fetch release notes for v{version}. Check your internet connection or open the release page directly on GitHub."
            ),
        )
        .title("Release Notes Unavailable")
        .size(AlertSize::Sm)
        .into_any_element(),
    };

    let mut action_bar = div()
        .flex()
        .items_center()
        .gap_2p5()
        .child(
            Button::new("whats-new-got-it", "Got it")
                .variant(ButtonVariant::Primary)
                .size(ButtonSize::Sm)
                .on_click(move |_, window, cx| on_dismiss(window, cx)),
        );

    if is_unavailable {
        action_bar = action_bar.child(
            Button::new("whats-new-retry", "Retry")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .on_click(move |_, window, cx| on_retry(window, cx)),
        );
    }

    action_bar = action_bar.child(
        Button::new("whats-new-view-github", "View on GitHub ↗")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .on_click(move |_, _, cx| {
                cx.open_url(&github_url);
            }),
    );

    div()
        .id("whats-new-scroll")
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .p_6()
        .child(
            div()
                .w_full()
                .max_w(px(860.0))
                .mx_auto()
                .flex()
                .flex_col()
                .gap_5()
                .child(
                    theme
                        .style_card(div())
                        .p_6()
                        .bg(theme.surface.bg_panel)
                        .flex()
                        .flex_col()
                        .gap_2p5()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2p5()
                                        .child(render_icon(
                                            Icon::Sparkles,
                                            px(22.0),
                                            theme.accent.accent,
                                        ))
                                        .child(
                                            apply_text_step(div(), theme.typography.size_xl)
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text.primary)
                                                .child(heading),
                                        ),
                                )
                                .child(
                                    Badge::new(version_badge)
                                        .tone(StatusTone::Neutral)
                                        .size(BadgeSize::Sm),
                                ),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_sm)
                                .text_color(theme.text.secondary)
                                .child(subtitle),
                        ),
                )
                .child(body_block)
                .child(action_bar),
        )
        .into_any_element()
}

#[cfg(test)]
#[path = "../tests/whats_new.rs"]
mod tests;
