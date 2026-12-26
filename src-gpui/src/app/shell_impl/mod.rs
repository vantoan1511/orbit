mod add_cluster;
mod edit_cluster;
mod cluster_ops;
mod dock;
mod logs;
pub(crate) mod namespace_menu;
mod overlays;
mod port_forward;
mod safe_mode;
mod settings_ops;
#[cfg(test)]
pub(crate) mod sidebar;
#[cfg(not(test))]
mod sidebar;
mod tables;
mod tabs;
#[cfg(test)]
pub(crate) mod terminal;
#[cfg(not(test))]
mod terminal;
mod titlebar;
mod workload_actions;
