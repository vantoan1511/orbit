use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, CursorStyle, FocusHandle, MouseButton, Pixels, Point, SharedString,
    Styled, Window, div, prelude::*, px,
};
use lucide_icons::Icon;

use super::viewport::{TerminalViewportCallbacks, render_terminal_viewport};
use crate::components::TextTooltip;
use crate::components::context_menu::{ContextMenuEntry, ContextMenuItem};
use crate::icons::render_icon;
use crate::state::{
    TerminalCellPos, TerminalPanelState, TerminalSessionKind, TerminalSessionStatus,
};
use crate::theme::OrbitTheme;

pub const TERMINAL_HEADER_HEIGHT: f32 = 32.0;
pub const TERMINAL_RESIZE_HANDLE_HEIGHT: f32 = 4.0;

pub type TerminalActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type TerminalSessionCallback = Rc<dyn Fn(String, &mut Window, &mut App)>;
pub type TerminalScrollCallback = Rc<dyn Fn(isize, &mut Window, &mut App)>;
pub type TerminalCellCallback = Rc<dyn Fn(TerminalCellPos, &mut Window, &mut App)>;
pub type TerminalPointCallback = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalContextMenuState {
    pub has_selection: bool,
    pub has_visible_output: bool,
    pub can_write_input: bool,
    pub has_clipboard_text: bool,
}

#[derive(Clone)]
pub struct TerminalContextMenuCallbacks {
    pub on_copy: TerminalActionCallback,
    pub on_copy_visible: TerminalActionCallback,
    pub on_paste: TerminalActionCallback,
    pub on_select_all: TerminalActionCallback,
    pub on_clear: TerminalActionCallback,
    pub on_send_interrupt: TerminalActionCallback,
}

pub fn build_terminal_context_menu_entries(
    menu_state: TerminalContextMenuState,
    callbacks: &TerminalContextMenuCallbacks,
) -> Vec<ContextMenuEntry> {
    let copy_shortcut = if cfg!(target_os = "macos") {
        "Cmd+C"
    } else {
        "Ctrl+C"
    };
    let paste_shortcut = if cfg!(target_os = "macos") {
        "Cmd+V"
    } else {
        "Ctrl+V"
    };

    let on_copy = Rc::clone(&callbacks.on_copy);
    let on_copy_visible = Rc::clone(&callbacks.on_copy_visible);
    let on_paste = Rc::clone(&callbacks.on_paste);
    let on_select_all = Rc::clone(&callbacks.on_select_all);
    let on_clear = Rc::clone(&callbacks.on_clear);
    let on_send_interrupt = Rc::clone(&callbacks.on_send_interrupt);

    vec![
        ContextMenuEntry::Item(
            ContextMenuItem::new("terminal-ctx-copy", "Copy")
                .icon(Icon::Copy)
                .shortcut(copy_shortcut)
                .disabled(!menu_state.has_selection)
                .on_select(move |window, cx| on_copy(window, cx)),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("terminal-ctx-copy-visible", "Copy Visible Output")
                .icon(Icon::Copy)
                .disabled(!menu_state.has_visible_output)
                .on_select(move |window, cx| on_copy_visible(window, cx)),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("terminal-ctx-paste", "Paste")
                .icon(Icon::ClipboardPaste)
                .shortcut(paste_shortcut)
                .disabled(!menu_state.can_write_input || !menu_state.has_clipboard_text)
                .on_select(move |window, cx| on_paste(window, cx)),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("terminal-ctx-select-all", "Select All")
                .icon(Icon::Square)
                .disabled(!menu_state.has_visible_output)
                .on_select(move |window, cx| on_select_all(window, cx)),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("terminal-ctx-clear", "Clear Terminal")
                .icon(Icon::Trash2)
                .on_select(move |window, cx| on_clear(window, cx)),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("terminal-ctx-interrupt", "Send Interrupt")
                .icon(Icon::TriangleAlert)
                .shortcut("Ctrl+C")
                .disabled(!menu_state.can_write_input)
                .on_select(move |window, cx| on_send_interrupt(window, cx)),
        ),
    ]
}

pub struct TerminalPanelCallbacks {
    pub on_select_session: TerminalSessionCallback,
    pub on_close_session: TerminalSessionCallback,
    pub on_new_local_session: TerminalActionCallback,
    pub on_toggle_maximize: TerminalActionCallback,
    pub on_collapse: TerminalActionCallback,
    pub on_start_resize: TerminalActionCallback,
    pub on_focus_terminal: TerminalActionCallback,
    pub on_scroll_wheel: TerminalScrollCallback,
    pub on_copy_output: TerminalActionCallback,
    pub on_mouse_down_cell: TerminalCellCallback,
    pub on_mouse_move_cell: TerminalCellCallback,
    pub on_context_menu: TerminalPointCallback,
}

pub fn render_terminal_panel(
    state: &TerminalPanelState,
    viewport_height: f32,
    is_focused: bool,
    focus_handle: &FocusHandle,
    grid_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    callbacks: TerminalPanelCallbacks,
    theme: &OrbitTheme,
) -> AnyElement {
    let height = state.effective_height(viewport_height);

    let on_start_resize = callbacks.on_start_resize.clone();
    let resize_handle = div()
        .id("terminal-panel-resize-handle")
        .h(px(TERMINAL_RESIZE_HANDLE_HEIGHT))
        .w_full()
        .bg(if state.is_resizing {
            theme.accent.accent
        } else {
            theme.border.default
        })
        .hover(|s| s.bg(theme.accent.accent))
        .cursor(CursorStyle::ResizeUpDown)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_start_resize(window, cx);
        });

    let active_id = state.active_session_id.as_deref();
    let mut tab_elements: Vec<AnyElement> = Vec::with_capacity(state.sessions.len());
    for session in &state.sessions {
        let is_active = active_id == Some(session.id.as_str());
        let icon = match session.kind {
            TerminalSessionKind::Local { .. } => Icon::Terminal,
            TerminalSessionKind::PodExec { .. } => Icon::Box,
        };
        let status_color = match session.status {
            TerminalSessionStatus::Connecting => theme.semantic.warning.solid,
            TerminalSessionStatus::Running => theme.semantic.success.solid,
            TerminalSessionStatus::Exited(_) => theme.text.muted,
            TerminalSessionStatus::Error(_) => theme.semantic.danger.solid,
        };

        let select_id = session.id.clone();
        let on_select = callbacks.on_select_session.clone();
        let close_id = session.id.clone();
        let on_close = callbacks.on_close_session.clone();

        let tab_el = div()
            .id(SharedString::from(format!("terminal-tab-{}", session.id)))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .h(px(24.0))
            .px(px(8.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .bg(if is_active {
                theme.surface.bg_active
            } else {
                theme.surface.bg_panel
            })
            .text_color(if is_active {
                theme.text.primary
            } else {
                theme.text.muted
            })
            .hover(|s| s.bg(theme.surface.bg_hover).text_color(theme.text.primary))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                on_select(select_id.clone(), window, cx);
            })
            .child(div().size(px(6.0)).rounded_full().bg(status_color))
            .child(render_icon(
                icon,
                px(12.0),
                if is_active {
                    theme.text.primary
                } else {
                    theme.text.muted
                },
            ))
            .child(
                div()
                    .text_xs()
                    .max_w(px(180.0))
                    .truncate()
                    .child(SharedString::from(session.title.clone())),
            )
            .child(
                div()
                    .id(SharedString::from(format!("terminal-tab-close-{}", session.id)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(16.0))
                    .rounded(px(3.0))
                    .hover(|s| s.bg(theme.surface.control_hover))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        on_close(close_id.clone(), window, cx);
                    })
                    .child(render_icon(Icon::X, px(11.0), theme.text.muted)),
            );

        tab_elements.push(tab_el.into_any_element());
    }

    let on_new_local_hdr = callbacks.on_new_local_session.clone();
    let on_copy = callbacks.on_copy_output.clone();
    let on_toggle_max = callbacks.on_toggle_maximize.clone();
    let on_collapse = callbacks.on_collapse.clone();

    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .h(px(TERMINAL_HEADER_HEIGHT))
        .w_full()
        .px(px(8.0))
        .bg(theme.surface.bg_panel)
        .border_b_1()
        .border_color(theme.border.default)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .children(tab_elements),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(header_icon_button(
                    "terminal-new-local-btn",
                    Icon::Plus,
                    "New Local Terminal",
                    on_new_local_hdr,
                    theme,
                ))
                .child(header_icon_button(
                    "terminal-copy-btn",
                    Icon::Copy,
                    "Copy Terminal Output (Ctrl+Shift+C)",
                    on_copy,
                    theme,
                ))
                .child(header_icon_button(
                    "terminal-maximize-btn",
                    if state.is_maximized {
                        Icon::Minimize2
                    } else {
                        Icon::Maximize2
                    },
                    if state.is_maximized {
                        "Restore Terminal Height"
                    } else {
                        "Maximize Terminal Panel"
                    },
                    on_toggle_max,
                    theme,
                ))
                .child(header_icon_button(
                    "terminal-collapse-btn",
                    Icon::ChevronDown,
                    "Hide Terminal Panel (Ctrl+`)",
                    on_collapse,
                    theme,
                )),
        );

    let body: AnyElement = if let Some(session) = state.active_session() {
        render_terminal_viewport(
            session,
            is_focused,
            grid_bounds,
            TerminalViewportCallbacks {
                on_focus: callbacks.on_focus_terminal,
                on_scroll_wheel: callbacks.on_scroll_wheel,
                on_mouse_down_cell: callbacks.on_mouse_down_cell,
                on_mouse_move_cell: callbacks.on_mouse_move_cell,
                on_context_menu: callbacks.on_context_menu,
            },
            theme,
        )
    } else {
        let on_new_empty = callbacks.on_new_local_session;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .bg(theme.surface.bg_app)
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text.muted)
                    .child("No active terminal sessions"),
            )
            .child(
                div()
                    .id("terminal-empty-new-btn")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .bg(theme.surface.control_bg)
                    .border_1()
                    .border_color(theme.border.default)
                    .hover(|s| s.bg(theme.surface.control_hover))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(theme.text.primary)
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        on_new_empty(window, cx);
                    })
                    .child(render_icon(Icon::Plus, px(12.0), theme.text.primary))
                    .child("New Local Terminal"),
            )
            .into_any_element()
    };

    div()
        .id("orbit-terminal-panel")
        .key_context("OrbitTerminal")
        .track_focus(focus_handle)
        .flex()
        .flex_col()
        .flex_shrink_0()
        .h(px(height))
        .w_full()
        .bg(theme.surface.bg_app)
        .child(resize_handle)
        .child(header)
        .child(body)
        .into_any_element()
}

fn header_icon_button(
    id: &'static str,
    icon: Icon,
    tooltip: &'static str,
    on_click: TerminalActionCallback,
    theme: &OrbitTheme,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(22.0))
        .rounded(px(4.0))
        .cursor_pointer()
        .hover(|s| s.bg(theme.surface.bg_hover))
        .tooltip(move |_window, cx| cx.new(|_| TextTooltip::new(tooltip)).into())
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_click(window, cx);
        })
        .child(render_icon(icon, px(13.0), theme.text.secondary))
        .into_any_element()
}
