use gpui::component::WindowExt as _;
use gpui::component::sheet::Sheet;
use gpui::{AnyElement, Context, Entity, Subscription, Window, div, prelude::*, px};

use crate::OrbitShell;
use crate::components::{
    ActiveShellDrawer, SHELL_DRAWER_WIDTH, effective_drawer_width,
    render_notification_sheet_title, render_profile_sheet_title,
};
use crate::shell::coordinator::drawer_target_matches_watch_kind;
use crate::state::{DrawerEvent, DrawerStore, ResourcesEvent, ResourcesStore};
use crate::theme::OrbitTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveShellSheet {
    Notifications,
    UserProfile,
    ResourceDetail,
}

pub struct ShellSheetHostView {
    shell: Entity<OrbitShell>,
    kind: ActiveShellSheet,
    _shell_obs: Subscription,
    _drawer_sub: Subscription,
    _resources_sub: Subscription,
}

impl ShellSheetHostView {
    pub fn new(
        shell: Entity<OrbitShell>,
        kind: ActiveShellSheet,
        drawer_store: Entity<DrawerStore>,
        resources_store: Entity<ResourcesStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let _shell_obs = cx.observe(&shell, |_, _, cx| cx.notify());
        let _drawer_sub = cx.subscribe(&drawer_store, |_, _, _event: &DrawerEvent, cx| {
            cx.notify();
        });
        let shell_for_res = shell.clone();
        let _resources_sub =
            cx.subscribe(&resources_store, move |this, _, event: &ResourcesEvent, cx| {
                let should_notify = match event {
                    ResourcesEvent::WatchUpdated { kind, .. } => {
                        this.kind == ActiveShellSheet::ResourceDetail
                            && shell_for_res
                                .read(cx)
                                .drawer
                                .target
                                .as_ref()
                                .is_some_and(|target| {
                                    drawer_target_matches_watch_kind(target, *kind)
                                })
                    }
                    ResourcesEvent::LogLinesUpdated { .. } => false,
                };
                if should_notify {
                    cx.notify();
                }
            });
        Self {
            shell,
            kind,
            _shell_obs,
            _drawer_sub,
            _resources_sub,
        }
    }
}

impl Render for ShellSheetHostView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let window_width = f32::from(window.viewport_size().width);
        let content = self.shell.update(cx, |shell, cx| {
            shell.render_sheet_body(self.kind, window_width, window, cx)
        });
        let Some(content) = content else {
            return div().into_any_element();
        };

        div()
            .id("shell-sheet-host")
            .size_full()
            .flex()
            .flex_col()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .child(content)
            .into_any_element()
    }
}

impl OrbitShell {
    pub(crate) fn toggle_shell_drawer(
        &mut self,
        drawer: ActiveShellDrawer,
        cx: &mut Context<Self>,
    ) {
        self.active_shell_drawer.toggle(drawer);
        if self.active_shell_drawer != ActiveShellDrawer::None {
            self.drawer.close();
        }
        cx.notify();
    }

    pub(crate) fn desired_active_sheet(&self) -> Option<ActiveShellSheet> {
        match self.active_shell_drawer {
            ActiveShellDrawer::Notifications => Some(ActiveShellSheet::Notifications),
            ActiveShellDrawer::UserProfile => Some(ActiveShellSheet::UserProfile),
            ActiveShellDrawer::None => self.drawer.is_open.then_some(ActiveShellSheet::ResourceDetail),
        }
    }

    pub(crate) fn dismiss_sheet_state(
        &mut self,
        kind: ActiveShellSheet,
        cx: &mut Context<Self>,
    ) {
        match kind {
            ActiveShellSheet::Notifications => {
                if self.active_shell_drawer == ActiveShellDrawer::Notifications {
                    self.active_shell_drawer.close();
                }
            }
            ActiveShellSheet::UserProfile => {
                if self.active_shell_drawer == ActiveShellDrawer::UserProfile {
                    self.active_shell_drawer.close();
                }
            }
            ActiveShellSheet::ResourceDetail => {
                self.drawer.stop_resize();
                self.drawer.close();
            }
        }
        cx.notify();
    }

    pub(crate) fn sheet_width_px(&self, kind: ActiveShellSheet, window_width: f32) -> f32 {
        let max_shell_width = (window_width - 48.0).max(280.0);
        match kind {
            ActiveShellSheet::Notifications | ActiveShellSheet::UserProfile => {
                SHELL_DRAWER_WIDTH.min(max_shell_width)
            }
            ActiveShellSheet::ResourceDetail => {
                effective_drawer_width(self.drawer.width, window_width)
            }
        }
    }

    pub(crate) fn render_sheet_body(
        &mut self,
        kind: ActiveShellSheet,
        window_width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = OrbitTheme::get(cx).clone();
        match kind {
            ActiveShellSheet::Notifications | ActiveShellSheet::UserProfile => {
                self.render_shell_drawer_overlay(window_width, cx)
            }
            ActiveShellSheet::ResourceDetail => {
                self.render_active_drawer(window_width, &theme, window, cx)
            }
        }
    }

    pub(crate) fn sync_window_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.root::<gpui::base::Root>().is_none() {
            return;
        }

        let desired = self.desired_active_sheet();
        if desired == self.mounted_sheet {
            return;
        }

        let had_previous = self.mounted_sheet.is_some();
        let Some(kind) = desired else {
            self.mounted_sheet = None;
            window.defer(cx, |window, cx| {
                if window.has_active_sheet(cx) {
                    window.close_sheet(cx);
                }
            });
            return;
        };

        self.mounted_sheet = Some(kind);
        let shell_entity = cx.entity().clone();
        let drawer_store = self.drawer_store.clone();
        let resources_store = self.resources_store.clone();
        let host_view = cx.new(|cx| {
            ShellSheetHostView::new(
                shell_entity.clone(),
                kind,
                drawer_store,
                resources_store,
                cx,
            )
        });

        window.defer(cx, move |window, cx| {
            if shell_entity.read(cx).mounted_sheet != Some(kind) {
                return;
            }
            if had_previous && window.has_active_sheet(cx) {
                window.close_sheet(cx);
            }

            window.open_sheet(cx, move |sheet, window, cx| {
                configure_shell_sheet(sheet, kind, &shell_entity, &host_view, window, cx)
            });
        });
    }
}

fn configure_shell_sheet(
    sheet: Sheet,
    kind: ActiveShellSheet,
    shell_entity: &Entity<OrbitShell>,
    host_view: &Entity<ShellSheetHostView>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Sheet {
    let window_width = f32::from(window.viewport_size().width);
    let width = shell_entity
        .read(cx)
        .sheet_width_px(kind, window_width);
    let shell_close = shell_entity.clone();
    let title = render_sheet_title_element(kind, shell_entity, cx);

    let mut sheet = sheet
        .p_0()
        .overlay(true)
        .overlay_closable(true)
        .size(px(width))
        .on_close(move |_, _window, cx| {
            shell_close.update(cx, |shell, cx| {
                if shell.mounted_sheet == Some(kind) {
                    shell.mounted_sheet = None;
                    shell.dismiss_sheet_state(kind, cx);
                }
            });
        })
        .child(host_view.clone());

    if let Some(title) = title {
        sheet = sheet.title(title);
    }
    sheet
}

fn render_sheet_title_element(
    kind: ActiveShellSheet,
    shell_entity: &Entity<OrbitShell>,
    cx: &gpui::App,
) -> Option<AnyElement> {
    let shell = shell_entity.read(cx);
    match kind {
        ActiveShellSheet::Notifications => {
            let mark_all_e = shell_entity.clone();
            let clear_e = shell_entity.clone();
            Some(render_notification_sheet_title(
                &shell.notifications,
                std::rc::Rc::new(move |_w, cx| {
                    mark_all_e.update(cx, |shell, cx| {
                        if shell.notifications.mark_all_read() {
                            cx.notify();
                        }
                    });
                }),
                std::rc::Rc::new(move |_w, cx| {
                    clear_e.update(cx, |shell, cx| {
                        if shell.notifications.clear_all() {
                            cx.notify();
                        }
                    });
                }),
            ))
        }
        ActiveShellSheet::UserProfile => {
            Some(render_profile_sheet_title(shell.state.active_profile.as_ref()))
        }
        ActiveShellSheet::ResourceDetail => None,
    }
}
