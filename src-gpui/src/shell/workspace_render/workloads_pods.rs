use gpui::component::input::InputState;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, MouseDownEvent, SharedString, Window, div,
    prelude::*,
};

use crate::components::{ResourceDrawerTabId, ResourceDrawerTarget, extract_ports_from_pod};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::state::WorkloadActionKind;
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

use super::{make_clone_callback, make_copy_image_callback};

impl OrbitShell {
    pub(super) fn render_workloads_pods_workspace(
        &mut self,
        view: WorkspaceView,
        panel_search_input: Option<Entity<InputState>>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match view {
            WorkspaceView::Pods => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell.resources.pods.table.toggle_sort(col_id.as_ref());
                        let cfg = shell.resources.pods.table.to_persisted_config();
                        shell.persist_table_config("pods", cfg);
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
                        shell.resources.pods.table.selected_row_key = Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::Pod {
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
                          pod: &orbit_core::kubernetes::models::PodInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = pod.name.clone();
                        let namespace = pod.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::Pod {
                            name: pod.name.clone(),
                            namespace: pod.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(WorkspaceView::Pods, &namespace, cx);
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
                        let restart_pod_action = {
                            let e = ctx_entity.clone();
                            let ns = pod.namespace.clone();
                            let name = pod.name.clone();
                            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_restart_confirm_modal(
                                        WorkloadActionKind::RestartPod,
                                        "Pod",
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
                            let ns = pod.namespace.clone();
                            let name = pod.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "Pod",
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
                            let name = pod.name.clone();
                            let ns = pod.namespace.clone();
                            move |_window: &mut Window, cx: &mut App| {
                                entity.update(cx, |shell, cx| {
                                    shell.open_logs_tab("Pod", &ns, &name, cx);
                                });
                            }
                        };
                        let exec_shell = {
                            let entity = ctx_entity.clone();
                            let name = pod.name.clone();
                            let ns = pod.namespace.clone();
                            move |window: &mut Window, cx: &mut App| {
                                entity.update(cx, |shell, cx| {
                                    shell.open_pod_terminal(
                                        ns.clone(),
                                        name.clone(),
                                        None,
                                        window,
                                        cx,
                                    );
                                });
                            }
                        };
                        let pod_ns = pod.namespace.clone();
                        let pod_name = pod.name.clone();
                        let pod_ports = extract_ports_from_pod(pod);
                        let pf_entity = ctx_entity.clone();
                        let port_forward_action = move |window: &mut Window, cx: &mut App| {
                            let ns = pod_ns.clone();
                            let name = pod_name.clone();
                            let ports = pod_ports.clone();
                            pf_entity.update(cx, |shell, cx| {
                                shell.open_port_forward_target_modal(
                                    &ns, "Pod", &name, ports, window, cx,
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
                            make_copy_image_callback(ctx_entity.clone(), pod.images.clone());
                        let clone_resource = make_clone_callback(
                            ctx_entity.clone(),
                            "Pod",
                            Some(pod.namespace.clone()),
                            pod.name.clone(),
                        );
                        let entries = views::pods::build_pod_context_menu_entries(
                            pod,
                            copy_name,
                            copy_image,
                            filter_ns,
                            refresh_cb,
                            view_details,
                            view_yaml,
                            edit_resource,
                            clone_resource,
                            view_logs,
                            exec_shell,
                            port_forward_action,
                            move |w, cx| restart_pod_action(w, cx),
                            delete_action,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.pods.table.selected_row_key = Some(row_key.to_string());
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
                            shell.resources.pods.table.selected_row_key = Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::Pod {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                views::pods::render_pods_view(
                    &self.resources.pods,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::Pods).tab_id(),
                        WorkspaceView::Pods,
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
                    self.workload_add_callback(WorkspaceView::Pods, "Pod", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::Pods,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::Hpas => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .hpas
                            .table
                            .toggle_sort(col_id.as_ref());
                        let cfg = shell.resources.list_views.hpas.table.to_persisted_config();
                        shell.persist_table_config("hpas", cfg);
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
                        shell.resources.list_views.hpas.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::Hpa {
                                name: name.to_string(),
                                namespace: ns.to_string(),
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
                        } else {
                            cx.notify();
                        }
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
                            shell.resources.list_views.hpas.table.selected_row_key =
                                Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::Hpa {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          hpa: &orbit_core::kubernetes::models::HpaInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = hpa.name.clone();
                        let namespace = hpa.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::Hpa {
                            name: hpa.name.clone(),
                            namespace: hpa.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(WorkspaceView::Hpas, &namespace, cx);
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
                        let yaml_ctx_entity = ctx_entity.clone();
                        let yaml_target = drawer_target.clone();
                        let view_yaml = move |_w: &mut Window, cx: &mut App| {
                            yaml_ctx_entity.update(cx, |shell, cx| {
                                shell.open_resource_drawer(
                                    yaml_target.clone(),
                                    ResourceDrawerTabId::Yaml,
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
                        let clone_resource = make_clone_callback(
                            ctx_entity.clone(),
                            "HorizontalPodAutoscaler",
                            Some(hpa.namespace.clone()),
                            hpa.name.clone(),
                        );
                        let entries = views::hpas::build_hpa_context_menu_entries(
                            hpa,
                            copy_name,
                            filter_ns,
                            refresh_cb,
                            view_details,
                            view_yaml,
                            edit_resource,
                            clone_resource,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.list_views.hpas.table.selected_row_key =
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

                views::hpas::render_hpas_view(
                    &self.resources.list_views.hpas,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::Hpas).tab_id(),
                        WorkspaceView::Hpas,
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
                    self.namespaced_add_callback(
                        WorkspaceView::Hpas,
                        "HorizontalPodAutoscaler",
                        cx,
                    ),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::Hpas,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            _ => div().into_any_element(),
        }
    }
}
