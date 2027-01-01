use std::collections::HashMap;

use gpui::{Entity, Keystroke, SharedString, StyleRefinement, div, prelude::*, px};
use lucide_icons::Icon as LucideIcon;
use orbit_ui::{
    Button, ButtonSize, ButtonVariant, Kbd, SettingsField, SettingsGroup, SettingsItem,
    SettingsPage,
};

use crate::OrbitShell;
use crate::icons::render_icon;
use crate::state::{ORBIT_SHORTCUT_DEFINITIONS, ShortcutCategory, resolve_shortcut_binding};
use crate::theme::{OrbitTheme, apply_text_step};

pub(super) fn build_shortcuts_page(
    shell_entity: Entity<OrbitShell>,
    page_header_style: &StyleRefinement,
    theme: &OrbitTheme,
) -> SettingsPage {
    let mut page = SettingsPage::new("Keyboard Shortcuts")
        .icon(render_icon(
            LucideIcon::SquareTerminal,
            px(15.0),
            theme.text.secondary,
        ))
        .resettable(true)
        .header_style(page_header_style);

    for category in ShortcutCategory::ALL {
        let mut group = SettingsGroup::new().title(category.label());
        for def in ORBIT_SHORTCUT_DEFINITIONS
            .iter()
            .filter(|def| def.category == category)
        {
            let id = def.id;
            let default_binding = def.default_binding;
            let shell_for_get = shell_entity.clone();
            let shell_for_edit = shell_entity.clone();
            let shell_for_cancel = shell_entity.clone();
            let shell_for_reset = shell_entity.clone();

            group = group.item(
                SettingsItem::new(
                    def.name,
                    SettingsField::render(move |_, _, cx| {
                        let theme = OrbitTheme::get(cx);
                        let settings = &shell_for_get.read(cx).settings;
                        let overrides = &settings.keyboard_shortcuts;
                        let active = resolve_shortcut_binding(id, overrides)
                            .unwrap_or_else(|| default_binding.to_string());
                        let is_custom = overrides.contains_key(id);
                        let is_editing = settings.editing_shortcut_id.as_deref() == Some(id);
                        let inline_error = is_editing
                            .then(|| settings.shortcut_error.clone())
                            .flatten();
                        let os = cx.platform_info().os;
                        let shell_edit = shell_for_edit.clone();
                        let shell_focus = shell_for_edit.clone();
                        let shell_cancel = shell_for_cancel.clone();
                        let shell_reset = shell_for_reset.clone();

                        let kbd_el = Keystroke::parse_with_os(&active, os)
                            .ok()
                            .map(|ks| Kbd::from_keystroke(&ks).into_any_element())
                            .unwrap_or_else(|| super::render_mono_value(theme, active.clone()));

                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .when(!is_editing, |el| {
                                        let edit_btn = div()
                                            .id(SharedString::from(format!("edit-shortcut-{id}")))
                                            .child(
                                                Button::new(
                                                    SharedString::from(format!(
                                                        "edit-shortcut-inner-{id}"
                                                    )),
                                                    "Edit",
                                                )
                                                .variant(ButtonVariant::Ghost)
                                                .size(ButtonSize::Xs)
                                                .on_click(move |_, window, cx| {
                                                    shell_edit.update(cx, |shell, cx| {
                                                        shell.begin_shortcut_recording(id, cx);
                                                        shell
                                                            .dialog_focus_handle
                                                            .focus(window, cx);
                                                    });
                                                }),
                                            );
                                        #[cfg(test)]
                                        let edit_btn = {
                                            use crate::test_harness::TestSupportExt as _;
                                            edit_btn.test_support()
                                        };
                                        el.child(kbd_el).child(edit_btn)
                                    })
                                    .when(is_editing, |el| {
                                        let recorder = apply_text_step(
                                            div(),
                                            theme.typography.size_xs,
                                        )
                                        .id(SharedString::from(format!("shortcut-recorder-{id}")))
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .border_1()
                                        .border_color(theme.accent.accent)
                                        .bg(theme.accent.soft)
                                        .text_color(theme.text.primary)
                                        .on_click(move |_, window, cx| {
                                            let handle = shell_focus
                                                .read(cx)
                                                .dialog_focus_handle
                                                .clone();
                                            handle.focus(window, cx);
                                        })
                                        .child("Press shortcut… (Esc)");
                                        #[cfg(test)]
                                        let recorder = {
                                            use crate::test_harness::TestSupportExt as _;
                                            recorder.test_support()
                                        };
                                        let cancel_btn = div()
                                            .id(SharedString::from(format!("cancel-shortcut-{id}")))
                                            .child(
                                                Button::new(
                                                    SharedString::from(format!(
                                                        "cancel-shortcut-inner-{id}"
                                                    )),
                                                    "Cancel",
                                                )
                                                .variant(ButtonVariant::Ghost)
                                                .size(ButtonSize::Xs)
                                                .on_click(move |_, _, cx| {
                                                    shell_cancel.update(cx, |shell, cx| {
                                                        shell.cancel_shortcut_recording(cx);
                                                    });
                                                }),
                                            );
                                        #[cfg(test)]
                                        let cancel_btn = {
                                            use crate::test_harness::TestSupportExt as _;
                                            cancel_btn.test_support()
                                        };
                                        el.child(recorder).child(cancel_btn)
                                    })
                                    .when(is_custom, |el| {
                                        el.child(
                                            Button::new(
                                                SharedString::from(format!("reset-shortcut-{id}")),
                                                "Reset",
                                            )
                                            .variant(ButtonVariant::Ghost)
                                            .size(ButtonSize::Xs)
                                            .on_click(move |_, _, cx| {
                                                shell_reset.update(cx, |shell, cx| {
                                                    shell.reset_shortcut_binding(id, cx);
                                                });
                                            }),
                                        )
                                    }),
                            )
                            .when_some(inline_error, |el, msg| {
                                el.child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .text_color(theme.semantic.danger.solid)
                                        .child(msg),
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
    page.group(SettingsGroup::new().title("Manage Shortcuts").item(
        SettingsItem::new(
            "Reset All Shortcuts",
            SettingsField::render(move |_, _, cx| {
                let has_overrides = !shell_reset_all
                    .read(cx)
                    .settings
                    .keyboard_shortcuts
                    .is_empty();
                let shell_btn = shell_reset_all.clone();

                Button::new("reset-all-shortcuts-btn", "Reset to Defaults")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .disabled(!has_overrides)
                    .on_click(move |_, _, cx| {
                        shell_btn.update(cx, |shell, cx| {
                            shell.set_keyboard_shortcuts(HashMap::new(), cx);
                        });
                    })
            }),
        )
        .description("Restore all Orbit keyboard shortcuts to their default bindings."),
    ))
}
