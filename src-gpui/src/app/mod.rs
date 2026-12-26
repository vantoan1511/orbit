pub(crate) use crate::{navigation, views};

mod frame_profiler;
mod render;
mod shell;
mod shell_impl;
mod shell_logic;
mod startup;

pub use frame_profiler::*;
pub use shell::*;
pub use shell_logic::*;
#[cfg(test)]
pub(crate) use shell_impl::namespace_menu::{
    namespace_dropdown_menu_id, namespace_option_all_id, namespace_option_row_id,
    namespace_selector_btn_id,
};
#[cfg(test)]
pub(crate) use shell_impl::sidebar::partition_clusters_for_menu;
#[cfg(test)]
pub(crate) use shell_impl::terminal::{TerminalShortcutAction, classify_terminal_shortcut};
pub use startup::*;
