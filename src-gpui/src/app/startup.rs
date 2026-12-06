
use orbit_core::config::OrbitConfig;

pub fn gpui_exit_code_for_window_open(open_failed: bool) -> std::process::ExitCode {
    if open_failed {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}

pub(crate) fn log_migration_outcome(outcome: &orbit_core::migration::MigrationOutcome) {
    match outcome {
        orbit_core::migration::MigrationOutcome::Completed(marker) => {
            tracing::info!(
                schema_version = marker.schema_version,
                legacy_store_found = marker.legacy_store_found,
                migrated_keys = ?marker.migrated_keys,
                reconciled_kubeconfigs = marker.reconciled_kubeconfigs,
                "Completed native storage migration"
            );
            for warning in &marker.warnings {
                tracing::warn!(warning = %warning, "Native storage migration warning");
            }
        }
        orbit_core::migration::MigrationOutcome::AlreadyMigrated { schema_version } => {
            tracing::debug!(schema_version, "Native storage already migrated");
        }
        orbit_core::migration::MigrationOutcome::SkippedNoConfigDir => {
            tracing::warn!("Skipped native storage migration: could not resolve config directory");
        }
    }
}

#[cfg(test)]
pub(crate) fn initialize_startup_config_with_paths(
    paths: &orbit_core::migration::MigrationPaths,
) -> OrbitConfig {
    let outcome = orbit_core::migration::run_native_storage_migration_with_paths(paths);
    log_migration_outcome(&outcome);
    OrbitConfig::load()
}

pub(crate) fn load_startup_config() -> OrbitConfig {
    let outcome = orbit_core::migration::run_native_storage_migration();
    log_migration_outcome(&outcome);
    OrbitConfig::load()
}
