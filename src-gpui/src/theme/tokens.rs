use gpui::{Rgba, WindowAppearance};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreset {
    Violet,
    Amber,
    #[default]
    Midnight,
    Nord,
    Dracula,
    Kanagawa,
    Solarized,
    Light,
}

impl ThemePreset {
    pub const ALL: [ThemePreset; 8] = [
        ThemePreset::Violet,
        ThemePreset::Amber,
        ThemePreset::Midnight,
        ThemePreset::Nord,
        ThemePreset::Dracula,
        ThemePreset::Kanagawa,
        ThemePreset::Solarized,
        ThemePreset::Light,
    ];

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "violet" => Self::Violet,
            "amber" => Self::Amber,
            "midnight" | "dark" => Self::Midnight,
            "nord" => Self::Nord,
            "dracula" => Self::Dracula,
            "kanagawa" => Self::Kanagawa,
            "solarized" => Self::Solarized,
            "light" => Self::Light,
            _ => Self::Midnight,
        }
    }

    pub fn from_config_values(
        theme_preset: Option<&str>,
        legacy_theme_mode: &str,
        window_appearance: WindowAppearance,
    ) -> Self {
        if let Some(raw) = theme_preset {
            return Self::from_str_lossy(raw);
        }
        let legacy_mode = ThemeMode::from_str_lossy(legacy_theme_mode);
        if legacy_mode.resolve_is_dark(window_appearance) {
            Self::Midnight
        } else {
            Self::Light
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Violet => "violet",
            Self::Amber => "amber",
            Self::Midnight => "midnight",
            Self::Nord => "nord",
            Self::Dracula => "dracula",
            Self::Kanagawa => "kanagawa",
            Self::Solarized => "solarized",
            Self::Light => "light",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Violet => "Violet",
            Self::Amber => "Amber",
            Self::Midnight => "Midnight",
            Self::Nord => "Nord",
            Self::Dracula => "Dracula",
            Self::Kanagawa => "Kanagawa",
            Self::Solarized => "Solarized",
            Self::Light => "Light",
        }
    }

    pub const fn is_dark(self) -> bool {
        !matches!(self, Self::Light)
    }

    pub const fn theme_mode(self) -> ThemeMode {
        if self.is_dark() {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [ThemeMode::Dark, ThemeMode::Light, ThemeMode::System];

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "system" => Self::System,
            "dark" => Self::Dark,
            _ => Self::Dark,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::System => "System",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Dark => "High-contrast noir surface for low-glare infrastructure monitoring.",
            Self::Light => "Crisp daylight palette with neutral stone and slate contrast.",
            Self::System => "Automatically matches your operating system appearance.",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::System,
            Self::System => Self::Dark,
        }
    }

    pub fn resolve_is_dark(self, window_appearance: WindowAppearance) -> bool {
        match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => matches!(
                window_appearance,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiStyle {
    #[default]
    Flat,
    Glass,
    Aero,
    LiquidGlass,
    Ios,
    Paper,
}

impl UiStyle {
    pub const ALL: [UiStyle; 6] = [
        UiStyle::Flat,
        UiStyle::Glass,
        UiStyle::Aero,
        UiStyle::LiquidGlass,
        UiStyle::Ios,
        UiStyle::Paper,
    ];

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "glass" => Self::Glass,
            "aero" => Self::Aero,
            "liquidglass" => Self::LiquidGlass,
            "ios" => Self::Ios,
            "paper" => Self::Paper,
            "flat" => Self::Flat,
            _ => Self::Flat,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::Glass => "glass",
            Self::Aero => "aero",
            Self::LiquidGlass => "liquidglass",
            Self::Ios => "ios",
            Self::Paper => "paper",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::Glass => "Modern Glass",
            Self::Aero => "Frutiger Aero",
            Self::LiquidGlass => "Liquid Glass",
            Self::Ios => "iOS Cupertino",
            Self::Paper => "Editorial Paper",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Flat => "Clean monochrome Nora surfaces with crisp structural borders.",
            Self::Glass => "Translucent layered panels with subtle frosted depth.",
            Self::Aero => "Classic luminous glass sheen with crisp bevel highlights.",
            Self::LiquidGlass => "Fluid refractive surfaces with soft diffused elevation.",
            Self::Ios => "Native Cupertino vibrancy with rounded translucent controls.",
            Self::Paper => "Warm matte editorial surfaces with tactile contrast.",
        }
    }

    pub fn badge(self) -> Option<&'static str> {
        match self {
            Self::Flat => Some("Standard"),
            _ => None,
        }
    }

    pub fn is_translucent(self) -> bool {
        !matches!(self, Self::Flat | Self::Paper)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccentColor {
    #[default]
    Blue,
    Emerald,
    Violet,
    Cyan,
    Amber,
    Rose,
    Slate,
}

impl AccentColor {
    pub const ALL: [AccentColor; 7] = [
        AccentColor::Blue,
        AccentColor::Emerald,
        AccentColor::Violet,
        AccentColor::Cyan,
        AccentColor::Amber,
        AccentColor::Rose,
        AccentColor::Slate,
    ];

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "emerald" => Self::Emerald,
            "violet" => Self::Violet,
            "cyan" => Self::Cyan,
            "amber" => Self::Amber,
            "rose" => Self::Rose,
            "slate" => Self::Slate,
            "blue" => Self::Blue,
            _ => Self::Blue,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Blue => "blue",
            Self::Emerald => "emerald",
            Self::Violet => "violet",
            Self::Cyan => "cyan",
            Self::Amber => "amber",
            Self::Rose => "rose",
            Self::Slate => "slate",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Blue => "Blue",
            Self::Emerald => "Emerald",
            Self::Violet => "Violet",
            Self::Cyan => "Cyan",
            Self::Amber => "Amber",
            Self::Rose => "Rose",
            Self::Slate => "Slate",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticRole {
    Success,
    Warning,
    Danger,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SemanticPreset {
    #[default]
    Default,
    Colorblind,
    HighContrast,
    Custom,
}

impl SemanticPreset {
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "colorblind" => Self::Colorblind,
            "high-contrast" => Self::HighContrast,
            "custom" => Self::Custom,
            "default" => Self::Default,
            _ => Self::Default,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticColorsPreference {
    pub preset: SemanticPreset,
    pub success: String,
    pub warning: String,
    pub danger: String,
    pub info: String,
}

impl Default for SemanticColorsPreference {
    fn default() -> Self {
        Self {
            preset: SemanticPreset::Default,
            success: "emerald".to_string(),
            warning: "amber".to_string(),
            danger: "rose".to_string(),
            info: "blue".to_string(),
        }
    }
}

fn is_valid_role_option(role: SemanticRole, id: &str) -> bool {
    match role {
        SemanticRole::Success => matches!(id, "emerald" | "forest" | "mint" | "teal"),
        SemanticRole::Warning => matches!(id, "amber" | "orange" | "yellow" | "bronze"),
        SemanticRole::Danger => matches!(id, "rose" | "crimson" | "ruby" | "coral"),
        SemanticRole::Info => matches!(id, "blue" | "cyan" | "sky" | "indigo"),
    }
}

fn default_role_option(role: SemanticRole) -> &'static str {
    match role {
        SemanticRole::Success => "emerald",
        SemanticRole::Warning => "amber",
        SemanticRole::Danger => "rose",
        SemanticRole::Info => "blue",
    }
}

fn sanitize_role_from_json(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    role: SemanticRole,
    preset_default: &str,
) -> String {
    match obj.get(key).and_then(|v| v.as_str()) {
        Some(raw) => {
            let normalized = raw.trim().to_ascii_lowercase();
            if is_valid_role_option(role, &normalized) {
                normalized
            } else {
                default_role_option(role).to_string()
            }
        }
        None => preset_default.to_string(),
    }
}

impl SemanticColorsPreference {
    pub fn from_json(value: &serde_json::Value) -> Self {
        let Some(obj) = value.as_object() else {
            return Self::default();
        };

        let preset = obj
            .get("preset")
            .and_then(|v| v.as_str())
            .map(SemanticPreset::from_str_lossy)
            .unwrap_or(SemanticPreset::Default);

        let (def_success, def_warning, def_danger, def_info) = match preset {
            SemanticPreset::Colorblind => ("teal", "amber", "crimson", "sky"),
            SemanticPreset::HighContrast => ("forest", "orange", "ruby", "indigo"),
            SemanticPreset::Default | SemanticPreset::Custom => {
                ("emerald", "amber", "rose", "blue")
            }
        };

        Self {
            preset,
            success: sanitize_role_from_json(obj, "success", SemanticRole::Success, def_success),
            warning: sanitize_role_from_json(obj, "warning", SemanticRole::Warning, def_warning),
            danger: sanitize_role_from_json(obj, "danger", SemanticRole::Danger, def_danger),
            info: sanitize_role_from_json(obj, "info", SemanticRole::Info, def_info),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum K8sResourceKind {
    Deployment,
    DaemonSet,
    StatefulSet,
    Job,
    Pod,
    ReplicaSet,
    Node,
    Secret,
    ConfigMap,
    Service,
    Ingress,
    Hpa,
}

impl K8sResourceKind {
    pub const ALL: [K8sResourceKind; 12] = [
        K8sResourceKind::Deployment,
        K8sResourceKind::DaemonSet,
        K8sResourceKind::StatefulSet,
        K8sResourceKind::Job,
        K8sResourceKind::Pod,
        K8sResourceKind::ReplicaSet,
        K8sResourceKind::Node,
        K8sResourceKind::Secret,
        K8sResourceKind::ConfigMap,
        K8sResourceKind::Service,
        K8sResourceKind::Ingress,
        K8sResourceKind::Hpa,
    ];
}

pub const fn rgba_u8(r: u8, g: u8, b: u8, a: f32) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

pub const fn rgb_hex(hex: u32) -> Rgba {
    rgba_hex(hex, 1.0)
}

pub const fn rgba_hex(hex: u32, a: f32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_enum_parsing_and_semantic_json_deserialization() {
        assert_eq!(ThemeMode::from_str_lossy("dark"), ThemeMode::Dark);
        assert_eq!(ThemeMode::from_str_lossy("LIGHT"), ThemeMode::Light);
        assert_eq!(ThemeMode::from_str_lossy("system"), ThemeMode::System);
        assert_eq!(ThemeMode::from_str_lossy("unknown"), ThemeMode::Dark);

        assert!(ThemeMode::Dark.resolve_is_dark(WindowAppearance::Light));
        assert!(!ThemeMode::Light.resolve_is_dark(WindowAppearance::Dark));
        assert!(ThemeMode::System.resolve_is_dark(WindowAppearance::Dark));
        assert!(ThemeMode::System.resolve_is_dark(WindowAppearance::VibrantDark));
        assert!(!ThemeMode::System.resolve_is_dark(WindowAppearance::Light));
        assert!(!ThemeMode::System.resolve_is_dark(WindowAppearance::VibrantLight));

        assert_eq!(UiStyle::from_str_lossy("flat"), UiStyle::Flat);
        assert_eq!(UiStyle::from_str_lossy("GLASS"), UiStyle::Glass);
        assert_eq!(UiStyle::from_str_lossy("aero"), UiStyle::Aero);
        assert_eq!(UiStyle::from_str_lossy("liquidglass"), UiStyle::LiquidGlass);
        assert_eq!(UiStyle::from_str_lossy("ios"), UiStyle::Ios);
        assert_eq!(UiStyle::from_str_lossy("paper"), UiStyle::Paper);
        assert_eq!(UiStyle::from_str_lossy("unknown"), UiStyle::Flat);

        assert!(!UiStyle::Flat.is_translucent());
        assert!(!UiStyle::Paper.is_translucent());
        assert!(UiStyle::Glass.is_translucent());
        assert!(UiStyle::Aero.is_translucent());
        assert!(UiStyle::LiquidGlass.is_translucent());
        assert!(UiStyle::Ios.is_translucent());

        assert_eq!(AccentColor::from_str_lossy("blue"), AccentColor::Blue);
        assert_eq!(AccentColor::from_str_lossy("emerald"), AccentColor::Emerald);
        assert_eq!(AccentColor::from_str_lossy("violet"), AccentColor::Violet);
        assert_eq!(AccentColor::from_str_lossy("cyan"), AccentColor::Cyan);
        assert_eq!(AccentColor::from_str_lossy("amber"), AccentColor::Amber);
        assert_eq!(AccentColor::from_str_lossy("rose"), AccentColor::Rose);
        assert_eq!(AccentColor::from_str_lossy("slate"), AccentColor::Slate);
        assert_eq!(AccentColor::from_str_lossy("unknown"), AccentColor::Blue);

        let colorblind = SemanticColorsPreference::from_json(&serde_json::json!({
            "preset": "colorblind"
        }));
        assert_eq!(
            colorblind,
            SemanticColorsPreference {
                preset: SemanticPreset::Colorblind,
                success: "teal".to_string(),
                warning: "amber".to_string(),
                danger: "crimson".to_string(),
                info: "sky".to_string(),
            }
        );

        let custom = SemanticColorsPreference::from_json(&serde_json::json!({
            "preset": "custom",
            "success": "mint",
            "danger": "invalid"
        }));
        assert_eq!(
            custom,
            SemanticColorsPreference {
                preset: SemanticPreset::Custom,
                success: "mint".to_string(),
                warning: "amber".to_string(),
                danger: "rose".to_string(),
                info: "blue".to_string(),
            }
        );
    }

    #[test]
    fn test_theme_token_ids_labels_and_descriptions() {
        for mode in ThemeMode::ALL {
            assert_eq!(ThemeMode::from_str_lossy(mode.id()), mode);
            assert!(!mode.label().is_empty());
            assert!(!mode.description().is_empty());
        }

        for style in UiStyle::ALL {
            assert_eq!(UiStyle::from_str_lossy(style.id()), style);
            assert!(!style.label().is_empty());
            assert!(!style.description().is_empty());
        }
        assert_eq!(UiStyle::Flat.badge(), Some("Standard"));
        assert_eq!(UiStyle::Glass.badge(), None);

        for accent in AccentColor::ALL {
            assert_eq!(AccentColor::from_str_lossy(accent.id()), accent);
            assert!(!accent.label().is_empty());
        }
    }

    #[test]
    fn test_theme_preset_all_order_ids_labels_and_polarity() {
        let expected_ids = [
            "violet",
            "amber",
            "midnight",
            "nord",
            "dracula",
            "kanagawa",
            "solarized",
            "light",
        ];
        let expected_labels = [
            "Violet",
            "Amber",
            "Midnight",
            "Nord",
            "Dracula",
            "Kanagawa",
            "Solarized",
            "Light",
        ];

        assert_eq!(ThemePreset::ALL.len(), 8);
        for (idx, preset) in ThemePreset::ALL.iter().copied().enumerate() {
            assert_eq!(preset.id(), expected_ids[idx]);
            assert_eq!(preset.label(), expected_labels[idx]);
            assert_eq!(ThemePreset::from_str_lossy(preset.id()), preset);
            assert_eq!(preset.is_dark(), preset != ThemePreset::Light);
        }

        assert_eq!(ThemePreset::from_str_lossy("dark"), ThemePreset::Midnight);
        assert_eq!(ThemePreset::from_str_lossy("  NORD "), ThemePreset::Nord);
        assert_eq!(
            ThemePreset::from_str_lossy("unknown"),
            ThemePreset::Midnight
        );
    }

    #[test]
    fn test_theme_preset_from_config_values_migrates_legacy_theme_mode() {
        assert_eq!(
            ThemePreset::from_config_values(Some("dracula"), "light", WindowAppearance::Light),
            ThemePreset::Dracula
        );
        assert_eq!(
            ThemePreset::from_config_values(None, "light", WindowAppearance::Dark),
            ThemePreset::Light
        );
        assert_eq!(
            ThemePreset::from_config_values(None, "dark", WindowAppearance::Light),
            ThemePreset::Midnight
        );
        assert_eq!(
            ThemePreset::from_config_values(None, "system", WindowAppearance::Light),
            ThemePreset::Light
        );
        assert_eq!(
            ThemePreset::from_config_values(None, "system", WindowAppearance::Dark),
            ThemePreset::Midnight
        );
    }
}
