use std::cmp::Ordering;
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
use gpui::{
    AnyElement, App, ClickEvent, ElementId, Entity, FontWeight, MouseDownEvent, SharedString,
    Window, div, prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::helm::{HelmReleaseDetail, HelmReleaseSummary, HelmRevisionInfo};

use crate::components::data_table::{
    DataTableCallbacks, DataTableEnhancementCallbacks, SortState, TableColumn,
    TableFilterChipGroup, TableFilterChipOption, render_enhanced_data_table, sort_rows_stable,
};
use crate::components::status_badge::{StatusBadgeVariant, render_status_badge_from_str};
use crate::components::yaml_viewer::{YamlLoadStatus, YamlViewerProps, render_yaml_viewer};
use crate::components::{
    ContextMenuEntry, ContextMenuItem, HelmDetailLoadStatus, HelmValuesMode,
};
use crate::icons::render_icon;
use crate::state::{HelmReleasesLoadStatus, HelmReleasesState};
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::{
    ActionCallback, parse_age_seconds, render_action_button, render_drawer_key_values,
    render_drawer_section, render_resource_error_banner, render_resource_error_state,
    render_resource_table_layout, render_resource_view_header, render_truncated_cell,
    table_numeric_font,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelmReleasesPresentationMode {
    Table,
    ForbiddenCard,
    ErrorCard,
}

pub fn helm_release_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("name", "Name")
            .flex_width(1.6, px(160.0))
            .monospace(true)
            .locked(true),
        TableColumn::new("namespace", "Namespace").flex_width(1.0, px(110.0)),
        TableColumn::new("chart", "Chart")
            .flex_width(1.5, px(150.0))
            .monospace(true),
        TableColumn::new("app_version", "App Version")
            .fixed_width(px(108.0))
            .monospace(true),
        TableColumn::new("revision", "Rev")
            .fixed_width(px(64.0))
            .right_numeric(),
        TableColumn::new("status", "Status").fixed_width(px(120.0)),
        TableColumn::new("updated", "Updated")
            .fixed_width(px(82.0))
            .right_numeric(),
    ]
}

pub fn helm_release_filter_groups() -> Vec<TableFilterChipGroup> {
    vec![TableFilterChipGroup {
        key: "status",
        default_value: "all",
        options: vec![
            TableFilterChipOption {
                value: "all",
                label: "All",
            },
            TableFilterChipOption {
                value: "deployed",
                label: "Deployed",
            },
            TableFilterChipOption {
                value: "failed",
                label: "Failed",
            },
            TableFilterChipOption {
                value: "pending",
                label: "Pending",
            },
        ],
    }]
}

pub fn helm_release_row_key(release: &HelmReleaseSummary) -> String {
    format!("{}/{}", release.namespace, release.name)
}

pub fn helm_release_matches_status_chip(status: &str, chip: &str) -> bool {
    let normalized_chip = chip.trim().to_ascii_lowercase();
    if normalized_chip.is_empty() || normalized_chip == "all" {
        return true;
    }
    let normalized_status = status.trim().to_ascii_lowercase();
    match normalized_chip.as_str() {
        "deployed" => normalized_status == "deployed",
        "failed" => normalized_status == "failed",
        "pending" => normalized_status.starts_with("pending") || normalized_status == "uninstalling",
        other => normalized_status == other,
    }
}

pub fn helm_release_matches_search(release: &HelmReleaseSummary, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    release.name.to_ascii_lowercase().contains(&q)
        || release.namespace.to_ascii_lowercase().contains(&q)
        || release.chart_display().to_ascii_lowercase().contains(&q)
        || release.app_version.to_ascii_lowercase().contains(&q)
        || release.status.to_ascii_lowercase().contains(&q)
        || release.description.to_ascii_lowercase().contains(&q)
}

pub fn compare_helm_releases_by_col(
    a: &HelmReleaseSummary,
    b: &HelmReleaseSummary,
    col_id: &str,
) -> Ordering {
    let tie_break = || {
        a.namespace
            .to_ascii_lowercase()
            .cmp(&b.namespace.to_ascii_lowercase())
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
    };

    match col_id {
        "name" => a
            .name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(tie_break),
        "namespace" => tie_break(),
        "chart" => a
            .chart_display()
            .to_ascii_lowercase()
            .cmp(&b.chart_display().to_ascii_lowercase())
            .then_with(tie_break),
        "app_version" => a
            .app_version
            .to_ascii_lowercase()
            .cmp(&b.app_version.to_ascii_lowercase())
            .then_with(tie_break),
        "revision" => a.revision.cmp(&b.revision).then_with(tie_break),
        "status" => a
            .status
            .to_ascii_lowercase()
            .cmp(&b.status.to_ascii_lowercase())
            .then_with(tie_break),
        "updated" => parse_age_seconds(&a.updated_age)
            .cmp(&parse_age_seconds(&b.updated_age))
            .then_with(tie_break),
        _ => tie_break(),
    }
}

pub fn filter_and_sort_helm_releases<'a>(
    releases: &'a [HelmReleaseSummary],
    selected_namespaces: &[String],
    search: &str,
    status_chip: Option<&str>,
    sort: Option<&SortState>,
) -> Vec<&'a HelmReleaseSummary> {
    let chip = status_chip.unwrap_or("all");
    let mut rows: Vec<&'a HelmReleaseSummary> = releases
        .iter()
        .filter(|rel| {
            if !selected_namespaces.is_empty()
                && !selected_namespaces.iter().any(|ns| ns == &rel.namespace)
            {
                return false;
            }
            if !helm_release_matches_status_chip(&rel.status, chip) {
                return false;
            }
            helm_release_matches_search(rel, search)
        })
        .collect();

    if sort.is_some() {
        sort_rows_stable(&mut rows, sort, |a, b, col_id| {
            compare_helm_releases_by_col(a, b, col_id)
        });
    } else {
        rows.sort_by(|a, b| compare_helm_releases_by_col(a, b, "namespace"));
    }
    rows
}

pub fn helm_releases_presentation_mode(state: &HelmReleasesState) -> HelmReleasesPresentationMode {
    match state.status {
        HelmReleasesLoadStatus::Forbidden => HelmReleasesPresentationMode::ForbiddenCard,
        HelmReleasesLoadStatus::Error if state.releases.is_empty() => {
            HelmReleasesPresentationMode::ErrorCard
        }
        _ => HelmReleasesPresentationMode::Table,
    }
}

pub fn helm_releases_empty_message(state: &HelmReleasesState) -> &'static str {
    if state.releases.is_empty() {
        "No Helm v3 releases were found in this cluster (or selected namespace)."
    } else {
        "No Helm releases match the current filter."
    }
}

pub type HelmRowClickCallback = Rc<dyn Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App)>;
pub type HelmRowContextMenuCallback =
    Rc<dyn Fn(SharedString, &MouseDownEvent, &mut Window, &mut App)>;
pub type HelmSortCallback = Rc<dyn Fn(SharedString, &ClickEvent, &mut Window, &mut App)>;
pub type HelmValuesModeCallback = Rc<dyn Fn(HelmValuesMode, &mut Window, &mut App)>;
pub type HelmRevisionSelectCallback = Rc<dyn Fn(i64, &mut Window, &mut App)>;

pub struct HelmReleasesViewCallbacks {
    pub on_refresh: ActionCallback,
    pub on_row_click: HelmRowClickCallback,
    pub on_row_context_menu: HelmRowContextMenuCallback,
    pub on_sort: HelmSortCallback,
}

pub fn build_helm_release_context_menu_entries(
    on_copy_name: impl 'static + Fn(&mut Window, &mut App),
    on_filter_namespace: impl 'static + Fn(&mut Window, &mut App),
    on_view_details: impl 'static + Fn(&mut Window, &mut App),
    on_view_values: impl 'static + Fn(&mut Window, &mut App),
    on_view_manifests: impl 'static + Fn(&mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
) -> Vec<ContextMenuEntry> {
    vec![
        ContextMenuEntry::Item(
            ContextMenuItem::new("copy-name", "Copy Name")
                .icon(Icon::Copy)
                .on_select(on_copy_name),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("filter-namespace", "Filter by Namespace")
                .icon(Icon::Filter)
                .on_select(on_filter_namespace),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("view-details", "View Details")
                .icon(Icon::PanelRightOpen)
                .on_select(on_view_details),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("view-values", "View Values")
                .icon(Icon::SlidersHorizontal)
                .on_select(on_view_values),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("view-manifests", "View Manifests")
                .icon(Icon::FileCode)
                .on_select(on_view_manifests),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("refresh", "Refresh")
                .icon(Icon::RefreshCw)
                .on_select(on_refresh),
        ),
    ]
}

pub fn render_helm_releases_view(
    state: &HelmReleasesState,
    selected_namespaces: &[String],
    namespace_control: Option<AnyElement>,
    theme: &OrbitTheme,
    callbacks: HelmReleasesViewCallbacks,
    enhancements: Option<DataTableEnhancementCallbacks>,
) -> AnyElement {
    let is_loading = matches!(state.status, HelmReleasesLoadStatus::Loading);
    let columns = helm_release_columns();
    let mode = helm_releases_presentation_mode(state);

    let active_status_chip = state
        .table
        .filters
        .extra_filters
        .get("status")
        .map(String::as_str);
    let filtered: Vec<HelmReleaseSummary> = filter_and_sort_helm_releases(
        &state.releases,
        selected_namespaces,
        &state.table.filters.search_query,
        active_status_chip,
        state.table.sort.as_ref(),
    )
    .into_iter()
    .cloned()
    .collect();
    let visible_count = filtered.len();
    let count_label = if visible_count == 1 {
        "1 release".to_string()
    } else {
        format!("{visible_count} releases")
    };

    let refresh_btn = render_action_button(
        "helm-releases-refresh-btn",
        Icon::RefreshCw,
        "Refresh",
        is_loading,
        theme,
        callbacks.on_refresh.clone(),
    );

    let header = render_resource_view_header(
        count_label,
        namespace_control,
        Some(refresh_btn),
        theme,
    );

    let error_banner = if mode == HelmReleasesPresentationMode::Table {
        state.error_message.as_ref().map(|msg| {
            render_resource_error_banner(
                "helm-releases-error-retry",
                msg.clone(),
                is_loading,
                theme,
                callbacks.on_refresh.clone(),
            )
        })
    } else {
        None
    };

    let body = match mode {
        HelmReleasesPresentationMode::ForbiddenCard => div()
            .w_full()
            .p_6()
            .child(
                Empty::new()
                    .header(
                        EmptyHeader::new()
                            .media(
                                EmptyMedia::new()
                                    .with_variant(EmptyMediaVariant::Icon)
                                    .child(render_icon(
                                        Icon::ShieldAlert,
                                        px(20.0),
                                        theme.semantic.warning.solid,
                                    )),
                            )
                            .title(EmptyTitle::new().child("Helm Release Access Restricted"))
                            .description(EmptyDescription::new().child(
                                "Your RBAC role does not allow listing Secrets in this scope. Select a specific namespace above or request secret-read access (`secrets` list/get).",
                            )),
                    )
                    .content(EmptyContent::new().child(render_action_button(
                        "helm-releases-forbidden-retry",
                        Icon::RotateCcw,
                        "Retry",
                        is_loading,
                        theme,
                        callbacks.on_refresh.clone(),
                    ))),
            )
            .into_any_element(),
        HelmReleasesPresentationMode::ErrorCard => render_resource_error_state(
            "helm-releases-error-state-retry",
            "Failed to Load Helm Releases",
            state
                .error_message
                .clone()
                .unwrap_or_else(|| "Unable to query Helm releases from this cluster.".to_string()),
            is_loading,
            theme,
            callbacks.on_refresh.clone(),
        ),
        HelmReleasesPresentationMode::Table => {
            let mut table_state = state.table.clone();
            table_state.data_revision = state.data_revision;
            table_state.loading = is_loading && state.releases.is_empty();
            table_state.refreshing = is_loading && !state.releases.is_empty();
            table_state.empty_message = SharedString::from(helm_releases_empty_message(state));

            let filter_groups = helm_release_filter_groups();
            let key_rows = filtered.clone();
            let cell_rows = filtered;
            let on_sort = callbacks.on_sort;
            let on_row_click = callbacks.on_row_click;
            let on_row_context_menu = callbacks.on_row_context_menu;

            let has_table_filters = !state.table.filters.search_query.trim().is_empty()
                || active_status_chip.is_some_and(|c| c != "all");
            let empty_action = crate::views::build_empty_state_action(
                has_table_filters,
                enhancements
                    .as_ref()
                    .map(|e| e.toolbar.on_clear_filters.clone()),
                callbacks.on_refresh,
            );

            let table_callbacks = DataTableCallbacks::new(
                move |idx| {
                    key_rows
                        .get(idx)
                        .map(helm_release_row_key)
                        .unwrap_or_default()
                },
                move |idx, col, col_theme| {
                    let Some(rel) = cell_rows.get(idx) else {
                        return div().into_any_element();
                    };
                    match col.id.as_ref() {
                        "name" => render_truncated_cell(
                            ElementId::NamedInteger(SharedString::from("helm-name"), idx as u64),
                            rel.name.clone(),
                            Some(SharedString::from(rel.name.clone())),
                            col_theme.text.primary,
                            FontWeight::MEDIUM,
                            true,
                            col_theme,
                        ),
                        "namespace" => render_truncated_cell(
                            ElementId::NamedInteger(SharedString::from("helm-ns"), idx as u64),
                            rel.namespace.clone(),
                            None,
                            col_theme.text.secondary,
                            FontWeight::NORMAL,
                            false,
                            col_theme,
                        ),
                        "chart" => {
                            let chart = rel.chart_display();
                            render_truncated_cell(
                                ElementId::NamedInteger(
                                    SharedString::from("helm-chart"),
                                    idx as u64,
                                ),
                                chart.clone(),
                                Some(SharedString::from(chart)),
                                col_theme.text.secondary,
                                FontWeight::NORMAL,
                                true,
                                col_theme,
                            )
                        }
                        "app_version" => {
                            let app_ver = if rel.app_version.is_empty() {
                                "-".to_string()
                            } else {
                                rel.app_version.clone()
                            };
                            render_truncated_cell(
                                ElementId::NamedInteger(
                                    SharedString::from("helm-appver"),
                                    idx as u64,
                                ),
                                app_ver,
                                None,
                                col_theme.text.muted,
                                FontWeight::NORMAL,
                                true,
                                col_theme,
                            )
                        }
                        "revision" => apply_text_step(div(), col_theme.typography.size_xs)
                            .w_full()
                            .flex()
                            .justify_end()
                            .font(table_numeric_font(col_theme))
                            .text_color(col_theme.text.primary)
                            .child(rel.revision.to_string())
                            .into_any_element(),
                        "status" => render_status_badge_from_str(
                            &rel.status,
                            StatusBadgeVariant::Inline,
                            col_theme,
                        ),
                        _ => apply_text_step(div(), col_theme.typography.size_xs)
                            .w_full()
                            .flex()
                            .justify_end()
                            .font(table_numeric_font(col_theme))
                            .text_color(col_theme.text.muted)
                            .child(rel.updated_age.clone())
                            .into_any_element(),
                    }
                },
            )
            .on_sort(move |col, ev, w, cx| on_sort(col, ev, w, cx))
            .on_row_click(move |idx, key, ev, w, cx| on_row_click(idx, key, ev, w, cx))
            .on_row_context_menu(move |_idx, key, ev, w, cx| {
                on_row_context_menu(key, ev, w, cx);
            })
            .on_empty_action(empty_action);

            render_enhanced_data_table(
                "helm-releases-table",
                "Filter helm releases...",
                &filter_groups,
                &columns,
                visible_count,
                &table_state,
                theme,
                table_callbacks,
                enhancements,
            )
        }
    };

    render_resource_table_layout(header, None, error_banner, body)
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
    status: HelmDetailLoadStatus,
    detail: Option<&HelmReleaseDetail>,
    error: Option<&str>,
    on_retry: ActionCallback,
    on_return_latest: ActionCallback,
    theme: &OrbitTheme,
) -> AnyElement {
    if let Some(el) = render_helm_drawer_loading_or_error(status, error, on_retry, theme) {
        return el;
    }
    let Some(detail) = detail else {
        return div().into_any_element();
    };

    let banner = render_helm_drawer_revision_banner(detail, on_return_latest, theme);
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
                el.child(
                    Clipboard::new("helm-notes-copy")
                        .value(SharedString::from(detail.notes.clone())),
                )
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

#[allow(clippy::too_many_arguments)]
pub fn render_helm_drawer_values(
    status: HelmDetailLoadStatus,
    detail: Option<&HelmReleaseDetail>,
    error: Option<&str>,
    values_mode: HelmValuesMode,
    editor: Option<&Entity<EditorState>>,
    on_mode_change: HelmValuesModeCallback,
    on_retry: ActionCallback,
    on_return_latest: ActionCallback,
    theme: &OrbitTheme,
) -> AnyElement {
    if let Some(el) = render_helm_drawer_loading_or_error(status, error, on_retry.clone(), theme) {
        return el;
    }
    let Some(detail) = detail else {
        return div().into_any_element();
    };

    let banner = render_helm_drawer_revision_banner(detail, on_return_latest, theme);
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
                on_copied: None,
                on_retry: Some(on_retry),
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

#[allow(clippy::too_many_arguments)]
pub fn render_helm_drawer_manifests(
    status: HelmDetailLoadStatus,
    detail: Option<&HelmReleaseDetail>,
    error: Option<&str>,
    editor: Option<&Entity<EditorState>>,
    on_retry: ActionCallback,
    on_return_latest: ActionCallback,
    theme: &OrbitTheme,
) -> AnyElement {
    if let Some(el) = render_helm_drawer_loading_or_error(status, error, on_retry.clone(), theme) {
        return el;
    }
    let Some(detail) = detail else {
        return div().into_any_element();
    };

    let banner = render_helm_drawer_revision_banner(detail, on_return_latest, theme);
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
                on_copied: None,
                on_retry: Some(on_retry),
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

#[cfg(test)]
mod tests {
    use orbit_core::helm::HelmStorageDriver;

    use super::*;
    use crate::components::data_table::SortDirection;

    fn sample_release(
        name: &str,
        namespace: &str,
        revision: i64,
        status: &str,
        updated_age: &str,
    ) -> HelmReleaseSummary {
        HelmReleaseSummary {
            name: name.to_string(),
            namespace: namespace.to_string(),
            chart_name: format!("{name}-chart"),
            chart_version: "1.0.0".to_string(),
            app_version: "2.3.4".to_string(),
            revision,
            total_revisions: revision as usize,
            status: status.to_string(),
            updated_at: None,
            updated_age: updated_age.to_string(),
            description: "Upgrade complete".to_string(),
            driver: HelmStorageDriver::Secret,
        }
    }

    #[test]
    fn helm_release_columns_define_expected_seven_columns() {
        let cols = helm_release_columns();
        let ids: Vec<&str> = cols.iter().map(|c| c.id.as_ref()).collect();
        assert_eq!(
            ids,
            vec![
                "name",
                "namespace",
                "chart",
                "app_version",
                "revision",
                "status",
                "updated"
            ]
        );
    }

    #[test]
    fn filter_and_sort_helm_releases_sorts_by_revision_and_filters_by_chip_and_namespace() {
        let releases = vec![
            sample_release("ingress-nginx", "ingress", 5, "deployed", "2h"),
            sample_release("payments-api", "prod", 3, "failed", "14m"),
            sample_release("redis-cache", "cache", 1, "pending-upgrade", "40s"),
        ];

        let pending = filter_and_sort_helm_releases(&releases, &[], "", Some("pending"), None);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].name, "redis-cache");

        let by_rev_desc = filter_and_sort_helm_releases(
            &releases,
            &[],
            "",
            Some("all"),
            Some(&SortState {
                column_id: "revision".to_string(),
                direction: SortDirection::Desc,
            }),
        );
        assert_eq!(by_rev_desc[0].revision, 5);
        assert_eq!(by_rev_desc[2].revision, 1);

        let ns_filtered =
            filter_and_sort_helm_releases(&releases, &["prod".to_string()], "", None, None);
        assert_eq!(ns_filtered.len(), 1);
        assert_eq!(ns_filtered[0].name, "payments-api");
    }

    #[test]
    fn helm_releases_presentation_mode_handles_forbidden_error_and_table() {
        let mut state = HelmReleasesState::new();
        assert_eq!(
            helm_releases_presentation_mode(&state),
            HelmReleasesPresentationMode::Table
        );
        state.status = HelmReleasesLoadStatus::Forbidden;
        assert_eq!(
            helm_releases_presentation_mode(&state),
            HelmReleasesPresentationMode::ForbiddenCard
        );
        state.status = HelmReleasesLoadStatus::Error;
        assert_eq!(
            helm_releases_presentation_mode(&state),
            HelmReleasesPresentationMode::ErrorCard
        );
    }

    #[test]
    fn helm_release_matches_search_matches_name_namespace_chart_app_version_and_status() {
        let rel = sample_release("ingress-nginx", "ingress", 5, "deployed", "2h");
        assert!(helm_release_matches_search(&rel, "ingress"));
        assert!(helm_release_matches_search(&rel, "1.0.0"));
        assert!(helm_release_matches_search(&rel, "2.3.4"));
        assert!(helm_release_matches_search(&rel, "deployed"));
        assert!(!helm_release_matches_search(&rel, "nonexistent"));
    }
}
