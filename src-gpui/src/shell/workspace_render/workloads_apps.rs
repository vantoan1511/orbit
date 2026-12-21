use gpui::component::input::InputState;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, MouseDownEvent, SharedString, Window, div,
    prelude::*,
};

use crate::components::{
    ResourceDrawerTabId, ResourceDrawerTarget, extract_ports_from_deployment,
    extract_ports_from_statefulset,
};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::state::WorkloadActionKind;
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

use super::{make_clone_callback, make_copy_image_callback};

impl OrbitShell {
    pub(super) fn render_workloads_apps_workspace(
        &mut self,
        view: WorkspaceView,
        panel_search_input: Option<Entity<InputState>>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match view {
            WorkspaceView::Deployments => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .deployments
                            .table
                            .toggle_sort(col_id.as_ref());
                        let cfg = shell.resources.deployments.table.to_persisted_config();
                        shell.persist_table_config("deployments", cfg);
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
                        shell.resources.deployments.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::Deployment {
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
                          deployment: &orbit_core::kubernetes::models::DeploymentInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = deployment.name.clone();
                        let namespace = deployment.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::Deployment {
                            name: deployment.name.clone(),
                            namespace: deployment.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(WorkspaceView::Deployments, &namespace, cx);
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
                            let ns = deployment.namespace.clone();
                            let name = deployment.name.clone();
                            let replicas = deployment.replicas.desired;
                            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_scale_modal(
                                        "Deployment",
                                        &ns,
                                        &name,
                                        replicas,
                                        window,
                                        cx,
                                    );
                                });
                            })
                        };
                        let restart_action = {
                            let e = ctx_entity.clone();
                            let ns = deployment.namespace.clone();
                            let name = deployment.name.clone();
                            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_restart_confirm_modal(
                                        WorkloadActionKind::Restart,
                                        "Deployment",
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
                            let ns = deployment.namespace.clone();
                            let name = deployment.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "Deployment",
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
                            let name = deployment.name.clone();
                            let ns = deployment.namespace.clone();
                            move |_window: &mut Window, cx: &mut App| {
                                entity.update(cx, |shell, cx| {
                                    shell.open_logs_tab("Deployment", &ns, &name, cx);
                                });
                            }
                        };
                        let dep_ns = deployment.namespace.clone();
                        let dep_name = deployment.name.clone();
                        let dep_ports = extract_ports_from_deployment(deployment);
                        let pf_entity = ctx_entity.clone();
                        let port_forward_action = move |window: &mut Window, cx: &mut App| {
                            let ns = dep_ns.clone();
                            let name = dep_name.clone();
                            let ports = dep_ports.clone();
                            pf_entity.update(cx, |shell, cx| {
                                shell.open_port_forward_target_modal(
                                    &ns,
                                    "Deployment",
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
                            make_copy_image_callback(ctx_entity.clone(), deployment.images.clone());
                        let clone_resource = make_clone_callback(
                            ctx_entity.clone(),
                            "Deployment",
                            Some(deployment.namespace.clone()),
                            deployment.name.clone(),
                        );
                        let rollout_history = {
                            let e = ctx_entity.clone();
                            let ns = deployment.namespace.clone();
                            let n = deployment.name.clone();
                            move |_w: &mut Window, cx: &mut App| {
                                let ns = ns.clone();
                                let n = n.clone();
                                e.update(cx, |shell, cx| {
                                    shell.open_resource_drawer(
                                        ResourceDrawerTarget::Deployment {
                                            name: n,
                                            namespace: ns,
                                        },
                                        ResourceDrawerTabId::RolloutHistory,
                                        cx,
                                    );
                                });
                            }
                        };
                        let pause_resume = {
                            let e = ctx_entity.clone();
                            let ns = deployment.namespace.clone();
                            let n = deployment.name.clone();
                            let next_paused = !deployment.paused;
                            move |_w: &mut Window, cx: &mut App| {
                                let ns = ns.clone();
                                let n = n.clone();
                                e.update(cx, |shell, cx| {
                                    shell.toggle_deployment_paused(ns, n, next_paused, cx);
                                });
                            }
                        };
                        let entries = views::deployments::build_deployment_context_menu_entries(
                            deployment,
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
                            port_forward_action,
                            move |w, cx| scale_action(w, cx),
                            move |w, cx| restart_action(w, cx),
                            pause_resume,
                            delete_action,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.deployments.table.selected_row_key =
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
                            shell.resources.deployments.table.selected_row_key =
                                Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::Deployment {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                views::deployments::render_deployments_view(
                    &self.resources.deployments,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::Deployments).tab_id(),
                        WorkspaceView::Deployments,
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
                    self.workload_add_callback(WorkspaceView::Deployments, "Deployment", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::Deployments,
                        panel_search_input,
                        cx,
                    )),
                    Some(self.inline_edit_view_props(cx)),
                )
            }
            WorkspaceView::StatefulSets => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .statefulsets
                            .table
                            .toggle_sort(col_id.as_ref());
                        let cfg = shell.resources.statefulsets.table.to_persisted_config();
                        shell.persist_table_config("statefulsets", cfg);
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
                        shell.resources.statefulsets.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::StatefulSet {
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
                          statefulset: &orbit_core::kubernetes::models::StatefulSetInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = statefulset.name.clone();
                        let namespace = statefulset.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::StatefulSet {
                            name: statefulset.name.clone(),
                            namespace: statefulset.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(WorkspaceView::StatefulSets, &namespace, cx);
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
                            let ns = statefulset.namespace.clone();
                            let name = statefulset.name.clone();
                            let replicas = statefulset.replicas.desired;
                            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_scale_modal(
                                        "StatefulSet",
                                        &ns,
                                        &name,
                                        replicas,
                                        window,
                                        cx,
                                    );
                                });
                            })
                        };
                        let restart_action = {
                            let e = ctx_entity.clone();
                            let ns = statefulset.namespace.clone();
                            let name = statefulset.name.clone();
                            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_restart_confirm_modal(
                                        WorkloadActionKind::Restart,
                                        "StatefulSet",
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
                            let ns = statefulset.namespace.clone();
                            let name = statefulset.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "StatefulSet",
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
                            let name = statefulset.name.clone();
                            let ns = statefulset.namespace.clone();
                            move |_window: &mut Window, cx: &mut App| {
                                entity.update(cx, |shell, cx| {
                                    shell.open_logs_tab("StatefulSet", &ns, &name, cx);
                                });
                            }
                        };
                        let ss_ns = statefulset.namespace.clone();
                        let ss_name = statefulset.name.clone();
                        let ss_ports = extract_ports_from_statefulset(statefulset);
                        let pf_entity = ctx_entity.clone();
                        let port_forward_action = move |window: &mut Window, cx: &mut App| {
                            let ns = ss_ns.clone();
                            let name = ss_name.clone();
                            let ports = ss_ports.clone();
                            pf_entity.update(cx, |shell, cx| {
                                shell.open_port_forward_target_modal(
                                    &ns,
                                    "StatefulSet",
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
                        let copy_image = make_copy_image_callback(
                            ctx_entity.clone(),
                            statefulset.images.clone(),
                        );
                        let clone_resource = make_clone_callback(
                            ctx_entity.clone(),
                            "StatefulSet",
                            Some(statefulset.namespace.clone()),
                            statefulset.name.clone(),
                        );
                        let rollout_history = {
                            let e = ctx_entity.clone();
                            let ns = statefulset.namespace.clone();
                            let n = statefulset.name.clone();
                            move |_w: &mut Window, cx: &mut App| {
                                let ns = ns.clone();
                                let n = n.clone();
                                e.update(cx, |shell, cx| {
                                    shell.open_resource_drawer(
                                        ResourceDrawerTarget::StatefulSet {
                                            name: n,
                                            namespace: ns,
                                        },
                                        ResourceDrawerTabId::RolloutHistory,
                                        cx,
                                    );
                                });
                            }
                        };
                        let entries = views::statefulsets::build_statefulset_context_menu_entries(
                            statefulset,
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
                            port_forward_action,
                            move |w, cx| scale_action(w, cx),
                            move |w, cx| restart_action(w, cx),
                            delete_action,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.statefulsets.table.selected_row_key =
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
                            shell.resources.statefulsets.table.selected_row_key =
                                Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::StatefulSet {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                views::statefulsets::render_statefulsets_view(
                    &self.resources.statefulsets,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::StatefulSets).tab_id(),
                        WorkspaceView::StatefulSets,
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
                    self.workload_add_callback(WorkspaceView::StatefulSets, "StatefulSet", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::StatefulSets,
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
