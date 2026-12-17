use std::time::{Duration, Instant};

use orbit_core::config::OrbitConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupPhase {
    LoadStartupConfig,
    GpuiInit,
    RegisterLucideFont,
    RegisterBundledFonts,
    OpenWindow,
    OrbitShellNew,
    FirstFrame,
}

impl StartupPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LoadStartupConfig => "load_startup_config",
            Self::GpuiInit => "gpui_init",
            Self::RegisterLucideFont => "register_lucide_font",
            Self::RegisterBundledFonts => "register_bundled_fonts",
            Self::OpenWindow => "open_window",
            Self::OrbitShellNew => "orbit_shell_new",
            Self::FirstFrame => "first_frame",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupPhaseSample {
    pub phase: StartupPhase,
    pub duration: Duration,
    pub elapsed_since_start: Duration,
}

pub struct StartupTimer {
    started_at: Instant,
    last_mark: Instant,
    samples: Vec<StartupPhaseSample>,
    first_frame_recorded: bool,
    print_stderr: bool,
}

impl StartupTimer {
    pub fn start() -> Self {
        let print_stderr =
            std::env::var_os("ORBIT_STARTUP_PROFILE").is_some_and(|v| !v.is_empty() && v != "0");
        Self::start_with_stderr(print_stderr)
    }

    pub fn start_with_stderr(print_stderr: bool) -> Self {
        let now = Instant::now();
        Self {
            started_at: now,
            last_mark: now,
            samples: Vec::with_capacity(7),
            first_frame_recorded: false,
            print_stderr,
        }
    }

    pub fn mark(&mut self, phase: StartupPhase) -> StartupPhaseSample {
        let now = Instant::now();
        let sample = StartupPhaseSample {
            phase,
            duration: now.saturating_duration_since(self.last_mark),
            elapsed_since_start: now.saturating_duration_since(self.started_at),
        };
        self.last_mark = now;
        self.samples.push(sample);

        tracing::info!(
            phase = phase.as_str(),
            duration_ms = sample.duration.as_secs_f64() * 1000.0,
            elapsed_ms = sample.elapsed_since_start.as_secs_f64() * 1000.0,
            "orbit-gpui startup phase"
        );

        sample
    }

    pub fn mark_first_frame_once(&mut self) -> Option<StartupPhaseSample> {
        if self.first_frame_recorded {
            return None;
        }
        self.first_frame_recorded = true;
        let sample = self.mark(StartupPhase::FirstFrame);
        let summary = self.format_summary();
        tracing::info!(
            total_ms = sample.elapsed_since_start.as_secs_f64() * 1000.0,
            summary = %summary,
            "orbit-gpui cold startup complete"
        );
        if self.print_stderr {
            eprintln!("{summary}");
        }
        Some(sample)
    }

    pub fn samples(&self) -> &[StartupPhaseSample] {
        &self.samples
    }

    pub fn format_summary(&self) -> String {
        let total_ms = self
            .samples
            .last()
            .map(|s| s.elapsed_since_start.as_secs_f64() * 1000.0)
            .unwrap_or(0.0);
        let parts: Vec<String> = self
            .samples
            .iter()
            .map(|s| {
                format!(
                    "{}={:.2}ms",
                    s.phase.as_str(),
                    s.duration.as_secs_f64() * 1000.0
                )
            })
            .collect();
        format!(
            "[orbit-gpui startup] total={:.2}ms ({})",
            total_ms,
            parts.join(", ")
        )
    }
}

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

#[derive(Debug, Clone)]
pub(crate) struct StartupConfigBundle {
    pub config: OrbitConfig,
    pub migration_marker: Option<orbit_core::migration::MigrationMarker>,
}

fn resolve_migration_marker(
    outcome: orbit_core::migration::MigrationOutcome,
    config_dir: &std::path::Path,
) -> Option<orbit_core::migration::MigrationMarker> {
    match outcome {
        orbit_core::migration::MigrationOutcome::Completed(marker) => Some(marker),
        orbit_core::migration::MigrationOutcome::AlreadyMigrated { .. } => {
            orbit_core::migration::read_migration_marker(config_dir)
        }
        orbit_core::migration::MigrationOutcome::SkippedNoConfigDir => None,
    }
}

#[cfg(test)]
pub(crate) fn initialize_startup_config_with_paths(
    paths: &orbit_core::migration::MigrationPaths,
) -> StartupConfigBundle {
    let outcome = orbit_core::migration::run_native_storage_migration_with_paths(paths);
    log_migration_outcome(&outcome);
    let migration_marker = resolve_migration_marker(outcome, &paths.config_dir);
    StartupConfigBundle {
        config: OrbitConfig::load_from_dir(&paths.config_dir),
        migration_marker,
    }
}

pub(crate) fn load_startup_config_from_dir(config_dir: &std::path::Path) -> StartupConfigBundle {
    let outcome = orbit_core::migration::run_native_storage_migration_in_dir(config_dir);
    log_migration_outcome(&outcome);
    let migration_marker = resolve_migration_marker(outcome, config_dir);
    StartupConfigBundle {
        config: OrbitConfig::load_from_dir(config_dir),
        migration_marker,
    }
}

pub(crate) fn load_startup_config() -> StartupConfigBundle {
    let Some(config_dir) = OrbitConfig::config_dir() else {
        log_migration_outcome(&orbit_core::migration::MigrationOutcome::SkippedNoConfigDir);
        return StartupConfigBundle {
            config: OrbitConfig::default(),
            migration_marker: None,
        };
    };
    load_startup_config_from_dir(&config_dir)
}
