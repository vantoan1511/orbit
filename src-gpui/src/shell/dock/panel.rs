use std::cell::Cell;
use std::rc::Rc;

use gpui::assets::IconName;
use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::dock::{BasePanel, Panel, PanelEvent, PanelId, TabGroup};
use gpui::component::input::{InputEvent, InputState};
use gpui::component::menu::{PopupMenu, PopupMenuItem};
use gpui::component::{Sizable as _, h_flex};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, SharedString, Styled as _, Subscription,
    WeakEntity, Window, div, prelude::*, px,
};
use lucide_icons::Icon;

use crate::OrbitShell;
use crate::components::{
    ContextMenuEntry, ContextMenuItem, create_text_input_state, set_text_input_value,
};
use crate::icons::render_icon;
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::shell::dock::{PaneCloseScope, SplitDirection};
use crate::state::{ResourcesEvent, ResourcesStore, SearchFilterEvent, SearchFilterStore};
use crate::theme::{OrbitTheme, apply_text_step};

pub const WORKSPACE_DOCK_PANEL_NAME: &str = "orbit-workspace-tab";

fn search_placeholder_for_tab(tab: &WorkspaceTab) -> &'static str {
    match tab {
        WorkspaceTab::Logs(_) => "Filter logs...",
        WorkspaceTab::View(WorkspaceView::PortForward) => "Filter port forwards...",
        WorkspaceTab::View(_) => "Filter resources...",
        WorkspaceTab::CustomResource(_) => "Filter custom resources...",
        WorkspaceTab::Edit(_) | WorkspaceTab::MigrationWelcome | WorkspaceTab::WhatsNew(_) => {
            "Search..."
        }
    }
}

pub struct WorkspaceDockPanel {
    pub(crate) tab: WorkspaceTab,
    shell: WeakEntity<OrbitShell>,
    focus_handle: FocusHandle,
    pub(crate) search_input: Entity<InputState>,
    _search_subscription: Option<Subscription>,
    _shell_observation: Option<Subscription>,
    _resources_subscription: Option<Subscription>,
    _search_filter_subscription: Option<Subscription>,
    suppress_search_sync: Rc<Cell<bool>>,
}

impl WorkspaceDockPanel {
    pub fn new(
        tab: WorkspaceTab,
        shell: WeakEntity<OrbitShell>,
        resources_store: Entity<ResourcesStore>,
        search_filter_store: Entity<SearchFilterStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input =
            create_text_input_state(search_placeholder_for_tab(&tab), window, cx);
        let suppress_search_sync = Rc::new(Cell::new(false));
        let tab_for_sub = tab.clone();
        let shell_for_sub = shell.clone();
        let suppress_for_sub = Rc::clone(&suppress_search_sync);
        let sub = cx.subscribe_in(
            &search_input,
            window,
            move |_panel, input, event: &InputEvent, _window, cx| {
                let Some(shell_entity) = shell_for_sub.upgrade() else {
                    return;
                };
                match event {
                    InputEvent::Change => {
                        if suppress_for_sub.get() {
                            return;
                        }
                        let query = input.read(cx).value().to_string();
                        shell_entity.update(cx, |shell, cx| {
                            shell.apply_panel_search_query(&tab_for_sub, query, cx);
                        });
                    }
                    InputEvent::Focus => {
                        shell_entity.update(cx, |shell, cx| {
                            shell.set_panel_search_focused(&tab_for_sub, true, cx);
                        });
                    }
                    InputEvent::Blur => {
                        shell_entity.update(cx, |shell, cx| {
                            shell.set_panel_search_focused(&tab_for_sub, false, cx);
                        });
                    }
                    InputEvent::PressEnter { shift, .. } => {
                        let shift = *shift;
                        shell_entity.update(cx, |shell, cx| {
                            shell.handle_panel_search_enter(&tab_for_sub, shift, cx);
                        });
                    }
                }
            },
        );

        let res_sub =
            cx.subscribe(&resources_store, |panel, _, event: &ResourcesEvent, cx| {
                let should_notify = match event {
                    ResourcesEvent::WatchUpdated { kind, .. } => {
                        panel.tab == WorkspaceTab::View(kind.workspace_view())
                    }
                    ResourcesEvent::LogLinesUpdated { target } => {
                        panel.tab == WorkspaceTab::Logs(target.clone())
                    }
                };
                if should_notify {
                    cx.notify();
                }
            });
        let search_sub = cx.subscribe(
            &search_filter_store,
            |panel, _, event: &SearchFilterEvent, cx| {
                let SearchFilterEvent::TabChanged(target_tab) = event;
                if panel.tab == *target_tab {
                    cx.notify();
                }
            },
        );

        let shell_observation = shell.upgrade().map(|shell_entity| {
            cx.observe(&shell_entity, |_panel, _shell, cx| {
                cx.notify();
            })
        });

        Self {
            tab,
            shell,
            focus_handle: cx.focus_handle(),
            search_input,
            _search_subscription: Some(sub),
            _shell_observation: shell_observation,
            _resources_subscription: Some(res_sub),
            _search_filter_subscription: Some(search_sub),
            suppress_search_sync,
        }
    }
}

impl EventEmitter<PanelEvent> for WorkspaceDockPanel {}

impl Focusable for WorkspaceDockPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BasePanel for WorkspaceDockPanel {
    fn panel_name(&self) -> &'static str {
        WORKSPACE_DOCK_PANEL_NAME
    }

    fn closable(&self, _cx: &App) -> bool {
        true
    }

    fn zoomable(&self, _cx: &App) -> bool {
        true
    }

    fn on_added_to(
        &mut self,
        _group: WeakEntity<TabGroup>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }

    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !active {
            return;
        }
        let tab = self.tab.clone();
        let panel_id = PanelId::from(cx.entity_id());
        let shell = self.shell.clone();
        window.defer(cx, move |_window, cx| {
            if let Some(shell_entity) = shell.upgrade() {
                shell_entity.update(cx, |shell, cx| {
                    shell.on_dock_panel_activated(&tab, panel_id, cx);
                });
            }
        });
    }

    fn on_removed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.tab.clone();
        let shell = self.shell.clone();
        window.defer(cx, move |_window, cx| {
            if let Some(shell_entity) = shell.upgrade() {
                shell_entity.update(cx, |shell, cx| {
                    shell.on_dock_panel_removed(&tab, cx);
                });
            }
        });
    }
}

impl Panel for WorkspaceDockPanel {
    fn inner_padding(&self, _cx: &App) -> bool {
        false
    }

    fn title(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = OrbitTheme::get(cx);
        let is_dirty = self
            .shell
            .upgrade()
            .is_some_and(|shell| shell.read(cx).is_tab_dirty(&self.tab));
        let panel_id = PanelId::from(cx.entity_id());
        let tab = self.tab.clone();
        let shell_menu = self.shell.clone();

        h_flex()
            .items_center()
            .gap_1p5()
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                if let Some(shell_entity) = shell_menu.upgrade() {
                    let tab = tab.clone();
                    shell_entity.update(cx, |shell, cx| {
                        shell.open_dock_tab_context_menu(
                            panel_id,
                            tab,
                            event.position,
                            window,
                            cx,
                        );
                    });
                }
            })
            .child(render_icon(self.tab.icon(), px(12.0), theme.text.secondary))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.primary)
                    .child(SharedString::from(self.tab.label())),
            )
            .when(is_dirty, |el| {
                el.child(
                    div()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(theme.semantic.warning.solid),
                )
            })
    }

    fn toolbar_buttons(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Vec<Button>> {
        let panel_id = PanelId::from(cx.entity_id());
        let shell_add = self.shell.clone();
        let shell_right = self.shell.clone();
        let shell_down = self.shell.clone();

        Some(vec![
            Button::new("dock-open-tab")
                .icon(IconName::Plus)
                .xsmall()
                .ghost()
                .tooltip("Open Tab")
                .on_click(move |_, window, cx| {
                    if let Some(shell_entity) = shell_add.upgrade() {
                        shell_entity.update(cx, |shell, cx| {
                            shell.open_picker_for_dock_panel(panel_id, window, cx);
                        });
                    }
                }),
            Button::new("dock-split-right")
                .icon(IconName::PanelRight)
                .xsmall()
                .ghost()
                .tooltip("Split Right (Ctrl+\\)")
                .on_click(move |_, window, cx| {
                    if let Some(shell_entity) = shell_right.upgrade() {
                        shell_entity.update(cx, |shell, cx| {
                            shell.split_dock_pane_for_panel(
                                Some(panel_id),
                                SplitDirection::Right,
                                window,
                                cx,
                            );
                        });
                    }
                }),
            Button::new("dock-split-down")
                .icon(IconName::PanelBottom)
                .xsmall()
                .ghost()
                .tooltip("Split Down (Ctrl+Shift+\\)")
                .on_click(move |_, window, cx| {
                    if let Some(shell_entity) = shell_down.upgrade() {
                        shell_entity.update(cx, |shell, cx| {
                            shell.split_dock_pane_for_panel(
                                Some(panel_id),
                                SplitDirection::Down,
                                window,
                                cx,
                            );
                        });
                    }
                }),
        ])
    }

    fn dropdown_menu(
        &mut self,
        menu: PopupMenu,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PopupMenu {
        let panel_id = PanelId::from(cx.entity_id());
        let tab_others = self.tab.clone();
        let tab_right = self.tab.clone();
        let tab_all = self.tab.clone();

        let shell_split_right = self.shell.clone();
        let shell_split_down = self.shell.clone();
        let shell_others = self.shell.clone();
        let shell_right = self.shell.clone();
        let shell_all = self.shell.clone();

        menu.item(PopupMenuItem::new("Split Right").on_click(move |_, window, cx| {
            if let Some(shell_entity) = shell_split_right.upgrade() {
                shell_entity.update(cx, |shell, cx| {
                    shell.split_dock_pane_for_panel(
                        Some(panel_id),
                        SplitDirection::Right,
                        window,
                        cx,
                    );
                });
            }
        }))
        .item(PopupMenuItem::new("Split Down").on_click(move |_, window, cx| {
            if let Some(shell_entity) = shell_split_down.upgrade() {
                shell_entity.update(cx, |shell, cx| {
                    shell.split_dock_pane_for_panel(
                        Some(panel_id),
                        SplitDirection::Down,
                        window,
                        cx,
                    );
                });
            }
        }))
        .separator()
        .item(PopupMenuItem::new("Close Others").on_click(move |_, _window, cx| {
            if let Some(shell_entity) = shell_others.upgrade() {
                shell_entity.update(cx, |shell, cx| {
                    shell.request_pane_close_scope(
                        panel_id,
                        &tab_others,
                        PaneCloseScope::Others,
                        cx,
                    );
                });
            }
        }))
        .item(
            PopupMenuItem::new("Close Tabs to the Right").on_click(move |_, _window, cx| {
                if let Some(shell_entity) = shell_right.upgrade() {
                    shell_entity.update(cx, |shell, cx| {
                        shell.request_pane_close_scope(
                            panel_id,
                            &tab_right,
                            PaneCloseScope::Right,
                            cx,
                        );
                    });
                }
            }),
        )
        .item(PopupMenuItem::new("Close All").on_click(move |_, _window, cx| {
            if let Some(shell_entity) = shell_all.upgrade() {
                shell_entity.update(cx, |shell, cx| {
                    shell.request_pane_close_scope(panel_id, &tab_all, PaneCloseScope::All, cx);
                });
            }
        }))
    }
}

impl Render for WorkspaceDockPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shell_entity) = self.shell.upgrade() else {
            return div().size_full().into_any_element();
        };

        if let Some(query) = shell_entity.read(cx).tab_search_query(&self.tab) {
            set_text_input_value(
                &self.search_input,
                query,
                Some(&self.suppress_search_sync),
                window,
                cx,
            );
        }

        let body = shell_entity.update(cx, |shell, cx| {
            shell.render_dock_panel_content(&self.tab, self.search_input.clone(), window, cx)
        });

        let panel_id = PanelId::from(cx.entity_id());
        let tab = self.tab.clone();
        let shell_focus = self.shell.clone();

        div()
            .size_full()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_mouse_down(MouseButton::Left, move |_, _window, cx| {
                if let Some(shell_entity) = shell_focus.upgrade() {
                    shell_entity.update(cx, |shell, cx| {
                        shell.focus_dock_pane(panel_id, &tab, cx);
                    });
                }
            })
            .child(body)
            .into_any_element()
    }
}

pub(crate) type DockTabMenuAction = Rc<dyn Fn(&mut Window, &mut App)>;

pub(crate) struct DockTabContextMenuCallbacks {
    pub on_split_right: DockTabMenuAction,
    pub on_split_down: DockTabMenuAction,
    pub on_close: DockTabMenuAction,
    pub on_close_others: DockTabMenuAction,
    pub on_close_right: DockTabMenuAction,
    pub on_close_all: DockTabMenuAction,
}

#[cfg(test)]
impl DockTabContextMenuCallbacks {
    pub fn noop() -> Self {
        Self {
            on_split_right: Rc::new(|_, _| {}),
            on_split_down: Rc::new(|_, _| {}),
            on_close: Rc::new(|_, _| {}),
            on_close_others: Rc::new(|_, _| {}),
            on_close_right: Rc::new(|_, _| {}),
            on_close_all: Rc::new(|_, _| {}),
        }
    }
}

pub(crate) fn build_dock_tab_context_menu_entries(
    has_others: bool,
    has_right: bool,
    callbacks: DockTabContextMenuCallbacks,
) -> Vec<ContextMenuEntry> {
    let close_shortcut = if cfg!(target_os = "macos") {
        "⌘W"
    } else {
        "Ctrl+W"
    };
    let on_split_right = callbacks.on_split_right;
    let on_split_down = callbacks.on_split_down;
    let on_close = callbacks.on_close;
    let on_close_others = callbacks.on_close_others;
    let on_close_right = callbacks.on_close_right;
    let on_close_all = callbacks.on_close_all;

    vec![
        ContextMenuEntry::Item(
            ContextMenuItem::new("split-right", "Split Right")
                .icon(Icon::PanelRight)
                .on_select(move |w, cx| on_split_right(w, cx)),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("split-down", "Split Down")
                .icon(Icon::PanelBottom)
                .on_select(move |w, cx| on_split_down(w, cx)),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("close", "Close Tab")
                .icon(Icon::X)
                .shortcut(close_shortcut)
                .on_select(move |w, cx| on_close(w, cx)),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("close-others", "Close Others")
                .disabled(!has_others)
                .on_select(move |w, cx| on_close_others(w, cx)),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("close-right", "Close Tabs to the Right")
                .disabled(!has_right)
                .on_select(move |w, cx| on_close_right(w, cx)),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("close-all", "Close All")
                .danger(true)
                .on_select(move |w, cx| on_close_all(w, cx)),
        ),
    ]
}
