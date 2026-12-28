pub mod codec;
pub mod reader;
pub mod values;

pub use reader::{get_helm_release_detail, list_helm_releases};

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const HELM_FETCH_TIMEOUT: Duration = Duration::from_secs(15);
pub const HELM_RELEASE_LABEL_SELECTOR: &str = "owner=helm";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HelmStorageDriver {
    Secret,
    ConfigMap,
}

impl HelmStorageDriver {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Secret => "secret",
            Self::ConfigMap => "configmap",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelmReleaseSummary {
    pub name: String,
    pub namespace: String,
    pub chart_name: String,
    pub chart_version: String,
    pub app_version: String,
    pub revision: i64,
    pub total_revisions: usize,
    pub status: String,
    pub updated_at: Option<String>,
    pub updated_age: String,
    pub description: String,
    pub driver: HelmStorageDriver,
}

impl HelmReleaseSummary {
    /// Formatted `chart-version` display string (e.g. `ingress-nginx-4.11.0`).
    pub fn chart_display(&self) -> String {
        match (self.chart_name.is_empty(), self.chart_version.is_empty()) {
            (true, true) => String::new(),
            (false, true) => self.chart_name.clone(),
            (true, false) => self.chart_version.clone(),
            (false, false) => format!("{}-{}", self.chart_name, self.chart_version),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelmRevisionInfo {
    pub revision: i64,
    pub status: String,
    pub chart_name: String,
    pub chart_version: String,
    pub app_version: String,
    pub updated_at: Option<String>,
    pub updated_age: String,
    pub description: String,
    pub driver: HelmStorageDriver,
    pub is_latest: bool,
}

impl HelmRevisionInfo {
    pub fn chart_display(&self) -> String {
        match (self.chart_name.is_empty(), self.chart_version.is_empty()) {
            (true, true) => String::new(),
            (false, true) => self.chart_name.clone(),
            (true, false) => self.chart_version.clone(),
            (false, false) => format!("{}-{}", self.chart_name, self.chart_version),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelmReleaseDetail {
    pub name: String,
    pub namespace: String,
    pub revision: i64,
    pub latest_revision: i64,
    pub status: String,
    pub chart_name: String,
    pub chart_version: String,
    pub app_version: String,
    pub first_deployed: Option<String>,
    pub last_deployed: Option<String>,
    pub updated_age: String,
    pub description: String,
    pub notes: String,
    pub driver: HelmStorageDriver,
    pub user_values_yaml: String,
    pub computed_values_yaml: String,
    pub manifest: String,
    pub revisions: Vec<HelmRevisionInfo>,
}

impl HelmReleaseDetail {
    pub fn chart_display(&self) -> String {
        match (self.chart_name.is_empty(), self.chart_version.is_empty()) {
            (true, true) => String::new(),
            (false, true) => self.chart_name.clone(),
            (true, false) => self.chart_version.clone(),
            (false, false) => format!("{}-{}", self.chart_name, self.chart_version),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelmError {
    Forbidden(String),
    NotFound(String),
    Timeout(String),
    Api(String),
    Decode(String),
}

impl HelmError {
    pub fn is_forbidden(&self) -> bool {
        matches!(self, Self::Forbidden(_))
    }
}

impl fmt::Display for HelmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Forbidden(msg)
            | Self::NotFound(msg)
            | Self::Timeout(msg)
            | Self::Api(msg)
            | Self::Decode(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for HelmError {}

#[cfg(test)]
#[path = "../tests/helm.rs"]
mod tests;
