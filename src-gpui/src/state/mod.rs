pub use crate::add_cluster_state::*;
pub use crate::edit_cluster_state::*;
pub use crate::watch_state::*;

mod banners;
mod bridge_types;
mod cluster_switcher;
mod crds;
mod events;
mod helm;
mod list_views;
mod namespace;
mod optimistic;
mod overview;
mod port_forwards;
mod quotas;
mod resources;
mod safe_mode;
mod services;
mod settings_state;
mod shortcuts;
mod storage;
mod stores;
mod tabs;
mod terminal;
mod workloads_overview;

pub use banners::*;
pub use bridge_types::*;
pub use cluster_switcher::*;
pub use crds::*;
pub use events::*;
pub use helm::*;
pub use list_views::*;
pub use namespace::*;
pub use optimistic::*;
pub use overview::*;
pub use port_forwards::*;
pub use quotas::*;
pub use resources::*;
pub use safe_mode::*;
pub use services::*;
pub use settings_state::*;
pub use shortcuts::*;
pub use storage::*;
pub use stores::*;
pub use tabs::*;
pub use terminal::*;
pub use workloads_overview::*;

#[cfg(test)]
#[path = "../tests/state.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/edit_cluster.rs"]
mod edit_cluster_tests;
