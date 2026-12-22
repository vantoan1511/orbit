pub mod key_encoding;
pub mod panel;
pub mod viewport;

pub use key_encoding::{encode_paste_bytes, encode_terminal_keystroke};
pub use panel::{
    TERMINAL_HEADER_HEIGHT, TERMINAL_RESIZE_HANDLE_HEIGHT, TerminalContextMenuCallbacks,
    TerminalContextMenuState, TerminalPanelCallbacks, build_terminal_context_menu_entries,
    render_terminal_panel,
};
pub use viewport::{
    TerminalCellStyle, TerminalStyledRun, coalesce_screen_row, extract_selected_screen_text,
    extract_visible_screen_text, point_to_terminal_cell, resolve_ansi_color,
};
