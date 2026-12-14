use std::cmp::Ordering;
use std::rc::Rc;

use gpui::component::{
    Sizable as _,
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle},
};
use gpui::{
    AnyElement, App, ElementId, FontWeight, SharedString, Window, div, prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::kubernetes::crds::{
    CrdInfo, CrdPrinterColumn, CrdScope, DynamicResourceItem, DynamicResourceSpec,
};

use crate::components::data_table::{
    DataTableCallbacks, SortState, TableColumn, render_data_table, sort_rows_stable,
};
use crate::components::{ContextMenuEntry, ContextMenuItem};
use crate::icons::render_icon;
use crate::state::{DynamicResourcesLoadStatus, DynamicResourcesState, NamespaceFilterState};
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::{
    parse_age_seconds, render_drawer_key_values, render_drawer_kv_badges, render_drawer_section,
    render_resource_error_banner, render_resource_error_state, render_resource_table_layout,
    render_resource_view_header, render_truncated_cell, table_numeric_font,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicResourcesPresentationMode {
    Table,
    ForbiddenCard,
    ErrorCard,
}

pub fn dynamic_resource_columns(crd: Option<&CrdInfo>, scope: CrdScope) -> Vec<TableColumn> {
    let mut columns = Vec::new();

    columns.push(
        TableColumn::new("name", "Name")
            .flex_width(1.6, px(160.0))
            .monospace(true),
    );

    if scope == CrdScope::Namespaced {
        columns.push(TableColumn::new("namespace", "Namespace").fixed_width(px(130.0)));
    }

    let mut has_age_printer_col = false;
    if let Some(printer_cols) = crd
        .and_then(|c| c.preferred_version_info())
        .map(|v| v.printer_columns.as_slice())
    {
        for (idx, col) in printer_cols.iter().enumerate() {
            if col.priority > 0 {
                continue;
            }
            let lower = col.name.trim().to_ascii_lowercase();
            if lower == "name" || lower == "namespace" {
                continue;
            }
            if lower == "age" {
                has_age_printer_col = true;
            }
            let mut tc = TableColumn::new(format!("pc_{idx}"), col.name.clone());
            if col.column_type.eq_ignore_ascii_case("integer")
                || col.column_type.eq_ignore_ascii_case("number")
                || col.column_type.eq_ignore_ascii_case("date")
            {
                tc = tc.fixed_width(px(96.0)).right_numeric();
            } else {
                tc = tc.flex_width(1.2, px(110.0));
            }
            columns.push(tc);
        }
    }

    if !has_age_printer_col {
        columns.push(
            TableColumn::new("age", "Age")
                .fixed_width(px(76.0))
                .right_numeric(),
        );
    }

    columns
}

pub fn compare_dynamic_resources_by_col(
    a: &DynamicResourceItem,
    b: &DynamicResourceItem,
    col_id: &str,
) -> Ordering {
    let tie_break = || {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.namespace.cmp(&b.namespace))
    };

    if let Some(idx_str) = col_id.strip_prefix("pc_") {
        if let Ok(idx) = idx_str.parse::<usize>() {
            let av = a.column_values.get(idx).map(String::as_str).unwrap_or("-");
            let bv = b.column_values.get(idx).map(String::as_str).unwrap_or("-");
            return av
                .to_ascii_lowercase()
                .cmp(&bv.to_ascii_lowercase())
                .then_with(tie_break);
        }
    }

    match col_id {
        "name" => tie_break(),
        "namespace" => a
            .namespace
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase()
            .cmp(&b.namespace.as_deref().unwrap_or("").to_ascii_lowercase())
            .then_with(tie_break),
        "age" => parse_age_seconds(&a.age)
            .cmp(&parse_age_seconds(&b.age))
            .then_with(tie_break),
        _ => tie_break(),
    }
}

pub fn filter_and_sort_dynamic_resources<'a>(
    items: &'a [DynamicResourceItem],
    scope: CrdScope,
    namespaces: &NamespaceFilterState,
    search: &str,
    sort: Option<&SortState>,
) -> Vec<&'a DynamicResourceItem> {
    let query = search.trim().to_ascii_lowercase();
    let ns_filter = namespaces.view_filter(crate::navigation::WorkspaceView::CustomResourceDefinitions);

    let mut rows: Vec<&'a DynamicResourceItem> = items
        .iter()
        .filter(|item| {
            if scope == CrdScope::Namespaced
                && !ns_filter.matches_resource_namespace(item.namespace.as_deref())
            {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            item.name.to_ascii_lowercase().contains(&query)
                || item
                    .namespace
                    .as_deref()
                    .is_some_and(|ns| ns.to_ascii_lowercase().contains(&query))
                || item
                    .column_values
                    .iter()
                    .any(|v| v.to_ascii_lowercase().contains(&query))
        })
        .collect();

    if sort.is_some() {
        sort_rows_stable(&mut rows, sort, |a, b, col_id| {
            compare_dynamic_resources_by_col(a, b, col_id)
        });
    } else {
        rows.sort_by(|a, b| compare_dynamic_resources_by_col(a, b, "name"));
    }
    rows
}

pub fn dynamic_resources_presentation_mode(
    state: &DynamicResourcesState,
) -> DynamicResourcesPresentationMode {
    match state.status {
        DynamicResourcesLoadStatus::Forbidden => DynamicResourcesPresentationMode::ForbiddenCard,
        DynamicResourcesLoadStatus::Error if state.items.is_empty() => {
            DynamicResourcesPresentationMode::ErrorCard
        }
        _ => DynamicResourcesPresentationMode::Table,
    }
}

pub fn dynamic_resource_row_key(item: &DynamicResourceItem) -> String {
    match item.namespace.as_deref() {
        Some(ns) if !ns.is_empty() => format!("{ns}/{}", item.name),
        _ => item.name.clone(),
    }
}

pub fn build_custom_resource_context_menu_entries(
    on_copy_name: impl 'static + Fn(&mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    on_view_details: impl 'static + Fn(&mut Window, &mut App),
    on_view_yaml: impl 'static + Fn(&mut Window, &mut App),
    on_edit_yaml: impl 'static + Fn(&mut Window, &mut App),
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
            ContextMenuItem::new("edit-yaml", "Edit YAML")
                .icon(Icon::Pencil)
                .on_select(on_edit_yaml),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("delete", "Delete")
                .icon(Icon::Trash2)
                .danger(true)
                .on_select(on_delete),
        ),
    ]
}

pub struct DynamicResourcesViewCallbacks {
    pub on_refresh: crate::views::ActionCallback,
    pub on_row_click: crate::views::crds::CrdRowClickCallback,
    pub on_row_context_menu: crate::views::crds::CrdRowContextMenuCallback,
    pub on_sort: crate::views::crds::CrdSortCallback,
}

pub fn cached_filtered_dynamic_resources(
    spec: &DynamicResourceSpec,
    state: &DynamicResourcesState,
    namespaces: &NamespaceFilterState,
) -> Rc<Vec<DynamicResourceItem>> {
    let ns_rev = namespaces
        .view_filter(crate::navigation::WorkspaceView::CustomResourceDefinitions)
        .selection_revision;
    let scope_tag = match spec.scope {
        CrdScope::Namespaced => 1u64,
        CrdScope::Cluster => 2u64,
    };
    state.row_cache.get_or_compute_for_table(
        state.data_revision,
        ns_rev,
        &state.table,
        scope_tag,
        || {
            filter_and_sort_dynamic_resources(
                &state.items,
                spec.scope,
                namespaces,
                &state.table.filters.search_query,
                state.table.sort.as_ref(),
            )
            .into_iter()
            .cloned()
            .collect()
        },
    )
}

pub fn render_dynamic_resources_view(
    spec: &DynamicResourceSpec,
    crd: Option<&CrdInfo>,
    state: &DynamicResourcesState,
    namespaces: &NamespaceFilterState,
    namespace_control: Option<AnyElement>,
    theme: &OrbitTheme,
    callbacks: DynamicResourcesViewCallbacks,
) -> AnyElement {
    let filtered = cached_filtered_dynamic_resources(spec, state, namespaces);
    let total_count = state.items.len();
    let visible_count = filtered.len();
    let count_label = if visible_count == total_count {
        format!("{total_count} {}", spec.plural)
    } else {
        format!("{visible_count} of {total_count} {}", spec.plural)
    };

    let header = render_resource_view_header(count_label, namespace_control, None, theme);
    let is_loading = state.status == DynamicResourcesLoadStatus::Loading;

    let error_banner = if state.status == DynamicResourcesLoadStatus::Error && !state.items.is_empty()
    {
        Some(render_resource_error_banner(
            "dynamic-resources-retry-banner",
            state
                .error_message
                .clone()
                .unwrap_or_else(|| format!("Failed to load {}.", spec.plural)),
            is_loading,
            theme,
            callbacks.on_refresh.clone(),
        ))
    } else {
        None
    };

    let body = match dynamic_resources_presentation_mode(state) {
        DynamicResourcesPresentationMode::ForbiddenCard => div()
            .w_full()
            .p_4()
            .child(
                Empty::new().header(
                    EmptyHeader::new()
                        .media(
                            EmptyMedia::new()
                                .with_variant(EmptyMediaVariant::Icon)
                                .child(render_icon(
                                    Icon::ShieldAlert,
                                    px(18.0),
                                    theme.text.muted,
                                )),
                        )
                        .title(EmptyTitle::new().child(format!("{} Access Restricted", spec.kind)))
                        .description(EmptyDescription::new().child(
                            state.error_message.clone().unwrap_or_else(|| {
                                format!(
                                    "Your Kubernetes RBAC role does not allow listing {}.",
                                    spec.plural
                                )
                            }),
                        )),
                ),
            )
            .into_any_element(),
        DynamicResourcesPresentationMode::ErrorCard => render_resource_error_state(
            "dynamic-resources-retry-card",
            format!("Failed to load {}", spec.plural),
            state
                .error_message
                .clone()
                .unwrap_or_else(|| format!("Unable to list {} resources.", spec.kind)),
            is_loading,
            theme,
            callbacks.on_refresh.clone(),
        ),
        DynamicResourcesPresentationMode::Table => {
            let columns = dynamic_resource_columns(crd, spec.scope);
            let mut table_state = state.table.clone();
            table_state.data_revision = state.data_revision;
            table_state.loading = is_loading && state.items.is_empty();
            table_state.refreshing = is_loading && !state.items.is_empty();
            table_state.empty_message = SharedString::from(if state.items.is_empty() {
                "No custom resources found."
            } else {
                "No custom resources match the current filter."
            });

            let key_rows = filtered.clone();
            let cell_rows = filtered.clone();
            let on_sort = callbacks.on_sort;
            let on_row_click = callbacks.on_row_click;
            let on_row_context_menu = callbacks.on_row_context_menu;

            let table_callbacks = DataTableCallbacks::new(
                move |idx| {
                    key_rows
                        .get(idx)
                        .map(dynamic_resource_row_key)
                        .unwrap_or_default()
                },
                move |idx, col, col_theme| {
                    let Some(item) = cell_rows.get(idx) else {
                        return div().into_any_element();
                    };
                    if let Some(pc_str) = col.id.as_ref().strip_prefix("pc_") {
                        if let Ok(pc_idx) = pc_str.parse::<usize>() {
                            let val = item
                                .column_values
                                .get(pc_idx)
                                .cloned()
                                .unwrap_or_else(|| "-".to_string());
                            return render_truncated_cell(
                                ElementId::Name(SharedString::from(format!(
                                    "cr-pc-{idx}-{pc_idx}"
                                ))),
                                val.clone(),
                                Some(SharedString::from(val)),
                                col_theme.text.secondary,
                                FontWeight::NORMAL,
                                false,
                                col_theme,
                            );
                        }
                    }
                    match col.id.as_ref() {
                        "name" => render_truncated_cell(
                            ElementId::NamedInteger(SharedString::from("cr-name"), idx as u64),
                            item.name.clone(),
                            Some(SharedString::from(item.name.clone())),
                            col_theme.text.primary,
                            FontWeight::MEDIUM,
                            true,
                            col_theme,
                        ),
                        "namespace" => render_truncated_cell(
                            ElementId::NamedInteger(SharedString::from("cr-ns"), idx as u64),
                            item.namespace.clone().unwrap_or_else(|| "-".to_string()),
                            item.namespace.clone().map(SharedString::from),
                            col_theme.text.secondary,
                            FontWeight::NORMAL,
                            false,
                            col_theme,
                        ),
                        _ => apply_text_step(div(), col_theme.typography.size_xs)
                            .font(table_numeric_font(col_theme))
                            .text_color(col_theme.text.muted)
                            .child(item.age.clone())
                            .into_any_element(),
                    }
                },
            )
            .on_sort(move |col, ev, w, cx| on_sort(col, ev, w, cx))
            .on_row_click(move |idx, key, ev, w, cx| on_row_click(idx, key, ev, w, cx))
            .on_row_context_menu(move |_idx, key, ev, w, cx| {
                on_row_context_menu(key, ev, w, cx);
            });

            render_data_table(
                "dynamic-resources-table",
                &columns,
                visible_count,
                &table_state,
                theme,
                table_callbacks,
            )
        }
    };

    render_resource_table_layout(header, None, error_banner, body)
}

pub fn render_custom_resource_drawer_overview(
    spec: &DynamicResourceSpec,
    item: &DynamicResourceItem,
    printer_columns: &[CrdPrinterColumn],
    theme: &OrbitTheme,
) -> AnyElement {
    let mut meta_rows = vec![
        ("Name", item.name.clone(), true),
        ("Kind", spec.kind.clone(), true),
        ("API Version", spec.api_version(), true),
    ];
    if let Some(ns) = item.namespace.as_deref() {
        meta_rows.push(("Namespace", ns.to_string(), true));
    } else {
        meta_rows.push(("Scope", "Cluster".to_string(), false));
    }
    if !item.uid.is_empty() {
        meta_rows.push(("UID", item.uid.clone(), true));
    }
    meta_rows.push(("Age", item.age.clone(), true));

    let metadata_section =
        render_drawer_section("METADATA", render_drawer_key_values(meta_rows, theme), theme);

    let mut container = div().w_full().flex().flex_col().gap_4().child(metadata_section);

    if !printer_columns.is_empty() {
        let mut list = gpui::component::description_list::DescriptionList::horizontal()
            .columns(1)
            .bordered(true)
            .small();
        for (idx, col) in printer_columns.iter().enumerate() {
            let val = item
                .column_values
                .get(idx)
                .cloned()
                .unwrap_or_else(|| "-".to_string());
            list = list.child(
                gpui::component::description_list::DescriptionItem::new(col.name.clone())
                    .value(val),
            );
        }
        container = container.child(render_drawer_section(
            "FIELDS",
            list.into_any_element(),
            theme,
        ));
    }

    container
        .child(render_drawer_kv_badges(
            "LABELS",
            &item.labels,
            "No labels.",
            theme,
        ))
        .child(render_drawer_kv_badges(
            "ANNOTATIONS",
            &item.annotations,
            "No annotations.",
            theme,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use orbit_core::kubernetes::crds::CrdVersionInfo;

    use super::*;

    fn sample_crd_with_columns(cols: Vec<CrdPrinterColumn>, scope: CrdScope) -> CrdInfo {
        CrdInfo {
            name: "certificates.cert-manager.io".to_string(),
            group: "cert-manager.io".to_string(),
            kind: "Certificate".to_string(),
            plural: "certificates".to_string(),
            singular: "certificate".to_string(),
            short_names: Vec::new(),
            scope,
            preferred_version: "v1".to_string(),
            versions: vec![CrdVersionInfo {
                name: "v1".to_string(),
                served: true,
                storage: true,
                deprecated: false,
                deprecation_warning: None,
                printer_columns: cols,
                schema_properties: Vec::new(),
            }],
            age: "1d".to_string(),
            created_at: None,
            labels: BTreeMap::new(),
            annotations: BTreeMap::new(),
        }
    }

    #[test]
    fn dynamic_resource_columns_handles_printer_columns_and_fallbacks() {
        let crd = sample_crd_with_columns(
            vec![
                CrdPrinterColumn {
                    name: "Ready".to_string(),
                    column_type: "string".to_string(),
                    json_path: ".status.ready".to_string(),
                    description: None,
                    priority: 0,
                },
                CrdPrinterColumn {
                    name: "WideOnly".to_string(),
                    column_type: "string".to_string(),
                    json_path: ".spec.wide".to_string(),
                    description: None,
                    priority: 1,
                },
            ],
            CrdScope::Namespaced,
        );
        let cols = dynamic_resource_columns(Some(&crd), CrdScope::Namespaced);
        let labels: Vec<&str> = cols.iter().map(|c| c.header.as_ref()).collect();
        assert_eq!(labels, vec!["Name", "Namespace", "Ready", "Age"]);

        let cluster_fallback = dynamic_resource_columns(None, CrdScope::Cluster);
        let cluster_labels: Vec<&str> = cluster_fallback
            .iter()
            .map(|c| c.header.as_ref())
            .collect();
        assert_eq!(cluster_labels, vec!["Name", "Age"]);
    }

    #[test]
    fn build_custom_resource_context_menu_entries_has_expected_actions() {
        let entries = build_custom_resource_context_menu_entries(
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
        );
        let labels: Vec<&str> = entries
            .iter()
            .filter_map(|e| match e {
                ContextMenuEntry::Item(item) => Some(item.label.as_ref()),
                ContextMenuEntry::Separator => None,
            })
            .collect();
        assert_eq!(
            labels,
            vec![
                "Copy Name",
                "Refresh",
                "View Details",
                "View YAML",
                "Edit YAML",
                "Delete",
            ]
        );
    }
}
