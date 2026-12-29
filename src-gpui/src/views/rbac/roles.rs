use std::cmp::Ordering;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};
use orbit_core::kubernetes::models::{ClusterRoleInfo, RoleInfo};

use crate::components::data_table::{
    DataTableEnhancementCallbacks, SortState, TableColumn, sort_rows_stable,
};
use crate::state::{
    ClusterRolesLoadStatus, ClusterRolesState, NamespaceFilterState, RolesLoadStatus, RolesState,
};
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::rbac::RbacPresentationMode;
use crate::views::{ActionCallback, parse_age_seconds, render_truncated_cell, table_numeric_font};

pub fn role_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("name", "Name")
            .flex_width(1.4, px(160.0))
            .locked(true),
        TableColumn::new("namespace", "Namespace").fixed_width(px(140.0)),
        TableColumn::new("rules", "Rules")
            .fixed_width(px(76.0))
            .right_numeric(),
        TableColumn::new("summary", "Summary").flex_width(2.0, px(200.0)),
        TableColumn::new("age", "Age")
            .fixed_width(px(76.0))
            .right_numeric(),
    ]
}

pub fn cluster_role_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("name", "Name")
            .flex_width(1.6, px(180.0))
            .locked(true),
        TableColumn::new("rules", "Rules")
            .fixed_width(px(76.0))
            .right_numeric(),
        TableColumn::new("summary", "Summary").flex_width(2.2, px(220.0)),
        TableColumn::new("age", "Age")
            .fixed_width(px(76.0))
            .right_numeric(),
    ]
}

pub fn compare_roles_by_col(a: &RoleInfo, b: &RoleInfo, col_id: &str) -> Ordering {
    let tie_break = || {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.namespace.cmp(&b.namespace))
    };

    match col_id {
        "name" => tie_break(),
        "namespace" => a
            .namespace
            .to_ascii_lowercase()
            .cmp(&b.namespace.to_ascii_lowercase())
            .then_with(tie_break),
        "rules" => a.rules.len().cmp(&b.rules.len()).then_with(tie_break),
        "summary" => a
            .rules_summary
            .to_ascii_lowercase()
            .cmp(&b.rules_summary.to_ascii_lowercase())
            .then_with(tie_break),
        "age" => parse_age_seconds(&a.age)
            .cmp(&parse_age_seconds(&b.age))
            .then_with(tie_break),
        _ => tie_break(),
    }
}

pub fn compare_cluster_roles_by_col(
    a: &ClusterRoleInfo,
    b: &ClusterRoleInfo,
    col_id: &str,
) -> Ordering {
    let tie_break = || {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    };

    match col_id {
        "name" => tie_break(),
        "rules" => a.rules.len().cmp(&b.rules.len()).then_with(tie_break),
        "summary" => a
            .rules_summary
            .to_ascii_lowercase()
            .cmp(&b.rules_summary.to_ascii_lowercase())
            .then_with(tie_break),
        "age" => parse_age_seconds(&a.age)
            .cmp(&parse_age_seconds(&b.age))
            .then_with(tie_break),
        _ => tie_break(),
    }
}

fn rules_match_query(rules: &[orbit_core::kubernetes::models::RbacPolicyRule], q: &str) -> bool {
    rules.iter().any(|rule| {
        rule.api_groups
            .iter()
            .any(|g| g.to_ascii_lowercase().contains(q) || (g.is_empty() && "core".contains(q)))
            || rule
                .resources
                .iter()
                .any(|r| r.to_ascii_lowercase().contains(q))
            || rule
                .resource_names
                .iter()
                .any(|n| n.to_ascii_lowercase().contains(q))
            || rule
                .non_resource_urls
                .iter()
                .any(|u| u.to_ascii_lowercase().contains(q))
            || rule.verbs.iter().any(|v| v.to_ascii_lowercase().contains(q))
    })
}

pub fn role_matches_search(role: &RoleInfo, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    q.is_empty()
        || role.name.to_ascii_lowercase().contains(&q)
        || role.namespace.to_ascii_lowercase().contains(&q)
        || role.rules_summary.to_ascii_lowercase().contains(&q)
        || rules_match_query(&role.rules, &q)
}

pub fn cluster_role_matches_search(role: &ClusterRoleInfo, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    q.is_empty()
        || role.name.to_ascii_lowercase().contains(&q)
        || role.rules_summary.to_ascii_lowercase().contains(&q)
        || rules_match_query(&role.rules, &q)
}

pub fn filter_and_sort_roles<'a>(
    items: &'a [RoleInfo],
    namespace_filter: &NamespaceFilterState,
    sort: Option<&SortState>,
) -> Vec<&'a RoleInfo> {
    let ns_filter = namespace_filter.view_filter(crate::navigation::WorkspaceView::Roles);
    let mut rows: Vec<&'a RoleInfo> = items
        .iter()
        .filter(|role| ns_filter.matches_resource_namespace(Some(&role.namespace)))
        .collect();

    if sort.is_some() {
        sort_rows_stable(&mut rows, sort, |a, b, col_id| {
            compare_roles_by_col(a, b, col_id)
        });
    } else {
        rows.sort_by(|a, b| compare_roles_by_col(a, b, "name"));
    }
    rows
}

pub fn filter_and_sort_cluster_roles<'a>(
    items: &'a [ClusterRoleInfo],
    sort: Option<&SortState>,
) -> Vec<&'a ClusterRoleInfo> {
    let mut rows: Vec<&'a ClusterRoleInfo> = items.iter().collect();

    if sort.is_some() {
        sort_rows_stable(&mut rows, sort, |a, b, col_id| {
            compare_cluster_roles_by_col(a, b, col_id)
        });
    } else {
        rows.sort_by(|a, b| compare_cluster_roles_by_col(a, b, "name"));
    }
    rows
}

pub fn roles_empty_message(state: &RolesState) -> &'static str {
    if state.roles.is_empty() {
        "No roles found in this cluster."
    } else {
        "No roles match the current filter."
    }
}

pub fn cluster_roles_empty_message(state: &ClusterRolesState) -> &'static str {
    if state.cluster_roles.is_empty() {
        "No cluster roles found in this cluster."
    } else {
        "No cluster roles match the current filter."
    }
}

pub fn roles_presentation_mode(state: &RolesState) -> RbacPresentationMode {
    if state.status == RolesLoadStatus::Error && state.roles.is_empty() {
        RbacPresentationMode::ErrorCard
    } else {
        RbacPresentationMode::Table
    }
}

pub fn cluster_roles_presentation_mode(state: &ClusterRolesState) -> RbacPresentationMode {
    if state.status == ClusterRolesLoadStatus::Error && state.cluster_roles.is_empty() {
        RbacPresentationMode::ErrorCard
    } else {
        RbacPresentationMode::Table
    }
}

fn render_role_cell(
    row_idx: usize,
    role: &RoleInfo,
    col: &TableColumn,
    theme: &OrbitTheme,
) -> AnyElement {
    match col.id.as_ref() {
        "name" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("role-name"), row_idx as u64),
            role.name.clone(),
            Some(SharedString::from(role.name.clone())),
            theme.text.primary,
            FontWeight::MEDIUM,
            false,
            theme,
        ),
        "namespace" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("role-ns"), row_idx as u64),
            role.namespace.clone(),
            Some(SharedString::from(role.namespace.clone())),
            theme.text.secondary,
            FontWeight::NORMAL,
            false,
            theme,
        ),
        "rules" => apply_text_step(div(), theme.typography.size_sm)
            .w_full()
            .flex()
            .justify_end()
            .font(table_numeric_font(theme))
            .text_color(theme.text.secondary)
            .child(role.rules.len().to_string())
            .into_any_element(),
        "summary" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("role-summary"), row_idx as u64),
            role.rules_summary.clone(),
            Some(SharedString::from(role.rules_summary.clone())),
            theme.text.secondary,
            FontWeight::NORMAL,
            false,
            theme,
        ),
        "age" => apply_text_step(div(), theme.typography.size_sm)
            .w_full()
            .flex()
            .justify_end()
            .font(table_numeric_font(theme))
            .text_color(theme.text.muted)
            .child(role.age.clone())
            .into_any_element(),
        _ => div().into_any_element(),
    }
}

fn render_cluster_role_cell(
    row_idx: usize,
    role: &ClusterRoleInfo,
    col: &TableColumn,
    theme: &OrbitTheme,
) -> AnyElement {
    match col.id.as_ref() {
        "name" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("cr-name"), row_idx as u64),
            role.name.clone(),
            Some(SharedString::from(role.name.clone())),
            theme.text.primary,
            FontWeight::MEDIUM,
            false,
            theme,
        ),
        "rules" => apply_text_step(div(), theme.typography.size_xs)
            .w_full()
            .flex()
            .justify_end()
            .font(table_numeric_font(theme))
            .text_color(theme.text.secondary)
            .child(role.rules.len().to_string())
            .into_any_element(),
        "summary" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("cr-summary"), row_idx as u64),
            role.rules_summary.clone(),
            Some(SharedString::from(role.rules_summary.clone())),
            theme.text.secondary,
            FontWeight::NORMAL,
            false,
            theme,
        ),
        "age" => apply_text_step(div(), theme.typography.size_xs)
            .w_full()
            .flex()
            .justify_end()
            .font(table_numeric_font(theme))
            .text_color(theme.text.muted)
            .child(role.age.clone())
            .into_any_element(),
        _ => div().into_any_element(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_roles_view(
    state: &RolesState,
    namespace_filter: &NamespaceFilterState,
    namespace_control: Option<AnyElement>,
    theme: &OrbitTheme,
    on_sort: impl 'static + Fn(SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_click: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_quick_yaml: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_context_menu: impl 'static
    + Fn(SharedString, &RoleInfo, &MouseDownEvent, &mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    on_add: Option<ActionCallback>,
    enhancements: Option<DataTableEnhancementCallbacks>,
) -> AnyElement {
    let search_query = state.table.filters.search_query.clone();
    let cache_key = crate::state::RowCacheKey::from_table(
        state.data_revision,
        namespace_filter
            .view_filter(crate::navigation::WorkspaceView::Roles)
            .selection_revision,
        &state.table,
        0,
    );
    let filtered_rows = state.row_cache.get_or_compute(cache_key, || {
        filter_and_sort_roles(&state.roles, namespace_filter, state.table.sort.as_ref())
            .into_iter()
            .filter(|role| role_matches_search(role, &search_query))
            .cloned()
            .collect()
    });

    crate::views::rbac::render_rbac_table_view(
        crate::views::rbac::RbacTableViewSpec {
            table_id: "roles-table",
            filter_placeholder: "Filter roles...",
            add_btn_id: "roles-add-btn",
            retry_btn_id: "roles-retry-btn",
            singular: "role",
            plural: "roles",
            error_title: "Unable to Load Roles",
            error_prefix: "Failed to load roles",
            empty_message: roles_empty_message(state),
            is_loading: state.status == RolesLoadStatus::Loading,
            source_is_empty: state.roles.is_empty(),
            presentation_mode: roles_presentation_mode(state),
            error_message: state.error_message.as_deref(),
            rows: filtered_rows,
            columns: role_columns(),
            table: &state.table,
            namespace_control,
        },
        theme,
        |role| format!("{}/{}", role.namespace, role.name),
        render_role_cell,
        on_sort,
        on_row_click,
        on_row_quick_yaml,
        on_row_context_menu,
        on_refresh,
        on_add,
        enhancements,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_cluster_roles_view(
    state: &ClusterRolesState,
    theme: &OrbitTheme,
    on_sort: impl 'static + Fn(SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_click: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_quick_yaml: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_context_menu: impl 'static
    + Fn(SharedString, &ClusterRoleInfo, &MouseDownEvent, &mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    on_add: Option<ActionCallback>,
    enhancements: Option<DataTableEnhancementCallbacks>,
) -> AnyElement {
    let search_query = state.table.filters.search_query.clone();
    let cache_key = crate::state::RowCacheKey::from_table(state.data_revision, 0, &state.table, 0);
    let filtered_rows = state.row_cache.get_or_compute(cache_key, || {
        filter_and_sort_cluster_roles(&state.cluster_roles, state.table.sort.as_ref())
            .into_iter()
            .filter(|role| cluster_role_matches_search(role, &search_query))
            .cloned()
            .collect()
    });

    crate::views::rbac::render_rbac_table_view(
        crate::views::rbac::RbacTableViewSpec {
            table_id: "cluster-roles-table",
            filter_placeholder: "Filter cluster roles...",
            add_btn_id: "cluster-roles-add-btn",
            retry_btn_id: "cluster-roles-retry-btn",
            singular: "cluster role",
            plural: "cluster roles",
            error_title: "Unable to Load ClusterRoles",
            error_prefix: "Failed to load cluster roles",
            empty_message: cluster_roles_empty_message(state),
            is_loading: state.status == ClusterRolesLoadStatus::Loading,
            source_is_empty: state.cluster_roles.is_empty(),
            presentation_mode: cluster_roles_presentation_mode(state),
            error_message: state.error_message.as_deref(),
            rows: filtered_rows,
            columns: cluster_role_columns(),
            table: &state.table,
            namespace_control: None,
        },
        theme,
        |role| role.name.clone(),
        render_cluster_role_cell,
        on_sort,
        on_row_click,
        on_row_quick_yaml,
        on_row_context_menu,
        on_refresh,
        on_add,
        enhancements,
    )
}
