pub mod bindings;
pub mod drawer;
pub mod roles;
pub mod service_accounts;

pub use bindings::*;
pub use drawer::*;
pub use roles::*;
pub use service_accounts::*;

use gpui::{App, Window};
use lucide_icons::Icon;
use orbit_core::kubernetes::models::{RbacRoleRef, RbacSubject};

use crate::components::{ContextMenuEntry, ContextMenuItem, ResourceDrawerTarget};
use crate::views::ActionCallback;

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

#[cfg(test)]
#[path = "../tests/rbac.rs"]
mod tests;
