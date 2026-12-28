mod drawer;

pub use drawer::{
    HelmCopiedCallback, HelmDrawerCommonProps, HelmRevisionSelectCallback, HelmValuesModeCallback,
    render_helm_drawer_history, render_helm_drawer_manifests, render_helm_drawer_overview,
    render_helm_drawer_revision_banner, render_helm_drawer_values,
};

use std::cmp::Ordering;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use gpui::component::empty::{
    Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::helm::HelmReleaseSummary;

use crate::components::data_table::{
    DataTableCallbacks, DataTableEnhancementCallbacks, SortState, TableColumn,
    TableFilterChipGroup, TableFilterChipOption, render_enhanced_data_table, sort_rows_stable,
};
use crate::components::status_badge::{StatusBadgeVariant, render_status_badge_from_str};
use crate::components::{ContextMenuEntry, ContextMenuItem};
use crate::icons::render_icon;
use crate::state::{HelmReleasesLoadStatus, HelmReleasesState};
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::{
    ActionCallback, parse_age_seconds, render_action_button, render_resource_error_banner,
    render_resource_error_state, render_resource_table_layout, render_resource_view_header,
    render_truncated_cell, table_numeric_font,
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

pub fn cached_filtered_helm_releases(
    state: &HelmReleasesState,
    selected_namespaces: &[String],
) -> Rc<Vec<HelmReleaseSummary>> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    selected_namespaces.hash(&mut hasher);
    let extra_hash = hasher.finish();
    let active_status_chip = state
        .table
        .filters
        .extra_filters
        .get("status")
        .map(String::as_str);

    state
        .row_cache
        .get_or_compute_for_table(state.data_revision, 0, &state.table, extra_hash, || {
            filter_and_sort_helm_releases(
                &state.releases,
                selected_namespaces,
                &state.table.filters.search_query,
                active_status_chip,
                state.table.sort.as_ref(),
            )
            .into_iter()
            .cloned()
            .collect()
        })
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
    let filtered = cached_filtered_helm_releases(state, selected_namespaces);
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
            let key_rows = Rc::clone(&filtered);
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
