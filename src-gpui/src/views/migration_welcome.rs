use gpui::component::{
    Sizable as _,
    alert::Alert,
    button::{Button, ButtonVariants as _},
};
use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, MouseButton, SharedString,
    StatefulInteractiveElement, Window, div, prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::migration::MigrationMarker;

use crate::icons::render_icon;
use crate::state::DisconnectedWelcomeTab;
use crate::theme::{OrbitTheme, apply_text_step};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationWelcomeSummary {
    pub heading: String,
    pub subtitle: String,
    pub has_warnings: bool,
    pub status_summary: String,
    pub detail_bullets: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn build_migration_welcome_summary(marker: &MigrationMarker) -> MigrationWelcomeSummary {
    let has_warnings = !marker.warnings.is_empty();
    let migrated_count = marker.migrated_keys.len();
    let kubeconfig_count = marker.reconciled_kubeconfigs;

    let status_summary = if has_warnings {
        let suffix = if marker.warnings.len() == 1 { "" } else { "s" };
        format!(
            "Migration completed with {} warning{suffix}. Your existing configuration was preserved where possible.",
            marker.warnings.len()
        )
    } else if migrated_count > 0 || kubeconfig_count > 0 {
        let mut parts = Vec::new();
        if migrated_count > 0 {
            let suffix = if migrated_count == 1 { "" } else { "s" };
            parts.push(format!("{migrated_count} setting group{suffix}"));
        }
        if kubeconfig_count > 0 {
            let suffix = if kubeconfig_count == 1 { "" } else { "s" };
            parts.push(format!("{kubeconfig_count} custom kubeconfig{suffix}"));
        }
        format!(
            "Successfully migrated {} from legacy Orbit into native ~/.orbit/config.json.",
            parts.join(" and ")
        )
    } else {
        "Detected your previous Orbit installation. Your native ~/.orbit/config.json is up to date."
            .to_string()
    };

    let mut detail_bullets = vec![
        "Native Rust + GPUI desktop engine — faster startup, lower memory usage, and crisp native rendering.".to_string(),
        "Settings, theme preferences, keyboard shortcuts, and cluster contexts are now stored in ~/.orbit/config.json.".to_string(),
        "Your legacy Orbit data files were left untouched on disk so you can safely roll back at any time.".to_string(),
    ];
    if migrated_count > 0 {
        detail_bullets.push(format!(
            "Migrated keys: {}.",
            marker.migrated_keys.join(", ")
        ));
    }

    MigrationWelcomeSummary {
        heading: "Welcome to Native Orbit 1.0.0".to_string(),
        subtitle: "Orbit has been rebuilt as a native Rust desktop application with your existing workspace settings carried forward.".to_string(),
        has_warnings,
        status_summary,
        detail_bullets,
        warnings: marker.warnings.clone(),
    }
}

pub fn render_migration_welcome_view(
    marker: &MigrationMarker,
    theme: &OrbitTheme,
    on_get_started: impl Fn(&mut Window, &mut App) + 'static,
    on_open_settings: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let summary = build_migration_welcome_summary(marker);

    let status_block = if summary.has_warnings {
        let warning_body = if summary.warnings.len() == 1 {
            format!("{} {}", summary.status_summary, summary.warnings[0])
        } else {
            format!(
                "{}\n• {}",
                summary.status_summary,
                summary.warnings.join("\n• ")
            )
        };
        Alert::warning("migration-welcome-warning-alert", warning_body)
            .title("Migration Completed with Warnings")
            .small()
            .into_any_element()
    } else {
        Alert::success("migration-welcome-success-alert", summary.status_summary)
            .title("Migration Complete")
            .small()
            .into_any_element()
    };

    div()
        .id("migration-welcome-scroll")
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
                                .gap_2p5()
                                .child(render_icon(Icon::Sparkles, px(22.0), theme.accent.accent))
                                .child(
                                    apply_text_step(div(), theme.typography.size_xl)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text.primary)
                                        .child(summary.heading),
                                ),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_sm)
                                .text_color(theme.text.secondary)
                                .child(summary.subtitle),
                        ),
                )
                .child(status_block)
                .child(
                    theme
                        .style_card(div())
                        .p_5()
                        .bg(theme.surface.bg_panel)
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            apply_text_step(div(), theme.typography.size_sm)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text.primary)
                                .child("What Changed in 1.0.0"),
                        )
                        .children(summary.detail_bullets.into_iter().map(|bullet| {
                            div()
                                .flex()
                                .items_start()
                                .gap_2()
                                .child(
                                    div()
                                        .pt(px(2.0))
                                        .flex_shrink_0()
                                        .child(render_icon(
                                            Icon::CheckCircle2,
                                            px(14.0),
                                            theme.semantic.success.solid,
                                        )),
                                )
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_color(theme.text.secondary)
                                        .child(bullet),
                                )
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .child(
                            Button::new("migration-welcome-get-started")
                                .primary()
                                .small()
                                .label("Get Started")
                                .on_click(move |_, window, cx| on_get_started(window, cx)),
                        )
                        .child(
                            Button::new("migration-welcome-open-settings")
                                .outline()
                                .small()
                                .label("Open Settings")
                                .on_click(move |_, window, cx| on_open_settings(window, cx)),
                        ),
                ),
        )
        .into_any_element()
}

pub fn render_disconnected_welcome_tab_bar(
    active_tab: DisconnectedWelcomeTab,
    theme: &OrbitTheme,
    on_select_tab: impl Fn(DisconnectedWelcomeTab, &mut Window, &mut App) + Clone + 'static,
    on_close_welcome: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let welcome_active = active_tab == DisconnectedWelcomeTab::MigrationWelcome;
    let clusters_active = active_tab == DisconnectedWelcomeTab::Clusters;

    let select_welcome = on_select_tab.clone();
    let select_clusters = on_select_tab;

    div()
        .w_full()
        .h(px(36.0))
        .px_3()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap_1()
        .bg(theme.surface.bg_sidebar)
        .border_b_1()
        .border_color(theme.border.default)
        .child(
            div()
                .id("disconnected-tab-migration-welcome")
                .h_full()
                .px_3()
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .when(welcome_active, |el| {
                    el.bg(theme.surface.bg_panel)
                        .border_b_2()
                        .border_color(theme.accent.accent)
                })
                .when(!welcome_active, |el| {
                    el.hover(|s| s.bg(theme.surface.bg_hover))
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    select_welcome(DisconnectedWelcomeTab::MigrationWelcome, window, cx);
                })
                .child(render_icon(
                    Icon::Sparkles,
                    px(13.0),
                    if welcome_active {
                        theme.accent.accent
                    } else {
                        theme.text.muted
                    },
                ))
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(if welcome_active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if welcome_active {
                            theme.text.primary
                        } else {
                            theme.text.secondary
                        })
                        .child(SharedString::from("What's New in 1.0.0")),
                )
                .child(
                    div()
                        .id("disconnected-tab-migration-welcome-close")
                        .p(px(2.0))
                        .rounded(theme.style.radius_control)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.surface.bg_hover))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            on_close_welcome(window, cx);
                        })
                        .child(render_icon(Icon::X, px(12.0), theme.text.muted)),
                ),
        )
        .child(
            div()
                .id("disconnected-tab-clusters")
                .h_full()
                .px_3()
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .when(clusters_active, |el| {
                    el.bg(theme.surface.bg_panel)
                        .border_b_2()
                        .border_color(theme.accent.accent)
                })
                .when(!clusters_active, |el| {
                    el.hover(|s| s.bg(theme.surface.bg_hover))
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    select_clusters(DisconnectedWelcomeTab::Clusters, window, cx);
                })
                .child(render_icon(
                    Icon::Server,
                    px(13.0),
                    if clusters_active {
                        theme.accent.accent
                    } else {
                        theme.text.muted
                    },
                ))
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(if clusters_active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if clusters_active {
                            theme.text.primary
                        } else {
                            theme.text.secondary
                        })
                        .child(SharedString::from("Clusters")),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
#[path = "../tests/migration_welcome.rs"]
mod tests;
