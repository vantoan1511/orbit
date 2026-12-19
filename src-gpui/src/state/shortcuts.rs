use std::collections::HashMap;

use gpui::{App, KeyBinding};

use crate::{
    CommandPaletteNextCategory, CommandPalettePrevCategory, OpenCommandPalette, OpenSettings,
    SplitPaneDown, SplitPaneRight, ToggleSidebar, ToggleTerminal,
};

pub const COMMAND_PALETTE_KEY_CONTEXT: &str = "CommandPalette";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutCategory {
    Navigation,
    Workspace,
    Terminal,
}

impl ShortcutCategory {
    pub const ALL: [Self; 3] = [Self::Navigation, Self::Workspace, Self::Terminal];

    pub fn label(self) -> &'static str {
        match self {
            Self::Navigation => "Navigation",
            Self::Workspace => "Workspace",
            Self::Terminal => "Terminal",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortcutDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub category: ShortcutCategory,
    pub default_binding: &'static str,
    pub context: Option<&'static str>,
}

pub const ORBIT_SHORTCUT_DEFINITIONS: &[ShortcutDefinition] = &[
    ShortcutDefinition {
        id: "open_command_palette",
        name: "Command Palette",
        description: "Open quick search and workspace commands.",
        category: ShortcutCategory::Navigation,
        default_binding: "ctrl-k",
        context: Some("!OrbitTerminal"),
    },
    ShortcutDefinition {
        id: "toggle_sidebar",
        name: "Toggle Sidebar",
        description: "Show or hide the left navigation sidebar.",
        category: ShortcutCategory::Navigation,
        default_binding: "ctrl-b",
        context: Some("!OrbitTerminal"),
    },
    ShortcutDefinition {
        id: "open_settings",
        name: "Open Settings",
        description: "Open the Orbit application settings dialog.",
        category: ShortcutCategory::Workspace,
        default_binding: "ctrl-,",
        context: Some("!OrbitTerminal"),
    },
    ShortcutDefinition {
        id: "split_pane_right",
        name: "Split Pane Right",
        description: "Split the active workspace pane horizontally.",
        category: ShortcutCategory::Workspace,
        default_binding: "ctrl-\\",
        context: Some("!OrbitTerminal"),
    },
    ShortcutDefinition {
        id: "split_pane_down",
        name: "Split Pane Down",
        description: "Split the active workspace pane vertically.",
        category: ShortcutCategory::Workspace,
        default_binding: "ctrl-shift-\\",
        context: Some("!OrbitTerminal"),
    },
    ShortcutDefinition {
        id: "toggle_terminal",
        name: "Toggle Terminal",
        description: "Show or hide the bottom terminal drawer.",
        category: ShortcutCategory::Terminal,
        default_binding: "ctrl-`",
        context: None,
    },
];

/// Normalizes a user-entered shortcut binding into lowercase GPUI keystroke syntax
/// (e.g. `"Ctrl + Shift + K"` -> `"ctrl-shift-k"`).
pub fn normalize_shortcut_binding(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return String::new();
    }
    let normalized = trimmed
        .replace(" + ", "-")
        .replace(['+', ' '], "-");
    normalized
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Resolves the active binding for a shortcut ID, falling back to its default binding.
pub fn resolve_shortcut_binding(
    id: &str,
    overrides: &HashMap<String, String>,
) -> Option<String> {
    let def = ORBIT_SHORTCUT_DEFINITIONS.iter().find(|d| d.id == id)?;
    if let Some(custom) = overrides.get(id) {
        let normalized = normalize_shortcut_binding(custom);
        if !normalized.is_empty() {
            return Some(normalized);
        }
    }
    Some(def.default_binding.to_string())
}

/// Returns the conflicting `ShortcutDefinition` if `candidate` is already assigned to another action.
#[cfg_attr(not(test), allow(dead_code))]
pub fn detect_shortcut_conflict(
    target_id: &str,
    candidate: &str,
    overrides: &HashMap<String, String>,
) -> Option<&'static ShortcutDefinition> {
    let normalized = normalize_shortcut_binding(candidate);
    if normalized.is_empty() {
        return None;
    }
    ORBIT_SHORTCUT_DEFINITIONS.iter().find(|def| {
        def.id != target_id
            && resolve_shortcut_binding(def.id, overrides)
                .map(|existing| existing == normalized)
                .unwrap_or(false)
    })
}

fn push_binding_with_cmd_alias(
    bindings: &mut Vec<KeyBinding>,
    binding: &str,
    context: Option<&'static str>,
    make_binding: impl Fn(&'static str, Option<&'static str>) -> KeyBinding,
) {
    let leaked: &'static str = Box::leak(binding.to_string().into_boxed_str());
    bindings.push(make_binding(leaked, context));
    if let Some(rest) = binding.strip_prefix("ctrl-") {
        let cmd_variant: &'static str = Box::leak(format!("cmd-{rest}").into_boxed_str());
        bindings.push(make_binding(cmd_variant, context));
    }
}

/// Registers Orbit's global GPUI keybindings using persisted user overrides with defaults as fallback.
pub fn apply_orbit_keybindings(overrides: &HashMap<String, String>, cx: &mut App) {
    let mut bindings = Vec::new();

    for def in ORBIT_SHORTCUT_DEFINITIONS {
        let Some(binding) = resolve_shortcut_binding(def.id, overrides) else {
            continue;
        };
        match def.id {
            "open_command_palette" => {
                push_binding_with_cmd_alias(&mut bindings, &binding, def.context, |k, ctx| {
                    KeyBinding::new(k, OpenCommandPalette, ctx)
                });
                if !overrides.contains_key(def.id) {
                    push_binding_with_cmd_alias(&mut bindings, "ctrl-p", def.context, |k, ctx| {
                        KeyBinding::new(k, OpenCommandPalette, ctx)
                    });
                }
            }
            "toggle_sidebar" => {
                push_binding_with_cmd_alias(&mut bindings, &binding, def.context, |k, ctx| {
                    KeyBinding::new(k, ToggleSidebar, ctx)
                });
            }
            "open_settings" => {
                push_binding_with_cmd_alias(&mut bindings, &binding, def.context, |k, ctx| {
                    KeyBinding::new(k, OpenSettings, ctx)
                });
            }
            "toggle_terminal" => {
                push_binding_with_cmd_alias(&mut bindings, &binding, def.context, |k, ctx| {
                    KeyBinding::new(k, ToggleTerminal, ctx)
                });
            }
            "split_pane_right" => {
                push_binding_with_cmd_alias(&mut bindings, &binding, def.context, |k, ctx| {
                    KeyBinding::new(k, SplitPaneRight, ctx)
                });
            }
            "split_pane_down" => {
                push_binding_with_cmd_alias(&mut bindings, &binding, def.context, |k, ctx| {
                    KeyBinding::new(k, SplitPaneDown, ctx)
                });
            }
            _ => {}
        }
    }

    bindings.push(KeyBinding::new(
        "tab",
        CommandPaletteNextCategory,
        Some(COMMAND_PALETTE_KEY_CONTEXT),
    ));
    bindings.push(KeyBinding::new(
        "shift-tab",
        CommandPalettePrevCategory,
        Some(COMMAND_PALETTE_KEY_CONTEXT),
    ));

    cx.bind_keys(bindings);
}

#[cfg(test)]
#[path = "../tests/shortcuts.rs"]
mod tests;
