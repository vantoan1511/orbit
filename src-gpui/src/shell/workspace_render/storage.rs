use gpui::component::input::InputState;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, MouseDownEvent, SharedString, Window, div,
    prelude::*,
};

use crate::components::{ResourceDrawerTabId, ResourceDrawerTarget};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

use super::make_clone_callback;

impl OrbitShell {
    pub(super) fn render_storage_workspace(
        &mut self,
        view: WorkspaceView,
        panel_search_input: Option<Entity<InputState>>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match view {
            WorkspaceView::PersistentVolumes => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .persistent_volumes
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
                        shell.resources.persistent_volumes.table.selected_row_key =
                            Some(row_key.to_string());
                        let target = ResourceDrawerTarget::PersistentVolume {
                            name: row_key.to_string(),
                        };
                        shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
                    });
                };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          pv: &orbit_core::kubernetes::models::PersistentVolumeInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = pv.name.clone();
                        let drawer_target = ResourceDrawerTarget::PersistentVolume {
                            name: pv.name.clone(),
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
                            let name = pv.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "PersistentVolume",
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
                            "PersistentVolume",
                            None,
                            pv.name.clone(),
                        );
                        let entries =
                            views::persistent_volumes::build_persistent_volume_context_menu_entries(
                                pv,
                                copy_name,
                                refresh_cb,
                                view_details,
                                view_yaml,
                                edit_resource,
                                clone_resource,
                                delete_action,
                            );
                        ctx_entity.update(cx, |shell, cx| {
                            shell.resources.persistent_volumes.table.selected_row_key =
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
                            shell.resources.persistent_volumes.table.selected_row_key =
                                Some(row_key.to_string());
                            let target = ResourceDrawerTarget::PersistentVolume {
                                name: row_key.to_string(),
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                        });
                    };

                views::persistent_volumes::render_persistent_volumes_view(
                    &self.resources.persistent_volumes,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.cluster_add_callback("PersistentVolume", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::PersistentVolumes,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::PersistentVolumeClaims => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .persistent_volume_claims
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
                        shell
                            .resources
                            .persistent_volume_claims
                            .table
                            .selected_row_key = Some(row_key.to_string());
                        if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                            let target = ResourceDrawerTarget::PersistentVolumeClaim {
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
                          pvc: &orbit_core::kubernetes::models::PersistentVolumeClaimInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = pvc.name.clone();
                        let namespace = pvc.namespace.clone();
                        let drawer_target = ResourceDrawerTarget::PersistentVolumeClaim {
                            name: pvc.name.clone(),
                            namespace: pvc.namespace.clone(),
                        };
                        let anchor = event.position;
                        let copy_name = move |_w: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(name.clone()));
                        };
                        let filter_entity = ctx_entity.clone();
                        let filter_ns = move |_w: &mut Window, cx: &mut App| {
                            filter_entity.update(cx, |shell, cx| {
                                shell.filter_by_namespace_for_view(
                                    WorkspaceView::PersistentVolumeClaims,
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
                            let ns = pvc.namespace.clone();
                            let name = pvc.name.clone();
                            move |window: &mut Window, cx: &mut App| {
                                e.update(cx, |shell, cx| {
                                    shell.open_delete_confirm_modal(
                                        "PersistentVolumeClaim",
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
                            "PersistentVolumeClaim",
                            Some(pvc.namespace.clone()),
                            pvc.name.clone(),
                        );
                        let entries = views::persistent_volume_claims::build_persistent_volume_claim_context_menu_entries(
                            pvc,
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
                            shell
                                .resources
                                .persistent_volume_claims
                                .table
                                .selected_row_key = Some(row_key.to_string());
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
                            shell
                                .resources
                                .persistent_volume_claims
                                .table
                                .selected_row_key = Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                let target = ResourceDrawerTarget::PersistentVolumeClaim {
                                    name: name.to_string(),
                                    namespace: ns.to_string(),
                                };
                                shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                            } else {
                                cx.notify();
                            }
                        });
                    };

                views::persistent_volume_claims::render_persistent_volume_claims_view(
                    &self.resources.persistent_volume_claims,
                    &self.resources.namespaces,
                    Some(self.render_namespace_trigger_control_for(
                        &WorkspaceTab::View(WorkspaceView::PersistentVolumeClaims).tab_id(),
                        WorkspaceView::PersistentVolumeClaims,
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
                        WorkspaceView::PersistentVolumeClaims,
                        "PersistentVolumeClaim",
                        cx,
                    ),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::PersistentVolumeClaims,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            WorkspaceView::StorageClasses => {
                let sort_entity = cx.entity().clone();
                let on_sort = move |col_id: SharedString,
                                    _event: &gpui::ClickEvent,
                                    _window: &mut Window,
                                    cx: &mut App| {
                    sort_entity.update(cx, |shell, cx| {
                        shell
                            .resources
                            .list_views
                            .storage_classes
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
                        shell
                            .resources
                            .list_views
                            .storage_classes
                            .table
                            .selected_row_key = Some(row_key.to_string());
                        let target = ResourceDrawerTarget::StorageClass {
                            name: row_key.to_string(),
                        };
                        shell.open_resource_drawer(target, ResourceDrawerTabId::Overview, cx);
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
                            shell
                                .resources
                                .list_views
                                .storage_classes
                                .table
                                .selected_row_key = Some(row_key.to_string());
                            let target = ResourceDrawerTarget::StorageClass {
                                name: row_key.to_string(),
                            };
                            shell.open_resource_drawer(target, ResourceDrawerTabId::Yaml, cx);
                        });
                    };

                let ctx_entity = cx.entity().clone();
                let on_row_context_menu =
                    move |row_key: SharedString,
                          sc: &orbit_core::kubernetes::models::StorageClassInfo,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut App| {
                        let name = sc.name.clone();
                        let drawer_target = ResourceDrawerTarget::StorageClass {
                            name: sc.name.clone(),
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
                            "StorageClass",
                            None,
                            sc.name.clone(),
                        );
                        let entries =
                            views::storage_classes::build_storage_class_context_menu_entries(
                                copy_name,
                                refresh_cb,
                                view_details,
                                view_yaml,
                                edit_resource,
                                clone_resource,
                            );
                        ctx_entity.update(cx, |shell, cx| {
                            shell
                                .resources
                                .list_views
                                .storage_classes
                                .table
                                .selected_row_key = Some(row_key.to_string());
                            shell.open_context_menu(anchor, entries, window, cx);
                        });
                    };

                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };

                views::storage_classes::render_storage_classes_view(
                    &self.resources.list_views.storage_classes,
                    theme,
                    on_sort,
                    on_row_click,
                    on_row_quick_yaml,
                    on_row_context_menu,
                    on_refresh,
                    self.cluster_add_callback("StorageClass", cx),
                    Some(self.table_enhancement_callbacks(
                        WorkspaceView::StorageClasses,
                        panel_search_input,
                        cx,
                    )),
                )
            }
            _ => div().into_any_element(),
        }
    }
}
