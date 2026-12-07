use gpui::{AnyElement, App, Context, Window};

use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

mod cluster;
mod config;
mod network_policies;
mod network_services;
mod security;
mod storage;
mod workloads_apps;
mod workloads_batch;
mod workloads_pods;
mod workloads_sets;

pub(super) fn make_copy_image_callback(
    entity: gpui::Entity<OrbitShell>,
    images: Vec<String>,
) -> impl 'static + Fn(&mut Window, &mut App) {
    move |_w: &mut Window, cx: &mut App| {
        entity.update(cx, |shell, cx| {
            shell.copy_images_to_clipboard(&images, cx);
        });
    }
}

pub(super) fn make_clone_callback(
    entity: gpui::Entity<OrbitShell>,
    kind: impl Into<String>,
    namespace: Option<String>,
    name: String,
) -> impl 'static + Fn(&mut Window, &mut App) {
    let kind = kind.into();
    move |_w: &mut Window, cx: &mut App| {
        entity.update(cx, |shell, cx| {
            shell.open_clone_tab(&kind, namespace.as_deref(), &name, cx);
        });
    }
}

impl OrbitShell {
    pub(crate) fn render_connected_workspace(
        &mut self,
        cluster_id: &str,
        display_name: &str,
        k8s_version: Option<&str>,
        theme: &OrbitTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(WorkspaceTab::Logs(target)) = self.tabs.active_tab() {
            return self.render_logs_tab_content(&target, theme, cx);
        }
        if let Some(WorkspaceTab::Edit(target)) = self.tabs.active_tab() {
            return self.render_edit_tab_content(&target, theme, window, cx);
        }

        match self.sidebar.active_view {
            WorkspaceView::Overview
            | WorkspaceView::WorkloadsOverview
            | WorkspaceView::StorageOverview => {
                self.render_overview_workspace(cluster_id, display_name, k8s_version, theme, cx)
            }
            WorkspaceView::Deployments | WorkspaceView::StatefulSets => {
                self.render_workloads_apps_workspace(theme, cx)
            }
            WorkspaceView::ReplicaSets | WorkspaceView::DaemonSets => {
                self.render_workloads_sets_workspace(theme, cx)
            }
            WorkspaceView::Jobs | WorkspaceView::CronJobs => {
                self.render_workloads_batch_workspace(theme, cx)
            }
            WorkspaceView::Pods | WorkspaceView::Hpas => {
                self.render_workloads_pods_workspace(theme, cx)
            }
            WorkspaceView::Services | WorkspaceView::Ingresses => {
                self.render_network_services_workspace(theme, cx)
            }
            WorkspaceView::PortForward | WorkspaceView::NetworkPolicies => {
                self.render_network_policies_workspace(theme, cx)
            }
            WorkspaceView::ConfigMaps | WorkspaceView::Secrets => {
                self.render_config_workspace(theme, cx)
            }
            WorkspaceView::PersistentVolumes
            | WorkspaceView::PersistentVolumeClaims
            | WorkspaceView::StorageClasses => self.render_storage_workspace(theme, cx),
            WorkspaceView::PodSecurity
            | WorkspaceView::ResourceQuotas
            | WorkspaceView::AdmissionWebhooks
            | WorkspaceView::SecurityOverview => self.render_security_workspace(theme, cx),
            _ => self.render_cluster_workspace(cluster_id, display_name, k8s_version, theme, cx),
        }
    }

    fn render_overview_workspace(
        &mut self,
        cluster_id: &str,
        display_name: &str,
        k8s_version: Option<&str>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.sidebar.active_view {
            WorkspaceView::WorkloadsOverview => {
                let nav_entity = cx.entity().clone();
                let on_navigate = std::rc::Rc::new(
                    move |view: WorkspaceView, _window: &mut Window, cx: &mut App| {
                        nav_entity.update(cx, |shell, cx| {
                            shell.select_workspace_view(view, cx);
                        });
                    },
                );
                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };
                views::workloads_overview::render_workloads_overview_view(
                    &self.resources.workloads_overview,
                    &self.resources.namespaces,
                    theme,
                    on_navigate,
                    on_refresh,
                )
            }
            WorkspaceView::StorageOverview => {
                let nav_entity = cx.entity().clone();
                let on_navigate = std::rc::Rc::new(
                    move |view: WorkspaceView, _window: &mut Window, cx: &mut App| {
                        nav_entity.update(cx, |shell, cx| {
                            shell.select_workspace_view(view, cx);
                        });
                    },
                );
                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };
                views::storage_overview::render_storage_overview_view(
                    &self.resources.storage_overview,
                    &self.resources.namespaces,
                    theme,
                    on_navigate,
                    on_refresh,
                )
            }
            _ => {
                let nav_entity = cx.entity().clone();
                let on_navigate = std::rc::Rc::new(
                    move |view: WorkspaceView, _window: &mut Window, cx: &mut App| {
                        nav_entity.update(cx, |shell, cx| {
                            shell.select_workspace_view(view, cx);
                        });
                    },
                );
                let refresh_entity = cx.entity().clone();
                let on_refresh = move |_window: &mut Window, cx: &mut App| {
                    refresh_entity.update(cx, |shell, cx| {
                        shell.refresh_workspace(cx);
                    });
                };

                views::overview::render_overview_view(
                    cluster_id,
                    display_name,
                    k8s_version,
                    self.state.active_profile.as_ref(),
                    self.state.active_cluster(),
                    &self.resources.overview,
                    theme,
                    on_navigate,
                    on_refresh,
                )
            }
        }
    }
}
