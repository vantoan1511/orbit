use std::cmp::Ordering;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};
use orbit_core::kubernetes::models::ServiceAccountInfo;

use crate::components::data_table::{
    DataTableEnhancementCallbacks, SortState, TableColumn, sort_rows_stable,
};
use crate::state::{NamespaceFilterState, ServiceAccountsLoadStatus, ServiceAccountsState};
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::rbac::RbacPresentationMode;
use crate::views::{ActionCallback, parse_age_seconds, render_truncated_cell, table_numeric_font};

pub fn service_account_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("name", "Name")
            .flex_width(1.6, px(160.0))
            .locked(true),
        TableColumn::new("namespace", "Namespace").fixed_width(px(140.0)),
        TableColumn::new("secrets", "Secrets")
            .fixed_width(px(90.0))
            .right_numeric(),
        TableColumn::new("image_pull_secrets", "Image Pull Secrets")
            .fixed_width(px(140.0))
            .right_numeric(),
        TableColumn::new("age", "Age")
            .fixed_width(px(76.0))
            .right_numeric(),
    ]
}

pub fn compare_service_accounts_by_col(
    a: &ServiceAccountInfo,
    b: &ServiceAccountInfo,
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
        "secrets" => a.secrets.len().cmp(&b.secrets.len()).then_with(tie_break),
        "image_pull_secrets" => a
            .image_pull_secrets
            .len()
            .cmp(&b.image_pull_secrets.len())
            .then_with(tie_break),
        "age" => parse_age_seconds(&a.age)
            .cmp(&parse_age_seconds(&b.age))
            .then_with(tie_break),
        _ => tie_break(),
    }
}

pub fn service_account_matches_search(sa: &ServiceAccountInfo, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    q.is_empty()
        || sa.name.to_ascii_lowercase().contains(&q)
        || sa.namespace.to_ascii_lowercase().contains(&q)
        || sa
            .secrets
            .iter()
            .any(|s| s.to_ascii_lowercase().contains(&q))
        || sa
            .image_pull_secrets
            .iter()
            .any(|s| s.to_ascii_lowercase().contains(&q))
}

pub fn filter_and_sort_service_accounts<'a>(
    items: &'a [ServiceAccountInfo],
    namespace_filter: &NamespaceFilterState,
    sort: Option<&SortState>,
) -> Vec<&'a ServiceAccountInfo> {
    let ns_filter = namespace_filter.view_filter(crate::navigation::WorkspaceView::ServiceAccounts);
    let mut rows: Vec<&'a ServiceAccountInfo> = items
        .iter()
        .filter(|sa| ns_filter.matches_resource_namespace(Some(&sa.namespace)))
        .collect();

    if sort.is_some() {
        sort_rows_stable(&mut rows, sort, |a, b, col_id| {
            compare_service_accounts_by_col(a, b, col_id)
        });
    } else {
        rows.sort_by(|a, b| compare_service_accounts_by_col(a, b, "name"));
    }
    rows
}

pub fn service_accounts_empty_message(state: &ServiceAccountsState) -> &'static str {
    if state.service_accounts.is_empty() {
        "No service accounts found in this cluster."
    } else {
        "No service accounts match the current filter."
    }
}

pub fn service_accounts_presentation_mode(state: &ServiceAccountsState) -> RbacPresentationMode {
    if state.status == ServiceAccountsLoadStatus::Error && state.service_accounts.is_empty() {
        RbacPresentationMode::ErrorCard
    } else {
        RbacPresentationMode::Table
    }
}

fn render_service_account_cell(
    row_idx: usize,
    sa: &ServiceAccountInfo,
    col: &TableColumn,
    theme: &OrbitTheme,
) -> AnyElement {
    match col.id.as_ref() {
        "name" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("sa-name"), row_idx as u64),
            sa.name.clone(),
            Some(SharedString::from(sa.name.clone())),
            theme.text.primary,
            FontWeight::MEDIUM,
            false,
            theme,
        ),
        "namespace" => render_truncated_cell(
            ElementId::NamedInteger(SharedString::from("sa-ns"), row_idx as u64),
            sa.namespace.clone(),
            Some(SharedString::from(sa.namespace.clone())),
            theme.text.secondary,
            FontWeight::NORMAL,
            false,
            theme,
        ),
        "secrets" => apply_text_step(div(), theme.typography.size_xs)
            .w_full()
            .flex()
            .justify_end()
            .font(table_numeric_font(theme))
            .text_color(theme.text.secondary)
            .child(sa.secrets.len().to_string())
            .into_any_element(),
        "image_pull_secrets" => apply_text_step(div(), theme.typography.size_xs)
            .w_full()
            .flex()
            .justify_end()
            .font(table_numeric_font(theme))
            .text_color(theme.text.secondary)
            .child(sa.image_pull_secrets.len().to_string())
            .into_any_element(),
        "age" => apply_text_step(div(), theme.typography.size_xs)
            .w_full()
            .flex()
            .justify_end()
            .font(table_numeric_font(theme))
            .text_color(theme.text.muted)
            .child(sa.age.clone())
            .into_any_element(),
        _ => div().into_any_element(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_service_accounts_view(
    state: &ServiceAccountsState,
    namespace_filter: &NamespaceFilterState,
    namespace_control: Option<AnyElement>,
    theme: &OrbitTheme,
    on_sort: impl 'static + Fn(SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_click: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_quick_yaml: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_context_menu: impl 'static
    + Fn(SharedString, &ServiceAccountInfo, &MouseDownEvent, &mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    on_add: Option<ActionCallback>,
    enhancements: Option<DataTableEnhancementCallbacks>,
) -> AnyElement {
    let search_query = state.table.filters.search_query.clone();
    let cache_key = crate::state::RowCacheKey::from_table(
        state.data_revision,
        namespace_filter
            .view_filter(crate::navigation::WorkspaceView::ServiceAccounts)
            .selection_revision,
        &state.table,
        0,
    );
    let filtered_rows = state.row_cache.get_or_compute(cache_key, || {
        filter_and_sort_service_accounts(
            &state.service_accounts,
            namespace_filter,
            state.table.sort.as_ref(),
        )
        .into_iter()
        .filter(|sa| service_account_matches_search(sa, &search_query))
        .cloned()
        .collect()
    });

    crate::views::rbac::render_rbac_table_view(
        crate::views::rbac::RbacTableViewSpec {
            table_id: "service-accounts-table",
            filter_placeholder: "Filter service accounts...",
            add_btn_id: "service-accounts-add-btn",
            retry_btn_id: "service-accounts-retry-btn",
            singular: "service account",
            plural: "service accounts",
            error_title: "Unable to Load ServiceAccounts",
            error_prefix: "Failed to load service accounts",
            empty_message: service_accounts_empty_message(state),
            is_loading: state.status == ServiceAccountsLoadStatus::Loading,
            source_is_empty: state.service_accounts.is_empty(),
            presentation_mode: service_accounts_presentation_mode(state),
            error_message: state.error_message.as_deref(),
            rows: filtered_rows,
            columns: service_account_columns(),
            table: &state.table,
            namespace_control,
        },
        theme,
        |sa| format!("{}/{}", sa.namespace, sa.name),
        render_service_account_cell,
        on_sort,
        on_row_click,
        on_row_quick_yaml,
        on_row_context_menu,
        on_refresh,
        on_add,
        enhancements,
    )
}
