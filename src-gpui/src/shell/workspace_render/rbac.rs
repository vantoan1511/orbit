use std::rc::Rc;

use gpui::component::input::InputState;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, MouseDownEvent, SharedString, Window, div,
    prelude::*,
};

use crate::components::{ResourceDrawerTabId, ResourceDrawerTarget};
use crate::navigation::WorkspaceView;
use crate::shell::workspace_render::WorkspaceTab;
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

impl OrbitShell {
    fn open_rbac_context_menu(
        &mut self,
        view: WorkspaceView,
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
                    shell.filter_by_namespace_for_view(view, &ns, cx);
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
        macro_rules! render_namespaced_rbac {
            ($field:ident, $view:expr, $kind_str:literal, $item_ty:ty, $variant:ident, $render_fn:path) => {{
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell.resources.list_views.$field.table.toggle_sort(col_id.as_ref());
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
                        shell.resources.list_views.$field.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            shell.open_resource_drawer(
                                ResourceDrawerTarget::$variant {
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
                        shell.resources.list_views.$field.table.selected_row_key =
                            Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            shell.open_resource_drawer(
                                ResourceDrawerTarget::$variant {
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
                                                item: &$item_ty,
                                                event: &MouseDownEvent,
                                                window: &mut Window,
                                                cx: &mut App| {
                    let name = item.name.clone();
                    let ns = item.namespace.clone();
                    ctx_entity.update(cx, |shell, cx| {
                        shell.resources.list_views.$field.table.selected_row_key =
                            Some(row_key.to_string());
                        shell.open_rbac_context_menu(
                            $view,
                            ResourceDrawerTarget::$variant { name, namespace: ns },
                            event,
                            window,
                            cx,
                        );
                    });
                };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        if let Some(cmd) = shell.resources.list_views.$field.begin_refresh() {
                            shell.dispatch_command(cmd);
                        } else if let Some(cluster_id) = shell.state.active_cluster_id.clone() {
                            let cmd = shell
                                .resources
                                .list_views
                                .$field
                                .begin_load_for_cluster(&cluster_id);
                            shell.dispatch_command(cmd);
                        }
                        cx.notify();
                    });
                };

                let namespace_control = Some(self.render_namespace_trigger_control_for(
                    &WorkspaceTab::View($view).tab_id(),
                    $view,
                    gpui::Anchor::TopLeft,
                    theme,
                    cx,
                ));

                $render_fn(
                    &self.resources.list_views.$field,
                    &self.resources.namespaces,
                    namespace_control,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.namespaced_add_callback($view, $kind_str, cx),
                    Some(self.table_enhancement_callbacks($view, panel_search_input, cx)),
                )
            }};
        }

        macro_rules! render_cluster_rbac {
            ($field:ident, $view:expr, $kind_str:literal, $item_ty:ty, $variant:ident, $render_fn:path) => {{
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell.resources.list_views.$field.table.toggle_sort(col_id.as_ref());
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
                        shell.resources.list_views.$field.table.selected_row_key =
                            Some(row_key.to_string());
                        shell.open_resource_drawer(
                            ResourceDrawerTarget::$variant {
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
                        shell.resources.list_views.$field.table.selected_row_key =
                            Some(row_key.to_string());
                        shell.open_resource_drawer(
                            ResourceDrawerTarget::$variant {
                                name: row_key.to_string(),
                            },
                            ResourceDrawerTabId::Yaml,
                            cx,
                        );
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu = move |row_key: SharedString,
                                                item: &$item_ty,
                                                event: &MouseDownEvent,
                                                window: &mut Window,
                                                cx: &mut App| {
                    let name = item.name.clone();
                    ctx_entity.update(cx, |shell, cx| {
                        shell.resources.list_views.$field.table.selected_row_key =
                            Some(row_key.to_string());
                        shell.open_rbac_context_menu(
                            $view,
                            ResourceDrawerTarget::$variant { name },
                            event,
                            window,
                            cx,
                        );
                    });
                };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        if let Some(cmd) = shell.resources.list_views.$field.begin_refresh() {
                            shell.dispatch_command(cmd);
                        } else if let Some(cluster_id) = shell.state.active_cluster_id.clone() {
                            let cmd = shell
                                .resources
                                .list_views
                                .$field
                                .begin_load_for_cluster(&cluster_id);
                            shell.dispatch_command(cmd);
                        }
                        cx.notify();
                    });
                };

                $render_fn(
                    &self.resources.list_views.$field,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.cluster_add_callback($kind_str, cx),
                    Some(self.table_enhancement_callbacks($view, panel_search_input, cx)),
                )
            }};
        }

        match view {
            WorkspaceView::ServiceAccounts => render_namespaced_rbac!(
                service_accounts,
                WorkspaceView::ServiceAccounts,
                "ServiceAccount",
                orbit_core::kubernetes::models::ServiceAccountInfo,
                ServiceAccount,
                views::rbac::render_service_accounts_view
            ),
            WorkspaceView::Roles => render_namespaced_rbac!(
                roles,
                WorkspaceView::Roles,
                "Role",
                orbit_core::kubernetes::models::RoleInfo,
                Role,
                views::rbac::render_roles_view
            ),
            WorkspaceView::RoleBindings => render_namespaced_rbac!(
                role_bindings,
                WorkspaceView::RoleBindings,
                "RoleBinding",
                orbit_core::kubernetes::models::RoleBindingInfo,
                RoleBinding,
                views::rbac::render_role_bindings_view
            ),
            WorkspaceView::ClusterRoles => render_cluster_rbac!(
                cluster_roles,
                WorkspaceView::ClusterRoles,
                "ClusterRole",
                orbit_core::kubernetes::models::ClusterRoleInfo,
                ClusterRole,
                views::rbac::render_cluster_roles_view
            ),
            WorkspaceView::ClusterRoleBindings => render_cluster_rbac!(
                cluster_role_bindings,
                WorkspaceView::ClusterRoleBindings,
                "ClusterRoleBinding",
                orbit_core::kubernetes::models::ClusterRoleBindingInfo,
                ClusterRoleBinding,
                views::rbac::render_cluster_role_bindings_view
            ),
            _ => div().into_any_element(),
        }
    }
}
