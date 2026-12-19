//! One-time, idempotent migration from legacy Tauri v2 storage (`orbit-settings.json`)
//! and legacy `~/.orbit/` config/kubeconfig layouts into native `OrbitConfig` storage.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::config::{
    ALLOWED_TABLE_PAGE_SIZES, OrbitConfig, PersistedClusterTableFilters, PersistedTableConfig,
};

pub const CURRENT_MIGRATION_SCHEMA_VERSION: u32 = 1;
pub const LEGACY_TAURI_APP_IDENTIFIER: &str = "vantoan1511.orbit";
pub const LEGACY_TAURI_STORE_FILENAME: &str = "orbit-settings.json";
pub const MIGRATION_MARKER_FILENAME: &str = "migration.json";

const VALID_THEME_MODES: [&str; 3] = ["dark", "light", "system"];
const VALID_ACCENT_COLORS: [&str; 7] = [
    "blue", "emerald", "violet", "cyan", "amber", "rose", "slate",
];
const VALID_UI_STYLES: [&str; 6] = ["flat", "glass", "aero", "liquidglass", "ios", "paper"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MigrationMarker {
    pub schema_version: u32,
    pub migrated_at: String,
    pub legacy_store_found: bool,
    pub migrated_keys: Vec<String>,
    pub reconciled_kubeconfigs: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl MigrationMarker {
    /// Returns `true` when this marker reflects an upgrade from legacy storage
    /// (legacy Tauri store found, keys migrated, kubeconfigs reconciled, or warnings recorded).
    /// Fresh 1.0.0 installs write an empty marker and return `false`.
    pub fn has_legacy_migration_activity(&self) -> bool {
        self.legacy_store_found
            || !self.migrated_keys.is_empty()
            || self.reconciled_kubeconfigs > 0
            || !self.warnings.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationOutcome {
    AlreadyMigrated { schema_version: u32 },
    Completed(MigrationMarker),
    SkippedNoConfigDir,
}

#[derive(Debug, Clone)]
pub struct MigrationPaths {
    pub config_dir: PathBuf,
    pub legacy_tauri_store: Option<PathBuf>,
}

/// Resolves OS-specific default Tauri v2 `app_data_dir` path for `vantoan1511.orbit/orbit-settings.json`:
/// - Windows: `%APPDATA%\vantoan1511.orbit\orbit-settings.json`
/// - macOS:   `$HOME/Library/Application Support/vantoan1511.orbit/orbit-settings.json`
/// - Linux: `$XDG_DATA_HOME/vantoan1511.orbit/orbit-settings.json`
///   (fallback `$HOME/.local/share/vantoan1511.orbit/orbit-settings.json`)
pub fn default_legacy_tauri_store_path() -> Option<PathBuf> {
    let base_dir = legacy_tauri_data_base_dir()?;
    Some(
        base_dir
            .join(LEGACY_TAURI_APP_IDENTIFIER)
            .join(LEGACY_TAURI_STORE_FILENAME),
    )
}

#[cfg(target_os = "windows")]
fn legacy_tauri_data_base_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(target_os = "macos")]
fn legacy_tauri_data_base_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
        })
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn legacy_tauri_data_base_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg));
    }
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|home| PathBuf::from(home).join(".local").join("share"))
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|err| format!("Failed to create directory {:?}: {err}", parent))?;

    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|err| format!("Failed to serialize JSON for {:?}: {err}", path))?;

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = parent.join(format!("{file_name}.tmp-{}", uuid::Uuid::new_v4()));

    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Failed to write {:?} atomically: {err}", path));
    }

    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MarkerSchemaVersion {
    schema_version: u32,
}

fn read_migration_schema_version(marker_path: &Path) -> Option<u32> {
    let content = fs::read_to_string(marker_path).ok()?;
    serde_json::from_str::<MarkerSchemaVersion>(&content)
        .ok()
        .map(|marker| marker.schema_version)
}

/// Reads and deserializes `~/.orbit/migration.json` if present and valid.
/// Returns `None` if missing, unreadable, or malformed (never panics).
pub fn read_migration_marker(config_dir: &Path) -> Option<MigrationMarker> {
    let marker_path = config_dir.join(MIGRATION_MARKER_FILENAME);
    let content = fs::read_to_string(&marker_path).ok()?;
    serde_json::from_str::<MigrationMarker>(&content).ok()
}

/// Loads native `config.json` strictly: returns `Err` if the file exists but cannot be read/parsed
/// so migration never overwrites a user's unreadable config file.
fn load_existing_native_config(config_path: &Path) -> Result<OrbitConfig, String> {
    match fs::read_to_string(config_path) {
        Ok(content) => serde_json::from_str::<HashMap<String, Value>>(&content)
            .map(|values| OrbitConfig { values })
            .map_err(|err| format!("Existing config.json is unreadable JSON: {err}")),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(OrbitConfig::default()),
        Err(err) => Err(format!("Failed to read existing config.json: {err}")),
    }
}

fn load_legacy_tauri_store(path: &Path) -> Result<Map<String, Value>, String> {
    let content = fs::read_to_string(path)
        .map_err(|err| format!("Failed to read legacy Tauri store {:?}: {err}", path))?;
    let parsed: Value = serde_json::from_str(&content)
        .map_err(|err| format!("Failed to parse legacy Tauri store {:?}: {err}", path))?;
    parsed
        .as_object()
        .cloned()
        .ok_or_else(|| format!("Legacy Tauri store {:?} is not a JSON object", path))
}

/// Unwraps a Tauri `LazyStore` entry that may be stored either as a JSON-encoded string
/// (from `storage.setData(k, JSON.stringify(v))`) or directly as a JSON value.
fn parse_store_object(raw: &Value) -> Option<Map<String, Value>> {
    match raw {
        Value::Object(map) => Some(map.clone()),
        Value::String(s) => serde_json::from_str::<Value>(s.trim())
            .ok()
            .and_then(|v| v.as_object().cloned()),
        _ => None,
    }
}

fn parse_store_string(raw: &Value) -> Option<String> {
    let Value::String(s) = raw else {
        return None;
    };
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(Value::String(unwrapped)) = serde_json::from_str::<Value>(trimmed) {
        let inner = unwrapped.trim();
        if !inner.is_empty() {
            return Some(inner.to_string());
        }
    }
    Some(trimmed.to_string())
}

fn record_migrated_key(migrated_keys: &mut Vec<String>, key: &str) {
    if !migrated_keys.iter().any(|k| k == key) {
        migrated_keys.push(key.to_string());
    }
}

fn insert_validated_string_if_absent(
    config: &mut OrbitConfig,
    migrated_keys: &mut Vec<String>,
    key: &str,
    raw_value: &str,
    valid_values: &[&str],
) -> bool {
    if config.values.contains_key(key) {
        return false;
    }
    let normalized = raw_value.trim().to_ascii_lowercase();
    if !valid_values.contains(&normalized.as_str()) {
        return false;
    }
    config
        .values
        .insert(key.to_string(), Value::String(normalized));
    record_migrated_key(migrated_keys, key);
    true
}

fn migrate_appearance_and_theme(
    legacy_store: &Map<String, Value>,
    config: &mut OrbitConfig,
    migrated_keys: &mut Vec<String>,
) -> bool {
    let mut modified = false;

    if let Some(raw_appearance) = legacy_store.get("orbit_appearance_preferences")
        && let Some(obj) = parse_store_object(raw_appearance)
    {
        if let Some(theme) = obj.get("themeMode").and_then(Value::as_str) {
            modified |= insert_validated_string_if_absent(
                config,
                migrated_keys,
                "themeMode",
                theme,
                &VALID_THEME_MODES,
            );
        }
        if let Some(accent) = obj.get("accentColor").and_then(Value::as_str) {
            modified |= insert_validated_string_if_absent(
                config,
                migrated_keys,
                "accentColor",
                accent,
                &VALID_ACCENT_COLORS,
            );
        }
        if let Some(style) = obj.get("uiStyle").and_then(Value::as_str) {
            modified |= insert_validated_string_if_absent(
                config,
                migrated_keys,
                "uiStyle",
                style,
                &VALID_UI_STYLES,
            );
        }
        if !config.values.contains_key("semanticColors")
            && let Some(semantic) = obj.get("semanticColors")
            && semantic.as_object().is_some_and(|m| !m.is_empty())
        {
            config
                .values
                .insert("semanticColors".to_string(), semantic.clone());
            record_migrated_key(migrated_keys, "semanticColors");
            modified = true;
        }
    }

    if !config.values.contains_key("themeMode") {
        let fallback_theme = legacy_store
            .get("orbit_theme_preference")
            .or_else(|| legacy_store.get("orbit-theme-preference"))
            .and_then(parse_store_string);
        if let Some(theme) = fallback_theme {
            modified |= insert_validated_string_if_absent(
                config,
                migrated_keys,
                "themeMode",
                &theme,
                &VALID_THEME_MODES,
            );
        }
    }

    modified
}

fn migrate_keyboard_shortcuts(
    legacy_store: &Map<String, Value>,
    config: &mut OrbitConfig,
    migrated_keys: &mut Vec<String>,
) -> bool {
    if config.values.contains_key("keyboardShortcuts") {
        return false;
    }
    let Some(raw) = legacy_store.get("orbit_keyboard_shortcuts") else {
        return false;
    };
    let Some(obj) = parse_store_object(raw) else {
        return false;
    };

    let cleaned: Map<String, Value> = obj
        .into_iter()
        .filter_map(|(k, v)| {
            let key = k.trim().to_string();
            let binding = v.as_str()?.trim().to_string();
            if key.is_empty() || binding.is_empty() {
                None
            } else {
                Some((key, Value::String(binding)))
            }
        })
        .collect();

    if cleaned.is_empty() {
        return false;
    }

    config
        .values
        .insert("keyboardShortcuts".to_string(), Value::Object(cleaned));
    record_migrated_key(migrated_keys, "keyboardShortcuts");
    true
}

fn normalize_legacy_table_key(raw: &str) -> Option<(String, Option<&'static str>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "pod" | "pods" => ("pods", Some("workloads-pods")),
        "deployment" | "deployments" => ("deployments", Some("workloads-deployments")),
        "statefulset" | "statefulsets" => ("statefulsets", Some("workloads-statefulsets")),
        "daemonset" | "daemonsets" => ("daemonsets", Some("workloads-daemonsets")),
        "replicaset" | "replicasets" => ("replicasets", Some("workloads-replicasets")),
        "job" | "jobs" => ("jobs", Some("workloads-jobs")),
        "cronjob" | "cronjobs" => ("cronjobs", Some("workloads-cronjobs")),
        "hpa" | "hpas" | "horizontalpodautoscaler" | "horizontalpodautoscalers" => {
            ("hpas", Some("workloads-hpas"))
        }
        "service" | "services" => ("services", Some("network-services")),
        "ingress" | "ingresses" => ("ingresses", Some("network-ingresses")),
        "portforward" | "portforwards" | "port-forward" | "port_forward" => {
            ("port-forward", Some("network-port-forward"))
        }
        "configmap" | "configmaps" => ("configmaps", Some("config-configmaps")),
        "secret" | "secrets" => ("secrets", Some("config-secrets")),
        "pv" | "pvs" | "persistentvolume" | "persistentvolumes" => ("pvs", Some("storage-pvs")),
        "pvc" | "pvcs" | "persistentvolumeclaim" | "persistentvolumeclaims" => {
            ("pvcs", Some("storage-pvcs"))
        }
        "storageclass" | "storageclasses" | "classes" => {
            ("storage-classes", Some("storage-classes"))
        }
        "node" | "nodes" => ("nodes", Some("core-nodes")),
        "namespace" | "namespaces" => ("namespaces", Some("core-namespaces")),
        "event" | "events" => ("events", Some("core-events")),
        "networkpolicy" | "networkpolicies" | "network-policies" => {
            ("network-policies", Some("security-network"))
        }
        "resourcequota" | "resourcequotas" | "resource-quotas" => {
            ("resource-quotas", Some("security-resource"))
        }
        _ => return Some((lower, None)),
    };
    Some((mapped.0.to_string(), mapped.1))
}

fn migrate_global_table_configs(
    tables: &Map<String, Value>,
    existing_tables: &HashMap<String, PersistedTableConfig>,
    config: &mut OrbitConfig,
) -> bool {
    let mut modified = false;

    for (raw_table_key, raw_table_cfg) in tables {
        let Some((table_id, _)) = normalize_legacy_table_key(raw_table_key) else {
            continue;
        };
        if existing_tables.contains_key(&table_id) {
            continue;
        }
        let Some(table_obj) = raw_table_cfg.as_object() else {
            continue;
        };

        let page_size = table_obj
            .get("rows")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|size| ALLOWED_TABLE_PAGE_SIZES.contains(size));

        let hidden_columns: Vec<String> = table_obj
            .get("columns")
            .and_then(Value::as_array)
            .map(|cols| {
                cols.iter()
                    .filter_map(|col| {
                        let obj = col.as_object()?;
                        if obj.get("visible").and_then(Value::as_bool) != Some(false) {
                            return None;
                        }
                        let field = obj.get("field").and_then(Value::as_str)?.trim();
                        (!field.is_empty()).then(|| field.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();

        if page_size.is_none() && hidden_columns.is_empty() {
            continue;
        }

        config.update_table_config(
            &table_id,
            PersistedTableConfig {
                page_size,
                hidden_columns,
                ..PersistedTableConfig::default()
            },
        );
        modified = true;
    }

    modified
}

fn migrate_cluster_table_entry(
    cluster_id: &str,
    table_id: &str,
    view_id: Option<&'static str>,
    filter_obj: &Map<String, Value>,
    existing_clusters: &HashMap<String, HashMap<String, PersistedClusterTableFilters>>,
    existing_ns_by_view: &HashMap<String, HashMap<String, Vec<String>>>,
    config: &mut OrbitConfig,
) -> (bool, bool) {
    let mut table_prefs_modified = false;
    let mut ns_by_view_modified = false;

    let has_native_cluster_table = existing_clusters
        .get(cluster_id)
        .is_some_and(|m| m.contains_key(table_id));

    if !has_native_cluster_table {
        let search_query = filter_obj
            .get("searchQuery")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_string();

        let extra_filters: HashMap<String, String> = filter_obj
            .get("extraFilters")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| {
                        let key = k.trim();
                        let val = v.as_str()?.trim();
                        (!key.is_empty() && !val.is_empty())
                            .then(|| (key.to_string(), val.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default();

        if !search_query.is_empty() || !extra_filters.is_empty() {
            config.update_cluster_table_filters(
                cluster_id,
                table_id,
                PersistedClusterTableFilters {
                    search_query,
                    extra_filters,
                },
            );
            table_prefs_modified = true;
        }
    }

    if let Some(view_id) = view_id {
        let has_native_ns = existing_ns_by_view
            .get(cluster_id)
            .is_some_and(|m| m.contains_key(view_id));

        if !has_native_ns
            && let Some(ns_arr) = filter_obj
                .get("selectedNamespace")
                .and_then(Value::as_array)
        {
            let namespaces: Vec<String> = ns_arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|ns| !ns.is_empty() && !ns.eq_ignore_ascii_case("all"))
                .map(str::to_string)
                .collect();

            if !namespaces.is_empty() {
                config.update_selected_namespaces_for_cluster_view(cluster_id, view_id, namespaces);
                ns_by_view_modified = true;
            }
        }
    }

    (table_prefs_modified, ns_by_view_modified)
}

fn migrate_cluster_table_filters(
    clusters: &Map<String, Value>,
    existing_clusters: &HashMap<String, HashMap<String, PersistedClusterTableFilters>>,
    existing_ns_by_view: &HashMap<String, HashMap<String, Vec<String>>>,
    config: &mut OrbitConfig,
) -> (bool, bool) {
    let mut table_prefs_modified = false;
    let mut ns_by_view_modified = false;

    for (raw_cluster_id, raw_cluster_tables) in clusters {
        let cluster_id = raw_cluster_id.trim();
        let Some(cluster_tables) = raw_cluster_tables
            .as_object()
            .filter(|_| !cluster_id.is_empty())
        else {
            continue;
        };

        for (raw_table_key, raw_filter) in cluster_tables {
            let Some((table_id, view_id)) = normalize_legacy_table_key(raw_table_key) else {
                continue;
            };
            let Some(filter_obj) = raw_filter.as_object() else {
                continue;
            };
            let (table_mod, ns_mod) = migrate_cluster_table_entry(
                cluster_id,
                &table_id,
                view_id,
                filter_obj,
                existing_clusters,
                existing_ns_by_view,
                config,
            );
            table_prefs_modified |= table_mod;
            ns_by_view_modified |= ns_mod;
        }
    }

    (table_prefs_modified, ns_by_view_modified)
}

fn migrate_table_preferences(
    legacy_store: &Map<String, Value>,
    config: &mut OrbitConfig,
    migrated_keys: &mut Vec<String>,
) -> bool {
    let Some(raw) = legacy_store.get("orbit_table_filter_preferences") else {
        return false;
    };
    let Some(root) = parse_store_object(raw) else {
        return false;
    };

    let existing_prefs = config.table_preferences();
    let existing_ns_by_view = config.selected_namespaces_by_view_map();
    let mut table_prefs_modified = false;
    let mut ns_by_view_modified = false;

    if let Some(tables) = root.get("tables").and_then(Value::as_object) {
        table_prefs_modified |=
            migrate_global_table_configs(tables, &existing_prefs.tables, config);
    }

    if let Some(clusters) = root.get("clusters").and_then(Value::as_object) {
        let (cluster_tables_mod, cluster_ns_mod) = migrate_cluster_table_filters(
            clusters,
            &existing_prefs.clusters,
            &existing_ns_by_view,
            config,
        );
        table_prefs_modified |= cluster_tables_mod;
        ns_by_view_modified |= cluster_ns_mod;
    }

    if table_prefs_modified {
        record_migrated_key(migrated_keys, "tablePreferences");
    }
    if ns_by_view_modified {
        record_migrated_key(migrated_keys, "selectedNamespacesByView");
    }

    table_prefs_modified || ns_by_view_modified
}

fn map_legacy_tab_to_view_id(
    route: &str,
    path: &str,
    query: Option<&Map<String, Value>>,
) -> Option<&'static str> {
    let tab = query
        .and_then(|q| q.get("tab"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase());
    let tab_ref = tab.as_deref();

    let norm_route = route.trim().to_ascii_lowercase();
    let norm_path = path.trim().to_ascii_lowercase();
    let norm_path = if norm_path.len() > 1 {
        norm_path.trim_end_matches('/')
    } else {
        norm_path.as_str()
    };

    match (norm_route.as_str(), norm_path) {
        ("dashboard", _) | ("", "/") => Some("core-overview"),
        ("nodes", _) | (_, "/nodes") => Some("core-nodes"),
        ("namespaces", _) | (_, "/namespaces") => Some("core-namespaces"),
        ("events", _) | (_, "/events") => Some("core-events"),
        (_, "/pods") => Some("workloads-pods"),
        ("workloads", _) | (_, "/workloads") => match tab_ref {
            Some("overview") => Some("workloads-overview"),
            Some("pods") => Some("workloads-pods"),
            Some("statefulsets") => Some("workloads-statefulsets"),
            Some("daemonsets") => Some("workloads-daemonsets"),
            Some("replicasets") => Some("workloads-replicasets"),
            Some("jobs") => Some("workloads-jobs"),
            Some("cronjobs") => Some("workloads-cronjobs"),
            Some("hpas") => Some("workloads-hpas"),
            Some("deployments") | None => Some("workloads-deployments"),
            _ => None,
        },
        ("network", _) | (_, "/network") => match tab_ref {
            Some("ingresses") => Some("network-ingresses"),
            Some("port-forward" | "portforward") => Some("network-port-forward"),
            Some("services") | None => Some("network-services"),
            _ => None,
        },
        ("configmaps-secrets", _) | (_, "/config") => match tab_ref {
            Some("secrets") => Some("config-secrets"),
            Some("configmaps") | None => Some("config-configmaps"),
            _ => None,
        },
        ("storage", _) | (_, "/storage") => match tab_ref {
            Some("pvs") => Some("storage-pvs"),
            Some("pvcs") => Some("storage-pvcs"),
            Some("classes" | "storage-classes") => Some("storage-classes"),
            Some("overview") | None => Some("storage-overview"),
            _ => None,
        },
        ("policies", _) | (_, "/policies") => match tab_ref {
            Some("network") => Some("security-network"),
            Some("pod-security") => Some("security-pod-security"),
            Some("resource") => Some("security-resource"),
            Some("admission") => Some("security-admission"),
            Some("overview") | None => Some("security-overview"),
            _ => None,
        },
        ("settings", _) | (_, "/settings") => Some("settings"),
        _ => None,
    }
}

fn migrate_workspace_tabs(
    legacy_store: &Map<String, Value>,
    config: &mut OrbitConfig,
    migrated_keys: &mut Vec<String>,
) -> bool {
    const PREFIX: &str = "orbit_app_tabs_";
    let mut modified = false;

    for (key, raw_val) in legacy_store {
        let Some(cluster_id) = key.strip_prefix(PREFIX).map(str::trim) else {
            continue;
        };
        if cluster_id.is_empty() || config.workspace_tabs_for_cluster(cluster_id).is_some() {
            continue;
        }
        let Some(obj) = parse_store_object(raw_val) else {
            continue;
        };
        let Some(raw_tabs) = obj.get("tabs").and_then(Value::as_array) else {
            continue;
        };

        let active_tab_id = obj
            .get("activeTabId")
            .and_then(Value::as_str)
            .map(str::trim);

        let mut open_tabs: Vec<String> = Vec::new();
        let mut active_view: Option<String> = None;

        for tab_val in raw_tabs {
            let Some(tab_obj) = tab_val.as_object() else {
                continue;
            };
            let route = tab_obj.get("route").and_then(Value::as_str).unwrap_or("");
            let path = tab_obj.get("path").and_then(Value::as_str).unwrap_or("");
            let query = tab_obj.get("query").and_then(Value::as_object);

            let Some(view_id) = map_legacy_tab_to_view_id(route, path, query) else {
                continue;
            };
            if !open_tabs.iter().any(|existing| existing == view_id) {
                open_tabs.push(view_id.to_string());
            }
            if active_view.is_none()
                && let Some(active_id) = active_tab_id
                && tab_obj.get("id").and_then(Value::as_str).map(str::trim) == Some(active_id)
            {
                active_view = Some(view_id.to_string());
            }
        }

        if open_tabs.is_empty() {
            continue;
        }

        config.update_workspace_tabs_for_cluster(cluster_id, open_tabs, active_view);
        modified = true;
    }

    if modified {
        record_migrated_key(migrated_keys, "workspaceTabs");
    }

    modified
}

fn reconcile_legacy_config_aliases(
    config: &mut OrbitConfig,
    migrated_keys: &mut Vec<String>,
) -> bool {
    const ALIASES: [(&str, &str); 2] = [
        ("custom_kubeconfig_paths", "customKubeconfigPaths"),
        ("max_log_files", "maxLogFiles"),
    ];
    let mut modified = false;
    for (legacy_key, canonical_key) in ALIASES {
        if let Some(val) = config.values.remove(legacy_key) {
            if !config.values.contains_key(canonical_key) {
                config.values.insert(canonical_key.to_string(), val);
                record_migrated_key(migrated_keys, canonical_key);
            }
            modified = true;
        }
    }
    modified
}

fn reconcile_kubeconfigs_dir(
    config_dir: &Path,
    config: &mut OrbitConfig,
    migrated_keys: &mut Vec<String>,
) -> Result<usize, String> {
    let kubeconfigs_dir = config_dir.join("kubeconfigs");
    if !kubeconfigs_dir.is_dir() {
        return Ok(0);
    }

    let entries = fs::read_dir(&kubeconfigs_dir)
        .map_err(|err| format!("Failed to scan {:?}: {err}", kubeconfigs_dir))?;

    let mut discovered: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_yaml = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("yaml") || ext.eq_ignore_ascii_case("yml"));
        if is_yaml {
            discovered.push(path);
        }
    }
    discovered.sort();

    let mut paths = config.custom_kubeconfig_paths();
    let mut added = 0usize;

    for file_path in discovered {
        let normalized = OrbitConfig::normalize_path(&file_path.to_string_lossy());
        let already_present = paths
            .iter()
            .any(|p| OrbitConfig::normalize_path(p).eq_ignore_ascii_case(&normalized));
        if !already_present {
            paths.push(normalized);
            added += 1;
        }
    }

    if added > 0 {
        config.values.insert(
            "customKubeconfigPaths".to_string(),
            serde_json::json!(paths),
        );
        record_migrated_key(migrated_keys, "customKubeconfigPaths");
    }

    Ok(added)
}

/// Production entrypoint: resolves paths from `OrbitConfig::config_dir()` and OS env vars.
/// Never panics; logs warnings on I/O or parse errors.
pub fn run_native_storage_migration() -> MigrationOutcome {
    let Some(config_dir) = OrbitConfig::config_dir() else {
        return MigrationOutcome::SkippedNoConfigDir;
    };
    run_native_storage_migration_in_dir(&config_dir)
}

/// Fast-path entrypoint for a pre-resolved config directory.
/// Checks `migration.json` schemaVersion before resolving legacy Tauri store paths.
pub fn run_native_storage_migration_in_dir(config_dir: &Path) -> MigrationOutcome {
    let marker_path = config_dir.join(MIGRATION_MARKER_FILENAME);
    if let Some(schema_version) = read_migration_schema_version(&marker_path)
        && schema_version >= CURRENT_MIGRATION_SCHEMA_VERSION
    {
        return MigrationOutcome::AlreadyMigrated { schema_version };
    }

    let paths = MigrationPaths {
        config_dir: config_dir.to_path_buf(),
        legacy_tauri_store: default_legacy_tauri_store_path(),
    };
    run_native_storage_migration_with_paths(&paths)
}

/// Deterministic, testable entrypoint using explicit paths (no global env mutation required).
pub fn run_native_storage_migration_with_paths(paths: &MigrationPaths) -> MigrationOutcome {
    let marker_path = paths.config_dir.join(MIGRATION_MARKER_FILENAME);
    if let Some(schema_version) = read_migration_schema_version(&marker_path)
        && schema_version >= CURRENT_MIGRATION_SCHEMA_VERSION
    {
        return MigrationOutcome::AlreadyMigrated { schema_version };
    }

    let legacy_store_path = paths
        .legacy_tauri_store
        .as_ref()
        .filter(|path| path.is_file());
    let legacy_store_found = legacy_store_path.is_some();

    let mut warnings = Vec::new();
    let mut migrated_keys = Vec::new();
    let mut reconciled_kubeconfigs = 0;

    let legacy_store = match legacy_store_path {
        Some(path) => match load_legacy_tauri_store(path) {
            Ok(map) => Some(map),
            Err(err) => {
                tracing::warn!(path = ?path, error = %err, "Skipping unreadable legacy Tauri store");
                warnings.push(err);
                None
            }
        },
        None => None,
    };

    let config_path = paths.config_dir.join("config.json");
    let mut config_persist_failed = false;
    match load_existing_native_config(&config_path) {
        Ok(mut config) => {
            let mut config_modified = false;
            config_modified |= reconcile_legacy_config_aliases(&mut config, &mut migrated_keys);

            match reconcile_kubeconfigs_dir(&paths.config_dir, &mut config, &mut migrated_keys) {
                Ok(count) => {
                    reconciled_kubeconfigs = count;
                    if count > 0 {
                        config_modified = true;
                    }
                }
                Err(err) => {
                    tracing::warn!(error = %err, "Failed to reconcile kubeconfigs directory");
                    warnings.push(err);
                }
            }

            if let Some(ref store) = legacy_store {
                config_modified |=
                    migrate_appearance_and_theme(store, &mut config, &mut migrated_keys);
                config_modified |=
                    migrate_keyboard_shortcuts(store, &mut config, &mut migrated_keys);
                config_modified |=
                    migrate_table_preferences(store, &mut config, &mut migrated_keys);
                config_modified |= migrate_workspace_tabs(store, &mut config, &mut migrated_keys);
            }
            if config_modified && let Err(err) = write_json_atomic(&config_path, &config.values) {
                tracing::warn!(path = ?config_path, error = %err, "Failed to persist migrated config.json");
                warnings.push(err);
                migrated_keys.clear();
                reconciled_kubeconfigs = 0;
                config_persist_failed = true;
            }
        }
        Err(err) => {
            tracing::warn!(path = ?config_path, error = %err, "Leaving unreadable native config.json untouched");
            warnings.push(err);
        }
    }

    let mut marker = MigrationMarker {
        schema_version: CURRENT_MIGRATION_SCHEMA_VERSION,
        migrated_at: chrono::Utc::now().to_rfc3339(),
        legacy_store_found,
        migrated_keys,
        reconciled_kubeconfigs,
        warnings,
    };

    if !config_persist_failed && let Err(err) = write_json_atomic(&marker_path, &marker) {
        tracing::warn!(path = ?marker_path, error = %err, "Failed to persist migration marker");
        marker.warnings.push(err);
    }

    MigrationOutcome::Completed(marker)
}

#[cfg(test)]
#[path = "tests/migration.rs"]
mod tests;
