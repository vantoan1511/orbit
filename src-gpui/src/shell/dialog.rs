use std::cell::Cell;
use std::rc::Rc;

use gpui::component::WindowExt as _;
use gpui::component::dialog::{AlertDialog, Dialog};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, KeyDownEvent, Subscription, Window, div,
    prelude::*, px,
};

use crate::components::{
    CommandPaletteKeyResult, ConfirmDialogKeyResult, PortForwardModalKeyResult,
    WorkloadActionDialogState, WorkloadActionModalKeyResult, focus_text_input,
    set_text_input_value,
};
use crate::state::{AddClusterKeyResult, COMMAND_PALETTE_KEY_CONTEXT};
use crate::{
    CommandPaletteNextCategory, CommandPalettePrevCategory, OpenCommandPalette, OpenSettings,
    OrbitShell,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveShellDialog {
    AddCluster,
    EditCluster,
    PortForward,
    PendingEditClose,
    DryRunDiff,
    RollbackDiff,
    NodeDrain,
    WorkloadScale,
    WorkloadConfirm,
    StopAllPortForwards,
    SafeModeUnlock,
    CommandPalette,
    Settings,
}

pub fn is_alert_dialog(kind: ActiveShellDialog) -> bool {
    matches!(
        kind,
        ActiveShellDialog::PendingEditClose
            | ActiveShellDialog::WorkloadConfirm
            | ActiveShellDialog::StopAllPortForwards
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShellDialogLayoutSpec {
    pub width_px: f32,
    pub centered: bool,
    pub margin_top_px: Option<f32>,
}

pub fn dialog_layout_spec(kind: ActiveShellDialog) -> ShellDialogLayoutSpec {
    match kind {
        ActiveShellDialog::AddCluster | ActiveShellDialog::EditCluster => ShellDialogLayoutSpec {
            width_px: 640.0,
            centered: true,
            margin_top_px: None,
        },
        ActiveShellDialog::PortForward => ShellDialogLayoutSpec {
            width_px: 460.0,
            centered: true,
            margin_top_px: None,
        },
        ActiveShellDialog::DryRunDiff | ActiveShellDialog::RollbackDiff => ShellDialogLayoutSpec {
            width_px: 780.0,
            centered: true,
            margin_top_px: None,
        },
        ActiveShellDialog::NodeDrain => ShellDialogLayoutSpec {
            width_px: 520.0,
            centered: true,
            margin_top_px: None,
        },
        ActiveShellDialog::PendingEditClose
        | ActiveShellDialog::WorkloadScale
        | ActiveShellDialog::WorkloadConfirm
        | ActiveShellDialog::StopAllPortForwards
        | ActiveShellDialog::SafeModeUnlock => ShellDialogLayoutSpec {
            width_px: 420.0,
            centered: true,
            margin_top_px: None,
        },
        ActiveShellDialog::CommandPalette => ShellDialogLayoutSpec {
            width_px: 560.0,
            centered: false,
            margin_top_px: Some(72.0),
        },
        ActiveShellDialog::Settings => ShellDialogLayoutSpec {
            width_px: 1280.0,
            centered: true,
            margin_top_px: None,
        },
    }
}

pub struct ShellDialogHostView {
    shell: Entity<OrbitShell>,
    kind: ActiveShellDialog,
    focus_handle: FocusHandle,
    _shell_obs: Subscription,
}

impl ShellDialogHostView {
    pub fn new(
        shell: Entity<OrbitShell>,
        kind: ActiveShellDialog,
        focus_handle: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let _shell_obs = cx.observe(&shell, |_, _, cx| cx.notify());
        Self {
            shell,
            kind,
            focus_handle,
            _shell_obs,
        }
    }
}

impl Render for ShellDialogHostView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.shell.update(cx, |shell, cx| {
            shell.render_dialog_content(self.kind, window, cx)
        });
        let Some(content) = content else {
            return div().into_any_element();
        };

        let shell_for_key = self.shell.clone();
        let shell_for_capture = self.shell.clone();
        let shell_for_action = self.shell.clone();
        let shell_for_next_cat = self.shell.clone();
        let shell_for_prev_cat = self.shell.clone();
        let shell_for_settings = self.shell.clone();
        let shell_for_shortcut_capture = self.shell.clone();
        let kind = self.kind;

        div()
            .id("shell-dialog-host")
            .w_full()
            .track_focus(&self.focus_handle)
            .when(kind == ActiveShellDialog::Settings, |el| {
                el.on_action(move |_: &OpenSettings, window, cx| {
                    shell_for_settings.update(cx, |shell, cx| {
                        if shell.settings.editing_shortcut_id.is_some() {
                            return;
                        }
                        shell.close_settings_dialog(window, cx);
                    });
                })
                .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                    if shell_for_shortcut_capture
                        .read(cx)
                        .settings
                        .editing_shortcut_id
                        .is_none()
                    {
                        return;
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    shell_for_shortcut_capture.update(cx, |shell, cx| {
                        shell.handle_shortcut_capture_key_down(event, cx);
                    });
                })
            })
            .when(kind == ActiveShellDialog::CommandPalette, |el| {
                el.key_context(COMMAND_PALETTE_KEY_CONTEXT)
                    .on_action(move |_: &OpenCommandPalette, window, cx| {
                        shell_for_action.update(cx, |shell, cx| {
                            shell.close_command_palette(window, cx);
                        });
                    })
                    .on_action(move |_: &CommandPaletteNextCategory, window, cx| {
                        shell_for_next_cat.update(cx, |shell, cx| {
                            shell.cycle_command_palette_category(false, window, cx);
                        });
                    })
                    .on_action(move |_: &CommandPalettePrevCategory, window, cx| {
                        shell_for_prev_cat.update(cx, |shell, cx| {
                            shell.cycle_command_palette_category(true, window, cx);
                        });
                    })
                    .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                        if event.keystroke.modifiers.control
                            || event.keystroke.modifiers.alt
                            || event.keystroke.modifiers.platform
                        {
                            return;
                        }
                        let key = event.keystroke.key.to_ascii_lowercase();
                        shell_for_capture.update(cx, |shell, cx| {
                            shell.handle_command_palette_dialog_key(&key, None, window, cx);
                        });
                    })
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                shell_for_key.update(cx, |shell, cx| {
                    shell.handle_dialog_key_down(kind, event, window, cx);
                });
            })
            .child(content)
            .into_any_element()
    }
}

impl OrbitShell {
    pub(crate) fn desired_active_dialog(&self) -> Option<ActiveShellDialog> {
        if self.add_cluster.is_open {
            Some(ActiveShellDialog::AddCluster)
        } else if self.edit_cluster.is_open {
            Some(ActiveShellDialog::EditCluster)
        } else if self.port_forward_modal.is_some() {
            Some(ActiveShellDialog::PortForward)
        } else if self.pending_edit_close.is_some() {
            Some(ActiveShellDialog::PendingEditClose)
        } else if self.pending_stop_all_port_forwards.is_some() {
            Some(ActiveShellDialog::StopAllPortForwards)
        } else if self.safe_mode.modal.is_some() {
            Some(ActiveShellDialog::SafeModeUnlock)
        } else if self.dry_run_diff_modal.is_some() {
            Some(ActiveShellDialog::DryRunDiff)
        } else if self.rollback_diff_modal.is_some() {
            Some(ActiveShellDialog::RollbackDiff)
        } else if self.node_drain_modal.is_some() {
            Some(ActiveShellDialog::NodeDrain)
        } else {
            match &self.workload_action_modal.dialog {
                WorkloadActionDialogState::Scale(_) => Some(ActiveShellDialog::WorkloadScale),
                WorkloadActionDialogState::Confirm(_) => Some(ActiveShellDialog::WorkloadConfirm),
                WorkloadActionDialogState::Closed => {
                    if self.settings_open {
                        Some(ActiveShellDialog::Settings)
                    } else if self.command_palette.is_open {
                        Some(ActiveShellDialog::CommandPalette)
                    } else {
                        None
                    }
                }
            }
        }
    }

    pub(crate) fn can_dismiss_dialog(&self, kind: ActiveShellDialog) -> bool {
        match kind {
            ActiveShellDialog::AddCluster => !self.add_cluster.is_submitting,
            ActiveShellDialog::EditCluster => !self.edit_cluster.is_submitting,
            ActiveShellDialog::PortForward => !self
                .port_forward_modal
                .as_ref()
                .is_some_and(|m| m.submitting),
            ActiveShellDialog::PendingEditClose => !self
                .pending_edit_close
                .as_ref()
                .is_some_and(|(_, d)| d.submitting),
            ActiveShellDialog::StopAllPortForwards => !self
                .pending_stop_all_port_forwards
                .as_ref()
                .is_some_and(|d| d.submitting),
            ActiveShellDialog::WorkloadScale | ActiveShellDialog::WorkloadConfirm => {
                match &self.workload_action_modal.dialog {
                    WorkloadActionDialogState::Closed => true,
                    WorkloadActionDialogState::Scale(scale) => !scale.submitting,
                    WorkloadActionDialogState::Confirm(confirm) => !confirm.dialog.submitting,
                }
            }
            ActiveShellDialog::RollbackDiff => !self
                .rollback_diff_modal
                .as_ref()
                .is_some_and(|m| m.submitting),
            ActiveShellDialog::NodeDrain => !self
                .node_drain_modal
                .as_ref()
                .is_some_and(|m| m.is_running()),
            ActiveShellDialog::SafeModeUnlock
            | ActiveShellDialog::DryRunDiff
            | ActiveShellDialog::CommandPalette
            | ActiveShellDialog::Settings => true,
        }
    }

    pub(crate) fn dismiss_dialog_state(
        &mut self,
        kind: ActiveShellDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match kind {
            ActiveShellDialog::AddCluster => self.close_add_cluster_modal(window, cx),
            ActiveShellDialog::EditCluster => self.close_edit_cluster_modal(window, cx),
            ActiveShellDialog::PortForward => {
                self.close_port_forward_modal();
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
            ActiveShellDialog::PendingEditClose => {
                self.pending_edit_close = None;
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
            ActiveShellDialog::DryRunDiff => {
                self.dry_run_diff_modal = None;
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
            ActiveShellDialog::RollbackDiff => {
                if !self
                    .rollback_diff_modal
                    .as_ref()
                    .is_some_and(|m| m.submitting)
                {
                    self.rollback_diff_modal = None;
                    self.focus_handle.focus(window, cx);
                    cx.notify();
                }
            }
            ActiveShellDialog::NodeDrain => {
                if self
                    .node_drain_modal
                    .as_ref()
                    .is_some_and(|m| m.can_dismiss())
                {
                    self.node_drain_modal = None;
                    self.focus_handle.focus(window, cx);
                    cx.notify();
                }
            }
            ActiveShellDialog::StopAllPortForwards => {
                self.pending_stop_all_port_forwards = None;
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
            ActiveShellDialog::SafeModeUnlock => {
                self.close_safe_mode_unlock_modal(cx);
                self.focus_handle.focus(window, cx);
            }
            ActiveShellDialog::WorkloadScale | ActiveShellDialog::WorkloadConfirm => {
                self.workload_action_modal.close();
                self.focus_handle.focus(window, cx);
                cx.notify();
            }
            ActiveShellDialog::CommandPalette => self.close_command_palette(window, cx),
            ActiveShellDialog::Settings => self.close_settings_dialog(window, cx),
        }
    }

    pub(crate) fn render_dialog_content(
        &self,
        kind: ActiveShellDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        match kind {
            ActiveShellDialog::AddCluster => self.render_add_cluster_modal_overlay(cx),
            ActiveShellDialog::EditCluster => self.render_edit_cluster_modal_overlay(cx),
            ActiveShellDialog::PortForward => self.render_port_forward_modal_overlay(cx),
            ActiveShellDialog::PendingEditClose => self.render_pending_edit_close_overlay(cx),
            ActiveShellDialog::DryRunDiff => self.render_dry_run_diff_modal_overlay(cx),
            ActiveShellDialog::RollbackDiff => self.render_rollback_diff_modal_overlay(cx),
            ActiveShellDialog::NodeDrain => self.render_node_drain_modal_overlay(cx),
            ActiveShellDialog::StopAllPortForwards => {
                self.render_stop_all_port_forwards_overlay(cx)
            }
            ActiveShellDialog::SafeModeUnlock => self.render_safe_mode_unlock_dialog(cx),
            ActiveShellDialog::WorkloadScale | ActiveShellDialog::WorkloadConfirm => {
                self.render_workload_action_modal_overlay(cx)
            }
            ActiveShellDialog::CommandPalette => {
                self.render_command_palette_overlay_view(window, cx)
            }
            ActiveShellDialog::Settings => self.settings_open.then(|| {
                crate::views::settings::render_settings_dialog_content(
                    self,
                    cx.entity().clone(),
                    window,
                    cx,
                )
            }),
        }
    }

    pub(crate) fn handle_dialog_key_down(
        &mut self,
        kind: ActiveShellDialog,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.control
            || event.keystroke.modifiers.alt
            || event.keystroke.modifiers.platform
        {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        if key == "escape" || key == "enter" {
            // Let gpui-kit Dialog/AlertDialog's Cancel and Confirm actions handle Escape/Enter
            // via on_cancel / on_ok so both keys have a single canonical dispatch path.
            return;
        }
        let key_char = event.keystroke.key_char.as_deref();

        match kind {
            ActiveShellDialog::AddCluster => self.handle_add_cluster_dialog_key(
                &key,
                event.keystroke.modifiers.shift,
                window,
                cx,
            ),
            ActiveShellDialog::EditCluster => {
                self.handle_edit_cluster_dialog_key(&key, window, cx)
            }
            ActiveShellDialog::PortForward => {
                self.handle_port_forward_dialog_key(&key, key_char, window, cx)
            }
            ActiveShellDialog::PendingEditClose => {
                self.handle_pending_edit_close_dialog_key(&key, key_char, window, cx)
            }
            ActiveShellDialog::StopAllPortForwards => {
                self.handle_stop_all_port_forwards_dialog_key(&key, key_char, window, cx)
            }
            ActiveShellDialog::WorkloadScale | ActiveShellDialog::WorkloadConfirm => {
                self.handle_workload_action_dialog_key(kind, &key, key_char, window, cx)
            }
            ActiveShellDialog::SafeModeUnlock
            | ActiveShellDialog::DryRunDiff
            | ActiveShellDialog::RollbackDiff
            | ActiveShellDialog::NodeDrain
            | ActiveShellDialog::CommandPalette
            | ActiveShellDialog::Settings => {
                // CommandPalette navigation keys are intercepted in capture_key_down above
                // before gpui-kit Input consumes Up/Down/Tab; Settings handles its own keys.
            }
        }
    }

    pub(crate) fn handle_dialog_confirm_action(
        &mut self,
        kind: ActiveShellDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match kind {
            ActiveShellDialog::AddCluster => {
                self.handle_add_cluster_dialog_key("enter", false, window, cx)
            }
            ActiveShellDialog::EditCluster => {
                self.handle_edit_cluster_dialog_key("enter", window, cx)
            }
            ActiveShellDialog::PortForward => {
                self.handle_port_forward_dialog_key("enter", None, window, cx)
            }
            ActiveShellDialog::PendingEditClose => {
                self.handle_pending_edit_close_dialog_key("enter", None, window, cx)
            }
            ActiveShellDialog::StopAllPortForwards => {
                self.handle_stop_all_port_forwards_dialog_key("enter", None, window, cx)
            }
            ActiveShellDialog::SafeModeUnlock => {
                self.confirm_safe_mode_unlock(cx);
                self.focus_handle.focus(window, cx);
            }
            ActiveShellDialog::DryRunDiff => {
                if self
                    .dry_run_diff_modal
                    .as_ref()
                    .is_some_and(|m| m.can_apply())
                {
                    self.confirm_dry_run_apply(cx);
                    self.focus_handle.focus(window, cx);
                } else if self
                    .dry_run_diff_modal
                    .as_ref()
                    .is_some_and(|m| matches!(m.status, crate::components::DryRunDiffStatus::Error { .. }))
                {
                    self.retry_dry_run_diff(cx);
                }
            }
            ActiveShellDialog::RollbackDiff => {
                self.confirm_rollback_diff_modal(cx);
                self.focus_handle.focus(window, cx);
            }
            ActiveShellDialog::NodeDrain => {
                if self
                    .node_drain_modal
                    .as_ref()
                    .is_some_and(|m| m.is_finished())
                {
                    self.close_node_drain_modal(cx);
                    self.focus_handle.focus(window, cx);
                } else {
                    self.submit_node_drain_modal(cx);
                }
            }
            ActiveShellDialog::WorkloadScale | ActiveShellDialog::WorkloadConfirm => {
                self.handle_workload_action_dialog_key(kind, "enter", None, window, cx)
            }
            ActiveShellDialog::CommandPalette | ActiveShellDialog::Settings => {}
        }
    }

    fn handle_add_cluster_dialog_key(
        &mut self,
        key: &str,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.add_cluster.is_open {
            return;
        }
        match self.add_cluster.handle_key_input(key, shift) {
            AddClusterKeyResult::CloseModal => {
                self.dismiss_dialog_state(ActiveShellDialog::AddCluster, window, cx);
            }
            AddClusterKeyResult::Submit => self.submit_add_cluster(cx),
            AddClusterKeyResult::Consumed => {
                if key == "tab"
                    && let (Some(field), Some(inputs)) =
                        (self.add_cluster.focused_field, &self.add_cluster_inputs)
                {
                    inputs.focus_field(field, window, cx);
                }
                cx.notify();
            }
            AddClusterKeyResult::Ignored => {}
        }
    }

    fn handle_port_forward_dialog_key(
        &mut self,
        key: &str,
        key_char: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let res = self
            .port_forward_modal
            .as_mut()
            .map(|m| m.handle_key_input(key, key_char))
            .unwrap_or(PortForwardModalKeyResult::Ignored);
        match res {
            PortForwardModalKeyResult::Cancel => {
                self.dismiss_dialog_state(ActiveShellDialog::PortForward, window, cx);
            }
            PortForwardModalKeyResult::Submit => self.submit_port_forward_modal(cx),
            PortForwardModalKeyResult::Handled => {
                if key == "tab"
                    && let Some(field) = self.port_forward_modal.as_ref().map(|m| m.active_field)
                {
                    self.focus_port_forward_field(field, window, cx);
                }
                cx.notify();
            }
            PortForwardModalKeyResult::Ignored => {}
        }
    }

    fn handle_pending_edit_close_dialog_key(
        &mut self,
        key: &str,
        key_char: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let res = self
            .pending_edit_close
            .as_mut()
            .map(|(_, d)| d.handle_key_input(key, key_char))
            .unwrap_or(ConfirmDialogKeyResult::Ignored);
        match res {
            ConfirmDialogKeyResult::Cancel => {
                self.dismiss_dialog_state(ActiveShellDialog::PendingEditClose, window, cx);
            }
            ConfirmDialogKeyResult::Submit => self.confirm_pending_edit_close(cx),
            ConfirmDialogKeyResult::Handled => cx.notify(),
            ConfirmDialogKeyResult::Ignored => {}
        }
    }

    fn handle_stop_all_port_forwards_dialog_key(
        &mut self,
        key: &str,
        key_char: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let res = self
            .pending_stop_all_port_forwards
            .as_mut()
            .map(|d| d.handle_key_input(key, key_char))
            .unwrap_or(ConfirmDialogKeyResult::Ignored);
        match res {
            ConfirmDialogKeyResult::Cancel => {
                self.dismiss_dialog_state(ActiveShellDialog::StopAllPortForwards, window, cx);
            }
            ConfirmDialogKeyResult::Submit => self.confirm_stop_all_port_forwards(cx),
            ConfirmDialogKeyResult::Handled => cx.notify(),
            ConfirmDialogKeyResult::Ignored => {}
        }
    }

    fn handle_workload_action_dialog_key(
        &mut self,
        kind: ActiveShellDialog,
        key: &str,
        key_char: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workload_action_modal.is_open() {
            return;
        }
        match self.workload_action_modal.handle_key_input(key, key_char) {
            WorkloadActionModalKeyResult::Cancel => {
                self.dismiss_dialog_state(kind, window, cx);
            }
            WorkloadActionModalKeyResult::Submit => self.submit_workload_action_modal(cx),
            WorkloadActionModalKeyResult::Handled => {
                if matches!(key, "up" | "down")
                    && let WorkloadActionDialogState::Scale(scale) =
                        &self.workload_action_modal.dialog
                {
                    set_text_input_value(
                        &self.scale_modal_input,
                        scale.input_value.clone(),
                        Some(&self.suppress_input_sync),
                        window,
                        cx,
                    );
                }
                cx.notify();
            }
            WorkloadActionModalKeyResult::Ignored => {}
        }
    }

    pub(crate) fn cycle_command_palette_category(
        &mut self,
        reverse: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.command_palette.is_open {
            return;
        }
        let live_query = self.command_palette_input.read(cx).value().to_string();
        self.command_palette.set_query(live_query);
        if reverse {
            self.command_palette.cycle_category_filter_prev();
        } else {
            self.command_palette.cycle_category_filter();
        }
        self.ensure_search_everywhere_resources_loaded();
        focus_text_input(&self.command_palette_input, window, cx);
        cx.notify();
    }

    fn handle_command_palette_dialog_key(
        &mut self,
        key: &str,
        _key_char: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.command_palette.is_open {
            return;
        }
        // Text editing, backspace, and Enter are handled natively by gpui-kit InputState.
        if !matches!(key, "up" | "down" | "tab") {
            return;
        }
        if key == "tab" {
            self.cycle_command_palette_category(false, window, cx);
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        // Sync live InputState value before navigating so rapid type + Down within one frame
        // does not get its selection reset when the queued InputEvent::Change flushes.
        let live_query = self.command_palette_input.read(cx).value().to_string();
        self.command_palette.set_query(live_query);
        let catalog = self.build_search_everywhere_catalog();
        let filtered = self.command_palette.filter_items(&catalog);
        if matches!(
            self.command_palette
                .handle_key_input(key, None, filtered.len()),
            CommandPaletteKeyResult::Handled
        ) {
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn focus_initial_dialog_target(
        &self,
        kind: ActiveShellDialog,
        window: &mut Window,
        cx: &mut App,
    ) {
        match kind {
            ActiveShellDialog::CommandPalette => {
                focus_text_input(&self.command_palette_input, window, cx);
            }
            ActiveShellDialog::PortForward => {
                if let Some(modal) = &self.port_forward_modal {
                    self.focus_port_forward_field(modal.active_field, window, cx);
                } else {
                    self.dialog_focus_handle.focus(window, cx);
                }
            }
            ActiveShellDialog::PendingEditClose => {
                if self
                    .pending_edit_close
                    .as_ref()
                    .is_some_and(|(_, d)| d.spec.requires_typed_confirmation)
                {
                    focus_text_input(&self.confirm_dialog_input, window, cx);
                } else {
                    self.dialog_focus_handle.focus(window, cx);
                }
            }
            ActiveShellDialog::StopAllPortForwards => {
                if self
                    .pending_stop_all_port_forwards
                    .as_ref()
                    .is_some_and(|d| d.spec.requires_typed_confirmation)
                {
                    focus_text_input(&self.confirm_dialog_input, window, cx);
                } else {
                    self.dialog_focus_handle.focus(window, cx);
                }
            }
            ActiveShellDialog::WorkloadConfirm => {
                if matches!(
                    &self.workload_action_modal.dialog,
                    WorkloadActionDialogState::Confirm(c) if c.dialog.spec.requires_typed_confirmation
                ) {
                    focus_text_input(&self.confirm_dialog_input, window, cx);
                } else {
                    self.dialog_focus_handle.focus(window, cx);
                }
            }
            ActiveShellDialog::WorkloadScale => {
                focus_text_input(&self.scale_modal_input, window, cx);
            }
            ActiveShellDialog::AddCluster
            | ActiveShellDialog::EditCluster
            | ActiveShellDialog::DryRunDiff
            | ActiveShellDialog::RollbackDiff
            | ActiveShellDialog::NodeDrain
            | ActiveShellDialog::SafeModeUnlock
            | ActiveShellDialog::Settings => {
                self.dialog_focus_handle.focus(window, cx);
            }
        }
    }

    fn clear_desynced_dialog_state(&mut self, kind: ActiveShellDialog) {
        match kind {
            ActiveShellDialog::AddCluster => {
                self.add_cluster.close();
                self.add_cluster_inputs = None;
                self.add_cluster_subscriptions.clear();
            }
            ActiveShellDialog::EditCluster => {
                self.edit_cluster.close();
                self.edit_cluster_inputs = None;
                self.edit_cluster_subscriptions.clear();
            }
            ActiveShellDialog::PortForward => self.close_port_forward_modal(),
            ActiveShellDialog::PendingEditClose => self.pending_edit_close = None,
            ActiveShellDialog::DryRunDiff => self.dry_run_diff_modal = None,
            ActiveShellDialog::RollbackDiff => self.rollback_diff_modal = None,
            ActiveShellDialog::NodeDrain => self.node_drain_modal = None,
            ActiveShellDialog::StopAllPortForwards => self.pending_stop_all_port_forwards = None,
            ActiveShellDialog::SafeModeUnlock => self.safe_mode.close_modal(),
            ActiveShellDialog::WorkloadScale | ActiveShellDialog::WorkloadConfirm => {
                self.workload_action_modal.close();
            }
            ActiveShellDialog::CommandPalette => self.command_palette.close(),
            ActiveShellDialog::Settings => self.settings_open = false,
        }
    }

    pub(crate) fn sync_window_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit_cluster.details_sync_pending {
            self.edit_cluster.details_sync_pending = false;
            if let Some(inputs) = &self.edit_cluster_inputs {
                inputs.sync_from_details(&self.edit_cluster, window, cx);
            }
        }
        if window.root::<gpui::base::Root>().is_none() {
            return;
        }

        let desired = self.desired_active_dialog();
        if desired == self.mounted_dialog {
            // Self-heal if a dialog was closed externally without invoking on_cancel/on_close.
            if let Some(kind) = desired
                && !self.dialog_mount_pending
                && !window.has_active_dialog(cx)
            {
                self.mounted_dialog = None;
                self.dialog_mount_pending = false;
                self.clear_desynced_dialog_state(kind);
            }
            return;
        }

        let had_previous = self.mounted_dialog.is_some();
        let Some(kind) = desired else {
            self.mounted_dialog = None;
            self.dialog_mount_pending = false;
            window.defer(cx, |window, cx| {
                if window.has_active_dialog(cx) {
                    window.close_dialog(cx);
                }
            });
            return;
        };

        self.mounted_dialog = Some(kind);
        self.dialog_mount_pending = true;
        let shell_entity = cx.entity().clone();
        let host_focus = self.dialog_focus_handle.clone();
        let host_view =
            cx.new(|cx| ShellDialogHostView::new(shell_entity.clone(), kind, host_focus, cx));

        window.defer(cx, move |window, cx| {
            let should_open = shell_entity.update(cx, |shell, _| {
                if shell.mounted_dialog != Some(kind) {
                    return false;
                }
                shell.dialog_mount_pending = false;
                true
            });
            if !should_open {
                return;
            }
            if had_previous && window.has_active_dialog(cx) {
                window.close_dialog(cx);
            }

            let initial_focus = Rc::new(Cell::new(true));
            if is_alert_dialog(kind) {
                window.open_alert_dialog(cx, move |dialog, window, cx| {
                    if initial_focus.replace(false) {
                        shell_entity.update(cx, |shell, cx| {
                            shell.focus_initial_dialog_target(kind, window, cx);
                        });
                    }
                    configure_shell_alert_dialog(dialog, kind, &shell_entity, &host_view)
                });
            } else {
                window.open_dialog(cx, move |dialog, window, cx| {
                    if initial_focus.replace(false) {
                        shell_entity.update(cx, |shell, cx| {
                            shell.focus_initial_dialog_target(kind, window, cx);
                        });
                    }
                    configure_shell_dialog(dialog, kind, &shell_entity, &host_view)
                });
            }
        });
    }
}

fn configure_shell_alert_dialog(
    dialog: AlertDialog,
    kind: ActiveShellDialog,
    shell_entity: &Entity<OrbitShell>,
    host_view: &Entity<ShellDialogHostView>,
) -> AlertDialog {
    let spec = dialog_layout_spec(kind);
    let shell_ok = shell_entity.clone();
    let shell_cancel = shell_entity.clone();
    let shell_close = shell_entity.clone();

    dialog
        .p_0()
        .gap_0()
        .close_button(false)
        .width(px(spec.width_px))
        .centered()
        .keyboard(true)
        .on_ok(move |_, window, cx| {
            shell_ok.update(cx, |shell, cx| {
                shell.handle_dialog_confirm_action(kind, window, cx);
            });
            false
        })
        .on_cancel(move |_, window, cx| {
            shell_cancel.update(cx, |shell, cx| {
                if !shell.can_dismiss_dialog(kind) {
                    return false;
                }
                shell.dismiss_dialog_state(kind, window, cx);
                shell.mounted_dialog = None;
                shell.dialog_mount_pending = false;
                true
            })
        })
        .on_close(move |_, window, cx| {
            shell_close.update(cx, |shell, cx| {
                if shell.mounted_dialog == Some(kind) {
                    shell.dismiss_dialog_state(kind, window, cx);
                    shell.mounted_dialog = None;
                    shell.dialog_mount_pending = false;
                }
            });
        })
        .footer(div())
        .child(host_view.clone())
}

fn configure_shell_dialog(
    dialog: Dialog,
    kind: ActiveShellDialog,
    shell_entity: &Entity<OrbitShell>,
    host_view: &Entity<ShellDialogHostView>,
) -> Dialog {
    let spec = dialog_layout_spec(kind);
    let shell_ok = shell_entity.clone();
    let shell_cancel = shell_entity.clone();
    let shell_close = shell_entity.clone();

    let mut dialog = dialog
        .p_0()
        .close_button(kind == ActiveShellDialog::Settings)
        .width(px(spec.width_px))
        .overlay(true)
        .overlay_closable(true)
        .keyboard(true)
        .on_ok(move |_, window, cx| {
            shell_ok.update(cx, |shell, cx| {
                shell.handle_dialog_confirm_action(kind, window, cx);
            });
            false
        })
        .on_cancel(move |_, window, cx| {
            shell_cancel.update(cx, |shell, cx| {
                if kind == ActiveShellDialog::Settings
                    && shell.settings.editing_shortcut_id.is_some()
                {
                    shell.cancel_shortcut_recording(cx);
                    return false;
                }
                if !shell.can_dismiss_dialog(kind) {
                    return false;
                }
                shell.dismiss_dialog_state(kind, window, cx);
                shell.mounted_dialog = None;
                shell.dialog_mount_pending = false;
                true
            })
        })
        .on_close(move |_, window, cx| {
            shell_close.update(cx, |shell, cx| {
                if shell.mounted_dialog == Some(kind) {
                    shell.dismiss_dialog_state(kind, window, cx);
                    shell.mounted_dialog = None;
                    shell.dialog_mount_pending = false;
                }
            });
        })
        .child(host_view.clone());

    if spec.centered {
        dialog = dialog.centered();
    } else if let Some(top) = spec.margin_top_px {
        dialog = dialog.margin_top(px(top));
    }
    dialog
}
