use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, FontWeight, MouseButton, Pixels, Point, Rgba, ScrollDelta, SharedString,
    Styled, canvas, div, prelude::*, px,
};
use lucide_icons::Icon;

use super::panel::{
    TerminalActionCallback, TerminalCellCallback, TerminalPointCallback, TerminalScrollCallback,
};
use crate::icons::render_icon;
use crate::state::{
    TERMINAL_CELL_HEIGHT_PX, TERMINAL_CELL_WIDTH_PX, TerminalCellPos, TerminalSelection,
    TerminalSessionStatus, TerminalSessionTab,
};
use crate::theme::{OrbitTheme, rgb_hex, rgba_u8};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerminalCellStyle {
    pub fg: Rgba,
    pub bg: Option<Rgba>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub is_cursor: bool,
    pub is_selected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TerminalStyledRun {
    pub text: String,
    pub style: TerminalCellStyle,
}

const ANSI_DARK_16: [u32; 16] = [
    0x18181b, // 0: black
    0xef4444, // 1: red
    0x22c55e, // 2: green
    0xeab308, // 3: yellow
    0x3b82f6, // 4: blue
    0xa855f7, // 5: magenta
    0x06b6d4, // 6: cyan
    0xd4d4d8, // 7: white
    0x71717a, // 8: bright black
    0xf87171, // 9: bright red
    0x4ade80, // 10: bright green
    0xfacc15, // 11: bright yellow
    0x60a5fa, // 12: bright blue
    0xc084fc, // 13: bright magenta
    0x22d3ee, // 14: bright cyan
    0xfafafa, // 15: bright white
];

const ANSI_LIGHT_16: [u32; 16] = [
    0x18181b, // 0: black
    0xdc2626, // 1: red
    0x16a34a, // 2: green
    0xca8a04, // 3: yellow
    0x2563eb, // 4: blue
    0x9333ea, // 5: magenta
    0x0891b2, // 6: cyan
    0x52525b, // 7: white
    0x71717a, // 8: bright black
    0xef4444, // 9: bright red
    0x22c55e, // 10: bright green
    0xeab308, // 11: bright yellow
    0x3b82f6, // 12: bright blue
    0xa855f7, // 13: bright magenta
    0x06b6d4, // 14: bright cyan
    0x09090b, // 15: bright white
];

pub fn resolve_ansi_color(color: vt100::Color, theme: &OrbitTheme, is_fg: bool) -> Option<Rgba> {
    match color {
        vt100::Color::Default => is_fg.then_some(theme.text.primary),
        vt100::Color::Idx(idx) => {
            if idx < 16 {
                let palette = if theme.is_dark {
                    &ANSI_DARK_16
                } else {
                    &ANSI_LIGHT_16
                };
                Some(rgb_hex(palette[usize::from(idx)]))
            } else if idx < 232 {
                const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
                let n = idx - 16;
                let r = LEVELS[usize::from(n / 36)];
                let g = LEVELS[usize::from((n % 36) / 6)];
                let b = LEVELS[usize::from(n % 6)];
                Some(rgba_u8(r, g, b, 1.0))
            } else {
                let v = 8u8.saturating_add((idx - 232).saturating_mul(10));
                Some(rgba_u8(v, v, v, 1.0))
            }
        }
        vt100::Color::Rgb(r, g, b) => Some(rgba_u8(r, g, b, 1.0)),
    }
}

pub fn point_to_terminal_cell(
    position: Point<Pixels>,
    grid_bounds: Bounds<Pixels>,
    rows: u16,
    cols: u16,
) -> Option<TerminalCellPos> {
    if rows == 0 || cols == 0 {
        return None;
    }
    let rel_x = f32::from(position.x) - f32::from(grid_bounds.origin.x);
    let rel_y = f32::from(position.y) - f32::from(grid_bounds.origin.y);
    let col = (rel_x / TERMINAL_CELL_WIDTH_PX)
        .floor()
        .clamp(0.0, f32::from(cols.saturating_sub(1))) as u16;
    let row = (rel_y / TERMINAL_CELL_HEIGHT_PX)
        .floor()
        .clamp(0.0, f32::from(rows.saturating_sub(1))) as u16;
    Some(TerminalCellPos { row, col })
}

pub fn extract_selected_screen_text(
    screen: &vt100::Screen,
    selection: TerminalSelection,
) -> String {
    if !selection.is_active() {
        return String::new();
    }
    let (rows, cols) = screen.size();
    if rows == 0 || cols == 0 {
        return String::new();
    }
    let (start, end) = selection.ordered_bounds();
    let max_row = rows.saturating_sub(1);
    let max_col = cols.saturating_sub(1);
    let start_row = start.row.min(max_row);
    let end_row = end.row.min(max_row);

    let mut lines = Vec::with_capacity(usize::from(end_row.saturating_sub(start_row)) + 1);
    for row in start_row..=end_row {
        let col_from = if row == start_row {
            start.col.min(max_col)
        } else {
            0
        };
        let col_to = if row == end_row {
            end.col.min(max_col)
        } else {
            max_col
        };
        let mut line = String::with_capacity(usize::from(col_to.saturating_sub(col_from)) + 1);
        for col in col_from..=col_to {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            let contents = cell.contents();
            if contents.is_empty() {
                line.push(' ');
            } else {
                line.push_str(&contents);
            }
        }
        if start_row != end_row || col_to == max_col {
            lines.push(line.trim_end().to_string());
        } else {
            lines.push(line);
        }
    }
    lines.join("\n")
}

pub fn coalesce_screen_row(
    screen: &vt100::Screen,
    row: u16,
    show_cursor: bool,
    selection: Option<TerminalSelection>,
    theme: &OrbitTheme,
) -> Vec<TerminalStyledRun> {
    let (_, cols) = screen.size();
    let cursor_pos = screen.cursor_position();
    let cursor_visible = show_cursor && !screen.hide_cursor() && screen.scrollback() == 0;

    let mut runs: Vec<TerminalStyledRun> = Vec::new();
    for col in 0..cols {
        let Some(cell) = screen.cell(row, col) else {
            continue;
        };
        if cell.is_wide_continuation() {
            continue;
        }

        let is_cursor = cursor_visible && cursor_pos == (row, col);
        let is_selected = !is_cursor && selection.is_some_and(|s| s.contains(row, col));
        let mut fg = resolve_ansi_color(cell.fgcolor(), theme, true).unwrap_or(theme.text.primary);
        let mut bg = resolve_ansi_color(cell.bgcolor(), theme, false);

        if cell.inverse() {
            let orig_bg = bg.unwrap_or(theme.surface.bg_app);
            bg = Some(fg);
            fg = orig_bg;
        }
        if is_selected {
            bg = Some(theme.surface.selection);
        }
        if is_cursor {
            fg = theme.surface.bg_app;
            bg = Some(theme.text.primary);
        }

        let style = TerminalCellStyle {
            fg,
            bg,
            bold: cell.bold(),
            italic: cell.italic(),
            underline: cell.underline(),
            is_cursor,
            is_selected,
        };

        let ch = cell.contents();
        let text_piece: &str = if ch.is_empty() { " " } else { &ch };

        if let Some(last) = runs.last_mut()
            && last.style == style
        {
            last.text.push_str(text_piece);
        } else {
            runs.push(TerminalStyledRun {
                text: text_piece.to_string(),
                style,
            });
        }
    }

    // Trim trailing unstyled whitespace so empty screen columns don't create unnecessary DOM/text runs
    while let Some(last) = runs.last_mut() {
        if last.style.bg.is_none()
            && !last.style.is_cursor
            && !last.style.is_selected
            && !last.style.underline
        {
            let trimmed_len = last.text.trim_end_matches(' ').len();
            last.text.truncate(trimmed_len);
            if last.text.is_empty() {
                runs.pop();
                continue;
            }
        }
        break;
    }

    runs
}

pub fn extract_visible_screen_text(screen: &vt100::Screen) -> String {
    let (rows, cols) = screen.size();
    let mut lines = Vec::with_capacity(usize::from(rows));
    for row in 0..rows {
        let mut line = String::with_capacity(usize::from(cols));
        for col in 0..cols {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            let contents = cell.contents();
            if contents.is_empty() {
                line.push(' ');
            } else {
                line.push_str(&contents);
            }
        }
        lines.push(line.trim_end().to_string());
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

pub struct TerminalViewportCallbacks {
    pub on_focus: TerminalActionCallback,
    pub on_scroll_wheel: TerminalScrollCallback,
    pub on_mouse_down_cell: TerminalCellCallback,
    pub on_mouse_move_cell: TerminalCellCallback,
    pub on_context_menu: TerminalPointCallback,
}

pub fn render_terminal_viewport(
    session: &TerminalSessionTab,
    is_focused: bool,
    grid_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    callbacks: TerminalViewportCallbacks,
    theme: &OrbitTheme,
) -> AnyElement {
    let screen = session.parser.screen();
    let (rows, cols) = screen.size();
    let mono_font = theme.typography.mono_font(FontWeight::NORMAL);

    let mut row_elements: Vec<AnyElement> = Vec::with_capacity(usize::from(rows));
    for row in 0..rows {
        let runs = coalesce_screen_row(screen, row, is_focused, session.selection, theme);
        let mut row_div = div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(TERMINAL_CELL_HEIGHT_PX))
            .w_full()
            .font(mono_font.clone())
            .text_size(px(12.0))
            .line_height(px(TERMINAL_CELL_HEIGHT_PX))
            .whitespace_nowrap();

        for run in runs {
            let mut span = div().text_color(run.style.fg).child(SharedString::from(run.text));
            if let Some(bg) = run.style.bg {
                span = span.bg(bg);
            }
            if run.style.bold {
                span = span.font_weight(FontWeight::BOLD);
            }
            if run.style.italic {
                span = span.italic();
            }
            if run.style.underline {
                span = span.underline();
            }
            row_div = row_div.child(span);
        }
        row_elements.push(row_div.into_any_element());
    }

    let status_banner: Option<AnyElement> = match &session.status {
        TerminalSessionStatus::Connecting => Some(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .py(px(4.0))
                .bg(theme.semantic.warning.soft)
                .border_b_1()
                .border_color(theme.border.subtle)
                .text_xs()
                .text_color(theme.semantic.warning.solid)
                .child(render_icon(
                    Icon::LoaderCircle,
                    px(12.0),
                    theme.semantic.warning.solid,
                ))
                .child("Connecting to terminal session...")
                .into_any_element(),
        ),
        TerminalSessionStatus::Error(msg) => Some(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .py(px(5.0))
                .bg(theme.semantic.danger.soft)
                .border_b_1()
                .border_color(theme.border.subtle)
                .text_xs()
                .text_color(theme.semantic.danger.solid)
                .child(render_icon(
                    Icon::TriangleAlert,
                    px(12.0),
                    theme.semantic.danger.solid,
                ))
                .child(SharedString::from(msg.clone()))
                .into_any_element(),
        ),
        TerminalSessionStatus::Exited(code) => {
            let label = match code {
                Some(c) => format!("Process exited with status {c}"),
                None => "Terminal session closed".to_string(),
            };
            Some(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .bg(theme.surface.bg_panel)
                    .border_b_1()
                    .border_color(theme.border.subtle)
                    .text_xs()
                    .text_color(theme.text.muted)
                    .child(render_icon(Icon::CircleCheck, px(12.0), theme.text.muted))
                    .child(SharedString::from(label))
                    .into_any_element(),
            )
        }
        TerminalSessionStatus::Running => None,
    };

    let on_focus = callbacks.on_focus;
    let on_scroll_wheel = callbacks.on_scroll_wheel;
    let on_mouse_down_cell = callbacks.on_mouse_down_cell;
    let on_mouse_move_cell = callbacks.on_mouse_move_cell;
    let on_context_menu = callbacks.on_context_menu;
    let is_dragging = session.selection.is_some_and(|s| s.is_dragging);
    let bounds_for_canvas = Rc::clone(&grid_bounds);
    let bounds_for_down = Rc::clone(&grid_bounds);
    let bounds_for_move = grid_bounds;

    let mut container = div()
        .id(SharedString::from(format!("terminal-viewport-{}", session.id)))
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(theme.surface.bg_app)
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_focus(window, cx);
        })
        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            on_context_menu(event.position, window, cx);
        })
        .on_scroll(move |event, window, cx| {
            let delta_lines = match event.delta {
                ScrollDelta::Lines(delta) => (delta.y * 3.0).round() as isize,
                ScrollDelta::Pixels(delta) => {
                    let y: f32 = delta.y.into();
                    (y / TERMINAL_CELL_HEIGHT_PX).round() as isize
                }
            };
            if delta_lines != 0 {
                on_scroll_wheel(delta_lines, window, cx);
            }
        });

    if let Some(banner) = status_banner {
        container = container.child(banner);
    }

    let bounds_tracker = canvas(
        move |bounds, _window, _cx| {
            bounds_for_canvas.set(Some(bounds));
        },
        |_bounds, (), _window, _cx| {},
    )
    .absolute()
    .inset_0();

    container
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .w_full()
                .px(px(8.0))
                .py(px(6.0))
                .overflow_hidden()
                .child(
                    div()
                        .id(SharedString::from(format!("terminal-grid-{}", session.id)))
                        .relative()
                        .flex()
                        .flex_col()
                        .w_full()
                        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                            if let Some(bounds) = bounds_for_down.get()
                                && let Some(cell) =
                                    point_to_terminal_cell(event.position, bounds, rows, cols)
                            {
                                on_mouse_down_cell(cell, window, cx);
                            }
                        })
                        .on_mouse_move(move |event, window, cx| {
                            if is_dragging
                                && let Some(bounds) = bounds_for_move.get()
                                && let Some(cell) =
                                    point_to_terminal_cell(event.position, bounds, rows, cols)
                            {
                                on_mouse_move_cell(cell, window, cx);
                            }
                        })
                        .child(bounds_tracker)
                        .children(row_elements),
                ),
        )
        .into_any_element()
}
