use std::rc::Rc;

use gpui::component::input::InputState;
use gpui::{AnyElement, App, ClickEvent, Context, Entity, MouseDownEvent, SharedString, Window, div, prelude::*};

use crate::components::{ResourceDrawerTabId, ResourceDrawerTarget};
use crate::navigation::WorkspaceView;
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

impl OrbitShell {
    fn open_rbac_context_menu(
        &mut self,
        target: ResourceDrawerTarget,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = target.kind().to_string();
        let name = target.name().to_string();
        let namespace = target.namespace().map(str::to_string);
        let copy_name = name.clone();
        let on_copy_name: views::ActionCallback = Rc::new(move |_w, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_name.clone()));
        });

        let on_filter_namespace = namespace.clone().map(|ns| {
            let filter_entity = cx.entity().clone();
            let cb: views::ActionCallback = Rc::new(move |_w, cx| {
                filter_entity.update(cx, |shell, cx| {
                    let active_view = shell.sidebar.active_view;
                    shell
                        .resources
                        .namespaces
                        .toggle_namespace_for_view(active_view, &ns);
                    cx.notify();
                });
            });
            cb
        });

        let refresh_entity = cx.entity().clone();
        let on_refresh: views::ActionCallback = Rc::new(move |_w, cx| {
            refresh_entity.update(cx, |shell, cx| {
                shell.refresh_workspace(cx);
            });
        });

        let details_entity = cx.entity().clone();
        let details_target = target.clone();
        let on_view_details: views::ActionCallback = Rc::new(move |_w, cx| {
            details_entity.update(cx, |shell, cx| {
                shell.open_resource_drawer(
                    details_target.clone(),
                    ResourceDrawerTabId::Overview,
                    cx,
                );
            });
        });

        let yaml_entity = cx.entity().clone();
        let yaml_target = target.clone();
        let on_view_yaml: views::ActionCallback = Rc::new(move |_w, cx| {
            yaml_entity.update(cx, |shell, cx| {
                shell.open_resource_drawer(yaml_target.clone(), ResourceDrawerTabId::Yaml, cx);
            });
        });

        let edit_entity = cx.entity().clone();
        let edit_kind = kind.clone();
        let edit_name = name.clone();
        let edit_ns = namespace.clone();
        let on_edit: views::ActionCallback = Rc::new(move |_window, cx| {
            edit_entity.update(cx, |shell, cx| {
                shell.open_edit_tab(&edit_kind, edit_ns.as_deref(), &edit_name, cx);
            });
        });

        let clone_entity = cx.entity().clone();
        let clone_kind = kind.clone();
        let clone_name = name.clone();
        let clone_ns = namespace.clone();
        let on_clone: views::ActionCallback = Rc::new(move |_window, cx| {
            clone_entity.update(cx, |shell, cx| {
                shell.open_clone_tab(&clone_kind, clone_ns.as_deref(), &clone_name, cx);
            });
        });

        let delete_entity = cx.entity().clone();
        let delete_kind = kind;
        let delete_name = name.clone();
        let delete_ns = namespace.clone();
        let on_delete: views::ActionCallback = Rc::new(move |window, cx| {
            delete_entity.update(cx, |shell, cx| {
                shell.open_delete_confirm_modal(
                    &delete_kind,
                    delete_ns.as_deref(),
                    &delete_name,
                    window,
                    cx,
                );
            });
        });

        let entries = views::rbac::build_rbac_context_menu_entries(
            namespace.as_deref(),
            on_copy_name,
            on_filter_namespace,
            on_refresh,
            on_view_details,
            on_view_yaml,
            on_edit,
            on_clone,
            on_delete,
        );
        self.open_context_menu(event.position, entries, window, cx);
    }

    pub(super) fn render_rbac_workspace(
        &mut self,
        view: WorkspaceView,
        panel_search_input: Option<Entity<InputState>>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match view {
            WorkspaceView::ServiceAccounts => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .service_accounts
                            .table
                            .toggle_sort(col_id.as_ref());
                        cx.notify();
                    });
                };

                let row_entity = cx.entity().clone();
                let on_row_click = move |_idx: usize,
                                         row_key: SharedString,
                                         _event: &ClickEvent,
                                         _window: &mut Window,
                                         cx: &mut App| {
                    row_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .service_accounts
                            .table
                            .selected_row_key = Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            shell.open_resource_drawer(
                                ResourceDrawerTarget::ServiceAccount {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                },
                                ResourceDrawerTabId::Overview,
                                cx,
                            );
                        } else {
                            cx.notify();
                        }
                    });
                };

                let yaml_entity = cx.entity().clone();
                let on_row_quick_yaml = move |_idx: usize,
                                              row_key: SharedString,
                                              _event: &ClickEvent,
                                              _window: &mut Window,
                                              cx: &mut App| {
                    yaml_entity.update(cx, |shell, cx| {
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            shell.open_resource_drawer(
                                ResourceDrawerTarget::ServiceAccount {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                },
                                ResourceDrawerTabId::Yaml,
                                cx,
                            );
                        }
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu = move |row_key: SharedString,
                                                sa: &orbit_core::kubernetes::models::ServiceAccountInfo,
                                                event: &MouseDownEvent,
                                                window: &mut Window,
                                                cx: &mut App| {
                    let name = sa.name.clone();
                    let ns = sa.namespace.clone();
                    ctx_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .service_accounts
                            .table
                            .selected_row_key = Some(row_key.to_string());
                        shell.open_rbac_context_menu(
                            ResourceDrawerTarget::ServiceAccount { name, namespace: ns },
                            event,
                            window,
                            cx,
                        );
                    });
                };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        if let Some(cmd) = shell.resources.list_views.service_accounts.begin_refresh()
                        {
                            shell.dispatch_command(cmd);
                        }
                        cx.notify();
                    });
                };

                views::rbac::render_service_accounts_view(
                    &self.resources.list_views.service_accounts,
                    &self.resources.namespaces,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.namespaced_add_callback(WorkspaceView::ServiceAccounts, "ServiceAccount", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::ServiceAccounts,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::Roles => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .roles
                            .table
                            .toggle_sort(col_id.as_ref());
                        cx.notify();
                    });
                };

                let row_entity = cx.entity().clone();
                let on_row_click = move |_idx: usize,
                                         row_key: SharedString,
                                         _event: &ClickEvent,
                                         _window: &mut Window,
                                         cx: &mut App| {
                    row_entity.update(cx, |shell, cx| {
                        shell.resources.list_views.roles.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            shell.open_resource_drawer(
                                ResourceDrawerTarget::Role {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                },
                                ResourceDrawerTabId::Overview,
                                cx,
                            );
                        } else {
                            cx.notify();
                        }
                    });
                };

                let yaml_entity = cx.entity().clone();
                let on_row_quick_yaml = move |_idx: usize,
                                              row_key: SharedString,
                                              _event: &ClickEvent,
                                              _window: &mut Window,
                                              cx: &mut App| {
                    yaml_entity.update(cx, |shell, cx| {
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            shell.open_resource_drawer(
                                ResourceDrawerTarget::Role {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                },
                                ResourceDrawerTabId::Yaml,
                                cx,
                            );
                        }
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu = move |row_key: SharedString,
                                                role: &orbit_core::kubernetes::models::RoleInfo,
                                                event: &MouseDownEvent,
                                                window: &mut Window,
                                                cx: &mut App| {
                    let name = role.name.clone();
                    let ns = role.namespace.clone();
                    ctx_entity.update(cx, |shell, cx| {
                        shell.resources.list_views.roles.table.selected_row_key =
                            Some(row_key.to_string());
                        shell.open_rbac_context_menu(
                            ResourceDrawerTarget::Role { name, namespace: ns },
                            event,
                            window,
                            cx,
                        );
                    });
                };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        if let Some(cmd) = shell.resources.list_views.roles.begin_refresh() {
                            shell.dispatch_command(cmd);
                        }
                        cx.notify();
                    });
                };

                views::rbac::render_roles_view(
                    &self.resources.list_views.roles,
                    &self.resources.namespaces,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.namespaced_add_callback(WorkspaceView::Roles, "Role", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::Roles,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::RoleBindings => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .role_bindings
                            .table
                            .toggle_sort(col_id.as_ref());
                        cx.notify();
                    });
                };

                let row_entity = cx.entity().clone();
                let on_row_click = move |_idx: usize,
                                         row_key: SharedString,
                                         _event: &ClickEvent,
                                         _window: &mut Window,
                                         cx: &mut App| {
                    row_entity.update(cx, |shell, cx| {
                        shell.resources.list_views.role_bindings.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            shell.open_resource_drawer(
                                ResourceDrawerTarget::RoleBinding {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                },
                                ResourceDrawerTabId::Overview,
                                cx,
                            );
                        } else {
                            cx.notify();
                        }
                    });
                };

                let yaml_entity = cx.entity().clone();
                let on_row_quick_yaml = move |_idx: usize,
                                              row_key: SharedString,
                                              _event: &ClickEvent,
                                              _window: &mut Window,
                                              cx: &mut App| {
                    yaml_entity.update(cx, |shell, cx| {
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            shell.open_resource_drawer(
                                ResourceDrawerTarget::RoleBinding {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                },
                                ResourceDrawerTabId::Yaml,
                                cx,
                            );
                        }
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu = move |row_key: SharedString,
                                                rb: &orbit_core::kubernetes::models::RoleBindingInfo,
                                                event: &MouseDownEvent,
                                                window: &mut Window,
                                                cx: &mut App| {
                    let name = rb.name.clone();
                    let ns = rb.namespace.clone();
                    ctx_entity.update(cx, |shell, cx| {
                        shell.resources.list_views.role_bindings.table.selected_row_key =
                            Some(row_key.to_string());
                        shell.open_rbac_context_menu(
                            ResourceDrawerTarget::RoleBinding { name, namespace: ns },
                            event,
                            window,
                            cx,
                        );
                    });
                };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        if let Some(cmd) = shell.resources.list_views.role_bindings.begin_refresh() {
                            shell.dispatch_command(cmd);
                        }
                        cx.notify();
                    });
                };

                views::rbac::render_role_bindings_view(
                    &self.resources.list_views.role_bindings,
                    &self.resources.namespaces,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.namespaced_add_callback(WorkspaceView::RoleBindings, "RoleBinding", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::RoleBindings,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::ClusterRoles => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .cluster_roles
                            .table
                            .toggle_sort(col_id.as_ref());
                        cx.notify();
                    });
                };

                let row_entity = cx.entity().clone();
                let on_row_click = move |_idx: usize,
                                         row_key: SharedString,
                                         _event: &ClickEvent,
                                         _window: &mut Window,
                                         cx: &mut App| {
                    row_entity.update(cx, |shell, cx| {
                        shell.resources.list_views.cluster_roles.table.selected_row_key =
                            Some(row_key.to_string());
                        shell.open_resource_drawer(
                            ResourceDrawerTarget::ClusterRole {
                                name: row_key.to_string(),
                            },
                            ResourceDrawerTabId::Overview,
                            cx,
                        );
                    });
                };

                let yaml_entity = cx.entity().clone();
                let on_row_quick_yaml = move |_idx: usize,
                                              row_key: SharedString,
                                              _event: &ClickEvent,
                                              _window: &mut Window,
                                              cx: &mut App| {
                    yaml_entity.update(cx, |shell, cx| {
                        shell.open_resource_drawer(
                            ResourceDrawerTarget::ClusterRole {
                                name: row_key.to_string(),
                            },
                            ResourceDrawerTabId::Yaml,
                            cx,
                        );
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu = move |row_key: SharedString,
                                                cr: &orbit_core::kubernetes::models::ClusterRoleInfo,
                                                event: &MouseDownEvent,
                                                window: &mut Window,
                                                cx: &mut App| {
                    let name = cr.name.clone();
                    ctx_entity.update(cx, |shell, cx| {
                        shell.resources.list_views.cluster_roles.table.selected_row_key =
                            Some(row_key.to_string());
                        shell.open_rbac_context_menu(
                            ResourceDrawerTarget::ClusterRole { name },
                            event,
                            window,
                            cx,
                        );
                    });
                };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        if let Some(cmd) = shell.resources.list_views.cluster_roles.begin_refresh() {
                            shell.dispatch_command(cmd);
                        }
                        cx.notify();
                    });
                };

                views::rbac::render_cluster_roles_view(
                    &self.resources.list_views.cluster_roles,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.cluster_add_callback("ClusterRole", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::ClusterRoles,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::ClusterRoleBindings => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .cluster_role_bindings
                            .table
                            .toggle_sort(col_id.as_ref());
                        cx.notify();
                    });
                };

                let row_entity = cx.entity().clone();
                let on_row_click = move |_idx: usize,
                                         row_key: SharedString,
                                         _event: &ClickEvent,
                                         _window: &mut Window,
                                         cx: &mut App| {
                    row_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .cluster_role_bindings
                            .table
                            .selected_row_key = Some(row_key.to_string());
                        shell.open_resource_drawer(
                            ResourceDrawerTarget::ClusterRoleBinding {
                                name: row_key.to_string(),
                            },
                            ResourceDrawerTabId::Overview,
                            cx,
                        );
                    });
                };

                let yaml_entity = cx.entity().clone();
                let on_row_quick_yaml = move |_idx: usize,
                                              row_key: SharedString,
                                              _event: &ClickEvent,
                                              _window: &mut Window,
                                              cx: &mut App| {
                    yaml_entity.update(cx, |shell, cx| {
                        shell.open_resource_drawer(
                            ResourceDrawerTarget::ClusterRoleBinding {
                                name: row_key.to_string(),
                            },
                            ResourceDrawerTabId::Yaml,
                            cx,
                        );
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu = move |row_key: SharedString,
                                                crb: &orbit_core::kubernetes::models::ClusterRoleBindingInfo,
                                                event: &MouseDownEvent,
                                                window: &mut Window,
                                                cx: &mut App| {
                    let name = crb.name.clone();
                    ctx_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .cluster_role_bindings
                            .table
                            .selected_row_key = Some(row_key.to_string());
                        shell.open_rbac_context_menu(
                            ResourceDrawerTarget::ClusterRoleBinding { name },
                            event,
                            window,
                            cx,
                        );
                    });
                };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        if let Some(cmd) =
                            shell.resources.list_views.cluster_role_bindings.begin_refresh()
                        {
                            shell.dispatch_command(cmd);
                        }
                        cx.notify();
                    });
                };

                views::rbac::render_cluster_role_bindings_view(
                    &self.resources.list_views.cluster_role_bindings,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.cluster_add_callback("ClusterRoleBinding", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::ClusterRoleBindings,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            _ => div().into_any_element(),
        }
    }
}
