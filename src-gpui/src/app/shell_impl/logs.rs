use gpui::{AnyElement, App, ClipboardItem, Context, SharedString, Window, div, prelude::*};
use orbit_core::kubernetes::logs::{format_logs_as_csv, format_logs_as_json};

use super::super::*;
use crate::components::NotificationSeverity;
use crate::navigation::LogsTabTarget;
use crate::shell::coordinator::*;
use crate::state::{ClusterBridgeCommand, TabDropPosition};
use crate::theme::OrbitTheme;

impl OrbitShell {
    pub(crate) fn open_logs_tab(
        &mut self,
        kind: &str,
        namespace: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        if let Some(cmd) = open_logs_tab_in_state(
            &mut self.tabs,
            &mut self.log_tabs,
            &mut self.next_log_stream_id,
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

    pub(crate) fn open_pod_previous_logs(
        &mut self,
        namespace: &str,
        pod_name: &str,
        container: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(cluster_id) = self.active_cluster_id().map(str::to_string) else {
            return;
        };
        let target = LogsTabTarget {
            kind: "Pod".to_string(),
            namespace: namespace.to_string(),
            name: pod_name.to_string(),
        };
        let _ = self.tabs.open_logs_tab(target.clone());
        let prev_stream_id = self.log_tabs.get(&target).map(|s| s.stream_id);
        let stream_id = self.next_log_stream_id;
        self.next_log_stream_id = self.next_log_stream_id.saturating_add(1);

        let viewer = self
            .log_tabs
            .entry(target.clone())
            .or_insert_with(|| views::logs::LogViewerState::new(target.clone(), stream_id));
        viewer.previous_container = true;
        viewer.selected_container = container.clone();
        viewer.reset_for_restart(stream_id);
        let tail_lines = viewer.tail_lines;
        let since_seconds = viewer.since_preset.since_seconds();
        let include_unavailable_pods = viewer.include_unavailable_pods;

        if let Some(prev_id) = prev_stream_id {
            self.dispatch_command(ClusterBridgeCommand::StopLogStream { stream_id: prev_id });
        }
        self.dispatch_command(ClusterBridgeCommand::StartLogStream {
            cluster_id,
            stream_id,
            namespace: target.namespace,
            workload_kind: target.kind,
            workload_name: target.name,
            pod_filter: None,
            container_filter: container,
            tail_lines,
            since_seconds,
            previous: true,
            include_unavailable_pods,
        });
        self.pending_dock_focus_tab = self.tabs.active_tab();
        cx.notify();
    }

    pub(crate) fn restart_log_stream_for_tab(
        &mut self,
        target: &LogsTabTarget,
        cx: &mut Context<Self>,
    ) {
        let Some(cluster_id) = self.active_cluster_id().map(str::to_string) else {
            return;
        };
        let Some(log_state) = self.log_tabs.get_mut(target) else {
            return;
        };
        let prev_stream_id = log_state.stream_id;
        let new_stream_id = self.next_log_stream_id;
        self.next_log_stream_id = self.next_log_stream_id.saturating_add(1);
        log_state.reset_for_restart(new_stream_id);
        let cmd = ClusterBridgeCommand::StartLogStream {
            cluster_id,
            stream_id: new_stream_id,
            namespace: target.namespace.clone(),
            workload_kind: target.kind.clone(),
            workload_name: target.name.clone(),
            pod_filter: log_state.selected_pod.clone(),
            container_filter: log_state.selected_container.clone(),
            tail_lines: log_state.tail_lines,
            since_seconds: log_state.since_preset.since_seconds(),
            previous: log_state.previous_container,
            include_unavailable_pods: log_state.include_unavailable_pods,
        };
        self.dispatch_command(ClusterBridgeCommand::StopLogStream {
            stream_id: prev_stream_id,
        });
        self.dispatch_command(cmd);
        cx.notify();
    }

    pub(crate) fn cleanup_closed_log_tabs(&mut self, closed: Vec<LogsTabTarget>) {
        for cmd in cleanup_closed_log_tabs_in_state(&mut self.log_tabs, closed) {
            self.dispatch_command(cmd);
        }
    }

    pub(crate) fn export_logs(
        &mut self,
        target: LogsTabTarget,
        format: views::logs::LogExportFormat,
        cx: &mut Context<Self>,
    ) {
        let Some(log_state) = self.log_tabs.get(&target) else {
            return;
        };
        let rows = log_state.build_export_rows();
        let (ext, payload_res) = match format {
            views::logs::LogExportFormat::Json => (
                "json",
                format_logs_as_json(&rows).map_err(|e| format!("Failed to serialize JSON: {e}")),
            ),
            views::logs::LogExportFormat::Csv => ("csv", Ok(format_logs_as_csv(&rows))),
        };
        let payload = match payload_res {
            Ok(p) => p,
            Err(err) => {
                self.record_notification(
                    NotificationSeverity::Error,
                    "Export Logs Failed",
                    err.clone(),
                );
                self.action_toast.show_error("Export Logs Failed", err);
                cx.notify();
                return;
            }
        };

        let suggested_name = format!("{}-logs.{ext}", target.name);
        let directory = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        let rx = cx.prompt_for_new_path(&directory, Some(&suggested_name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            let write_res = cx
                .background_executor()
                .spawn(async move { std::fs::write(&path, payload).map(|()| path) })
                .await;
            let _ = this.update(cx, |shell, cx| {
                match write_res {
                    Ok(saved_path) => {
                        let msg = format!("Saved to {}", saved_path.display());
                        shell.record_notification(
                            NotificationSeverity::Success,
                            "Logs Exported",
                            msg.clone(),
                        );
                        shell.action_toast.show_success("Logs Exported", msg);
                    }
                    Err(err) => {
                        let msg = format!("Failed to write file: {err}");
                        shell.record_notification(
                            NotificationSeverity::Error,
                            "Export Logs Failed",
                            msg.clone(),
                        );
                        shell.action_toast.show_error("Export Logs Failed", msg);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn copy_logs_for_tab(&mut self, target: &LogsTabTarget, cx: &mut Context<Self>) {
        if let Some(s) = self.log_tabs.get(target) {
            let text = s.copy_text();
            if !text.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.notify_copied("Copied Logs", "Copied log lines to clipboard", cx);
            }
        }
    }

    pub(crate) fn render_logs_tab_content(
        &mut self,
        target: &LogsTabTarget,
        panel_search_input: Option<gpui::Entity<gpui::component::input::InputState>>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let search_input = panel_search_input.unwrap_or_else(|| self.log_search_input.clone());
        let make_cb = |f: fn(&mut Self, &LogsTabTarget, &mut Window, &mut Context<Self>)| {
            let entity = cx.entity().clone();
            let target = target.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                entity.update(cx, |shell, cx| f(shell, &target, window, cx));
            })
        };
        fn make_opt_cb<T: 'static>(
            entity: gpui::Entity<OrbitShell>,
            target: LogsTabTarget,
            f: fn(&mut views::logs::LogViewerState, T),
        ) -> views::logs::LogOptionCallback<T> {
            std::rc::Rc::new(move |value: T, _window: &mut Window, cx: &mut App| {
                entity.update(cx, |shell, cx| {
                    if let Some(s) = shell.log_tabs.get_mut(&target) {
                        f(s, value);
                        shell.restart_log_stream_for_tab(&target, cx);
                    }
                });
            })
        }

        let callbacks = views::logs::LogViewerCallbacks {
            on_select_pod: make_opt_cb(
                cx.entity().clone(),
                target.clone(),
                views::logs::LogViewerState::set_selected_pod,
            ),
            on_select_container: make_opt_cb(
                cx.entity().clone(),
                target.clone(),
                views::logs::LogViewerState::set_selected_container,
            ),
            on_toggle_include_unavailable: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.include_unavailable_pods = !s.include_unavailable_pods;
                }
                shell.restart_log_stream_for_tab(target, cx);
            }),
            on_toggle_previous: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.toggle_previous();
                }
                shell.restart_log_stream_for_tab(target, cx);
            }),
            on_select_since_preset: make_opt_cb(
                cx.entity().clone(),
                target.clone(),
                views::logs::LogViewerState::set_since_preset,
            ),
            on_toggle_filter_error: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.toggle_filter_error();
                }
                cx.notify();
            }),
            on_toggle_filter_warn: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.toggle_filter_warn();
                }
                cx.notify();
            }),
            on_toggle_regex: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.toggle_regex();
                }
                cx.notify();
            }),
            on_select_tail_lines: make_opt_cb(
                cx.entity().clone(),
                target.clone(),
                views::logs::LogViewerState::set_tail_lines,
            ),
            on_focus_search: {
                let entity = cx.entity().clone();
                let target = target.clone();
                let focus_input = search_input.clone();
                std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                    let focus_input = focus_input.clone();
                    entity.update(cx, |shell, cx| {
                        if let Some(s) = shell.log_tabs.get_mut(&target) {
                            s.search_focused = true;
                        }
                        crate::components::focus_text_input(&focus_input, window, cx);
                        cx.notify();
                    });
                })
            },
            on_clear_search: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.set_search_query(String::new());
                }
                cx.notify();
            }),
            on_prev_match: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.prev_match();
                }
                cx.notify();
            }),
            on_next_match: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.next_match();
                }
                cx.notify();
            }),
            on_toggle_pause: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.toggle_pause();
                }
                cx.notify();
            }),
            on_toggle_follow: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.toggle_follow();
                }
                cx.notify();
            }),
            on_toggle_wrap: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.toggle_wrap();
                }
                cx.notify();
            }),
            copy_value_fn: {
                let entity = cx.entity().clone();
                let target = target.clone();
                std::rc::Rc::new(move |_w: &mut Window, cx: &mut App| {
                    entity
                        .read(cx)
                        .log_tabs
                        .get(&target)
                        .map(views::logs::LogViewerState::copy_text)
                        .unwrap_or_default()
                        .into()
                })
            },
            on_copied: {
                let entity = cx.entity().clone();
                std::rc::Rc::new(move |copied: SharedString, _w: &mut Window, cx: &mut App| {
                    if !copied.is_empty() {
                        entity.update(cx, |shell, cx| {
                            shell.notify_copied("Copied Logs", "Copied log lines to clipboard", cx);
                        });
                    }
                })
            },
            on_export: {
                let entity = cx.entity().clone();
                let target = target.clone();
                std::rc::Rc::new(move |format, _w, cx| {
                    entity.update(cx, |shell, cx| {
                        shell.export_logs(target.clone(), format, cx);
                    });
                })
            },
            on_line_mouse_down: {
                let entity = cx.entity().clone();
                let target = target.clone();
                std::rc::Rc::new(move |visible_idx, shift, window, cx| {
                    entity.update(cx, |shell, cx| {
                        if let Some(s) = shell.log_tabs.get_mut(&target) {
                            s.search_focused = false;
                            s.select_line(visible_idx, shift);
                            s.is_dragging_selection = true;
                        }
                        shell.focus_handle.focus(window, cx);
                        cx.notify();
                    });
                })
            },
            on_line_mouse_move: {
                let entity = cx.entity().clone();
                let target = target.clone();
                std::rc::Rc::new(move |visible_idx, _w, cx| {
                    entity.update(cx, |shell, cx| {
                        if let Some(s) = shell.log_tabs.get_mut(&target)
                            && s.is_dragging_selection
                        {
                            s.extend_drag_selection(visible_idx);
                            cx.notify();
                        }
                    });
                })
            },
            on_scroll_wheel_up: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target)
                    && s.is_following
                {
                    s.is_following = false;
                    cx.notify();
                }
            }),
            on_reconnect: make_cb(|shell, target, _w, cx| {
                shell.restart_log_stream_for_tab(target, cx);
            }),
        };

        if let Some(log_state) = self.log_tabs.get_mut(target) {
            views::logs::render_logs_view(log_state, theme, &search_input, callbacks)
        } else {
            div().into_any_element()
        }
    }

    pub(crate) fn move_tab_left(
        &mut self,
        tab: impl Into<navigation::WorkspaceTab>,
        cx: &mut Context<Self>,
    ) {
        self.tabs.move_tab_left(tab);
        self.persist_tabs();
        cx.notify();
    }

    pub(crate) fn move_tab_right(
        &mut self,
        tab: impl Into<navigation::WorkspaceTab>,
        cx: &mut Context<Self>,
    ) {
        self.tabs.move_tab_right(tab);
        self.persist_tabs();
        cx.notify();
    }

    pub(crate) fn reorder_tab_drop(
        &mut self,
        from_idx: usize,
        hover_idx: usize,
        pos: TabDropPosition,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.apply_drop(from_idx, hover_idx, pos) {
            self.persist_tabs();
        }
        cx.notify();
    }
}
