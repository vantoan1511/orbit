use std::collections::HashMap;

use gpui::assets::IconName;
use gpui::component::{
    Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    kbd::Kbd,
    setting::{SettingField, SettingGroup, SettingItem, SettingPage},
};
use gpui::{Entity, Keystroke, StyleRefinement, div, prelude::*};

use crate::OrbitShell;
use crate::state::{ORBIT_SHORTCUT_DEFINITIONS, ShortcutCategory, resolve_shortcut_binding};
use crate::theme::{OrbitTheme, apply_text_step};

pub(super) fn build_shortcuts_page(
    shell_entity: Entity<OrbitShell>,
    page_header_style: &StyleRefinement,
) -> SettingPage {
    let mut page = SettingPage::new("Keyboard Shortcuts")
        .icon(IconName::SquareTerminal)
        .resettable(true)
        .header_style(page_header_style);

    for category in ShortcutCategory::ALL {
        let mut group = SettingGroup::new().title(category.label());
        for (idx, def) in ORBIT_SHORTCUT_DEFINITIONS
            .iter()
            .filter(|def| def.category == category)
            .enumerate()
        {
            let id = def.id;
            let default_binding = def.default_binding;
            let shell_for_get = shell_entity.clone();
            let shell_for_reset = shell_entity.clone();

            group = group.item(
                SettingItem::new(
                    def.name,
                    SettingField::render(move |_, _, cx| {
                        let theme = OrbitTheme::get(cx);
                        let overrides = &shell_for_get.read(cx).settings.keyboard_shortcuts;
                        let active = resolve_shortcut_binding(id, overrides)
                            .unwrap_or_else(|| default_binding.to_string());
                        let is_custom = overrides.contains_key(id);
                        let shell_reset = shell_for_reset.clone();

                        let kbd_el = if active == default_binding {
                            Keystroke::parse(default_binding)
                                .ok()
                                .map(|ks| Kbd::new(ks).into_any_element())
                                .unwrap_or_else(|| super::render_mono_value(theme, active.clone()))
                        } else {
                            super::render_mono_value(theme, active.clone())
                        };

                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(kbd_el)
                            .when(is_custom, |el| {
                                el.child(
                                    Button::new(("reset-shortcut", idx))
                                        .label("Reset")
                                        .ghost()
                                        .xsmall()
                                        .on_click(move |_, _, cx| {
                                            shell_reset.update(cx, |shell, cx| {
                                                shell.reset_shortcut_binding(id, cx);
                                            });
                                        }),
                                )
                            })
                    }),
                )
                .description(def.description),
            );
        }
        page = page.group(group);
    }

    let shell_reset_all = shell_entity;
    page.group(
        SettingGroup::new().title("Manage Shortcuts").item(
            SettingItem::new(
                "Reset All Shortcuts",
                SettingField::render(move |_, _, cx| {
                    let theme = OrbitTheme::get(cx);
                    let has_overrides = !shell_reset_all
                        .read(cx)
                        .settings
                        .keyboard_shortcuts
                        .is_empty();
                    let error = shell_reset_all.read(cx).settings.shortcut_error.clone();
                    let shell_btn = shell_reset_all.clone();

                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap_1()
                        .child(
                            Button::new("reset-all-shortcuts-btn")
                                .label("Reset to Defaults")
                                .ghost()
                                .xsmall()
                                .disabled(!has_overrides)
                                .on_click(move |_, _, cx| {
                                    shell_btn.update(cx, |shell, cx| {
                                        shell.set_keyboard_shortcuts(HashMap::new(), cx);
                                    });
                                }),
                        )
                        .when_some(error, |el, msg| {
                            el.child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .text_color(theme.semantic.danger.solid)
                                    .child(msg),
                            )
                        })
                }),
            )
            .description("Restore all Orbit keyboard shortcuts to their default bindings."),
        ),
    )
}
