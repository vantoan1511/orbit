use gpui::component::input::InputState;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, MouseDownEvent, SharedString, Window, div,
    prelude::*,
};

use crate::components::{ResourceDrawerTabId, ResourceDrawerTarget, extract_ports_from_replicaset};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::state::WorkloadActionKind;
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

use super::{make_clone_callback, make_copy_image_callback};

impl OrbitShell {
    pub(super) fn render_workloads_sets_workspace(
        &mut self,
        view: WorkspaceView,
        panel_search_input: Option<Entity<InputState>>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match view {
            WorkspaceView::ReplicaSets => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .replicasets
                            .table
                            .toggle_sort(col_id.as_ref());
                        let cfg = shell.resources.replicasets.table.to_persisted_config();
                        shell.persist_table_config("replicasets", cfg);
                        cx.notify();
                    });
                };

                let row_entity = cx.entity().clone();
                let on_row_click = move |_row_idx: usize,
                                         row_key: SharedString,
                                         _event: &gpui::ClickEvent,
                                         _window: &mut Window,
                                         cx: &mut App| {
                    row_entity.update(cx, |shell, cx| {
                        shell.resources.replicasets.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::ReplicaSet {
                                name: name.to_string(),
                                namespace: ns.to_string(),
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
                        } else {
                            cx.notify();
                        }
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          replicaset: &orbit_core::kubernetes::models::ReplicaSetInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = replicaset.name.clone();
                        let namespace = replicaset.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::ReplicaSet {
                            name: replicaset.name.clone(),
                            namespace: replicaset.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(WorkspaceView::ReplicaSets, &namespace, cx);
                            });
                        };
                        let refresh_ctx_entity = ctx_entity.clone();
                        let refresh_cb = move |_w: &mut Window, cx: &mut App| {
                            refresh_ctx_entity.update(cx, |shell, cx| {
                                shell.refresh_workspace(cx);
                            });
                        };
                        let details_entity = ctx_entity.clone();
                        let details_target = drawer_target.clone();
                        let view_details = move |_w: &mut Window, cx: &mut App| {
                            details_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    details_target.clone(),
                                    ResourceDrawerTabId::Overview,
                                    cx,
                                );
                            });
                        };
                        let yaml_entity = ctx_entity.clone();
                        let yaml_target = drawer_target.clone();
                        let view_yaml = move |_w: &mut Window, cx: &mut App| {
                            yaml_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    yaml_target.clone(),
                                    ResourceDrawerTabId::Yaml,
                                    cx,
                                );
                            });
                        };
                        let scale_action = {
                            let e = ctx_entity.clone();
                            let ns = replicaset.namespace.clone();
                            let name = replicaset.name.clone();
                            let replicas = replicaset.replicas.desired;
                            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_scale_modal(
                                        "ReplicaSet",
                                        &ns,
                                        &name,
                                        replicas,
                                        window,
                                        cx,
                                    );
                                });
                            })
                        };
                        let delete_action = {
                            let e = ctx_entity.clone();
                            let ns = replicaset.namespace.clone();
                            let name = replicaset.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "ReplicaSet",
                                        Some(&ns),
                                        &name,
                                        window,
                                        cx,
                                    );
                                });
                            }
                        };
                        let view_logs = {
                            let entity = ctx_entity.clone();
                            let name = replicaset.name.clone();
                            let ns = replicaset.namespace.clone();
                            move |_window: &mut Window, cx: &mut App| {
                                entity.update(cx, |shell, cx| {
                                    shell.open_logs_tab("ReplicaSet", &ns, &name, cx);
                                });
                            }
                        };
                        let rs_ns = replicaset.namespace.clone();
                        let rs_name = replicaset.name.clone();
                        let rs_ports = extract_ports_from_replicaset(replicaset);
                        let pf_entity = ctx_entity.clone();
                        let port_forward_action = move |window: &mut Window, cx: &mut App| {
                            let ns = rs_ns.clone();
                            let name = rs_name.clone();
                            let ports = rs_ports.clone();
                            pf_entity.update(cx, |shell, cx| {
                                shell.open_port_forward_target_modal(
                                    &ns,
                                    "ReplicaSet",
                                    &name,
                                    ports,
                                    window,
                                    cx,
                                );
                            });
                        };
                        let edit_entity = ctx_entity.clone();
                        let edit_target = drawer_target.clone();
                        let edit_resource = move |_w: &mut Window, cx: &mut App| {
                            edit_entity.update(cx, |shell, cx| {
                                shell.open_edit_tab(
                                    edit_target.kind(),
                                    edit_target.namespace(),
                                    edit_target.name(),
                                    cx,
                                );
                            });
                        };
                        let copy_image =
                            make_copy_image_callback(ctx_entity.clone(), replicaset.images.clone());
                        let clone_resource = make_clone_callback(
                            ctx_entity.clone(),
                            "ReplicaSet",
                            Some(replicaset.namespace.clone()),
                            replicaset.name.clone(),
                        );
                        let entries = views::replicasets::build_replicaset_context_menu_entries(
                            replicaset,
                            copy_name,
                            copy_image,
                            filter_ns,
                            refresh_cb,
                            view_details,
                            view_yaml,
                            edit_resource,
                            clone_resource,
                            view_logs,
                            port_forward_action,
                            move |w, cx| scale_action(w, cx),
                            delete_action,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.replicasets.table.selected_row_key =
                                Some(row_key.to_string());
                            shell.open_context_menu(anchor, entries, window, cx);
                        });
                    };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };

                let yaml_entity = cx.entity().clone();
                let on_row_quick_yaml =
                    move |_row_idx: usize,
                          row_key: SharedString,
                          _event: &gpui::ClickEvent,
                          _window: &mut Window,
                          cx: &mut App| {
                        yaml_entity.update(cx, |shell, cx| {
                            shell.resources.replicasets.table.selected_row_key =
                                Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::ReplicaSet {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                views::replicasets::render_replicasets_view(
                    &self.resources.replicasets,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::ReplicaSets).tab_id(),
                        WorkspaceView::ReplicaSets,
                        gpui::Anchor::TopLeft,
                        theme,
                        cx,
                    )),
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.workload_add_callback(WorkspaceView::ReplicaSets, "ReplicaSet", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::ReplicaSets,
                        panel_search_input,
                        cx,
                    )),
                    Some(self.inline_edit_view_props(cx)),
                )
            }
            WorkspaceView::DaemonSets => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .daemonsets
                            .table
                            .toggle_sort(col_id.as_ref());
                        let cfg = shell.resources.daemonsets.table.to_persisted_config();
                        shell.persist_table_config("daemonsets", cfg);
                        cx.notify();
                    });
                };

                let row_entity = cx.entity().clone();
                let on_row_click = move |_row_idx: usize,
                                         row_key: SharedString,
                                         _event: &gpui::ClickEvent,
                                         _window: &mut Window,
                                         cx: &mut App| {
                    row_entity.update(cx, |shell, cx| {
                        shell.resources.daemonsets.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::DaemonSet {
                                name: name.to_string(),
                                namespace: ns.to_string(),
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
                        } else {
                            cx.notify();
                        }
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          daemonset: &orbit_core::kubernetes::models::DaemonSetInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = daemonset.name.clone();
                        let namespace = daemonset.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::DaemonSet {
                            name: daemonset.name.clone(),
                            namespace: daemonset.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(WorkspaceView::DaemonSets, &namespace, cx);
                            });
                        };
                        let refresh_ctx_entity = ctx_entity.clone();
                        let refresh_cb = move |_w: &mut Window, cx: &mut App| {
                            refresh_ctx_entity.update(cx, |shell, cx| {
                                shell.refresh_workspace(cx);
                            });
                        };
                        let details_entity = ctx_entity.clone();
                        let details_target = drawer_target.clone();
                        let view_details = move |_w: &mut Window, cx: &mut App| {
                            details_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    details_target.clone(),
                                    ResourceDrawerTabId::Overview,
                                    cx,
                                );
                            });
                        };
                        let yaml_entity = ctx_entity.clone();
                        let yaml_target = drawer_target.clone();
                        let view_yaml = move |_w: &mut Window, cx: &mut App| {
                            yaml_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    yaml_target.clone(),
                                    ResourceDrawerTabId::Yaml,
                                    cx,
                                );
                            });
                        };
                        let restart_action = {
                            let e = ctx_entity.clone();
                            let ns = daemonset.namespace.clone();
                            let name = daemonset.name.clone();
                            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_restart_confirm_modal(
                                        WorkloadActionKind::Restart,
                                        "DaemonSet",
                                        &ns,
                                        &name,
                                        window,
                                        cx,
                                    );
                                });
                            })
                        };
                        let delete_action = {
                            let e = ctx_entity.clone();
                            let ns = daemonset.namespace.clone();
                            let name = daemonset.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "DaemonSet",
                                        Some(&ns),
                                        &name,
                                        window,
                                        cx,
                                    );
                                });
                            }
                        };
                        let view_logs = {
                            let entity = ctx_entity.clone();
                            let name = daemonset.name.clone();
                            let ns = daemonset.namespace.clone();
                            move |_window: &mut Window, cx: &mut App| {
                                entity.update(cx, |shell, cx| {
                                    shell.open_logs_tab("DaemonSet", &ns, &name, cx);
                                });
                            }
                        };
                        let edit_entity = ctx_entity.clone();
                        let edit_target = drawer_target.clone();
                        let edit_resource = move |_w: &mut Window, cx: &mut App| {
                            edit_entity.update(cx, |shell, cx| {
                                shell.open_edit_tab(
                                    edit_target.kind(),
                                    edit_target.namespace(),
                                    edit_target.name(),
                                    cx,
                                );
                            });
                        };
                        let copy_image =
                            make_copy_image_callback(ctx_entity.clone(), daemonset.images.clone());
                        let clone_resource = make_clone_callback(
                            ctx_entity.clone(),
                            "DaemonSet",
                            Some(daemonset.namespace.clone()),
                            daemonset.name.clone(),
                        );
                        let rollout_history = {
                            let e = ctx_entity.clone();
                            let ns = daemonset.namespace.clone();
                            let n = daemonset.name.clone();
                            move |_w: &mut Window, cx: &mut App| {
                                let ns = ns.clone();
                                let n = n.clone();
                                e.update(cx, |shell, cx| {
                                    shell.open_resource_drawer(
                                        ResourceDrawerTarget::DaemonSet {
                                            name: n,
                                            namespace: ns,
                                        },
                                        ResourceDrawerTabId::RolloutHistory,
                                        cx,
                                    );
                                });
                            }
                        };
                        let entries = views::daemonsets::build_daemonset_context_menu_entries(
                            daemonset,
                            copy_name,
                            copy_image,
                            filter_ns,
                            refresh_cb,
                            view_details,
                            view_yaml,
                            rollout_history,
                            edit_resource,
                            clone_resource,
                            view_logs,
                            move |w, cx| restart_action(w, cx),
                            delete_action,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.daemonsets.table.selected_row_key =
                                Some(row_key.to_string());
                            shell.open_context_menu(anchor, entries, window, cx);
                        });
                    };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };

                let yaml_entity = cx.entity().clone();
                let on_row_quick_yaml =
                    move |_row_idx: usize,
                          row_key: SharedString,
                          _event: &gpui::ClickEvent,
                          _window: &mut Window,
                          cx: &mut App| {
                        yaml_entity.update(cx, |shell, cx| {
                            shell.resources.daemonsets.table.selected_row_key =
                                Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::DaemonSet {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                views::daemonsets::render_daemonsets_view(
                    &self.resources.daemonsets,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::DaemonSets).tab_id(),
                        WorkspaceView::DaemonSets,
                        gpui::Anchor::TopLeft,
                        theme,
                        cx,
                    )),
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.workload_add_callback(WorkspaceView::DaemonSets, "DaemonSet", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::DaemonSets,
                        panel_search_input,
                        cx,
                    )),
                    Some(self.inline_edit_view_props(cx)),
                )
            }
            _ => div().into_any_element(),
        }
    }
}
