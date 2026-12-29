use gpui::{AnyElement, Context, SharedString, Window};
use lucide_icons::Icon;

use super::super::*;
use crate::components::{
    BulkActionButtonSpec, BulkActionSeverity, BulkActionsBarConfig, OrbitActionToast,
    WorkloadActionDialogState, WorkloadActionModalCallbacks, render_workload_action_modal,
    set_text_input_value,
};
use crate::navigation::WorkspaceView;
use crate::state::{
    BulkActionTarget, BulkWorkloadActionKind, ClusterBridgeCommand, WorkloadActionKind,
};
use crate::theme::OrbitTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkActionCapability {
    Redeploy,
    Restart,
    Scale,
    Delete,
    Terminate,
}

pub fn bulk_action_capabilities_for_view(view: WorkspaceView) -> &'static [BulkActionCapability] {
    match view {
        WorkspaceView::Deployments | WorkspaceView::StatefulSets => &[
            BulkActionCapability::Redeploy,
            BulkActionCapability::Scale,
            BulkActionCapability::Delete,
        ],
        WorkspaceView::DaemonSets => {
            &[BulkActionCapability::Redeploy, BulkActionCapability::Delete]
        }
        WorkspaceView::ReplicaSets => &[BulkActionCapability::Scale, BulkActionCapability::Delete],
        WorkspaceView::Pods => &[
            BulkActionCapability::Restart,
            BulkActionCapability::Terminate,
        ],
        WorkspaceView::Jobs
        | WorkspaceView::CronJobs
        | WorkspaceView::Services
        | WorkspaceView::Ingresses
        | WorkspaceView::ConfigMaps
        | WorkspaceView::Secrets
        | WorkspaceView::Nodes
        | WorkspaceView::Namespaces
        | WorkspaceView::PersistentVolumes
        | WorkspaceView::PersistentVolumeClaims
        | WorkspaceView::StorageClasses
        | WorkspaceView::Hpas
        | WorkspaceView::NetworkPolicies
        | WorkspaceView::ResourceQuotas
        | WorkspaceView::AdmissionWebhooks
        | WorkspaceView::ServiceAccounts
        | WorkspaceView::Roles
        | WorkspaceView::RoleBindings
        | WorkspaceView::ClusterRoles
        | WorkspaceView::ClusterRoleBindings => &[BulkActionCapability::Delete],
        WorkspaceView::Events
        | WorkspaceView::PodSecurity
        | WorkspaceView::Overview
        | WorkspaceView::WorkloadsOverview
        | WorkspaceView::StorageOverview
        | WorkspaceView::SecurityOverview
        | WorkspaceView::PortForward
        | WorkspaceView::HelmReleases
        | WorkspaceView::CustomResourceDefinitions => &[],
    }
}

pub fn resource_kind_for_view(view: WorkspaceView) -> Option<&'static str> {
    match view {
        WorkspaceView::Deployments => Some("Deployment"),
        WorkspaceView::StatefulSets => Some("StatefulSet"),
        WorkspaceView::DaemonSets => Some("DaemonSet"),
        WorkspaceView::ReplicaSets => Some("ReplicaSet"),
        WorkspaceView::Jobs => Some("Job"),
        WorkspaceView::CronJobs => Some("CronJob"),
        WorkspaceView::Pods => Some("Pod"),
        WorkspaceView::Services => Some("Service"),
        WorkspaceView::Ingresses => Some("Ingress"),
        WorkspaceView::ConfigMaps => Some("ConfigMap"),
        WorkspaceView::Secrets => Some("Secret"),
        WorkspaceView::Nodes => Some("Node"),
        WorkspaceView::Namespaces => Some("Namespace"),
        WorkspaceView::PersistentVolumes => Some("PersistentVolume"),
        WorkspaceView::PersistentVolumeClaims => Some("PersistentVolumeClaim"),
        WorkspaceView::StorageClasses => Some("StorageClass"),
        WorkspaceView::Hpas => Some("HorizontalPodAutoscaler"),
        WorkspaceView::NetworkPolicies => Some("NetworkPolicy"),
        WorkspaceView::PodSecurity => Some("PodSecurity"),
        WorkspaceView::ResourceQuotas => Some("ResourceQuota"),
        WorkspaceView::AdmissionWebhooks => Some("AdmissionWebhook"),
        WorkspaceView::ServiceAccounts => Some("ServiceAccount"),
        WorkspaceView::Roles => Some("Role"),
        WorkspaceView::RoleBindings => Some("RoleBinding"),
        WorkspaceView::ClusterRoles => Some("ClusterRole"),
        WorkspaceView::ClusterRoleBindings => Some("ClusterRoleBinding"),
        WorkspaceView::CustomResourceDefinitions => Some("CustomResourceDefinition"),
        WorkspaceView::HelmReleases => Some("HelmRelease"),
        WorkspaceView::Events => Some("Event"),
        WorkspaceView::Overview
        | WorkspaceView::WorkloadsOverview
        | WorkspaceView::StorageOverview
        | WorkspaceView::SecurityOverview
        | WorkspaceView::PortForward => None,
    }
}

pub fn parse_checked_row_keys_into_bulk_targets<I, S>(
    keys: I,
    cluster_scoped: bool,
) -> Vec<BulkActionTarget>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut sorted: Vec<String> = keys
        .into_iter()
        .map(|k| k.as_ref().trim().to_string())
        .filter(|k| !k.is_empty())
        .collect();
    sorted.sort();

    sorted
        .into_iter()
        .map(|key| {
            if cluster_scoped {
                BulkActionTarget {
                    kind: None,
                    namespace: None,
                    name: key,
                }
            } else if let Some((ns, name)) = key.split_once('/') {
                BulkActionTarget {
                    kind: None,
                    namespace: Some(ns.to_string()),
                    name: name.to_string(),
                }
            } else {
                BulkActionTarget {
                    kind: None,
                    namespace: None,
                    name: key,
                }
            }
        })
        .collect()
}

pub fn parse_checked_row_keys_for_view<I, S>(view: WorkspaceView, keys: I) -> Vec<BulkActionTarget>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    match view {
        WorkspaceView::ResourceQuotas => {
            let mut sorted: Vec<String> = keys
                .into_iter()
                .map(|k| k.as_ref().trim().to_string())
                .filter(|k| !k.is_empty())
                .collect();
            sorted.sort();
            sorted
                .into_iter()
                .map(|key| {
                    let mut parts = key.splitn(3, '/');
                    match (parts.next(), parts.next(), parts.next()) {
                        (Some(kind), Some(ns), Some(name)) => BulkActionTarget {
                            kind: Some(kind.to_string()),
                            namespace: Some(ns.to_string()),
                            name: name.to_string(),
                        },
                        _ => BulkActionTarget {
                            kind: None,
                            namespace: None,
                            name: key,
                        },
                    }
                })
                .collect()
        }
        WorkspaceView::AdmissionWebhooks => {
            let mut sorted: Vec<String> = keys
                .into_iter()
                .map(|k| k.as_ref().trim().to_string())
                .filter(|k| !k.is_empty())
                .collect();
            sorted.sort();
            sorted
                .into_iter()
                .map(|key| match key.split_once('/') {
                    Some((kind, name)) => BulkActionTarget {
                        kind: Some(kind.to_string()),
                        namespace: None,
                        name: name.to_string(),
                    },
                    None => BulkActionTarget {
                        kind: None,
                        namespace: None,
                        name: key,
                    },
                })
                .collect()
        }
        _ => {
            let cluster_scoped = matches!(
                view,
                WorkspaceView::Nodes
                    | WorkspaceView::Namespaces
                    | WorkspaceView::PersistentVolumes
                    | WorkspaceView::StorageClasses
                    | WorkspaceView::ClusterRoles
                    | WorkspaceView::ClusterRoleBindings
            );
            parse_checked_row_keys_into_bulk_targets(keys, cluster_scoped)
        }
    }
}

impl OrbitShell {
    pub(crate) fn active_cluster_context_and_name(&self) -> Option<(String, String)> {
        let cluster_id = self.state.active_cluster_id.clone()?;
        let display_name = self.state.cluster_display_name(&cluster_id);
        Some((cluster_id, display_name))
    }

    pub(crate) fn open_scale_modal(
        &mut self,
        kind: &str,
        namespace: &str,
        name: &str,
        current_replicas: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_safe_mode_action(format!("Scale {kind} \"{name}\""), cx) {
            return;
        }
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        self.context_menu.close();
        self.workload_action_modal.open_scale(
            cluster_name,
            kind,
            namespace,
            name,
            current_replicas,
        );
        set_text_input_value(
            &self.scale_modal_input,
            current_replicas.max(0).to_string(),
            Some(&self.suppress_input_sync),
            window,
            cx,
        );
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn open_cordon_confirm_modal(
        &mut self,
        node_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_safe_mode_action(format!("Cordon Node \"{node_name}\""), cx) {
            return;
        }
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        self.context_menu.close();
        self.workload_action_modal.open_confirm(
            cluster_name,
            WorkloadActionKind::CordonNode,
            "Node",
            "",
            node_name,
        );
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn open_uncordon_confirm_modal(
        &mut self,
        node_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_safe_mode_action(format!("Uncordon Node \"{node_name}\""), cx) {
            return;
        }
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        self.context_menu.close();
        self.workload_action_modal.open_confirm(
            cluster_name,
            WorkloadActionKind::UncordonNode,
            "Node",
            "",
            node_name,
        );
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn open_node_drain_modal(
        &mut self,
        node_name: String,
        node_status: String,
        pods_count: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_safe_mode_action(format!("Drain Node \"{node_name}\""), cx) {
            return;
        }
        let Some((cluster_id, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        self.context_menu.close();
        self.node_drain_modal = Some(crate::components::NodeDrainModalState::new(
            cluster_id,
            cluster_name,
            node_name,
            node_status,
            pods_count,
        ));
        set_text_input_value(
            &self.drain_grace_input,
            "",
            Some(&self.suppress_input_sync),
            window,
            cx,
        );
        set_text_input_value(
            &self.drain_timeout_input,
            orbit_core::kubernetes::nodes::DEFAULT_DRAIN_TIMEOUT_SECS.to_string(),
            Some(&self.suppress_input_sync),
            window,
            cx,
        );
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn submit_node_drain_modal(&mut self, cx: &mut Context<Self>) {
        let Some((cluster_id, node_name, options)) =
            self.node_drain_modal.as_ref().and_then(|modal| {
                if !modal.can_submit() {
                    return None;
                }
                let opts = modal.build_options().ok()?;
                Some((modal.cluster_id.clone(), modal.node_name.clone(), opts))
            })
        else {
            return;
        };
        if !self.guard_safe_mode_action(format!("Drain Node \"{node_name}\""), cx) {
            return;
        }
        let drain_id = self.next_drain_id;
        self.next_drain_id = self.next_drain_id.saturating_add(1);
        if let Some(modal) = self.node_drain_modal.as_mut() {
            modal.begin_drain(drain_id, options.clone());
        }
        self.dispatch_command(ClusterBridgeCommand::DrainNode {
            cluster_id,
            drain_id,
            name: node_name,
            options,
        });
        cx.notify();
    }

    pub(crate) fn cancel_node_drain_modal(&mut self, cx: &mut Context<Self>) {
        let drain_id = self.node_drain_modal.as_mut().and_then(|modal| {
            if modal.is_running() && !modal.cancelling {
                modal.cancelling = true;
                modal.drain_id
            } else {
                None
            }
        });
        if let Some(drain_id) = drain_id {
            self.dispatch_command(ClusterBridgeCommand::CancelNodeDrain { drain_id });
            cx.notify();
        }
    }

    pub(crate) fn close_node_drain_modal(&mut self, cx: &mut Context<Self>) {
        if self
            .node_drain_modal
            .as_ref()
            .is_some_and(|m| m.can_dismiss())
        {
            self.node_drain_modal = None;
            cx.notify();
        }
    }

    pub(crate) fn handle_node_drain_progress(
        &mut self,
        cluster_id: &str,
        drain_id: u64,
        update: &orbit_core::kubernetes::nodes::DrainProgressUpdate,
        cx: &mut Context<Self>,
    ) {
        if self.state.active_cluster_id.as_deref() != Some(cluster_id) {
            return;
        }
        if let Some(modal) = self.node_drain_modal.as_mut()
            && modal.cluster_id == cluster_id
            && modal.drain_id == Some(drain_id)
        {
            modal.apply_progress(update.clone());
            cx.notify();
        }
    }

    pub(crate) fn handle_node_drain_finished(
        &mut self,
        cluster_id: &str,
        drain_id: u64,
        report: &orbit_core::kubernetes::nodes::DrainReport,
        cx: &mut Context<Self>,
    ) {
        if self.state.active_cluster_id.as_deref() != Some(cluster_id) {
            return;
        }
        let matched = if let Some(modal) = self.node_drain_modal.as_mut()
            && modal.cluster_id == cluster_id
            && modal.drain_id == Some(drain_id)
        {
            modal.finish(report.clone());
            true
        } else {
            false
        };
        if !matched {
            return;
        }
        if let Some(cmd) = self.resources.nodes.begin_refresh() {
            self.dispatch_command(cmd);
        }
        if report.evicted > 0
            && let Some(cmd) = self.resources.pods.begin_refresh()
        {
            self.dispatch_command(cmd);
        }
        cx.notify();
    }

    pub(crate) fn render_node_drain_modal_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let modal = self.node_drain_modal.as_ref()?;
        let theme = OrbitTheme::get(cx).clone();
        let entity = cx.entity().clone();
        let callbacks = crate::components::NodeDrainModalCallbacks {
            on_close: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.close_node_drain_modal(cx);
                    });
                })
            },
            on_submit: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.submit_node_drain_modal(cx);
                    });
                })
            },
            on_cancel_drain: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.cancel_node_drain_modal(cx);
                    });
                })
            },
            on_toggle_ignore_daemonsets: {
                let e = entity.clone();
                std::rc::Rc::new(move |next, _, cx| {
                    e.update(cx, |shell, cx| {
                        if let Some(m) = shell.node_drain_modal.as_mut() {
                            m.options.ignore_daemonsets = next;
                            m.error = None;
                            cx.notify();
                        }
                    });
                })
            },
            on_toggle_delete_empty_dir: {
                let e = entity.clone();
                std::rc::Rc::new(move |next, _, cx| {
                    e.update(cx, |shell, cx| {
                        if let Some(m) = shell.node_drain_modal.as_mut() {
                            m.options.delete_empty_dir_data = next;
                            m.error = None;
                            cx.notify();
                        }
                    });
                })
            },
            on_toggle_force: {
                let e = entity.clone();
                std::rc::Rc::new(move |next, _, cx| {
                    e.update(cx, |shell, cx| {
                        if let Some(m) = shell.node_drain_modal.as_mut() {
                            m.options.force = next;
                            m.error = None;
                            cx.notify();
                        }
                    });
                })
            },
        };
        Some(crate::components::render_node_drain_modal(
            modal,
            &self.drain_grace_input,
            &self.drain_timeout_input,
            &theme,
            callbacks,
        ))
    }

    pub(crate) fn open_delete_confirm_modal(
        &mut self,
        kind: &str,
        namespace: Option<&str>,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_safe_mode_action(format!("Delete {kind} \"{name}\""), cx) {
            return;
        }
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        self.context_menu.close();
        self.workload_action_modal.open_confirm(
            cluster_name,
            WorkloadActionKind::Delete,
            kind,
            namespace.unwrap_or_default(),
            name,
        );
        set_text_input_value(
            &self.confirm_dialog_input,
            "",
            Some(&self.suppress_input_sync),
            window,
            cx,
        );
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn open_restart_confirm_modal(
        &mut self,
        action: WorkloadActionKind,
        kind: &str,
        namespace: &str,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_safe_mode_action(format!("Restart {kind} \"{name}\""), cx) {
            return;
        }
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        self.context_menu.close();
        self.workload_action_modal
            .open_confirm(cluster_name, action, kind, namespace, name);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn trigger_cronjob_now(
        &mut self,
        namespace: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_safe_mode_action(format!("Trigger CronJob \"{name}\""), cx) {
            return;
        }
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        self.resources.apply_optimistic_status_action(
            &cluster_id,
            "CronJob",
            namespace,
            name,
            crate::state::PendingMutationKind::TriggerCronJob,
        );
        self.dispatch_command(ClusterBridgeCommand::TriggerCronJob {
            cluster_id,
            namespace: namespace.to_string(),
            name: name.to_string(),
        });
        cx.notify();
    }

    pub(crate) fn open_bulk_scale_modal(
        &mut self,
        view: WorkspaceView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        let Some(kind) = resource_kind_for_view(view) else {
            return;
        };
        let targets = self.resolve_checked_targets_for_view(view);
        if targets.is_empty() {
            return;
        }
        if !self.guard_safe_mode_action(format!("Bulk scale {} {kind}(s)", targets.len()), cx) {
            return;
        }
        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        self.context_menu.close();
        self.workload_action_modal
            .open_bulk_scale(cluster_name, kind, targets, 1);
        set_text_input_value(
            &self.scale_modal_input,
            "1",
            Some(&self.suppress_input_sync),
            window,
            cx,
        );
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn open_bulk_confirm_modal(
        &mut self,
        view: WorkspaceView,
        action: BulkWorkloadActionKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        let Some(kind) = resource_kind_for_view(view) else {
            return;
        };
        let targets = self.resolve_checked_targets_for_view(view);
        if targets.is_empty() {
            return;
        }
        let action_label = match action {
            BulkWorkloadActionKind::Redeploy => "Redeploy",
            BulkWorkloadActionKind::RestartPod => "Restart",
            BulkWorkloadActionKind::Scale { .. } => "Scale",
            BulkWorkloadActionKind::Delete => "Delete",
        };
        if !self.guard_safe_mode_action(
            format!("Bulk {action_label} {} {kind}(s)", targets.len()),
            cx,
        ) {
            return;
        }
        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        self.context_menu.close();
        self.workload_action_modal
            .open_bulk_confirm(cluster_name, action, kind, targets);
        set_text_input_value(
            &self.confirm_dialog_input,
            "",
            Some(&self.suppress_input_sync),
            window,
            cx,
        );
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn resolve_checked_targets_for_view(
        &self,
        view: WorkspaceView,
    ) -> Vec<BulkActionTarget> {
        let Some(table) = self.table_ref_for_view(view) else {
            return Vec::new();
        };
        parse_checked_row_keys_for_view(view, table.checked_row_keys.iter())
    }

    pub(crate) fn build_bulk_actions_bar(
        &self,
        view: WorkspaceView,
        cx: &mut Context<Self>,
    ) -> Option<BulkActionsBarConfig> {
        resource_kind_for_view(view)?;
        let entity = cx.entity().clone();
        let on_clear_selection: crate::components::TableActionCallback = {
            let e = entity.clone();
            std::rc::Rc::new(move |_, cx| {
                e.update(cx, |shell, cx| {
                    if let Some((_, table)) = shell.table_mut_for_view(view) {
                        table.clear_checked_rows();
                        cx.notify();
                    }
                });
            })
        };

        let actions = bulk_action_capabilities_for_view(view)
            .iter()
            .map(|cap| {
                let e = entity.clone();
                match cap {
                    BulkActionCapability::Redeploy => BulkActionButtonSpec {
                        id: SharedString::from("redeploy"),
                        label: SharedString::from("Redeploy"),
                        icon: Icon::RefreshCw,
                        severity: BulkActionSeverity::Secondary,
                        on_click: std::rc::Rc::new(move |window, cx| {
                            e.update(cx, |shell, cx| {
                                shell.open_bulk_confirm_modal(
                                    view,
                                    BulkWorkloadActionKind::Redeploy,
                                    window,
                                    cx,
                                );
                            });
                        }),
                    },
                    BulkActionCapability::Restart => BulkActionButtonSpec {
                        id: SharedString::from("restart"),
                        label: SharedString::from("Restart"),
                        icon: Icon::Power,
                        severity: BulkActionSeverity::Secondary,
                        on_click: std::rc::Rc::new(move |window, cx| {
                            e.update(cx, |shell, cx| {
                                shell.open_bulk_confirm_modal(
                                    view,
                                    BulkWorkloadActionKind::RestartPod,
                                    window,
                                    cx,
                                );
                            });
                        }),
                    },
                    BulkActionCapability::Scale => BulkActionButtonSpec {
                        id: SharedString::from("scale"),
                        label: SharedString::from("Scale"),
                        icon: Icon::SlidersHorizontal,
                        severity: BulkActionSeverity::Secondary,
                        on_click: std::rc::Rc::new(move |window, cx| {
                            e.update(cx, |shell, cx| {
                                shell.open_bulk_scale_modal(view, window, cx);
                            });
                        }),
                    },
                    BulkActionCapability::Delete => BulkActionButtonSpec {
                        id: SharedString::from("delete"),
                        label: SharedString::from("Delete"),
                        icon: Icon::Trash2,
                        severity: BulkActionSeverity::Danger,
                        on_click: std::rc::Rc::new(move |window, cx| {
                            e.update(cx, |shell, cx| {
                                shell.open_bulk_confirm_modal(
                                    view,
                                    BulkWorkloadActionKind::Delete,
                                    window,
                                    cx,
                                );
                            });
                        }),
                    },
                    BulkActionCapability::Terminate => BulkActionButtonSpec {
                        id: SharedString::from("terminate"),
                        label: SharedString::from("Terminate"),
                        icon: Icon::Trash2,
                        severity: BulkActionSeverity::Danger,
                        on_click: std::rc::Rc::new(move |window, cx| {
                            e.update(cx, |shell, cx| {
                                shell.open_bulk_confirm_modal(
                                    view,
                                    BulkWorkloadActionKind::Delete,
                                    window,
                                    cx,
                                );
                            });
                        }),
                    },
                }
            })
            .collect();

        Some(BulkActionsBarConfig {
            actions,
            on_clear_selection,
        })
    }

    pub(crate) fn submit_workload_action_modal(&mut self, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        let cmd = match &self.workload_action_modal.dialog {
            WorkloadActionDialogState::Closed => return,
            WorkloadActionDialogState::Scale(scale) => {
                let Some(replicas) = scale.can_submit().then(|| scale.parsed_replicas()).flatten()
                else {
                    return;
                };
                if !scale.bulk_targets.is_empty() {
                    ClusterBridgeCommand::ExecuteBulkWorkloadAction {
                        cluster_id,
                        kind: scale.kind.clone(),
                        action: BulkWorkloadActionKind::Scale { replicas },
                        targets: scale.bulk_targets.clone(),
                    }
                } else {
                    ClusterBridgeCommand::ScaleWorkload {
                        cluster_id,
                        namespace: scale.namespace.clone(),
                        kind: scale.kind.clone(),
                        name: scale.name.clone(),
                        replicas,
                    }
                }
            }
            WorkloadActionDialogState::Confirm(confirm) => {
                if !confirm.can_submit() {
                    return;
                }
                let spec = &confirm.dialog.spec;
                if let Some(bulk_action) = confirm.bulk_action
                    && !confirm.bulk_targets.is_empty()
                {
                    ClusterBridgeCommand::ExecuteBulkWorkloadAction {
                        cluster_id,
                        kind: spec.kind.clone(),
                        action: bulk_action,
                        targets: confirm.bulk_targets.clone(),
                    }
                } else {
                    match confirm.action {
                        WorkloadActionKind::Restart => ClusterBridgeCommand::RestartWorkload {
                            cluster_id,
                            namespace: spec.namespace.clone(),
                            kind: spec.kind.clone(),
                            name: spec.name.clone(),
                        },
                        WorkloadActionKind::RestartPod => ClusterBridgeCommand::RestartPod {
                            cluster_id,
                            namespace: spec.namespace.clone(),
                            name: spec.name.clone(),
                        },
                        WorkloadActionKind::Delete => ClusterBridgeCommand::DeleteResource {
                            cluster_id,
                            namespace: (!spec.namespace.trim().is_empty())
                                .then(|| spec.namespace.clone()),
                            kind: spec.kind.clone(),
                            name: spec.name.clone(),
                        },
                        WorkloadActionKind::CordonNode => ClusterBridgeCommand::CordonNode {
                            cluster_id,
                            name: spec.name.clone(),
                        },
                        WorkloadActionKind::UncordonNode => ClusterBridgeCommand::UncordonNode {
                            cluster_id,
                            name: spec.name.clone(),
                        },
                        _ => return,
                    }
                }
            }
        };

        let action_summary = match &cmd {
            ClusterBridgeCommand::ScaleWorkload { kind, name, .. } => {
                format!("Scale {kind} \"{name}\"")
            }
            ClusterBridgeCommand::RestartWorkload { kind, name, .. } => {
                format!("Restart {kind} \"{name}\"")
            }
            ClusterBridgeCommand::RestartPod { name, .. } => format!("Restart Pod \"{name}\""),
            ClusterBridgeCommand::DeleteResource { kind, name, .. } => {
                format!("Delete {kind} \"{name}\"")
            }
            ClusterBridgeCommand::CordonNode { name, .. } => {
                format!("Cordon Node \"{name}\"")
            }
            ClusterBridgeCommand::UncordonNode { name, .. } => {
                format!("Uncordon Node \"{name}\"")
            }
            ClusterBridgeCommand::ExecuteBulkWorkloadAction {
                kind,
                action,
                targets,
                ..
            } => {
                let verb = match action {
                    BulkWorkloadActionKind::Redeploy => "Redeploy",
                    BulkWorkloadActionKind::RestartPod => "Restart",
                    BulkWorkloadActionKind::Scale { .. } => "Scale",
                    BulkWorkloadActionKind::Delete => "Delete",
                };
                format!("Bulk {verb} {} {kind}(s)", targets.len())
            }
            _ => "Cluster mutation".to_string(),
        };
        if !self.guard_safe_mode_action(action_summary, cx) {
            return;
        }

        self.apply_optimistic_for_workload_command(&cmd);
        self.workload_action_modal.close();
        self.dispatch_command(cmd);
        cx.notify();
    }

    fn apply_optimistic_for_workload_command(&mut self, cmd: &ClusterBridgeCommand) {
        use crate::state::{PendingMutationKind, WorkspaceResourcesState};

        match cmd {
            ClusterBridgeCommand::ScaleWorkload {
                cluster_id,
                namespace,
                kind,
                name,
                replicas,
            } => {
                self.resources.apply_optimistic_scale(
                    cluster_id,
                    kind,
                    namespace,
                    name,
                    *replicas,
                );
            }
            ClusterBridgeCommand::RestartWorkload {
                cluster_id,
                namespace,
                kind,
                name,
            } => {
                self.resources.apply_optimistic_status_action(
                    cluster_id,
                    kind,
                    namespace,
                    name,
                    PendingMutationKind::Restart,
                );
            }
            ClusterBridgeCommand::RestartPod {
                cluster_id,
                namespace,
                name,
            } => {
                self.resources.apply_optimistic_status_action(
                    cluster_id,
                    "Pod",
                    namespace,
                    name,
                    PendingMutationKind::Restart,
                );
            }
            ClusterBridgeCommand::DeleteResource {
                cluster_id,
                namespace,
                kind,
                name,
            } => {
                self.resources.apply_optimistic_status_action(
                    cluster_id,
                    kind,
                    namespace.as_deref().unwrap_or_default(),
                    name,
                    PendingMutationKind::Delete,
                );
            }
            ClusterBridgeCommand::ExecuteBulkWorkloadAction {
                cluster_id,
                kind,
                action,
                targets,
            } => {
                for target in targets {
                    let (eff_kind, ns) =
                        WorkspaceResourcesState::resolve_bulk_target_kind_and_ns(target, kind);
                    match action {
                        BulkWorkloadActionKind::Scale { replicas } => {
                            self.resources.apply_optimistic_scale(
                                cluster_id,
                                eff_kind,
                                ns,
                                &target.name,
                                *replicas,
                            );
                        }
                        BulkWorkloadActionKind::Redeploy
                        | BulkWorkloadActionKind::RestartPod => {
                            self.resources.apply_optimistic_status_action(
                                cluster_id,
                                eff_kind,
                                ns,
                                &target.name,
                                PendingMutationKind::Restart,
                            );
                        }
                        BulkWorkloadActionKind::Delete => {
                            self.resources.apply_optimistic_status_action(
                                cluster_id,
                                eff_kind,
                                ns,
                                &target.name,
                                PendingMutationKind::Delete,
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn sync_window_notifications(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui::component::WindowExt as _;

        if window.root::<gpui::base::Root>().flatten().is_none() {
            return;
        }

        if self.action_toast.take_clear_requested() {
            window.remove_notification::<OrbitActionToast>(cx);
        }
        for toast in self.action_toast.drain_pending() {
            window.push_notification(toast.to_notification(), cx);
        }
    }

    pub(crate) fn render_workload_action_modal_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.workload_action_modal.is_open() {
            return None;
        }
        let theme = OrbitTheme::get(cx).clone();
        let entity = cx.entity().clone();
        let callbacks = WorkloadActionModalCallbacks {
            on_close: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        if !shell.workload_action_modal.is_submitting() {
                            shell.workload_action_modal.close();
                            cx.notify();
                        }
                    });
                })
            },
            on_submit: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.submit_workload_action_modal(cx);
                    });
                })
            },
        };
        render_workload_action_modal(
            &self.workload_action_modal,
            &self.scale_modal_input,
            &self.confirm_dialog_input,
            &theme,
            &callbacks,
        )
    }

    pub(crate) fn toggle_deployment_paused(
        &mut self,
        namespace: String,
        name: String,
        paused: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        let label = if paused {
            "Pause Rollout"
        } else {
            "Resume Rollout"
        };
        if !self.guard_safe_mode_action(format!("{label} {namespace}/{name}"), cx) {
            return;
        }
        self.dispatch_command(ClusterBridgeCommand::SetDeploymentPaused {
            cluster_id,
            namespace,
            name,
            paused,
        });
        cx.notify();
    }

    pub(crate) fn open_rollback_diff_modal(
        &mut self,
        snapshot: &orbit_core::kubernetes::rollouts::RolloutHistorySnapshot,
        target: orbit_core::kubernetes::rollouts::RolloutRevisionInfo,
        cx: &mut Context<Self>,
    ) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        let action_label = format!(
            "Rollback {} {}/{} to Rev #{}",
            snapshot.kind, snapshot.namespace, snapshot.name, target.revision
        );
        if !self.guard_safe_mode_action(action_label, cx) {
            return;
        }
        let diff = orbit_core::kubernetes::rollouts::compute_rollback_diff(
            &snapshot.current_template_yaml,
            &target.template_yaml,
        );
        self.rollback_diff_modal = Some(crate::components::RollbackDiffModalState {
            cluster_id,
            kind: snapshot.kind.clone(),
            namespace: snapshot.namespace.clone(),
            name: snapshot.name.clone(),
            current_revision: snapshot.current_revision,
            target_revision: target.revision,
            source_name: target.source_name,
            change_cause: target.change_cause,
            rollback_patch: target.rollback_patch,
            diff,
            view_mode: crate::components::DryRunDiffViewMode::Unified,
            submitting: false,
            error: None,
        });
        cx.notify();
    }

    pub(crate) fn confirm_rollback_diff_modal(&mut self, cx: &mut Context<Self>) {
        let Some(action_label) = self.rollback_diff_modal.as_ref().and_then(|modal| {
            (!modal.submitting).then(|| {
                format!(
                    "Rollback {} {}/{} to Rev #{}",
                    modal.kind, modal.namespace, modal.name, modal.target_revision
                )
            })
        }) else {
            return;
        };
        if !self.guard_safe_mode_action(action_label, cx) {
            return;
        }
        let cmd = match self.rollback_diff_modal.as_mut() {
            Some(modal) if !modal.submitting => {
                modal.submitting = true;
                modal.error = None;
                ClusterBridgeCommand::RollbackWorkload {
                    cluster_id: modal.cluster_id.clone(),
                    kind: modal.kind.clone(),
                    namespace: modal.namespace.clone(),
                    name: modal.name.clone(),
                    revision: modal.target_revision,
                    rollback_patch: modal.rollback_patch.clone(),
                    change_cause: modal.change_cause.clone(),
                }
            }
            _ => return,
        };
        self.dispatch_command(cmd);
        cx.notify();
    }

    pub(crate) fn render_rollback_diff_modal_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let modal = self.rollback_diff_modal.as_ref()?;
        let theme = OrbitTheme::get(cx).clone();
        let entity = cx.entity().clone();
        let callbacks = crate::components::RollbackDiffModalCallbacks {
            on_close: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.dismiss_dialog_state(
                            crate::shell::dialog::ActiveShellDialog::RollbackDiff,
                            window,
                            cx,
                        );
                    });
                })
            },
            on_confirm: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.confirm_rollback_diff_modal(cx);
                    });
                })
            },
            on_set_unified: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        if let Some(m) = shell.rollback_diff_modal.as_mut() {
                            m.set_view_mode(crate::components::DryRunDiffViewMode::Unified);
                            cx.notify();
                        }
                    });
                })
            },
            on_set_side_by_side: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        if let Some(m) = shell.rollback_diff_modal.as_mut() {
                            m.set_view_mode(crate::components::DryRunDiffViewMode::SideBySide);
                            cx.notify();
                        }
                    });
                })
            },
        };
        Some(crate::components::render_rollback_diff_modal(
            modal, &theme, &callbacks,
        ))
    }
}

#[cfg(test)]
#[path = "../../tests/workload_actions.rs"]
mod tests;
