use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use gpui::component::{
    Disableable as _, IndexPath, Selectable as _, Sizable as _,
    alert::Alert,
    button::{Button, ButtonGroup, ButtonVariants as _},
    form::{field, v_form},
    input::{
        AutoClosingPair, BracketPair, Editor, EditorState, IndentationRules, Input, InputState,
        SyntaxContext, TabSize, language_config::LanguageConfig, set_language_config,
    },
    select::{SearchableVec, Select, SelectState},
    switch::Switch,
    tab::{Tab, TabBar},
};
use gpui::{
    AnyElement, App, Entity, Focusable as _, FontWeight, SharedString, Subscription, Window, div,
    prelude::*, px,
};
use lucide_icons::Icon;
use orbit_core::kubernetes::edit_forms::{
    EditFormModel, EditMode, KeyValueEntry, apply_edit_form, extract_edit_form,
    format_editable_resource_yaml, is_valid_k8s_label, is_valid_k8s_name,
    merge_preserved_server_fields, transition_edit_mode, validate_edit_form,
};
use orbit_core::kubernetes::models::ResourceApiScope;
use orbit_core::kubernetes::raw::{
    parse_resource_yaml, prepare_manifest_for_clone, resolve_resource_scope,
};
use serde_json::Value;

use crate::icons::render_icon;
use crate::navigation::{EditTabTarget, WorkspaceTab};
use crate::theme::{OrbitTheme, apply_text_step};

const SECRET_TYPE_PRESETS: &[&str] = &[
    "Opaque",
    "kubernetes.io/tls",
    "kubernetes.io/dockerconfigjson",
    "kubernetes.io/basic-auth",
];

const PV_RECLAIM_POLICIES: &[&str] = &["Retain", "Delete", "Recycle"];

const PV_ACCESS_MODES: &[&str] = &[
    "ReadWriteOnce",
    "ReadOnlyMany",
    "ReadWriteMany",
    "ReadWriteOncePod",
];

pub fn yaml_language_config() -> LanguageConfig {
    let mut config = LanguageConfig::default()
        .brackets([BracketPair::new("{", "}"), BracketPair::new("[", "]")])
        .auto_closing_pairs(
            [
                AutoClosingPair::new("{", "}"),
                AutoClosingPair::new("[", "]"),
                AutoClosingPair::new("\"", "\""),
                AutoClosingPair::new("'", "'"),
            ]
            .into_iter()
            .map(|pair| pair.not_in([SyntaxContext::String, SyntaxContext::Comment])),
        );

    if let (Ok(increase), Ok(decrease)) = (
        regex::Regex::new(r"(?::|\|[+-]?|>[+-]?|[\{\[])\s*$"),
        regex::Regex::new(r"^\s*[\}\]]"),
    ) {
        config = config.indentation_rules(IndentationRules::new(increase, decrease));
    }

    config
}

struct YamlLanguageConfigRegistered;
impl gpui::Global for YamlLanguageConfigRegistered {}

pub fn ensure_yaml_language_config_registered(cx: &mut App) -> bool {
    if cx.try_global::<YamlLanguageConfigRegistered>().is_some() {
        return false;
    }
    set_language_config("yaml", yaml_language_config(), cx);
    cx.set_global(YamlLanguageConfigRegistered);
    true
}

pub fn register_yaml_language_config(cx: &mut App) {
    let _ = ensure_yaml_language_config_registered(cx);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditTabStatus {
    Loading,
    Ready,
    Saving,
    LoadError(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditFormSubTab {
    General,
    #[default]
    Data,
    Metadata,
    PodSpec,
    Containers,
    Storage,
    Selector,
    Ports,
    Rules,
    Tls,
    Taints,
    Metrics,
    Ingress,
    Egress,
    Limits,
    Webhooks,
}

fn initial_sub_tab_for_kind(kind: &str) -> EditFormSubTab {
    match kind {
        "Deployment"
        | "StatefulSet"
        | "DaemonSet"
        | "ReplicaSet"
        | "Job"
        | "CronJob"
        | "Service"
        | "Ingress"
        | "Node"
        | "HorizontalPodAutoscaler"
        | "NetworkPolicy"
        | "ResourceQuota" => EditFormSubTab::General,
        "LimitRange" => EditFormSubTab::Limits,
        "MutatingWebhookConfiguration" | "ValidatingWebhookConfiguration" => {
            EditFormSubTab::Webhooks
        }
        "Pod" => EditFormSubTab::Metadata,
        _ => EditFormSubTab::Data,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingCloseTabsAction {
    CloseSingle(WorkspaceTab),
    CloseOthers(WorkspaceTab),
    CloseRight(WorkspaceTab),
    CloseSubset(Vec<WorkspaceTab>),
    CloseAll,
}

#[derive(Debug, Clone)]
pub struct EditSessionState {
    pub target: EditTabTarget,
    pub mode: EditMode,
    pub status: EditTabStatus,
    pub active_sub_tab: EditFormSubTab,
    pub active_container_index: usize,
    pub load_request_id: u64,
    pub save_request_id: Option<u64>,
    pub initial_yaml: String,
    pub yaml_content: String,
    pub raw_data: Option<Value>,
    pub form_model: Option<EditFormModel>,
    pub create_name: String,
    pub create_namespace: Option<String>,
    pub yaml_parse_error: Option<String>,
    pub inline_error: Option<String>,
    pub form_validation_error: Option<String>,
    pub form_structure_revision: u64,
}

pub fn is_namespaced_kind(kind: &str) -> bool {
    resolve_resource_scope(kind) == Some(ResourceApiScope::Namespaced)
}

fn apply_create_metadata(raw: &mut Value, name: &str, namespace: Option<&str>, namespaced: bool) {
    let Some(root) = raw.as_object_mut() else {
        return;
    };
    let meta = root
        .entry("metadata".to_string())
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if !meta.is_object() {
        *meta = Value::Object(serde_json::Map::new());
    }
    if let Some(meta_map) = meta.as_object_mut() {
        meta_map.insert("name".to_string(), Value::String(name.trim().to_string()));
        if namespaced {
            let ns = namespace.unwrap_or("").trim().to_string();
            meta_map.insert("namespace".to_string(), Value::String(ns));
        } else {
            meta_map.remove("namespace");
        }
    }
}

impl EditSessionState {
    pub fn new(target: EditTabTarget, load_request_id: u64) -> Self {
        let active_sub_tab = initial_sub_tab_for_kind(&target.kind);
        let create_name = target.name.clone();
        let create_namespace = target.namespace.clone();
        Self {
            target,
            mode: EditMode::Form,
            status: EditTabStatus::Loading,
            active_sub_tab,
            active_container_index: 0,
            load_request_id,
            save_request_id: None,
            initial_yaml: String::new(),
            yaml_content: String::new(),
            raw_data: None,
            form_model: None,
            create_name,
            create_namespace,
            yaml_parse_error: None,
            inline_error: None,
            form_validation_error: None,
            form_structure_revision: 0,
        }
    }

    pub fn new_create(target: EditTabTarget, manifest: Value) -> Self {
        let mut session = Self::new_clone_loading(target, 0);
        session.populate_create_manifest(manifest);
        session
    }

    pub fn new_clone_loading(target: EditTabTarget, load_request_id: u64) -> Self {
        let active_sub_tab = initial_sub_tab_for_kind(&target.kind);
        let create_namespace = target.namespace.clone();
        Self {
            target,
            mode: EditMode::Form,
            status: EditTabStatus::Loading,
            active_sub_tab,
            active_container_index: 0,
            load_request_id,
            save_request_id: None,
            initial_yaml: String::new(),
            yaml_content: String::new(),
            raw_data: None,
            form_model: None,
            create_name: String::new(),
            create_namespace,
            yaml_parse_error: None,
            inline_error: None,
            form_validation_error: None,
            form_structure_revision: 0,
        }
    }

    fn populate_create_manifest(&mut self, mut manifest: Value) {
        let namespaced = is_namespaced_kind(&self.target.kind);
        self.create_name = manifest
            .get("metadata")
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        self.create_namespace = if namespaced {
            let ns = manifest
                .get("metadata")
                .and_then(|m| m.get("namespace"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| self.target.namespace.clone())
                .unwrap_or_else(|| "default".to_string());
            Some(ns)
        } else {
            None
        };
        apply_create_metadata(
            &mut manifest,
            &self.create_name,
            self.create_namespace.as_deref(),
            namespaced,
        );
        let editable_yaml = format_editable_resource_yaml(&manifest).unwrap_or_default();
        let form = extract_edit_form(&self.target.kind, &manifest);
        self.raw_data = Some(manifest);
        self.form_model = Some(form);
        self.clamp_active_container_index();
        self.initial_yaml = editable_yaml.clone();
        self.yaml_content = editable_yaml;
        self.status = EditTabStatus::Ready;
        self.yaml_parse_error = None;
        self.inline_error = None;
        self.form_structure_revision = self.form_structure_revision.wrapping_add(1);
        self.recompute_form_validation_error();
    }

    pub fn is_create(&self) -> bool {
        self.target.is_create()
    }

    pub fn validate_create_metadata(&self) -> Option<String> {
        if !self.is_create() {
            return None;
        }
        let name = self.create_name.trim();
        if name.is_empty() {
            return Some("Resource name is required.".to_string());
        }
        if !is_valid_k8s_name(name) {
            return Some("Resource name must be a valid Kubernetes RFC 1123 name.".to_string());
        }
        if is_namespaced_kind(&self.target.kind) {
            let ns = self
                .create_namespace
                .as_deref()
                .map(str::trim)
                .unwrap_or("");
            if ns.is_empty() {
                return Some("Namespace is required.".to_string());
            }
            if !is_valid_k8s_label(ns) {
                return Some("Namespace must be a valid Kubernetes label name.".to_string());
            }
        }
        None
    }

    fn recompute_form_validation_error(&mut self) {
        let meta_err = self.validate_create_metadata();
        let form_err = self.form_model.as_ref().and_then(validate_edit_form);
        self.form_validation_error = meta_err.or(form_err);
    }

    fn sync_create_metadata_from_raw(&mut self) {
        if !self.is_create() {
            return;
        }
        let meta = self
            .raw_data
            .as_ref()
            .and_then(|r| r.get("metadata"))
            .and_then(Value::as_object);
        self.create_name = meta
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if is_namespaced_kind(&self.target.kind) {
            self.create_namespace = Some(
                meta.and_then(|m| m.get("namespace"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            );
        } else {
            self.create_namespace = None;
        }
    }

    pub fn update_create_name(&mut self, name: String) {
        if !self.is_create() {
            return;
        }
        self.create_name = name;
        self.sync_create_metadata_to_raw();
    }

    pub fn update_create_namespace(&mut self, namespace: String) {
        if !self.is_create() || !is_namespaced_kind(&self.target.kind) {
            return;
        }
        self.create_namespace = Some(namespace);
        self.sync_create_metadata_to_raw();
    }

    fn sync_create_metadata_to_raw(&mut self) {
        let namespaced = is_namespaced_kind(&self.target.kind);
        if let Some(raw) = self.raw_data.as_mut() {
            apply_create_metadata(
                raw,
                &self.create_name,
                self.create_namespace.as_deref(),
                namespaced,
            );
            if let Ok(yaml) = format_editable_resource_yaml(raw) {
                self.yaml_content = yaml;
            }
        }
        self.recompute_form_validation_error();
        self.yaml_parse_error = None;
        self.inline_error = None;
    }

    pub fn resolved_create_namespace(&self) -> Option<String> {
        if !is_namespaced_kind(&self.target.kind) {
            return None;
        }
        self.create_namespace
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| self.target.namespace.clone())
    }

    fn clamp_active_container_index(&mut self) {
        let count = self
            .form_model
            .as_ref()
            .and_then(crate::views::edit_workloads::pod_spec_ref)
            .map(|ps| ps.containers.len())
            .unwrap_or(0);
        if count == 0 {
            self.active_container_index = 0;
        } else if self.active_container_index >= count {
            self.active_container_index = count - 1;
        }
    }

    pub fn begin_reload(&mut self, request_id: u64) {
        self.load_request_id = request_id;
        self.save_request_id = None;
        self.status = EditTabStatus::Loading;
        self.inline_error = None;
        self.yaml_parse_error = None;
        self.form_validation_error = None;
    }

    pub fn apply_loaded(&mut self, request_id: u64, raw_json: Value, yaml: String) -> bool {
        if self.load_request_id != request_id {
            return false;
        }
        let editable_yaml = format_editable_resource_yaml(&raw_json).unwrap_or(yaml);
        let form = extract_edit_form(&self.target.kind, &raw_json);
        self.form_validation_error = validate_edit_form(&form);
        self.raw_data = Some(raw_json);
        self.form_model = Some(form);
        self.clamp_active_container_index();
        self.initial_yaml = editable_yaml.clone();
        self.yaml_content = editable_yaml;
        self.status = EditTabStatus::Ready;
        self.yaml_parse_error = None;
        self.inline_error = None;
        self.form_structure_revision = self.form_structure_revision.wrapping_add(1);
        true
    }

    pub fn apply_cloned_loaded(&mut self, request_id: u64, raw_json: Value) -> bool {
        if self.load_request_id != request_id {
            return false;
        }
        let cloned = prepare_manifest_for_clone(&raw_json, &self.target.kind);
        self.populate_create_manifest(cloned);
        true
    }

    pub fn apply_load_failed(&mut self, request_id: u64, message: String) -> bool {
        if self.load_request_id != request_id {
            return false;
        }
        self.status = EditTabStatus::LoadError(message);
        true
    }

    pub fn prepare_save_payload(&mut self) -> Result<Value, String> {
        if self.status != EditTabStatus::Ready {
            return Err("Resource is not ready to save.".to_string());
        }

        let payload = match self.mode {
            EditMode::Yaml => match parse_resource_yaml(&self.yaml_content) {
                Ok(parsed) => {
                    let merged = if self.is_create() {
                        parsed
                    } else {
                        match self.raw_data.as_ref() {
                            Some(snapshot) => merge_preserved_server_fields(&parsed, snapshot),
                            None => parsed,
                        }
                    };
                    self.raw_data = Some(merged.clone());
                    self.yaml_parse_error = None;
                    if self.is_create() {
                        self.sync_create_metadata_from_raw();
                        if let Some(err) = self.validate_create_metadata() {
                            self.form_validation_error = Some(err.clone());
                            self.inline_error = Some(err.clone());
                            return Err(err);
                        }
                    }
                    merged
                }
                Err(err) => {
                    self.yaml_parse_error = Some(err.clone());
                    self.inline_error = Some(err.clone());
                    return Err(err);
                }
            },
            EditMode::Form => {
                if let Some(err) = self.validate_create_metadata() {
                    self.form_validation_error = Some(err.clone());
                    self.inline_error = Some(err.clone());
                    return Err(err);
                }
                if let Some(form) = self.form_model.as_ref() {
                    if let Some(err) = validate_edit_form(form) {
                        self.form_validation_error = Some(err.clone());
                        self.inline_error = Some(err.clone());
                        return Err(err);
                    }
                    let base = self
                        .raw_data
                        .as_ref()
                        .ok_or_else(|| "No resource manifest loaded for editing.".to_string())?;
                    let mut updated = apply_edit_form(base, form);
                    if self.is_create() {
                        apply_create_metadata(
                            &mut updated,
                            &self.create_name,
                            self.create_namespace.as_deref(),
                            is_namespaced_kind(&self.target.kind),
                        );
                    }
                    self.raw_data = Some(updated.clone());
                    if let Ok(yaml) = format_editable_resource_yaml(&updated) {
                        self.yaml_content = yaml;
                    }
                    updated
                } else {
                    self.raw_data
                        .clone()
                        .ok_or_else(|| "No resource manifest loaded for editing.".to_string())?
                }
            }
        };

        self.inline_error = None;
        Ok(payload)
    }

    pub fn begin_save(&mut self, save_request_id: u64) -> Result<Value, String> {
        let payload = self.prepare_save_payload()?;
        self.status = EditTabStatus::Saving;
        self.save_request_id = Some(save_request_id);
        self.inline_error = None;
        Ok(payload)
    }

    pub fn apply_saved(&mut self, request_id: u64, raw_json: Value, yaml: String) -> bool {
        if self.save_request_id != Some(request_id) {
            return false;
        }
        let editable_yaml = format_editable_resource_yaml(&raw_json).unwrap_or(yaml);
        let form = extract_edit_form(&self.target.kind, &raw_json);
        self.form_validation_error = validate_edit_form(&form);
        self.raw_data = Some(raw_json);
        self.form_model = Some(form);
        self.clamp_active_container_index();
        self.initial_yaml = editable_yaml.clone();
        self.yaml_content = editable_yaml;
        self.save_request_id = None;
        self.status = EditTabStatus::Ready;
        self.yaml_parse_error = None;
        self.inline_error = None;
        self.form_structure_revision = self.form_structure_revision.wrapping_add(1);
        true
    }

    pub fn apply_save_failed(
        &mut self,
        request_id: u64,
        message: String,
        is_conflict: bool,
    ) -> bool {
        if self.save_request_id != Some(request_id) {
            return false;
        }
        self.save_request_id = None;
        self.status = EditTabStatus::Ready;
        self.inline_error = Some(if is_conflict {
            format!("Conflict (HTTP 409): {message}")
        } else {
            message
        });
        true
    }

    pub fn switch_mode(&mut self, target_mode: EditMode) -> Result<(), String> {
        if self.mode == target_mode {
            return Ok(());
        }
        let base = self
            .raw_data
            .as_ref()
            .ok_or_else(|| "Resource is still loading.".to_string())?;
        match transition_edit_mode(target_mode, &self.target.kind, base, &self.yaml_content) {
            Ok(transition) => {
                self.mode = transition.mode;
                self.raw_data = Some(transition.raw_data);
                self.yaml_content = transition.yaml_content;
                if self.is_create() {
                    self.sync_create_metadata_from_raw();
                }
                if let Some(form) = transition.form_model {
                    self.form_model = Some(form);
                    self.recompute_form_validation_error();
                    self.clamp_active_container_index();
                    self.form_structure_revision = self.form_structure_revision.wrapping_add(1);
                }
                self.yaml_parse_error = None;
                self.inline_error = None;
                Ok(())
            }
            Err(err) => {
                self.mode = EditMode::Yaml;
                self.yaml_parse_error = Some(err.clone());
                self.inline_error = Some(err.clone());
                Err(err)
            }
        }
    }

    pub fn update_yaml_from_editor(&mut self, new_yaml: String) {
        self.yaml_content = new_yaml;
        match parse_resource_yaml(&self.yaml_content) {
            Ok(parsed) => {
                let merged = if self.is_create() {
                    parsed
                } else {
                    match self.raw_data.as_ref() {
                        Some(snapshot) => merge_preserved_server_fields(&parsed, snapshot),
                        None => parsed,
                    }
                };
                self.raw_data = Some(merged);
                if self.is_create() {
                    self.sync_create_metadata_from_raw();
                    self.recompute_form_validation_error();
                }
                self.yaml_parse_error = None;
                self.inline_error = None;
            }
            Err(err) => {
                self.yaml_parse_error = Some(err);
            }
        }
    }

    pub fn update_form_model<F>(&mut self, mutator: F, structural_change: bool)
    where
        F: FnOnce(&mut EditFormModel),
    {
        let Some(form) = self.form_model.as_mut() else {
            return;
        };
        mutator(form);
        if let Some(base) = self.raw_data.as_ref() {
            let mut updated = apply_edit_form(base, form);
            if self.is_create() {
                apply_create_metadata(
                    &mut updated,
                    &self.create_name,
                    self.create_namespace.as_deref(),
                    is_namespaced_kind(&self.target.kind),
                );
            }
            if let Ok(yaml) = format_editable_resource_yaml(&updated) {
                self.yaml_content = yaml;
            }
            self.raw_data = Some(updated);
        }
        self.recompute_form_validation_error();
        self.yaml_parse_error = None;
        self.inline_error = None;
        if structural_change {
            self.clamp_active_container_index();
            self.form_structure_revision = self.form_structure_revision.wrapping_add(1);
        }
    }

    pub fn is_dirty(&self) -> bool {
        matches!(self.status, EditTabStatus::Ready | EditTabStatus::Saving)
            && self.yaml_content != self.initial_yaml
    }

    pub fn can_save(&self) -> bool {
        if self.status != EditTabStatus::Ready || self.raw_data.is_none() {
            return false;
        }
        if self.is_create() {
            if self.validate_create_metadata().is_some() {
                return false;
            }
            return match self.mode {
                EditMode::Yaml => self.yaml_parse_error.is_none(),
                EditMode::Form => self.form_validation_error.is_none(),
            };
        }
        if !self.is_dirty() {
            return false;
        }
        match self.mode {
            EditMode::Yaml => self.yaml_parse_error.is_none(),
            EditMode::Form => self.form_validation_error.is_none(),
        }
    }

    pub fn active_error_banner(&self) -> Option<&str> {
        self.inline_error
            .as_deref()
            .or(self.yaml_parse_error.as_deref())
            .or(self.form_validation_error.as_deref())
    }
}

pub struct EditTabEntities {
    pub yaml_editor: Entity<EditorState>,
    pub form_inputs: HashMap<String, Entity<InputState>>,
    pub create_namespace_select: Option<Entity<SelectState<SearchableVec<SharedString>>>>,
    /// Kept separate from `subscriptions` so `truncate(1)` on form structure changes
    /// never drops the namespace dropdown listener.
    pub namespace_select_subscription: Option<Subscription>,
    pub subscriptions: Vec<Subscription>,
    pub suppress_events: Rc<Cell<bool>>,
    pub synced_editor_yaml: String,
    pub synced_form_revision: u64,
    pub synced_namespaces_revision: u64,
    pub synced_create_namespace: Option<String>,
}

impl EditTabEntities {
    pub fn new(initial_yaml: &str, window: &mut Window, cx: &mut App) -> Self {
        ensure_yaml_language_config_registered(cx);
        let yaml_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("yaml")
                .tab_size(TabSize {
                    tab_size: 2,
                    hard_tabs: false,
                })
                .line_number(true)
                .folding(true)
                .searchable(true)
                .default_value(initial_yaml)
        });
        Self {
            yaml_editor,
            form_inputs: HashMap::new(),
            create_namespace_select: None,
            namespace_select_subscription: None,
            subscriptions: Vec::new(),
            suppress_events: Rc::new(Cell::new(false)),
            synced_editor_yaml: initial_yaml.to_string(),
            synced_form_revision: u64::MAX,
            synced_namespaces_revision: u64::MAX,
            synced_create_namespace: None,
        }
    }

    pub fn sync_yaml_editor(&mut self, yaml: &str, window: &mut Window, cx: &mut App) {
        if self.synced_editor_yaml == yaml {
            return;
        }
        self.suppress_events.set(true);
        self.yaml_editor.update(cx, |state, cx| {
            state.set_value(yaml, window, cx);
        });
        self.suppress_events.set(false);
        self.synced_editor_yaml = yaml.to_string();
    }

    pub fn is_any_input_focused(&self, window: &Window, cx: &App) -> bool {
        if self
            .yaml_editor
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            return true;
        }
        if self
            .create_namespace_select
            .as_ref()
            .is_some_and(|select| select.read(cx).focus_handle(cx).contains_focused(window, cx))
        {
            return true;
        }
        self.form_inputs
            .values()
            .any(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }
}

pub struct EditTabEntry {
    pub session: EditSessionState,
    pub entities: Option<EditTabEntities>,
}

impl EditTabEntry {
    pub fn new(target: EditTabTarget, load_request_id: u64) -> Self {
        Self {
            session: EditSessionState::new(target, load_request_id),
            entities: None,
        }
    }

    pub fn new_create(target: EditTabTarget, manifest: Value) -> Self {
        Self {
            session: EditSessionState::new_create(target, manifest),
            entities: None,
        }
    }

    pub fn new_clone_loading(target: EditTabTarget, load_request_id: u64) -> Self {
        Self {
            session: EditSessionState::new_clone_loading(target, load_request_id),
            entities: None,
        }
    }
}

pub type EditActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type EditModeToggleCallback = Rc<dyn Fn(bool, &mut Window, &mut App)>;
pub type EditSubTabCallback = Rc<dyn Fn(EditFormSubTab, &mut Window, &mut App)>;
pub type EditFormMutatorCallback =
    Rc<dyn Fn(Box<dyn FnOnce(&mut EditFormModel)>, bool, &mut Window, &mut App)>;

pub type EditContainerSelectCallback = Rc<dyn Fn(usize, &mut Window, &mut App)>;

pub struct EditViewCallbacks {
    pub on_cancel: EditActionCallback,
    pub on_save: EditActionCallback,
    pub on_retry_load: EditActionCallback,
    pub on_toggle_yaml_mode: EditModeToggleCallback,
    pub on_select_sub_tab: EditSubTabCallback,
    pub on_select_container: EditContainerSelectCallback,
    pub on_mutate_form: EditFormMutatorCallback,
}

pub fn resolve_create_namespace_options(
    available_namespaces: &[String],
    current_namespace: Option<&str>,
) -> Vec<SharedString> {
    let mut set: BTreeSet<String> = available_namespaces
        .iter()
        .map(|ns| ns.trim())
        .filter(|ns| !ns.is_empty())
        .map(str::to_string)
        .collect();
    if let Some(current) = current_namespace.map(str::trim).filter(|ns| !ns.is_empty()) {
        set.insert(current.to_string());
    }
    if set.is_empty() {
        set.insert("default".to_string());
    }
    set.into_iter().map(SharedString::from).collect()
}

pub fn find_namespace_option_index(
    items: &[SharedString],
    target: Option<&str>,
) -> Option<IndexPath> {
    let trimmed = target.map(str::trim).filter(|ns| !ns.is_empty())?;
    items
        .iter()
        .position(|item| item.as_ref() == trimmed)
        .map(IndexPath::new)
}

pub fn collect_session_form_input_specs(
    session: &EditSessionState,
) -> Vec<(String, String, &'static str)> {
    let mut specs = Vec::new();
    if session.is_create() {
        specs.push((
            "create:name".to_string(),
            session.create_name.clone(),
            "e.g. my-resource",
        ));
    }
    if let Some(form) = session.form_model.as_ref() {
        specs.extend(collect_form_input_specs(form));
    }
    specs
}

pub fn collect_form_input_specs(form: &EditFormModel) -> Vec<(String, String, &'static str)> {
    let mut specs = Vec::new();
    match form {
        EditFormModel::ConfigMap(cm) => {
            push_kv_specs(&mut specs, "data", &cm.data, "Key", "Value");
            push_kv_specs(&mut specs, "labels", &cm.labels, "Label key", "Label value");
            push_kv_specs(
                &mut specs,
                "annotations",
                &cm.annotations,
                "Annotation key",
                "Annotation value",
            );
        }
        EditFormModel::Secret(secret) => {
            specs.push((
                "secret:type".to_string(),
                secret.secret_type.clone(),
                "e.g. Opaque",
            ));
            push_kv_specs(&mut specs, "data", &secret.data, "Key", "Plain text value");
            push_kv_specs(
                &mut specs,
                "labels",
                &secret.labels,
                "Label key",
                "Label value",
            );
            push_kv_specs(
                &mut specs,
                "annotations",
                &secret.annotations,
                "Annotation key",
                "Annotation value",
            );
        }
        EditFormModel::Namespace(ns) => {
            push_list_specs(&mut specs, "finalizers", &ns.finalizers, "e.g. kubernetes");
            push_kv_specs(&mut specs, "labels", &ns.labels, "Label key", "Label value");
            push_kv_specs(
                &mut specs,
                "annotations",
                &ns.annotations,
                "Annotation key",
                "Annotation value",
            );
        }
        EditFormModel::PersistentVolume(pv) => {
            specs.push((
                "pv:capacity".to_string(),
                pv.capacity.clone(),
                "e.g. 10Gi, 500Mi",
            ));
            specs.push((
                "pv:storage_class_name".to_string(),
                pv.storage_class_name.clone(),
                "StorageClass name",
            ));
            push_list_specs(
                &mut specs,
                "mount_options",
                &pv.mount_options,
                "e.g. hard, nfsvers=4.1",
            );
            push_list_specs(
                &mut specs,
                "finalizers",
                &pv.finalizers,
                "e.g. kubernetes.io/pv-protection",
            );
            push_kv_specs(&mut specs, "labels", &pv.labels, "Label key", "Label value");
            push_kv_specs(
                &mut specs,
                "annotations",
                &pv.annotations,
                "Annotation key",
                "Annotation value",
            );
        }
        EditFormModel::PersistentVolumeClaim(pvc) => {
            specs.push((
                "pvc:storage_request".to_string(),
                pvc.storage_request.clone(),
                "e.g. 20Gi (expansion only)",
            ));
            push_kv_specs(
                &mut specs,
                "labels",
                &pvc.labels,
                "Label key",
                "Label value",
            );
            push_kv_specs(
                &mut specs,
                "annotations",
                &pvc.annotations,
                "Annotation key",
                "Annotation value",
            );
        }
        EditFormModel::StorageClass(sc) => {
            push_list_specs(
                &mut specs,
                "mount_options",
                &sc.mount_options,
                "e.g. debug, noatime",
            );
            push_kv_specs(&mut specs, "labels", &sc.labels, "Label key", "Label value");
            push_kv_specs(
                &mut specs,
                "annotations",
                &sc.annotations,
                "Annotation key",
                "Annotation value",
            );
        }
        EditFormModel::MetadataFallback(meta) => {
            push_kv_specs(
                &mut specs,
                "labels",
                &meta.labels,
                "Label key",
                "Label value",
            );
            push_kv_specs(
                &mut specs,
                "annotations",
                &meta.annotations,
                "Annotation key",
                "Annotation value",
            );
        }
        other => {
            let _ = crate::views::edit_workloads::collect_workload_input_specs(other, &mut specs)
                || crate::views::edit_network::collect_network_input_specs(other, &mut specs)
                || crate::views::edit_node::collect_node_input_specs(other, &mut specs)
                || crate::views::edit_hpa::collect_hpa_input_specs(other, &mut specs)
                || crate::views::edit_network_policy::collect_network_policy_input_specs(
                    other, &mut specs,
                )
                || crate::views::edit_quota::collect_quota_input_specs(other, &mut specs)
                || crate::views::edit_admission_webhook::collect_webhook_input_specs(
                    other, &mut specs,
                );
        }
    }
    specs
}

pub(crate) fn push_kv_specs(
    specs: &mut Vec<(String, String, &'static str)>,
    group: &str,
    entries: &[KeyValueEntry],
    key_placeholder: &'static str,
    val_placeholder: &'static str,
) {
    for (idx, entry) in entries.iter().enumerate() {
        specs.push((
            format!("kv:{group}:{idx}:key"),
            entry.key.clone(),
            key_placeholder,
        ));
        specs.push((
            format!("kv:{group}:{idx}:value"),
            entry.value.clone(),
            val_placeholder,
        ));
    }
}

pub(crate) fn push_list_specs(
    specs: &mut Vec<(String, String, &'static str)>,
    group: &str,
    items: &[String],
    placeholder: &'static str,
) {
    for (idx, item) in items.iter().enumerate() {
        specs.push((format!("list:{group}:{idx}"), item.clone(), placeholder));
    }
}

pub fn apply_input_value_to_form(form: &mut EditFormModel, field_id: &str, value: String) {
    if let Some(rest) = field_id.strip_prefix("kv:") {
        let mut parts = rest.split(':');
        let Some(group) = parts.next() else { return };
        let Some(idx) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
            return;
        };
        let Some(part) = parts.next() else { return };
        if let Some(entries) = kv_vec_mut(form, group)
            && let Some(entry) = entries.get_mut(idx)
        {
            if part == "key" {
                entry.key = value;
            } else if part == "value" {
                entry.value = value;
            }
        }
        return;
    }

    if let Some(rest) = field_id.strip_prefix("list:") {
        let Some((group, idx_str)) = rest.rsplit_once(':') else {
            return;
        };
        let Ok(idx) = idx_str.parse::<usize>() else {
            return;
        };
        if let Some(items) = list_vec_mut(form, group)
            && let Some(slot) = items.get_mut(idx)
        {
            *slot = value;
        }
        return;
    }

    match (form, field_id) {
        (EditFormModel::Secret(s), "secret:type") => s.secret_type = value,
        (EditFormModel::PersistentVolume(pv), "pv:capacity") => pv.capacity = value,
        (EditFormModel::PersistentVolume(pv), "pv:storage_class_name") => {
            pv.storage_class_name = value;
        }
        (EditFormModel::PersistentVolumeClaim(pvc), "pvc:storage_request") => {
            pvc.storage_request = value;
        }
        (other @ (EditFormModel::Service(_) | EditFormModel::Ingress(_)), _) => {
            crate::views::edit_network::apply_network_input_value(other, field_id, value);
        }
        (other @ EditFormModel::Node(_), _) => {
            crate::views::edit_node::apply_node_input_value(other, field_id, value);
        }
        (other @ EditFormModel::HorizontalPodAutoscaler(_), _) => {
            crate::views::edit_hpa::apply_hpa_input_value(other, field_id, value);
        }
        (other @ EditFormModel::NetworkPolicy(_), _) => {
            crate::views::edit_network_policy::apply_network_policy_input_value(
                other, field_id, value,
            );
        }
        (other @ EditFormModel::AdmissionWebhook(_), _) => {
            crate::views::edit_admission_webhook::apply_webhook_input_value(other, field_id, value);
        }
        (other, _) => {
            crate::views::edit_workloads::apply_workload_input_value(other, field_id, value);
        }
    }
}

pub fn render_edit_view(
    session: &EditSessionState,
    entities: Option<&EditTabEntities>,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let is_saving = session.status == EditTabStatus::Saving;
    let is_yaml = session.mode == EditMode::Yaml;
    let is_dirty = session.is_dirty();
    let can_save = session.can_save();
    let kind = session.target.kind.clone();
    let subtitle = session.target.subtitle();

    let header = div()
        .w_full()
        .px_4()
        .py_2p5()
        .flex_shrink_0()
        .border_b_1()
        .border_color(theme.border.default)
        .bg(theme.surface.bg_panel)
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .min_w(px(0.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            apply_text_step(div(), theme.typography.size_sm)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text.primary)
                                .child(if session.target.is_clone() {
                                    format!("Clone {kind}")
                                } else if session.is_create() {
                                    format!("Create {kind}")
                                } else {
                                    format!("Edit {kind}")
                                }),
                        )
                        .when(is_dirty, |el| {
                            el.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px_1p5()
                                    .py(px(1.0))
                                    .rounded(theme.style.radius_control)
                                    .bg(theme.semantic.warning.soft)
                                    .child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .rounded_full()
                                            .bg(theme.semantic.warning.solid),
                                    )
                                    .child(
                                        apply_text_step(div(), theme.typography.size_3xs)
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.semantic.warning.solid)
                                            .child("Unsaved"),
                                    ),
                            )
                        }),
                )
                .child(
                    apply_text_step(div(), theme.typography.size_2xs)
                        .font(theme.typography.mono_font(FontWeight::NORMAL))
                        .text_color(theme.text.muted)
                        .truncate()
                        .child(subtitle),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .flex_shrink_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .font_weight(if !is_yaml {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if !is_yaml {
                                    theme.text.primary
                                } else {
                                    theme.text.muted
                                })
                                .child("Form"),
                        )
                        .child(
                            Switch::new("edit-mode-yaml-switch")
                                .checked(is_yaml)
                                .disabled(session.status != EditTabStatus::Ready)
                                .on_click({
                                    let cb = Rc::clone(&callbacks.on_toggle_yaml_mode);
                                    move |checked, window, cx| cb(*checked, window, cx)
                                }),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .font_weight(if is_yaml {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_yaml {
                                    theme.text.primary
                                } else {
                                    theme.text.muted
                                })
                                .child("YAML"),
                        ),
                )
                .child(
                    Button::new("edit-cancel-btn")
                        .outline()
                        .small()
                        .disabled(is_saving)
                        .on_click({
                            let cb = Rc::clone(&callbacks.on_cancel);
                            move |_, window, cx| cb(window, cx)
                        })
                        .child("Cancel"),
                )
                .child(
                    Button::new("edit-save-btn")
                        .primary()
                        .small()
                        .disabled(!can_save)
                        .on_click({
                            let cb = Rc::clone(&callbacks.on_save);
                            move |_, window, cx| cb(window, cx)
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(render_icon(
                                    if is_saving {
                                        Icon::LoaderCircle
                                    } else if session.is_create() {
                                        Icon::Plus
                                    } else {
                                        Icon::Save
                                    },
                                    px(13.0),
                                    theme.text.primary,
                                ))
                                .child(if is_saving {
                                    if session.is_create() {
                                        "Creating..."
                                    } else {
                                        "Saving..."
                                    }
                                } else if session.is_create() {
                                    "Create"
                                } else {
                                    "Save Changes"
                                }),
                        ),
                ),
        );

    let error_banner = session.active_error_banner().map(|message| {
        div()
            .w_full()
            .px_4()
            .pt_3()
            .flex_shrink_0()
            .child(Alert::error("edit-tab-error-alert", message.to_string()).xsmall())
    });

    let body = match &session.status {
        EditTabStatus::Loading => div()
            .flex_1()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .child(render_icon(Icon::LoaderCircle, px(16.0), theme.text.muted))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.secondary)
                    .child(format!("Loading {}...", session.target.kind)),
            )
            .into_any_element(),
        EditTabStatus::LoadError(message) => div()
            .flex_1()
            .w_full()
            .p_6()
            .flex()
            .flex_col()
            .items_start()
            .gap_3()
            .child(
                apply_text_step(div(), theme.typography.size_sm)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.semantic.danger.solid)
                    .child(format!("Failed to load {}", session.target.kind)),
            )
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.secondary)
                    .child(message.clone()),
            )
            .child(
                Button::new("edit-retry-load-btn")
                    .outline()
                    .small()
                    .on_click({
                        let cb = Rc::clone(&callbacks.on_retry_load);
                        move |_, window, cx| cb(window, cx)
                    })
                    .child("Retry"),
            )
            .into_any_element(),
        EditTabStatus::Ready | EditTabStatus::Saving => match (session.mode, entities) {
            (EditMode::Yaml, Some(ent)) => div()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .p_3()
                .child(
                    Editor::new(&ent.yaml_editor)
                        .readonly(is_saving)
                        .size_full(),
                )
                .into_any_element(),
            (EditMode::Form, Some(ent)) => match session.form_model.as_ref() {
                Some(form_model) => render_form_mode_body(
                    session,
                    form_model,
                    &ent.form_inputs,
                    ent.create_namespace_select.as_ref(),
                    is_saving,
                    theme,
                    callbacks,
                ),
                None => div().flex_1().into_any_element(),
            },
            _ => div().flex_1().into_any_element(),
        },
    };

    div()
        .id(SharedString::from(format!(
            "edit-view-{}",
            session.target.tab_id()
        )))
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .bg(theme.surface.bg_app)
        .flex()
        .flex_col()
        .child(header)
        .when_some(error_banner, |el, banner| el.child(banner))
        .child(body)
        .into_any_element()
}

fn render_form_mode_body(
    session: &EditSessionState,
    form_model: &EditFormModel,
    inputs: &HashMap<String, Entity<InputState>>,
    create_namespace_select: Option<&Entity<SelectState<SearchableVec<SharedString>>>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let content = match form_model {
        EditFormModel::ConfigMap(cm) => {
            let tab_bar = render_sub_tab_bar(
                session.active_sub_tab,
                "Data",
                "Metadata",
                theme,
                &callbacks.on_select_sub_tab,
            );
            let tab_body = match session.active_sub_tab {
                EditFormSubTab::Data => render_two_col_section(
                    "Configuration Data",
                    "Add and edit configuration key-value entries.",
                    theme,
                    render_kv_editor_section(
                        "data",
                        "ConfigMap Data",
                        "Add Entry",
                        &cm.data,
                        inputs,
                        disabled,
                        theme,
                        &callbacks.on_mutate_form,
                    ),
                ),
                EditFormSubTab::Metadata => render_metadata_kv_sections(
                    &cm.labels,
                    &cm.annotations,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ),
                _ => div().into_any_element(),
            };
            div()
                .flex()
                .flex_col()
                .gap_6()
                .child(tab_bar)
                .child(tab_body)
                .into_any_element()
        }
        EditFormModel::Secret(secret) => {
            let tab_bar = render_sub_tab_bar(
                session.active_sub_tab,
                "Data (Decoded)",
                "Metadata & Settings",
                theme,
                &callbacks.on_select_sub_tab,
            );
            let tab_body = match session.active_sub_tab {
                EditFormSubTab::Data => render_two_col_section(
                    "Secret Payload",
                    "Values are decoded for editing and re-encoded in Base64 on save.",
                    theme,
                    render_kv_editor_section(
                        "data",
                        "Secret Data (Plain Text)",
                        "Add Entry",
                        &secret.data,
                        inputs,
                        disabled,
                        theme,
                        &callbacks.on_mutate_form,
                    ),
                ),
                EditFormSubTab::Metadata => {
                    let type_control = div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            v_form().child(field().label("Secret Type").required(true).child(
                                render_input_or_placeholder(inputs, "secret:type", disabled, theme),
                            )),
                        )
                        .child(div().flex().flex_wrap().gap_1p5().children(
                            SECRET_TYPE_PRESETS.iter().map(|preset| {
                                let preset_str = (*preset).to_string();
                                let selected = secret.secret_type == *preset;
                                let mutate = Rc::clone(&callbacks.on_mutate_form);
                                let mut btn = Button::new(SharedString::from(format!(
                                    "secret-type-preset-{preset}"
                                )))
                                .small()
                                .disabled(disabled)
                                .on_click(move |_, window, cx| {
                                    let next = preset_str.clone();
                                    mutate(
                                        Box::new(move |model| {
                                            if let EditFormModel::Secret(s) = model {
                                                s.secret_type = next;
                                            }
                                        }),
                                        true,
                                        window,
                                        cx,
                                    );
                                })
                                .child(*preset);
                                if selected {
                                    btn = btn.primary();
                                } else {
                                    btn = btn.outline();
                                }
                                btn
                            }),
                        ))
                        .into_any_element();

                    div()
                        .flex()
                        .flex_col()
                        .gap_8()
                        .child(render_two_col_section(
                            "Secret Configuration",
                            "Secret type determines how Kubernetes validates and mounts credentials.",
                            theme,
                            type_control,
                        ))
                        .child(render_metadata_kv_sections(
                            &secret.labels,
                            &secret.annotations,
                            inputs,
                            disabled,
                            theme,
                            &callbacks.on_mutate_form,
                        ))
                        .into_any_element()
                }
                _ => div().into_any_element(),
            };
            div()
                .flex()
                .flex_col()
                .gap_6()
                .child(tab_bar)
                .child(tab_body)
                .into_any_element()
        }
        EditFormModel::Namespace(ns) => div()
            .flex()
            .flex_col()
            .gap_8()
            .child(render_two_col_section(
                "Resource Identity",
                "Core identity and lifecycle state. These fields are immutable.",
                theme,
                render_readonly_fields(
                    &[
                        ("Namespace Name", &ns.name),
                        ("Status Phase", &ns.status_phase),
                    ],
                    theme,
                ),
            ))
            .child(render_two_col_section(
                "Configuration",
                "Namespace spec finalizers required before deletion completes.",
                theme,
                render_string_list_section(
                    "finalizers",
                    "Finalizers",
                    "Add Finalizer",
                    &ns.finalizers,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ),
            ))
            .child(render_metadata_kv_sections(
                &ns.labels,
                &ns.annotations,
                inputs,
                disabled,
                theme,
                &callbacks.on_mutate_form,
            ))
            .into_any_element(),
        EditFormModel::PersistentVolume(pv) => {
            let reclaim_buttons =
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1p5()
                    .children(PV_RECLAIM_POLICIES.iter().map(|policy| {
                        let policy_str = (*policy).to_string();
                        let selected = pv.reclaim_policy == *policy;
                        let mutate = Rc::clone(&callbacks.on_mutate_form);
                        let mut btn =
                            Button::new(SharedString::from(format!("pv-reclaim-{policy}")))
                                .small()
                                .disabled(disabled)
                                .on_click(move |_, window, cx| {
                                    let next = policy_str.clone();
                                    mutate(
                                        Box::new(move |model| {
                                            if let EditFormModel::PersistentVolume(v) = model {
                                                v.reclaim_policy = next;
                                            }
                                        }),
                                        false,
                                        window,
                                        cx,
                                    );
                                })
                                .child(*policy);
                        if selected {
                            btn = btn.primary();
                        } else {
                            btn = btn.outline();
                        }
                        btn
                    }));

            let access_mode_buttons =
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1p5()
                    .children(PV_ACCESS_MODES.iter().map(|mode| {
                        let mode_str = (*mode).to_string();
                        let selected = pv.access_modes.iter().any(|m| m == mode);
                        let mutate = Rc::clone(&callbacks.on_mutate_form);
                        let mut btn = Button::new(SharedString::from(format!("pv-access-{mode}")))
                            .small()
                            .disabled(disabled)
                            .on_click(move |_, window, cx| {
                                let target = mode_str.clone();
                                mutate(
                                    Box::new(move |model| {
                                        if let EditFormModel::PersistentVolume(v) = model {
                                            if let Some(pos) =
                                                v.access_modes.iter().position(|m| *m == target)
                                            {
                                                v.access_modes.remove(pos);
                                            } else {
                                                v.access_modes.push(target);
                                            }
                                        }
                                    }),
                                    false,
                                    window,
                                    cx,
                                );
                            })
                            .child(*mode);
                        if selected {
                            btn = btn.primary();
                        } else {
                            btn = btn.outline();
                        }
                        btn
                    }));

            let spec_form = div()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    v_form()
                        .child(
                            field()
                                .label("Storage Capacity")
                                .description("Positive Kubernetes quantity, e.g. 10Gi or 500Mi.")
                                .required(true)
                                .child(render_input_or_placeholder(
                                    inputs,
                                    "pv:capacity",
                                    disabled,
                                    theme,
                                )),
                        )
                        .child(field().label("Reclaim Policy").child(reclaim_buttons))
                        .child(field().label("Access Modes").child(access_mode_buttons))
                        .child(field().label("Storage Class Name").child(
                            render_input_or_placeholder(
                                inputs,
                                "pv:storage_class_name",
                                disabled,
                                theme,
                            ),
                        )),
                )
                .child(render_string_list_section(
                    "mount_options",
                    "Mount Options",
                    "Add Mount Option",
                    &pv.mount_options,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .child(render_string_list_section(
                    "finalizers",
                    "Finalizers",
                    "Add Finalizer",
                    &pv.finalizers,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .into_any_element();

            div()
                .flex()
                .flex_col()
                .gap_8()
                .child(render_two_col_section(
                    "Volume Identity (Immutable)",
                    "Cluster-scoped PersistentVolume identity and backing volume source.",
                    theme,
                    render_readonly_fields(
                        &[
                            ("Name", &pv.name),
                            ("Volume Mode", &pv.volume_mode),
                            ("Volume Source", &pv.source_summary),
                            ("Bound Claim", &pv.claim_ref_summary),
                        ],
                        theme,
                    ),
                ))
                .child(render_two_col_section(
                    "Mutable Volume Spec",
                    "Update capacity, reclaim policy, access modes, and mount options.",
                    theme,
                    spec_form,
                ))
                .child(render_metadata_kv_sections(
                    &pv.labels,
                    &pv.annotations,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .into_any_element()
        }
        EditFormModel::PersistentVolumeClaim(pvc) => {
            let access_modes_joined = pvc.access_modes.join(", ");
            let sc_display = if pvc.storage_class_name.is_empty() {
                "-"
            } else {
                &pvc.storage_class_name
            };
            let vol_display = if pvc.volume_name.is_empty() {
                "-"
            } else {
                &pvc.volume_name
            };
            let expansion_form = v_form()
                .child(
                    field()
                        .label("Storage Request")
                        .description(format!(
                            "Kubernetes allows expanding PVC capacity only (current: {}).",
                            pvc.initial_storage_request
                        ))
                        .required(true)
                        .child(render_input_or_placeholder(
                            inputs,
                            "pvc:storage_request",
                            disabled,
                            theme,
                        )),
                )
                .into_any_element();

            div()
                .flex()
                .flex_col()
                .gap_8()
                .child(render_two_col_section(
                    "Claim Identity (Immutable)",
                    "Bound PVC spec fields cannot be modified after creation.",
                    theme,
                    render_readonly_fields(
                        &[
                            ("Name", &pvc.name),
                            ("Namespace", &pvc.namespace),
                            ("Storage Class", sc_display),
                            ("Bound Volume", vol_display),
                            ("Volume Mode", &pvc.volume_mode),
                            ("Access Modes", &access_modes_joined),
                        ],
                        theme,
                    ),
                ))
                .child(render_two_col_section(
                    "Volume Expansion",
                    "Increase the requested storage size for this claim.",
                    theme,
                    expansion_form,
                ))
                .child(render_metadata_kv_sections(
                    &pvc.labels,
                    &pvc.annotations,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .into_any_element()
        }
        EditFormModel::StorageClass(sc) => {
            let settings_form = div()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    v_form()
                        .child(
                            field()
                                .label("Default StorageClass")
                                .description(
                                    "Sets the storageclass.kubernetes.io/is-default-class annotation.",
                                )
                                .child(
                                    Switch::new("sc-is-default-switch")
                                        .checked(sc.is_default_class)
                                        .disabled(disabled)
                                        .on_click({
                                            let mutate = Rc::clone(&callbacks.on_mutate_form);
                                            move |checked, window, cx| {
                                                let val = *checked;
                                                mutate(
                                                    Box::new(move |model| {
                                                        if let EditFormModel::StorageClass(v) =
                                                            model
                                                        {
                                                            v.is_default_class = val;
                                                        }
                                                    }),
                                                    false,
                                                    window,
                                                    cx,
                                                );
                                            }
                                        }),
                                ),
                        )
                        .child(
                            field()
                                .label("Allow Volume Expansion")
                                .description(
                                    "Allows PersistentVolumeClaims using this class to expand.",
                                )
                                .child(
                                    Switch::new("sc-allow-expansion-switch")
                                        .checked(sc.allow_volume_expansion)
                                        .disabled(disabled)
                                        .on_click({
                                            let mutate = Rc::clone(&callbacks.on_mutate_form);
                                            move |checked, window, cx| {
                                                let val = *checked;
                                                mutate(
                                                    Box::new(move |model| {
                                                        if let EditFormModel::StorageClass(v) =
                                                            model
                                                        {
                                                            v.allow_volume_expansion = val;
                                                        }
                                                    }),
                                                    false,
                                                    window,
                                                    cx,
                                                );
                                            }
                                        }),
                                ),
                        ),
                )
                .child(render_string_list_section(
                    "mount_options",
                    "Mount Options",
                    "Add Mount Option",
                    &sc.mount_options,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .into_any_element();

            div()
                .flex()
                .flex_col()
                .gap_8()
                .child(render_two_col_section(
                    "StorageClass Identity (Immutable)",
                    "Provisioner, reclaim policy, and binding mode are immutable.",
                    theme,
                    render_readonly_fields(
                        &[
                            ("Name", &sc.name),
                            ("Provisioner", &sc.provisioner),
                            ("Reclaim Policy", &sc.reclaim_policy),
                            ("Volume Binding Mode", &sc.volume_binding_mode),
                        ],
                        theme,
                    ),
                ))
                .child(render_two_col_section(
                    "Mutable StorageClass Settings",
                    "Top-level StorageClass options and default-class annotation.",
                    theme,
                    settings_form,
                ))
                .child(render_metadata_kv_sections(
                    &sc.labels,
                    &sc.annotations,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .into_any_element()
        }
        EditFormModel::MetadataFallback(meta) => {
            let mut identity_rows: Vec<(&str, &str)> = vec![("Name", &meta.name)];
            if let Some(ns) = meta.namespace.as_deref() {
                identity_rows.push(("Namespace", ns));
            }
            div()
                .flex()
                .flex_col()
                .gap_8()
                .child(
                    div()
                        .w_full()
                        .px_3()
                        .py_2()
                        .rounded(theme.style.radius_control)
                        .bg(theme.surface.bg_panel)
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(render_icon(Icon::Info, px(14.0), theme.text.muted))
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .text_color(theme.text.secondary)
                                .child(
                                    "Edit metadata labels and annotations below, or switch to YAML mode to edit the full specification.",
                                ),
                        ),
                )
                .child(render_two_col_section(
                    "Resource Identity",
                    "Immutable resource metadata identifiers.",
                    theme,
                    render_readonly_fields(&identity_rows, theme),
                ))
                .child(render_metadata_kv_sections(
                    &meta.labels,
                    &meta.annotations,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .into_any_element()
        }
        other => crate::views::edit_workloads::render_workload_form_body(
            session, other, inputs, disabled, theme, callbacks,
        )
        .or_else(|| {
            crate::views::edit_network::render_network_form_body(
                session, other, inputs, disabled, theme, callbacks,
            )
        })
        .or_else(|| {
            crate::views::edit_node::render_node_form_body(
                session, other, inputs, disabled, theme, callbacks,
            )
        })
        .or_else(|| {
            crate::views::edit_hpa::render_hpa_form_body(
                session, other, inputs, disabled, theme, callbacks,
            )
        })
        .or_else(|| {
            crate::views::edit_network_policy::render_network_policy_form_body(
                session, other, inputs, disabled, theme, callbacks,
            )
        })
        .or_else(|| {
            crate::views::edit_quota::render_quota_form_body(
                session, other, inputs, disabled, theme, callbacks,
            )
        })
        .or_else(|| {
            crate::views::edit_admission_webhook::render_webhook_form_body(
                session, other, inputs, disabled, theme, callbacks,
            )
        })
        .unwrap_or_else(|| div().into_any_element()),
    };

    let create_metadata_header = session.is_create().then(|| {
        let mut form = v_form().child(
            field()
                .label("Name")
                .required(true)
                .description("Kubernetes RFC 1123 resource name.")
                .child(render_input_or_placeholder(
                    inputs,
                    "create:name",
                    disabled,
                    theme,
                )),
        );
        if is_namespaced_kind(&session.target.kind) {
            let ns_control = match create_namespace_select {
                Some(ns_select) => Select::new(ns_select)
                    .id("edit-create-namespace-select")
                    .small()
                    .disabled(disabled)
                    .placeholder("Select a namespace...")
                    .into_any_element(),
                None => div().into_any_element(),
            };
            form = form.child(
                field()
                    .label("Namespace")
                    .required(true)
                    .description("Target namespace for the new resource.")
                    .child(ns_control),
            );
        }
        render_two_col_section(
            "Resource Identity",
            "Specify the name and namespace for the new resource.",
            theme,
            form.into_any_element(),
        )
    });

    div()
        .id("edit-form-scroll-body")
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .overflow_y_scroll()
        .p_6()
        .child(
            div()
                .max_w(px(960.0))
                .w_full()
                .flex()
                .flex_col()
                .gap_6()
                .when_some(create_metadata_header, |el, header| el.child(header))
                .child(content),
        )
        .into_any_element()
}

fn render_sub_tab_bar(
    active: EditFormSubTab,
    data_label: &'static str,
    meta_label: &'static str,
    theme: &OrbitTheme,
    on_select: &EditSubTabCallback,
) -> AnyElement {
    let tabs = [
        (EditFormSubTab::Data, data_label),
        (EditFormSubTab::Metadata, meta_label),
    ];
    render_multi_sub_tab_bar("edit-subtab", active, &tabs, theme, on_select)
}

pub(crate) fn render_multi_sub_tab_bar(
    id_prefix: &'static str,
    active: EditFormSubTab,
    tabs: &[(EditFormSubTab, &'static str)],
    theme: &OrbitTheme,
    on_select: &EditSubTabCallback,
) -> AnyElement {
    let selected_idx = tabs
        .iter()
        .position(|(tab, _)| *tab == active)
        .unwrap_or(0);
    let tab_values: Vec<EditFormSubTab> = tabs.iter().map(|(tab, _)| *tab).collect();
    let cb = Rc::clone(on_select);

    let bar = TabBar::new(id_prefix)
        .underline()
        .small()
        .selected_index(selected_idx)
        .on_click(move |ix, window, cx| {
            if let Some(&tab) = tab_values.get(*ix) {
                cb(tab, window, cx);
            }
        })
        .children(tabs.iter().map(|&(_, label)| Tab::new().label(label)));

    div()
        .w_full()
        .border_b_1()
        .border_color(theme.border.default)
        .child(bar)
        .into_any_element()
}

pub(crate) fn render_option_pills<F>(
    id_prefix: &str,
    options: &[&'static str],
    current: &str,
    disabled: bool,
    rebuild_inputs: bool,
    on_mutate: &EditFormMutatorCallback,
    make_updater: F,
) -> AnyElement
where
    F: Fn(&'static str, &mut EditFormModel) + 'static,
{
    let updater = Rc::new(make_updater);
    ButtonGroup::new(SharedString::from(format!("{id_prefix}-group")))
        .xsmall()
        .outline()
        .disabled(disabled)
        .children(options.iter().enumerate().map(|(idx, &opt)| {
            let is_active = current == opt;
            let cb = Rc::clone(on_mutate);
            let upd = Rc::clone(&updater);
            Button::new(SharedString::from(format!("{id_prefix}-{idx}")))
                .label(opt)
                .selected(is_active)
                .disabled(disabled)
                .on_click(move |_, window, cx| {
                    let upd = Rc::clone(&upd);
                    cb(Box::new(move |m| upd(opt, m)), rebuild_inputs, window, cx);
                })
        }))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_repeatable_list_panel<F>(
    title: &'static str,
    add_btn_id: &'static str,
    add_label: &'static str,
    add_disabled: bool,
    body: AnyElement,
    theme: &OrbitTheme,
    on_mutate: &EditFormMutatorCallback,
    on_add: F,
) -> AnyElement
where
    F: Fn(&mut EditFormModel) + 'static,
{
    let add_mutate = Rc::clone(on_mutate);
    let on_add = Rc::new(on_add);
    div()
        .w_full()
        .p_4()
        .rounded(theme.style.radius_card)
        .bg(theme.surface.bg_panel)
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.primary)
                        .child(title),
                )
                .child(
                    Button::new(add_btn_id)
                        .outline()
                        .small()
                        .disabled(add_disabled)
                        .on_click(move |_, window, cx| {
                            let on_add = Rc::clone(&on_add);
                            add_mutate(Box::new(move |m| on_add(m)), true, window, cx);
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(render_icon(Icon::Plus, px(12.0), theme.text.secondary))
                                .child(add_label),
                        ),
                ),
        )
        .child(body)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_repeatable_item_card<F>(
    title: String,
    remove_btn_id: String,
    disabled: bool,
    use_panel_bg: bool,
    body: AnyElement,
    theme: &OrbitTheme,
    on_mutate: &EditFormMutatorCallback,
    on_remove: F,
) -> AnyElement
where
    F: Fn(&mut EditFormModel) + 'static,
{
    let remove_mutate = Rc::clone(on_mutate);
    let on_remove = Rc::new(on_remove);
    div()
        .w_full()
        .p_3()
        .rounded(theme.style.radius_control)
        .bg(if use_panel_bg {
            theme.surface.bg_panel
        } else {
            theme.surface.bg_app
        })
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.secondary)
                        .child(title),
                )
                .child(
                    Button::new(SharedString::from(remove_btn_id))
                        .ghost()
                        .small()
                        .disabled(disabled)
                        .on_click(move |_, window, cx| {
                            let on_remove = Rc::clone(&on_remove);
                            remove_mutate(Box::new(move |m| on_remove(m)), true, window, cx);
                        })
                        .child(render_icon(Icon::Trash2, px(13.0), theme.text.muted)),
                ),
        )
        .child(body)
        .into_any_element()
}

pub(crate) fn render_two_col_section(
    title: &'static str,
    description: &'static str,
    theme: &OrbitTheme,
    right_content: AnyElement,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_row()
        .items_start()
        .gap_6()
        .child(
            div()
                .w(px(240.0))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.muted)
                        .child(title.to_uppercase()),
                )
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .text_color(theme.text.muted)
                        .child(description),
                ),
        )
        .child(div().flex_1().min_w(px(0.0)).child(right_content))
        .into_any_element()
}

pub(crate) fn render_readonly_fields(rows: &[(&str, &str)], theme: &OrbitTheme) -> AnyElement {
    let mut form = v_form();
    for (label, value) in rows {
        let display = if value.is_empty() { "-" } else { value };
        form = form.child(
            field().label((*label).to_string()).child(
                apply_text_step(div(), theme.typography.size_xs)
                    .w_full()
                    .px_2p5()
                    .py_1p5()
                    .rounded(theme.style.radius_control)
                    .bg(theme.surface.bg_panel)
                    .font(theme.typography.mono_font(FontWeight::NORMAL))
                    .text_color(theme.text.secondary)
                    .child(display.to_string()),
            ),
        );
    }
    form.into_any_element()
}

pub(crate) fn render_input_or_placeholder(
    inputs: &HashMap<String, Entity<InputState>>,
    field_id: &str,
    disabled: bool,
    theme: &OrbitTheme,
) -> AnyElement {
    if let Some(state) = inputs.get(field_id) {
        Input::new(state)
            .small()
            .disabled(disabled)
            .into_any_element()
    } else {
        apply_text_step(div(), theme.typography.size_xs)
            .text_color(theme.text.muted)
            .child("...")
            .into_any_element()
    }
}

pub(crate) fn render_metadata_kv_sections(
    labels: &[KeyValueEntry],
    annotations: &[KeyValueEntry],
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    on_mutate_form: &EditFormMutatorCallback,
) -> AnyElement {
    render_two_col_section(
        "Metadata & Tags",
        "Labels and annotations attached to this Kubernetes resource.",
        theme,
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(render_kv_editor_section(
                "labels",
                "Labels",
                "Add Label",
                labels,
                inputs,
                disabled,
                theme,
                on_mutate_form,
            ))
            .child(render_kv_editor_section(
                "annotations",
                "Annotations",
                "Add Annotation",
                annotations,
                inputs,
                disabled,
                theme,
                on_mutate_form,
            ))
            .into_any_element(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_kv_editor_section(
    group: &str,
    title: &'static str,
    add_label: &'static str,
    entries: &[KeyValueEntry],
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    on_mutate_form: &EditFormMutatorCallback,
) -> AnyElement {
    let mut rows = div().flex().flex_col().gap_2();
    if entries.is_empty() {
        rows = rows.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No entries configured."),
        );
    } else {
        for idx in 0..entries.len() {
            let key_id = format!("kv:{group}:{idx}:key");
            let val_id = format!("kv:{group}:{idx}:value");
            let mutate = Rc::clone(on_mutate_form);
            let group_for_remove = group.to_string();
            rows = rows.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(render_input_or_placeholder(
                                inputs, &key_id, disabled, theme,
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(render_input_or_placeholder(
                                inputs, &val_id, disabled, theme,
                            )),
                    )
                    .child(
                        Button::new(SharedString::from(format!("kv-remove-{group}-{idx}")))
                            .ghost()
                            .small()
                            .disabled(disabled)
                            .on_click(move |_, window, cx| {
                                let g = group_for_remove.clone();
                                mutate(
                                    Box::new(move |model| {
                                        remove_kv_entry(model, &g, idx);
                                    }),
                                    true,
                                    window,
                                    cx,
                                );
                            })
                            .child(render_icon(Icon::Trash2, px(13.0), theme.text.muted)),
                    ),
            );
        }
    }

    let add_mutate = Rc::clone(on_mutate_form);
    let group_for_add = group.to_string();
    div()
        .w_full()
        .p_4()
        .rounded(theme.style.radius_card)
        .bg(theme.surface.bg_panel)
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.primary)
                        .child(title),
                )
                .child(
                    Button::new(SharedString::from(format!("kv-add-{group}")))
                        .outline()
                        .small()
                        .disabled(disabled)
                        .on_click(move |_, window, cx| {
                            let g = group_for_add.clone();
                            add_mutate(
                                Box::new(move |model| {
                                    push_kv_entry(model, &g);
                                }),
                                true,
                                window,
                                cx,
                            );
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(render_icon(Icon::Plus, px(12.0), theme.text.secondary))
                                .child(add_label),
                        ),
                ),
        )
        .child(rows)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_string_list_section(
    group: &str,
    title: &'static str,
    add_label: &'static str,
    items: &[String],
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    on_mutate_form: &EditFormMutatorCallback,
) -> AnyElement {
    let mut rows = div().flex().flex_col().gap_2();
    if items.is_empty() {
        rows = rows.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No items configured."),
        );
    } else {
        for idx in 0..items.len() {
            let item_id = format!("list:{group}:{idx}");
            let mutate = Rc::clone(on_mutate_form);
            let group_for_remove = group.to_string();
            rows = rows.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(render_input_or_placeholder(
                                inputs, &item_id, disabled, theme,
                            )),
                    )
                    .child(
                        Button::new(SharedString::from(format!("list-remove-{group}-{idx}")))
                            .ghost()
                            .small()
                            .disabled(disabled)
                            .on_click(move |_, window, cx| {
                                let g = group_for_remove.clone();
                                mutate(
                                    Box::new(move |model| {
                                        remove_list_entry(model, &g, idx);
                                    }),
                                    true,
                                    window,
                                    cx,
                                );
                            })
                            .child(render_icon(Icon::Trash2, px(13.0), theme.text.muted)),
                    ),
            );
        }
    }

    let add_mutate = Rc::clone(on_mutate_form);
    let group_for_add = group.to_string();
    div()
        .w_full()
        .p_4()
        .rounded(theme.style.radius_card)
        .bg(theme.surface.bg_panel)
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.primary)
                        .child(title),
                )
                .child(
                    Button::new(SharedString::from(format!("list-add-{group}")))
                        .outline()
                        .small()
                        .disabled(disabled)
                        .on_click(move |_, window, cx| {
                            let g = group_for_add.clone();
                            add_mutate(
                                Box::new(move |model| {
                                    push_list_entry(model, &g);
                                }),
                                true,
                                window,
                                cx,
                            );
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(render_icon(Icon::Plus, px(12.0), theme.text.secondary))
                                .child(add_label),
                        ),
                ),
        )
        .child(rows)
        .into_any_element()
}

fn kv_vec_mut<'a>(model: &'a mut EditFormModel, group: &str) -> Option<&'a mut Vec<KeyValueEntry>> {
    match (model, group) {
        (EditFormModel::ConfigMap(cm), "data") => Some(&mut cm.data),
        (EditFormModel::ConfigMap(cm), "labels") => Some(&mut cm.labels),
        (EditFormModel::ConfigMap(cm), "annotations") => Some(&mut cm.annotations),
        (EditFormModel::Secret(s), "data") => Some(&mut s.data),
        (EditFormModel::Secret(s), "labels") => Some(&mut s.labels),
        (EditFormModel::Secret(s), "annotations") => Some(&mut s.annotations),
        (EditFormModel::Namespace(n), "labels") => Some(&mut n.labels),
        (EditFormModel::Namespace(n), "annotations") => Some(&mut n.annotations),
        (EditFormModel::PersistentVolume(pv), "labels") => Some(&mut pv.labels),
        (EditFormModel::PersistentVolume(pv), "annotations") => Some(&mut pv.annotations),
        (EditFormModel::PersistentVolumeClaim(pvc), "labels") => Some(&mut pvc.labels),
        (EditFormModel::PersistentVolumeClaim(pvc), "annotations") => Some(&mut pvc.annotations),
        (EditFormModel::StorageClass(sc), "labels") => Some(&mut sc.labels),
        (EditFormModel::StorageClass(sc), "annotations") => Some(&mut sc.annotations),
        (EditFormModel::MetadataFallback(m), "labels") => Some(&mut m.labels),
        (EditFormModel::MetadataFallback(m), "annotations") => Some(&mut m.annotations),
        (other @ (EditFormModel::Service(_) | EditFormModel::Ingress(_)), _) => {
            crate::views::edit_network::network_kv_vec_mut(other, group)
        }
        (other @ EditFormModel::Node(_), _) => {
            crate::views::edit_node::node_kv_vec_mut(other, group)
        }
        (other @ EditFormModel::HorizontalPodAutoscaler(_), _) => {
            crate::views::edit_hpa::hpa_kv_vec_mut(other, group)
        }
        (other @ EditFormModel::NetworkPolicy(_), _) => {
            crate::views::edit_network_policy::network_policy_kv_vec_mut(other, group)
        }
        (other @ (EditFormModel::ResourceQuota(_) | EditFormModel::LimitRange(_)), _) => {
            crate::views::edit_quota::quota_kv_vec_mut(other, group)
        }
        (other @ EditFormModel::AdmissionWebhook(_), _) => {
            crate::views::edit_admission_webhook::webhook_kv_vec_mut(other, group)
        }
        (other, _) => crate::views::edit_workloads::workload_kv_vec_mut(other, group),
    }
}

fn push_kv_entry(model: &mut EditFormModel, group: &str) {
    if let Some(vec) = kv_vec_mut(model, group) {
        vec.push(KeyValueEntry {
            key: String::new(),
            value: String::new(),
        });
    }
}

fn remove_kv_entry(model: &mut EditFormModel, group: &str, idx: usize) {
    if let Some(vec) = kv_vec_mut(model, group)
        && idx < vec.len()
    {
        vec.remove(idx);
    }
}

fn list_vec_mut<'a>(model: &'a mut EditFormModel, group: &str) -> Option<&'a mut Vec<String>> {
    match (model, group) {
        (EditFormModel::Namespace(n), "finalizers") => Some(&mut n.finalizers),
        (EditFormModel::PersistentVolume(pv), "mount_options") => Some(&mut pv.mount_options),
        (EditFormModel::PersistentVolume(pv), "finalizers") => Some(&mut pv.finalizers),
        (EditFormModel::StorageClass(sc), "mount_options") => Some(&mut sc.mount_options),
        (other @ EditFormModel::Service(_), _) => {
            crate::views::edit_network::network_list_vec_mut(other, group)
        }
        (other @ EditFormModel::NetworkPolicy(_), _) => {
            crate::views::edit_network_policy::network_policy_list_vec_mut(other, group)
        }
        (other, _) => crate::views::edit_workloads::workload_list_vec_mut(other, group),
    }
}

fn push_list_entry(model: &mut EditFormModel, group: &str) {
    if let Some(vec) = list_vec_mut(model, group) {
        vec.push(String::new());
    }
}

fn remove_list_entry(model: &mut EditFormModel, group: &str, idx: usize) {
    if let Some(vec) = list_vec_mut(model, group)
        && idx < vec.len()
    {
        vec.remove(idx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbit_core::kubernetes::raw::format_raw_resource_yaml;
    use serde_json::json;

    #[test]
    fn test_edit_session_yaml_mode_hides_generated_fields_and_preserves_resource_version_on_save() {
        let mut session =
            EditSessionState::new(sample_target("ConfigMap", Some("default"), "cfg"), 1);
        let raw = json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": {
                "name": "cfg",
                "namespace": "default",
                "uid": "u-1",
                "resourceVersion": "77",
                "creationTimestamp": "2026-01-01T00:00:00Z",
                "managedFields": [{ "manager": "kubectl" }]
            },
            "data": { "k": "v1" },
            "status": { "phase": "Active" }
        });
        let raw_yaml = format_raw_resource_yaml(&raw).expect("raw yaml");
        assert!(session.apply_loaded(1, raw, raw_yaml));
        assert!(!session.yaml_content.contains("resourceVersion:"));
        assert!(!session.yaml_content.contains("managedFields:"));
        assert!(!session.yaml_content.contains("uid:"));
        assert!(!session.yaml_content.contains("status:"));
        assert!(!session.is_dirty());

        session.switch_mode(EditMode::Yaml).expect("yaml mode");
        assert!(!session.yaml_content.contains("resourceVersion:"));
        assert!(!session.is_dirty());

        let edited = session.yaml_content.replace("k: v1", "k: v2");
        session.update_yaml_from_editor(edited);
        assert!(session.is_dirty());
        let payload = session.begin_save(10).expect("begin save");
        assert_eq!(payload["data"]["k"], "v2");
        assert_eq!(payload["metadata"]["resourceVersion"], "77");
        assert_eq!(payload["metadata"]["uid"], "u-1");
    }

    #[test]
    fn test_yaml_language_config_and_tree_sitter_yaml_highlighter_are_configured() {
        let config = yaml_language_config();
        assert_eq!(config.brackets.len(), 2);
        assert_eq!(config.auto_closing_pairs.as_ref().map(Vec::len), Some(4));
        let rules = config
            .indentation_rules
            .as_ref()
            .expect("YAML indentation rules should be configured");
        let inc = rules
            .increase_indent_pattern
            .as_ref()
            .expect("increase indent pattern");
        assert!(inc.is_match("metadata:"));
        assert!(inc.is_match("  script: |"));
        assert!(inc.is_match("  items: ["));
        assert!(!inc.is_match("  name: app"));

        assert!(
            gpui::component::highlighter::LanguageRegistry::singleton()
                .language("yaml")
                .is_some_and(|cfg| cfg.language.is_some()),
            "tree-sitter-yaml grammar must be registered for YAML syntax highlighting"
        );
    }

    fn sample_target(kind: &str, ns: Option<&str>, name: &str) -> EditTabTarget {
        EditTabTarget::new_edit(kind, ns.map(str::to_string), name)
    }

    #[test]
    fn test_edit_session_defaults_to_form_mode_and_tracks_dirty_state() {
        let mut session =
            EditSessionState::new(sample_target("ConfigMap", Some("default"), "cfg"), 1);
        assert_eq!(session.mode, EditMode::Form);
        assert_eq!(session.status, EditTabStatus::Loading);
        assert!(!session.is_dirty());
        assert!(!session.can_save());

        let raw = json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "cfg", "namespace": "default", "resourceVersion": "1" },
            "data": { "k": "v1" }
        });
        let yaml = format_raw_resource_yaml(&raw).expect("format yaml");
        assert!(session.apply_loaded(1, raw, yaml));
        assert_eq!(session.status, EditTabStatus::Ready);
        assert!(!session.is_dirty());
        assert!(!session.can_save());

        session.update_form_model(
            |form| {
                if let EditFormModel::ConfigMap(cm) = form {
                    cm.data[0].value = "v2".to_string();
                }
            },
            false,
        );
        assert!(session.is_dirty());
        assert!(session.can_save());
        assert!(session.yaml_content.contains("v2"));
    }

    #[test]
    fn test_edit_session_blocks_switch_to_form_on_invalid_yaml_without_losing_edits() {
        let mut session =
            EditSessionState::new(sample_target("ConfigMap", Some("default"), "cfg"), 1);
        let raw = json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "cfg", "namespace": "default" },
            "data": { "k": "v1" }
        });
        let yaml = format_raw_resource_yaml(&raw).expect("format yaml");
        session.apply_loaded(1, raw, yaml);

        session.switch_mode(EditMode::Yaml).expect("switch to yaml");
        assert_eq!(session.mode, EditMode::Yaml);

        let broken_yaml = "apiVersion: v1\nkind: ConfigMap\ndata: [broken".to_string();
        session.update_yaml_from_editor(broken_yaml.clone());
        assert!(session.yaml_parse_error.is_some());
        assert!(!session.can_save());

        let err = session.switch_mode(EditMode::Form);
        assert!(err.is_err());
        assert_eq!(session.mode, EditMode::Yaml);
        assert_eq!(session.yaml_content, broken_yaml);
    }

    #[test]
    fn test_edit_session_save_success_reloads_resource_version_and_resets_dirty() {
        let mut session =
            EditSessionState::new(sample_target("ConfigMap", Some("default"), "cfg"), 1);
        let raw = json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "cfg", "namespace": "default", "resourceVersion": "10" },
            "data": { "k": "v1" }
        });
        let yaml = format_raw_resource_yaml(&raw).expect("format yaml");
        session.apply_loaded(1, raw, yaml);

        session.update_form_model(
            |form| {
                if let EditFormModel::ConfigMap(cm) = form {
                    cm.data[0].value = "v2".to_string();
                }
            },
            false,
        );
        let payload = session.begin_save(99).expect("begin save");
        assert_eq!(payload["data"]["k"], "v2");
        assert_eq!(session.status, EditTabStatus::Saving);
        assert!(!session.can_save());

        let server_updated = json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "cfg", "namespace": "default", "resourceVersion": "11" },
            "data": { "k": "v2" }
        });
        let updated_yaml = format_raw_resource_yaml(&server_updated).expect("format yaml");
        assert!(session.apply_saved(99, server_updated, updated_yaml));
        assert_eq!(session.status, EditTabStatus::Ready);
        assert!(!session.is_dirty());
        assert!(!session.can_save());
        assert_eq!(
            session.raw_data.as_ref().expect("raw")["metadata"]["resourceVersion"],
            "11"
        );
    }

    #[test]
    fn test_edit_session_save_failure_and_conflict_preserve_unsaved_edits() {
        let mut session =
            EditSessionState::new(sample_target("ConfigMap", Some("default"), "cfg"), 1);
        let raw = json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "cfg", "namespace": "default", "resourceVersion": "10" },
            "data": { "k": "v1" }
        });
        let yaml = format_raw_resource_yaml(&raw).expect("format yaml");
        session.apply_loaded(1, raw, yaml);

        session.update_form_model(
            |form| {
                if let EditFormModel::ConfigMap(cm) = form {
                    cm.data[0].value = "edited-value".to_string();
                }
            },
            false,
        );
        session.begin_save(5).expect("begin save");
        assert!(session.apply_save_failed(5, "object has been modified".to_string(), true));
        assert_eq!(session.status, EditTabStatus::Ready);
        assert!(session.is_dirty());
        assert!(session.can_save());
        assert!(session.yaml_content.contains("edited-value"));
        assert!(
            session
                .inline_error
                .as_deref()
                .is_some_and(|m| m.contains("409"))
        );
    }

    #[test]
    fn test_edit_session_pvc_expansion_and_pv_capacity_validation_disable_save() {
        let mut pvc_session = EditSessionState::new(
            sample_target("PersistentVolumeClaim", Some("default"), "data"),
            1,
        );
        let pvc_raw = json!({
            "apiVersion": "v1",
            "kind": "PersistentVolumeClaim",
            "metadata": { "name": "data", "namespace": "default" },
            "spec": { "resources": { "requests": { "storage": "10Gi" } } }
        });
        let pvc_yaml = format_raw_resource_yaml(&pvc_raw).expect("format yaml");
        pvc_session.apply_loaded(1, pvc_raw, pvc_yaml);

        pvc_session.update_form_model(
            |form| {
                if let EditFormModel::PersistentVolumeClaim(pvc) = form {
                    pvc.storage_request = "5Gi".to_string();
                }
            },
            false,
        );
        assert!(pvc_session.form_validation_error.is_some());
        assert!(!pvc_session.can_save());

        pvc_session.update_form_model(
            |form| {
                if let EditFormModel::PersistentVolumeClaim(pvc) = form {
                    pvc.storage_request = "20Gi".to_string();
                }
            },
            false,
        );
        assert!(pvc_session.form_validation_error.is_none());
        assert!(pvc_session.can_save());

        let mut pv_session =
            EditSessionState::new(sample_target("PersistentVolume", None, "pv-1"), 2);
        let pv_raw = json!({
            "apiVersion": "v1",
            "kind": "PersistentVolume",
            "metadata": { "name": "pv-1" },
            "spec": {
                "capacity": { "storage": "10Gi" },
                "accessModes": ["ReadWriteOnce"]
            }
        });
        let pv_yaml = format_raw_resource_yaml(&pv_raw).expect("format yaml");
        pv_session.apply_loaded(2, pv_raw, pv_yaml);

        pv_session.update_form_model(
            |form| {
                if let EditFormModel::PersistentVolume(pv) = form {
                    pv.capacity = "not-a-size".to_string();
                }
            },
            false,
        );
        assert!(pv_session.form_validation_error.is_some());
        assert!(!pv_session.can_save());
    }

    #[test]
    fn test_edit_session_ignores_stale_load_and_save_request_ids() {
        let mut session =
            EditSessionState::new(sample_target("ConfigMap", Some("default"), "cfg"), 10);
        let raw = json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "cfg", "namespace": "default" }
        });
        let yaml = format_raw_resource_yaml(&raw).expect("format yaml");

        assert!(!session.apply_loaded(9, raw.clone(), yaml.clone()));
        assert_eq!(session.status, EditTabStatus::Loading);
        assert!(!session.apply_load_failed(9, "stale error".to_string()));
        assert_eq!(session.status, EditTabStatus::Loading);

        assert!(session.apply_loaded(10, raw.clone(), yaml.clone()));
        session.update_yaml_from_editor(format!("{yaml}# change\n"));
        session.begin_save(20).expect("begin save");

        assert!(!session.apply_saved(19, raw, yaml));
        assert_eq!(session.status, EditTabStatus::Saving);
        assert!(!session.apply_save_failed(19, "stale fail".to_string(), false));
        assert_eq!(session.status, EditTabStatus::Saving);
    }

    #[test]
    fn test_context_menu_edit_entry_for_remaining_editable_views_and_excluded_views() {
        use crate::components::context_menu::ContextMenuEntry;
        use orbit_core::kubernetes::models::{EventInfo, HpaInfo, PodInfo, PolicyInfo};
        use orbit_core::kubernetes::port_forward::PersistedPortForward;

        let has_edit = |entries: &[ContextMenuEntry]| {
            entries.iter().any(|e| match e {
                ContextMenuEntry::Item(item) => {
                    item.id.as_ref() == "edit"
                        && item.label.as_ref() == "Edit"
                        && !item.disabled
                        && item.on_select.is_some()
                }
                ContextMenuEntry::Separator => false,
            })
        };

        // Verify the 6 editable views without standalone menu tests include Edit
        let pod = PodInfo {
            name: "web-0".to_string(),
            namespace: "default".to_string(),
            status: "Running".to_string(),
            restarts: 0,
            cpu: None,
            memory: None,
            cpu_cores: None,
            memory_bytes: None,
            cpu_pct: None,
            memory_pct: None,
            node: None,
            age: "1m".to_string(),
            images: Vec::new(),
            ip: None,
            node_ip: None,
            controlled_by: None,
            qos_class: None,
            containers: Vec::new(),
            labels: Default::default(),
            annotations: Default::default(),
        };
        assert!(has_edit(
            &crate::views::pods::build_pod_context_menu_entries(
                &pod,
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
            )
        ));

        let hpa = HpaInfo {
            kind: "HorizontalPodAutoscaler".to_string(),
            name: "web-hpa".to_string(),
            namespace: "default".to_string(),
            scale_target_ref: orbit_core::kubernetes::models::HpaTargetRef {
                kind: "Deployment".to_string(),
                name: "web".to_string(),
                api_version: Some("apps/v1".to_string()),
            },
            min_replicas: 1,
            max_replicas: 5,
            current_replicas: 2,
            desired_replicas: 2,
            metrics: Vec::new(),
            metrics_summary: Vec::new(),
            conditions: Vec::new(),
            last_scale_time: None,
            status: "Healthy".to_string(),
            age: "1m".to_string(),
            created: String::new(),
            labels: Default::default(),
            annotations: Default::default(),
        };
        assert!(has_edit(
            &crate::views::hpas::build_hpa_context_menu_entries(
                &hpa,
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
            )
        ));

        let has_clone = |entries: &[crate::components::ContextMenuEntry]| {
            entries.iter().any(|entry| {
                matches!(
                    entry,
                    crate::components::ContextMenuEntry::Item(item)
                        if item.id.as_ref() == "clone"
                            && item.label.as_ref() == "Clone"
                            && !item.disabled
                            && item.on_select.is_some()
                )
            })
        };

        let sc_entries = crate::views::storage_classes::build_storage_class_context_menu_entries(
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
        );
        assert!(has_edit(&sc_entries));
        assert!(has_clone(&sc_entries));

        let aw_entries =
            crate::views::admission_webhooks::build_admission_webhook_context_menu_entries(
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
            );
        assert!(has_edit(&aw_entries));
        assert!(has_clone(&aw_entries));

        let policy = PolicyInfo {
            uid: "uid-1".to_string(),
            name: "pol".to_string(),
            r#type: "Network".to_string(),
            scope: "Namespaced".to_string(),
            namespace: "default".to_string(),
            kind: "NetworkPolicy".to_string(),
            status: "Active".to_string(),
            mode: "Enforce".to_string(),
            violations: 0,
            last_updated: "1m".to_string(),
            description: String::new(),
            rules: String::new(),
        };
        let sec_entries =
            crate::views::security_overview::build_security_policy_context_menu_entries(
                &policy,
                |_, _| {},
                Some(|_: &mut Window, _: &mut App| {}),
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
            );
        assert!(has_edit(&sec_entries));
        assert!(has_clone(&sec_entries));

        let mut non_creatable_policy = policy.clone();
        non_creatable_policy.kind = "Policy".to_string();
        let non_creatable_sec_entries =
            crate::views::security_overview::build_security_policy_context_menu_entries(
                &non_creatable_policy,
                |_, _| {},
                Some(|_: &mut Window, _: &mut App| {}),
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
                |_, _| {},
            );
        assert!(!has_clone(&non_creatable_sec_entries));

        let ps_entries = crate::views::pod_security::build_pod_security_context_menu_entries(
            &policy,
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
        );
        assert!(has_edit(&ps_entries));
        assert!(has_clone(&ps_entries));

        // Verify Events, PortForward, and Nodes omit Clone (and Events/PortForward omit Edit)
        let ev = EventInfo {
            uid: "u1".to_string(),
            name: "e1".to_string(),
            time: "1m".to_string(),
            r#type: "Normal".to_string(),
            reason: "Started".to_string(),
            object_name: "web-0".to_string(),
            object_kind: "Pod".to_string(),
            message: "Started".to_string(),
            namespace: "default".to_string(),
            source: "kubelet".to_string(),
            first_seen: String::new(),
            last_seen: String::new(),
            count: 1,
            labels: Default::default(),
            annotations: Default::default(),
        };
        let ev_entries = crate::views::events::build_event_context_menu_entries(
            &ev,
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
        );
        assert!(!has_edit(&ev_entries));
        assert!(!has_clone(&ev_entries));

        let pf = PersistedPortForward {
            id: "pf1".to_string(),
            cluster_id: "prod".to_string(),
            namespace: "default".to_string(),
            kind: "Service".to_string(),
            name: "web".to_string(),
            local_port: 8080,
            remote_port: 80,
        };
        let pf_entries = crate::views::port_forward::build_port_forward_context_menu_entries(
            &pf,
            |_, _| {},
            |_, _| {},
            |_, _| {},
        );
        assert!(!has_edit(&pf_entries));
        assert!(!has_clone(&pf_entries));

        let node = orbit_core::kubernetes::models::NodeInfo {
            name: "node-1".to_string(),
            status: "Ready".to_string(),
            role: "worker".to_string(),
            version: "v1.31.0".to_string(),
            cpu_pct: 10.0,
            cpu_used: "0.4".to_string(),
            cpu_total: "4".to_string(),
            mem_pct: 25.0,
            mem_used: "2Gi".to_string(),
            mem_total: "8Gi".to_string(),
            pods_count: 10,
            pods_limit: 110,
            uptime: "10d".to_string(),
            created_at: None,
            labels: Vec::new(),
            labels_map: Default::default(),
            annotations: Default::default(),
            is_cordoned: false,
            node_info: None,
            addresses: Vec::new(),
            conditions: Vec::new(),
            taints: Vec::new(),
            capacity: None,
            allocatable: None,
            images_count: 0,
        };
        let node_entries = crate::views::nodes::build_node_context_menu_entries(
            &node,
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
            |_, _| {},
        );
        assert!(has_edit(&node_entries));
        assert!(!has_clone(&node_entries));
    }

    #[test]
    fn test_workload_session_initial_sub_tab_and_bidirectional_yaml_sync() {
        let mut dep_session =
            EditSessionState::new(sample_target("Deployment", Some("default"), "web"), 1);
        assert_eq!(dep_session.active_sub_tab, EditFormSubTab::General);

        let pod_session = EditSessionState::new(sample_target("Pod", Some("default"), "web-0"), 2);
        assert_eq!(pod_session.active_sub_tab, EditFormSubTab::Metadata);

        let dep_raw = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": { "name": "web", "namespace": "default", "resourceVersion": "55" },
            "spec": {
                "replicas": 2,
                "template": {
                    "spec": {
                        "containers": [{ "name": "nginx", "image": "nginx:1.25" }]
                    }
                }
            }
        });
        let dep_yaml = format_raw_resource_yaml(&dep_raw).expect("format yaml");
        assert!(dep_session.apply_loaded(1, dep_raw, dep_yaml));
        assert!(!dep_session.is_dirty());

        dep_session.update_form_model(
            |form| {
                if let EditFormModel::Deployment(dep) = form {
                    dep.replicas = "4".to_string();
                    dep.pod_spec.containers[0].image = "nginx:1.27".to_string();
                    dep.pod_spec.containers[0].resources.cpu_request = "100m".to_string();
                    dep.pod_spec.containers[0].ports.push(
                        orbit_core::kubernetes::edit_forms::ContainerPortEntry {
                            name: "http".to_string(),
                            container_port: "80".to_string(),
                            protocol: "TCP".to_string(),
                        },
                    );
                }
            },
            true,
        );
        assert!(dep_session.is_dirty());
        assert!(dep_session.can_save());
        assert!(dep_session.yaml_content.contains("replicas: 4"));
        assert!(dep_session.yaml_content.contains("nginx:1.27"));
        assert!(dep_session.yaml_content.contains("containerPort: 80"));
    }

    #[test]
    fn test_workload_form_input_specs_and_mutations_preserve_edits_on_validation_error() {
        let mut session =
            EditSessionState::new(sample_target("Deployment", Some("default"), "web"), 1);
        let raw = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": { "name": "web", "namespace": "default" },
            "spec": {
                "replicas": 1,
                "template": {
                    "spec": {
                        "containers": [{ "name": "app", "image": "app:1.0" }]
                    }
                }
            }
        });
        let yaml = format_raw_resource_yaml(&raw).expect("format yaml");
        session.apply_loaded(1, raw, yaml);

        let specs = collect_form_input_specs(session.form_model.as_ref().expect("form"));
        assert!(
            specs
                .iter()
                .any(|(id, val, _)| id == "workload:replicas" && val == "1")
        );
        assert!(
            specs
                .iter()
                .any(|(id, val, _)| id == "container:0:image" && val == "app:1.0")
        );

        session.update_form_model(
            |form| {
                apply_input_value_to_form(
                    form,
                    "container:0:working_dir",
                    "relative/dir".to_string(),
                );
            },
            false,
        );
        assert!(session.active_error_banner().is_some());
        assert!(!session.can_save());

        let specs_after = collect_form_input_specs(session.form_model.as_ref().expect("form"));
        assert!(
            specs_after
                .iter()
                .any(|(id, val, _)| id == "container:0:working_dir" && val == "relative/dir")
        );
    }

    #[test]
    fn test_edit_session_create_mode_initializes_ready_from_default_manifest() {
        let manifest = orbit_core::kubernetes::edit_forms::default_resource_manifest(
            "Deployment",
            Some("staging"),
        )
        .expect("default deployment manifest");
        let target = EditTabTarget::new_create("Deployment", Some("staging".to_string()));
        let session = EditSessionState::new_create(target, manifest);

        assert!(session.is_create());
        assert_eq!(session.status, EditTabStatus::Ready);
        assert_eq!(session.mode, EditMode::Form);
        assert_eq!(session.create_name, "");
        assert_eq!(session.create_namespace.as_deref(), Some("staging"));
        assert!(session.form_model.is_some());
        assert!(
            !session.can_save(),
            "empty name must block Create submission"
        );

        let specs = collect_session_form_input_specs(&session);
        assert!(
            specs
                .iter()
                .any(|(id, val, _)| id == "create:name" && val.is_empty())
        );
        assert!(
            !specs.iter().any(|(id, _, _)| id == "create:namespace"),
            "create:namespace must use SelectState, not text InputState"
        );
    }

    #[test]
    fn test_resolve_create_namespace_options_sorts_dedups_and_preserves_current() {
        let available = vec![
            "staging".to_string(),
            "default".to_string(),
            "staging".to_string(),
            "".to_string(),
            "prod".to_string(),
        ];
        let options = resolve_create_namespace_options(&available, Some("custom-ns"));
        let labels: Vec<&str> = options.iter().map(|s| s.as_ref()).collect();
        assert_eq!(labels, vec!["custom-ns", "default", "prod", "staging"]);
    }

    #[test]
    fn test_resolve_create_namespace_options_falls_back_to_default_when_empty() {
        let none_opts = resolve_create_namespace_options(&[], None);
        assert_eq!(
            none_opts.iter().map(|s| s.as_ref()).collect::<Vec<_>>(),
            vec!["default"]
        );

        let blank_opts = resolve_create_namespace_options(&[], Some("  "));
        assert_eq!(
            blank_opts.iter().map(|s| s.as_ref()).collect::<Vec<_>>(),
            vec!["default"]
        );
    }

    #[test]
    fn test_resolve_create_namespace_options_uses_current_when_available_empty() {
        let opts = resolve_create_namespace_options(&[], Some("prod"));
        assert_eq!(
            opts.iter().map(|s| s.as_ref()).collect::<Vec<_>>(),
            vec!["prod"]
        );
    }

    #[test]
    fn test_find_namespace_option_index_matches_trimmed_target() {
        let items: Vec<SharedString> = vec!["default".into(), "prod".into(), "staging".into()];
        assert_eq!(
            find_namespace_option_index(&items, Some("prod")),
            Some(IndexPath::new(1))
        );
        assert_eq!(
            find_namespace_option_index(&items, Some("  prod  ")),
            Some(IndexPath::new(1))
        );
        assert_eq!(find_namespace_option_index(&items, Some("missing")), None);
        assert_eq!(find_namespace_option_index(&items, None), None);
        assert_eq!(find_namespace_option_index(&items, Some("")), None);
    }

    #[test]
    fn test_edit_session_create_mode_preserves_name_and_namespace_across_form_yaml_switch() {
        let manifest = orbit_core::kubernetes::edit_forms::default_resource_manifest(
            "Deployment",
            Some("default"),
        )
        .expect("default deployment manifest");
        let target = EditTabTarget::new_create("Deployment", Some("default".to_string()));
        let mut session = EditSessionState::new_create(target, manifest);

        session.update_create_name("my-api".to_string());
        session.update_create_namespace("prod".to_string());
        assert!(session.can_save());

        session.switch_mode(EditMode::Yaml).expect("Form -> YAML");
        assert!(session.yaml_content.contains("name: my-api"));
        assert!(session.yaml_content.contains("namespace: prod"));

        let edited_yaml = session
            .yaml_content
            .replace("name: my-api", "name: my-api-v2")
            .replace("namespace: prod", "namespace: qa");
        session.update_yaml_from_editor(edited_yaml);
        session.switch_mode(EditMode::Form).expect("YAML -> Form");

        assert_eq!(session.create_name, "my-api-v2");
        assert_eq!(session.create_namespace.as_deref(), Some("qa"));
        assert!(session.can_save());
    }

    #[test]
    fn test_edit_session_create_mode_validates_missing_name_and_begins_create_payload() {
        let manifest =
            orbit_core::kubernetes::edit_forms::default_resource_manifest("Pod", Some("default"))
                .expect("default pod manifest");
        let target = EditTabTarget::new_create("Pod", Some("default".to_string()));
        let mut session = EditSessionState::new_create(target, manifest);

        let err = session
            .begin_save(10)
            .expect_err("empty name should fail begin_save");
        assert!(err.contains("name"), "unexpected error: {err}");
        assert_eq!(session.status, EditTabStatus::Ready);

        session.update_create_name("demo-pod".to_string());
        assert!(session.can_save());

        let payload = session.begin_save(11).expect("valid create should succeed");
        assert_eq!(session.status, EditTabStatus::Saving);
        assert_eq!(session.save_request_id, Some(11));
        assert_eq!(payload["metadata"]["name"], "demo-pod");
        assert_eq!(payload["metadata"]["namespace"], "default");
    }

    #[test]
    fn test_edit_session_create_mode_removing_metadata_in_yaml_clears_name_and_blocks_create() {
        let manifest =
            orbit_core::kubernetes::edit_forms::default_resource_manifest("Pod", Some("default"))
                .expect("default pod manifest");
        let target = EditTabTarget::new_create("Pod", Some("default".to_string()));
        let mut session = EditSessionState::new_create(target, manifest);

        session.update_create_name("demo-pod".to_string());
        assert!(session.can_save());

        session.switch_mode(EditMode::Yaml).expect("Form -> YAML");
        session.update_yaml_from_editor("apiVersion: v1\nkind: Pod\nspec: {}\n".to_string());

        assert_eq!(session.create_name, "");
        assert_eq!(session.create_namespace.as_deref(), Some(""));
        assert!(!session.can_save());
        assert!(session.begin_save(12).is_err());
    }

    #[test]
    fn test_edit_session_clone_loading_and_apply_cloned_loaded() {
        let target = EditTabTarget::new_clone("Deployment", Some("prod".to_string()), "api");
        let mut session = EditSessionState::new_clone_loading(target, 7);
        assert_eq!(session.status, EditTabStatus::Loading);
        assert!(session.is_create());
        assert!(session.target.is_clone());
        assert_eq!(session.load_request_id, 7);
        assert!(session.create_name.is_empty());
        assert_eq!(session.create_namespace.as_deref(), Some("prod"));
        assert!(!session.can_save());

        let deployment_json = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {
                "name": "api",
                "namespace": "prod",
                "uid": "uid-999",
                "resourceVersion": "42",
                "creationTimestamp": "2026-01-01T00:00:00Z",
                "labels": { "app": "api" }
            },
            "spec": {
                "replicas": 2,
                "template": {
                    "spec": {
                        "containers": [{ "name": "api", "image": "nginx:1.27" }]
                    }
                }
            },
            "status": { "readyReplicas": 2 }
        });

        assert!(!session.apply_cloned_loaded(999, deployment_json.clone()));
        assert!(session.apply_cloned_loaded(7, deployment_json));
        assert_eq!(session.status, EditTabStatus::Ready);
        assert!(session.is_create());
        assert_eq!(session.create_name, "api-copy");
        assert_eq!(session.create_namespace.as_deref(), Some("prod"));
        assert!(session.form_model.is_some());
        assert!(!session.yaml_content.contains("uid:"));
        assert!(!session.yaml_content.contains("resourceVersion:"));
        assert!(!session.yaml_content.contains("status:"));
        assert!(session.can_save());

        session.update_create_name("api-canary".to_string());
        session.update_create_namespace("staging".to_string());
        let payload = session.begin_save(8).expect("begin_save should succeed");
        assert_eq!(payload["metadata"]["name"], "api-canary");
        assert_eq!(payload["metadata"]["namespace"], "staging");
        assert_eq!(session.status, EditTabStatus::Saving);
        assert_eq!(session.save_request_id, Some(8));
    }
}
