use std::collections::{HashMap, HashSet};

use super::*;

#[test]
fn test_shortcut_definitions_have_unique_ids_and_defaults() {
    let mut ids = HashSet::new();
    let mut defaults = HashSet::new();

    for def in ORBIT_SHORTCUT_DEFINITIONS {
        assert!(
            ids.insert(def.id),
            "duplicate shortcut definition id: {}",
            def.id
        );
        assert!(
            !def.default_binding.trim().is_empty(),
            "shortcut {} must have a non-empty default binding",
            def.id
        );
        assert!(
            defaults.insert(def.default_binding),
            "duplicate default binding {} on {}",
            def.default_binding,
            def.id
        );
    }
}

#[test]
fn test_shortcut_conflict_detection_identifies_duplicate_bindings() {
    let overrides = HashMap::new();

    // "ctrl-b" is the default for toggle_sidebar, so assigning it to open_settings conflicts.
    let conflict = detect_shortcut_conflict("open_settings", "Ctrl + B", &overrides);
    assert_eq!(conflict.map(|d| d.id), Some("toggle_sidebar"));

    // Assigning the same action's own binding does not conflict with itself.
    assert!(detect_shortcut_conflict("toggle_sidebar", "ctrl-b", &overrides).is_none());

    // An unused binding has no conflict.
    assert!(detect_shortcut_conflict("open_settings", "ctrl-shift-o", &overrides).is_none());
}

#[test]
fn test_shortcut_override_and_reset_falls_back_to_default() {
    let mut overrides = HashMap::new();
    assert_eq!(
        resolve_shortcut_binding("open_command_palette", &overrides).as_deref(),
        Some("ctrl-k")
    );

    overrides.insert(
        "open_command_palette".to_string(),
        "Ctrl + Shift + P".to_string(),
    );
    assert_eq!(
        resolve_shortcut_binding("open_command_palette", &overrides).as_deref(),
        Some("ctrl-shift-p")
    );

    // Clearing the override falls back to default.
    overrides.remove("open_command_palette");
    assert_eq!(
        resolve_shortcut_binding("open_command_palette", &overrides).as_deref(),
        Some("ctrl-k")
    );
}

#[test]
fn test_command_palette_tab_bindings_not_in_user_definitions() {
    assert_eq!(COMMAND_PALETTE_KEY_CONTEXT, "CommandPalette");
    assert!(ORBIT_SHORTCUT_DEFINITIONS.iter().all(|def| {
        def.default_binding != "tab"
            && def.default_binding != "shift-tab"
            && def.context != Some(COMMAND_PALETTE_KEY_CONTEXT)
    }));
}

#[test]
fn test_format_captured_keystroke_ignores_bare_modifiers_and_empty_key() {
    for raw in ["control", "shift", "alt", "cmd", ""] {
        let ks = gpui::Keystroke {
            key: raw.to_string(),
            ..Default::default()
        };
        assert_eq!(
            format_captured_keystroke(&ks),
            ShortcutCaptureOutcome::Ignore,
            "expected bare modifier or empty key {raw:?} to be ignored"
        );
    }
}

#[test]
fn test_format_captured_keystroke_cancels_on_unmodified_escape() {
    let bare_escape = gpui::Keystroke::parse("escape").expect("valid escape keystroke");
    assert_eq!(
        format_captured_keystroke(&bare_escape),
        ShortcutCaptureOutcome::Cancel
    );

    let ctrl_escape = gpui::Keystroke::parse("ctrl-escape").expect("valid ctrl-escape keystroke");
    assert_eq!(
        format_captured_keystroke(&ctrl_escape),
        ShortcutCaptureOutcome::Captured("ctrl-escape".to_string())
    );
}

#[test]
fn test_format_captured_keystroke_captures_single_keys_and_combinations() {
    let single = gpui::Keystroke::parse("k").expect("valid k keystroke");
    assert_eq!(
        format_captured_keystroke(&single),
        ShortcutCaptureOutcome::Captured("k".to_string())
    );

    let ctrl_shift_k = gpui::Keystroke::parse("ctrl-shift-k").expect("valid ctrl-shift-k");
    assert_eq!(
        format_captured_keystroke(&ctrl_shift_k),
        ShortcutCaptureOutcome::Captured("ctrl-shift-k".to_string())
    );

    let ctrl_alt_f2 = gpui::Keystroke::parse("ctrl-alt-f2").expect("valid ctrl-alt-f2");
    assert_eq!(
        format_captured_keystroke(&ctrl_alt_f2),
        ShortcutCaptureOutcome::Captured("ctrl-alt-f2".to_string())
    );

    let ctrl_dash = gpui::Keystroke::parse("ctrl--").expect("valid ctrl--");
    assert_eq!(
        format_captured_keystroke(&ctrl_dash),
        ShortcutCaptureOutcome::Captured("ctrl--".to_string())
    );
    assert_eq!(normalize_shortcut_binding("ctrl--"), "ctrl--");
}
