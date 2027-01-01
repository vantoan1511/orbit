use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, App, Bounds, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, PathBuilder, Pixels, Point, Render, Rgba, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, point, prelude::*, px,
};
use lucide_icons::Icon;
use orbit_ui::{
    Button, ButtonSize, ButtonVariant, CommandGroup, CommandIndexPath, CommandItem, CommandList,
    CommandState, Popover, Tooltip,
};

use crate::components::context_menu::{ContextMenuEntry, ContextMenuItem};
use crate::icons::render_icon;
use crate::navigation::{WorkspaceTab, WorkspaceView};
use crate::state::{TabDropPosition, WorkspaceTabsState};
use crate::theme::{OrbitTheme, apply_text_step, rgba_u8};

pub const TAB_BAR_HEIGHT: f32 = 36.0;
const FOLDER_TAB_TOP_INSET: f32 = 5.0;
const FOLDER_TAB_LEADING_GUTTER: f32 = 6.0;
const FOLDER_ARC_SEGMENTS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FolderTabMetrics {
    pub top_inset: f32,
    pub top_radius: f32,
    pub foot_radius: f32,
}

pub fn resolve_folder_tab_metrics(theme: &OrbitTheme) -> FolderTabMetrics {
    let roundness = theme.glass_config.sanitized().round_corners;
    let radius = orbit_ui::lerp(4.0, 12.0, roundness);
    FolderTabMetrics {
        top_inset: FOLDER_TAB_TOP_INSET,
        top_radius: radius,
        foot_radius: radius,
    }
}

pub fn should_show_tab_separator(
    index: usize,
    active_idx: Option<usize>,
    total_tabs: usize,
) -> bool {
    let next = index + 1;
    if next >= total_tabs {
        return false;
    }
    active_idx != Some(index) && active_idx != Some(next)
}

fn push_arc_points(
    out: &mut Vec<Point<Pixels>>,
    cx: f32,
    cy: f32,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
) {
    for i in 0..=FOLDER_ARC_SEGMENTS {
        let t = i as f32 / FOLDER_ARC_SEGMENTS as f32;
        let angle = start_angle + (end_angle - start_angle) * t;
        let next = point(
            px(cx + radius * angle.cos()),
            px(cy + radius * angle.sin()),
        );
        if let Some(&prev) = out.last()
            && (f32::from(prev.x) - f32::from(next.x)).abs() < 0.01
            && (f32::from(prev.y) - f32::from(next.y)).abs() < 0.01
        {
            continue;
        }
        out.push(next);
    }
}

/// Builds the continuous left-to-right folder silhouette contour for an active tab:
/// concave bottom-left flare -> convex top-left corner -> convex top-right corner
/// -> concave bottom-right flare.
pub fn build_folder_tab_contour_points(
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    metrics: FolderTabMetrics,
) -> Vec<Point<Pixels>> {
    let width = (right - left).max(0.0);
    let height = (bottom - top).max(0.0);
    if width < 2.0 || height < 2.0 {
        return Vec::new();
    }

    let top_inset = metrics.top_inset.clamp(0.0, (height - 2.0).max(0.0));
    let top_y = top + top_inset;
    let body_h = (bottom - top_y).max(1.0);

    // Clamp radii so the concave feet and convex crown never overlap even on narrow tabs.
    let foot_r = metrics
        .foot_radius
        .clamp(0.0, (width * 0.25).min(body_h * 0.48));
    let body_l = left + foot_r;
    let body_r = right - foot_r;
    let body_w = (body_r - body_l).max(0.0);
    let top_r = metrics
        .top_radius
        .clamp(0.0, (body_w * 0.45).min((body_h - foot_r).max(0.0)));

    let mut pts = Vec::with_capacity((FOLDER_ARC_SEGMENTS + 1) * 4);
    // 1. Bottom-left concave flare: (left, bottom) -> (body_l, bottom - foot_r)
    if foot_r > 0.25 {
        push_arc_points(&mut pts, left, bottom - foot_r, foot_r, FRAC_PI_2, 0.0);
    } else {
        pts.push(point(px(left), px(bottom)));
    }

    // 2. Top-left convex corner: (body_l, top_y + top_r) -> (body_l + top_r, top_y)
    if top_r > 0.25 {
        push_arc_points(
            &mut pts,
            body_l + top_r,
            top_y + top_r,
            top_r,
            PI,
            PI + FRAC_PI_2,
        );
    } else {
        pts.push(point(px(body_l), px(top_y)));
    }

    // 3. Top-right convex corner: (body_r - top_r, top_y) -> (body_r, top_y + top_r)
    if top_r > 0.25 {
        push_arc_points(
            &mut pts,
            body_r - top_r,
            top_y + top_r,
            top_r,
            PI + FRAC_PI_2,
            TAU,
        );
    } else {
        pts.push(point(px(body_r), px(top_y)));
    }

    // 4. Bottom-right concave flare: (body_r, bottom - foot_r) -> (right, bottom)
    if foot_r > 0.25 {
        push_arc_points(&mut pts, right, bottom - foot_r, foot_r, PI, FRAC_PI_2);
    } else {
        pts.push(point(px(right), px(bottom)));
    }

    pts
}

fn paint_folder_tab_chrome(
    bounds: Bounds<Pixels>,
    metrics: FolderTabMetrics,
    tray_bg: Rgba,
    active_surface: Rgba,
    border_color: Rgba,
    window: &mut Window,
) {
    let left = f32::from(bounds.left());
    let top = f32::from(bounds.top());
    let right = f32::from(bounds.right());
    let bottom = f32::from(bounds.bottom());

    let contour = build_folder_tab_contour_points(left, top, right, bottom, metrics);
    if contour.len() < 2 {
        return;
    }

    // In opaque solid mode, painting the tray rect behind the opaque folder body avoids
    // any subpixel anti-aliasing seam along the shared curve. In translucent glass mode,
    // painting strictly disjoint regions prevents double-alpha darkening under the tab.
    if active_surface.a >= 0.999 {
        if tray_bg.a > 0.001 {
            let mut tray = PathBuilder::fill();
            tray.move_to(point(px(left), px(top)));
            tray.line_to(point(px(right), px(top)));
            tray.line_to(point(px(right), px(bottom)));
            tray.line_to(point(px(left), px(bottom)));
            tray.close();
            if let Ok(path) = tray.build() {
                window.paint_path(path, tray_bg);
            }
        }
    } else if tray_bg.a > 0.001 {
        let mut complement = PathBuilder::fill();
        complement.move_to(point(px(left), px(top)));
        complement.line_to(point(px(right), px(top)));
        for &pt in contour.iter().rev() {
            complement.line_to(pt);
        }
        complement.close();
        if let Ok(path) = complement.build() {
            window.paint_path(path, tray_bg);
        }
    }

    if active_surface.a > 0.001 {
        let mut folder = PathBuilder::fill();
        for (idx, &pt) in contour.iter().enumerate() {
            if idx == 0 {
                folder.move_to(pt);
            } else {
                folder.line_to(pt);
            }
        }
        folder.close();
        if let Ok(path) = folder.build() {
            window.paint_path(path, active_surface);
        }
    }

    if border_color.a > 0.001 {
        let stroke_contour =
            build_folder_tab_contour_points(left, top, right, bottom - 0.5, metrics);
        if stroke_contour.len() >= 2 {
            let mut rim = PathBuilder::stroke(px(1.0));
            for (idx, &pt) in stroke_contour.iter().enumerate() {
                if idx == 0 {
                    rim.move_to(pt);
                } else {
                    rim.line_to(pt);
                }
            }
            if let Ok(path) = rim.build() {
                window.paint_path(path, border_color);
            }
        }
    }
}

/// Deterministic category-grouped catalog of picker entries so `Command`
/// `IndexPath { section, row }` resolves back to the exact `WorkspaceView`
/// even while `Command` filters locally.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerCategoryGroup {
    pub label: &'static str,
    pub views: Vec<WorkspaceView>,
}

pub fn build_picker_category_groups(views: &[WorkspaceView]) -> Vec<PickerCategoryGroup> {
    let mut groups: Vec<PickerCategoryGroup> = Vec::new();
    for &view in views {
        let label = view.category().map(|c| c.label()).unwrap_or("Application");
        if let Some(group) = groups.iter_mut().find(|g| g.label == label) {
            group.views.push(view);
        } else {
            groups.push(PickerCategoryGroup {
                label,
                views: vec![view],
            });
        }
    }
    groups
}

pub fn resolve_picker_index_path(
    groups: &[PickerCategoryGroup],
    path: CommandIndexPath,
) -> Option<WorkspaceView> {
    groups.get(path.section)?.views.get(path.row).copied()
}

pub fn tab_icon_color(_tab: impl Into<WorkspaceTab>, is_active: bool, theme: &OrbitTheme) -> Rgba {
    let nav = theme.nav_selection();
    if is_active {
        nav.active_fg
    } else {
        nav.inactive_fg
    }
}

#[derive(Debug, Clone)]
pub struct TabItemPresentation {
    pub icon: Icon,
    pub icon_color: Rgba,
    pub text_color: Rgba,
    pub surface: Rgba,
    pub has_bottom_border: bool,
    pub has_top_accent_stripe: bool,
    pub close_always_visible: bool,
}

pub fn tab_item_presentation(
    tab: impl Into<WorkspaceTab>,
    is_active: bool,
    theme: &OrbitTheme,
) -> TabItemPresentation {
    let tab = tab.into();
    let icon = tab.icon();
    if is_active {
        TabItemPresentation {
            icon,
            icon_color: tab_icon_color(tab, true, theme),
            text_color: theme.text.primary,
            surface: theme.surface.bg_app,
            has_bottom_border: false,
            has_top_accent_stripe: false,
            close_always_visible: true,
        }
    } else {
        TabItemPresentation {
            icon,
            icon_color: theme.text.muted,
            text_color: theme.text.muted,
            surface: theme.surface.bg_sidebar,
            has_bottom_border: true,
            has_top_accent_stripe: false,
            close_always_visible: false,
        }
    }
}

pub fn tab_item_presentation_for_pane(
    tab: impl Into<WorkspaceTab>,
    is_active: bool,
    is_focused_pane: bool,
    dim_when_unfocused: bool,
    theme: &OrbitTheme,
) -> TabItemPresentation {
    let mut pres = tab_item_presentation(tab, is_active, theme);
    if is_active && dim_when_unfocused && !is_focused_pane {
        pres.icon_color = theme.text.muted;
        pres.text_color = theme.text.secondary;
    }
    pres
}

pub fn should_accept_tab_drag(source_pane_id: Option<u64>, target_pane_id: Option<u64>) -> bool {
    source_pane_id == target_pane_id
}

#[derive(Clone)]
pub struct DraggedWorkspaceTab {
    pub pane_id: Option<u64>,
    pub tab: WorkspaceTab,
    pub index: usize,
    pub label: String,
    pub icon: Icon,
    pub icon_color: Rgba,
    pub theme: OrbitTheme,
}

impl Render for DraggedWorkspaceTab {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .h(px(TAB_BAR_HEIGHT))
            .flex()
            .items_center()
            .gap_1p5()
            .bg(self.theme.surface.bg_card)
            .border_1()
            .border_color(self.theme.border.strong)
            .rounded(self.theme.style.radius_control)
            .shadow_md()
            .child(render_icon(self.icon, px(13.0), self.icon_color))
            .child(
                apply_text_step(div(), self.theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(self.theme.text.primary)
                    .child(self.label.clone()),
            )
    }
}

pub type TabActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type TabViewCallback = Rc<dyn Fn(WorkspaceView, &mut Window, &mut App)>;
pub type TabCallback = Rc<dyn Fn(WorkspaceTab, &mut Window, &mut App)>;
pub type TabContextMenuCallback =
    Rc<dyn Fn(WorkspaceTab, usize, Point<Pixels>, &mut Window, &mut App)>;
pub type TabDragStartCallback = Rc<dyn Fn(usize, &mut Window, &mut App)>;
pub type TabDragMoveCallback = Rc<dyn Fn(usize, TabDropPosition, &mut Window, &mut App)>;
pub type TabDropCallback = Rc<dyn Fn(usize, usize, TabDropPosition, &mut Window, &mut App)>;

#[derive(Clone)]
pub struct TabContextMenuCallbacks {
    pub on_move_left: TabCallback,
    pub on_move_right: TabCallback,
    pub on_close: TabCallback,
    pub on_close_others: TabCallback,
    pub on_close_right: TabCallback,
    pub on_close_all: TabActionCallback,
}

impl TabContextMenuCallbacks {
    pub fn noop() -> Self {
        Self {
            on_move_left: Rc::new(|_, _, _| {}),
            on_move_right: Rc::new(|_, _, _| {}),
            on_close: Rc::new(|_, _, _| {}),
            on_close_others: Rc::new(|_, _, _| {}),
            on_close_right: Rc::new(|_, _, _| {}),
            on_close_all: Rc::new(|_, _| {}),
        }
    }
}

pub fn build_tab_context_menu_entries(
    tab: impl Into<WorkspaceTab>,
    index: usize,
    total: usize,
    callbacks: &TabContextMenuCallbacks,
) -> Vec<ContextMenuEntry> {
    let tab = tab.into();
    let close_shortcut = if cfg!(target_os = "macos") {
        "⌘W"
    } else {
        "Ctrl+W"
    };
    let is_first = index == 0;
    let is_last = index + 1 >= total;
    let is_only = total <= 1;

    let on_move_left = callbacks.on_move_left.clone();
    let on_move_right = callbacks.on_move_right.clone();
    let on_close = callbacks.on_close.clone();
    let on_close_others = callbacks.on_close_others.clone();
    let on_close_right = callbacks.on_close_right.clone();
    let on_close_all = callbacks.on_close_all.clone();

    let tab_left = tab.clone();
    let tab_right = tab.clone();
    let tab_close = tab.clone();
    let tab_others = tab.clone();

    vec![
        ContextMenuEntry::Item(
            ContextMenuItem::new("move-left", "Move Tab Left")
                .icon(Icon::ArrowLeft)
                .disabled(is_first)
                .on_select(move |window, cx| on_move_left(tab_left.clone(), window, cx)),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("move-right", "Move Tab Right")
                .icon(Icon::ArrowRight)
                .disabled(is_last)
                .on_select(move |window, cx| on_move_right(tab_right.clone(), window, cx)),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("close", "Close Tab")
                .icon(Icon::X)
                .shortcut(close_shortcut)
                .on_select(move |window, cx| on_close(tab_close.clone(), window, cx)),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("close-others", "Close Others")
                .disabled(is_only)
                .on_select(move |window, cx| on_close_others(tab_others.clone(), window, cx)),
        ),
        ContextMenuEntry::Item(
            ContextMenuItem::new("close-right", "Close Tabs to the Right")
                .disabled(is_last)
                .on_select(move |window, cx| on_close_right(tab.clone(), window, cx)),
        ),
        ContextMenuEntry::Separator,
        ContextMenuEntry::Item(
            ContextMenuItem::new("close-all", "Close All")
                .danger(true)
                .on_select(move |window, cx| on_close_all(window, cx)),
        ),
    ]
}

pub fn compute_tab_drop_position(
    pointer_x: f32,
    bounds_left: f32,
    bounds_width: f32,
) -> TabDropPosition {
    let midpoint = bounds_left + bounds_width * 0.5;
    if pointer_x < midpoint {
        TabDropPosition::Before
    } else {
        TabDropPosition::After
    }
}

pub type TabPickerOpenChangeCallback = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

pub struct TabPickerPopoverProps<'a> {
    pub open: bool,
    pub command_state: &'a Entity<CommandState>,
    pub views: Vec<WorkspaceView>,
    pub on_open_change: TabPickerOpenChangeCallback,
    pub on_select_view: TabViewCallback,
    pub on_cancel: TabActionCallback,
}

#[derive(Clone)]
pub struct TabBarCallbacks {
    pub on_select: TabCallback,
    pub on_close: TabCallback,
    pub on_context_menu: TabContextMenuCallback,
    pub on_drag_start: TabDragStartCallback,
    pub on_drag_move: TabDragMoveCallback,
    pub on_drag_leave: TabActionCallback,
    pub on_drop: TabDropCallback,
    pub on_toggle_picker: TabActionCallback,
}

pub struct PaneTabBarOptions<'a> {
    pub id_prefix: &'a str,
    pub pane_id: Option<u64>,
    pub is_focused_pane: bool,
    pub dim_when_unfocused: bool,
    pub open_tabs: &'a [WorkspaceTab],
    pub active_tab: Option<&'a WorkspaceTab>,
    pub dirty_tabs: &'a [WorkspaceTab],
    pub dragging_index: Option<usize>,
    pub drop_target: Option<(usize, TabDropPosition)>,
    pub scroll_handle: &'a ScrollHandle,
    pub split_actions: Option<(TabActionCallback, TabActionCallback)>,
}

pub fn render_workspace_tab_bar(
    tabs: &mut WorkspaceTabsState,
    theme: &OrbitTheme,
    callbacks: TabBarCallbacks,
    picker_popover: Option<TabPickerPopoverProps<'_>>,
) -> AnyElement {
    let open_tabs = tabs.open_tabs().to_vec();
    let active_tab = tabs.active_tab();
    let active_idx = active_tab
        .as_ref()
        .and_then(|a| open_tabs.iter().position(|t| t == a));

    if tabs.pending_scroll_to_active {
        if let Some(idx) = active_idx {
            tabs.scroll_handle.scroll_to_item(idx);
        }
        tabs.pending_scroll_to_active = false;
    }

    render_pane_tab_bar(
        PaneTabBarOptions {
            id_prefix: "workspace",
            pane_id: None,
            is_focused_pane: true,
            dim_when_unfocused: false,
            open_tabs: &open_tabs,
            active_tab: active_tab.as_ref(),
            dirty_tabs: &[],
            dragging_index: tabs.dragging_index,
            drop_target: tabs.drop_target,
            scroll_handle: &tabs.scroll_handle,
            split_actions: None,
        },
        theme,
        callbacks,
        picker_popover,
    )
}

pub fn render_pane_tab_bar(
    opts: PaneTabBarOptions<'_>,
    theme: &OrbitTheme,
    callbacks: TabBarCallbacks,
    picker_popover: Option<TabPickerPopoverProps<'_>>,
) -> AnyElement {
    let id_prefix = opts.id_prefix;
    let target_pane_id = opts.pane_id;
    let open_tabs_len = opts.open_tabs.len();
    let active_idx = opts
        .active_tab
        .and_then(|a| opts.open_tabs.iter().position(|t| t == a));

    let scroll_handle = opts.scroll_handle.clone();
    let on_strip_drag_leave = callbacks.on_drag_leave.clone();
    let tray_bg = theme.surface.bg_sidebar;
    let tray_border = theme.border.default;
    let metrics = resolve_folder_tab_metrics(theme);

    let leading_gutter = div()
        .w(px(FOLDER_TAB_LEADING_GUTTER))
        .h(px(TAB_BAR_HEIGHT))
        .flex_shrink_0()
        .bg(tray_bg)
        .border_b_1()
        .border_color(tray_border);

    let mut strip = div()
        .id(SharedString::from(format!("{id_prefix}-tab-bar")))
        .flex_1()
        .min_w_0()
        .h(px(TAB_BAR_HEIGHT))
        .flex()
        .flex_row()
        .items_center()
        .overflow_x_scroll()
        .track_scroll(&scroll_handle)
        .child(leading_gutter);

    for (index, tab) in opts.open_tabs.iter().cloned().enumerate() {
        let is_active = active_idx == Some(index);
        let is_dirty = opts.dirty_tabs.contains(&tab);
        let show_separator = should_show_tab_separator(index, active_idx, open_tabs_len);
        strip = strip.child(render_tab_item(
            id_prefix,
            target_pane_id,
            tab,
            index,
            is_active,
            show_separator,
            is_dirty,
            opts.is_focused_pane,
            opts.dim_when_unfocused,
            opts.dragging_index == Some(index),
            opts.drop_target
                .and_then(|(idx, pos)| (idx == index).then_some(pos)),
            metrics,
            theme,
            &callbacks,
        ));
    }

    let mut trailing_spacer = div()
        .flex_1()
        .min_w(px(8.0))
        .h(px(TAB_BAR_HEIGHT))
        .bg(tray_bg)
        .border_b_1()
        .border_color(tray_border);
    if let Some(last_idx) = open_tabs_len.checked_sub(1) {
        let on_spacer_drag_move = callbacks.on_drag_move.clone();
        let on_spacer_drop = callbacks.on_drop.clone();
        trailing_spacer = trailing_spacer
            .on_drag_move::<DraggedWorkspaceTab>(move |event, window, cx| {
                if !should_accept_tab_drag(event.drag(cx).pane_id, target_pane_id) {
                    return;
                }
                if !event.bounds.contains(&event.event.position) {
                    return;
                }
                on_spacer_drag_move(last_idx, TabDropPosition::After, window, cx);
            })
            .on_drop::<DraggedWorkspaceTab>(move |dragged, window, cx| {
                if !should_accept_tab_drag(dragged.pane_id, target_pane_id) {
                    return;
                }
                on_spacer_drop(dragged.index, last_idx, TabDropPosition::After, window, cx);
            });
    }
    strip = strip.child(trailing_spacer);

    let new_tab_btn_id = SharedString::from(format!("{id_prefix}-new-tab-btn"));
    let new_tab_trigger = if let Some(picker) = picker_popover {
        let trigger_btn = Button::icon(
            new_tab_btn_id,
            render_icon(Icon::Plus, px(13.0), theme.text.secondary),
        )
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .tooltip(Tooltip::new("Open Tab"));
        let cmd_state = picker.command_state.clone();
        let views = picker.views;
        let theme_for_popover = theme.clone();
        let on_select_view = picker.on_select_view;
        let on_cancel = picker.on_cancel;
        let on_open_change = picker.on_open_change;
        let popover_id = SharedString::from(format!("{id_prefix}-picker-popover"));

        Popover::new(popover_id)
            .anchor(Anchor::TopRight)
            .p_0()
            .overlay_closable(true)
            .open(picker.open)
            .on_open_change(move |open, window, cx| {
                on_open_change(open, window, cx);
            })
            .trigger(trigger_btn)
            .content(move |_state, _window, _cx| {
                render_tab_picker_command(
                    &cmd_state,
                    &views,
                    &theme_for_popover,
                    on_select_view.clone(),
                    on_cancel.clone(),
                )
            })
            .into_any_element()
    } else {
        let on_toggle_picker = callbacks.on_toggle_picker.clone();
        Button::icon(
            new_tab_btn_id,
            render_icon(Icon::Plus, px(13.0), theme.text.secondary),
        )
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .tooltip(Tooltip::new("Open Tab"))
        .on_click(move |_, window, cx| {
            on_toggle_picker(window, cx);
        })
        .into_any_element()
    };

    let mut suffix = div()
        .h(px(TAB_BAR_HEIGHT))
        .flex()
        .items_center()
        .flex_shrink_0()
        .gap_0p5()
        .px_1()
        .pt(px(FOLDER_TAB_TOP_INSET * 0.5))
        .bg(tray_bg)
        .border_b_1()
        .border_color(tray_border)
        .child(new_tab_trigger);

    if let Some((on_split_right, on_split_down)) = opts.split_actions {
        suffix = suffix
            .child(
                Button::icon(
                    SharedString::from(format!("{id_prefix}-split-right")),
                    render_icon(Icon::PanelRight, px(13.0), theme.text.secondary),
                )
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .tooltip(Tooltip::new("Split Right (Ctrl+\\)"))
                .on_click(move |_, window, cx| {
                    on_split_right(window, cx);
                }),
            )
            .child(
                Button::icon(
                    SharedString::from(format!("{id_prefix}-split-down")),
                    render_icon(Icon::PanelBottom, px(13.0), theme.text.secondary),
                )
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .tooltip(Tooltip::new("Split Down (Ctrl+Shift+\\)"))
                .on_click(move |_, window, cx| {
                    on_split_down(window, cx);
                }),
            );
    }

    // Do not paint a bar-level background or bottom border so the active folder tab
    // blends seamlessly with the content canvas beneath without double-alpha tinting.
    let bar = div()
        .w_full()
        .h(px(TAB_BAR_HEIGHT))
        .flex()
        .flex_row()
        .items_center()
        .child(strip)
        .child(suffix);

    div()
        .id(SharedString::from(format!("{id_prefix}-tab-bar-container")))
        .w_full()
        .flex_shrink_0()
        .on_drag_move::<DraggedWorkspaceTab>(move |event, window, cx| {
            if !should_accept_tab_drag(event.drag(cx).pane_id, target_pane_id) {
                return;
            }
            if !event.bounds.contains(&event.event.position) {
                on_strip_drag_leave(window, cx);
            }
        })
        .child(bar)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_tab_item(
    id_prefix: &str,
    pane_id: Option<u64>,
    tab: WorkspaceTab,
    index: usize,
    is_active: bool,
    show_separator: bool,
    is_dirty: bool,
    is_focused_pane: bool,
    dim_when_unfocused: bool,
    is_being_dragged: bool,
    drop_pos: Option<TabDropPosition>,
    metrics: FolderTabMetrics,
    theme: &OrbitTheme,
    callbacks: &TabBarCallbacks,
) -> AnyElement {
    let pres = tab_item_presentation_for_pane(
        tab.clone(),
        is_active,
        is_focused_pane,
        dim_when_unfocused,
        theme,
    );
    let id_slug = tab.tab_id();
    let label = tab.label();
    let group_name: SharedString = format!("{id_prefix}-tab-{id_slug}").into();
    let tab_elem_id: SharedString = format!("{id_prefix}-tab-item-{id_slug}").into();
    let close_id: SharedString = format!("{id_prefix}-tab-close-{id_slug}").into();

    let on_select = callbacks.on_select.clone();
    let on_close_middle = callbacks.on_close.clone();
    let on_close_btn = callbacks.on_close.clone();
    let on_context_menu = callbacks.on_context_menu.clone();
    let on_drag_start = callbacks.on_drag_start.clone();
    let on_drag_move = callbacks.on_drag_move.clone();
    let on_drop = callbacks.on_drop.clone();

    let drag_payload = DraggedWorkspaceTab {
        pane_id,
        tab: tab.clone(),
        index,
        label: label.clone(),
        icon: pres.icon,
        icon_color: pres.icon_color,
        theme: theme.clone(),
    };

    let close_hover_bg = if theme.style.is_translucent {
        if theme.is_dark {
            rgba_u8(255, 255, 255, 0.14)
        } else {
            rgba_u8(15, 23, 42, 0.10)
        }
    } else {
        theme.surface.bg_hover
    };

    let tab_for_close = tab.clone();
    let close_btn = div()
        .id(close_id)
        .ml_0p5()
        .flex_shrink_0()
        .when(!pres.close_always_visible, |el| {
            el.opacity(0.0)
                .group_hover(group_name.clone(), |s| s.opacity(1.0))
        })
        .on_mouse_down(MouseButton::Left, move |_event, window, cx| {
            cx.stop_propagation();
            on_close_btn(tab_for_close.clone(), window, cx);
        })
        .on_mouse_up(MouseButton::Left, |_event, _window, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .id(SharedString::from(format!(
                    "{id_prefix}-tab-close-btn-{id_slug}"
                )))
                .w(px(16.0))
                .h(px(16.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(close_hover_bg))
                .child(render_icon(Icon::X, px(11.0), theme.text.muted)),
        );

    let tab_content = div()
        .relative()
        .flex()
        .flex_row()
        .items_center()
        .gap_1p5()
        .child(render_icon(pres.icon, px(13.0), pres.icon_color))
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .font_weight(if is_active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .flex()
                .items_center()
                .gap_1p5()
                .text_color(pres.text_color)
                .child(label)
                .when(is_dirty, |el| {
                    el.child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded_full()
                            .bg(theme.semantic.warning.solid),
                    )
                }),
        )
        .child(close_btn);

    let tab_for_select = tab.clone();
    let tab_for_middle = tab.clone();
    let mut tab_el = div()
        .id(tab_elem_id)
        .group(group_name)
        .relative()
        .h(px(TAB_BAR_HEIGHT))
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .cursor_pointer();

    if is_active {
        let tray_bg = theme.surface.bg_sidebar;
        let active_surface = pres.surface;
        let border_color = theme.border.default;
        let folder_chrome = canvas(
            |_bounds, _window, _cx| {},
            move |bounds, _, window, _cx| {
                paint_folder_tab_chrome(
                    bounds,
                    metrics,
                    tray_bg,
                    active_surface,
                    border_color,
                    window,
                );
            },
        )
        .absolute()
        .inset_0();

        tab_el = tab_el
            .pl(px(metrics.foot_radius + 10.0))
            .pr(px(metrics.foot_radius + 6.0))
            .pt(px(metrics.top_inset))
            .child(folder_chrome)
            .child(tab_content);
    } else {
        let hover_pill_bg = if theme.style.is_translucent {
            if theme.is_dark {
                rgba_u8(255, 255, 255, 0.08)
            } else {
                rgba_u8(15, 23, 42, 0.06)
            }
        } else {
            theme.surface.bg_hover
        };
        let separator_color = if theme.is_dark {
            rgba_u8(255, 255, 255, 0.12)
        } else {
            rgba_u8(15, 23, 42, 0.12)
        };
        let hover_pill = div()
            .h(px(TAB_BAR_HEIGHT - metrics.top_inset - 3.0))
            .px_2p5()
            .rounded(px(metrics.top_radius.min(7.0)))
            .flex()
            .flex_row()
            .items_center()
            .hover(move |s| s.bg(hover_pill_bg))
            .child(tab_content);

        tab_el = tab_el
            .bg(pres.surface)
            .border_b_1()
            .border_color(theme.border.default)
            .px_1()
            .pt(px(metrics.top_inset))
            .pb(px(3.0))
            .child(hover_pill)
            .when(show_separator, |el| {
                el.child(
                    div()
                        .absolute()
                        .right_0()
                        .top(px(metrics.top_inset + 6.0))
                        .w(px(1.0))
                        .h(px(14.0))
                        .bg(separator_color),
                )
            });
    }

    tab_el = tab_el
        .when(is_being_dragged, |el| el.opacity(0.45))
        .on_click(move |_event, window, cx| {
            on_select(tab_for_select.clone(), window, cx);
        })
        .on_mouse_down(MouseButton::Middle, move |_event, window, cx| {
            cx.stop_propagation();
            on_close_middle(tab_for_middle.clone(), window, cx);
        })
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                on_context_menu(tab.clone(), index, event.position, window, cx);
            },
        )
        .on_drag(drag_payload, move |dragged, _position, window, cx| {
            on_drag_start(dragged.index, window, cx);
            cx.new(|_| dragged.clone())
        })
        .on_drag_move::<DraggedWorkspaceTab>(move |event, window, cx| {
            if !should_accept_tab_drag(event.drag(cx).pane_id, pane_id) {
                return;
            }
            if !event.bounds.contains(&event.event.position) {
                return;
            }
            let pos = compute_tab_drop_position(
                f32::from(event.event.position.x),
                f32::from(event.bounds.left()),
                f32::from(event.bounds.size.width),
            );
            on_drag_move(index, pos, window, cx);
        })
        .on_drop::<DraggedWorkspaceTab>(move |dragged, window, cx| {
            if !should_accept_tab_drag(dragged.pane_id, pane_id) {
                return;
            }
            let pos = drop_pos.unwrap_or(TabDropPosition::Before);
            on_drop(dragged.index, index, pos, window, cx);
        });

    if let Some(pos) = drop_pos {
        let indicator = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(2.0))
            .bg(theme.accent.accent);
        tab_el = tab_el.child(match pos {
            TabDropPosition::Before if index > 0 => indicator.left(px(-2.0)),
            TabDropPosition::Before => indicator.left_0(),
            TabDropPosition::After => indicator.right(px(-2.0)),
        });
    }

    tab_el.into_any_element()
}

pub const fn picker_popover_top_offset(top_offset: Pixels) -> Pixels {
    top_offset
}

pub fn render_tab_picker_command(
    command_state: &Entity<CommandState>,
    views: &[WorkspaceView],
    theme: &OrbitTheme,
    on_select_view: TabViewCallback,
    on_cancel: TabActionCallback,
) -> AnyElement {
    let groups = build_picker_category_groups(views);
    let groups_for_confirm = groups.clone();
    let mut command = CommandList::new(command_state)
        .w(px(340.0))
        .bordered(false)
        .placeholder("Filter workspace views...")
        .max_h(px(320.0))
        .on_confirm(move |path, window, cx| {
            if let Some(view) = resolve_picker_index_path(&groups_for_confirm, path) {
                on_select_view(view, window, cx);
            }
        })
        .on_cancel(move |window, cx| {
            on_cancel(window, cx);
        });

    let size_xs = theme.typography.size_xs;
    let text_primary = theme.text.primary;
    let text_muted = theme.text.muted;

    for group in groups {
        let group_label = group.label;
        let mut cmd_group = CommandGroup::new().label(group_label);
        for view in group.views {
            let icon = view.icon();
            let icon_color = tab_icon_color(view, true, theme);
            let label = view.label();
            cmd_group = cmd_group.item(
                CommandItem::new()
                    .label(label)
                    .keywords([group_label, view.id()])
                    .child(move |_window, _cx| {
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(render_icon(icon, px(14.0), icon_color))
                                    .child(
                                        apply_text_step(div(), size_xs)
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(text_primary)
                                            .truncate()
                                            .child(label),
                                    ),
                            )
                            .child(
                                apply_text_step(div(), size_xs)
                                    .text_color(text_muted)
                                    .flex_shrink_0()
                                    .child(group_label),
                            )
                            .into_any_element()
                    }),
            );
        }
        command = command.group(cmd_group);
    }

    command.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{AccentColor, SemanticColorsPreference, ThemeMode, UiStyle};

    fn find_item<'a>(entries: &'a [ContextMenuEntry], id: &str) -> &'a ContextMenuItem {
        entries
            .iter()
            .find_map(|e| match e {
                ContextMenuEntry::Item(it) if it.id.as_ref() == id => Some(it),
                _ => None,
            })
            .expect("expected context menu item")
    }

    #[test]
    fn test_tab_item_presentation_uses_seamless_bg_app_and_no_bottom_border_on_active() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let theme = OrbitTheme::resolve(
                mode,
                UiStyle::Flat,
                AccentColor::default(),
                SemanticColorsPreference::default(),
                gpui::WindowAppearance::Dark,
            );
            let active = tab_item_presentation(WorkspaceView::Deployments, true, &theme);
            assert_eq!(active.surface, theme.surface.bg_app);
            assert!(!active.has_bottom_border);
            assert!(!active.has_top_accent_stripe);
            assert!(active.close_always_visible);
            assert_eq!(active.text_color, theme.text.primary);
            assert_eq!(active.icon_color, theme.text.primary);

            let inactive = tab_item_presentation(WorkspaceView::Deployments, false, &theme);
            assert_eq!(inactive.surface, theme.surface.bg_sidebar);
            assert!(inactive.has_bottom_border);
            assert!(!inactive.has_top_accent_stripe);
            assert!(!inactive.close_always_visible);
            assert_eq!(inactive.icon_color, theme.text.muted);

            for view in [
                WorkspaceView::Deployments,
                WorkspaceView::Pods,
                WorkspaceView::Overview,
            ] {
                assert_eq!(tab_icon_color(view, true, &theme), theme.text.primary);
                assert_eq!(tab_icon_color(view, false, &theme), theme.text.muted);
            }
        }
    }

    #[test]
    fn test_build_tab_context_menu_entries_enables_disables_by_position_and_count() {
        let callbacks = TabContextMenuCallbacks::noop();
        let first_of_three = build_tab_context_menu_entries(WorkspaceView::Overview, 0, 3, &callbacks);

        assert!(find_item(&first_of_three, "move-left").disabled);
        assert!(!find_item(&first_of_three, "move-right").disabled);
        assert!(!find_item(&first_of_three, "close-others").disabled);
        assert!(!find_item(&first_of_three, "close-right").disabled);
        assert!(first_of_three
            .iter()
            .any(|e| matches!(e, ContextMenuEntry::Separator)));

        let last_of_three = build_tab_context_menu_entries(WorkspaceView::Nodes, 2, 3, &callbacks);
        assert!(!find_item(&last_of_three, "move-left").disabled);
        assert!(find_item(&last_of_three, "move-right").disabled);
        assert!(!find_item(&last_of_three, "close-others").disabled);
        assert!(find_item(&last_of_three, "close-right").disabled);

        let single = build_tab_context_menu_entries(WorkspaceView::Overview, 0, 1, &callbacks);
        assert!(find_item(&single, "move-left").disabled);
        assert!(find_item(&single, "move-right").disabled);
        assert!(find_item(&single, "close-others").disabled);
        assert!(find_item(&single, "close-right").disabled);
    }

    #[test]
    fn test_tab_picker_top_offset_matches_supplied_value() {
        assert_eq!(picker_popover_top_offset(px(116.0)), px(116.0));
        assert_eq!(picker_popover_top_offset(px(82.0)), px(82.0));
    }

    #[test]
    fn test_tab_item_presentation_for_dynamic_logs_tab() {
        use crate::navigation::LogsTabTarget;

        let target = LogsTabTarget {
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
        };
        let tab = WorkspaceTab::Logs(target.clone());
        assert_eq!(tab.label(), "Logs of api");
        assert_eq!(tab.tab_id(), "logs:Deployment:default:api");

        let theme = OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::default(),
            SemanticColorsPreference::default(),
            gpui::WindowAppearance::Dark,
        );
        let active = tab_item_presentation(tab.clone(), true, &theme);
        assert_eq!(active.surface, theme.surface.bg_app);
        assert!(!active.has_bottom_border);
        assert!(!active.has_top_accent_stripe);
        assert!(active.close_always_visible);
        assert_eq!(active.icon_color, theme.text.primary);

        let inactive = tab_item_presentation(tab, false, &theme);
        assert_eq!(inactive.surface, theme.surface.bg_sidebar);
        assert!(inactive.has_bottom_border);
        assert_eq!(inactive.icon_color, theme.text.muted);
    }

    #[test]
    fn test_compute_tab_drop_position_splits_at_midpoint() {
        assert_eq!(
            compute_tab_drop_position(110.0, 100.0, 80.0),
            TabDropPosition::Before
        );
        assert_eq!(
            compute_tab_drop_position(139.9, 100.0, 80.0),
            TabDropPosition::Before
        );
        assert_eq!(
            compute_tab_drop_position(140.0, 100.0, 80.0),
            TabDropPosition::After
        );
        assert_eq!(
            compute_tab_drop_position(179.0, 100.0, 80.0),
            TabDropPosition::After
        );
    }

    #[test]
    fn test_build_picker_category_groups_preserves_category_order_and_all_views() {
        let views = vec![
            WorkspaceView::Pods,
            WorkspaceView::Deployments,
            WorkspaceView::Services,
            WorkspaceView::Pods,
            WorkspaceView::CustomResourceDefinitions,
        ];
        let groups = build_picker_category_groups(&views);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].label, "Workloads");
        assert_eq!(
            groups[0].views,
            vec![
                WorkspaceView::Pods,
                WorkspaceView::Deployments,
                WorkspaceView::Pods
            ]
        );
        assert_eq!(groups[1].label, "Network");
        assert_eq!(groups[1].views, vec![WorkspaceView::Services]);
        assert_eq!(groups[2].label, "Application");
        assert_eq!(
            groups[2].views,
            vec![WorkspaceView::CustomResourceDefinitions]
        );
    }

    #[test]
    fn test_resolve_picker_index_path_maps_section_and_row_to_workspace_view() {
        let views = vec![
            WorkspaceView::Pods,
            WorkspaceView::Deployments,
            WorkspaceView::Services,
            WorkspaceView::Ingresses,
        ];
        let groups = build_picker_category_groups(&views);
        assert_eq!(
            resolve_picker_index_path(&groups, CommandIndexPath::new(0, 0)),
            Some(WorkspaceView::Pods)
        );
        assert_eq!(
            resolve_picker_index_path(&groups, CommandIndexPath::new(0, 1)),
            Some(WorkspaceView::Deployments)
        );
        assert_eq!(
            resolve_picker_index_path(&groups, CommandIndexPath::new(1, 1)),
            Some(WorkspaceView::Ingresses)
        );
        assert_eq!(
            resolve_picker_index_path(&groups, CommandIndexPath::new(0, 2)),
            None
        );
        assert_eq!(
            resolve_picker_index_path(&groups, CommandIndexPath::new(5, 0)),
            None
        );
    }

    #[test]
    fn test_tab_item_presentation_for_pane_dims_unfocused_active_tab_monochrome() {
        let theme = OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::default(),
            SemanticColorsPreference::default(),
            gpui::WindowAppearance::Dark,
        );
        let focused =
            tab_item_presentation_for_pane(WorkspaceView::Pods, true, true, true, &theme);
        assert_eq!(focused.text_color, theme.text.primary);
        assert_eq!(focused.icon_color, theme.text.primary);
        assert!(!focused.has_top_accent_stripe);

        let unfocused =
            tab_item_presentation_for_pane(WorkspaceView::Pods, true, false, true, &theme);
        assert_eq!(unfocused.text_color, theme.text.secondary);
        assert_eq!(unfocused.icon_color, theme.text.muted);
        assert!(!unfocused.has_top_accent_stripe);

        let single_pane =
            tab_item_presentation_for_pane(WorkspaceView::Pods, true, false, false, &theme);
        assert_eq!(single_pane.text_color, theme.text.primary);
        assert_eq!(single_pane.icon_color, theme.text.primary);
    }

    #[test]
    fn test_should_accept_tab_drag_isolates_panes() {
        assert!(should_accept_tab_drag(None, None));
        assert!(should_accept_tab_drag(Some(1), Some(1)));
        assert!(!should_accept_tab_drag(Some(1), Some(2)));
        assert!(!should_accept_tab_drag(Some(1), None));
        assert!(!should_accept_tab_drag(None, Some(1)));
    }

    #[test]
    fn test_folder_tab_metrics_scale_with_round_corners() {
        let mut theme = OrbitTheme::from_preset(crate::theme::ThemePreset::Midnight);
        theme.glass_config.round_corners = 0.0;
        let sharp = resolve_folder_tab_metrics(&theme);
        assert!((sharp.top_radius - 4.0).abs() < 0.01);
        assert!((sharp.foot_radius - 4.0).abs() < 0.01);

        theme.glass_config.round_corners = 0.5;
        let medium = resolve_folder_tab_metrics(&theme);
        assert!((medium.top_radius - 8.0).abs() < 0.01);
        assert!((medium.foot_radius - 8.0).abs() < 0.01);

        theme.glass_config.round_corners = 1.0;
        let lush = resolve_folder_tab_metrics(&theme);
        assert!((lush.top_radius - 12.0).abs() < 0.01);
        assert!((lush.foot_radius - 12.0).abs() < 0.01);
    }

    #[test]
    fn test_folder_tab_contour_flares_out_at_bottom_and_rounds_in_at_top() {
        let metrics = FolderTabMetrics {
            top_inset: 5.0,
            top_radius: 8.0,
            foot_radius: 8.0,
        };
        let pts = build_folder_tab_contour_points(10.0, 0.0, 150.0, 36.0, metrics);
        assert!(!pts.is_empty());

        let first = pts[0];
        let last = pts[pts.len() - 1];
        assert!((f32::from(first.x) - 10.0).abs() < 0.01);
        assert!((f32::from(first.y) - 36.0).abs() < 0.01);
        assert!((f32::from(last.x) - 150.0).abs() < 0.01);
        assert!((f32::from(last.y) - 36.0).abs() < 0.01);

        let min_y = pts.iter().map(|p| f32::from(p.y)).fold(f32::INFINITY, f32::min);
        assert!((min_y - 5.0).abs() < 0.01);
        // Every point must remain strictly inside the bounding box.
        for pt in &pts {
            let x = f32::from(pt.x);
            let y = f32::from(pt.y);
            assert!((9.99..=150.01).contains(&x));
            assert!((4.99..=36.01).contains(&y));
        }

        // Degenerate tiny/zero bounds return empty without panicking.
        assert!(build_folder_tab_contour_points(10.0, 0.0, 10.5, 36.0, metrics).is_empty());
        assert!(build_folder_tab_contour_points(10.0, 0.0, 150.0, 1.0, metrics).is_empty());
        // Narrow tab clamps radii cleanly without inverted x coordinates.
        let narrow = build_folder_tab_contour_points(0.0, 0.0, 20.0, 36.0, metrics);
        assert!(!narrow.is_empty());
        assert!(narrow.windows(2).all(|w| f32::from(w[0].x) <= f32::from(w[1].x) + 0.05));
    }

    #[test]
    fn test_should_show_tab_separator_only_between_adjacent_inactive_tabs() {
        // 4 tabs, index 2 active: [0] | [1]   (2 active)   [3]
        assert!(should_show_tab_separator(0, Some(2), 4));
        assert!(!should_show_tab_separator(1, Some(2), 4));
        assert!(!should_show_tab_separator(2, Some(2), 4));
        assert!(!should_show_tab_separator(3, Some(2), 4));
        // Single tab never shows a separator.
        assert!(!should_show_tab_separator(0, Some(0), 1));
    }
}
