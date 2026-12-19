use gpui::{App, ClipboardItem, Context, KeyDownEvent, Window};

use super::super::*;
use crate::components::{
    TERMINAL_HEADER_HEIGHT, TERMINAL_RESIZE_HANDLE_HEIGHT, encode_paste_bytes,
    encode_terminal_keystroke, extract_visible_screen_text,
};
use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent, compute_terminal_grid_size};

const STATUS_BAR_HEIGHT_PX: f32 = 26.0;

impl OrbitShell {
    pub(crate) fn terminal_grid_size(&self, window: &Window, cx: &App) -> (u16, u16) {
        let viewport = window.viewport_size();
        let sidebar_width = crate::navigation::ACTIVITY_BAR_WIDTH
            + if self.sidebar.is_collapsed {
                0.0
            } else {
                self.sidebar.panel_width
            };
        let panel_width = (f32::from(viewport.width) - sidebar_width).max(160.0);
        let panel_height = self
            .terminal
            .read(cx)
            .state
            .effective_height(f32::from(viewport.height));
        let body_height =
            (panel_height - TERMINAL_HEADER_HEIGHT - TERMINAL_RESIZE_HANDLE_HEIGHT).max(40.0);
        compute_terminal_grid_size(panel_width, body_height)
    }

    pub(crate) fn toggle_terminal_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (now_open, is_empty) = self.terminal.update(cx, |store, cx| {
            let now_open = store.state.toggle_open();
            let is_empty = store.state.sessions.is_empty();
            store.emit_visibility_or_count_changed(cx);
            (now_open, is_empty)
        });
        if now_open {
            if is_empty {
                self.open_local_terminal(None, window, cx);
                return;
            }
            self.sync_active_terminal_size(window, cx);
            self.terminal_focus_handle.focus(window, cx);
        } else {
            self.focus_handle.focus(window, cx);
        }
    }

    pub(crate) fn open_local_terminal(
        &mut self,
        shell: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (cols, rows) = self.terminal_grid_size(window, cx);
        let session_id = self.terminal.update(cx, |store, cx| {
            let id = store.state.create_local_session(shell.clone(), cols, rows);
            store.emit_visibility_or_count_changed(cx);
            id
        });
        self.dispatch_command(ClusterBridgeCommand::OpenLocalTerminal {
            session_id,
            shell,
            cols,
            rows,
        });
        self.terminal_focus_handle.focus(window, cx);
    }

    pub(crate) fn open_pod_terminal(
        &mut self,
        namespace: String,
        pod: String,
        container: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            self.action_toast.show_error(
                "No Active Cluster",
                "Connect to a cluster before opening a pod shell.",
            );
            cx.notify();
            return;
        };
        if !self.guard_safe_mode_action(format!("Exec into Pod \"{pod}\""), cx) {
            return;
        }
        let (cols, rows) = self.terminal_grid_size(window, cx);
        let session_id = self.terminal.update(cx, |store, cx| {
            let id = store.state.create_pod_session(
                cluster_id.clone(),
                namespace.clone(),
                pod.clone(),
                container.clone(),
                cols,
                rows,
            );
            store.emit_visibility_or_count_changed(cx);
            id
        });
        self.dispatch_command(ClusterBridgeCommand::OpenPodTerminal {
            cluster_id,
            session_id,
            namespace,
            pod,
            container,
            cols,
            rows,
        });
        self.terminal_focus_handle.focus(window, cx);
    }

    pub(crate) fn close_terminal_session(
        &mut self,
        session_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dispatch_command(ClusterBridgeCommand::CloseTerminal {
            session_id: session_id.to_string(),
        });
        let is_empty = self.terminal.update(cx, |store, cx| {
            store.state.remove_session(session_id);
            store.emit_visibility_or_count_changed(cx);
            store.state.sessions.is_empty()
        });
        if is_empty {
            self.focus_handle.focus(window, cx);
        }
    }

    pub(crate) fn close_pod_terminals_for_cluster(
        &mut self,
        cluster_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let closed_ids = self.terminal.update(cx, |store, cx| {
            let ids = store.state.close_pod_sessions_for_cluster(cluster_id);
            store.emit_visibility_or_count_changed(cx);
            ids
        });
        for session_id in closed_ids {
            self.dispatch_command(ClusterBridgeCommand::CloseTerminal { session_id });
        }
    }

    pub(crate) fn send_terminal_input(&self, data: Vec<u8>, cx: &App) {
        if data.is_empty() {
            return;
        }
        let target = {
            let state = &self.terminal.read(cx).state;
            let session_id = state.active_session_id.clone();
            let pod_cluster_id = state.active_session().and_then(|s| match &s.kind {
                crate::state::TerminalSessionKind::PodExec { cluster_id, .. } => {
                    Some(cluster_id.clone())
                }
                crate::state::TerminalSessionKind::Local { .. } => None,
            });
            session_id.map(|id| (id, pod_cluster_id))
        };
        if let Some((session_id, pod_cluster_id)) = target {
            if let Some(cluster_id) = pod_cluster_id
                && self.is_cluster_write_locked(&cluster_id)
            {
                return;
            }
            self.dispatch_command(ClusterBridgeCommand::SendTerminalInput { session_id, data });
        }
    }

    pub(crate) fn sync_active_terminal_size(&mut self, window: &Window, cx: &mut Context<Self>) {
        let (is_open, session_id) = {
            let state = &self.terminal.read(cx).state;
            (state.is_open, state.active_session_id.clone())
        };
        if !is_open {
            return;
        }
        let Some(session_id) = session_id else {
            return;
        };
        let (cols, rows) = self.terminal_grid_size(window, cx);
        let resized = self
            .terminal
            .update(cx, |store, _| store.state.resize_session(&session_id, cols, rows));
        if resized {
            self.dispatch_command(ClusterBridgeCommand::ResizeTerminal {
                session_id,
                cols,
                rows,
            });
        }
    }

    pub(crate) fn update_terminal_panel_resize(
        &mut self,
        mouse_y: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let viewport_height = f32::from(window.viewport_size().height);
        let target_height = viewport_height - mouse_y - STATUS_BAR_HEIGHT_PX;
        let changed = self.terminal.update(cx, |store, cx| {
            let was_maximized = store.state.is_maximized;
            store.state.is_maximized = false;
            let height_changed = store.state.set_panel_height(target_height, viewport_height);
            if was_maximized || height_changed {
                store.emit_output_or_resize_changed(cx);
                true
            } else {
                false
            }
        });
        if changed {
            self.sync_active_terminal_size(window, cx);
        }
        changed
    }

    pub(crate) fn copy_active_terminal_output(&mut self, cx: &mut Context<Self>) {
        let text = self
            .terminal
            .read(cx)
            .state
            .active_session()
            .map(|session| extract_visible_screen_text(session.parser.screen()))
            .unwrap_or_default();
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.notify_copied("Copied Terminal", "Copied visible terminal output", cx);
        }
    }

    pub(crate) fn handle_terminal_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.terminal.read(cx).state.is_open || !self.terminal_focus_handle.is_focused(window) {
            return false;
        }

        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.to_ascii_lowercase();

        // Allow Ctrl+` / Cmd+` to bubble up to the ToggleTerminal action
        if (mods.control || mods.platform) && !mods.alt && (key == "`" || key == "backquote") {
            return false;
        }

        // Copy: Ctrl+Shift+C (Windows/Linux) or Cmd+C (macOS)
        let is_copy = (mods.control && mods.shift && !mods.alt && key == "c")
            || (cfg!(target_os = "macos") && mods.platform && !mods.control && key == "c");
        if is_copy {
            self.copy_active_terminal_output(cx);
            return true;
        }

        // Paste: Ctrl+Shift+V (Windows/Linux) or Cmd+V (macOS)
        let is_paste = (mods.control && mods.shift && !mods.alt && key == "v")
            || (cfg!(target_os = "macos") && mods.platform && !mods.control && key == "v");
        if is_paste {
            if let Some(item) = cx.read_from_clipboard()
                && let Some(text) = item.text()
            {
                let bracketed = self
                    .terminal
                    .read(cx)
                    .state
                    .active_session()
                    .is_some_and(|s| s.bracketed_paste());
                let bytes = encode_paste_bytes(&text, bracketed);
                self.send_terminal_input(bytes, cx);
            }
            return true;
        }

        let app_cursor = self
            .terminal
            .read(cx)
            .state
            .active_session()
            .is_some_and(|s| s.application_cursor());
        if let Some(bytes) = encode_terminal_keystroke(&event.keystroke, app_cursor) {
            self.send_terminal_input(bytes, cx);
        }
        true
    }

    pub(crate) fn handle_terminal_bridge_event(
        &mut self,
        event: &ClusterBridgeEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        self.terminal.update(cx, |store, cx| {
            let (changed, visibility_or_count) = match event {
                ClusterBridgeEvent::TerminalStarted { session_id, shell } => {
                    (store.state.apply_started(session_id, shell.clone()), true)
                }
                ClusterBridgeEvent::TerminalOutput { session_id, data } => {
                    (store.state.apply_output(session_id, data), false)
                }
                ClusterBridgeEvent::TerminalClosed {
                    session_id,
                    exit_code,
                } => (store.state.apply_closed(session_id, *exit_code), true),
                ClusterBridgeEvent::TerminalError {
                    session_id,
                    message,
                } => (store.state.apply_error(session_id, message.clone()), false),
                _ => (false, false),
            };
            if changed {
                if visibility_or_count {
                    store.emit_visibility_or_count_changed(cx);
                } else {
                    store.emit_output_or_resize_changed(cx);
                }
            }
            changed
        })
    }
}
