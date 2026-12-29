use std::cmp::Ordering;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};
use orbit_core::kubernetes::models::{ClusterRoleBindingInfo, RoleBindingInfo};

use crate::components::data_table::{
    DataTableEnhancementCallbacks, SortState, TableColumn, sort_rows_stable,
};
use crate::state::{
    ClusterRoleBindingsLoadStatus, ClusterRoleBindingsState, NamespaceFilterState,
    RoleBindingsLoadStatus, RoleBindingsState,
};
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::rbac::RbacPresentationMode;
use crate::views::{ActionCallback, parse_age_seconds, render_truncated_cell, table_numeric_font};

pub fn role_binding_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("name", "Name")
            .flex_width(1.4, px(160.0))
            .locked(true),
        TableColumn::new("namespace", "Namespace").fixed_width(px(140.0)),
        TableColumn::new("role_ref", "Role Ref").flex_width(1.5, px(180.0)),
        TableColumn::new("subjects", "Subjects").fixed_width(px(130.0)),
        TableColumn::new("age", "Age")
            .fixed_width(px(76.0))
            .right_numeric(),
    ]
}

pub fn cluster_role_binding_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("name", "Name")
            .flex_width(1.6, px(180.0))
            .locked(true),
        TableColumn::new("role_ref", "Role Ref").flex_width(1.7, px(200.0)),
        TableColumn::new("subjects", "Subjects").fixed_width(px(140.0)),
        TableColumn::new("age", "Age")
            .fixed_width(px(76.0))
            .right_numeric(),
    ]
}

pub fn format_role_ref_label(kind: &str, name: &str) -> String {
    format!("{kind}/{name}")
}

pub fn compare_role_bindings_by_col(
    a: &RoleBindingInfo,
    b: &RoleBindingInfo,
    col_id: &str,
) -> Ordering {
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
        "role_ref" => format_role_ref_label(&a.role_ref.kind, &a.role_ref.name)
            .to_ascii_lowercase()
            .cmp(&format_role_ref_label(&b.role_ref.kind, &b.role_ref.name).to_ascii_lowercase())
            .then_with(tie_break),
        "subjects" => a
            .subjects
            .len()
            .cmp(&b.subjects.len())
            .then_with(tie_break),
        "age" => parse_age_seconds(&a.age)
            .cmp(&parse_age_seconds(&b.age))
            .then_with(tie_break),
        _ => tie_break(),
    }
}

pub fn compare_cluster_role_bindings_by_col(
    a: &ClusterRoleBindingInfo,
    b: &ClusterRoleBindingInfo,
    col_id: &str,
) -> Ordering {
    let tie_break = || {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    };

    match col_id {
        "name" => tie_break(),
        "role_ref" => format_role_ref_label(&a.role_ref.kind, &a.role_ref.name)
            .to_ascii_lowercase()
            .cmp(&format_role_ref_label(&b.role_ref.kind, &b.role_ref.name).to_ascii_lowercase())
            .then_with(tie_break),
        "subjects" => a
            .subjects
            .len()
            .cmp(&b.subjects.len())
            .then_with(tie_break),
        "age" => parse_age_seconds(&a.age)
            .cmp(&parse_age_seconds(&b.age))
            .then_with(tie_break),
        _ => tie_break(),
    }
}

fn subjects_match_query(subjects: &[orbit_core::kubernetes::models::RbacSubject], q: &str) -> bool {
    subjects.iter().any(|s| {
        s.name.to_ascii_lowercase().contains(q)
            || s.kind.to_ascii_lowercase().contains(q)
            || s.namespace
                .as_deref()
                .is_some_and(|ns| ns.to_ascii_lowercase().contains(q))
    })
}

pub fn role_binding_matches_search(rb: &RoleBindingInfo, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    q.is_empty()
        || rb.name.to_ascii_lowercase().contains(&q)
        || rb.namespace.to_ascii_lowercase().contains(&q)
        || format_role_ref_label(&rb.role_ref.kind, &rb.role_ref.name)
            .to_ascii_lowercase()
            .contains(&q)
        || subjects_match_query(&rb.subjects, &q)
}

pub fn cluster_role_binding_matches_search(crb: &ClusterRoleBindingInfo, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    q.is_empty()
        || crb.name.to_ascii_lowercase().contains(&q)
        || format_role_ref_label(&crb.role_ref.kind, &crb.role_ref.name)
            .to_ascii_lowercase()
            .contains(&q)
        || subjects_match_query(&crb.subjects, &q)
}

pub fn filter_and_sort_role_bindings<'a>(
    items: &'a [RoleBindingInfo],
    namespace_filter: &NamespaceFilterState,
    sort: Option<&SortState>,
) -> Vec<&'a RoleBindingInfo> {
    let ns_filter = namespace_filter.view_filter(crate::navigation::WorkspaceView::RoleBindings);
    let mut rows: Vec<&'a RoleBindingInfo> = items
        .iter()
        .filter(|rb| ns_filter.matches_resource_namespace(Some(&rb.namespace)))
        .collect();

    if sort.is_some() {
        sort_rows_stable(&mut rows, sort, |a, b, col_id| {
            compare_role_bindings_by_col(a, b, col_id)
        });
    } else {
        rows.sort_by(|a, b| compare_role_bindings_by_col(a, b, "name"));
    }
    rows
}

pub fn filter_and_sort_cluster_role_bindings<'a>(
    items: &'a [ClusterRoleBindingInfo],
    sort: Option<&SortState>,
) -> Vec<&'a ClusterRoleBindingInfo> {
    let mut rows: Vec<&'a ClusterRoleBindingInfo> = items.iter().collect();

    if sort.is_some() {
        sort_rows_stable(&mut rows, sort, |a, b, col_id| {
            compare_cluster_role_bindings_by_col(a, b, col_id)
        });
    } else {
        rows.sort_by(|a, b| compare_cluster_role_bindings_by_col(a, b, "name"));
    }
    rows
}

pub fn role_bindings_empty_message(state: &RoleBindingsState) -> &'static str {
    if state.role_bindings.is_empty() {
        "No role bindings found in this cluster."
    } else {
        "No role bindings match the current filter."
    }
}

pub fn cluster_role_bindings_empty_message(state: &ClusterRoleBindingsState) -> &'static str {
    if state.cluster_role_bindings.is_empty() {
        "No cluster role bindings found in this cluster."
    } else {
        "No cluster role bindings match the current filter."
    }
}

pub fn role_bindings_presentation_mode(state: &RoleBindingsState) -> RbacPresentationMode {
    if state.status == RoleBindingsLoadStatus::Error && state.role_bindings.is_empty() {
        RbacPresentationMode::ErrorCard
    } else {
        RbacPresentationMode::Table
    }
}

pub fn cluster_role_bindings_presentation_mode(
    state: &ClusterRoleBindingsState,
) -> RbacPresentationMode {
    if state.status == ClusterRoleBindingsLoadStatus::Error
        && state.cluster_role_bindings.is_empty()
    {
        RbacPresentationMode::ErrorCard
    } else {
        RbacPresentationMode::Table
    }
}

fn render_role_binding_cell(
    row_idx: usize,
    rb: &RoleBindingInfo,
    col: &TableColumn,
    theme: &OrbitTheme,
) -> AnyElement {
    match col.id.as_ref() {
        "name" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("rb-name"), row_idx as u64),
            rb.name.clone(),
            Some(SharedString::from(rb.name.clone())),
            theme.text.primary,
            FontWeight::MEDIUM,
            false,
            theme,
        ),
        "namespace" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("rb-ns"), row_idx as u64),
            rb.namespace.clone(),
            Some(SharedString::from(rb.namespace.clone())),
            theme.text.secondary,
            FontWeight::NORMAL,
            false,
            theme,
        ),
        "role_ref" => {
            let label = format_role_ref_label(&rb.role_ref.kind, &rb.role_ref.name);
            render_truncated_cell(
                ElementId::NamedInteger(SharedString::from("rb-ref"), row_idx as u64),
                label.clone(),
                Some(SharedString::from(label)),
                theme.text.primary,
                FontWeight::NORMAL,
                false,
                theme,
            )
        }
        "subjects" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("rb-subj"), row_idx as u64),
            rb.subjects_summary.clone(),
            Some(SharedString::from(rb.subjects_summary.clone())),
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
            .child(rb.age.clone())
            .into_any_element(),
        _ => div().into_any_element(),
    }
}

fn render_cluster_role_binding_cell(
    row_idx: usize,
    crb: &ClusterRoleBindingInfo,
    col: &TableColumn,
    theme: &OrbitTheme,
) -> AnyElement {
    match col.id.as_ref() {
        "name" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("crb-name"), row_idx as u64),
            crb.name.clone(),
            Some(SharedString::from(crb.name.clone())),
            theme.text.primary,
            FontWeight::MEDIUM,
            false,
            theme,
        ),
        "role_ref" => {
            let label = format_role_ref_label(&crb.role_ref.kind, &crb.role_ref.name);
            render_truncated_cell(
                ElementId::NamedInteger(SharedString::from("crb-ref"), row_idx as u64),
                label.clone(),
                Some(SharedString::from(label)),
                theme.text.primary,
                FontWeight::NORMAL,
                false,
                theme,
            )
        }
        "subjects" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("crb-subj"), row_idx as u64),
            crb.subjects_summary.clone(),
            Some(SharedString::from(crb.subjects_summary.clone())),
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
            .child(crb.age.clone())
            .into_any_element(),
        _ => div().into_any_element(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_role_bindings_view(
    state: &RoleBindingsState,
    namespace_filter: &NamespaceFilterState,
    namespace_control: Option<AnyElement>,
    theme: &OrbitTheme,
    on_sort: impl 'static + Fn(SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_click: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_quick_yaml: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_context_menu: impl 'static
    + Fn(SharedString, &RoleBindingInfo, &MouseDownEvent, &mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    on_add: Option<ActionCallback>,
    enhancements: Option<DataTableEnhancementCallbacks>,
) -> AnyElement {
    let search_query = state.table.filters.search_query.clone();
    let cache_key = crate::state::RowCacheKey::from_table(
        state.data_revision,
        namespace_filter
            .view_filter(crate::navigation::WorkspaceView::RoleBindings)
            .selection_revision,
        &state.table,
        0,
    );
    let filtered_rows = state.row_cache.get_or_compute(cache_key, || {
        filter_and_sort_role_bindings(
            &state.role_bindings,
            namespace_filter,
            state.table.sort.as_ref(),
        )
        .into_iter()
        .filter(|rb| role_binding_matches_search(rb, &search_query))
        .cloned()
        .collect()
    });

    crate::views::rbac::render_rbac_table_view(
        crate::views::rbac::RbacTableViewSpec {
            table_id: "role-bindings-table",
            filter_placeholder: "Filter role bindings...",
            add_btn_id: "role-bindings-add-btn",
            retry_btn_id: "role-bindings-retry-btn",
            singular: "role binding",
            plural: "role bindings",
            error_title: "Unable to Load RoleBindings",
            error_prefix: "Failed to load role bindings",
            empty_message: role_bindings_empty_message(state),
            is_loading: state.status == RoleBindingsLoadStatus::Loading,
            source_is_empty: state.role_bindings.is_empty(),
            presentation_mode: role_bindings_presentation_mode(state),
            error_message: state.error_message.as_deref(),
            rows: filtered_rows,
            columns: role_binding_columns(),
            table: &state.table,
            namespace_control,
        },
        theme,
        |rb| format!("{}/{}", rb.namespace, rb.name),
        render_role_binding_cell,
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
pub fn render_cluster_role_bindings_view(
    state: &ClusterRoleBindingsState,
    theme: &OrbitTheme,
    on_sort: impl 'static + Fn(SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_click: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_quick_yaml: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_context_menu: impl 'static
    + Fn(SharedString, &ClusterRoleBindingInfo, &MouseDownEvent, &mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    on_add: Option<ActionCallback>,
    enhancements: Option<DataTableEnhancementCallbacks>,
) -> AnyElement {
    let search_query = state.table.filters.search_query.clone();
    let cache_key = crate::state::RowCacheKey::from_table(state.data_revision, 0, &state.table, 0);
    let filtered_rows = state.row_cache.get_or_compute(cache_key, || {
        filter_and_sort_cluster_role_bindings(&state.cluster_role_bindings, state.table.sort.as_ref())
            .into_iter()
            .filter(|crb| cluster_role_binding_matches_search(crb, &search_query))
            .cloned()
            .collect()
    });

    crate::views::rbac::render_rbac_table_view(
        crate::views::rbac::RbacTableViewSpec {
            table_id: "cluster-role-bindings-table",
            filter_placeholder: "Filter cluster role bindings...",
            add_btn_id: "cluster-role-bindings-add-btn",
            retry_btn_id: "cluster-role-bindings-retry-btn",
            singular: "cluster role binding",
            plural: "cluster role bindings",
            error_title: "Unable to Load ClusterRoleBindings",
            error_prefix: "Failed to load cluster role bindings",
            empty_message: cluster_role_bindings_empty_message(state),
            is_loading: state.status == ClusterRoleBindingsLoadStatus::Loading,
            source_is_empty: state.cluster_role_bindings.is_empty(),
            presentation_mode: cluster_role_bindings_presentation_mode(state),
            error_message: state.error_message.as_deref(),
            rows: filtered_rows,
            columns: cluster_role_binding_columns(),
            table: &state.table,
            namespace_control: None,
        },
        theme,
        |crb| crb.name.clone(),
        render_cluster_role_binding_cell,
        on_sort,
        on_row_click,
        on_row_quick_yaml,
        on_row_context_menu,
        on_refresh,
        on_add,
        enhancements,
    )
}
