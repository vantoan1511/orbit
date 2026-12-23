use std::rc::Rc;

use gpui::component::input::InputState;
use gpui::{AnyElement, Context, Entity};
use orbit_core::kubernetes::crds::{CrdScope, DynamicResourceSpec};

use super::*;
use crate::components::resource_drawer::{ResourceDrawerTabId, ResourceDrawerTarget};
use crate::navigation::CustomResourceTabTarget;
use crate::state::ClusterBridgeCommand;
use crate::theme::OrbitTheme;
use crate::views::crds::{CrdsViewCallbacks, build_crd_context_menu_entries, render_crds_view};
use crate::views::custom_resources::{
    DynamicResourcesViewCallbacks, build_custom_resource_context_menu_entries,
    dynamic_resource_row_key, render_dynamic_resources_view,
};

impl OrbitShell {
    pub(super) fn render_crds_workspace(
        &self,
        panel_search_input: Option<Entity<InputState>>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entity = cx.entity().downgrade();
        let on_refresh: crate::views::ActionCallback = {
            let entity = entity.clone();
            Rc::new(move |_window, cx| {
                let _ = entity.update(cx, |this, cx| {
                    if let Some(cid) = this.active_cluster_id().map(str::to_string) {
                        let cmd = this.resources.crds.begin_load_for_cluster(&cid, true);
                        this.dispatch_command(cmd);
                        cx.notify();
                    }
                });
            })
        };
        let on_row_click: crate::views::crds::CrdRowClickCallback = {
            let entity = entity.clone();
            Rc::new(move |_idx, name, _ev, _window, cx| {
                let name = name.to_string();
                let _ = entity.update(cx, |this, cx| {
                    this.resources.crds.table.selected_row_key = Some(name.clone());
                    this.open_resource_drawer(
                        ResourceDrawerTarget::CustomResourceDefinition { name },
                        ResourceDrawerTabId::Overview,
                        cx,
                    );
                });
            })
        };
        let on_row_context_menu: crate::views::crds::CrdRowContextMenuCallback = {
            let entity = entity.clone();
            Rc::new(move |name, event, window, cx| {
                let name = name.to_string();
                let pos = event.position;
                let _ = entity.update(cx, |this, cx| {
                    this.resources.crds.table.selected_row_key = Some(name.clone());
                    let crd_opt = this.resources.crds.find_by_name(&name).cloned();
                    let copy_name = name.clone();
                    let details_name = name.clone();
                    let yaml_name = name.clone();
                    let e1 = cx.entity().downgrade();
                    let e2 = cx.entity().downgrade();
                    let e3 = cx.entity().downgrade();
                    let e4 = cx.entity().downgrade();
                    let e5 = cx.entity().downgrade();
                    let entries = build_crd_context_menu_entries(
                        move |_w, cx| {
                            let _ = e1.update(cx, |_this, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    copy_name.clone(),
                                ));
                                cx.notify();
                            });
                        },
                        move |_w, cx| {
                            if let Some(crd) = crd_opt.clone() {
                                let _ = e2.update(cx, |this, cx| {
                                    this.open_custom_resource_tab(&crd, cx);
                                });
                            }
                        },
                        move |_w, cx| {
                            let _ = e3.update(cx, |this, cx| {
                                if let Some(cid) = this.active_cluster_id().map(str::to_string) {
                                    let cmd =
                                        this.resources.crds.begin_load_for_cluster(&cid, true);
                                    this.dispatch_command(cmd);
                                    cx.notify();
                                }
                            });
                        },
                        move |_w, cx| {
                            let _ = e4.update(cx, |this, cx| {
                                this.open_resource_drawer(
                                    ResourceDrawerTarget::CustomResourceDefinition {
                                        name: details_name.clone(),
                                    },
                                    ResourceDrawerTabId::Overview,
                                    cx,
                                );
                            });
                        },
                        move |_w, cx| {
                            let _ = e5.update(cx, |this, cx| {
                                this.open_resource_drawer(
                                    ResourceDrawerTarget::CustomResourceDefinition {
                                        name: yaml_name.clone(),
                                    },
                                    ResourceDrawerTabId::Yaml,
                                    cx,
                                );
                            });
                        },
                    );
                    this.open_context_menu(pos, entries, window, cx);
                });
            })
        };
        let on_sort: crate::views::crds::CrdSortCallback = {
            let entity = entity.clone();
            Rc::new(move |col_key, _ev, _window, cx| {
                let _ = entity.update(cx, |this, cx| {
                    this.resources.crds.table.toggle_sort(&col_key);
                    cx.notify();
                });
            })
        };

        render_crds_view(
            &self.resources.crds,
            theme,
            CrdsViewCallbacks {
                on_refresh,
                on_row_click,
                on_row_context_menu,
                on_sort,
            },
            Some(self.table_enhancement_callbacks(
                WorkspaceView::CustomResourceDefinitions,
                panel_search_input,
                cx,
            )),
        )
    }

    pub(super) fn render_custom_resource_tab_content(
        &self,
        target: &CustomResourceTabTarget,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let spec: DynamicResourceSpec = target.spec.clone();
        let crd = self.resources.crds.find_by_spec(&spec);
        let namespace_control = if spec.scope == CrdScope::Namespaced {
            Some(self.render_namespace_trigger_control_for(
                &WorkspaceTab::CustomResource(target.clone()).tab_id(),
                WorkspaceView::CustomResourceDefinitions,
                gpui::Anchor::TopLeft,
                theme,
                cx,
            ))
        } else {
            None
        };

        let entity = cx.entity().downgrade();
        let on_refresh: crate::views::ActionCallback = {
            let entity = entity.clone();
            let spec = spec.clone();
            Rc::new(move |_window, cx| {
                let _ = entity.update(cx, |this, cx| {
                    if let Some(cid) = this.active_cluster_id().map(str::to_string) {
                        let cmd = this
                            .resources
                            .dynamic_resources
                            .begin_load_for_spec(&cid, spec.clone());
                        this.dispatch_command(cmd);
                        cx.notify();
                    }
                });
            })
        };
        let on_row_click: crate::views::crds::CrdRowClickCallback = {
            let entity = entity.clone();
            let spec = spec.clone();
            Rc::new(move |_idx, row_key, _ev, _window, cx| {
                let row_key = row_key.to_string();
                let _ = entity.update(cx, |this, cx| {
                    this.resources.dynamic_resources.table.selected_row_key = Some(row_key.clone());
                    if let Some(item) = this
                        .resources
                        .dynamic_resources
                        .items
                        .iter()
                        .find(|i| dynamic_resource_row_key(i) == row_key)
                        .cloned()
                    {
                        this.open_resource_drawer(
                            ResourceDrawerTarget::CustomResource {
                                spec: spec.clone(),
                                name: item.name,
                                namespace: item.namespace,
                            },
                            ResourceDrawerTabId::Overview,
                            cx,
                        );
                    }
                });
            })
        };
        let on_row_context_menu: crate::views::crds::CrdRowContextMenuCallback = {
            let entity = entity.clone();
            let spec = spec.clone();
            Rc::new(move |row_key, event, window, cx| {
                let row_key = row_key.to_string();
                let pos = event.position;
                let _ = entity.update(cx, |this, cx| {
                    this.resources.dynamic_resources.table.selected_row_key = Some(row_key.clone());
                    let Some(item) = this
                        .resources
                        .dynamic_resources
                        .items
                        .iter()
                        .find(|i| dynamic_resource_row_key(i) == row_key)
                        .cloned()
                    else {
                        return;
                    };
                    let copy_name = item.name.clone();
                    let details_item = item.clone();
                    let yaml_item = item.clone();
                    let edit_item = item.clone();
                    let delete_item = item.clone();
                    let s_ref = spec.clone();
                    let s_det = spec.clone();
                    let s_yaml = spec.clone();
                    let s_edit = spec.clone();
                    let s_del = spec.clone();
                    let e1 = cx.entity().downgrade();
                    let e2 = cx.entity().downgrade();
                    let e3 = cx.entity().downgrade();
                    let e4 = cx.entity().downgrade();
                    let e5 = cx.entity().downgrade();
                    let e6 = cx.entity().downgrade();
                    let entries = build_custom_resource_context_menu_entries(
                        move |_w, cx| {
                            let _ = e1.update(cx, |_this, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    copy_name.clone(),
                                ));
                                cx.notify();
                            });
                        },
                        move |_w, cx| {
                            let _ = e2.update(cx, |this, cx| {
                                if let Some(cid) = this.active_cluster_id().map(str::to_string) {
                                    let cmd = this
                                        .resources
                                        .dynamic_resources
                                        .begin_load_for_spec(&cid, s_ref.clone());
                                    this.dispatch_command(cmd);
                                    cx.notify();
                                }
                            });
                        },
                        move |_w, cx| {
                            let _ = e3.update(cx, |this, cx| {
                                this.open_resource_drawer(
                                    ResourceDrawerTarget::CustomResource {
                                        spec: s_det.clone(),
                                        name: details_item.name.clone(),
                                        namespace: details_item.namespace.clone(),
                                    },
                                    ResourceDrawerTabId::Overview,
                                    cx,
                                );
                            });
                        },
                        move |_w, cx| {
                            let _ = e4.update(cx, |this, cx| {
                                this.open_resource_drawer(
                                    ResourceDrawerTarget::CustomResource {
                                        spec: s_yaml.clone(),
                                        name: yaml_item.name.clone(),
                                        namespace: yaml_item.namespace.clone(),
                                    },
                                    ResourceDrawerTabId::Yaml,
                                    cx,
                                );
                            });
                        },
                        move |_w, cx| {
                            let _ = e5.update(cx, |this, cx| {
                                this.open_dynamic_edit_tab(
                                    s_edit.clone(),
                                    edit_item.namespace.as_deref(),
                                    &edit_item.name,
                                    cx,
                                );
                            });
                        },
                        move |_w, cx| {
                            let _ = e6.update(cx, |this, cx| {
                                if !this.guard_safe_mode_action(
                                    format!("Delete {} \"{}\"", s_del.kind, delete_item.name),
                                    cx,
                                ) {
                                    return;
                                }
                                if let Some(cid) = this.active_cluster_id().map(str::to_string) {
                                    this.dispatch_command(
                                        ClusterBridgeCommand::DeleteDynamicResource {
                                            cluster_id: cid,
                                            spec: s_del.clone(),
                                            namespace: delete_item.namespace.clone(),
                                            name: delete_item.name.clone(),
                                        },
                                    );
                                    cx.notify();
                                }
                            });
                        },
                    );
                    this.open_context_menu(pos, entries, window, cx);
                });
            })
        };
        let on_sort: crate::views::crds::CrdSortCallback = {
            let entity = entity.clone();
            Rc::new(move |col_key, _ev, _window, cx| {
                let _ = entity.update(cx, |this, cx| {
                    this.resources.dynamic_resources.table.toggle_sort(&col_key);
                    cx.notify();
                });
            })
        };

        render_dynamic_resources_view(
            &spec,
            crd,
            &self.resources.dynamic_resources,
            &self.resources.namespaces,
            namespace_control,
            theme,
            DynamicResourcesViewCallbacks {
                on_refresh,
                on_row_click,
                on_row_context_menu,
                on_sort,
            },
        )
    }
}
