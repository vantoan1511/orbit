use super::*;

#[test]
fn test_determine_window_close_action_matrix() {
    // Only hides when close_to_tray is enabled, tray is available, and not force_quit
    assert_eq!(
        determine_window_close_action(true, true, false),
        WindowCloseAction::HideToTray
    );

    // Force quit always exits
    assert_eq!(
        determine_window_close_action(true, true, true),
        WindowCloseAction::ExitApplication
    );

    // Tray unavailable always exits to prevent unrecoverable hidden process
    assert_eq!(
        determine_window_close_action(true, false, false),
        WindowCloseAction::ExitApplication
    );

    // Setting disabled always exits
    assert_eq!(
        determine_window_close_action(false, true, false),
        WindowCloseAction::ExitApplication
    );
    assert_eq!(
        determine_window_close_action(false, false, false),
        WindowCloseAction::ExitApplication
    );
}

#[test]
fn test_is_hidden_launch_flags() {
    assert!(is_hidden_launch(["orbit.exe", "--hidden"]));
    assert!(is_hidden_launch(["orbit.exe", "--minimized"]));
    assert!(is_hidden_launch(["orbit.exe", "--foo", "--hidden"]));
    assert!(!is_hidden_launch(["orbit.exe"]));
    assert!(!is_hidden_launch(["orbit.exe", "--version"]));
    assert!(!is_hidden_launch(Vec::<&str>::new()));
}

#[test]
fn test_tray_labels_dev_vs_prod() {
    assert_eq!(tray_tooltip_label_for(true), "Orbit [Dev]");
    assert_eq!(tray_tooltip_label_for(false), "Orbit");
    assert_eq!(tray_open_item_label_for(true), "Open Orbit [Dev]");
    assert_eq!(tray_open_item_label_for(false), "Open Orbit");
}

#[test]
fn test_embedded_tray_icon_decodes_valid_rgba() {
    let (rgba, width, height) = decode_embedded_tray_icon().unwrap();
    assert!(width > 0 && height > 0);
    assert_eq!(rgba.len(), (width * height * 4) as usize);
}

#[test]
fn test_should_show_window_initially_matrix() {
    // Normal launch always shows the window regardless of tray state
    assert!(should_show_window_initially(false, true));
    assert!(should_show_window_initially(false, false));

    // Hidden launch only stays hidden when the tray icon is actually registered
    assert!(!should_show_window_initially(true, true));
    assert!(should_show_window_initially(true, false));
}

#[test]
fn test_win32_tray_show_hide_avoids_synchronous_app_borrow_reentrancy() {
    let tray_src = include_str!("../tray.rs");
    assert!(
        tray_src.contains("ShowWindowAsync("),
        "hide/restore must use ShowWindowAsync to avoid synchronous WndProc re-entrancy"
    );
    assert!(
        !tray_src.contains("ShowWindow("),
        "hide/restore must not call synchronous ShowWindow while GPUI borrows App"
    );
    assert!(
        !tray_src.contains("SetForegroundWindow("),
        "restore_window_from_tray must delegate foreground activation to window.activate_window()"
    );
}

#[test]
fn test_tray_quit_delegates_window_teardown_to_app_quit() {
    let main_src = include_str!("../main.rs");
    let start = main_src
        .find("crate::tray::TrayCommand::QuitApplication => {")
        .expect("QuitApplication match arm must exist in main.rs");
    let after_start = &main_src[start..];
    let end = after_start
        .find("break;")
        .expect("QuitApplication match arm must end with break;");
    let quit_arm = &after_start[..end];

    assert!(
        quit_arm.contains("force_quit_for_tray"),
        "QuitApplication must set force_quit_for_tray"
    );
    assert!(
        quit_arm.contains("cx.quit()"),
        "QuitApplication must call cx.quit()"
    );
    assert!(
        !quit_arm.contains("window.remove_window()"),
        "QuitApplication must not manually call window.remove_window() before cx.quit()"
    );
}
