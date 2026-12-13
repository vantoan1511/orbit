use super::backend::RegisteredEntry;

/// Legacy dev-mode autostart entry name from earlier builds.
pub const LEGACY_DEV_ENTRY_NAME: &str = "Orbit (Dev)";

/// Returns `true` if a command/path points into a Cargo `target/.../deps` build artifact.
pub fn is_cargo_deps_path(raw: &str) -> bool {
    let normalized = raw.replace('\\', "/").to_lowercase();
    normalized.contains("/target/debug/deps/") || normalized.contains("/target/release/deps/")
}

/// Returns `true` if a registered entry is a stale Orbit artifact that should be pruned.
pub fn is_stale_entry(entry: &RegisteredEntry, current_app_name: &str) -> bool {
    if entry.name == LEGACY_DEV_ENTRY_NAME && current_app_name != LEGACY_DEV_ENTRY_NAME {
        return true;
    }
    let is_orbit_entry = entry.name == current_app_name
        || entry.name == "Orbit"
        || entry.name == "Orbit Dev"
        || entry.name == LEGACY_DEV_ENTRY_NAME;
    is_orbit_entry && is_cargo_deps_path(&entry.raw_value)
}
