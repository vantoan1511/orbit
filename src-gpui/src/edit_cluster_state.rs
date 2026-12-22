use orbit_core::kubernetes::kubeconfig_import::{
    ClusterConfigSource, ClusterConnectionPatch, ClusterEditDetails, ManualAuthType,
    UpdateClusterRequest,
};
use orbit_core::kubernetes::models::{ClusterCustomization, ClusterInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditClusterTab {
    #[default]
    General,
    Connection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditClusterFieldId {
    Alias,
    Description,
    TagInput,
    ServerUrl,
    Token,
    ClientCert,
    ClientKey,
    Username,
    Password,
    CaCert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditClusterKeyResult {
    Ignored,
    Consumed,
    CloseModal,
    Submit,
}

#[derive(Debug, Clone, Default)]
pub struct EditClusterModalState {
    pub is_open: bool,
    pub cluster_id: String,
    pub is_active: bool,
    pub active_tab: EditClusterTab,
    pub focused_field: Option<EditClusterFieldId>,

    // Async details load
    pub is_loading_details: bool,
    pub details_sync_pending: bool,
    pub details_error: Option<String>,
    pub source: Option<ClusterConfigSource>,
    pub auth_type_label: String,
    pub initial_server_url: String,
    pub initial_auth_type: Option<ManualAuthType>,
    pub initial_username: String,
    pub initial_insecure_skip_tls_verify: bool,
    pub has_token: bool,
    pub has_client_cert: bool,
    pub has_client_key: bool,
    pub has_password: bool,
    pub has_ca_cert: bool,

    // General metadata
    pub alias: String,
    pub description: String,
    pub color: Option<String>,
    pub tags: Vec<String>,
    pub tag_input: String,
    pub safe_mode: bool,

    // Connection & auth (Orbit-managed only)
    pub server_url: String,
    pub auth_type: Option<ManualAuthType>,
    pub token: String,
    pub client_cert_data: String,
    pub client_key_data: String,
    pub username: String,
    pub password: String,
    pub insecure_skip_tls_verify: bool,
    pub ca_cert_data: String,
    pub clear_ca_cert: bool,

    // Submission
    pub is_submitting: bool,
    pub submit_error: Option<String>,
}

impl EditClusterModalState {
    pub fn open(&mut self, cluster: &ClusterInfo, is_active: bool) {
        let initial_url = cluster.server_url.clone().unwrap_or_default();
        *self = Self {
            is_open: true,
            cluster_id: cluster.id.clone(),
            is_active,
            active_tab: EditClusterTab::General,
            is_loading_details: true,
            alias: cluster.alias.clone().unwrap_or_default(),
            description: cluster.description.clone().unwrap_or_default(),
            color: cluster.color.clone(),
            tags: cluster.tags.clone(),
            safe_mode: cluster.safe_mode,
            initial_server_url: initial_url.clone(),
            server_url: initial_url,
            ..Self::default()
        };
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.is_loading_details = false;
        self.is_submitting = false;
        self.focused_field = None;
    }

    pub fn is_orbit_managed(&self) -> bool {
        matches!(self.source, Some(ClusterConfigSource::OrbitManaged { .. }))
    }

    pub fn source_file_path(&self) -> Option<&str> {
        match self.source.as_ref()? {
            ClusterConfigSource::OrbitManaged { file_path } => Some(file_path.as_str()),
            ClusterConfigSource::External { file_path } => file_path.as_deref(),
        }
    }

    pub fn display_name(&self) -> String {
        let trimmed = self.alias.trim();
        if trimmed.is_empty() {
            self.cluster_id.clone()
        } else {
            trimmed.to_string()
        }
    }

    pub fn apply_details(&mut self, details: &ClusterEditDetails) -> bool {
        if !self.is_open || details.cluster_id != self.cluster_id {
            return false;
        }
        let server_url = details.server_url.clone().unwrap_or_default();
        let username = details.username.clone().unwrap_or_default();

        self.is_loading_details = false;
        self.details_sync_pending = true;
        self.details_error = None;
        self.source = Some(details.source.clone());
        self.auth_type_label = details.auth_type_label.clone();
        self.initial_server_url = server_url.clone();
        self.initial_auth_type = details.editable_auth_type;
        self.initial_username = username.clone();
        self.initial_insecure_skip_tls_verify = details.insecure_skip_tls_verify;
        self.has_token = details.has_token;
        self.has_client_cert = details.has_client_cert;
        self.has_client_key = details.has_client_key;
        self.has_password = details.has_password;
        self.has_ca_cert = details.has_ca_cert;

        self.server_url = server_url;
        self.auth_type = details.editable_auth_type;
        self.username = username;
        self.insecure_skip_tls_verify = details.insecure_skip_tls_verify;
        self.clear_ca_cert = false;
        true
    }

    pub fn apply_details_failed(&mut self, cluster_id: &str, message: &str) -> bool {
        if !self.is_open || cluster_id != self.cluster_id {
            return false;
        }
        self.is_loading_details = false;
        self.details_error = Some(message.to_string());
        true
    }

    pub fn set_tab(&mut self, tab: EditClusterTab) {
        self.active_tab = tab;
        self.submit_error = None;
    }

    pub fn add_tag(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        if !self.tags.iter().any(|t| t == trimmed) {
            self.tags.push(trimmed.to_string());
        }
    }

    pub fn commit_tag_input(&mut self) {
        let raw = std::mem::take(&mut self.tag_input);
        self.add_tag(&raw);
    }

    pub fn remove_tag(&mut self, tag: &str) {
        self.tags.retain(|t| t != tag);
    }

    pub fn set_field_text(&mut self, field: EditClusterFieldId, value: String) {
        match field {
            EditClusterFieldId::Alias => self.alias = value,
            EditClusterFieldId::Description => self.description = value,
            EditClusterFieldId::TagInput => self.tag_input = value,
            EditClusterFieldId::ServerUrl => self.server_url = value,
            EditClusterFieldId::Token => self.token = value,
            EditClusterFieldId::ClientCert => self.client_cert_data = value,
            EditClusterFieldId::ClientKey => self.client_key_data = value,
            EditClusterFieldId::Username => self.username = value,
            EditClusterFieldId::Password => self.password = value,
            EditClusterFieldId::CaCert => {
                if !value.trim().is_empty() {
                    self.clear_ca_cert = false;
                }
                self.ca_cert_data = value;
            }
        }
        self.submit_error = None;
    }

    pub fn has_connection_changes(&self) -> bool {
        if !self.is_orbit_managed() {
            return false;
        }
        self.server_url.trim() != self.initial_server_url.trim()
            || self.auth_type != self.initial_auth_type
            || !self.token.trim().is_empty()
            || !self.client_cert_data.trim().is_empty()
            || !self.client_key_data.trim().is_empty()
            || self.username.trim() != self.initial_username.trim()
            || !self.password.trim().is_empty()
            || self.insecure_skip_tls_verify != self.initial_insecure_skip_tls_verify
            || !self.ca_cert_data.trim().is_empty()
            || self.clear_ca_cert
    }

    pub fn will_reconnect_on_save(&self) -> bool {
        self.is_active && self.has_connection_changes()
    }

    pub fn can_submit(&self) -> bool {
        self.is_open && !self.is_submitting
    }

    pub fn submit_label(&self) -> &'static str {
        if self.is_submitting {
            if self.will_reconnect_on_save() {
                "Saving & Reconnecting..."
            } else {
                "Saving..."
            }
        } else {
            "Save Changes"
        }
    }

    pub fn build_request(&self) -> Result<UpdateClusterRequest, String> {
        let alias = (!self.alias.trim().is_empty()).then(|| self.alias.trim().to_string());
        let description =
            (!self.description.trim().is_empty()).then(|| self.description.trim().to_string());
        let customization = ClusterCustomization {
            alias,
            tags: self.tags.clone(),
            color: self.color.clone(),
            description,
            safe_mode: self.safe_mode,
        };

        let connection_patch = if self.has_connection_changes() {
            let trimmed_url = self.server_url.trim();
            if trimmed_url.is_empty() {
                return Err("API server URL is required".to_string());
            }

            let switched_auth = self.auth_type != self.initial_auth_type;
            if self.auth_type == Some(ManualAuthType::Basic) && self.username.trim().is_empty() {
                return Err("Username is required for Basic authentication".to_string());
            }
            if switched_auth {
                match self.auth_type {
                    Some(ManualAuthType::Token) if self.token.trim().is_empty() => {
                        return Err("Bearer token is required for Token authentication".to_string());
                    }
                    Some(ManualAuthType::Certificate)
                        if self.client_cert_data.trim().is_empty()
                            || self.client_key_data.trim().is_empty() =>
                    {
                        return Err(
                            "Client certificate and key are required for Certificate authentication"
                                .to_string(),
                        );
                    }
                    Some(ManualAuthType::Basic)
                        if self.username.trim().is_empty() || self.password.trim().is_empty() =>
                    {
                        return Err(
                            "Username and password are required for Basic authentication"
                                .to_string(),
                        );
                    }
                    _ => {}
                }
            }

            let opt_non_empty = |s: &str| {
                let t = s.trim();
                (!t.is_empty()).then(|| t.to_string())
            };

            let server_url = (trimmed_url != self.initial_server_url.trim())
                .then(|| trimmed_url.to_string());
            let insecure_skip_tls_verify = (self.insecure_skip_tls_verify
                != self.initial_insecure_skip_tls_verify)
                .then_some(self.insecure_skip_tls_verify);

            let auth_type = if switched_auth
                || !self.token.trim().is_empty()
                || !self.client_cert_data.trim().is_empty()
                || !self.client_key_data.trim().is_empty()
                || self.username.trim() != self.initial_username.trim()
                || !self.password.trim().is_empty()
            {
                self.auth_type
            } else {
                None
            };

            Some(ClusterConnectionPatch {
                server_url,
                auth_type,
                token: opt_non_empty(&self.token),
                client_cert_data: opt_non_empty(&self.client_cert_data),
                client_key_data: opt_non_empty(&self.client_key_data),
                username: opt_non_empty(&self.username),
                password: opt_non_empty(&self.password),
                insecure_skip_tls_verify,
                ca_cert_data: opt_non_empty(&self.ca_cert_data),
                clear_ca_cert: self.clear_ca_cert,
            })
        } else {
            None
        };

        Ok(UpdateClusterRequest {
            cluster_id: self.cluster_id.clone(),
            customization,
            connection_patch,
        })
    }

    pub fn handle_key_input(&mut self, key: &str) -> EditClusterKeyResult {
        if !self.is_open {
            return EditClusterKeyResult::Ignored;
        }
        match key {
            "escape" => {
                if self.is_submitting {
                    EditClusterKeyResult::Consumed
                } else {
                    EditClusterKeyResult::CloseModal
                }
            }
            "enter" if self.focused_field.is_none() => {
                if self.can_submit() {
                    EditClusterKeyResult::Submit
                } else {
                    EditClusterKeyResult::Consumed
                }
            }
            _ => EditClusterKeyResult::Ignored,
        }
    }
}
