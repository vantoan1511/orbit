use gpui::component::input::InputState;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, FontWeight, MouseDownEvent, SharedString,
    Window, div, prelude::*, px,
};

use crate::components::{ResourceDrawerTabId, ResourceDrawerTarget};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::state::EventTypeFilter;
use crate::theme::{OrbitTheme, apply_text_step};
use crate::{OrbitShell, views};

use super::make_clone_callback;

impl OrbitShell {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_cluster_workspace(
        &mut self,
        view: WorkspaceView,
        panel_search_input: Option<Entity<InputState>>,
        cluster_id: &str,
        display_name: &str,
        k8s_version: Option<&str>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let version_label = k8s_version.unwrap_or("Connected").to_string();
        match view {
            WorkspaceView::Events => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell.resources.events.table.toggle_sort(col_id.as_ref());
                        let cfg = shell.resources.events.table.to_persisted_config();
                        shell.persist_table_config("events", cfg);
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
                        shell.resources.events.table.selected_row_key = Some(row_key.to_string());
                        if let Some(ev) = shell.resources.events.events.iter().find(|e| {
                            if !e.uid.is_empty() {
                                e.uid == row_key.as_ref()
                            } else {
                                format!("{}/{}/{}", e.namespace, e.reason, e.object_name)
                                    == row_key.as_ref()
                            }
                        }) {
                            let target = ResourceDrawerTarget::Event {
                                uid: ev.uid.clone(),
                                name: ev.name.clone(),
                                reason: ev.reason.clone(),
                                namespace: ev.namespace.clone(),
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
                        } else {
                            cx.notify();
                        }
                    });
                };

                let filter_entity = cx.entity().clone();
                let on_type_filter =
                    move |filter: EventTypeFilter, _window: &mut Window, cx: &mut App| {
                        filter_entity.update(cx, |shell, cx| {
                            shell.resources.events.set_type_filter(filter);
                            cx.notify();
                        });
                    };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          ev: &orbit_core::kubernetes::models::EventInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let object_name = ev.object_name.clone();
                        let message = ev.message.clone();
                        let namespace = ev.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::Event {
                            uid: ev.uid.clone(),
                            name: ev.name.clone(),
                            reason: ev.reason.clone(),
                            namespace: ev.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_obj = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(object_name.clone()));
                        };
                        let copy_msg = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(message.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(
                                    WorkspaceView::Events,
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
                            let ns = ev.namespace.clone();
                            let name = ev.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "Event",
                                        Some(&ns),
                                        &name,
                                        window,
                                        cx,
                                    );
                                });
                            }
                        };
                        let entries = views::events::build_event_context_menu_entries(
                            ev,
                            copy_obj,
                            copy_msg,
                            filter_ns,
                            refresh_cb,
                            view_details,
                            view_yaml,
                            delete_action,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.events.table.selected_row_key =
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

                views::events::render_events_view(
                    &self.resources.events,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::Events).tab_id(),
                        WorkspaceView::Events,
                        gpui::Anchor::TopLeft,
                        theme,
                        cx,
                    )),
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_context_menu,
                    on_type_filter,
                    on_refresh,
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::Events,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::Namespaces => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .namespaces_view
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
                        shell.resources.namespaces_view.table.selected_row_key =
                            Some(row_key.to_string());
                        let target = ResourceDrawerTarget::Namespace {
                            name: row_key.to_string(),
                        };
                        shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          ns: &orbit_core::kubernetes::models::NamespaceInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = ns.name.clone();
                        let drawer_target = ResourceDrawerTarget::Namespace {
                            name: ns.name.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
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
                            let name = ns.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "Namespace",
                                        None,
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
                            "Namespace",
                            None,
                            ns.name.clone(),
                        );
                        let entries = views::namespaces::build_namespace_context_menu_entries(
                            ns,
                            copy_name,
                            refresh_cb,
                            view_details,
                            view_yaml,
                            edit_resource,
                            clone_resource,
                            delete_action,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.namespaces_view.table.selected_row_key =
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
                            shell.resources.namespaces_view.table.selected_row_key =
                                Some(row_key.to_string());
                            let target = ResourceDrawerTarget::Namespace {
                                name: row_key.to_string(),
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                        });
                    };

                views::namespaces::render_namespaces_view(
                    &self.resources.namespaces,
                    &self.resources.namespaces_view,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.cluster_add_callback("Namespace", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::Namespaces,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::Nodes => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell.resources.nodes.table.toggle_sort(col_id.as_ref());
                        let cfg = shell.resources.nodes.table.to_persisted_config();
                        shell.persist_table_config("nodes", cfg);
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
                        shell.resources.nodes.table.selected_row_key = Some(row_key.to_string());
                        let target = ResourceDrawerTarget::Node {
                            name: row_key.to_string(),
                        };
                        shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          node: &orbit_core::kubernetes::models::NodeInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = node.name.clone();
                        let drawer_target = ResourceDrawerTarget::Node {
                            name: node.name.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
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
                            let name = node.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell
                                        .open_delete_confirm_modal("Node", None, &name, window, cx);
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
                        let cordon_entity = ctx_entity.clone();
                        let cordon_node_name = node.name.clone();
                        let is_cordoned = node.is_cordoned;
                        let toggle_cordon = move |w: &mut Window, cx: &mut App| {
                            cordon_entity.update(cx, |shell, cx| {
                                if is_cordoned {
                                    shell.open_uncordon_confirm_modal(
                                        cordon_node_name.clone(),
                                        w,
                                        cx,
                                    );
                                } else {
                                    shell.open_cordon_confirm_modal(
                                        cordon_node_name.clone(),
                                        w,
                                        cx,
                                    );
                                }
                            });
                        };
                        let drain_entity = ctx_entity.clone();
                        let drain_node_name = node.name.clone();
                        let drain_node_status = node.status.clone();
                        let drain_pods_count = node.pods_count;
                        let drain_action = move |w: &mut Window, cx: &mut App| {
                            drain_entity.update(cx, |shell, cx| {
                                shell.open_node_drain_modal(
                                    drain_node_name.clone(),
                                    drain_node_status.clone(),
                                    drain_pods_count,
                                    w,
                                    cx,
                                );
                            });
                        };
                        let entries = views::nodes::build_node_context_menu_entries(
                            node,
                            copy_name,
                            refresh_cb,
                            view_details,
                            view_yaml,
                            edit_resource,
                            toggle_cordon,
                            drain_action,
                            delete_action,
                        );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.nodes.table.selected_row_key =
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
                            shell.resources.nodes.table.selected_row_key =
                                Some(row_key.to_string());
                            let target = ResourceDrawerTarget::Node {
                                name: row_key.to_string(),
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                        });
                    };

                views::nodes::render_nodes_view(
                    &self.resources.nodes,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::Nodes,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            _ => {
                theme
                    .style_card(div())
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_6()
                    .w_full()
                    .max_w(px(720.0))
                    .bg(theme.surface.bg_panel)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                apply_text_step(div(), theme.typography.size_base)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("{} Workspace", view.label())),
                            )
                            .child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .px_2p5()
                                    .py_1()
                                    .rounded(theme.style.radius_control)
                                    .bg(theme.semantic.success.soft)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.semantic.success.solid)
                                    .child(format!("{display_name} • {version_label}")),
                            ),
                    )
                    .child(views::render_detail_row(
                        "View ID",
                        view.id().to_string(),
                        true,
                        theme,
                    ))
                    .child(views::render_detail_row(
                        "Active Context",
                        cluster_id.to_string(),
                        true,
                        theme,
                    ))
                    .child(views::render_detail_row(
                        "Kubernetes Version",
                        version_label,
                        true,
                        theme,
                    ))
                    .into_any_element()
            }
        }
    }
}
