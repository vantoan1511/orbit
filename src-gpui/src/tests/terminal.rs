use super::*;
use crate::components::terminal::{encode_paste_bytes, encode_terminal_keystroke};
use gpui::{Keystroke, Modifiers};

fn make_keystroke(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> Keystroke {
    Keystroke {
        modifiers,
        key: key.to_string(),
        key_char: key_char.map(ToString::to_string),
    }
}

#[test]
fn test_terminal_panel_state_open_close_resize_clamp() {
    let mut state = TerminalPanelState::default();
    assert!(!state.is_open);
    assert!(!state.is_maximized);
    assert_eq!(state.panel_height, DEFAULT_TERMINAL_PANEL_HEIGHT);

    // Clamp below minimum and above viewport - 140
    state.set_panel_height(50.0, 900.0);
    assert_eq!(state.panel_height, MIN_TERMINAL_PANEL_HEIGHT);

    state.set_panel_height(1200.0, 900.0);
    assert_eq!(state.panel_height, 760.0);

    // Maximize toggle
    state.set_panel_height(300.0, 900.0);
    assert_eq!(state.effective_height(900.0), 300.0);
    state.toggle_maximize();
    assert!(state.is_maximized);
    assert_eq!(state.effective_height(900.0), 760.0);
    state.toggle_maximize();
    assert!(!state.is_maximized);

    // Tab activation on close
    let id1 = state.create_local_session(None, 80, 24);
    let id2 = state.create_local_session(Some("pwsh".to_string()), 80, 24);
    let id3 = state.create_local_session(Some("bash".to_string()), 80, 24);
    assert_eq!(state.active_session_id.as_deref(), Some(id3.as_str()));

    assert!(state.remove_session(&id3));
    assert_eq!(state.active_session_id.as_deref(), Some(id2.as_str()));

    assert!(state.remove_session(&id2));
    assert_eq!(state.active_session_id.as_deref(), Some(id1.as_str()));

    assert!(state.remove_session(&id1));
    assert!(state.active_session_id.is_none());
}

#[test]
fn test_terminal_panel_apply_events_updates_vt100_screen() {
    let mut state = TerminalPanelState::default();
    let id = state.create_local_session(None, 80, 24);

    assert_eq!(
        state.active_session().map(|s| &s.status),
        Some(&TerminalSessionStatus::Connecting)
    );

    assert!(state.apply_started(&id, "pwsh".to_string()));
    assert_eq!(
        state.active_session().map(|s| &s.status),
        Some(&TerminalSessionStatus::Running)
    );
    assert_eq!(state.active_session().map(|s| s.title.as_str()), Some("pwsh"));

    assert!(state.apply_output(&id, b"\x1b[32mhello\x1b[0m\r\nworld"));
    let session = state.active_session().expect("active session");
    let screen = session.parser.screen();

    let cell_h = screen.cell(0, 0).expect("cell (0,0)");
    assert_eq!(cell_h.contents(), "h");
    assert_eq!(cell_h.fgcolor(), vt100::Color::Idx(2));

    let cell_w = screen.cell(1, 0).expect("cell (1,0)");
    assert_eq!(cell_w.contents(), "w");
    assert_eq!(cell_w.fgcolor(), vt100::Color::Default);

    assert!(state.apply_closed(&id, Some(0)));
    assert_eq!(
        state.active_session().map(|s| &s.status),
        Some(&TerminalSessionStatus::Exited(Some(0)))
    );

    assert!(state.apply_error(&id, "exec failed".to_string()));
    assert_eq!(
        state.active_session().map(|s| &s.status),
        Some(&TerminalSessionStatus::Error("exec failed".to_string()))
    );
}

#[test]
fn test_terminal_panel_close_pod_sessions_on_cluster_change() {
    let mut state = TerminalPanelState::default();
    let local_id = state.create_local_session(None, 80, 24);
    let pod_a = state.create_pod_session(
        "cluster-a".to_string(),
        "default".to_string(),
        "api-0".to_string(),
        None,
        80,
        24,
    );
    let pod_b = state.create_pod_session(
        "cluster-b".to_string(),
        "prod".to_string(),
        "web-1".to_string(),
        Some("app".to_string()),
        80,
        24,
    );

    let removed = state.close_pod_sessions_for_cluster(Some("cluster-a"));
    assert_eq!(removed, vec![pod_a]);
    assert_eq!(state.sessions.len(), 2);
    assert!(state.sessions.iter().any(|s| s.id == local_id));
    assert!(state.sessions.iter().any(|s| s.id == pod_b));

    let removed_all = state.close_pod_sessions_for_cluster(None);
    assert_eq!(removed_all, vec![pod_b]);
    assert_eq!(state.sessions.len(), 1);
    assert_eq!(state.sessions[0].id, local_id);
    assert_eq!(state.active_session_id.as_deref(), Some(local_id.as_str()));
}

#[test]
fn test_encode_keystroke_ctrl_arrows_tab_enter_utf8() {
    let none = Modifiers::default();
    let ctrl = Modifiers {
        control: true,
        ..Default::default()
    };

    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("c", None, ctrl), false),
        Some(vec![0x03])
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("d", None, ctrl), false),
        Some(vec![0x04])
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("tab", None, none), false),
        Some(b"\t".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("enter", None, none), false),
        Some(b"\r".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("backspace", None, none), false),
        Some(b"\x7f".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("escape", None, none), false),
        Some(b"\x1b".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("up", None, none), false),
        Some(b"\x1b[A".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("up", None, none), true),
        Some(b"\x1bOA".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("down", None, none), false),
        Some(b"\x1b[B".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("right", None, none), false),
        Some(b"\x1b[C".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("left", None, none), false),
        Some(b"\x1b[D".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("home", None, none), false),
        Some(b"\x1b[H".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("end", None, none), false),
        Some(b"\x1b[F".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("pageup", None, none), false),
        Some(b"\x1b[5~".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("pagedown", None, none), false),
        Some(b"\x1b[6~".to_vec())
    );
    assert_eq!(
        encode_terminal_keystroke(&make_keystroke("a", Some("é"), none), false),
        Some("é".as_bytes().to_vec())
    );

    assert_eq!(
        encode_paste_bytes("ls\r\npwd\n", false),
        b"ls\rpwd\r".to_vec()
    );
    assert_eq!(
        encode_paste_bytes("echo hi", true),
        b"\x1b[200~echo hi\x1b[201~".to_vec()
    );
}

#[test]
fn test_terminal_grid_dimensions_from_pixel_bounds() {
    assert_eq!(compute_terminal_grid_size(0.0, 0.0), (10, 2));
    assert_eq!(compute_terminal_grid_size(-50.0, 10.0), (10, 2));

    let (cols, rows) = compute_terminal_grid_size(800.0, 300.0);
    assert!((80..=120).contains(&cols), "unexpected cols: {cols}");
    assert!((14..=24).contains(&rows), "unexpected rows: {rows}");
}

#[test]
fn test_coalesce_screen_row_merges_adjacent_matching_style_cells() {
    use crate::components::terminal::coalesce_screen_row;
    use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle};
    use gpui::WindowAppearance;

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let mut parser = vt100::Parser::new(4, 20, 0);
    parser.process(b"\x1b[32mhello\x1b[1;31m!\x1b[0m ok");

    let runs = coalesce_screen_row(parser.screen(), 0, false, None, &theme);
    assert_eq!(runs.len(), 3, "expected 3 coalesced runs, got: {runs:?}");
    assert_eq!(runs[0].text, "hello");
    assert!(!runs[0].style.bold);
    assert_eq!(runs[1].text, "!");
    assert!(runs[1].style.bold);
    assert_eq!(runs[2].text, " ok");
    assert!(!runs[2].style.bold);
}

#[test]
fn test_resolve_ansi_color_handles_default_indexed_and_rgb() {
    use crate::components::terminal::resolve_ansi_color;
    use crate::theme::{
        AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle, rgba_u8,
    };
    use gpui::WindowAppearance;

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );

    assert_eq!(
        resolve_ansi_color(vt100::Color::Default, &theme, true),
        Some(theme.text.primary)
    );
    assert_eq!(resolve_ansi_color(vt100::Color::Default, &theme, false), None);

    // 16-color indexed
    assert!(resolve_ansi_color(vt100::Color::Idx(2), &theme, true).is_some());
    assert!(resolve_ansi_color(vt100::Color::Idx(15), &theme, true).is_some());

    // 256-color cube (idx 196 = pure red: r=5, g=0, b=0 -> 255, 0, 0)
    assert_eq!(
        resolve_ansi_color(vt100::Color::Idx(196), &theme, true),
        Some(rgba_u8(255, 0, 0, 1.0))
    );

    // Grayscale ramp (idx 232 -> rgb(8, 8, 8))
    assert_eq!(
        resolve_ansi_color(vt100::Color::Idx(232), &theme, true),
        Some(rgba_u8(8, 8, 8, 1.0))
    );

    // 24-bit RGB
    assert_eq!(
        resolve_ansi_color(vt100::Color::Rgb(12, 34, 56), &theme, true),
        Some(rgba_u8(12, 34, 56, 1.0))
    );
}

#[test]
fn test_extract_visible_screen_text_trims_trailing_spaces() {
    use crate::components::terminal::extract_visible_screen_text;

    let mut parser = vt100::Parser::new(5, 20, 0);
    parser.process(b"line one   \r\nline two\r\n");
    assert_eq!(extract_visible_screen_text(parser.screen()), "line one\nline two");
}

#[test]
fn test_terminal_selection_drag_lifecycle_and_click_clears() {
    let mut state = TerminalPanelState::default();
    state.create_local_session(None, 20, 6);

    let anchor = TerminalCellPos { row: 1, col: 4 };
    assert!(state.start_selection_drag(anchor));
    let sel = state
        .active_session()
        .and_then(|s| s.selection)
        .expect("selection started");
    assert!(sel.is_dragging);
    assert!(!sel.has_dragged);
    assert!(!sel.is_active());

    // Clicking without moving clears selection on mouse up.
    assert!(state.end_selection_drag());
    assert!(state.active_session().and_then(|s| s.selection).is_none());

    // Dragging backwards activates and orders bounds.
    assert!(state.start_selection_drag(anchor));
    assert!(state.update_selection_drag(TerminalCellPos { row: 0, col: 2 }));
    assert!(state.end_selection_drag());

    let sel = state
        .active_session()
        .and_then(|s| s.selection)
        .expect("active selection");
    assert!(!sel.is_dragging);
    assert!(sel.is_active());
    assert_eq!(
        sel.ordered_bounds(),
        (
            TerminalCellPos { row: 0, col: 2 },
            TerminalCellPos { row: 1, col: 4 }
        )
    );
    assert!(!sel.contains(0, 1));
    assert!(sel.contains(0, 2));
    assert!(sel.contains(0, 19));
    assert!(sel.contains(1, 0));
    assert!(sel.contains(1, 4));
    assert!(!sel.contains(1, 5));
}

#[test]
fn test_terminal_selection_select_all_and_invalidation_on_scroll_resize_clear() {
    use crate::components::terminal::extract_visible_screen_text;

    let mut state = TerminalPanelState::default();
    let id = state.create_local_session(None, 20, 4);
    state.apply_output(&id, b"1\r\n2\r\n3\r\n4\r\n5\r\n6");

    assert!(state.select_all_active());
    let sel = state
        .active_session()
        .and_then(|s| s.selection)
        .expect("select all");
    assert!(sel.is_active());
    assert!(!sel.is_dragging);
    assert_eq!(
        sel.ordered_bounds(),
        (
            TerminalCellPos { row: 0, col: 0 },
            TerminalCellPos { row: 3, col: 19 }
        )
    );

    // Scroll clears selection.
    assert!(state.scroll_active(1));
    assert!(state.active_session().and_then(|s| s.selection).is_none());

    // Resize clears selection.
    assert!(state.select_all_active());
    assert!(state.resize_session(&id, 24, 5));
    assert!(state.active_session().and_then(|s| s.selection).is_none());

    // Clear screen resets scrollback, clears selection, and empties screen.
    assert!(state.select_all_active());
    assert!(state.clear_active_screen());
    let session = state.active_session().expect("active session");
    assert!(session.selection.is_none());
    assert_eq!(session.scrollback_offset, 0);
    assert_eq!(extract_visible_screen_text(session.parser.screen()), "");
}

#[test]
fn test_point_to_terminal_cell_clamps_within_grid_bounds() {
    use crate::components::terminal::point_to_terminal_cell;
    use gpui::{Bounds, point, px, size};

    let bounds = Bounds {
        origin: point(px(10.0), px(20.0)),
        size: size(px(148.0), px(85.0)),
    };

    assert_eq!(
        point_to_terminal_cell(point(px(10.0), px(20.0)), bounds, 5, 20),
        Some(TerminalCellPos { row: 0, col: 0 })
    );
    assert_eq!(
        point_to_terminal_cell(
            point(
                px(10.0 + TERMINAL_CELL_WIDTH_PX * 3.5),
                px(20.0 + TERMINAL_CELL_HEIGHT_PX * 2.2)
            ),
            bounds,
            5,
            20
        ),
        Some(TerminalCellPos { row: 2, col: 3 })
    );
    // Negative and far out-of-bounds clamp to grid edges.
    assert_eq!(
        point_to_terminal_cell(point(px(-100.0), px(-50.0)), bounds, 5, 20),
        Some(TerminalCellPos { row: 0, col: 0 })
    );
    assert_eq!(
        point_to_terminal_cell(point(px(999.0), px(999.0)), bounds, 5, 20),
        Some(TerminalCellPos { row: 4, col: 19 })
    );
    // Zero-sized grid returns None.
    assert_eq!(
        point_to_terminal_cell(point(px(10.0), px(20.0)), bounds, 0, 20),
        None
    );
    assert_eq!(
        point_to_terminal_cell(point(px(10.0), px(20.0)), bounds, 5, 0),
        None
    );
}

#[test]
fn test_extract_selected_screen_text_single_and_multiline() {
    use crate::components::terminal::extract_selected_screen_text;

    let mut parser = vt100::Parser::new(4, 20, 0);
    parser.process(b"hello world   \r\nsecond line   \r\nthird");

    // Inactive single-click selection returns empty string.
    let inactive = TerminalSelection::new_drag(TerminalCellPos { row: 0, col: 2 });
    assert_eq!(extract_selected_screen_text(parser.screen(), inactive), "");

    // Single-line slice.
    let single = TerminalSelection {
        anchor: TerminalCellPos { row: 0, col: 6 },
        focus: TerminalCellPos { row: 0, col: 10 },
        is_dragging: false,
        has_dragged: true,
    };
    assert_eq!(
        extract_selected_screen_text(parser.screen(), single),
        "world"
    );

    // Reverse drag across multiple lines trims trailing whitespace on full/multi-line rows.
    let multiline = TerminalSelection {
        anchor: TerminalCellPos { row: 2, col: 4 },
        focus: TerminalCellPos { row: 0, col: 6 },
        is_dragging: false,
        has_dragged: true,
    };
    assert_eq!(
        extract_selected_screen_text(parser.screen(), multiline),
        "world\nsecond line\nthird"
    );
}

#[test]
fn test_coalesce_screen_row_applies_selection_background_and_preserves_trailing_selected_spaces() {
    use crate::components::terminal::coalesce_screen_row;
    use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle};
    use gpui::WindowAppearance;

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let mut parser = vt100::Parser::new(2, 10, 0);
    parser.process(b"abc");

    let selection = TerminalSelection {
        anchor: TerminalCellPos { row: 0, col: 1 },
        focus: TerminalCellPos { row: 0, col: 5 },
        is_dragging: false,
        has_dragged: true,
    };
    let runs = coalesce_screen_row(parser.screen(), 0, false, Some(selection), &theme);
    assert_eq!(runs.len(), 2, "expected 2 runs, got: {runs:?}");
    assert_eq!(runs[0].text, "a");
    assert!(!runs[0].style.is_selected);
    assert_eq!(runs[0].style.bg, None);
    assert_eq!(runs[1].text, "bc   ");
    assert!(runs[1].style.is_selected);
    assert_eq!(runs[1].style.bg, Some(theme.surface.selection));
}

#[test]
fn test_build_terminal_context_menu_entries_enables_disables_by_state() {
    use crate::components::context_menu::ContextMenuEntry;
    use crate::components::terminal::{
        TerminalContextMenuCallbacks, TerminalContextMenuState,
        build_terminal_context_menu_entries,
    };
    use std::rc::Rc;

    let noop = Rc::new(|_: &mut gpui::Window, _: &mut gpui::App| {});
    let callbacks = TerminalContextMenuCallbacks {
        on_copy: noop.clone(),
        on_copy_visible: noop.clone(),
        on_paste: noop.clone(),
        on_select_all: noop.clone(),
        on_clear: noop.clone(),
        on_send_interrupt: noop,
    };

    let disabled_entries = build_terminal_context_menu_entries(
        TerminalContextMenuState {
            has_selection: false,
            has_visible_output: false,
            can_write_input: false,
            has_clipboard_text: false,
        },
        &callbacks,
    );
    let disabled_map: std::collections::HashMap<String, bool> = disabled_entries
        .iter()
        .filter_map(|e| match e {
            ContextMenuEntry::Item(item) => Some((item.id.to_string(), item.disabled)),
            ContextMenuEntry::Separator => None,
        })
        .collect();
    assert_eq!(disabled_map.get("terminal-ctx-copy"), Some(&true));
    assert_eq!(disabled_map.get("terminal-ctx-copy-visible"), Some(&true));
    assert_eq!(disabled_map.get("terminal-ctx-paste"), Some(&true));
    assert_eq!(disabled_map.get("terminal-ctx-select-all"), Some(&true));
    assert_eq!(disabled_map.get("terminal-ctx-clear"), Some(&false));
    assert_eq!(disabled_map.get("terminal-ctx-interrupt"), Some(&true));

    let enabled_entries = build_terminal_context_menu_entries(
        TerminalContextMenuState {
            has_selection: true,
            has_visible_output: true,
            can_write_input: true,
            has_clipboard_text: true,
        },
        &callbacks,
    );
    assert!(
        enabled_entries.iter().all(|e| match e {
            ContextMenuEntry::Item(item) => !item.disabled,
            ContextMenuEntry::Separator => true,
        }),
        "expected all items enabled when state permits"
    );
}

#[test]
fn test_classify_terminal_shortcut_windows_linux_and_macos() {
    use crate::app::{TerminalShortcutAction, classify_terminal_shortcut};

    let ctrl = Modifiers {
        control: true,
        ..Default::default()
    };
    let ctrl_shift = Modifiers {
        control: true,
        shift: true,
        ..Default::default()
    };
    let cmd = Modifiers {
        platform: true,
        ..Default::default()
    };

    // Bubble toggle
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("`", None, ctrl), false, false),
        TerminalShortcutAction::BubbleToggle
    );
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("backquote", None, cmd), true, true),
        TerminalShortcutAction::BubbleToggle
    );

    // Non-macOS Ctrl+C smart behavior
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("c", None, ctrl), true, false),
        TerminalShortcutAction::CopySelection
    );
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("c", None, ctrl), false, false),
        TerminalShortcutAction::PassToPty
    );

    // Non-macOS Ctrl+Shift+C
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("c", None, ctrl_shift), true, false),
        TerminalShortcutAction::CopySelection
    );
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("c", None, ctrl_shift), false, false),
        TerminalShortcutAction::CopyVisible
    );

    // Non-macOS Ctrl+V & Ctrl+Shift+V
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("v", None, ctrl), false, false),
        TerminalShortcutAction::Paste
    );
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("v", None, ctrl_shift), false, false),
        TerminalShortcutAction::Paste
    );

    // macOS Cmd+C / Cmd+V / Ctrl+C
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("c", None, cmd), true, true),
        TerminalShortcutAction::CopySelection
    );
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("c", None, cmd), false, true),
        TerminalShortcutAction::CopyVisible
    );
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("v", None, cmd), false, true),
        TerminalShortcutAction::Paste
    );
    assert_eq!(
        classify_terminal_shortcut(&make_keystroke("c", None, ctrl), true, true),
        TerminalShortcutAction::PassToPty
    );
}
