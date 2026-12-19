use serde_json::{Map, Value};

use super::*;

pub(super) fn non_empty_str(map: Option<&Map<String, Value>>, key: &str) -> String {
    map.and_then(|m| m.get(key))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub(super) fn extract_container_env(c: &Map<String, Value>) -> Vec<ContainerEnvEntry> {
    let mut entries = Vec::new();
    if let Some(env_arr) = c.get("env").and_then(Value::as_array) {
        for item in env_arr {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let name = non_empty_str(Some(obj), "name");
            if let Some(vf) = obj.get("valueFrom").and_then(Value::as_object) {
                if let Some(cm) = vf.get("configMapKeyRef").and_then(Value::as_object) {
                    entries.push(ContainerEnvEntry {
                        source_type: EnvSourceType::ConfigMapKey,
                        name,
                        ref_name: non_empty_str(Some(cm), "name"),
                        ref_key: non_empty_str(Some(cm), "key"),
                        ..Default::default()
                    });
                } else if let Some(sec) = vf.get("secretKeyRef").and_then(Value::as_object) {
                    entries.push(ContainerEnvEntry {
                        source_type: EnvSourceType::SecretKey,
                        name,
                        ref_name: non_empty_str(Some(sec), "name"),
                        ref_key: non_empty_str(Some(sec), "key"),
                        ..Default::default()
                    });
                } else if let Some(fr) = vf.get("fieldRef").and_then(Value::as_object) {
                    entries.push(ContainerEnvEntry {
                        source_type: EnvSourceType::FieldRef,
                        name,
                        field_path: non_empty_str(Some(fr), "fieldPath"),
                        ..Default::default()
                    });
                } else if let Some(rfr) = vf.get("resourceFieldRef").and_then(Value::as_object) {
                    entries.push(ContainerEnvEntry {
                        source_type: EnvSourceType::ResourceFieldRef,
                        name,
                        ref_name: non_empty_str(Some(rfr), "containerName"),
                        ref_key: non_empty_str(Some(rfr), "resource"),
                        ..Default::default()
                    });
                } else {
                    entries.push(ContainerEnvEntry {
                        source_type: EnvSourceType::Literal,
                        name,
                        value: non_empty_str(Some(obj), "value"),
                        ..Default::default()
                    });
                }
            } else {
                entries.push(ContainerEnvEntry {
                    source_type: EnvSourceType::Literal,
                    name,
                    value: non_empty_str(Some(obj), "value"),
                    ..Default::default()
                });
            }
        }
    }
    if let Some(env_from_arr) = c.get("envFrom").and_then(Value::as_array) {
        for item in env_from_arr {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let prefix = non_empty_str(Some(obj), "prefix");
            if let Some(cm) = obj.get("configMapRef").and_then(Value::as_object) {
                entries.push(ContainerEnvEntry {
                    source_type: EnvSourceType::ConfigMapEnvFrom,
                    ref_name: non_empty_str(Some(cm), "name"),
                    prefix,
                    ..Default::default()
                });
            } else if let Some(sec) = obj.get("secretRef").and_then(Value::as_object) {
                entries.push(ContainerEnvEntry {
                    source_type: EnvSourceType::SecretEnvFrom,
                    ref_name: non_empty_str(Some(sec), "name"),
                    prefix,
                    ..Default::default()
                });
            }
        }
    }
    entries
}

pub(super) fn extract_container_form(c: &Map<String, Value>) -> ContainerFormValues {
    let res = c.get("resources").and_then(Value::as_object);
    let req = res
        .and_then(|r| r.get("requests"))
        .and_then(Value::as_object);
    let lim = res.and_then(|r| r.get("limits")).and_then(Value::as_object);

    let ports = c
        .get("ports")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .map(|p| ContainerPortEntry {
                    name: non_empty_str(Some(p), "name"),
                    container_port: p
                        .get("containerPort")
                        .map(value_as_string)
                        .unwrap_or_default(),
                    protocol: p
                        .get("protocol")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("TCP")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default();

    let image_pull_policy = c
        .get("imagePullPolicy")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("IfNotPresent")
        .to_string();

    ContainerFormValues {
        name: non_empty_str(Some(c), "name"),
        image: non_empty_str(Some(c), "image"),
        image_pull_policy,
        working_dir: non_empty_str(Some(c), "workingDir"),
        command: value_to_string_vec(c.get("command")),
        args: value_to_string_vec(c.get("args")),
        resources: ContainerResourcesValues {
            cpu_request: non_empty_str(req, "cpu"),
            memory_request: non_empty_str(req, "memory"),
            cpu_limit: non_empty_str(lim, "cpu"),
            memory_limit: non_empty_str(lim, "memory"),
        },
        environments: extract_container_env(c),
        ports,
    }
}

pub fn extract_pod_spec_form(
    pod_spec: Option<&Map<String, Value>>,
    default_restart_policy: &str,
) -> PodSpecFormValues {
    let restart_policy = pod_spec
        .and_then(|s| s.get("restartPolicy"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_restart_policy)
        .to_string();
    let termination_grace_period_seconds = pod_spec
        .and_then(|s| s.get("terminationGracePeriodSeconds"))
        .and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_i64().and_then(|n| u64::try_from(n).ok()))
        })
        .map(|n| n.to_string())
        .unwrap_or_else(|| "30".to_string());
    let dns_policy = pod_spec
        .and_then(|s| s.get("dnsPolicy"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("ClusterFirst")
        .to_string();
    let containers = pod_spec
        .and_then(|s| s.get("containers"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .map(extract_container_form)
                .collect()
        })
        .unwrap_or_default();

    PodSpecFormValues {
        service_account_name: non_empty_str(pod_spec, "serviceAccountName"),
        restart_policy,
        termination_grace_period_seconds,
        dns_policy,
        node_selector: map_to_kv_entries(pod_spec.and_then(|s| s.get("nodeSelector"))),
        host_network: pod_spec
            .and_then(|s| s.get("hostNetwork"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        host_pid: pod_spec
            .and_then(|s| s.get("hostPID"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        host_ipc: pod_spec
            .and_then(|s| s.get("hostIPC"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        containers,
    }
}

pub(super) fn set_or_remove_trimmed_str(map: &mut Map<String, Value>, key: &str, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        map.remove(key);
    } else {
        map.insert(key.to_string(), Value::String(trimmed.to_string()));
    }
}

pub(super) fn set_or_remove_u64_str(map: &mut Map<String, Value>, key: &str, value: &str) {
    let trimmed = value.trim();
    if let Ok(num) = trimmed.parse::<u64>() {
        map.insert(key.to_string(), Value::Number(num.into()));
    } else if trimmed.is_empty() {
        map.remove(key);
    }
}

pub(super) fn set_or_remove_bool(map: &mut Map<String, Value>, key: &str, value: bool) {
    if value {
        map.insert(key.to_string(), Value::Bool(true));
    } else {
        map.remove(key);
    }
}

pub(super) fn apply_container_env(
    c_map: &mut Map<String, Value>,
    environments: &[ContainerEnvEntry],
) {
    let mut env_list = Vec::new();
    let mut env_from_list = Vec::new();

    for entry in environments {
        match entry.source_type {
            EnvSourceType::ConfigMapEnvFrom => {
                let ref_name = entry.ref_name.trim();
                if ref_name.is_empty() {
                    continue;
                }
                let mut item = Map::new();
                let mut cm_ref = Map::new();
                cm_ref.insert("name".to_string(), Value::String(ref_name.to_string()));
                item.insert("configMapRef".to_string(), Value::Object(cm_ref));
                set_or_remove_trimmed_str(&mut item, "prefix", &entry.prefix);
                env_from_list.push(Value::Object(item));
            }
            EnvSourceType::SecretEnvFrom => {
                let ref_name = entry.ref_name.trim();
                if ref_name.is_empty() {
                    continue;
                }
                let mut item = Map::new();
                let mut sec_ref = Map::new();
                sec_ref.insert("name".to_string(), Value::String(ref_name.to_string()));
                item.insert("secretRef".to_string(), Value::Object(sec_ref));
                set_or_remove_trimmed_str(&mut item, "prefix", &entry.prefix);
                env_from_list.push(Value::Object(item));
            }
            _ => {
                let name = entry.name.trim();
                if name.is_empty() {
                    continue;
                }
                let mut item = Map::new();
                item.insert("name".to_string(), Value::String(name.to_string()));
                match entry.source_type {
                    EnvSourceType::Literal => {
                        item.insert("value".to_string(), Value::String(entry.value.clone()));
                    }
                    EnvSourceType::ConfigMapKey => {
                        let mut key_ref = Map::new();
                        key_ref.insert(
                            "name".to_string(),
                            Value::String(entry.ref_name.trim().to_string()),
                        );
                        key_ref.insert(
                            "key".to_string(),
                            Value::String(entry.ref_key.trim().to_string()),
                        );
                        let mut vf = Map::new();
                        vf.insert("configMapKeyRef".to_string(), Value::Object(key_ref));
                        item.insert("valueFrom".to_string(), Value::Object(vf));
                    }
                    EnvSourceType::SecretKey => {
                        let mut key_ref = Map::new();
                        key_ref.insert(
                            "name".to_string(),
                            Value::String(entry.ref_name.trim().to_string()),
                        );
                        key_ref.insert(
                            "key".to_string(),
                            Value::String(entry.ref_key.trim().to_string()),
                        );
                        let mut vf = Map::new();
                        vf.insert("secretKeyRef".to_string(), Value::Object(key_ref));
                        item.insert("valueFrom".to_string(), Value::Object(vf));
                    }
                    EnvSourceType::FieldRef => {
                        let mut fr = Map::new();
                        fr.insert(
                            "fieldPath".to_string(),
                            Value::String(entry.field_path.trim().to_string()),
                        );
                        let mut vf = Map::new();
                        vf.insert("fieldRef".to_string(), Value::Object(fr));
                        item.insert("valueFrom".to_string(), Value::Object(vf));
                    }
                    EnvSourceType::ResourceFieldRef => {
                        let mut rfr = Map::new();
                        set_or_remove_trimmed_str(&mut rfr, "containerName", &entry.ref_name);
                        rfr.insert(
                            "resource".to_string(),
                            Value::String(entry.ref_key.trim().to_string()),
                        );
                        let mut vf = Map::new();
                        vf.insert("resourceFieldRef".to_string(), Value::Object(rfr));
                        item.insert("valueFrom".to_string(), Value::Object(vf));
                    }
                    EnvSourceType::ConfigMapEnvFrom | EnvSourceType::SecretEnvFrom => {}
                }
                env_list.push(Value::Object(item));
            }
        }
    }

    if env_list.is_empty() {
        c_map.remove("env");
    } else {
        c_map.insert("env".to_string(), Value::Array(env_list));
    }
    if env_from_list.is_empty() {
        c_map.remove("envFrom");
    } else {
        c_map.insert("envFrom".to_string(), Value::Array(env_from_list));
    }
}

pub(super) fn apply_container_resources(
    c_map: &mut Map<String, Value>,
    res: &ContainerResourcesValues,
) {
    let mut resources = c_map
        .get("resources")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let mut requests = resources
        .get("requests")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    set_or_remove_trimmed_str(&mut requests, "cpu", &res.cpu_request);
    set_or_remove_trimmed_str(&mut requests, "memory", &res.memory_request);

    let mut limits = resources
        .get("limits")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    set_or_remove_trimmed_str(&mut limits, "cpu", &res.cpu_limit);
    set_or_remove_trimmed_str(&mut limits, "memory", &res.memory_limit);

    set_or_remove_map_field(&mut resources, "requests", requests);
    set_or_remove_map_field(&mut resources, "limits", limits);

    if resources.is_empty() {
        c_map.remove("resources");
    } else {
        c_map.insert("resources".to_string(), Value::Object(resources));
    }
}

pub(super) fn apply_container_form(
    existing: Option<&Map<String, Value>>,
    c: &ContainerFormValues,
) -> Value {
    let mut c_map = existing.cloned().unwrap_or_default();
    set_or_remove_trimmed_str(&mut c_map, "name", &c.name);
    set_or_remove_trimmed_str(&mut c_map, "image", &c.image);
    set_or_remove_trimmed_str(&mut c_map, "imagePullPolicy", &c.image_pull_policy);
    set_or_remove_trimmed_str(&mut c_map, "workingDir", &c.working_dir);

    let clean_cmd = clean_string_vec(&c.command);
    if clean_cmd.is_empty() {
        c_map.remove("command");
    } else {
        c_map.insert("command".to_string(), Value::Array(clean_cmd));
    }

    let clean_args = clean_string_vec(&c.args);
    if clean_args.is_empty() {
        c_map.remove("args");
    } else {
        c_map.insert("args".to_string(), Value::Array(clean_args));
    }

    apply_container_resources(&mut c_map, &c.resources);
    apply_container_env(&mut c_map, &c.environments);

    let ports_arr: Vec<Value> = c
        .ports
        .iter()
        .filter_map(|p| {
            let port_num = p.container_port.trim().parse::<u16>().ok()?;
            let mut p_map = Map::new();
            set_or_remove_trimmed_str(&mut p_map, "name", &p.name);
            p_map.insert("containerPort".to_string(), Value::Number(port_num.into()));
            let proto = if p.protocol.trim().is_empty() {
                "TCP"
            } else {
                p.protocol.trim()
            };
            p_map.insert("protocol".to_string(), Value::String(proto.to_string()));
            Some(Value::Object(p_map))
        })
        .collect();
    if ports_arr.is_empty() {
        c_map.remove("ports");
    } else {
        c_map.insert("ports".to_string(), Value::Array(ports_arr));
    }

    Value::Object(c_map)
}

pub fn apply_pod_spec_form(pod_spec: &mut Map<String, Value>, form: &PodSpecFormValues) {
    set_or_remove_trimmed_str(pod_spec, "serviceAccountName", &form.service_account_name);
    set_or_remove_trimmed_str(pod_spec, "restartPolicy", &form.restart_policy);
    set_or_remove_u64_str(
        pod_spec,
        "terminationGracePeriodSeconds",
        &form.termination_grace_period_seconds,
    );
    set_or_remove_trimmed_str(pod_spec, "dnsPolicy", &form.dns_policy);
    set_or_remove_map_field(
        pod_spec,
        "nodeSelector",
        kv_entries_to_map(&form.node_selector),
    );
    set_or_remove_bool(pod_spec, "hostNetwork", form.host_network);
    set_or_remove_bool(pod_spec, "hostPID", form.host_pid);
    set_or_remove_bool(pod_spec, "hostIPC", form.host_ipc);

    let existing_containers = pod_spec
        .get("containers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut consumed = vec![false; existing_containers.len()];
    let mut matched_indices: Vec<Option<usize>> = vec![None; form.containers.len()];
    let mut claimed_names = std::collections::HashSet::new();

    for (form_idx, c) in form.containers.iter().enumerate() {
        let name = c.name.trim();
        if !name.is_empty() {
            claimed_names.insert(name);
            if let Some(ex_idx) = existing_containers.iter().enumerate().find_map(|(i, v)| {
                (!consumed[i] && v.get("name").and_then(Value::as_str).map(str::trim) == Some(name))
                    .then_some(i)
            }) {
                consumed[ex_idx] = true;
                matched_indices[form_idx] = Some(ex_idx);
            }
        }
    }

    let updated_containers: Vec<Value> = form
        .containers
        .iter()
        .enumerate()
        .map(|(idx, c)| {
            let existing_idx = matched_indices[idx].or_else(|| {
                let candidate = existing_containers.get(idx)?;
                let candidate_name = candidate
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or_default();
                (!consumed[idx] && !claimed_names.contains(candidate_name)).then(|| {
                    consumed[idx] = true;
                    idx
                })
            });
            let existing =
                existing_idx.and_then(|i| existing_containers.get(i).and_then(Value::as_object));
            apply_container_form(existing, c)
        })
        .collect();
    pod_spec.insert("containers".to_string(), Value::Array(updated_containers));
}

pub(super) fn validate_non_negative_int_str(value: &str, label: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.parse::<u64>().is_err() {
        Some(format!("{label} must be a non-negative integer."))
    } else {
        None
    }
}

pub fn validate_pod_spec_form(pod_spec: &PodSpecFormValues) -> Option<String> {
    if !pod_spec.service_account_name.trim().is_empty()
        && !is_valid_k8s_name(&pod_spec.service_account_name)
    {
        return Some("Service account name must be a valid Kubernetes RFC 1123 name.".to_string());
    }
    if let Some(err) = validate_non_negative_int_str(
        &pod_spec.termination_grace_period_seconds,
        "Termination grace period",
    ) {
        return Some(err);
    }
    for (idx, c) in pod_spec.containers.iter().enumerate() {
        let cname = c.name.trim();
        if cname.is_empty() || !is_valid_k8s_label(cname) {
            return Some(format!(
                "Container #{} name must be a valid Kubernetes RFC 1123 label.",
                idx + 1
            ));
        }
        if c.image.trim().is_empty() {
            return Some(format!("Container '{cname}' image is required."));
        }
        if !is_valid_path(&c.working_dir) {
            return Some(format!(
                "Container '{cname}' working directory must be empty or start with '/'."
            ));
        }
        for (env_idx, env) in c.environments.iter().enumerate() {
            let env_num = env_idx + 1;
            match env.source_type {
                EnvSourceType::Literal => {
                    if env.name.trim().is_empty() {
                        return Some(format!(
                            "Container '{cname}' env #{env_num} variable name is required."
                        ));
                    }
                }
                EnvSourceType::ConfigMapKey | EnvSourceType::SecretKey => {
                    if env.name.trim().is_empty()
                        || env.ref_name.trim().is_empty()
                        || env.ref_key.trim().is_empty()
                    {
                        return Some(format!(
                            "Container '{cname}' env #{env_num} requires variable name, reference name, and key."
                        ));
                    }
                }
                EnvSourceType::FieldRef => {
                    if env.name.trim().is_empty() || env.field_path.trim().is_empty() {
                        return Some(format!(
                            "Container '{cname}' env #{env_num} requires variable name and fieldPath."
                        ));
                    }
                }
                EnvSourceType::ResourceFieldRef => {
                    if env.name.trim().is_empty() || env.ref_key.trim().is_empty() {
                        return Some(format!(
                            "Container '{cname}' env #{env_num} requires variable name and resource."
                        ));
                    }
                }
                EnvSourceType::ConfigMapEnvFrom | EnvSourceType::SecretEnvFrom => {
                    if env.ref_name.trim().is_empty() {
                        return Some(format!(
                            "Container '{cname}' envFrom #{env_num} requires a reference name."
                        ));
                    }
                }
            }
        }
        for port in &c.ports {
            if !port.name.trim().is_empty() && !is_valid_k8s_label(&port.name) {
                return Some(format!(
                    "Container '{cname}' port name '{}' must be a valid RFC 1123 label.",
                    port.name
                ));
            }
            if !is_valid_port(&port.container_port) {
                return Some(format!(
                    "Container '{cname}' port '{}' must be between 1 and 65535.",
                    port.container_port
                ));
            }
        }
    }
    None
}
