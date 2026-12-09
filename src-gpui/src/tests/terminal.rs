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

    let runs = coalesce_screen_row(parser.screen(), 0, false, &theme);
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
