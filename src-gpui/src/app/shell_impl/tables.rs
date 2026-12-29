use gpui::component::input::InputState;
use gpui::{Context, DismissEvent, Entity, Focusable, Pixels, Point, Window, div, prelude::*};

use super::super::*;
use crate::components::{
    ContextMenuEntry, build_popup_menu, focus_text_input, set_text_input_value,
};
use crate::navigation::WorkspaceView;
use crate::state::ClusterBridgeCommand;
use crate::theme::OrbitTheme;

impl OrbitShell {
    pub(crate) fn open_context_menu(
        &mut self,
        anchor: Point<Pixels>,
        entries: Vec<ContextMenuEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        let previous_focus = window
            .focused(cx)
            .or_else(|| Some(self.focus_handle.clone()));
        let menu = build_popup_menu(&entries, previous_focus.clone(), window, cx);
        let menu_focus = menu.focus_handle(cx);
        let subscription =
            cx.subscribe_in(&menu, window, |shell, _, _: &DismissEvent, window, cx| {
                shell.dismiss_context_menu_and_restore_focus(window, cx);
                cx.notify();
            });
        menu_focus.focus(window, cx);
        self.context_menu
            .open_with_menu(anchor, menu, previous_focus, subscription);
        cx.notify();
    }

    pub(crate) fn dismiss_context_menu(&mut self) {
        self.context_menu.close();
    }

    pub(crate) fn dismiss_context_menu_and_restore_focus(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu.close_and_restore_focus(window, cx);
    }

    pub(crate) fn active_namespaced_view(&self) -> Option<WorkspaceView> {
        match self.tabs.active_tab() {
            Some(crate::navigation::WorkspaceTab::View(view))
                if view.supports_namespace_filter() =>
            {
                Some(view)
            }
            Some(crate::navigation::WorkspaceTab::CustomResource(target))
                if target.spec.scope == orbit_core::kubernetes::crds::CrdScope::Namespaced =>
            {
                Some(WorkspaceView::CustomResourceDefinitions)
            }
            _ => None,
        }
    }

    pub(crate) fn reset_page_for_view(&mut self, view: WorkspaceView) {
        if let Some((_, table)) = self.table_mut_for_view(view) {
            table.reset_page();
        }
    }

    pub(crate) fn apply_namespace_selection_change(
        &mut self,
        view: WorkspaceView,
        updated: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(namespaces) = updated
            && let Some(cluster_id) = self.resources.namespaces.cluster_id.clone()
        {
            self.dispatch_command(ClusterBridgeCommand::SaveNamespaceSelection {
                cluster_id: cluster_id.clone(),
                view_id: view.id().to_string(),
                namespaces: namespaces.clone(),
            });
            if view == WorkspaceView::HelmReleases {
                let next_ns = if namespaces.is_empty() {
                    None
                } else {
                    Some(namespaces)
                };
                if self
                    .resources
                    .helm_releases
                    .needs_reload_for_namespaces(next_ns.as_deref())
                {
                    let cmd = self
                        .resources
                        .helm_releases
                        .begin_load_for_cluster(&cluster_id, next_ns);
                    self.dispatch_command(cmd);
                }
            }
        }
        self.reset_page_for_view(view);
        cx.notify();
    }

    pub(crate) fn filter_by_namespace_for_view(
        &mut self,
        view: WorkspaceView,
        ns: &str,
        cx: &mut Context<Self>,
    ) {
        if ns.is_empty() || !view.supports_namespace_filter() {
            return;
        }
        let updated = self
            .resources
            .namespaces
            .set_single_namespace_for_view(view, ns);
        self.apply_namespace_selection_change(view, updated, cx);
    }

    pub(crate) fn hydrate_exemplar_tables(&mut self) {
        let cluster_id = self.state.active_cluster_id.as_deref();
        self.resources.pods.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::pods::pod_columns(),
        );
        self.resources.deployments.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::deployments::deployment_columns(),
        );
        self.resources.daemonsets.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::daemonsets::daemonset_columns(),
        );
        self.resources.statefulsets.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::statefulsets::statefulset_columns(),
        );
        self.resources.replicasets.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::replicasets::replicaset_columns(),
        );
        self.resources.jobs.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::jobs::job_columns(),
        );
        self.resources.cronjobs.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::cronjobs::cronjob_columns(),
        );
        self.resources.list_views.hpas.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::hpas::hpa_columns(),
        );
        self.resources.nodes.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::nodes::node_columns(),
        );
        self.resources.services.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::services::service_columns(),
        );
        self.resources.events.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::events::event_columns(),
        );
        self.resources.ingresses.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::ingresses::ingress_columns(),
        );
        self.resources.configmaps.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::configmaps::configmap_columns(),
        );
        self.resources.secrets.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::secrets::secret_columns(),
        );
        self.resources.persistent_volumes.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::persistent_volumes::persistent_volume_columns(),
        );
        self.resources
            .persistent_volume_claims
            .hydrate_table_preferences(
                cluster_id,
                &self.table_preferences,
                &views::persistent_volume_claims::persistent_volume_claim_columns(),
            );
        self.resources
            .list_views
            .storage_classes
            .hydrate_table_preferences(
                cluster_id,
                &self.table_preferences,
                &views::storage_classes::storage_class_columns(),
            );
        self.resources.network_policies.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::network_policies::network_policy_columns(),
        );
        self.resources.pod_security.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::pod_security::pod_security_columns(),
        );
        self.resources
            .list_views
            .security_overview
            .hydrate_table_preferences(
                cluster_id,
                &self.table_preferences,
                &views::security_overview::security_policy_columns(),
            );
        self.resources
            .list_views
            .admission_webhooks
            .hydrate_table_preferences(
                cluster_id,
                &self.table_preferences,
                &views::admission_webhooks::admission_webhook_columns(),
            );
        self.resources.namespaces_view.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::namespaces::namespace_columns(),
        );
        self.resources.resource_quotas.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::resource_quotas::resource_quota_columns(),
        );
        self.resources.crds.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::crds::crd_columns(),
        );
        self.resources.port_forwards.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::port_forward::port_forward_columns(),
        );
        self.resources.helm_releases.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::helm_releases::helm_release_columns(),
        );
        self.resources
            .list_views
            .service_accounts
            .hydrate_table_preferences(
                cluster_id,
                &self.table_preferences,
                &views::rbac::service_account_columns(),
            );
        self.resources
            .list_views
            .roles
            .hydrate_table_preferences(
                cluster_id,
                &self.table_preferences,
                &views::rbac::role_columns(),
            );
        self.resources
            .list_views
            .role_bindings
            .hydrate_table_preferences(
                cluster_id,
                &self.table_preferences,
                &views::rbac::role_binding_columns(),
            );
        self.resources
            .list_views
            .cluster_roles
            .hydrate_table_preferences(
                cluster_id,
                &self.table_preferences,
                &views::rbac::cluster_role_columns(),
            );
        self.resources
            .list_views
            .cluster_role_bindings
            .hydrate_table_preferences(
                cluster_id,
                &self.table_preferences,
                &views::rbac::cluster_role_binding_columns(),
            );
    }

    pub(crate) fn exemplar_table_mut(
        &mut self,
        view: WorkspaceView,
    ) -> Option<(
        &'static str,
        &mut crate::components::DataTableState,
        Vec<crate::components::TableColumn>,
    )> {
        match view {
            WorkspaceView::Pods => Some((
                "pods",
                &mut self.resources.pods.table,
                views::pods::pod_columns(),
            )),
            WorkspaceView::Deployments => Some((
                "deployments",
                &mut self.resources.deployments.table,
                views::deployments::deployment_columns(),
            )),
            WorkspaceView::DaemonSets => Some((
                "daemonsets",
                &mut self.resources.daemonsets.table,
                views::daemonsets::daemonset_columns(),
            )),
            WorkspaceView::StatefulSets => Some((
                "statefulsets",
                &mut self.resources.statefulsets.table,
                views::statefulsets::statefulset_columns(),
            )),
            WorkspaceView::ReplicaSets => Some((
                "replicasets",
                &mut self.resources.replicasets.table,
                views::replicasets::replicaset_columns(),
            )),
            WorkspaceView::Jobs => Some((
                "jobs",
                &mut self.resources.jobs.table,
                views::jobs::job_columns(),
            )),
            WorkspaceView::CronJobs => Some((
                "cronjobs",
                &mut self.resources.cronjobs.table,
                views::cronjobs::cronjob_columns(),
            )),
            WorkspaceView::Hpas => Some((
                "hpas",
                &mut self.resources.list_views.hpas.table,
                views::hpas::hpa_columns(),
            )),
            WorkspaceView::Nodes => Some((
                "nodes",
                &mut self.resources.nodes.table,
                views::nodes::node_columns(),
            )),
            WorkspaceView::Services => Some((
                "services",
                &mut self.resources.services.table,
                views::services::service_columns(),
            )),
            WorkspaceView::Events => Some((
                "events",
                &mut self.resources.events.table,
                views::events::event_columns(),
            )),
            WorkspaceView::Ingresses => Some((
                "ingresses",
                &mut self.resources.ingresses.table,
                views::ingresses::ingress_columns(),
            )),
            WorkspaceView::ConfigMaps => Some((
                "configmaps",
                &mut self.resources.configmaps.table,
                views::configmaps::configmap_columns(),
            )),
            WorkspaceView::Secrets => Some((
                "secrets",
                &mut self.resources.secrets.table,
                views::secrets::secret_columns(),
            )),
            WorkspaceView::PersistentVolumes => Some((
                "persistent_volumes",
                &mut self.resources.persistent_volumes.table,
                views::persistent_volumes::persistent_volume_columns(),
            )),
            WorkspaceView::PersistentVolumeClaims => Some((
                "persistent_volume_claims",
                &mut self.resources.persistent_volume_claims.table,
                views::persistent_volume_claims::persistent_volume_claim_columns(),
            )),
            WorkspaceView::StorageClasses => Some((
                "storage_classes",
                &mut self.resources.list_views.storage_classes.table,
                views::storage_classes::storage_class_columns(),
            )),
            WorkspaceView::NetworkPolicies => Some((
                "network_policies",
                &mut self.resources.network_policies.table,
                views::network_policies::network_policy_columns(),
            )),
            WorkspaceView::PodSecurity => Some((
                "pod_security",
                &mut self.resources.pod_security.table,
                views::pod_security::pod_security_columns(),
            )),
            WorkspaceView::SecurityOverview => Some((
                "security_overview",
                &mut self.resources.list_views.security_overview.table,
                views::security_overview::security_policy_columns(),
            )),
            WorkspaceView::AdmissionWebhooks => Some((
                "admission_webhooks",
                &mut self.resources.list_views.admission_webhooks.table,
                views::admission_webhooks::admission_webhook_columns(),
            )),
            WorkspaceView::ServiceAccounts => Some((
                "service_accounts",
                &mut self.resources.list_views.service_accounts.table,
                views::rbac::service_account_columns(),
            )),
            WorkspaceView::Roles => Some((
                "roles",
                &mut self.resources.list_views.roles.table,
                views::rbac::role_columns(),
            )),
            WorkspaceView::RoleBindings => Some((
                "role_bindings",
                &mut self.resources.list_views.role_bindings.table,
                views::rbac::role_binding_columns(),
            )),
            WorkspaceView::ClusterRoles => Some((
                "cluster_roles",
                &mut self.resources.list_views.cluster_roles.table,
                views::rbac::cluster_role_columns(),
            )),
            WorkspaceView::ClusterRoleBindings => Some((
                "cluster_role_bindings",
                &mut self.resources.list_views.cluster_role_bindings.table,
                views::rbac::cluster_role_binding_columns(),
            )),
            WorkspaceView::Namespaces => Some((
                "namespaces",
                &mut self.resources.namespaces_view.table,
                views::namespaces::namespace_columns(),
            )),
            WorkspaceView::ResourceQuotas => Some((
                "resource_quotas",
                &mut self.resources.resource_quotas.table,
                views::resource_quotas::resource_quota_columns(),
            )),
            WorkspaceView::CustomResourceDefinitions => Some((
                "crds",
                &mut self.resources.crds.table,
                views::crds::crd_columns(),
            )),
            WorkspaceView::HelmReleases => Some((
                "helm_releases",
                &mut self.resources.helm_releases.table,
                views::helm_releases::helm_release_columns(),
            )),
            WorkspaceView::PortForward => Some((
                "port_forwards",
                &mut self.resources.port_forwards.table,
                views::port_forward::port_forward_columns(),
            )),
            _ => None,
        }
    }

    pub(crate) fn persist_table_config(
        &mut self,
        table_id: &str,
        config: orbit_core::config::PersistedTableConfig,
    ) {
        self.table_preferences
            .tables
            .insert(table_id.to_string(), config.clone());
        self.optimistic_settings
            .begin_target(crate::state::SettingsSaveTarget::TableConfig);
        self.dispatch_command(ClusterBridgeCommand::SaveTableConfig {
            table_id: table_id.to_string(),
            config,
        });
    }

    pub(crate) fn persist_cluster_table_filters(
        &mut self,
        table_id: &str,
        filters: orbit_core::config::PersistedClusterTableFilters,
    ) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        self.table_preferences
            .clusters
            .entry(cluster_id.clone())
            .or_default()
            .insert(table_id.to_string(), filters.clone());
        self.optimistic_settings
            .begin_target(crate::state::SettingsSaveTarget::ClusterTableFilters);
        self.dispatch_command(ClusterBridgeCommand::SaveClusterTableFilters {
            cluster_id,
            table_id: table_id.to_string(),
            filters,
        });
    }

    pub(crate) fn sync_search_inputs_with_active_context(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(crate::navigation::WorkspaceTab::Logs(target)) = self.tabs.active_tab()
            && let Some(log_state) = self.log_tabs.get(&target)
        {
            set_text_input_value(
                &self.log_search_input,
                log_state.search_query.clone(),
                Some(&self.suppress_input_sync),
                window,
                cx,
            );
        }
        let active_view = self.sidebar.active_view;
        if active_view == WorkspaceView::PortForward {
            set_text_input_value(
                &self.port_forward_search_input,
                self.resources.port_forwards.search_query.clone(),
                Some(&self.suppress_input_sync),
                window,
                cx,
            );
        }
        let table_query = self
            .exemplar_table_mut(active_view)
            .map(|(_, table, _)| table.filters.search_query.clone());
        if let Some(query) = table_query {
            set_text_input_value(
                &self.table_search_input,
                query,
                Some(&self.suppress_input_sync),
                window,
                cx,
            );
        }
    }

    pub(crate) fn handle_exemplar_table_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.keystroke.modifiers.control
            || event.keystroke.modifiers.alt
            || event.keystroke.modifiers.platform
        {
            return false;
        }
        let active_view = self.sidebar.active_view;
        let key_lower = event.keystroke.key.to_ascii_lowercase();
        let Some((_, table, _)) = self.exemplar_table_mut(active_view) else {
            return false;
        };

        if key_lower == "escape" && table.config_popover_open {
            table.config_popover_open = false;
            cx.notify();
            return true;
        }
        if !table.filters.search_focused {
            return false;
        }

        if key_lower == "escape" {
            table.filters.search_focused = false;
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        false
    }

    pub(crate) fn table_action_cb(
        &self,
        view: WorkspaceView,
        cx: &mut Context<Self>,
        f: impl 'static
        + Fn(
            &mut Self,
            &'static str,
            &mut crate::components::DataTableState,
            &[crate::components::TableColumn],
        ),
    ) -> crate::components::TableActionCallback {
        let entity = cx.entity().clone();
        std::rc::Rc::new(move |_window, cx| {
            entity.update(cx, |shell, cx| {
                if let Some((table_id, mut table, cols)) = shell
                    .exemplar_table_mut(view)
                    .map(|(id, t, c)| (id, t.clone(), c))
                {
                    f(shell, table_id, &mut table, &cols);
                    if let Some((_, dst, _)) = shell.exemplar_table_mut(view) {
                        *dst = table;
                    }
                    cx.notify();
                }
            });
        })
    }

    pub(crate) fn table_enhancement_callbacks(
        &self,
        view: WorkspaceView,
        panel_search_input: Option<Entity<InputState>>,
        cx: &mut Context<Self>,
    ) -> crate::components::DataTableEnhancementCallbacks {
        use std::rc::Rc;
        let search_input = panel_search_input.unwrap_or_else(|| self.table_search_input.clone());

        let page_entity = cx.entity().clone();
        let on_page_change: crate::components::PageChangeCallback =
            Rc::new(move |first, page_size, _window, cx| {
                page_entity.update(cx, |shell, cx| {
                    if let Some((table_id, table, _)) = shell.exemplar_table_mut(view) {
                        let size_changed = table.pagination.page_size != page_size;
                        table.pagination.first = first;
                        table.pagination.page_size = page_size;
                        if size_changed {
                            let cfg = table.to_persisted_config();
                            shell.persist_table_config(table_id, cfg);
                        }
                        cx.notify();
                    }
                });
            });

        let focus_entity = cx.entity().clone();
        let focus_search_input = search_input.clone();
        let on_focus_search: crate::components::TableBoolCallback =
            Rc::new(move |focused, window, cx| {
                let focus_search_input = focus_search_input.clone();
                focus_entity.update(cx, |shell, cx| {
                    if let Some((_, table, _)) = shell.exemplar_table_mut(view) {
                        table.filters.search_focused = focused;
                        table.config_popover_open = false;
                        if focused {
                            focus_text_input(&focus_search_input, window, cx);
                        } else {
                            shell.focus_handle.focus(window, cx);
                        }
                        cx.notify();
                    }
                });
            });

        let extra_entity = cx.entity().clone();
        let on_extra_filter: crate::components::TableExtraFilterCallback =
            Rc::new(move |key, value, _window, cx| {
                extra_entity.update(cx, |shell, cx| {
                    if let Some((table_id, table, _)) = shell.exemplar_table_mut(view) {
                        table.set_extra_filter(key, value);
                        let filters = table.to_persisted_filters();
                        shell.persist_cluster_table_filters(table_id, filters);
                        cx.notify();
                    }
                });
            });

        let toggle_col_entity = cx.entity().clone();
        let on_toggle_column: crate::components::TableColumnToggleCallback =
            Rc::new(move |col_id, locked, _window, cx| {
                toggle_col_entity.update(cx, |shell, cx| {
                    if let Some((table_id, table, _)) = shell.exemplar_table_mut(view)
                        && table.toggle_column(&col_id, locked)
                    {
                        let cfg = table.to_persisted_config();
                        shell.persist_table_config(table_id, cfg);
                        cx.notify();
                    }
                });
            });

        let toggle_all_entity = cx.entity().clone();
        let on_toggle_all: crate::components::TableBoolCallback =
            Rc::new(move |visible, _window, cx| {
                toggle_all_entity.update(cx, |shell, cx| {
                    if let Some((table_id, table, cols)) = shell.exemplar_table_mut(view) {
                        table.set_all_columns_visible(&cols, visible);
                        let cfg = table.to_persisted_config();
                        shell.persist_table_config(table_id, cfg);
                        cx.notify();
                    }
                });
            });

        let popover_open_entity = cx.entity().clone();
        let on_open_change: crate::components::TableBoolCallback =
            Rc::new(move |open, _window, cx| {
                popover_open_entity.update(cx, |shell, cx| {
                    if let Some((_, table, _)) = shell.exemplar_table_mut(view) {
                        table.config_popover_open = open;
                        if open {
                            table.filters.search_focused = false;
                        }
                        cx.notify();
                    }
                });
            });

        crate::components::DataTableEnhancementCallbacks {
            on_page_change,
            toolbar: crate::components::TableToolbarCallbacks {
                search_input: Some(search_input),
                on_focus_search,
                on_clear_search: self.table_action_cb(view, cx, |shell, table_id, table, _| {
                    table.set_search_query("");
                    shell.persist_cluster_table_filters(table_id, table.to_persisted_filters());
                }),
                on_extra_filter,
                on_clear_filters: self.table_action_cb(view, cx, |shell, table_id, table, _| {
                    table.clear_filters();
                    shell.persist_cluster_table_filters(table_id, table.to_persisted_filters());
                }),
            },
            column_config: crate::components::ColumnConfigCallbacks {
                on_open_change,
                on_toggle_column,
                on_toggle_all,
                on_reset_defaults: self.table_action_cb(
                    view,
                    cx,
                    |shell, table_id, table, cols| {
                        table.reset_columns(cols);
                        shell.persist_table_config(table_id, table.to_persisted_config());
                    },
                ),
            },
            bulk_actions: self.build_bulk_actions_bar(view, cx),
        }
    }

    pub(crate) fn table_mut_for_view(
        &mut self,
        view: WorkspaceView,
    ) -> Option<(&'static str, &mut crate::components::DataTableState)> {
        match view {
            WorkspaceView::Nodes => Some(("nodes", &mut self.resources.nodes.table)),
            WorkspaceView::Namespaces => {
                Some(("namespaces", &mut self.resources.namespaces_view.table))
            }
            WorkspaceView::Events => Some(("events", &mut self.resources.events.table)),
            WorkspaceView::Pods => Some(("pods", &mut self.resources.pods.table)),
            WorkspaceView::Deployments => {
                Some(("deployments", &mut self.resources.deployments.table))
            }
            WorkspaceView::StatefulSets => {
                Some(("statefulsets", &mut self.resources.statefulsets.table))
            }
            WorkspaceView::DaemonSets => Some(("daemonsets", &mut self.resources.daemonsets.table)),
            WorkspaceView::ReplicaSets => {
                Some(("replicasets", &mut self.resources.replicasets.table))
            }
            WorkspaceView::Jobs => Some(("jobs", &mut self.resources.jobs.table)),
            WorkspaceView::CronJobs => Some(("cronjobs", &mut self.resources.cronjobs.table)),
            WorkspaceView::Hpas => Some(("hpas", &mut self.resources.list_views.hpas.table)),
            WorkspaceView::Services => Some(("services", &mut self.resources.services.table)),
            WorkspaceView::Ingresses => Some(("ingresses", &mut self.resources.ingresses.table)),
            WorkspaceView::PortForward => {
                Some(("port_forwards", &mut self.resources.port_forwards.table))
            }
            WorkspaceView::PersistentVolumes => Some((
                "persistent_volumes",
                &mut self.resources.persistent_volumes.table,
            )),
            WorkspaceView::PersistentVolumeClaims => Some((
                "persistent_volume_claims",
                &mut self.resources.persistent_volume_claims.table,
            )),
            WorkspaceView::StorageClasses => Some((
                "storage_classes",
                &mut self.resources.list_views.storage_classes.table,
            )),
            WorkspaceView::ConfigMaps => Some(("configmaps", &mut self.resources.configmaps.table)),
            WorkspaceView::Secrets => Some(("secrets", &mut self.resources.secrets.table)),
            WorkspaceView::SecurityOverview => Some((
                "security_overview",
                &mut self.resources.list_views.security_overview.table,
            )),
            WorkspaceView::NetworkPolicies => Some((
                "network_policies",
                &mut self.resources.network_policies.table,
            )),
            WorkspaceView::PodSecurity => {
                Some(("pod_security", &mut self.resources.pod_security.table))
            }
            WorkspaceView::ResourceQuotas => {
                Some(("resource_quotas", &mut self.resources.resource_quotas.table))
            }
            WorkspaceView::AdmissionWebhooks => Some((
                "admission_webhooks",
                &mut self.resources.list_views.admission_webhooks.table,
            )),
            WorkspaceView::ServiceAccounts => Some((
                "service_accounts",
                &mut self.resources.list_views.service_accounts.table,
            )),
            WorkspaceView::Roles => Some(("roles", &mut self.resources.list_views.roles.table)),
            WorkspaceView::RoleBindings => Some((
                "role_bindings",
                &mut self.resources.list_views.role_bindings.table,
            )),
            WorkspaceView::ClusterRoles => Some((
                "cluster_roles",
                &mut self.resources.list_views.cluster_roles.table,
            )),
            WorkspaceView::ClusterRoleBindings => Some((
                "cluster_role_bindings",
                &mut self.resources.list_views.cluster_role_bindings.table,
            )),
            WorkspaceView::CustomResourceDefinitions => Some(("crds", &mut self.resources.crds.table)),
            WorkspaceView::HelmReleases => Some(("helm_releases", &mut self.resources.helm_releases.table)),
            WorkspaceView::Overview
            | WorkspaceView::WorkloadsOverview
            | WorkspaceView::StorageOverview => None,
        }
    }

    pub(crate) fn table_ref_for_view(
        &self,
        view: WorkspaceView,
    ) -> Option<&crate::components::DataTableState> {
        match view {
            WorkspaceView::Namespaces => Some(&self.resources.namespaces_view.table),
            WorkspaceView::Nodes => Some(&self.resources.nodes.table),
            WorkspaceView::Events => Some(&self.resources.events.table),
            WorkspaceView::Deployments => Some(&self.resources.deployments.table),
            WorkspaceView::StatefulSets => Some(&self.resources.statefulsets.table),
            WorkspaceView::DaemonSets => Some(&self.resources.daemonsets.table),
            WorkspaceView::ReplicaSets => Some(&self.resources.replicasets.table),
            WorkspaceView::Jobs => Some(&self.resources.jobs.table),
            WorkspaceView::CronJobs => Some(&self.resources.cronjobs.table),
            WorkspaceView::Pods => Some(&self.resources.pods.table),
            WorkspaceView::Hpas => Some(&self.resources.list_views.hpas.table),
            WorkspaceView::Services => Some(&self.resources.services.table),
            WorkspaceView::Ingresses => Some(&self.resources.ingresses.table),
            WorkspaceView::PortForward => Some(&self.resources.port_forwards.table),
            WorkspaceView::PersistentVolumes => Some(&self.resources.persistent_volumes.table),
            WorkspaceView::PersistentVolumeClaims => {
                Some(&self.resources.persistent_volume_claims.table)
            }
            WorkspaceView::StorageClasses => Some(&self.resources.list_views.storage_classes.table),
            WorkspaceView::ConfigMaps => Some(&self.resources.configmaps.table),
            WorkspaceView::Secrets => Some(&self.resources.secrets.table),
            WorkspaceView::SecurityOverview => {
                Some(&self.resources.list_views.security_overview.table)
            }
            WorkspaceView::NetworkPolicies => Some(&self.resources.network_policies.table),
            WorkspaceView::PodSecurity => Some(&self.resources.pod_security.table),
            WorkspaceView::ResourceQuotas => Some(&self.resources.resource_quotas.table),
            WorkspaceView::AdmissionWebhooks => {
                Some(&self.resources.list_views.admission_webhooks.table)
            }
            WorkspaceView::ServiceAccounts => {
                Some(&self.resources.list_views.service_accounts.table)
            }
            WorkspaceView::Roles => Some(&self.resources.list_views.roles.table),
            WorkspaceView::RoleBindings => Some(&self.resources.list_views.role_bindings.table),
            WorkspaceView::ClusterRoles => Some(&self.resources.list_views.cluster_roles.table),
            WorkspaceView::ClusterRoleBindings => {
                Some(&self.resources.list_views.cluster_role_bindings.table)
            }
            WorkspaceView::CustomResourceDefinitions => Some(&self.resources.crds.table),
            WorkspaceView::HelmReleases => Some(&self.resources.helm_releases.table),
            WorkspaceView::Overview
            | WorkspaceView::WorkloadsOverview
            | WorkspaceView::StorageOverview => None,
        }
    }

    pub(crate) fn ensure_kit_table_for_view(
        &mut self,
        view: WorkspaceView,
        theme: &OrbitTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ensure_kit_table_for_target(KitTableTarget::View(view), theme, window, cx);
    }

    pub(crate) fn ensure_kit_table_for_custom_resource(
        &mut self,
        theme: &OrbitTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ensure_kit_table_for_target(KitTableTarget::CustomResource, theme, window, cx);
    }

    fn kit_table_mut(
        &mut self,
        target: KitTableTarget,
    ) -> Option<(&'static str, &mut crate::components::DataTableState)> {
        match target {
            KitTableTarget::View(view) => self.table_mut_for_view(view),
            KitTableTarget::CustomResource => {
                Some(("custom_resources", &mut self.resources.dynamic_resources.table))
            }
        }
    }

    fn ensure_kit_table_for_target(
        &mut self,
        target: KitTableTarget,
        theme: &OrbitTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let container_width =
            table_container_width(f32::from(window.viewport_size().width), &self.sidebar);
        let view_columns = match target {
            KitTableTarget::View(view) => self.exemplar_table_mut(view).map(|(_, _, cols)| cols),
            KitTableTarget::CustomResource => None,
        };
        let Some((table_id, table)) = self.kit_table_mut(target) else {
            return;
        };
        if table.kit_table.is_some() {
            return;
        }
        if let Some(cols) = view_columns.as_deref() {
            table.clamp_column_widths_for_viewport(cols, container_width);
        }

        let delegate = crate::components::data_table::OrbitTableDelegate::new(
            Vec::new(),
            0,
            0,
            std::rc::Rc::new(|_| String::new()),
            std::rc::Rc::new(|_, _, _| div().into_any_element()),
            table,
            theme.clone(),
        );
        let entity = cx.new(|cx| {
            gpui::component::table::TableState::new(delegate, window, cx)
                .col_movable(false)
                .col_selectable(false)
        });
        let shell_for_row = cx.entity().clone();
        let default_on_toggle_row: crate::components::RowSelectToggleCallback =
            std::rc::Rc::new(move |_abs_row_ix, row_key, checked, _window, cx| {
                shell_for_row.update(cx, |shell, cx| {
                    if let Some((_, table)) = shell.kit_table_mut(target) {
                        table.set_row_checked(row_key.to_string(), checked);
                        cx.notify();
                    }
                });
            });
        let shell_for_all = cx.entity().clone();
        let table_weak = entity.downgrade();
        let default_on_toggle_all: crate::components::SelectAllToggleCallback =
            std::rc::Rc::new(move |select_all, _window, cx| {
                let visible_keys: Vec<String> = table_weak
                    .upgrade()
                    .map(|t| t.read(cx).delegate().visible_row_keys())
                    .unwrap_or_default();
                shell_for_all.update(cx, |shell, cx| {
                    if let Some((_, table)) = shell.kit_table_mut(target) {
                        table.set_all_rows_checked(&visible_keys, select_all);
                        cx.notify();
                    }
                });
            });
        entity.update(cx, |table_state, _| {
            table_state
                .delegate_mut()
                .set_default_selection_callbacks(default_on_toggle_row, default_on_toggle_all);
        });
        table.kit_table = Some(entity.clone());

        let sub = cx.subscribe_in(
            &entity,
            window,
            move |shell, table_entity, event, window, cx| {
                use gpui::component::table::TableEvent;
                match event {
                    TableEvent::ColumnWidthsChanged(widths) => {
                        let columns = table_entity.read(cx).delegate().columns.clone();
                        let updated_cfg = shell.kit_table_mut(target).and_then(|(id, table)| {
                            if table.apply_kit_column_widths(&columns, widths) {
                                Some((id, table.to_persisted_config()))
                            } else {
                                None
                            }
                        });
                        if let Some((id, cfg)) = updated_cfg {
                            shell.persist_table_config(id, cfg);
                            cx.notify();
                        }
                    }
                    TableEvent::SelectRow(local_ix) => {
                        let row_info = table_entity.read(cx).delegate().row_key_at(*local_ix);
                        if let Some((_abs_row_ix, row_key)) = row_info
                            && let Some((_, table)) = shell.kit_table_mut(target)
                        {
                            table.selected_row_key = Some(row_key.to_string());
                            cx.notify();
                        }
                    }
                    TableEvent::DoubleClickedRow(local_ix) => {
                        let (row_info, on_row_click) = {
                            let state = table_entity.read(cx);
                            let delegate = state.delegate();
                            (
                                delegate.row_key_at(*local_ix),
                                delegate.on_row_click.clone(),
                            )
                        };
                        if let Some((abs_row_ix, row_key)) = row_info {
                            if let Some((_, table)) = shell.kit_table_mut(target) {
                                table.selected_row_key = Some(row_key.to_string());
                            }
                            if let Some(cb) = on_row_click {
                                window.defer(cx, move |window, cx| {
                                    let click_event = gpui::ClickEvent::Keyboard(
                                        gpui::KeyboardClickEvent::default(),
                                    );
                                    (cb)(abs_row_ix, row_key, &click_event, window, cx);
                                });
                            } else {
                                cx.notify();
                            }
                        }
                    }
                    TableEvent::RightClickedRow(Some(local_ix)) => {
                        let (row_info, on_row_context_menu) = {
                            let state = table_entity.read(cx);
                            let delegate = state.delegate();
                            (
                                delegate.row_key_at(*local_ix),
                                delegate.on_row_context_menu.clone(),
                            )
                        };
                        if let (Some((abs_row_ix, row_key)), Some(cb)) =
                            (row_info, on_row_context_menu)
                        {
                            let position = window.mouse_position();
                            window.defer(cx, move |window, cx| {
                                let mouse_event = gpui::MouseDownEvent {
                                    position,
                                    button: gpui::MouseButton::Right,
                                    ..Default::default()
                                };
                                (cb)(abs_row_ix, row_key, &mouse_event, window, cx);
                            });
                        }
                    }
                    TableEvent::ClearSelection => {
                        if let Some((_, table)) = shell.kit_table_mut(target) {
                            table.clear_selection();
                            cx.notify();
                        }
                    }
                    _ => {}
                }
            },
        );
        self.table_subscriptions.push(sub);
        let _ = table_id;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KitTableTarget {
    View(WorkspaceView),
    CustomResource,
}
