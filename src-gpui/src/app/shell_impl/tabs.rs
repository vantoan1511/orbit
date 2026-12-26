use gpui::{AnyElement, Context, Window, div, prelude::*};

use super::super::*;
use crate::components::{
    ConfirmDialogCallbacks, ConfirmDialogState, ContextMenuEntry, ContextMenuItem,
    render_confirm_dialog,
};
use crate::navigation::{EditTabTarget, WorkspaceTab, WorkspaceView};
use crate::shell::coordinator::*;
use crate::shell::dialog::ActiveShellDialog;
use crate::state::ClusterBridgeCommand;
use crate::theme::OrbitTheme;

impl OrbitShell {
    pub(crate) fn dispatch_command(&self, cmd: ClusterBridgeCommand) {
        if let Some(cluster_id) = cmd.mutation_cluster_id()
            && self.is_cluster_write_locked(cluster_id)
        {
            tracing::warn!(
                cluster_id,
                command = ?cmd,
                "Blocked mutating bridge command while Production Safe Mode is locked"
            );
            return;
        }
        if let Err(err) = self.command_tx.send(cmd) {
            tracing::warn!(error = %err, "Failed to send command to cluster bridge");
        }
    }

    pub(crate) fn select_workspace_view(&mut self, view: WorkspaceView, cx: &mut Context<Self>) {
        self.inline_edit.cancel();
        self.resources.namespaces.close_all_dropdowns();
        if view != self.sidebar.active_view {
            self.drawer.reset_for_context_change();
        }
        if matches!(
            self.state.connection_state,
            crate::state::ClusterConnectionState::Disconnected
        ) {
            self.tabs.activate_disconnected_session();
            self.tabs.open_tab(WorkspaceTab::View(view));
            self.sidebar.sync_for_view(Some(view));
            self.pending_dock_focus_tab = self.tabs.active_tab();
            cx.notify();
            return;
        }
        for cmd in select_workspace_view_with_tabs(
            &self.state,
            &mut self.sidebar,
            &mut self.resources,
            &mut self.tabs,
            view,
        ) {
            self.dispatch_command(cmd);
        }
        self.pending_dock_focus_tab = self.tabs.active_tab();
        cx.notify();
    }

    pub(crate) fn persist_tabs(&self) {
        if let Some(cmd) = self.tabs.persistence_command() {
            self.dispatch_command(cmd);
        }
    }

    pub(crate) fn sync_active_tab_view(&mut self, prev_view: WorkspaceView) {
        self.sync_active_tab_view_internal(prev_view, true);
    }

    pub(crate) fn sync_active_tab_view_internal(
        &mut self,
        prev_view: WorkspaceView,
        close_namespace_dropdowns: bool,
    ) {
        self.inline_edit.cancel();
        if close_namespace_dropdowns {
            self.resources.namespaces.close_all_dropdowns();
        }
        let active = self.tabs.active_view();
        self.sidebar.sync_for_view(active);
        if self.sidebar.active_view != prev_view {
            self.drawer.reset_for_context_change();
        }
        if let Some(cmd) = load_command_for_active_view(&self.state, &mut self.resources, active) {
            self.dispatch_command(cmd);
        }
        if let Some(sync_cmd) = sync_active_watchers_command(
            &self.state,
            &mut self.resources,
            &self.tabs,
            self.sidebar.active_view,
        ) {
            self.dispatch_command(sync_cmd);
        }
        self.persist_tabs();
    }

    pub(crate) fn activate_tab(
        &mut self,
        tab: impl Into<navigation::WorkspaceTab>,
        cx: &mut Context<Self>,
    ) {
        let prev_view = self.sidebar.active_view;
        self.tabs.set_active_tab(tab);
        self.pending_dock_focus_tab = self.tabs.active_tab();
        self.sync_active_tab_view(prev_view);
        cx.notify();
    }

    pub(crate) fn close_tab(
        &mut self,
        tab: impl Into<navigation::WorkspaceTab>,
        cx: &mut Context<Self>,
    ) {
        self.request_close_tabs_action(
            views::edit::PendingCloseTabsAction::CloseSingle(tab.into()),
            cx,
        );
    }

    pub(crate) fn close_other_tabs(
        &mut self,
        tab: impl Into<navigation::WorkspaceTab>,
        cx: &mut Context<Self>,
    ) {
        self.request_close_tabs_action(
            views::edit::PendingCloseTabsAction::CloseOthers(tab.into()),
            cx,
        );
    }

    pub(crate) fn close_tabs_to_right(
        &mut self,
        tab: impl Into<navigation::WorkspaceTab>,
        cx: &mut Context<Self>,
    ) {
        self.request_close_tabs_action(
            views::edit::PendingCloseTabsAction::CloseRight(tab.into()),
            cx,
        );
    }

    pub(crate) fn close_all_tabs(&mut self, cx: &mut Context<Self>) {
        self.request_close_tabs_action(views::edit::PendingCloseTabsAction::CloseAll, cx);
    }

    pub(crate) fn request_close_tabs_action(
        &mut self,
        action: views::edit::PendingCloseTabsAction,
        cx: &mut Context<Self>,
    ) {
        let dirty = dirty_edit_tabs_for_close_action(&self.tabs, &self.edit_tabs, &action);
        if !dirty.is_empty() {
            let cluster_name = self
                .active_cluster_id()
                .map(|id| self.state.cluster_display_name(id))
                .unwrap_or_else(|| "Cluster".to_string());
            let dialog = build_unsaved_changes_confirm_dialog(&cluster_name, &dirty);
            self.pending_edit_close = Some((action, dialog));
            cx.notify();
            return;
        }
        self.execute_close_tabs_action(action, cx);
    }

    pub(crate) fn confirm_pending_edit_close(&mut self, cx: &mut Context<Self>) {
        if let Some((action, _)) = self.pending_edit_close.take() {
            self.execute_close_tabs_action(action, cx);
        }
    }

    pub(crate) fn execute_close_tabs_action(
        &mut self,
        action: views::edit::PendingCloseTabsAction,
        cx: &mut Context<Self>,
    ) {
        let prev_view = self.sidebar.active_view;
        let closed = match action {
            views::edit::PendingCloseTabsAction::CloseSingle(tab) => self.tabs.close_tab(tab),
            views::edit::PendingCloseTabsAction::CloseOthers(tab) => {
                self.tabs.close_other_tabs(tab)
            }
            views::edit::PendingCloseTabsAction::CloseRight(tab) => {
                self.tabs.close_tabs_to_right(tab)
            }
            views::edit::PendingCloseTabsAction::CloseSubset(targets) => {
                self.tabs.close_tabs_subset(&targets)
            }
            views::edit::PendingCloseTabsAction::CloseAll => self.tabs.close_all_tabs(),
        };
        self.cleanup_closed_log_tabs(closed.logs);
        cleanup_closed_edit_tabs_in_state(&mut self.edit_tabs, closed.edits);
        self.prune_closed_namespace_search_inputs();
        if closed.migration_welcome {
            self.dismiss_migration_welcome(cx);
        }
        if closed.whats_new {
            self.dismiss_whats_new(cx);
        }
        self.sync_active_tab_view(prev_view);
        cx.notify();
    }

    pub(crate) fn dismiss_migration_welcome(&mut self, cx: &mut Context<Self>) {
        if let Some(banner_id) = self.migration_welcome.dismiss() {
            self.dispatch_command(ClusterBridgeCommand::DismissBanner { banner_id });
        }
        if self
            .tabs
            .open_tabs()
            .contains(&WorkspaceTab::MigrationWelcome)
        {
            let prev_view = self.sidebar.active_view;
            self.tabs.close_tab(WorkspaceTab::MigrationWelcome);
            self.sync_active_tab_view(prev_view);
        }
        cx.notify();
    }

    pub(crate) fn dismiss_whats_new(&mut self, cx: &mut Context<Self>) {
        if let Some(version) = self.whats_new.dismiss() {
            self.dispatch_command(ClusterBridgeCommand::SetLastSeenVersion { version });
        }
        let open_whats_new = self
            .tabs
            .open_tabs()
            .iter()
            .find(|tab| matches!(tab, WorkspaceTab::WhatsNew(_)))
            .cloned();
        if let Some(tab) = open_whats_new {
            let prev_view = self.sidebar.active_view;
            self.tabs.close_tab(tab);
            self.sync_active_tab_view(prev_view);
        }
        cx.notify();
    }

    pub(crate) fn open_whats_new_tab(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.state.connection_state,
            crate::state::ClusterConnectionState::Disconnected
        ) {
            self.tabs.activate_disconnected_session();
        }
        let fetch_seq = self.whats_new.open_manual();
        let version = self.whats_new.current_version().to_string();
        if !version.is_empty() {
            self.tabs.open_tab(WorkspaceTab::WhatsNew(version.clone()));
            self.pending_dock_focus_tab = self.tabs.active_tab();
            if let Some(request_seq) = fetch_seq {
                self.dispatch_command(ClusterBridgeCommand::FetchReleaseNotes {
                    request_seq,
                    current_version: version,
                    previous_version: self.whats_new.previous_version().map(ToString::to_string),
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn retry_whats_new_load(&mut self, cx: &mut Context<Self>) {
        let version = self.whats_new.current_version().to_string();
        if version.is_empty() {
            return;
        }
        let request_seq = self.whats_new.retry_load();
        self.dispatch_command(ClusterBridgeCommand::FetchReleaseNotes {
            request_seq,
            current_version: version,
            previous_version: self.whats_new.previous_version().map(ToString::to_string),
        });
        cx.notify();
    }

    pub(crate) fn open_custom_resource_tab(
        &mut self,
        crd: &orbit_core::kubernetes::crds::CrdInfo,
        cx: &mut Context<Self>,
    ) {
        let spec = crd.to_dynamic_spec();
        let tab = crate::navigation::WorkspaceTab::CustomResource(
            crate::navigation::CustomResourceTabTarget { spec: spec.clone() },
        );
        self.tabs.open_tab(tab);
        self.pending_dock_focus_tab = self.tabs.active_tab();
        if let Some(cid) = self.active_cluster_id().map(str::to_string) {
            if self.resources.dynamic_resources.needs_load_for_spec(&cid, &spec) {
                let cmd = self.resources.dynamic_resources.begin_load_for_spec(&cid, spec);
                let _ = self.command_tx.send(cmd);
            }
        }
        cx.notify();
    }

    pub(crate) fn open_dynamic_edit_tab(
        &mut self,
        spec: orbit_core::kubernetes::crds::DynamicResourceSpec,
        namespace: Option<&str>,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        let target = crate::navigation::EditTabTarget::new_dynamic_edit(
            spec.clone(),
            namespace.map(str::to_string),
            name,
        );
        let should_load = !self.edit_tabs.contains_key(&target);
        self.tabs
            .open_tab(crate::navigation::WorkspaceTab::Edit(target.clone()));
        self.pending_dock_focus_tab = self.tabs.active_tab();

        if should_load && let Some(cid) = cluster_id {
            let request_id = self.next_edit_request_id;
            self.next_edit_request_id = self.next_edit_request_id.wrapping_add(1);
            let mut entry = views::edit::EditTabEntry::new(target.clone(), request_id);
            entry.session.mode = orbit_core::kubernetes::edit_forms::EditMode::Yaml;
            self.edit_tabs.insert(target.clone(), entry);
            let _ = self
                .command_tx
                .send(ClusterBridgeCommand::LoadDynamicResourceForEdit {
                    cluster_id: cid,
                    request_id,
                    spec,
                    namespace: target.namespace,
                    name: target.name,
                });
        }
        cx.notify();
    }

    pub(crate) fn open_edit_tab(
        &mut self,
        kind: &str,
        namespace: Option<&str>,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        if let Some(cmd) = open_edit_tab_in_state(
            &mut self.tabs,
            &mut self.edit_tabs,
            &mut self.next_edit_request_id,
            cluster_id.as_deref(),
            kind,
            namespace,
            name,
        ) {
            self.dispatch_command(cmd);
        }
        self.pending_dock_focus_tab = self.tabs.active_tab();
        cx.notify();
    }

    pub(crate) fn open_create_tab(
        &mut self,
        kind: &str,
        default_namespace: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if open_create_tab_in_state(&mut self.tabs, &mut self.edit_tabs, kind, default_namespace) {
            self.pending_dock_focus_tab = self.tabs.active_tab();
            cx.notify();
        }
    }

    pub(crate) fn open_clone_tab(
        &mut self,
        kind: &str,
        namespace: Option<&str>,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        if let Some(cmd) = open_clone_tab_in_state(
            &mut self.tabs,
            &mut self.edit_tabs,
            &mut self.next_edit_request_id,
            cluster_id.as_deref(),
            kind,
            namespace,
            name,
        ) {
            self.dispatch_command(cmd);
        }
        self.pending_dock_focus_tab = self.tabs.active_tab();
        cx.notify();
    }

    pub(crate) fn workload_add_callback(
        &self,
        view: WorkspaceView,
        kind: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<views::ActionCallback> {
        self.namespaced_add_callback(view, kind, cx)
    }

    pub(crate) fn namespaced_add_callback(
        &self,
        view: WorkspaceView,
        kind: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<views::ActionCallback> {
        self.active_cluster_id()?;
        let entity = cx.entity().clone();
        Some(std::rc::Rc::new(move |_, cx| {
            entity.update(cx, |shell, cx| {
                let ns = views::resolve_create_namespace(&shell.resources.namespaces, view);
                shell.open_create_tab(kind, ns.as_deref(), cx);
            });
        }))
    }

    pub(crate) fn cluster_add_callback(
        &self,
        kind: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<views::ActionCallback> {
        self.active_cluster_id()?;
        let entity = cx.entity().clone();
        Some(std::rc::Rc::new(move |_, cx| {
            entity.update(cx, |shell, cx| {
                shell.open_create_tab(kind, None, cx);
            });
        }))
    }

    pub(crate) fn multi_kind_add_callback(
        &self,
        view: Option<WorkspaceView>,
        direct_kind: Option<&'static str>,
        options: &'static [(&'static str, &'static str)],
        cx: &mut Context<Self>,
    ) -> Option<views::AddMenuCallback> {
        self.active_cluster_id()?;
        let entity = cx.entity().clone();
        Some(std::rc::Rc::new(move |event, window, cx| {
            let entity_for_menu = entity.clone();
            entity.update(cx, |shell, cx| {
                if let Some(kind) = direct_kind {
                    let ns = view.and_then(|v| {
                        views::resolve_create_namespace(&shell.resources.namespaces, v)
                    });
                    shell.open_create_tab(kind, ns.as_deref(), cx);
                    return;
                }

                let entries = options
                    .iter()
                    .map(|&(kind, label)| {
                        let e = entity_for_menu.clone();
                        ContextMenuEntry::Item(
                            ContextMenuItem::new(
                                format!("add-{}", kind.to_ascii_lowercase()),
                                label,
                            )
                            .icon(lucide_icons::Icon::Plus)
                            .on_select(move |_, cx| {
                                e.update(cx, |shell, cx| {
                                    let ns = view.and_then(|v| {
                                        views::resolve_create_namespace(
                                            &shell.resources.namespaces,
                                            v,
                                        )
                                    });
                                    shell.open_create_tab(kind, ns.as_deref(), cx);
                                });
                            }),
                        )
                    })
                    .collect();

                shell.open_context_menu(event.position(), entries, window, cx);
            });
        }))
    }

    pub(crate) fn reload_edit_tab(&mut self, target: &EditTabTarget, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.active_cluster_id().map(str::to_string) else {
            return;
        };
        let Some(entry) = self.edit_tabs.get_mut(target) else {
            return;
        };
        let request_id = self.next_edit_request_id;
        self.next_edit_request_id = self.next_edit_request_id.saturating_add(1);
        entry.session.begin_reload(request_id);
        let cmd = if let Some(spec) = target.dynamic_spec.clone() {
            ClusterBridgeCommand::LoadDynamicResourceForEdit {
                cluster_id,
                request_id,
                spec,
                namespace: target.namespace.clone(),
                name: target.name.clone(),
            }
        } else {
            ClusterBridgeCommand::LoadResourceForEdit {
                cluster_id,
                request_id,
                kind: target.kind.clone(),
                namespace: target.namespace.clone(),
                name: target.name.clone(),
            }
        };
        self.dispatch_command(cmd);
        cx.notify();
    }

    pub(crate) fn submit_edit_tab_save(&mut self, target: &EditTabTarget, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.active_cluster_id().map(str::to_string) else {
            return;
        };
        let (payload, resolved_create_ns) = match self.edit_tabs.get_mut(target) {
            Some(entry) => {
                if !entry.session.can_save() {
                    return;
                }
                match entry.session.prepare_save_payload() {
                    Ok(raw_json) => (raw_json, entry.session.resolved_create_namespace()),
                    Err(_) => {
                        cx.notify();
                        return;
                    }
                }
            }
            None => return,
        };
        let request_id = self.next_edit_request_id;
        self.next_edit_request_id = self.next_edit_request_id.saturating_add(1);
        self.dry_run_diff_modal = Some(crate::components::DryRunDiffModalState::new(
            request_id,
            target.clone(),
            payload.clone(),
            resolved_create_ns.clone(),
        ));
        self.dispatch_dry_run_command(
            cluster_id,
            request_id,
            target,
            resolved_create_ns,
            payload,
        );
        cx.notify();
    }

    fn dispatch_dry_run_command(
        &mut self,
        cluster_id: String,
        request_id: u64,
        target: &EditTabTarget,
        resolved_create_ns: Option<String>,
        payload: serde_json::Value,
    ) {
        if target.is_create() {
            self.dispatch_command(ClusterBridgeCommand::DryRunCreateResource {
                cluster_id,
                request_id,
                kind: target.kind.clone(),
                namespace: resolved_create_ns,
                raw_json: payload,
            });
        } else if let Some(spec) = target.dynamic_spec.clone() {
            self.dispatch_command(ClusterBridgeCommand::DryRunApplyDynamicResource {
                cluster_id,
                request_id,
                spec,
                namespace: target.namespace.clone(),
                name: target.name.clone(),
                raw_json: payload,
            });
        } else {
            self.dispatch_command(ClusterBridgeCommand::DryRunApplyResource {
                cluster_id,
                request_id,
                kind: target.kind.clone(),
                namespace: target.namespace.clone(),
                name: target.name.clone(),
                raw_json: payload,
            });
        }
    }

    pub(crate) fn retry_dry_run_diff(&mut self, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.active_cluster_id().map(str::to_string) else {
            return;
        };
        let request_id = self.next_edit_request_id;
        self.next_edit_request_id = self.next_edit_request_id.saturating_add(1);
        let (target, resolved_create_ns, payload) = match self.dry_run_diff_modal.as_mut() {
            Some(modal) => {
                modal.begin_retry(request_id);
                (
                    modal.target.clone(),
                    modal.resolved_create_namespace.clone(),
                    modal.payload.clone(),
                )
            }
            None => return,
        };
        self.dispatch_dry_run_command(
            cluster_id,
            request_id,
            &target,
            resolved_create_ns,
            payload,
        );
        cx.notify();
    }

    pub(crate) fn confirm_dry_run_apply(&mut self, cx: &mut Context<Self>) {
        let Some((target, resolved_create_ns, display_name)) = self
            .dry_run_diff_modal
            .as_ref()
            .filter(|m| m.can_apply())
            .map(|m| {
                let name = if m.target.name.trim().is_empty() {
                    m.payload
                        .get("metadata")
                        .and_then(|meta| meta.get("name"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                } else {
                    m.target.name.clone()
                };
                (
                    m.target.clone(),
                    m.resolved_create_namespace.clone(),
                    name,
                )
            })
        else {
            return;
        };
        let verb = if target.is_create() {
            "Create"
        } else {
            "Apply changes to"
        };
        let action_label = if display_name.is_empty() {
            format!("{verb} {}", target.kind)
        } else {
            format!("{verb} {} \"{display_name}\"", target.kind)
        };
        if !self.guard_safe_mode_action(action_label, cx) {
            return;
        }
        let Some(cluster_id) = self.active_cluster_id().map(str::to_string) else {
            return;
        };
        let request_id = self.next_edit_request_id;
        let payload = match self.edit_tabs.get_mut(&target) {
            Some(entry) => {
                if !entry.session.can_save() {
                    self.dry_run_diff_modal = None;
                    cx.notify();
                    return;
                }
                match entry.session.begin_save(request_id) {
                    Ok(raw_json) => raw_json,
                    Err(_) => {
                        self.dry_run_diff_modal = None;
                        cx.notify();
                        return;
                    }
                }
            }
            None => {
                self.dry_run_diff_modal = None;
                cx.notify();
                return;
            }
        };
        self.dry_run_diff_modal = None;
        self.next_edit_request_id = self.next_edit_request_id.saturating_add(1);
        if target.is_create() {
            self.dispatch_command(ClusterBridgeCommand::CreateResource {
                cluster_id,
                request_id,
                kind: target.kind,
                namespace: resolved_create_ns,
                raw_json: payload,
            });
        } else if let Some(spec) = target.dynamic_spec {
            self.dispatch_command(ClusterBridgeCommand::ApplyDynamicResource {
                cluster_id,
                request_id,
                spec,
                namespace: target.namespace,
                name: target.name,
                raw_json: payload,
            });
        } else {
            self.dispatch_command(ClusterBridgeCommand::ApplyResource {
                cluster_id,
                request_id,
                kind: target.kind,
                namespace: target.namespace,
                name: target.name,
                raw_json: payload,
            });
        }
        cx.notify();
    }

    pub(crate) fn ensure_edit_tab_entities(
        &mut self,
        target: &EditTabTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui::component::input::{InputEvent, InputState};
        use gpui::component::select::{SearchableVec, SelectEvent, SelectState};

        let namespaces_revision = self.resources.namespaces.data_revision;
        let namespace_source = &self.resources.namespaces.namespaces;

        let Some(entry) = self.edit_tabs.get_mut(target) else {
            return;
        };
        let yaml_snapshot = entry.session.yaml_content.clone();
        let form_revision = entry.session.form_structure_revision;
        let form_specs = views::edit::collect_session_form_input_specs(&entry.session);
        let needs_namespace_select = entry.session.is_create()
            && views::edit::is_namespaced_kind(&entry.session.target.kind);
        let current_ns = entry.session.create_namespace.clone();

        if entry.entities.is_none() {
            let mut entities = views::edit::EditTabEntities::new(&yaml_snapshot, window, cx);
            let target_clone = target.clone();
            let suppress = std::rc::Rc::clone(&entities.suppress_events);
            let sub = cx.subscribe_in(
                &entities.yaml_editor,
                window,
                move |shell, editor, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) && !suppress.get() {
                        let next_yaml = editor.read(cx).value().to_string();
                        if let Some(entry) = shell.edit_tabs.get_mut(&target_clone) {
                            if let Some(ent) = entry.entities.as_mut() {
                                ent.synced_editor_yaml = next_yaml.clone();
                            }
                            entry.session.update_yaml_from_editor(next_yaml);
                            cx.notify();
                        }
                    }
                },
            );
            entities.subscriptions.push(sub);
            entry.entities = Some(entities);
        }

        let Some(entities) = entry.entities.as_mut() else {
            return;
        };
        entities.sync_yaml_editor(&yaml_snapshot, window, cx);

        if entities.synced_form_revision != form_revision {
            entities.form_inputs.clear();
            // Keep index 0 subscription (yaml_editor), drop stale form input subscriptions
            entities.subscriptions.truncate(1);
            for (field_id, initial_val, placeholder) in form_specs {
                let input_state = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(placeholder)
                        .default_value(initial_val)
                });
                let target_clone = target.clone();
                let key_clone = field_id.clone();
                let suppress = std::rc::Rc::clone(&entities.suppress_events);
                let sub = cx.subscribe_in(
                    &input_state,
                    window,
                    move |shell, input, event: &InputEvent, _window, cx| {
                        if matches!(event, InputEvent::Change) && !suppress.get() {
                            let val = input.read(cx).value().to_string();
                            if let Some(entry) = shell.edit_tabs.get_mut(&target_clone) {
                                if key_clone == "create:name" {
                                    entry.session.update_create_name(val);
                                } else {
                                    entry.session.update_form_model(
                                        |model| {
                                            views::edit::apply_input_value_to_form(
                                                model, &key_clone, val,
                                            );
                                        },
                                        false,
                                    );
                                }
                                cx.notify();
                            }
                        }
                    },
                );
                entities.subscriptions.push(sub);
                entities.form_inputs.insert(field_id, input_state);
            }
            entities.synced_form_revision = form_revision;
        }

        if needs_namespace_select {
            match entities.create_namespace_select.as_ref() {
                None => {
                    let available_namespaces: Vec<String> =
                        namespace_source.iter().map(|ns| ns.name.clone()).collect();
                    let items = views::edit::resolve_create_namespace_options(
                        &available_namespaces,
                        current_ns.as_deref(),
                    );
                    let initial_ix = views::edit::find_namespace_option_index(
                        &items,
                        current_ns.as_deref(),
                    );
                    let ns_select = cx.new(|cx| {
                        SelectState::new(SearchableVec::new(items), initial_ix, window, cx)
                            .searchable(true)
                    });
                    let target_clone = target.clone();
                    let suppress = std::rc::Rc::clone(&entities.suppress_events);
                    let sub = cx.subscribe_in(
                        &ns_select,
                        window,
                        move |shell,
                              _select,
                              event: &SelectEvent<SearchableVec<gpui::SharedString>>,
                              _window,
                              cx| {
                            if let SelectEvent::Confirm(Some(ns)) = event
                                && !suppress.get()
                                && let Some(entry) = shell.edit_tabs.get_mut(&target_clone)
                            {
                                let next_ns = ns.to_string();
                                entry.session.update_create_namespace(next_ns.clone());
                                if let Some(ent) = entry.entities.as_mut() {
                                    ent.synced_create_namespace = Some(next_ns);
                                }
                                cx.notify();
                            }
                        },
                    );
                    entities.create_namespace_select = Some(ns_select);
                    entities.namespace_select_subscription = Some(sub);
                    entities.synced_namespaces_revision = namespaces_revision;
                    entities.synced_create_namespace = current_ns;
                }
                Some(ns_select)
                    if entities.synced_namespaces_revision != namespaces_revision
                        || entities.synced_create_namespace != current_ns =>
                {
                    let namespace_changed = entities.synced_create_namespace != current_ns;
                    let available_namespaces: Vec<String> =
                        namespace_source.iter().map(|ns| ns.name.clone()).collect();
                    let items = views::edit::resolve_create_namespace_options(
                        &available_namespaces,
                        current_ns.as_deref(),
                    );
                    entities.suppress_events.set(true);
                    ns_select.update(cx, |select, cx| {
                        select.set_items(SearchableVec::new(items), window, cx);
                        if namespace_changed {
                            match current_ns.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                                Some(ns) => {
                                    select.set_selected_value(
                                        &gpui::SharedString::from(ns),
                                        window,
                                        cx,
                                    );
                                }
                                None => {
                                    select.set_selected_index(None, window, cx);
                                }
                            }
                        }
                    });
                    entities.suppress_events.set(false);
                    entities.synced_namespaces_revision = namespaces_revision;
                    entities.synced_create_namespace = current_ns;
                }
                Some(_) => {}
            }
        }
    }

    pub(crate) fn render_edit_tab_content(
        &mut self,
        target: &EditTabTarget,
        theme: &OrbitTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.ensure_edit_tab_entities(target, window, cx);
        let Some(entry) = self.edit_tabs.get(target) else {
            return div().flex_1().into_any_element();
        };

        let entity = cx.entity().clone();
        let target_cancel = target.clone();
        let target_save = target.clone();
        let target_retry = target.clone();
        let target_mode = target.clone();
        let target_subtab = target.clone();
        let target_mutate = target.clone();

        let callbacks = views::edit::EditViewCallbacks {
            on_cancel: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    let t = target_cancel.clone();
                    e.update(cx, |shell, cx| {
                        shell.close_tab(WorkspaceTab::Edit(t), cx);
                    });
                })
            },
            on_save: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    let t = target_save.clone();
                    e.update(cx, |shell, cx| {
                        shell.submit_edit_tab_save(&t, cx);
                    });
                })
            },
            on_retry_load: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    let t = target_retry.clone();
                    e.update(cx, |shell, cx| {
                        shell.reload_edit_tab(&t, cx);
                    });
                })
            },
            on_toggle_yaml_mode: {
                let e = entity.clone();
                std::rc::Rc::new(move |is_yaml, _, cx| {
                    let t = target_mode.clone();
                    let next_mode = if is_yaml {
                        orbit_core::kubernetes::edit_forms::EditMode::Yaml
                    } else {
                        orbit_core::kubernetes::edit_forms::EditMode::Form
                    };
                    e.update(cx, |shell, cx| {
                        if let Some(entry) = shell.edit_tabs.get_mut(&t) {
                            let _ = entry.session.switch_mode(next_mode);
                            cx.notify();
                        }
                    });
                })
            },
            on_select_sub_tab: {
                let e = entity.clone();
                std::rc::Rc::new(move |sub_tab, _, cx| {
                    let t = target_subtab.clone();
                    e.update(cx, |shell, cx| {
                        if let Some(entry) = shell.edit_tabs.get_mut(&t) {
                            entry.session.active_sub_tab = sub_tab;
                            cx.notify();
                        }
                    });
                })
            },
            on_select_container: {
                let e = entity.clone();
                let t = target.clone();
                std::rc::Rc::new(move |container_idx, _, cx| {
                    let t = t.clone();
                    e.update(cx, |shell, cx| {
                        if let Some(entry) = shell.edit_tabs.get_mut(&t) {
                            entry.session.active_container_index = container_idx;
                            cx.notify();
                        }
                    });
                })
            },
            on_mutate_form: {
                let e = entity.clone();
                std::rc::Rc::new(move |mutator, structural, _, cx| {
                    let t = target_mutate.clone();
                    e.update(cx, |shell, cx| {
                        if let Some(entry) = shell.edit_tabs.get_mut(&t) {
                            entry.session.update_form_model(mutator, structural);
                            cx.notify();
                        }
                    });
                })
            },
        };

        views::edit::render_edit_view(&entry.session, entry.entities.as_ref(), theme, &callbacks)
    }

    pub(crate) fn render_confirm_dialog_overlay(
        &self,
        kind: ActiveShellDialog,
        dialog: &ConfirmDialogState,
        on_confirm_action: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let entity = cx.entity().clone();
        let on_cancel: crate::components::ConfirmDialogCallback = {
            let e = entity.clone();
            std::rc::Rc::new(move |window, cx| {
                e.update(cx, |shell, cx| {
                    shell.dismiss_dialog_state(kind, window, cx);
                });
            })
        };
        let on_confirm: crate::components::ConfirmDialogCallback = {
            let e = entity.clone();
            std::rc::Rc::new(move |_, cx| {
                e.update(cx, |shell, cx| {
                    on_confirm_action(shell, cx);
                });
            })
        };
        render_confirm_dialog(
            dialog,
            Some(&self.confirm_dialog_input),
            &theme,
            &ConfirmDialogCallbacks {
                on_close: on_cancel,
                on_submit: on_confirm,
            },
        )
    }

    pub(crate) fn render_pending_edit_close_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (_, dialog) = self.pending_edit_close.as_ref()?;
        Some(self.render_confirm_dialog_overlay(
            ActiveShellDialog::PendingEditClose,
            dialog,
            Self::confirm_pending_edit_close,
            cx,
        ))
    }

    pub(crate) fn render_stop_all_port_forwards_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dialog = self.pending_stop_all_port_forwards.as_ref()?;
        Some(self.render_confirm_dialog_overlay(
            ActiveShellDialog::StopAllPortForwards,
            dialog,
            Self::confirm_stop_all_port_forwards,
            cx,
        ))
    }

    pub(crate) fn render_dry_run_diff_modal_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = OrbitTheme::get(cx).clone();
        let modal = self.dry_run_diff_modal.as_ref()?;
        let shell_close = cx.entity().clone();
        let shell_apply = cx.entity().clone();
        let shell_retry = cx.entity().clone();
        let shell_unified = cx.entity().clone();
        let shell_sbs = cx.entity().clone();

        let callbacks = crate::components::DryRunDiffModalCallbacks {
            on_close: std::rc::Rc::new(move |window, app| {
                shell_close.update(app, |shell, cx| {
                    shell.dismiss_dialog_state(ActiveShellDialog::DryRunDiff, window, cx);
                });
            }),
            on_apply: std::rc::Rc::new(move |_window, app| {
                shell_apply.update(app, |shell, cx| {
                    shell.confirm_dry_run_apply(cx);
                });
            }),
            on_retry: std::rc::Rc::new(move |_window, app| {
                shell_retry.update(app, |shell, cx| {
                    shell.retry_dry_run_diff(cx);
                });
            }),
            on_set_mode_unified: std::rc::Rc::new(move |_window, app| {
                shell_unified.update(app, |shell, cx| {
                    if let Some(m) = shell.dry_run_diff_modal.as_mut() {
                        m.set_view_mode(crate::components::DryRunDiffViewMode::Unified);
                        cx.notify();
                    }
                });
            }),
            on_set_mode_side_by_side: std::rc::Rc::new(move |_window, app| {
                shell_sbs.update(app, |shell, cx| {
                    if let Some(m) = shell.dry_run_diff_modal.as_mut() {
                        m.set_view_mode(crate::components::DryRunDiffViewMode::SideBySide);
                        cx.notify();
                    }
                });
            }),
        };

        Some(crate::components::render_dry_run_diff_modal(
            modal,
            &theme,
            &callbacks,
        ))
    }
}
