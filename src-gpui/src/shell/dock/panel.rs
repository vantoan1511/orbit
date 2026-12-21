use std::cell::Cell;
use std::rc::Rc;

use gpui::component::input::{InputEvent, InputState};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, WeakEntity, Window, div, px,
};
use lucide_icons::Icon;

use crate::OrbitShell;
use crate::components::{
    ContextMenuEntry, ContextMenuItem, create_text_input_state, set_text_input_value,
};
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::state::{ResourcesEvent, ResourcesStore, SearchFilterEvent, SearchFilterStore};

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
        let search_input = create_text_input_state(search_placeholder_for_tab(&tab), window, cx);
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

        let res_sub = cx.subscribe(&resources_store, |panel, _, event: &ResourcesEvent, cx| {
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

impl Focusable for WorkspaceDockPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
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

        div()
            .size_full()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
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
