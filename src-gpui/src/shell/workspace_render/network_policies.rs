use gpui::component::input::InputState;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, MouseDownEvent, SharedString, Window, div,
    prelude::*,
};

use crate::components::{ResourceDrawerTabId, ResourceDrawerTarget};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::state::{ClusterConnectionState, PortForwardKindFilter};
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

use super::make_clone_callback;

impl OrbitShell {
    pub(super) fn render_network_policies_workspace(
        &mut self,
        view: WorkspaceView,
        panel_search_input: Option<Entity<InputState>>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match view {
            WorkspaceView::PortForward => {
                let sort_entity = cx.entity().clone();
                let on_sort = std::rc::Rc::new(
                    move |col_id: SharedString,
                          _event: &gpui::ClickEvent,
                          _window: &mut Window,
                          cx: &mut App| {
                        sort_entity.update(cx, |shell, cx| {
                            shell
                                .resources
                                .port_forwards
                                .table
                                .toggle_sort(col_id.as_ref());
                            cx.notify();
                        });
                    },
                );

                let row_entity = cx.entity().clone();
                let on_row_click = std::rc::Rc::new(
                    move |_row_idx: usize,
                          row_key: SharedString,
                          _event: &gpui::ClickEvent,
                          _window: &mut Window,
                          cx: &mut App| {
                        row_entity.update(cx, |shell, cx| {
                            shell.resources.port_forwards.table.selected_row_key =
                                Some(row_key.to_string());
                            shell.resources.port_forwards.search_focused = false;
                            cx.notify();
                        });
                    },
                );

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu = std::rc::Rc::new(
                    move |row_key: SharedString,
                          pf: &orbit_core::kubernetes::port_forward::PersistedPortForward,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let local_port = pf.local_port;
                        let pf_id = pf.id.clone();
                        let anchor = event.position;

                        let open_entity = ctx_entity.clone();
                        let on_open_browser = move |_w: &mut Window, cx: &mut App| {
                            open_entity.update(cx, |shell, cx| {
                                shell.open_port_forward_in_browser(local_port, cx);
                            });
                        };
                        let copy_entity = ctx_entity.clone();
                        let on_copy_url = move |_w: &mut Window, cx: &mut App| {
                            copy_entity.update(cx, |shell, cx| {
                                shell.copy_port_forward_url(local_port, cx);
                            });
                        };
                        let stop_entity = ctx_entity.clone();
                        let on_stop = move |_w: &mut Window, cx: &mut App| {
                            let id = pf_id.clone();
                            stop_entity.update(cx, |shell, cx| {
                                shell.stop_port_forward(id, cx);
                            });
                        };

                        let entries = views::port_forward::build_port_forward_context_menu_entries(
                            pf,
                            on_open_browser,
                            on_copy_url,
                            on_stop,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.port_forwards.table.selected_row_key =
                                Some(row_key.to_string());
                            shell.open_context_menu(anchor, entries, window, cx);
                        });
                    },
                );

                let select_entity = cx.entity().clone();
                let on_toggle_select =
                    std::rc::Rc::new(move |id: String, _window: &mut Window, cx: &mut App| {
                        select_entity.update(cx, |shell, cx| {
                            shell.resources.port_forwards.toggle_select(&id);
                            cx.notify();
                        });
                    });

                let select_all_entity = cx.entity().clone();
                let on_toggle_select_all = std::rc::Rc::new(
                    move |ids: Vec<String>, _window: &mut Window, cx: &mut App| {
                        select_all_entity.update(cx, |shell, cx| {
                            shell
                                .resources
                                .port_forwards
                                .toggle_select_all_visible(&ids);
                            cx.notify();
                        });
                    },
                );

                let kind_entity = cx.entity().clone();
                let on_kind_filter = std::rc::Rc::new(
                    move |filter: PortForwardKindFilter, _window: &mut Window, cx: &mut App| {
                        kind_entity.update(cx, |shell, cx| {
                            shell.resources.port_forwards.set_kind_filter(filter);
                            cx.notify();
                        });
                    },
                );

                let pf_search_input = panel_search_input
                    .unwrap_or_else(|| self.port_forward_search_input.clone());
                let focus_entity = cx.entity().clone();
                let focus_input = pf_search_input.clone();
                let on_focus_search =
                    std::rc::Rc::new(move |focused: bool, window: &mut Window, cx: &mut App| {
                        let focus_input = focus_input.clone();
                        focus_entity.update(cx, |shell, cx| {
                            shell.resources.port_forwards.search_focused = focused;
                            if focused {
                                crate::components::focus_text_input(&focus_input, window, cx);
                            } else {
                                shell.focus_handle.focus(window, cx);
                            }
                            cx.notify();
                        });
                    });

                let clear_entity = cx.entity().clone();
                let clear_input = pf_search_input.clone();
                let on_clear_search = std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                    let clear_input = clear_input.clone();
                    clear_entity.update(cx, |shell, cx| {
                        shell.resources.port_forwards.search_query.clear();
                        crate::components::clear_text_input(&clear_input, window, cx);
                        cx.notify();
                    });
                });

                let create_entity = cx.entity().clone();
                let on_open_create_modal =
                    std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                        create_entity.update(cx, |shell, cx| {
                            shell.open_port_forward_create_modal(window, cx);
                        });
                    });

                let browser_entity = cx.entity().clone();
                let on_open_browser =
                    std::rc::Rc::new(move |port: u16, _window: &mut Window, cx: &mut App| {
                        browser_entity.update(cx, |shell, cx| {
                            shell.open_port_forward_in_browser(port, cx);
                        });
                    });

                let copy_entity = cx.entity().clone();
                let on_copied_url = std::rc::Rc::new(
                    move |url: SharedString, _window: &mut Window, cx: &mut App| {
                        copy_entity.update(cx, |shell, cx| {
                            shell.notify_copied(
                                "Copied URL",
                                format!("Copied {url} to clipboard"),
                                cx,
                            );
                        });
                    },
                );

                let stop_entity = cx.entity().clone();
                let on_stop_tunnel =
                    std::rc::Rc::new(move |id: String, _window: &mut Window, cx: &mut App| {
                        stop_entity.update(cx, |shell, cx| {
                            shell.stop_port_forward(id, cx);
                        });
                    });

                let stop_sel_entity = cx.entity().clone();
                let on_stop_selected =
                    std::rc::Rc::new(move |_window: &mut Window, cx: &mut App| {
                        stop_sel_entity.update(cx, |shell, cx| {
                            shell.stop_selected_port_forwards(cx);
                        });
                    });

                let stop_all_entity = cx.entity().clone();
                let on_stop_all = std::rc::Rc::new(move |_window: &mut Window, cx: &mut App| {
                    stop_all_entity.update(cx, |shell, cx| {
                        shell.request_stop_all_port_forwards(cx);
                    });
                });

                let refresh_entity = cx.entity().clone();
                let on_refresh = std::rc::Rc::new(move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        if let ClusterConnectionState::Connected { cluster_id, .. } =
                            &shell.state.connection_state
                        {
                            let cmd = shell
                                .resources
                                .port_forwards
                                .begin_refresh()
                                .unwrap_or_else(|| {
                                    shell
                                        .resources
                                        .port_forwards
                                        .begin_load_for_cluster(cluster_id)
                                });
                            shell.dispatch_command(cmd);
                            cx.notify();
                        }
                    });
                });

                views::port_forward::render_port_forward_view(
                    &self.resources.port_forwards,
                    &self.resources.namespaces,
                    &pf_search_input,
                    theme,
                    views::port_forward::PortForwardViewCallbacks {
                        on_sort,
                        on_row_click,
                        on_row_context_menu,
                        on_toggle_select,
                        on_toggle_select_all,
                        on_kind_filter,
                        on_focus_search,
                        on_clear_search,
                        on_open_create_modal,
                        on_open_browser,
                        on_copied_url,
                        on_stop_tunnel,
                        on_stop_selected,
                        on_stop_all,
                        on_refresh,
                    },
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::PortForward,
                        Some(pf_search_input.clone()),
                        cx,
                    )),
                )
            }
            WorkspaceView::NetworkPolicies => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .network_policies
                            .table
                            .toggle_sort(col_id.as_ref());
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
                        shell.resources.network_policies.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::NetworkPolicy {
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
                          policy: &orbit_core::kubernetes::models::PolicyInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = policy.name.clone();
                        let namespace = policy.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::NetworkPolicy {
                            name: policy.name.clone(),
                            namespace: policy.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(
                                    WorkspaceView::NetworkPolicies,
                                    &namespace,
                                    cx,
                                );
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
                            let ns = policy.namespace.clone();
                            let name = policy.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "NetworkPolicy",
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
                            "NetworkPolicy",
                            Some(policy.namespace.clone()),
                            policy.name.clone(),
                        );
                        let entries =
                            views::network_policies::build_network_policy_context_menu_entries(
                                policy,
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
                            shell.resources.network_policies.table.selected_row_key =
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
                            shell.resources.network_policies.table.selected_row_key =
                                Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::NetworkPolicy {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                views::network_policies::render_network_policies_view(
                    &self.resources.network_policies,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::NetworkPolicies).tab_id(),
                        WorkspaceView::NetworkPolicies,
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
                        WorkspaceView::NetworkPolicies,
                        "NetworkPolicy",
                        cx,
                    ),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::NetworkPolicies,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            _ => div().into_any_element(),
        }
    }
}
