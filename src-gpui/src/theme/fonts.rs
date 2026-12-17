use std::borrow::Cow;
use std::collections::HashSet;

use gpui::{App, SharedString};

use crate::icons::LUCIDE_FONT_FAMILY;

pub const DEFAULT_UI_FONT_FAMILY: &str = "Inter";
pub const DEFAULT_MONO_FONT_FAMILY: &str = "Geist Mono";

const INTER_REGULAR_TTF: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const INTER_MEDIUM_TTF: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");
const INTER_SEMIBOLD_TTF: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
const INTER_BOLD_TTF: &[u8] = include_bytes!("../../../assets/fonts/Inter-Bold.ttf");

const GEIST_MONO_REGULAR_TTF: &[u8] = include_bytes!("../../../assets/fonts/GeistMono-Regular.ttf");
const GEIST_MONO_MEDIUM_TTF: &[u8] = include_bytes!("../../../assets/fonts/GeistMono-Medium.ttf");
const GEIST_MONO_BOLD_TTF: &[u8] = include_bytes!("../../../assets/fonts/GeistMono-Bold.ttf");

const PRIORITIZED_MONO_FAMILIES: &[&str] = &[
    "JetBrains Mono",
    "Cascadia Code",
    "Cascadia Mono",
    "Fira Code",
    "SF Mono",
    "Menlo",
    "Consolas",
    "Source Code Pro",
    "IBM Plex Mono",
    "Hack",
    "Ubuntu Mono",
    "DejaVu Sans Mono",
    "Inconsolata",
    "Iosevka",
];

pub fn bundled_font_assets() -> Vec<(&'static str, &'static [u8])> {
    vec![
        ("Inter-Regular.ttf", INTER_REGULAR_TTF),
        ("Inter-Medium.ttf", INTER_MEDIUM_TTF),
        ("Inter-SemiBold.ttf", INTER_SEMIBOLD_TTF),
        ("Inter-Bold.ttf", INTER_BOLD_TTF),
        ("GeistMono-Regular.ttf", GEIST_MONO_REGULAR_TTF),
        ("GeistMono-Medium.ttf", GEIST_MONO_MEDIUM_TTF),
        ("GeistMono-Bold.ttf", GEIST_MONO_BOLD_TTF),
    ]
}

pub fn register_bundled_fonts(cx: &App) -> gpui::Result<()> {
    let fonts = bundled_font_assets()
        .into_iter()
        .map(|(_, bytes)| Cow::Borrowed(bytes))
        .collect();
    cx.text_system().add_fonts(fonts)
}

pub fn build_mono_font_dropdown_options(
    installed_fonts: &[String],
    current_override: &str,
) -> Vec<(SharedString, SharedString)> {
    let mut seen_lower = HashSet::new();
    seen_lower.insert(DEFAULT_MONO_FONT_FAMILY.to_ascii_lowercase());
    seen_lower.insert(LUCIDE_FONT_FAMILY.to_ascii_lowercase());

    let mut installed_unique: Vec<String> = Vec::new();
    for raw in installed_fonts {
        let name = raw.trim();
        if name.is_empty() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if seen_lower.insert(lower) {
            installed_unique.push(name.to_string());
        }
    }

    let mut prioritized: Vec<String> = Vec::new();
    let mut remaining: Vec<String> = Vec::new();

    for &preferred in PRIORITIZED_MONO_FAMILIES {
        if let Some(pos) = installed_unique
            .iter()
            .position(|f| f.eq_ignore_ascii_case(preferred))
        {
            prioritized.push(installed_unique.remove(pos));
        }
    }

    remaining.extend(installed_unique);
    remaining.sort_by_key(|name| name.to_ascii_lowercase());

    let mut options: Vec<(SharedString, SharedString)> =
        Vec::with_capacity(2 + prioritized.len() + remaining.len());
    options.push((
        SharedString::from(""),
        SharedString::from("Geist Mono (Bundled)"),
    ));

    let trimmed_override = current_override.trim();
    if !trimmed_override.is_empty()
        && !trimmed_override.eq_ignore_ascii_case(DEFAULT_MONO_FONT_FAMILY)
        && !prioritized
            .iter()
            .chain(remaining.iter())
            .any(|f| f == trimmed_override)
    {
        options.push((
            SharedString::from(trimmed_override.to_string()),
            SharedString::from(format!("Custom ({trimmed_override})")),
        ));
    }

    for font in prioritized.into_iter().chain(remaining) {
        let shared = SharedString::from(font);
        options.push((shared.clone(), shared));
    }

    options
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[test]
    fn test_bundled_font_assets_non_empty_and_valid_headers() {
        let assets = bundled_font_assets();
        assert_eq!(assets.len(), 7);

        for (name, bytes) in assets {
            assert!(
                bytes.len() > 1024,
                "Expected bundled font {name} to be non-empty, got {} bytes",
                bytes.len()
            );
            let header = &bytes[..4];
            let valid_header = header == b"\x00\x01\x00\x00" || header == b"OTTO";
            assert!(
                valid_header,
                "Expected valid TTF/OTF header for {name}, got {header:?}"
            );
        }
    }

    #[gpui::test]
    fn test_register_bundled_fonts_registers_inter_and_geist_mono(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let result = register_bundled_fonts(cx);
            assert!(
                result.is_ok(),
                "register_bundled_fonts failed: {:?}",
                result.err()
            );

            let names = cx.text_system().all_font_names();
            if !names.is_empty() {
                assert!(
                    names.iter().any(|n| n == DEFAULT_UI_FONT_FAMILY),
                    "Expected '{DEFAULT_UI_FONT_FAMILY}' in registered fonts, got: {names:?}"
                );
                assert!(
                    names.iter().any(|n| n == DEFAULT_MONO_FONT_FAMILY),
                    "Expected '{DEFAULT_MONO_FONT_FAMILY}' in registered fonts, got: {names:?}"
                );
            }
        });
    }

    #[test]
    fn test_build_mono_font_dropdown_options_prioritizes_bundled_and_mono_and_custom() {
        let installed = vec![
            "Segoe UI".to_string(),
            "Consolas".to_string(),
            "lucide".to_string(),
            "Geist Mono".to_string(),
            "JetBrains Mono".to_string(),
            "Arial".to_string(),
            "consolas".to_string(),
            "Fira Code".to_string(),
        ];

        let options = build_mono_font_dropdown_options(&installed, "Berkeley Mono");
        let pairs: Vec<(&str, &str)> = options
            .iter()
            .map(|(v, l)| (v.as_ref(), l.as_ref()))
            .collect();

        assert_eq!(
            pairs,
            vec![
                ("", "Geist Mono (Bundled)"),
                ("Berkeley Mono", "Custom (Berkeley Mono)"),
                ("JetBrains Mono", "JetBrains Mono"),
                ("Fira Code", "Fira Code"),
                ("Consolas", "Consolas"),
                ("Arial", "Arial"),
                ("Segoe UI", "Segoe UI"),
            ]
        );

        // When current_override matches an installed font, no synthetic Custom entry is injected.
        let installed_override = build_mono_font_dropdown_options(&installed, "JetBrains Mono");
        assert!(
            !installed_override
                .iter()
                .any(|(_, label)| label.starts_with("Custom ("))
        );

        // When current_override is empty or "Geist Mono", no synthetic Custom entry is injected.
        let bundled_override = build_mono_font_dropdown_options(&installed, "Geist Mono");
        assert!(
            !bundled_override
                .iter()
                .any(|(_, label)| label.starts_with("Custom ("))
        );
    }
}
