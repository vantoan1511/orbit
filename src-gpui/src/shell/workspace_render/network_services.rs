use gpui::component::input::InputState;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, MouseDownEvent, SharedString, Window, div,
    prelude::*,
};

use crate::components::{ResourceDrawerTabId, ResourceDrawerTarget, extract_ports_from_service};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::state::ClusterConnectionState;
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

use super::make_clone_callback;

impl OrbitShell {
    pub(super) fn render_network_services_workspace(
        &mut self,
        view: WorkspaceView,
        panel_search_input: Option<Entity<InputState>>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match view {
            WorkspaceView::Services => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell.resources.services.table.toggle_sort(col_id.as_ref());
                        let cfg = shell.resources.services.table.to_persisted_config();
                        shell.persist_table_config("services", cfg);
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
                        shell.resources.services.table.selected_row_key = Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::Service {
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
                          svc: &orbit_core::kubernetes::models::ServiceInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = svc.name.clone();
                        let namespace = svc.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::Service {
                            name: svc.name.clone(),
                            namespace: svc.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(WorkspaceView::Services, &namespace, cx);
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
                        let delete_action = {
                            let e = ctx_entity.clone();
                            let ns = svc.namespace.clone();
                            let name = svc.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "Service",
                                        Some(&ns),
                                        &name,
                                        window,
                                        cx,
                                    );
                                });
                            }
                        };
                        let svc_ns = svc.namespace.clone();
                        let svc_name = svc.name.clone();
                        let svc_ports = extract_ports_from_service(svc);
                        let pf_entity = ctx_entity.clone();
                        let port_forward_action = move |window: &mut Window, cx: &mut App| {
                            let ns = svc_ns.clone();
                            let name = svc_name.clone();
                            let ports = svc_ports.clone();
                            pf_entity.update(cx, |shell, cx| {
                                shell.open_port_forward_target_modal(
                                    &ns, "Service", &name, ports, window, cx,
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
                            "Service",
                            Some(svc.namespace.clone()),
                            svc.name.clone(),
                        );
                        let entries = views::services::build_service_context_menu_entries(
                            svc,
                            copy_name,
                            filter_ns,
                            refresh_cb,
                            view_details,
                            view_yaml,
                            edit_resource,
                            clone_resource,
                            port_forward_action,
                            delete_action,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.services.table.selected_row_key =
                                Some(row_key.to_string());
                            shell.open_context_menu(anchor, entries, window, cx);
                        });
                    };

                let type_filter_entity = cx.entity().clone();
                let on_type_filter = move |filter: crate::state::ServiceTypeFilter,
                                           _window: &mut Window,
                                           cx: &mut App| {
                    type_filter_entity.update(cx, |shell, cx| {
                        shell.resources.services.type_filter = filter;
                        cx.notify();
                    });
                };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        if let ClusterConnectionState::Connected { cluster_id, .. } =
                            &shell.state.connection_state
                        {
                            let cmd =
                                shell.resources.services.begin_refresh().unwrap_or_else(|| {
                                    shell.resources.services.begin_load_for_cluster(cluster_id)
                                });
                            shell.dispatch_command(cmd);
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
                            shell.resources.services.table.selected_row_key =
                                Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::Service {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                views::services::render_services_view(
                    &self.resources.services,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::Services).tab_id(),
                        WorkspaceView::Services,
                        gpui::Anchor::TopLeft,
                        theme,
                        cx,
                    )),
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_type_filter,
                    on_refresh,
                    self.namespaced_add_callback(WorkspaceView::Services, "Service", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::Services,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::Ingresses => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell.resources.ingresses.table.toggle_sort(col_id.as_ref());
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
                        shell.resources.ingresses.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::Ingress {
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
                          ing: &orbit_core::kubernetes::models::IngressInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = ing.name.clone();
                        let namespace = ing.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::Ingress {
                            name: ing.name.clone(),
                            namespace: ing.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(WorkspaceView::Ingresses, &namespace, cx);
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
                        let delete_action = {
                            let e = ctx_entity.clone();
                            let ns = ing.namespace.clone();
                            let name = ing.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "Ingress",
                                        Some(&ns),
                                        &name,
                                        window,
                                        cx,
                                    );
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
                        let clone_resource = make_clone_callback(
                            ctx_entity.clone(),
                            "Ingress",
                            Some(ing.namespace.clone()),
                            ing.name.clone(),
                        );
                        let entries = views::ingresses::build_ingress_context_menu_entries(
                            ing,
                            copy_name,
                            filter_ns,
                            refresh_cb,
                            view_details,
                            view_yaml,
                            edit_resource,
                            clone_resource,
                            delete_action,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.ingresses.table.selected_row_key =
                                Some(row_key.to_string());
                            shell.open_context_menu(anchor, entries, window, cx);
                        });
                    };

                let refresh_entity = cx.entity().clone();
                let on_refresh =
                    move |_window: &mut Window, cx: &mut App| {
                        refresh_entity.update(cx, |shell, cx| {
                            if let ClusterConnectionState::Connected { cluster_id, .. } =
                                &shell.state.connection_state
                            {
                                let cmd = shell.resources.ingresses.begin_refresh().unwrap_or_else(
                                    || shell.resources.ingresses.begin_load_for_cluster(cluster_id),
                                );
                                shell.dispatch_command(cmd);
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
                            shell.resources.ingresses.table.selected_row_key =
                                Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::Ingress {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                views::ingresses::render_ingresses_view(
                    &self.resources.ingresses,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::Ingresses).tab_id(),
                        WorkspaceView::Ingresses,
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
                    self.namespaced_add_callback(WorkspaceView::Ingresses, "Ingress", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::Ingresses,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            _ => div().into_any_element(),
        }
    }
}
