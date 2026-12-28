use std::rc::Rc;

use gpui::component::input::InputState;
use gpui::{AnyElement, Context, Entity, SharedString};

use super::*;
use crate::components::resource_drawer::{ResourceDrawerTabId, ResourceDrawerTarget};
use crate::navigation::WorkspaceView;
use crate::theme::OrbitTheme;
use crate::views::helm_releases::{
    HelmReleasesViewCallbacks, build_helm_release_context_menu_entries, render_helm_releases_view,
};

impl OrbitShell {
    pub(super) fn render_helm_releases_workspace(
        &self,
        panel_search_input: Option<Entity<InputState>>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entity = cx.entity().downgrade();
        let selected_namespaces = self
            .resources
            .namespaces
            .view_filter(WorkspaceView::HelmReleases)
            .selected;
        let namespace_control = Some(self.render_namespace_trigger_control_for(
            WorkspaceView::HelmReleases.id(),
            WorkspaceView::HelmReleases,
            gpui::Anchor::TopLeft,
            theme,
            cx,
        ));

        let on_refresh: crate::views::ActionCallback = {
            let entity = entity.clone();
            Rc::new(move |_window, cx| {
                let _ = entity.update(cx, |this, cx| {
                    this.refresh_helm_releases(cx);
                });
            })
        };

        let on_row_click: crate::views::helm_releases::HelmRowClickCallback = {
            let entity = entity.clone();
            Rc::new(move |_idx, row_key, _ev, _window, cx| {
                let key = row_key.to_string();
                let _ = entity.update(cx, |this, cx| {
                    this.resources.helm_releases.table.selected_row_key = Some(key.clone());
                    if let Some((namespace, name)) = key.split_once('/') {
                        this.open_resource_drawer(
                            ResourceDrawerTarget::HelmRelease {
                                name: name.to_string(),
                                namespace: namespace.to_string(),
                            },
                            ResourceDrawerTabId::Overview,
                            cx,
                        );
                    }
                });
            })
        };

        let on_row_context_menu: crate::views::helm_releases::HelmRowContextMenuCallback = {
            let entity = entity.clone();
            Rc::new(move |row_key, event, window, cx| {
                let key = row_key.to_string();
                let pos = event.position;
                let _ = entity.update(cx, |this, cx| {
                    this.resources.helm_releases.table.selected_row_key = Some(key.clone());
                    let Some((ns, name)) = key.split_once('/') else {
                        return;
                    };
                    let ns_str = ns.to_string();
                    let name_str = name.to_string();
                    let copy_name = name_str.clone();
                    let filter_ns = ns_str.clone();
                    let target_details = ResourceDrawerTarget::HelmRelease {
                        name: name_str.clone(),
                        namespace: ns_str.clone(),
                    };
                    let target_values = target_details.clone();
                    let target_manifests = target_details.clone();
                    let e1 = cx.entity().downgrade();
                    let e2 = cx.entity().downgrade();
                    let e3 = cx.entity().downgrade();
                    let e4 = cx.entity().downgrade();
                    let e5 = cx.entity().downgrade();
                    let e6 = cx.entity().downgrade();

                    let entries = build_helm_release_context_menu_entries(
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
                                this.filter_by_namespace_for_view(
                                    WorkspaceView::HelmReleases,
                                    &filter_ns,
                                    cx,
                                );
                            });
                        },
                        move |_w, cx| {
                            let _ = e3.update(cx, |this, cx| {
                                this.open_resource_drawer(
                                    target_details.clone(),
                                    ResourceDrawerTabId::Overview,
                                    cx,
                                );
                            });
                        },
                        move |_w, cx| {
                            let _ = e4.update(cx, |this, cx| {
                                this.open_resource_drawer(
                                    target_values.clone(),
                                    ResourceDrawerTabId::Custom(SharedString::from("values")),
                                    cx,
                                );
                            });
                        },
                        move |_w, cx| {
                            let _ = e5.update(cx, |this, cx| {
                                this.open_resource_drawer(
                                    target_manifests.clone(),
                                    ResourceDrawerTabId::Custom(SharedString::from("manifests")),
                                    cx,
                                );
                            });
                        },
                        move |_w, cx| {
                            let _ = e6.update(cx, |this, cx| {
                                this.refresh_helm_releases(cx);
                            });
                        },
                    );
                    this.open_context_menu(pos, entries, window, cx);
                });
            })
        };

        let on_sort: crate::views::helm_releases::HelmSortCallback = {
            let entity = entity.clone();
            Rc::new(move |col_id, _ev, _window, cx| {
                let col_id = col_id.to_string();
                let _ = entity.update(cx, |this, cx| {
                    this.resources.helm_releases.table.toggle_sort(&col_id);
                    cx.notify();
                });
            })
        };

        let enhancements = Some(self.table_enhancement_callbacks(
            WorkspaceView::HelmReleases,
            panel_search_input,
            cx,
        ));

        render_helm_releases_view(
            &self.resources.helm_releases,
            selected_namespaces,
            namespace_control,
            theme,
            HelmReleasesViewCallbacks {
                on_refresh,
                on_row_click,
                on_row_context_menu,
                on_sort,
            },
            enhancements,
        )
    }

    pub(crate) fn refresh_helm_releases(&mut self, cx: &mut Context<Self>) {
        let Some(cid) = self.active_cluster_id().map(str::to_string) else {
            return;
        };
        let selected = self
            .resources
            .namespaces
            .view_filter(WorkspaceView::HelmReleases)
            .selected;
        let namespaces = if selected.is_empty() {
            None
        } else {
            Some(selected.to_vec())
        };
        let cmd = self
            .resources
            .helm_releases
            .begin_load_for_cluster(&cid, namespaces);
        self.dispatch_command(cmd);
        cx.notify();
    }
}
