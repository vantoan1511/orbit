use std::rc::Rc;

use gpui::{AnyElement, App, Context, SharedString, Window, div, prelude::*};

use crate::app::OrbitShell;
use crate::components::resource_drawer::{
    ResourceDrawerTabDef, ResourceDrawerTabId, ResourceDrawerTarget,
};
use crate::theme::OrbitTheme;
use crate::views;

use super::drawer_content::DrawerTargetContent;

impl OrbitShell {
    fn assemble_rbac_drawer_content(
        &self,
        target: &ResourceDrawerTarget,
        age: &str,
        overview_body: impl FnOnce() -> AnyElement,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> DrawerTargetContent {
        let kind = target.kind();
        let name = target.name();
        let namespace = target.namespace();
        let matched_events: Vec<&orbit_core::kubernetes::models::EventInfo> = self
            .drawer
            .events
            .iter()
            .filter(|ev| {
                ev.object_kind.eq_ignore_ascii_case(kind)
                    && ev.object_name == name
                    && namespace.is_none_or(|ns| ev.namespace == ns)
            })
            .collect();

        let tabs = vec![
            ResourceDrawerTabDef {
                id: ResourceDrawerTabId::Overview,
                label: SharedString::from("Overview"),
                badge: None,
            },
            ResourceDrawerTabDef {
                id: ResourceDrawerTabId::Events,
                label: SharedString::from("Events"),
                badge: self.events_tab_badge(matched_events.len()),
            },
            ResourceDrawerTabDef {
                id: ResourceDrawerTabId::Yaml,
                label: SharedString::from("YAML"),
                badge: None,
            },
        ];

        let yaml_key = match namespace {
            Some(ns) => format!("{ns}/{name}"),
            None => format!("{kind}/{name}"),
        };

        let body = match self.drawer.active_tab {
            ResourceDrawerTabId::Overview => overview_body(),
            ResourceDrawerTabId::Events => views::rbac::render_rbac_drawer_events(
                &matched_events,
                self.drawer.events_status,
                self.drawer.events_error.as_deref(),
                Some(self.drawer_events_refresh_callback(cx)),
                theme,
            ),
            ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(yaml_key, theme, cx),
            ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                div().into_any_element()
            }
        };

        (
            SharedString::from(name.to_string()),
            SharedString::from(kind),
            namespace.map(|ns| SharedString::from(ns.to_string())),
            Some(SharedString::from(age.to_string())),
            None,
            tabs,
            body,
        )
    }

    pub(super) fn build_rbac_drawer_content(
        &self,
        target: &ResourceDrawerTarget,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> Option<DrawerTargetContent> {
        let on_navigate = {
            let entity = cx.entity().downgrade();
            Rc::new(
                move |next_target: ResourceDrawerTarget, _w: &mut Window, cx: &mut App| {
                    let _ = entity.update(cx, |shell, cx| {
                        shell.navigate_drawer_to_related_target(next_target, cx);
                    });
                },
            )
        };

        match target {
            ResourceDrawerTarget::ServiceAccount { name, namespace } => {
                let sa = self
                    .resources
                    .list_views
                    .service_accounts
                    .service_accounts
                    .iter()
                    .find(|item| item.name == *name && item.namespace == *namespace)?;
                Some(self.assemble_rbac_drawer_content(
                    target,
                    &sa.age,
                    || views::rbac::render_service_account_drawer_overview(sa, theme),
                    theme,
                    cx,
                ))
            }
            ResourceDrawerTarget::Role { name, namespace } => {
                let role = self
                    .resources
                    .list_views
                    .roles
                    .roles
                    .iter()
                    .find(|item| item.name == *name && item.namespace == *namespace)?;
                Some(self.assemble_rbac_drawer_content(
                    target,
                    &role.age,
                    || views::rbac::render_role_drawer_overview(role, theme),
                    theme,
                    cx,
                ))
            }
            ResourceDrawerTarget::RoleBinding { name, namespace } => {
                let rb = self
                    .resources
                    .list_views
                    .role_bindings
                    .role_bindings
                    .iter()
                    .find(|item| item.name == *name && item.namespace == *namespace)?;
                Some(self.assemble_rbac_drawer_content(
                    target,
                    &rb.age,
                    || views::rbac::render_role_binding_drawer_overview(rb, on_navigate, theme),
                    theme,
                    cx,
                ))
            }
            ResourceDrawerTarget::ClusterRole { name } => {
                let cr = self
                    .resources
                    .list_views
                    .cluster_roles
                    .cluster_roles
                    .iter()
                    .find(|item| item.name == *name)?;
                Some(self.assemble_rbac_drawer_content(
                    target,
                    &cr.age,
                    || views::rbac::render_cluster_role_drawer_overview(cr, theme),
                    theme,
                    cx,
                ))
            }
            ResourceDrawerTarget::ClusterRoleBinding { name } => {
                let crb = self
                    .resources
                    .list_views
                    .cluster_role_bindings
                    .cluster_role_bindings
                    .iter()
                    .find(|item| item.name == *name)?;
                Some(self.assemble_rbac_drawer_content(
                    target,
                    &crb.age,
                    || {
                        views::rbac::render_cluster_role_binding_drawer_overview(
                            crb,
                            on_navigate,
                            theme,
                        )
                    },
                    theme,
                    cx,
                ))
            }
            _ => None,
        }
    }
}
