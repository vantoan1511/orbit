use std::cmp::Ordering;
use std::rc::Rc;

use gpui::component::{
    Sizable as _,
    description_list::{DescriptionItem, DescriptionList},
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle},
    tag::Tag,
};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::kubernetes::crds::CrdInfo;

use crate::components::data_table::{
    DataTableCallbacks, DataTableEnhancementCallbacks, SortState, TableColumn,
    render_enhanced_data_table, sort_rows_stable,
};
use crate::components::{ContextMenuEntry, ContextMenuItem};
use crate::icons::render_icon;
use crate::state::{CrdsLoadStatus, CrdsState};
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::{
    parse_age_seconds, render_drawer_key_values, render_drawer_kv_badges, render_drawer_section,
    render_resource_error_banner, render_resource_error_state, render_resource_table_layout,
    render_resource_view_header, render_truncated_cell, table_numeric_font,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrdsPresentationMode {
    Table,
    ForbiddenCard,
    ErrorCard,
}

pub fn crd_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("name", "Name")
            .flex_width(1.8, px(180.0))
            .monospace(true)
            .locked(true),
        TableColumn::new("group", "Group").flex_width(1.5, px(150.0)),
        TableColumn::new("version", "Version").fixed_width(px(100.0)),
        TableColumn::new("scope", "Scope").fixed_width(px(110.0)),
        TableColumn::new("age", "Age")
            .fixed_width(px(76.0))
            .right_numeric(),
    ]
}

pub fn compare_crds_by_col(a: &CrdInfo, b: &CrdInfo, col_id: &str) -> Ordering {
    let tie_break = || {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    };

    match col_id {
        "name" => tie_break(),
        "group" => a
            .group
            .to_ascii_lowercase()
            .cmp(&b.group.to_ascii_lowercase())
            .then_with(tie_break),
        "version" => a
            .preferred_version
            .to_ascii_lowercase()
            .cmp(&b.preferred_version.to_ascii_lowercase())
            .then_with(tie_break),
        "scope" => a
            .scope
            .as_str()
            .cmp(b.scope.as_str())
            .then_with(tie_break),
        "age" => parse_age_seconds(&a.age)
            .cmp(&parse_age_seconds(&b.age))
            .then_with(tie_break),
        _ => tie_break(),
    }
}

pub fn filter_and_sort_crds<'a>(
    crds: &'a [CrdInfo],
    search: &str,
    sort: Option<&SortState>,
) -> Vec<&'a CrdInfo> {
    let query = search.trim().to_ascii_lowercase();
    let mut rows: Vec<&'a CrdInfo> = crds
        .iter()
        .filter(|crd| {
            if query.is_empty() {
                return true;
            }
            crate::state::crd_matches_query(crd, &query)
                || crd.preferred_version.to_ascii_lowercase().contains(&query)
                || crd.scope.as_str().to_ascii_lowercase().contains(&query)
        })
        .collect();

    if sort.is_some() {
        sort_rows_stable(&mut rows, sort, |a, b, col_id| {
            compare_crds_by_col(a, b, col_id)
        });
    } else {
        rows.sort_by(|a, b| compare_crds_by_col(a, b, "name"));
    }
    rows
}

pub fn crds_presentation_mode(state: &CrdsState) -> CrdsPresentationMode {
    match state.status {
        CrdsLoadStatus::Forbidden => CrdsPresentationMode::ForbiddenCard,
        CrdsLoadStatus::Error if state.crds.is_empty() => CrdsPresentationMode::ErrorCard,
        _ => CrdsPresentationMode::Table,
    }
}

pub fn crds_empty_message(state: &CrdsState) -> &'static str {
    if state.crds.is_empty() {
        "No Custom Resource Definitions found in this cluster."
    } else {
        "No Custom Resource Definitions match the current filter."
    }
}

pub type CrdRowClickCallback = Rc<dyn Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App)>;
pub type CrdRowContextMenuCallback =
    Rc<dyn Fn(SharedString, &MouseDownEvent, &mut Window, &mut App)>;
pub type CrdSortCallback = Rc<dyn Fn(SharedString, &ClickEvent, &mut Window, &mut App)>;

pub struct CrdsViewCallbacks {
    pub on_refresh: crate::views::ActionCallback,
    pub on_row_click: CrdRowClickCallback,
    pub on_row_context_menu: CrdRowContextMenuCallback,
    pub on_sort: CrdSortCallback,
}

pub fn build_crd_context_menu_entries(
    on_copy_name: impl 'static + Fn(&mut Window, &mut App),
    on_browse_instances: impl 'static + Fn(&mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    on_view_details: impl 'static + Fn(&mut Window, &mut App),
    on_view_yaml: impl 'static + Fn(&mut Window, &mut App),
) -> Vec<ContextMenuEntry> {
    vec![
        ContextMenuEntry::Item(
            ContextMenuItem::new("browse-instances", "Browse Instances")
                .icon(Icon::Table)
                .on_select(on_browse_instances),
        ),
        ContextMenuEntry::Separator,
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
    ]
}

pub fn cached_filtered_crds(state: &CrdsState) -> Rc<Vec<CrdInfo>> {
    state
        .row_cache
        .get_or_compute_for_table(state.data_revision, 0, &state.table, 0, || {
            filter_and_sort_crds(
                &state.crds,
                &state.table.filters.search_query,
                state.table.sort.as_ref(),
            )
            .into_iter()
            .cloned()
            .collect()
        })
}

pub fn render_crds_view(
    state: &CrdsState,
    theme: &OrbitTheme,
    callbacks: CrdsViewCallbacks,
    enhancements: Option<DataTableEnhancementCallbacks>,
) -> AnyElement {
    let filtered = cached_filtered_crds(state);
    let total_count = state.crds.len();
    let visible_count = filtered.len();
    let count_label = if visible_count == total_count {
        format!("{total_count} definitions")
    } else {
        format!("{visible_count} of {total_count} definitions")
    };

    let header = render_resource_view_header(count_label, None, None, theme);
    let is_loading = state.status == CrdsLoadStatus::Loading;

    let error_banner = if state.status == CrdsLoadStatus::Error && !state.crds.is_empty() {
        Some(render_resource_error_banner(
            "crds-retry-banner",
            state
                .error_message
                .clone()
                .unwrap_or_else(|| "Failed to load Custom Resource Definitions.".to_string()),
            is_loading,
            theme,
            callbacks.on_refresh.clone(),
        ))
    } else {
        None
    };

    let body = match crds_presentation_mode(state) {
        CrdsPresentationMode::ForbiddenCard => div()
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
                        .title(EmptyTitle::new().child("CRD Access Restricted"))
                        .description(EmptyDescription::new().child(
                            state.error_message.clone().unwrap_or_else(|| {
                                "Your Kubernetes RBAC role does not allow listing CustomResourceDefinitions."
                                    .to_string()
                            }),
                        )),
                ),
            )
            .into_any_element(),
        CrdsPresentationMode::ErrorCard => render_resource_error_state(
            "crds-retry-card",
            "Failed to load Custom Resource Definitions",
            state
                .error_message
                .clone()
                .unwrap_or_else(|| "Unable to list CustomResourceDefinitions.".to_string()),
            is_loading,
            theme,
            callbacks.on_refresh.clone(),
        ),
        CrdsPresentationMode::Table => {
            let columns = crd_columns();
            let mut table_state = state.table.clone();
            table_state.data_revision = state.data_revision;
            table_state.loading = is_loading && state.crds.is_empty();
            table_state.refreshing = is_loading && !state.crds.is_empty();
            table_state.empty_message = SharedString::from(crds_empty_message(state));

            let key_rows = filtered.clone();
            let cell_rows = filtered.clone();
            let on_sort = callbacks.on_sort;
            let on_row_click = callbacks.on_row_click;
            let on_row_context_menu = callbacks.on_row_context_menu;

            let has_table_filters = !state.table.filters.search_query.trim().is_empty();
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
                        .map(|c| c.name.clone())
                        .unwrap_or_default()
                },
                move |idx, col, col_theme| {
                    let Some(crd) = cell_rows.get(idx) else {
                        return div().into_any_element();
                    };
                    match col.id.as_ref() {
                        "name" => render_truncated_cell(
                            ElementId::NamedInteger(SharedString::from("crd-name"), idx as u64),
                            crd.name.clone(),
                            Some(SharedString::from(crd.name.clone())),
                            col_theme.text.primary,
                            FontWeight::MEDIUM,
                            true,
                            col_theme,
                        ),
                        "group" => render_truncated_cell(
                            ElementId::NamedInteger(SharedString::from("crd-group"), idx as u64),
                            crd.group.clone(),
                            Some(SharedString::from(crd.group.clone())),
                            col_theme.text.secondary,
                            FontWeight::NORMAL,
                            false,
                            col_theme,
                        ),
                        "version" => apply_text_step(div(), col_theme.typography.size_xs)
                            .font(table_numeric_font(col_theme))
                            .text_color(col_theme.text.secondary)
                            .child(crd.preferred_version.clone())
                            .into_any_element(),
                        "scope" => Tag::secondary()
                            .small()
                            .child(crd.scope.as_str())
                            .into_any_element(),
                        _ => apply_text_step(div(), col_theme.typography.size_xs)
                            .font(table_numeric_font(col_theme))
                            .text_color(col_theme.text.muted)
                            .child(crd.age.clone())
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
                "crds-table",
                "Filter custom resource definitions...",
                &[],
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

pub fn render_crd_drawer_overview(crd: &CrdInfo, theme: &OrbitTheme) -> AnyElement {
    let short_names = if crd.short_names.is_empty() {
        "-".to_string()
    } else {
        crd.short_names.join(", ")
    };

    let metadata_section = render_drawer_section(
        "METADATA",
        render_drawer_key_values(
            vec![
                ("Name", crd.name.clone(), true),
                ("API Group", crd.group.clone(), true),
                ("Kind", crd.kind.clone(), true),
                ("Plural", crd.plural.clone(), true),
                ("Singular", crd.singular.clone(), true),
                ("Short Names", short_names, true),
                ("Scope", crd.scope.as_str().to_string(), false),
                ("Preferred Version", crd.preferred_version.clone(), true),
                ("Age", crd.age.clone(), true),
            ],
            theme,
        ),
        theme,
    );

    let mut versions_list = DescriptionList::horizontal()
        .columns(1)
        .bordered(true)
        .small();
    for version in &crd.versions {
        let mut flags = Vec::new();
        if version.storage {
            flags.push("storage");
        }
        if version.served {
            flags.push("served");
        }
        if version.deprecated {
            flags.push("deprecated");
        }
        let summary = if flags.is_empty() {
            "unserved".to_string()
        } else {
            flags.join(", ")
        };
        versions_list = versions_list.child(
            DescriptionItem::new(version.name.clone()).value(summary),
        );
    }
    let versions_section = render_drawer_section("VERSIONS", versions_list.into_any_element(), theme);

    let preferred = crd.preferred_version_info();
    let printer_columns_section = if let Some(ver) = preferred {
        if ver.printer_columns.is_empty() {
            render_drawer_section(
                "PRINTER COLUMNS",
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child("No additionalPrinterColumns defined (defaults to Name, Namespace, Age).")
                    .into_any_element(),
                theme,
            )
        } else {
            let mut list = DescriptionList::horizontal()
                .columns(1)
                .bordered(true)
                .small();
            for col in &ver.printer_columns {
                list = list.child(
                    DescriptionItem::new(col.name.clone())
                        .value(format!("{} ({})", col.json_path, col.column_type)),
                );
            }
            render_drawer_section("PRINTER COLUMNS", list.into_any_element(), theme)
        }
    } else {
        div().into_any_element()
    };

    let schema_section = if let Some(ver) = preferred {
        if ver.schema_properties.is_empty() {
            render_drawer_section(
                "OPENAPI V3 SCHEMA",
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child("No OpenAPI v3 schema properties exposed.")
                    .into_any_element(),
                theme,
            )
        } else {
            let mut list = DescriptionList::horizontal()
                .columns(1)
                .bordered(true)
                .small();
            for prop in &ver.schema_properties {
                let req = if prop.required { " (required)" } else { "" };
                let desc = prop
                    .description
                    .as_deref()
                    .map(|d| format!(" — {d}"))
                    .unwrap_or_default();
                list = list.child(
                    DescriptionItem::new(prop.name.clone())
                        .value(format!("{}{req}{desc}", prop.property_type)),
                );
            }
            render_drawer_section("OPENAPI V3 SCHEMA", list.into_any_element(), theme)
        }
    } else {
        div().into_any_element()
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_4()
        .child(metadata_section)
        .child(versions_section)
        .child(printer_columns_section)
        .child(schema_section)
        .child(render_drawer_kv_badges("LABELS", &crd.labels, "No labels.", theme))
        .child(render_drawer_kv_badges(
            "ANNOTATIONS",
            &crd.annotations,
            "No annotations.",
            theme,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use orbit_core::kubernetes::crds::CrdScope;

    use super::*;
    use crate::components::data_table::SortDirection;

    fn sample_crd(name: &str, group: &str, version: &str, scope: CrdScope, age: &str) -> CrdInfo {
        CrdInfo {
            name: name.to_string(),
            group: group.to_string(),
            kind: "Sample".to_string(),
            plural: "samples".to_string(),
            singular: "sample".to_string(),
            short_names: Vec::new(),
            scope,
            preferred_version: version.to_string(),
            versions: Vec::new(),
            age: age.to_string(),
            created_at: None,
            labels: BTreeMap::new(),
            annotations: BTreeMap::new(),
        }
    }

    #[test]
    fn crd_columns_define_expected_five_columns() {
        let cols = crd_columns();
        let ids: Vec<&str> = cols.iter().map(|c| c.id.as_ref()).collect();
        assert_eq!(ids, vec!["name", "group", "version", "scope", "age"]);
    }

    #[test]
    fn filter_and_sort_crds_sorts_by_age_and_filters() {
        let crds = vec![
            sample_crd("b.example.io", "example.io", "v1", CrdScope::Namespaced, "5d"),
            sample_crd("a.cert.io", "cert.io", "v1beta1", CrdScope::Cluster, "2h"),
        ];
        let sort = SortState {
            column_id: "age".into(),
            direction: SortDirection::Asc,
        };
        let sorted = filter_and_sort_crds(&crds, "", Some(&sort));
        assert_eq!(sorted[0].name, "a.cert.io");

        let filtered = filter_and_sort_crds(&crds, "cert", None);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "a.cert.io");
    }

    #[test]
    fn crds_presentation_mode_handles_forbidden_and_error() {
        let mut state = CrdsState::default();
        assert_eq!(crds_presentation_mode(&state), CrdsPresentationMode::Table);
        state.status = CrdsLoadStatus::Forbidden;
        assert_eq!(
            crds_presentation_mode(&state),
            CrdsPresentationMode::ForbiddenCard
        );
        state.status = CrdsLoadStatus::Error;
        assert_eq!(
            crds_presentation_mode(&state),
            CrdsPresentationMode::ErrorCard
        );
    }
}
