use gpui::{AnyElement, App, ClipboardItem, Context, Window};

use super::super::*;
use crate::components::{
    PortForwardInputs, PortForwardModalCallbacks, PortForwardModalField, PortForwardModalState,
    PortForwardResourceOption, extract_ports_from_deployment, extract_ports_from_pod,
    extract_ports_from_replicaset, extract_ports_from_service, extract_ports_from_statefulset,
    render_port_forward_modal,
};
use crate::shell::coordinator::*;
use crate::state::{ClusterBridgeCommand, ClusterConnectionState};
use crate::theme::OrbitTheme;

impl OrbitShell {
    pub(crate) fn subscribe_port_forward_input(
        input: &gpui::Entity<gpui::component::input::InputState>,
        field: PortForwardModalField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Subscription {
        use gpui::component::input::InputEvent;

        cx.subscribe_in(
            input,
            window,
            move |shell, input, event: &InputEvent, _window, cx| match event {
                InputEvent::Change => {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        let value = input.read(cx).value().to_string();
                        match field {
                            PortForwardModalField::LocalPort => m.local_port_input = value,
                            PortForwardModalField::RemotePort => m.remote_port_input = value,
                            PortForwardModalField::ResourceName => {}
                        }
                        m.error = None;
                        cx.notify();
                    }
                }
                InputEvent::Focus => {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.active_field = field;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => {
                    shell.submit_port_forward_modal(cx);
                }
                InputEvent::Blur => {}
            },
        )
    }

    pub(crate) fn init_port_forward_inputs(
        &mut self,
        modal: &PortForwardModalState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inputs = PortForwardInputs::new(
            &modal.local_port_input,
            &modal.remote_port_input,
            window,
            cx,
        );
        let local_sub = Self::subscribe_port_forward_input(
            &inputs.local,
            PortForwardModalField::LocalPort,
            window,
            cx,
        );
        let remote_sub = Self::subscribe_port_forward_input(
            &inputs.remote,
            PortForwardModalField::RemotePort,
            window,
            cx,
        );
        inputs.focus_field(modal.active_field, window, cx);
        self.port_forward_inputs = Some(inputs);
        self.port_forward_subscriptions = vec![local_sub, remote_sub];
    }

    pub(crate) fn focus_port_forward_field(
        &self,
        field: PortForwardModalField,
        window: &mut Window,
        cx: &mut App,
    ) {
        if field == PortForwardModalField::ResourceName {
            self.dialog_focus_handle.focus(window, cx);
        } else if let Some(inputs) = &self.port_forward_inputs {
            inputs.focus_field(field, window, cx);
        }
    }

    pub(crate) fn close_port_forward_modal(&mut self) {
        self.port_forward_modal = None;
        self.port_forward_inputs = None;
        self.port_forward_subscriptions.clear();
    }

    pub(crate) fn sync_port_forward_inputs(&self, window: &mut Window, cx: &mut App) {
        if let (Some(modal), Some(inputs)) = (&self.port_forward_modal, &self.port_forward_inputs) {
            inputs.sync_from_state(modal, window, cx);
        }
    }

    pub(crate) fn open_port_forward_target_modal(
        &mut self,
        namespace: &str,
        kind: &str,
        name: &str,
        detected_ports: Vec<u16>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ClusterConnectionState::Connected { cluster_id, .. } = &self.state.connection_state
        else {
            return;
        };
        let cluster_id = cluster_id.clone();
        let cluster_name = self.state.cluster_display_name(&cluster_id);
        let active_local_ports: Vec<u16> = self
            .resources
            .port_forwards
            .port_forwards
            .iter()
            .map(|pf| pf.local_port)
            .collect();
        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
        self.context_menu.close();
        let modal = PortForwardModalState::new_targeted(
            cluster_id,
            cluster_name,
            namespace,
            kind,
            name,
            detected_ports,
            active_local_ports,
        );
        self.init_port_forward_inputs(&modal, window, cx);
        self.port_forward_modal = Some(modal);
        cx.notify();
    }

    pub(crate) fn open_port_forward_create_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ClusterConnectionState::Connected { cluster_id, .. } = &self.state.connection_state
        else {
            return;
        };
        let cluster_id = cluster_id.clone();
        let cluster_name = self.state.cluster_display_name(&cluster_id);
        if self
            .resources
            .namespaces
            .needs_load_for_cluster(&cluster_id)
        {
            let cmd = self
                .resources
                .namespaces
                .begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }
        if self.resources.services.needs_load_for_cluster(&cluster_id) {
            let cmd = self.resources.services.begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }
        if self.resources.pods.needs_load_for_cluster(&cluster_id) {
            let cmd = self.resources.pods.begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }
        if self
            .resources
            .deployments
            .needs_load_for_cluster(&cluster_id)
        {
            let cmd = self
                .resources
                .deployments
                .begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }
        if self
            .resources
            .statefulsets
            .needs_load_for_cluster(&cluster_id)
        {
            let cmd = self
                .resources
                .statefulsets
                .begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }
        if self
            .resources
            .replicasets
            .needs_load_for_cluster(&cluster_id)
        {
            let cmd = self
                .resources
                .replicasets
                .begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }

        let available_namespaces: Vec<String> = self
            .resources
            .namespaces
            .namespaces
            .iter()
            .map(|ns| ns.name.clone())
            .collect();
        let mut resources = Vec::new();
        for svc in &self.resources.services.services {
            resources.push(PortForwardResourceOption {
                namespace: svc.namespace.clone(),
                kind: "Service".to_string(),
                name: svc.name.clone(),
                ports: extract_ports_from_service(svc),
            });
        }
        for pod in &self.resources.pods.pods {
            resources.push(PortForwardResourceOption {
                namespace: pod.namespace.clone(),
                kind: "Pod".to_string(),
                name: pod.name.clone(),
                ports: extract_ports_from_pod(pod),
            });
        }
        for dep in &self.resources.deployments.deployments {
            resources.push(PortForwardResourceOption {
                namespace: dep.namespace.clone(),
                kind: "Deployment".to_string(),
                name: dep.name.clone(),
                ports: extract_ports_from_deployment(dep),
            });
        }
        for ss in &self.resources.statefulsets.statefulsets {
            resources.push(PortForwardResourceOption {
                namespace: ss.namespace.clone(),
                kind: "StatefulSet".to_string(),
                name: ss.name.clone(),
                ports: extract_ports_from_statefulset(ss),
            });
        }
        for rs in &self.resources.replicasets.replicasets {
            resources.push(PortForwardResourceOption {
                namespace: rs.namespace.clone(),
                kind: "ReplicaSet".to_string(),
                name: rs.name.clone(),
                ports: extract_ports_from_replicaset(rs),
            });
        }
        let active_local_ports: Vec<u16> = self
            .resources
            .port_forwards
            .port_forwards
            .iter()
            .map(|pf| pf.local_port)
            .collect();

        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
        self.context_menu.close();
        let modal = PortForwardModalState::new_create(
            cluster_id,
            cluster_name,
            available_namespaces,
            resources,
            active_local_ports,
        );
        self.init_port_forward_inputs(&modal, window, cx);
        self.port_forward_modal = Some(modal);
        cx.notify();
    }

    pub(crate) fn submit_port_forward_modal(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = self.port_forward_modal.as_mut() else {
            return;
        };
        if !modal.can_submit() {
            return;
        }
        let Some(local_port) = modal.parsed_local_port() else {
            return;
        };
        let Some(remote_port) = modal.parsed_remote_port() else {
            return;
        };
        modal.submitting = true;
        modal.error = None;
        let cmd = ClusterBridgeCommand::StartPortForward {
            cluster_id: modal.cluster_id.clone(),
            namespace: modal.namespace.trim().to_string(),
            kind: modal.kind.clone(),
            name: modal.name.trim().to_string(),
            local_port,
            remote_port,
        };
        self.dispatch_command(cmd);
        cx.notify();
    }

    pub(crate) fn open_port_forward_in_browser(&mut self, local_port: u16, cx: &mut App) {
        let url = views::port_forward::format_port_forward_url(local_port);
        cx.open_url(&url);
    }

    pub(crate) fn copy_port_forward_url(&mut self, local_port: u16, cx: &mut Context<Self>) {
        let url = views::port_forward::format_port_forward_url(local_port);
        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
        self.action_toast
            .show_success("Copied URL", format!("Copied {url} to clipboard"));
        cx.notify();
    }

    pub(crate) fn copy_images_to_clipboard(&mut self, images: &[String], cx: &mut Context<Self>) {
        let Some(text) = views::format_images_for_clipboard(images) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        self.action_toast
            .show_success("Copied Image", format!("Copied {text} to clipboard"));
        cx.notify();
    }

    pub(crate) fn stop_port_forward(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        self.resources.port_forwards.mark_stopping(&id);
        self.dispatch_command(ClusterBridgeCommand::StopPortForward { cluster_id, id });
        cx.notify();
    }

    pub(crate) fn stop_selected_port_forwards(&mut self, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        let ids: Vec<String> = self
            .resources
            .port_forwards
            .selected_ids
            .iter()
            .cloned()
            .collect();
        if ids.is_empty() {
            return;
        }
        for id in &ids {
            self.resources.port_forwards.mark_stopping(id);
        }
        self.dispatch_command(ClusterBridgeCommand::StopSelectedPortForwards { cluster_id, ids });
        cx.notify();
    }

    pub(crate) fn request_stop_all_port_forwards(&mut self, cx: &mut Context<Self>) {
        let active_count = self.resources.port_forwards.port_forwards.len();
        if active_count == 0 {
            return;
        }
        let cluster_name = self
            .active_cluster_id()
            .map(|id| self.state.cluster_display_name(id))
            .unwrap_or_else(|| "Cluster".to_string());
        self.pending_stop_all_port_forwards = Some(build_stop_all_port_forwards_confirm_dialog(
            &cluster_name,
            active_count,
        ));
        cx.notify();
    }

    pub(crate) fn confirm_stop_all_port_forwards(&mut self, cx: &mut Context<Self>) {
        if self.pending_stop_all_port_forwards.take().is_some() {
            self.stop_all_port_forwards(cx);
        }
    }

    pub(crate) fn stop_all_port_forwards(&mut self, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        let ids: Vec<String> = self
            .resources
            .port_forwards
            .port_forwards
            .iter()
            .map(|pf| pf.id.clone())
            .collect();
        for id in ids {
            self.resources.port_forwards.mark_stopping(&id);
        }
        self.dispatch_command(ClusterBridgeCommand::StopAllPortForwards { cluster_id });
        cx.notify();
    }

    pub(crate) fn render_port_forward_modal_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let modal = self.port_forward_modal.as_ref()?;
        let inputs = self.port_forward_inputs.as_ref()?;
        let theme = OrbitTheme::get(cx).clone();
        let close_entity = cx.entity().clone();
        let submit_entity = cx.entity().clone();
        let focus_entity = cx.entity().clone();
        let port_entity = cx.entity().clone();
        let kind_entity = cx.entity().clone();
        let ns_entity = cx.entity().clone();
        let res_entity = cx.entity().clone();

        let callbacks = PortForwardModalCallbacks {
            on_close: std::rc::Rc::new(move |window, cx| {
                close_entity.update(cx, |shell, cx| {
                    if !shell
                        .port_forward_modal
                        .as_ref()
                        .is_some_and(|m| m.submitting)
                    {
                        shell.close_port_forward_modal();
                        shell.focus_handle.focus(window, cx);
                        cx.notify();
                    }
                });
            }),
            on_submit: std::rc::Rc::new(move |_, cx| {
                submit_entity.update(cx, |shell, cx| {
                    shell.submit_port_forward_modal(cx);
                });
            }),
            on_focus_field: std::rc::Rc::new(move |field, window, cx| {
                focus_entity.update(cx, |shell, cx| {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.active_field = field;
                        shell.focus_port_forward_field(field, window, cx);
                        cx.notify();
                    }
                });
            }),
            on_select_detected_port: std::rc::Rc::new(move |port, window, cx| {
                port_entity.update(cx, |shell, cx| {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.select_detected_port(port);
                        shell.sync_port_forward_inputs(window, cx);
                        cx.notify();
                    }
                });
            }),
            on_select_kind: std::rc::Rc::new(move |kind, window, cx| {
                kind_entity.update(cx, |shell, cx| {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.set_kind(&kind);
                        shell.sync_port_forward_inputs(window, cx);
                        cx.notify();
                    }
                });
            }),
            on_select_namespace: std::rc::Rc::new(move |ns, window, cx| {
                ns_entity.update(cx, |shell, cx| {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.set_namespace(&ns);
                        shell.sync_port_forward_inputs(window, cx);
                        cx.notify();
                    }
                });
            }),
            on_select_resource: std::rc::Rc::new(move |name, window, cx| {
                res_entity.update(cx, |shell, cx| {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.select_resource(&name);
                        shell.sync_port_forward_inputs(window, cx);
                        cx.notify();
                    }
                });
            }),
        };

        Some(render_port_forward_modal(modal, inputs, &theme, &callbacks))
    }
}
