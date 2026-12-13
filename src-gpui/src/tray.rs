use orbit_core::config::OrbitConfig;
use tokio::sync::mpsc;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const TRAY_ICON_PNG: &[u8] = include_bytes!("../../assets/icons/32x32.png");
const MENU_ID_OPEN: &str = "orbit.tray.open";
const MENU_ID_QUIT: &str = "orbit.tray.quit";

/// Decision for how to handle a window close request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCloseAction {
    HideToTray,
    ExitApplication,
}

/// Commands emitted from the native system tray to the GPUI foreground loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ShowMainWindow,
    QuitApplication,
}

/// Determines whether closing the main window should hide to tray or exit the app.
pub fn determine_window_close_action(
    close_to_tray_enabled: bool,
    tray_available: bool,
    force_quit: bool,
) -> WindowCloseAction {
    if force_quit || !close_to_tray_enabled || !tray_available {
        WindowCloseAction::ExitApplication
    } else {
        WindowCloseAction::HideToTray
    }
}

/// Evaluates the close policy against the shared atomic flags and hides the window when configured.
pub fn handle_window_close_request(
    close_to_tray: &std::sync::atomic::AtomicBool,
    force_quit: &std::sync::atomic::AtomicBool,
    tray_available: bool,
    window: &gpui::Window,
    cx: &mut gpui::App,
) -> WindowCloseAction {
    let action = determine_window_close_action(
        close_to_tray.load(std::sync::atomic::Ordering::SeqCst),
        tray_available,
        force_quit.load(std::sync::atomic::Ordering::SeqCst),
    );
    if action == WindowCloseAction::HideToTray {
        hide_window_to_tray(window, cx);
    }
    action
}

/// Returns `true` if process CLI arguments request a hidden/minimized startup.
pub fn is_hidden_launch<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .any(|arg| matches!(arg.as_ref(), "--hidden" | "--minimized"))
}

pub fn tray_tooltip_label_for(is_dev: bool) -> &'static str {
    if is_dev { "Orbit [Dev]" } else { "Orbit" }
}

pub fn tray_open_item_label_for(is_dev: bool) -> &'static str {
    if is_dev {
        "Open Orbit [Dev]"
    } else {
        "Open Orbit"
    }
}

pub fn tray_tooltip_label() -> &'static str {
    tray_tooltip_label_for(OrbitConfig::is_dev_mode())
}

pub fn tray_open_item_label() -> &'static str {
    tray_open_item_label_for(OrbitConfig::is_dev_mode())
}

pub fn decode_embedded_tray_icon() -> Result<(Vec<u8>, u32, u32), String> {
    let img = image::load_from_memory(TRAY_ICON_PNG)
        .map_err(|e| format!("failed to decode embedded tray icon: {e}"))?
        .into_rgba8();
    let (width, height) = img.dimensions();
    Ok((img.into_raw(), width, height))
}

/// Owns the native system tray icon for the lifetime of the application.
pub struct OrbitTrayHandle {
    _tray_icon: TrayIcon,
}

impl OrbitTrayHandle {
    /// Creates the native system tray icon and wires click/menu events to a channel.
    pub fn init() -> Result<(Self, mpsc::UnboundedReceiver<TrayCommand>), String> {
        let (rgba, width, height) = decode_embedded_tray_icon()?;
        let icon = Icon::from_rgba(rgba, width, height)
            .map_err(|e| format!("failed to construct tray icon: {e}"))?;

        let menu = Menu::new();
        let open_item = MenuItem::with_id(MenuId::new(MENU_ID_OPEN), tray_open_item_label(), true, None);
        let quit_item = MenuItem::with_id(MenuId::new(MENU_ID_QUIT), "Quit", true, None);
        menu.append(&open_item)
            .map_err(|e| format!("failed to append Open tray item: {e}"))?;
        menu.append(&quit_item)
            .map_err(|e| format!("failed to append Quit tray item: {e}"))?;

        let tray_icon = TrayIconBuilder::new()
            .with_tooltip(tray_tooltip_label())
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| format!("failed to build system tray icon: {e}"))?;

        let (tx, rx) = mpsc::unbounded_channel();

        let tx_click = tx.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = tx_click.send(TrayCommand::ShowMainWindow);
            }
        }));

        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if event.id.0 == MENU_ID_OPEN {
                let _ = tx.send(TrayCommand::ShowMainWindow);
            } else if event.id.0 == MENU_ID_QUIT {
                let _ = tx.send(TrayCommand::QuitApplication);
            }
        }));

        Ok((
            Self {
                _tray_icon: tray_icon,
            },
            rx,
        ))
    }
}

/// Hides the main application window to the system tray.
#[cfg(target_os = "windows")]
pub fn hide_window_to_tray(window: &gpui::Window, _cx: &mut gpui::App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = win32.hwnd.get() as *mut core::ffi::c_void;
    // SAFETY: `hwnd` is a live Win32 HWND obtained from GPUI's `Window`.
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
    }
}

#[cfg(not(target_os = "windows"))]
pub fn hide_window_to_tray(_window: &gpui::Window, cx: &mut gpui::App) {
    cx.hide();
}

/// Restores and focuses the main application window from the system tray.
#[cfg(target_os = "windows")]
pub fn restore_window_from_tray(window: &mut gpui::Window, _cx: &mut gpui::App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
    };

    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        let hwnd = win32.hwnd.get() as *mut core::ffi::c_void;
        // SAFETY: `hwnd` is a live Win32 HWND obtained from GPUI's `Window`.
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            SetForegroundWindow(hwnd);
        }
    }
    window.activate_window();
}

#[cfg(not(target_os = "windows"))]
pub fn restore_window_from_tray(window: &mut gpui::Window, cx: &mut gpui::App) {
    cx.activate(true);
    window.activate_window();
}

#[cfg(test)]
#[path = "tests/tray.rs"]
mod tests;
