use gpui::{AnyElement, Context, Window};

use super::super::*;
use crate::components::{
    OrbitActionToast, WorkloadActionDialogState, WorkloadActionModalCallbacks,
    render_workload_action_modal, set_text_input_value,
};
use crate::state::{ClusterBridgeCommand, WorkloadActionKind};
use crate::theme::OrbitTheme;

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
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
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

    pub(crate) fn open_delete_confirm_modal(
        &mut self,
        kind: &str,
        namespace: Option<&str>,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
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
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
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
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        self.dispatch_command(ClusterBridgeCommand::TriggerCronJob {
            cluster_id,
            namespace: namespace.to_string(),
            name: name.to_string(),
        });
        cx.notify();
    }

    pub(crate) fn submit_workload_action_modal(&mut self, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        let cmd = match &self.workload_action_modal.dialog {
            WorkloadActionDialogState::Closed => return,
            WorkloadActionDialogState::Scale(scale) => {
                if !scale.can_submit() {
                    return;
                }
                let Some(replicas) = scale.parsed_replicas() else {
                    return;
                };
                ClusterBridgeCommand::ScaleWorkload {
                    cluster_id,
                    namespace: scale.namespace.clone(),
                    kind: scale.kind.clone(),
                    name: scale.name.clone(),
                    replicas,
                }
            }
            WorkloadActionDialogState::Confirm(confirm) => {
                if !confirm.can_submit() {
                    return;
                }
                let spec = &confirm.dialog.spec;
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
                    _ => return,
                }
            }
        };
        self.workload_action_modal.set_submitting(true);
        self.dispatch_command(cmd);
        cx.notify();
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
                        let is_submitting = match &shell.workload_action_modal.dialog {
                            WorkloadActionDialogState::Scale(s) => s.submitting,
                            WorkloadActionDialogState::Confirm(c) => c.dialog.submitting,
                            WorkloadActionDialogState::Closed => false,
                        };
                        if !is_submitting {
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
            on_decrement: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        let next_value = if let WorkloadActionDialogState::Scale(scale) =
                            &mut shell.workload_action_modal.dialog
                        {
                            scale.decrement();
                            Some(scale.input_value.clone())
                        } else {
                            None
                        };
                        if let Some(value) = next_value {
                            set_text_input_value(
                                &shell.scale_modal_input,
                                value,
                                Some(&shell.suppress_input_sync),
                                window,
                                cx,
                            );
                            cx.notify();
                        }
                    });
                })
            },
            on_increment: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        let next_value = if let WorkloadActionDialogState::Scale(scale) =
                            &mut shell.workload_action_modal.dialog
                        {
                            scale.increment();
                            Some(scale.input_value.clone())
                        } else {
                            None
                        };
                        if let Some(value) = next_value {
                            set_text_input_value(
                                &shell.scale_modal_input,
                                value,
                                Some(&shell.suppress_input_sync),
                                window,
                                cx,
                            );
                            cx.notify();
                        }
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
}
