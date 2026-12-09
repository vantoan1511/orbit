pub mod key_encoding;
pub mod panel;
pub mod viewport;

pub use key_encoding::{encode_paste_bytes, encode_terminal_keystroke};
pub use panel::{
    TERMINAL_HEADER_HEIGHT, TERMINAL_RESIZE_HANDLE_HEIGHT, TerminalPanelCallbacks,
    render_terminal_panel,
};
pub use viewport::{
    TerminalCellStyle, TerminalStyledRun, coalesce_screen_row, extract_visible_screen_text,
    resolve_ansi_color,
};
