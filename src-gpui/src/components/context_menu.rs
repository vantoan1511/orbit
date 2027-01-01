use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement,
    MouseButton, Pixels, Point, SharedString, Size, Styled, Subscription, Window, anchored,
    deferred, div, prelude::*, px,
};
use lucide_icons::Icon;
use orbit_ui::{MenuItem, PopupMenu};

use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};

pub const CONTEXT_MENU_WIDTH: f32 = 220.0;
pub const CONTEXT_MENU_VIEWPORT_MARGIN: f32 = 8.0;
/// Must stay above `orbit_ui`'s sheet (20), dialog (30), and toast (40) deferred layers
/// so context menus opened over drawers or modals receive hits first.
pub const CONTEXT_MENU_OVERLAY_PRIORITY: usize = 50;

pub type ContextMenuCallback = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct ContextMenuItem {
    pub id: SharedString,
    pub label: SharedString,
    pub icon: Option<Icon>,
    pub shortcut: Option<SharedString>,
    pub disabled: bool,
    pub danger: bool,
    pub on_select: Option<ContextMenuCallback>,
}

impl ContextMenuItem {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            shortcut: None,
            disabled: false,
            danger: false,
            on_select: None,
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    pub fn on_select(mut self, callback: impl 'static + Fn(&mut Window, &mut App)) -> Self {
        self.on_select = Some(Rc::new(callback));
        self
    }
}

#[derive(Clone)]
pub enum ContextMenuEntry {
    Item(ContextMenuItem),
    Separator,
}

impl ContextMenuEntry {
    pub fn is_enabled_item(&self) -> bool {
        matches!(self, Self::Item(item) if !item.disabled)
    }
}

#[derive(Default)]
pub struct ContextMenuState {
    pub is_open: bool,
    pub anchor: Point<Pixels>,
    pub menu: Option<Entity<PopupMenu>>,
    previous_focus: Option<FocusHandle>,
    _dismiss_subscription: Option<Subscription>,
}

impl ContextMenuState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open_with_menu(
        &mut self,
        anchor: Point<Pixels>,
        menu: Entity<PopupMenu>,
        previous_focus: Option<FocusHandle>,
        dismiss_subscription: Subscription,
    ) {
        self.is_open = true;
        self.anchor = anchor;
        self.menu = Some(menu);
        self.previous_focus = previous_focus;
        self._dismiss_subscription = Some(dismiss_subscription);
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.menu = None;
        self.previous_focus = None;
        self._dismiss_subscription = None;
    }

    pub fn close_and_restore_focus(&mut self, window: &mut Window, cx: &mut App) {
        let was_open = self.is_open;
        let menu = self.menu.take();
        let previous_focus = self.previous_focus.take();
        self.is_open = false;
        self._dismiss_subscription = None;

        if !was_open {
            return;
        }

        if let Some(prev) = previous_focus {
            let menu_is_focused = menu
                .as_ref()
                .is_some_and(|m| m.focus_handle(cx).is_focused(window));
            if menu_is_focused || window.focused(cx).is_none() {
                prev.focus(window, cx);
            }
        }
    }
}

fn build_popup_menu_item(item: ContextMenuItem) -> MenuItem {
    let on_select = item.on_select.clone();
    let disabled = item.disabled;
    let danger = item.danger;
    let item_id = item.id.clone();
    let label = item.label.clone();
    let icon = item.icon;
    let shortcut = item.shortcut.clone();

    let mut popup_item = MenuItem::element(move |_window, cx| {
        let theme = OrbitTheme::get(cx);
        let icon_color = if disabled {
            theme.text.disabled
        } else if danger {
            theme.semantic.danger.solid
        } else {
            theme.text.muted
        };

        let mut label_el = apply_text_step(div(), theme.typography.size_xs)
            .font_weight(FontWeight::MEDIUM)
            .truncate()
            .child(label.clone());
        if disabled {
            label_el = label_el.text_color(theme.text.disabled);
        } else if danger {
            label_el = label_el.text_color(theme.semantic.danger.solid);
        }

        let left = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .flex_1()
            .child(match icon {
                Some(icon) => render_icon(icon, px(13.0), icon_color),
                None => div().w(px(13.0)).h(px(13.0)),
            })
            .child(label_el);

        let mut row = div()
            .id(item_id.clone())
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(left);

        if let Some(shortcut) = &shortcut {
            row = row.child(
                apply_text_step(div(), theme.typography.size_2xs)
                    .font(theme.typography.mono_font(FontWeight::NORMAL))
                    .text_color(if disabled {
                        theme.text.disabled
                    } else {
                        theme.text.muted
                    })
                    .child(shortcut.clone()),
            );
        }

        row.into_any_element()
    })
    .disabled(disabled);

    if !disabled && let Some(cb) = on_select {
        popup_item = popup_item.on_click(move |window, cx| {
            cb(window, cx);
        });
    }

    popup_item
}

pub fn build_popup_menu(
    entries: &[ContextMenuEntry],
    previous_focus: Option<FocusHandle>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<PopupMenu> {
    let entries = entries.to_vec();
    PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
        menu = menu.min_w(px(CONTEXT_MENU_WIDTH));
        if let Some(focus) = previous_focus {
            menu = menu.action_context(focus);
        }

        for entry in entries {
            menu = match entry {
                ContextMenuEntry::Separator => menu.separator(),
                ContextMenuEntry::Item(item) => menu.item(build_popup_menu_item(item)),
            };
        }

        menu
    })
}

pub fn render_context_menu_overlay(
    state: &ContextMenuState,
    viewport: Size<Pixels>,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> Option<AnyElement> {
    if !state.is_open {
        return None;
    }
    let menu = state.menu.as_ref()?.clone();

    let on_dismiss = Rc::new(on_dismiss);
    let on_dismiss_left = Rc::clone(&on_dismiss);
    let on_dismiss_right = Rc::clone(&on_dismiss);

    let backdrop = div()
        .id("orbit-context-menu-backdrop")
        .absolute()
        .inset_0()
        .occlude()
        .on_mouse_move(|_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            on_dismiss_left(window, cx);
        })
        .on_mouse_down(MouseButton::Right, move |_, window, cx| {
            cx.stop_propagation();
            on_dismiss_right(window, cx);
        });

    #[cfg(test)]
    let backdrop = {
        use crate::test_harness::TestSupportExt as _;
        backdrop.test_support()
    };

    Some(
        deferred(
            div()
                .id("orbit-context-menu-overlay")
                .absolute()
                .inset_0()
                .w(viewport.width)
                .h(viewport.height)
                .on_mouse_move(|_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(backdrop)
                .child(
                    anchored()
                        .position(state.anchor)
                        .snap_to_window_with_margin(px(CONTEXT_MENU_VIEWPORT_MARGIN))
                        .child(menu),
                ),
        )
        .with_priority(CONTEXT_MENU_OVERLAY_PRIORITY)
        .into_any_element(),
    )
}

#[cfg(test)]
#[path = "../tests/context_menu.rs"]
mod tests;
