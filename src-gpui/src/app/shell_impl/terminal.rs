use std::rc::Rc;

use gpui::{AnyElement, ClipboardItem, Context, KeyDownEvent, Window};

use super::super::*;
use crate::components::{
    TERMINAL_HEADER_HEIGHT, TERMINAL_RESIZE_HANDLE_HEIGHT, TerminalPanelCallbacks,
    encode_paste_bytes, encode_terminal_keystroke, extract_visible_screen_text,
    render_terminal_panel,
};
use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent, compute_terminal_grid_size};
use crate::theme::OrbitTheme;

const STATUS_BAR_HEIGHT_PX: f32 = 26.0;

impl OrbitShell {
    pub(crate) fn terminal_grid_size(&self, window: &Window) -> (u16, u16) {
        let viewport = window.viewport_size();
        let sidebar_width = crate::navigation::ACTIVITY_BAR_WIDTH
            + if self.sidebar.is_collapsed {
                0.0
            } else {
                self.sidebar.panel_width
            };
        let panel_width = (f32::from(viewport.width) - sidebar_width).max(160.0);
        let panel_height = self.terminal.effective_height(f32::from(viewport.height));
        let body_height =
            (panel_height - TERMINAL_HEADER_HEIGHT - TERMINAL_RESIZE_HANDLE_HEIGHT).max(40.0);
        compute_terminal_grid_size(panel_width, body_height)
    }

    pub(crate) fn toggle_terminal_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now_open = self.terminal.toggle_open();
        if now_open {
            if self.terminal.sessions.is_empty() {
                self.open_local_terminal(None, window, cx);
                return;
            }
            self.sync_active_terminal_size(window);
            self.terminal_focus_handle.focus(window, cx);
        } else {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn open_local_terminal(
        &mut self,
        shell: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (cols, rows) = self.terminal_grid_size(window);
        let session_id = self.terminal.create_local_session(shell.clone(), cols, rows);
        self.dispatch_command(ClusterBridgeCommand::OpenLocalTerminal {
            session_id,
            shell,
            cols,
            rows,
        });
        self.terminal_focus_handle.focus(window, cx);
        cx.notify();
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
        let (cols, rows) = self.terminal_grid_size(window);
        let session_id = self.terminal.create_pod_session(
            cluster_id.clone(),
            namespace.clone(),
            pod.clone(),
            container.clone(),
            cols,
            rows,
        );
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
        cx.notify();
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
        self.terminal.remove_session(session_id);
        if self.terminal.sessions.is_empty() {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn send_terminal_input(&self, data: Vec<u8>) {
        if data.is_empty() {
            return;
        }
        if let Some(session_id) = self.terminal.active_session_id.clone() {
            self.dispatch_command(ClusterBridgeCommand::SendTerminalInput { session_id, data });
        }
    }

    pub(crate) fn sync_active_terminal_size(&mut self, window: &Window) {
        if !self.terminal.is_open {
            return;
        }
        let Some(session_id) = self.terminal.active_session_id.clone() else {
            return;
        };
        let (cols, rows) = self.terminal_grid_size(window);
        if self.terminal.resize_session(&session_id, cols, rows) {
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
    ) {
        let viewport_height = f32::from(window.viewport_size().height);
        let target_height = viewport_height - mouse_y - STATUS_BAR_HEIGHT_PX;
        self.terminal.is_maximized = false;
        self.terminal
            .set_panel_height(target_height, viewport_height);
        self.sync_active_terminal_size(window);
    }

    pub(crate) fn copy_active_terminal_output(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.terminal.active_session() else {
            return;
        };
        let text = extract_visible_screen_text(session.parser.screen());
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
        if !self.terminal.is_open || !self.terminal_focus_handle.is_focused(window) {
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
                    .active_session()
                    .is_some_and(|s| s.bracketed_paste());
                let bytes = encode_paste_bytes(&text, bracketed);
                self.send_terminal_input(bytes);
            }
            return true;
        }

        let app_cursor = self
            .terminal
            .active_session()
            .is_some_and(|s| s.application_cursor());
        if let Some(bytes) = encode_terminal_keystroke(&event.keystroke, app_cursor) {
            self.send_terminal_input(bytes);
        }
        true
    }

    pub(crate) fn handle_terminal_bridge_event(&mut self, event: &ClusterBridgeEvent) -> bool {
        match event {
            ClusterBridgeEvent::TerminalStarted { session_id, shell } => {
                self.terminal.apply_started(session_id, shell.clone())
            }
            ClusterBridgeEvent::TerminalOutput { session_id, data } => {
                self.terminal.apply_output(session_id, data)
            }
            ClusterBridgeEvent::TerminalClosed {
                session_id,
                exit_code,
            } => self.terminal.apply_closed(session_id, *exit_code),
            ClusterBridgeEvent::TerminalError {
                session_id,
                message,
            } => self.terminal.apply_error(session_id, message.clone()),
            _ => false,
        }
    }

    pub(crate) fn render_terminal_panel_view(
        &self,
        viewport_height: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.terminal.is_open {
            return None;
        }
        let theme = OrbitTheme::get(cx).clone();
        let is_focused = self.terminal_focus_handle.is_focused(window);

        let select_e = cx.entity().clone();
        let close_e = cx.entity().clone();
        let new_e = cx.entity().clone();
        let max_e = cx.entity().clone();
        let collapse_e = cx.entity().clone();
        let resize_e = cx.entity().clone();
        let focus_e = cx.entity().clone();
        let scroll_e = cx.entity().clone();
        let copy_e = cx.entity().clone();

        Some(render_terminal_panel(
            &self.terminal,
            viewport_height,
            is_focused,
            &self.terminal_focus_handle,
            TerminalPanelCallbacks {
                on_select_session: Rc::new(move |id, window, cx| {
                    select_e.update(cx, |shell, cx| {
                        if shell.terminal.select_session(&id) {
                            shell.sync_active_terminal_size(window);
                            shell.terminal_focus_handle.focus(window, cx);
                            cx.notify();
                        }
                    });
                }),
                on_close_session: Rc::new(move |id, window, cx| {
                    close_e.update(cx, |shell, cx| {
                        shell.close_terminal_session(&id, window, cx);
                    });
                }),
                on_new_local_session: Rc::new(move |window, cx| {
                    new_e.update(cx, |shell, cx| {
                        shell.open_local_terminal(None, window, cx);
                    });
                }),
                on_toggle_maximize: Rc::new(move |window, cx| {
                    max_e.update(cx, |shell, cx| {
                        shell.terminal.toggle_maximize();
                        shell.sync_active_terminal_size(window);
                        cx.notify();
                    });
                }),
                on_collapse: Rc::new(move |window, cx| {
                    collapse_e.update(cx, |shell, cx| {
                        shell.terminal.is_open = false;
                        shell.focus_handle.focus(window, cx);
                        cx.notify();
                    });
                }),
                on_start_resize: Rc::new(move |_window, cx| {
                    resize_e.update(cx, |shell, cx| {
                        shell.terminal.is_resizing = true;
                        cx.notify();
                    });
                }),
                on_focus_terminal: Rc::new(move |window, cx| {
                    focus_e.update(cx, |shell, cx| {
                        shell.terminal_focus_handle.focus(window, cx);
                        cx.notify();
                    });
                }),
                on_scroll_wheel: Rc::new(move |delta, _window, cx| {
                    scroll_e.update(cx, |shell, cx| {
                        if shell.terminal.scroll_active(delta) {
                            cx.notify();
                        }
                    });
                }),
                on_copy_output: Rc::new(move |_window, cx| {
                    copy_e.update(cx, |shell, cx| {
                        shell.copy_active_terminal_output(cx);
                    });
                }),
            },
            &theme,
        ))
    }
}
