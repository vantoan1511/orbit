use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::kubernetes::models::NamespaceInfo;

use crate::components::data_table::{
    DataTableCallbacks, DataTableEnhancementCallbacks, SortState, TableColumn,
    render_enhanced_data_table, sort_rows_stable,
};
use crate::components::{
    ContextMenuEntry, ContextMenuItem, SemanticStatus, StatusBadgeVariant, render_status_badge,
    render_status_badge_from_str,
};
use crate::state::{NamespaceFilterState, NamespaceLoadStatus, NamespacesViewState};
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::{
    parse_age_seconds, render_add_resource_button, render_resource_error_banner,
    render_resource_error_state, render_resource_table_layout, render_resource_view_header,
    render_truncated_cell,
};

pub const MAX_VISIBLE_LABELS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamespacesPresentationMode {
    Table,
    ErrorCard,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelsSummary {
    pub visible: Vec<String>,
    pub extra: usize,
}

pub fn format_labels_summary(labels: &BTreeMap<String, String>) -> LabelsSummary {
    let visible = labels
        .iter()
        .take(MAX_VISIBLE_LABELS)
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    let extra = labels.len().saturating_sub(MAX_VISIBLE_LABELS);
    LabelsSummary { visible, extra }
}

pub fn namespace_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("name", "Name")
            .flex_width(1.8, px(170.0))
            .locked(true),
        TableColumn::new("status", "Status").fixed_width(px(130.0)),
        TableColumn::new("system", "System").fixed_width(px(110.0)),
        TableColumn::new("labels", "Labels").flex_width(2.0, px(200.0)),
        TableColumn::new("age", "Age")
            .fixed_width(px(80.0))
            .right_numeric(),
    ]
}

fn compare_namespaces_by_col(a: &NamespaceInfo, b: &NamespaceInfo, col_id: &str) -> Ordering {
    let tie_break = || {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    };

    match col_id {
        "name" => tie_break(),
        "status" => a
            .status
            .to_ascii_lowercase()
            .cmp(&b.status.to_ascii_lowercase())
            .then_with(tie_break),
        "system" => a.is_system.cmp(&b.is_system).then_with(tie_break),
        "labels" => a
            .labels
            .len()
            .cmp(&b.labels.len())
            .then_with(|| a.labels.keys().next().cmp(&b.labels.keys().next()))
            .then_with(tie_break),
        "age" => parse_age_seconds(&a.age)
            .cmp(&parse_age_seconds(&b.age))
            .then_with(tie_break),
        _ => tie_break(),
    }
}

pub fn namespace_matches_search(ns: &NamespaceInfo, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    q.is_empty()
        || ns.name.to_ascii_lowercase().contains(&q)
        || ns.status.to_ascii_lowercase().contains(&q)
        || ns
            .labels
            .iter()
            .any(|(k, v)| k.to_ascii_lowercase().contains(&q) || v.to_ascii_lowercase().contains(&q))
}

pub fn sort_namespaces<'a>(
    namespaces: &'a [NamespaceInfo],
    sort: Option<&SortState>,
) -> Vec<&'a NamespaceInfo> {
    let mut rows: Vec<&'a NamespaceInfo> = namespaces.iter().collect();
    if sort.is_some() {
        sort_rows_stable(&mut rows, sort, |a, b, col_id| {
            compare_namespaces_by_col(a, b, col_id)
        });
    } else {
        rows.sort_by_key(|a| a.name.to_ascii_lowercase());
    }
    rows
}

pub fn namespaces_empty_message(_state: &NamespaceFilterState) -> &'static str {
    "No namespaces found in this cluster."
}

pub fn namespaces_presentation_mode(state: &NamespaceFilterState) -> NamespacesPresentationMode {
    if state.status == NamespaceLoadStatus::Error && state.namespaces.is_empty() {
        NamespacesPresentationMode::ErrorCard
    } else {
        NamespacesPresentationMode::Table
    }
}

fn render_label_chip(text: String, muted: bool, theme: &OrbitTheme) -> AnyElement {
    apply_text_step(div(), theme.typography.size_xs)
        .font(theme.typography.mono_font(FontWeight::NORMAL))
        .px_1p5()
        .py_0p5()
        .rounded(theme.style.radius_control)
        .border_1()
        .border_color(theme.border.default)
        .bg(theme.surface.bg_panel)
        .text_color(if muted {
            theme.text.muted
        } else {
            theme.text.secondary
        })
        .truncate()
        .child(text)
        .into_any_element()
}

fn render_namespace_cell(
    row_idx: usize,
    ns: &NamespaceInfo,
    col: &TableColumn,
    theme: &OrbitTheme,
) -> AnyElement {
    match col.id.as_ref() {
        "name" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("ns-name"), row_idx as u64),
            ns.name.clone(),
            Some(SharedString::from(ns.name.clone())),
            theme.text.primary,
            FontWeight::MEDIUM,
            false,
            theme,
        ),
        "status" => render_status_badge_from_str(&ns.status, StatusBadgeVariant::Inline, theme),
        "system" => {
            if ns.is_system {
                render_status_badge(
                    "System",
                    SemanticStatus::Info,
                    StatusBadgeVariant::Pill,
                    theme,
                )
            } else {
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child("User")
                    .into_any_element()
            }
        }
        "labels" => {
            let summary = format_labels_summary(&ns.labels);
            if summary.visible.is_empty() {
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child("-")
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .children(
                        summary
                            .visible
                            .into_iter()
                            .map(|entry| render_label_chip(entry, false, theme)),
                    )
                    .when(summary.extra > 0, |el| {
                        el.child(render_label_chip(
                            format!("+{}", summary.extra),
                            true,
                            theme,
                        ))
                    })
                    .into_any_element()
            }
        }
        "age" => apply_text_step(div(), theme.typography.size_xs)
            .font(theme.typography.mono_font(FontWeight::NORMAL))
            .text_color(theme.text.muted)
            .child(ns.age.clone())
            .into_any_element(),
        _ => div().into_any_element(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_namespace_context_menu_entries(
    _ns: &NamespaceInfo,
    on_copy_name: impl 'static + Fn(&mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    on_view_details: impl 'static + Fn(&mut Window, &mut App),
    on_view_yaml: impl 'static + Fn(&mut Window, &mut App),
    on_edit: impl 'static + Fn(&mut Window, &mut App),
    on_clone: impl 'static + Fn(&mut Window, &mut App),
    on_delete: impl 'static + Fn(&mut Window, &mut App),
) -> Vec<ContextMenuEntry> {
    vec![
        ContextMenuEntry::Item(
            ContextMenuItem::new("copy-name", "Copy Name")
                .icon(Icon::Copy)
                .on_select(on_copy_name),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("refresh", "Refresh")
                .icon(Icon::RefreshCw)
                .on_select(on_refresh),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("view-details", "View Details")
                .icon(Icon::Info)
                .on_select(on_view_details),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("view-yaml", "View YAML")
                .icon(Icon::FileCode)
                .on_select(on_view_yaml),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("edit", "Edit")
                .icon(Icon::Pencil)
                .on_select(on_edit),
        ),
        super::clone_context_menu_entry(on_clone),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("delete-namespace", "Delete Namespace")
                .icon(Icon::Trash2)
                .danger(true)
                .on_select(on_delete),
        ),
    ]
}

#[allow(clippy::too_many_arguments)]
pub fn render_namespaces_view(
    state: &NamespaceFilterState,
    view_state: &NamespacesViewState,
    theme: &OrbitTheme,
    on_sort: impl 'static + Fn(SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_click: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_quick_yaml: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_context_menu: impl 'static
    + Fn(SharedString, &NamespaceInfo, &MouseDownEvent, &mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    on_add: Option<super::ActionCallback>,
    enhancements: Option<DataTableEnhancementCallbacks>,
) -> AnyElement {
    let columns = namespace_columns();
    let search_query = view_state.table.filters.search_query.clone();
    let cache_key =
        crate::state::RowCacheKey::from_table(state.data_revision, 0, &view_state.table, 0);
    let sorted_rows = view_state.row_cache.get_or_compute(cache_key, || {
        sort_namespaces(&state.namespaces, view_state.table.sort.as_ref())
            .into_iter()
            .filter(|ns| namespace_matches_search(ns, &search_query))
            .cloned()
            .collect()
    });
    let total_count = sorted_rows.len();
    let is_loading = state.status == NamespaceLoadStatus::Loading;
    let on_refresh_rc: super::ActionCallback = Rc::new(on_refresh);

    let count_label = format!("{total_count} namespaces");
    let add_button = render_add_resource_button(
        "namespaces-add-btn",
        on_add.is_none(),
        on_add.unwrap_or_else(|| Rc::new(|_, _| {})),
    );
    let header = render_resource_view_header(count_label, None, Some(add_button), theme);

    let error_banner = state.error_message.as_ref().map(|message| {
        render_resource_error_banner(
            "namespaces-retry-btn",
            format!("Failed to load namespaces: {message}"),
            is_loading,
            theme,
            on_refresh_rc.clone(),
        )
    });

    let body = match namespaces_presentation_mode(state) {
        NamespacesPresentationMode::ErrorCard => {
            let message = state
                .error_message
                .clone()
                .unwrap_or_else(|| "Unknown error".to_string());
            render_resource_error_state(
                "namespaces-retry-btn",
                "Unable to Load Namespaces",
                message,
                is_loading,
                theme,
                on_refresh_rc,
            )
        }
        NamespacesPresentationMode::Table => {
            let mut table_state = view_state.table.clone();
            table_state.loading = is_loading && state.namespaces.is_empty();
            table_state.refreshing = is_loading && !state.namespaces.is_empty();
            table_state.empty_message = SharedString::from(namespaces_empty_message(state));

            let key_rows = sorted_rows.clone();
            let cell_rows = sorted_rows.clone();
            let ctx_rows = sorted_rows.clone();
            let has_table_filters = !view_state.table.filters.search_query.trim().is_empty();
            let empty_action = crate::views::build_empty_state_action(
                has_table_filters,
                enhancements
                    .as_ref()
                    .map(|e| e.toolbar.on_clear_filters.clone()),
                on_refresh_rc,
            );
            let callbacks = DataTableCallbacks::new(
                move |idx| {
                    key_rows
                        .get(idx)
                        .map(|ns| ns.name.clone())
                        .unwrap_or_default()
                },
                move |idx, col, col_theme| {
                    cell_rows
                        .get(idx)
                        .map(|ns| render_namespace_cell(idx, ns, col, col_theme))
                        .unwrap_or_else(|| div().into_any_element())
                },
            )
            .on_sort(on_sort)
            .on_row_click(on_row_click)
            .on_row_quick_yaml(on_row_quick_yaml)
            .on_row_context_menu(move |idx, row_key, event, window, cx| {
                if let Some(ns) = ctx_rows.get(idx) {
                    on_row_context_menu(row_key, ns, event, window, cx);
                }
            })
            .on_empty_action(empty_action);

            render_enhanced_data_table(
                "namespaces-table",
                "Filter namespaces...",
                &[],
                &columns,
                total_count,
                &table_state,
                theme,
                callbacks,
                enhancements,
            )
        }
    };

    let visible_error_banner =
        if namespaces_presentation_mode(state) == NamespacesPresentationMode::Table {
            error_banner
        } else {
            None
        };

    render_resource_table_layout(header, None, visible_error_banner, body)
}

pub fn render_namespace_drawer_overview(ns: &NamespaceInfo, theme: &OrbitTheme) -> AnyElement {
    let summary = crate::views::render_drawer_key_values(
        vec![
            ("Name", ns.name.clone(), true),
            ("Status", ns.status.clone(), false),
            (
                "Type",
                if ns.is_system { "System" } else { "User" }.to_string(),
                false,
            ),
            (
                "UID",
                if ns.uid.is_empty() {
                    "-".to_string()
                } else {
                    ns.uid.clone()
                },
                true,
            ),
            ("Age", ns.age.clone(), true),
            (
                "Created",
                if ns.created.is_empty() {
                    "-".to_string()
                } else {
                    ns.created.clone()
                },
                true,
            ),
        ],
        theme,
    );

    div()
        .id("namespace-drawer-overview")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_4()
        .flex()
        .flex_col()
        .gap_4()
        .child(crate::views::render_drawer_section(
            "SUMMARY", summary, theme,
        ))
        .child(crate::views::render_drawer_kv_badges(
            "LABELS",
            &ns.labels,
            "No labels",
            theme,
        ))
        .child(crate::views::render_drawer_kv_badges(
            "ANNOTATIONS",
            &ns.annotations,
            "No annotations",
            theme,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use orbit_core::kubernetes::models::NamespaceInfo;

    use super::*;
    use crate::components::data_table::{ColumnAlign, SortDirection, SortState};
    use crate::state::{NamespaceFilterState, NamespaceLoadStatus};

    fn sample_ns(
        name: &str,
        status: &str,
        is_system: bool,
        age: &str,
        labels: &[(&str, &str)],
    ) -> NamespaceInfo {
        let mut map = BTreeMap::new();
        for (k, v) in labels {
            map.insert((*k).to_string(), (*v).to_string());
        }
        NamespaceInfo {
            name: name.to_string(),
            status: status.to_string(),
            is_system,
            age: age.to_string(),
            labels: map,
            annotations: BTreeMap::new(),
            uid: format!("uid-{name}"),
            created: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn test_namespace_columns_cover_required_fields_and_age_alignment() {
        let cols = namespace_columns();
        let ids: Vec<&str> = cols.iter().map(|c| c.id.as_ref()).collect();
        assert_eq!(ids, vec!["name", "status", "system", "labels", "age"]);

        let age_col = cols
            .iter()
            .find(|c| c.id.as_ref() == "age")
            .expect("age col");
        assert_eq!(age_col.align, ColumnAlign::Right);
        assert!(age_col.monospace);
    }

    #[test]
    fn test_sort_namespaces_handles_name_status_system_labels_and_age() {
        let namespaces = vec![
            sample_ns("payments", "Active", false, "5d", &[("team", "core")]),
            sample_ns(
                "kube-system",
                "Active",
                true,
                "45s",
                &[("a", "1"), ("b", "2"), ("c", "3")],
            ),
            sample_ns("scratch", "Terminating", false, "Unknown", &[]),
        ];

        let by_name_asc: Vec<&str> = sort_namespaces(
            &namespaces,
            Some(&SortState {
                column_id: "name".to_string(),
                direction: SortDirection::Asc,
            }),
        )
        .into_iter()
        .map(|ns| ns.name.as_str())
        .collect();
        assert_eq!(by_name_asc, vec!["kube-system", "payments", "scratch"]);

        let by_status_desc: Vec<&str> = sort_namespaces(
            &namespaces,
            Some(&SortState {
                column_id: "status".to_string(),
                direction: SortDirection::Desc,
            }),
        )
        .into_iter()
        .map(|ns| ns.name.as_str())
        .collect();
        assert_eq!(by_status_desc[0], "scratch");

        let by_system_desc: Vec<&str> = sort_namespaces(
            &namespaces,
            Some(&SortState {
                column_id: "system".to_string(),
                direction: SortDirection::Desc,
            }),
        )
        .into_iter()
        .map(|ns| ns.name.as_str())
        .collect();
        assert_eq!(by_system_desc[0], "kube-system");

        let by_labels_asc: Vec<&str> = sort_namespaces(
            &namespaces,
            Some(&SortState {
                column_id: "labels".to_string(),
                direction: SortDirection::Asc,
            }),
        )
        .into_iter()
        .map(|ns| ns.name.as_str())
        .collect();
        assert_eq!(by_labels_asc, vec!["scratch", "payments", "kube-system"]);

        let by_age_asc: Vec<&str> = sort_namespaces(
            &namespaces,
            Some(&SortState {
                column_id: "age".to_string(),
                direction: SortDirection::Asc,
            }),
        )
        .into_iter()
        .map(|ns| ns.name.as_str())
        .collect();
        assert_eq!(by_age_asc, vec!["kube-system", "payments", "scratch"]);
    }

    #[test]
    fn test_format_labels_summary_truncates_after_two_labels() {
        let empty = BTreeMap::new();
        let summary_empty = format_labels_summary(&empty);
        assert!(summary_empty.visible.is_empty());
        assert_eq!(summary_empty.extra, 0);

        let two = BTreeMap::from([
            ("env".to_string(), "prod".to_string()),
            ("app".to_string(), "web".to_string()),
        ]);
        let summary_two = format_labels_summary(&two);
        assert_eq!(summary_two.visible, vec!["app=web", "env=prod"]);
        assert_eq!(summary_two.extra, 0);

        let four = BTreeMap::from([
            ("z".to_string(), "4".to_string()),
            ("b".to_string(), "2".to_string()),
            ("a".to_string(), "1".to_string()),
            ("c".to_string(), "3".to_string()),
        ]);
        let summary_four = format_labels_summary(&four);
        assert_eq!(summary_four.visible, vec!["a=1", "b=2"]);
        assert_eq!(summary_four.extra, 2);
    }

    #[test]
    fn test_namespaces_view_empty_loading_and_error_presentation_modes() {
        let mut state = NamespaceFilterState::default();
        assert_eq!(
            namespaces_presentation_mode(&state),
            NamespacesPresentationMode::Table
        );
        assert_eq!(
            namespaces_empty_message(&state),
            "No namespaces found in this cluster."
        );

        state.begin_load_for_cluster("ctx-a");
        assert_eq!(state.status, NamespaceLoadStatus::Loading);
        assert_eq!(
            namespaces_presentation_mode(&state),
            NamespacesPresentationMode::Table
        );

        state.apply_failed("ctx-a", 1, "forbidden".to_string());
        assert_eq!(
            namespaces_presentation_mode(&state),
            NamespacesPresentationMode::ErrorCard
        );

        state
            .namespaces
            .push(sample_ns("default", "Active", true, "1d", &[]));
        assert_eq!(
            namespaces_presentation_mode(&state),
            NamespacesPresentationMode::Table
        );
    }

    #[test]
    fn test_build_namespace_context_menu_entries_enables_delete() {
        let ns = sample_ns("staging", "Active", true, "1d", &[]);
        let entries = build_namespace_context_menu_entries(
            &ns,
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
        );
        assert!(entries.iter().any(|e| matches!(
            e,
            ContextMenuEntry::Item(item) if item.id.as_ref() == "clone" && !item.disabled
        )));
        assert!(
            !entries.iter().any(|e| matches!(
                e,
                ContextMenuEntry::Item(item) if item.id.as_ref() == "filter-namespace"
            )),
            "filter-namespace must not appear on cluster-scoped Namespaces view"
        );
        let delete_item = entries
            .iter()
            .find_map(|e| match e {
                ContextMenuEntry::Item(item) if item.id.as_ref() == "delete-namespace" => {
                    Some(item)
                }
                _ => None,
            })
            .expect("delete-namespace item");
        assert!(delete_item.danger);
        assert!(!delete_item.disabled);
        assert!(delete_item.on_select.is_some());
    }
}
