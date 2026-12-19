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
