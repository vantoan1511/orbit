pub mod bindings;
pub mod drawer;
pub mod roles;
pub mod service_accounts;

pub use bindings::*;
pub use drawer::*;
pub use roles::*;
pub use service_accounts::*;

use std::rc::Rc;

use gpui::{AnyElement, App, ClickEvent, IntoElement as _, MouseDownEvent, SharedString, Window};
use lucide_icons::Icon;
use orbit_core::kubernetes::models::{RbacRoleRef, RbacSubject};

use crate::components::{
    ContextMenuEntry, ContextMenuItem, DataTableCallbacks, DataTableEnhancementCallbacks,
    DataTableState, ResourceDrawerTarget, TableColumn, render_enhanced_data_table,
};
use crate::theme::OrbitTheme;
use crate::views::{
    ActionCallback, render_add_resource_button, render_resource_error_banner,
    render_resource_error_state, render_resource_table_layout, render_resource_view_header,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RbacPresentationMode {
    Table,
    ErrorCard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RbacVerbRisk {
    Danger,
    Warning,
    ReadOnly,
}

pub fn classify_rbac_verb(verb: &str) -> RbacVerbRisk {
    match verb.trim().to_ascii_lowercase().as_str() {
        "*" | "delete" | "deletecollection" | "escalate" | "bind" | "impersonate" => {
            RbacVerbRisk::Danger
        }
        "create" | "patch" | "update" => RbacVerbRisk::Warning,
        _ => RbacVerbRisk::ReadOnly,
    }
}

pub fn resolve_role_ref_drawer_target(
    role_ref: &RbacRoleRef,
    binding_namespace: Option<&str>,
) -> Option<ResourceDrawerTarget> {
    let name = role_ref.name.trim();
    if name.is_empty() {
        return None;
    }
    match role_ref.kind.as_str() {
        "Role" => {
            let ns = binding_namespace.map(str::trim).filter(|s| !s.is_empty())?;
            Some(ResourceDrawerTarget::Role {
                name: name.to_string(),
                namespace: ns.to_string(),
            })
        }
        "ClusterRole" => Some(ResourceDrawerTarget::ClusterRole {
            name: name.to_string(),
        }),
        _ => None,
    }
}

pub fn resolve_subject_drawer_target(
    subject: &RbacSubject,
    binding_namespace: Option<&str>,
) -> Option<ResourceDrawerTarget> {
    if subject.kind != "ServiceAccount" {
        return None;
    }
    let name = subject.name.trim();
    if name.is_empty() {
        return None;
    }
    let ns = subject
        .namespace
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| binding_namespace.map(str::trim).filter(|s| !s.is_empty()))?;
    Some(ResourceDrawerTarget::ServiceAccount {
        name: name.to_string(),
        namespace: ns.to_string(),
    })
}

#[allow(clippy::too_many_arguments)]
pub fn build_rbac_context_menu_entries(
    namespace: Option<&str>,
    on_copy_name: ActionCallback,
    on_filter_namespace: Option<ActionCallback>,
    on_refresh: ActionCallback,
    on_view_details: ActionCallback,
    on_view_yaml: ActionCallback,
    on_edit: ActionCallback,
    on_clone: ActionCallback,
    on_delete: ActionCallback,
) -> Vec<ContextMenuEntry> {
    let mut entries = vec![ContextMenuEntry::Item(
        ContextMenuItem::new("copy-name", "Copy Name")
            .icon(Icon::Copy)
            .on_select(move |w, cx| on_copy_name(w, cx)),
    )];

    if let (Some(ns), Some(filter_cb)) = (namespace, on_filter_namespace) {
        entries.push(ContextMenuEntry::Item(
            ContextMenuItem::new("filter-ns", format!("Filter Namespace '{ns}'"))
                .icon(Icon::Filter)
                .on_select(move |w, cx| filter_cb(w, cx)),
        ));
    }

    entries.push(ContextMenuEntry::Item(
        ContextMenuItem::new("refresh", "Refresh")
            .icon(Icon::RefreshCw)
            .on_select(move |w, cx| on_refresh(w, cx)),
    ));
    entries.push(ContextMenuEntry::Separator);
    entries.push(ContextMenuEntry::Item(
        ContextMenuItem::new("view-details", "View Details")
            .icon(Icon::Eye)
            .on_select(move |w, cx| on_view_details(w, cx)),
    ));
    entries.push(ContextMenuEntry::Item(
        ContextMenuItem::new("view-yaml", "View YAML")
            .icon(Icon::FileCode)
            .on_select(move |w, cx| on_view_yaml(w, cx)),
    ));
    entries.push(ContextMenuEntry::Item(
        ContextMenuItem::new("edit", "Edit")
            .icon(Icon::Pencil)
            .on_select(move |w, cx| on_edit(w, cx)),
    ));
    entries.push(crate::views::clone_context_menu_entry(move |w, cx| {
        on_clone(w, cx)
    }));
    entries.push(ContextMenuEntry::Separator);
    entries.push(ContextMenuEntry::Item(
        ContextMenuItem::new("delete", "Delete")
            .icon(Icon::Trash2)
            .danger(true)
            .on_select(move |w, cx| on_delete(w, cx)),
    ));
    entries
}

pub type DrawerNavigateCallback = std::rc::Rc<dyn Fn(ResourceDrawerTarget, &mut Window, &mut App)>;

pub fn format_rbac_count(visible: usize, total: usize, singular: &str, plural: &str) -> String {
    if visible != total {
        format!("{visible} of {total} {plural}")
    } else if visible == 1 {
        format!("1 {singular}")
    } else {
        format!("{visible} {plural}")
    }
}

pub struct RbacTableViewSpec<'a, T: Clone + 'static> {
    pub table_id: &'static str,
    pub filter_placeholder: &'static str,
    pub add_btn_id: &'static str,
    pub retry_btn_id: &'static str,
    pub singular: &'static str,
    pub plural: &'static str,
    pub error_title: &'static str,
    pub error_prefix: &'static str,
    pub empty_message: &'a str,
    pub is_loading: bool,
    pub source_total: usize,
    pub presentation_mode: RbacPresentationMode,
    pub error_message: Option<&'a str>,
    pub rows: Rc<Vec<T>>,
    pub columns: Vec<TableColumn>,
    pub table: &'a DataTableState,
    pub namespace_control: Option<AnyElement>,
}

#[allow(clippy::too_many_arguments)]
pub fn render_rbac_table_view<T: Clone + 'static>(
    spec: RbacTableViewSpec<'_, T>,
    theme: &OrbitTheme,
    row_key_fn: impl 'static + Fn(&T) -> String,
    render_cell: impl 'static + Fn(usize, &T, &TableColumn, &OrbitTheme) -> AnyElement,
    on_sort: impl 'static + Fn(SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_click: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_quick_yaml: impl 'static + Fn(usize, SharedString, &ClickEvent, &mut Window, &mut App),
    on_row_context_menu: impl 'static + Fn(SharedString, &T, &MouseDownEvent, &mut Window, &mut App),
    on_refresh: impl 'static + Fn(&mut Window, &mut App),
    on_add: Option<ActionCallback>,
    enhancements: Option<DataTableEnhancementCallbacks>,
) -> AnyElement {
    let visible_count = spec.rows.len();
    let on_refresh_rc: ActionCallback = Rc::new(on_refresh);
    let count_label = format_rbac_count(visible_count, spec.source_total, spec.singular, spec.plural);
    let add_button = render_add_resource_button(
        spec.add_btn_id,
        on_add.is_none(),
        on_add.unwrap_or_else(|| Rc::new(|_, _| {})),
    );
    let header =
        render_resource_view_header(count_label, spec.namespace_control, Some(add_button), theme);

    let error_banner = if spec.presentation_mode == RbacPresentationMode::Table {
        spec.error_message.map(|message| {
            render_resource_error_banner(
                spec.retry_btn_id,
                format!("{}: {message}", spec.error_prefix),
                spec.is_loading,
                theme,
                on_refresh_rc.clone(),
            )
        })
    } else {
        None
    };

    let body = match spec.presentation_mode {
        RbacPresentationMode::ErrorCard => {
            let message = spec.error_message.unwrap_or("Unknown error").to_string();
            render_resource_error_state(
                spec.retry_btn_id,
                spec.error_title,
                message,
                spec.is_loading,
                theme,
                on_refresh_rc,
            )
        }
        RbacPresentationMode::Table => {
            let mut table_state = spec.table.clone();
            let source_is_empty = spec.source_total == 0;
            table_state.loading = spec.is_loading && source_is_empty;
            table_state.refreshing = spec.is_loading && !source_is_empty;
            table_state.empty_message = SharedString::from(spec.empty_message);

            let key_rows = spec.rows.clone();
            let cell_rows = spec.rows.clone();
            let ctx_rows = spec.rows;
            let has_table_filters = !spec.table.filters.search_query.trim().is_empty();
            let empty_action = crate::views::build_empty_state_action(
                has_table_filters,
                enhancements
                    .as_ref()
                    .map(|e| e.toolbar.on_clear_filters.clone()),
                on_refresh_rc,
            );
            let callbacks = DataTableCallbacks::new(
                move |idx| key_rows.get(idx).map(&row_key_fn).unwrap_or_default(),
                move |idx, col, col_theme| {
                    cell_rows
                        .get(idx)
                        .map(|item| render_cell(idx, item, col, col_theme))
                        .unwrap_or_else(|| gpui::div().into_any_element())
                },
            )
            .on_sort(on_sort)
            .on_row_click(on_row_click)
            .on_row_quick_yaml(on_row_quick_yaml)
            .on_row_context_menu(move |idx, row_key, event, window, cx| {
                if let Some(item) = ctx_rows.get(idx) {
                    on_row_context_menu(row_key, item, event, window, cx);
                }
            })
            .on_empty_action(empty_action);

            render_enhanced_data_table(
                spec.table_id,
                spec.filter_placeholder,
                &[],
                &spec.columns,
                visible_count,
                &table_state,
                theme,
                callbacks,
                enhancements,
            )
        }
    };

    render_resource_table_layout(header, None, error_banner, body)
}

#[cfg(test)]
#[path = "../tests/rbac.rs"]
mod tests;
