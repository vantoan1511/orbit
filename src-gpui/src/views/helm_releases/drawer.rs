use std::rc::Rc;

use gpui::component::{
    Disableable as _, Sizable as _,
    button::Button,
    clipboard::Clipboard,
    empty::{
        Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant,
        EmptyTitle,
    },
    input::EditorState,
    spinner::Spinner,
    tab::{Tab, TabBar},
    tag::Tag,
};
use gpui::{AnyElement, App, Entity, FontWeight, SharedString, Window, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_core::helm::{HelmReleaseDetail, HelmRevisionInfo};

use crate::components::status_badge::{StatusBadgeVariant, render_status_badge_from_str};
use crate::components::yaml_viewer::{YamlLoadStatus, YamlViewerProps, render_yaml_viewer};
use crate::components::{HelmDetailLoadStatus, HelmValuesMode};
use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::{
    ActionCallback, render_action_button, render_drawer_key_values, render_drawer_section,
    render_resource_error_state, table_numeric_font,
};

pub type HelmValuesModeCallback = Rc<dyn Fn(HelmValuesMode, &mut Window, &mut App)>;
pub type HelmRevisionSelectCallback = Rc<dyn Fn(i64, &mut Window, &mut App)>;
pub type HelmCopiedCallback = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

pub struct HelmDrawerCommonProps<'a> {
    pub status: HelmDetailLoadStatus,
    pub detail: Option<&'a HelmReleaseDetail>,
    pub error: Option<&'a str>,
    pub on_retry: ActionCallback,
    pub on_return_latest: ActionCallback,
}

pub fn render_helm_drawer_revision_banner(
    detail: &HelmReleaseDetail,
    on_return_latest: ActionCallback,
    theme: &OrbitTheme,
) -> Option<AnyElement> {
    if detail.revision == detail.latest_revision {
        return None;
    }

    Some(
        div()
            .w_full()
            .px_3()
            .py_2()
            .rounded(theme.style.radius_control)
            .border_1()
            .border_color(theme.semantic.warning.solid)
            .bg(theme.semantic.warning.soft)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text.primary)
                    .child(format!(
                        "Viewing Revision #{} ({})",
                        detail.revision, detail.status
                    )),
            )
            .child(
                Button::new("helm-return-latest-btn")
                    .outline()
                    .xsmall()
                    .label("Return to latest")
                    .on_click(move |_, window, cx| on_return_latest(window, cx)),
            )
            .into_any_element(),
    )
}

fn render_helm_drawer_loading_or_error(
    status: HelmDetailLoadStatus,
    error: Option<&str>,
    on_retry: ActionCallback,
    theme: &OrbitTheme,
) -> Option<AnyElement> {
    match status {
        HelmDetailLoadStatus::Idle | HelmDetailLoadStatus::Loading => Some(
            div()
                .w_full()
                .p_6()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .child(Spinner::new().small())
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .text_color(theme.text.secondary)
                        .child("Loading Helm release details..."),
                )
                .into_any_element(),
        ),
        HelmDetailLoadStatus::Forbidden => Some(
            div()
                .w_full()
                .p_4()
                .child(
                    Empty::new()
                        .header(
                            EmptyHeader::new()
                                .media(
                                    EmptyMedia::new()
                                        .with_variant(EmptyMediaVariant::Icon)
                                        .child(render_icon(
                                            Icon::ShieldAlert,
                                            px(18.0),
                                            theme.semantic.warning.solid,
                                        )),
                                )
                                .title(EmptyTitle::new().child("Helm Release Access Restricted"))
                                .description(EmptyDescription::new().child(
                                    error
                                        .unwrap_or(
                                            "Your RBAC role does not allow reading Helm release Secrets in this namespace.",
                                        )
                                        .to_string(),
                                )),
                        )
                        .content(EmptyContent::new().child(render_action_button(
                            "helm-detail-forbidden-retry",
                            Icon::RotateCcw,
                            "Retry",
                            false,
                            theme,
                            on_retry,
                        ))),
                )
                .into_any_element(),
        ),
        HelmDetailLoadStatus::Error => Some(render_resource_error_state(
            "helm-detail-error-retry",
            "Failed to Load Helm Release",
            error.unwrap_or("Unable to load Helm release details."),
            false,
            theme,
            on_retry,
        )),
        HelmDetailLoadStatus::Loaded => None,
    }
}

pub fn render_helm_drawer_overview(
    props: HelmDrawerCommonProps<'_>,
    on_copied: Option<HelmCopiedCallback>,
    theme: &OrbitTheme,
) -> AnyElement {
    if let Some(el) =
        render_helm_drawer_loading_or_error(props.status, props.error, props.on_retry, theme)
    {
        return el;
    }
    let Some(detail) = props.detail else {
        return div().into_any_element();
    };

    let banner = render_helm_drawer_revision_banner(detail, props.on_return_latest, theme);
    let summary_rows = vec![
        ("Release Name", detail.name.clone(), true),
        ("Namespace", detail.namespace.clone(), false),
        ("Chart", detail.chart_display(), true),
        (
            "App Version",
            if detail.app_version.is_empty() {
                "-".to_string()
            } else {
                detail.app_version.clone()
            },
            true,
        ),
        (
            "Revision",
            format!("{} (driver: {})", detail.revision, detail.driver.as_str()),
            true,
        ),
        ("Status", detail.status.clone(), false),
        (
            "First Deployed",
            detail
                .first_deployed
                .clone()
                .unwrap_or_else(|| "-".to_string()),
            true,
        ),
        (
            "Last Updated",
            detail
                .last_deployed
                .clone()
                .unwrap_or_else(|| "-".to_string()),
            true,
        ),
        (
            "Description",
            if detail.description.is_empty() {
                "-".to_string()
            } else {
                detail.description.clone()
            },
            false,
        ),
    ];

    let notes_section = {
        let trimmed_notes = detail.notes.trim();
        let header_row = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .child(
                apply_text_step(div(), theme.typography.size_3xs)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text.muted)
                    .child("RELEASE NOTES"),
            )
            .when(!trimmed_notes.is_empty(), |el| {
                let mut cb =
                    Clipboard::new("helm-notes-copy").value(SharedString::from(detail.notes.clone()));
                if let Some(handler) = on_copied {
                    cb = cb.on_copied(move |value, window, cx| handler(value, window, cx));
                }
                el.child(cb)
            });

        let body = if trimmed_notes.is_empty() {
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No release notes were provided by this chart.")
                .into_any_element()
        } else {
            div()
                .w_full()
                .p_3()
                .rounded(theme.style.radius_control)
                .border_1()
                .border_color(theme.border.default)
                .bg(theme.surface.control_bg)
                .font(theme.typography.mono_font(FontWeight::NORMAL))
                .text_xs()
                .text_color(theme.text.primary)
                .child(detail.notes.clone())
                .into_any_element()
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(header_row)
            .child(body)
    };

    div()
        .id("helm-drawer-overview-scroll")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_4()
        .when_some(banner, |el, b| el.child(b))
        .child(render_drawer_section(
            "SUMMARY",
            render_drawer_key_values(summary_rows, theme),
            theme,
        ))
        .child(notes_section)
        .into_any_element()
}

pub fn render_helm_drawer_values(
    props: HelmDrawerCommonProps<'_>,
    values_mode: HelmValuesMode,
    editor: Option<&Entity<EditorState>>,
    on_mode_change: HelmValuesModeCallback,
    on_copied: Option<HelmCopiedCallback>,
    theme: &OrbitTheme,
) -> AnyElement {
    if let Some(el) = render_helm_drawer_loading_or_error(
        props.status,
        props.error,
        props.on_retry.clone(),
        theme,
    ) {
        return el;
    }
    let Some(detail) = props.detail else {
        return div().into_any_element();
    };

    let banner = render_helm_drawer_revision_banner(detail, props.on_return_latest, theme);
    let selected_idx = match values_mode {
        HelmValuesMode::UserSupplied => 0,
        HelmValuesMode::Computed => 1,
    };
    let active_yaml = match values_mode {
        HelmValuesMode::UserSupplied => detail.user_values_yaml.as_str(),
        HelmValuesMode::Computed => detail.computed_values_yaml.as_str(),
    };

    let mode_bar = div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            TabBar::new("helm-values-mode-tabs")
                .segmented()
                .small()
                .selected_index(selected_idx)
                .on_click(move |index, window, cx| {
                    let next = if *index == 0 {
                        HelmValuesMode::UserSupplied
                    } else {
                        HelmValuesMode::Computed
                    };
                    on_mode_change(next, window, cx);
                })
                .child(Tab::new().label("User-Supplied"))
                .child(Tab::new().label("Computed")),
        );

    let body = if active_yaml.trim().is_empty() {
        div()
            .flex_1()
            .min_h(px(0.0))
            .p_6()
            .child(
                Empty::new().header(
                    EmptyHeader::new()
                        .title(EmptyTitle::new().child(match values_mode {
                            HelmValuesMode::UserSupplied => "No User-Supplied Values",
                            HelmValuesMode::Computed => "No Computed Values",
                        }))
                        .description(EmptyDescription::new().child(match values_mode {
                            HelmValuesMode::UserSupplied => {
                                "This release was installed with chart defaults only (no custom overrides)."
                            }
                            HelmValuesMode::Computed => {
                                "This chart revision has no default or user-supplied values."
                            }
                        })),
                ),
            )
            .into_any_element()
    } else {
        let subtitle = match values_mode {
            HelmValuesMode::UserSupplied => {
                SharedString::from(format!("User-Supplied Values (Rev #{})", detail.revision))
            }
            HelmValuesMode::Computed => {
                SharedString::from(format!("Computed Values (Rev #{})", detail.revision))
            }
        };
        render_yaml_viewer(
            YamlViewerProps {
                status: YamlLoadStatus::Loaded,
                yaml_content: Some(active_yaml),
                editor_state: editor,
                error_message: None,
                subtitle,
                on_copied,
                on_retry: Some(props.on_retry),
            },
            theme,
        )
    };

    div()
        .flex_1()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .gap_3()
        .when_some(banner, |el, b| el.child(b))
        .child(mode_bar)
        .child(body)
        .into_any_element()
}

pub fn render_helm_drawer_manifests(
    props: HelmDrawerCommonProps<'_>,
    editor: Option<&Entity<EditorState>>,
    on_copied: Option<HelmCopiedCallback>,
    theme: &OrbitTheme,
) -> AnyElement {
    if let Some(el) = render_helm_drawer_loading_or_error(
        props.status,
        props.error,
        props.on_retry.clone(),
        theme,
    ) {
        return el;
    }
    let Some(detail) = props.detail else {
        return div().into_any_element();
    };

    let banner = render_helm_drawer_revision_banner(detail, props.on_return_latest, theme);
    let body = if detail.manifest.trim().is_empty() {
        div()
            .flex_1()
            .min_h(px(0.0))
            .p_6()
            .child(
                Empty::new().header(
                    EmptyHeader::new()
                        .title(EmptyTitle::new().child("No Rendered Manifests"))
                        .description(
                            EmptyDescription::new()
                                .child("This release revision does not contain rendered YAML manifests."),
                        ),
                ),
            )
            .into_any_element()
    } else {
        render_yaml_viewer(
            YamlViewerProps {
                status: YamlLoadStatus::Loaded,
                yaml_content: Some(detail.manifest.as_str()),
                editor_state: editor,
                error_message: None,
                subtitle: SharedString::from(format!(
                    "Rendered Manifests (Rev #{})",
                    detail.revision
                )),
                on_copied,
                on_retry: Some(props.on_retry),
            },
            theme,
        )
    };

    div()
        .flex_1()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .gap_3()
        .when_some(banner, |el, b| el.child(b))
        .child(body)
        .into_any_element()
}

pub fn render_helm_drawer_history(
    status: HelmDetailLoadStatus,
    detail: Option<&HelmReleaseDetail>,
    error: Option<&str>,
    on_select_revision: HelmRevisionSelectCallback,
    on_refresh: ActionCallback,
    theme: &OrbitTheme,
) -> AnyElement {
    if let Some(el) = render_helm_drawer_loading_or_error(status, error, on_refresh.clone(), theme)
    {
        return el;
    }
    let Some(detail) = detail else {
        return div().into_any_element();
    };

    let header_row = div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child(format!(
                    "Revisions ({}, newest first)",
                    detail.revisions.len()
                )),
        )
        .child(render_action_button(
            "helm-history-refresh-btn",
            Icon::RefreshCw,
            "Refresh",
            false,
            theme,
            on_refresh,
        ));

    let cards = detail
        .revisions
        .iter()
        .map(|rev| {
            render_revision_card(
                rev,
                rev.revision == detail.revision,
                on_select_revision.clone(),
                theme,
            )
        })
        .collect::<Vec<_>>();

    div()
        .flex_1()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .gap_3()
        .child(header_row)
        .child(
            div()
                .id("helm-drawer-history-scroll")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2()
                .children(cards),
        )
        .into_any_element()
}

fn render_revision_card(
    rev: &HelmRevisionInfo,
    is_viewing: bool,
    on_select_revision: HelmRevisionSelectCallback,
    theme: &OrbitTheme,
) -> AnyElement {
    let rev_num = rev.revision;
    let border_color = if is_viewing {
        theme.accent.accent
    } else {
        theme.border.default
    };

    div()
        .w_full()
        .p_3()
        .rounded(theme.style.radius_control)
        .border_1()
        .border_color(border_color)
        .bg(theme.surface.control_bg)
        .flex()
        .flex_col()
        .gap_1p5()
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .font(theme.typography.mono_font(FontWeight::SEMIBOLD))
                                .text_color(theme.text.primary)
                                .child(format!("Rev #{rev_num}")),
                        )
                        .when(rev.is_latest, |el| {
                            el.child(Tag::primary().small().child("Current"))
                        })
                        .when(is_viewing && !rev.is_latest, |el| {
                            el.child(Tag::secondary().small().child("Viewing"))
                        })
                        .child(render_status_badge_from_str(
                            &rev.status,
                            StatusBadgeVariant::Inline,
                            theme,
                        )),
                )
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font(table_numeric_font(theme))
                        .text_color(theme.text.muted)
                        .child(rev.updated_age.clone()),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .min_w(px(0.0))
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .font(theme.typography.mono_font(FontWeight::NORMAL))
                                .text_color(theme.text.secondary)
                                .truncate()
                                .child(if rev.app_version.is_empty() {
                                    rev.chart_display()
                                } else {
                                    format!("{} (app {})", rev.chart_display(), rev.app_version)
                                }),
                        )
                        .when(!rev.description.is_empty(), |el| {
                            el.child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .text_color(theme.text.muted)
                                    .truncate()
                                    .child(rev.description.clone()),
                            )
                        }),
                )
                .child(
                    Button::new(SharedString::from(format!("helm-inspect-rev-{rev_num}")))
                        .outline()
                        .xsmall()
                        .disabled(is_viewing)
                        .label(if is_viewing { "Viewing" } else { "Inspect" })
                        .on_click(move |_, window, cx| on_select_revision(rev_num, window, cx)),
                ),
        )
        .into_any_element()
}
