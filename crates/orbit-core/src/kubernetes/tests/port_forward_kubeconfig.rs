use super::*;
use std::ffi::OsStr;

#[test]
fn test_configure_kubectl_port_forward_sets_multi_path_kubeconfig_and_context() {
    let mut cmd = tokio::process::Command::new("kubectl");
    let paths = vec![
        "/tmp/kube-a.yaml".to_string(),
        "/tmp/kube-b.yaml".to_string(),
    ];
    let request = PortForwardRequest {
        namespace: "default".to_string(),
        kind: "Service".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };

    configure_kubectl_port_forward_command(&mut cmd, &paths, Some("staging-ctx"), &request);

    let expected_kubeconfig = std::env::join_paths(&paths).expect("join kubeconfig paths");
    let envs: Vec<(&OsStr, Option<&OsStr>)> = cmd.as_std().get_envs().collect();
    assert!(
        envs.iter()
            .any(|(k, v)| *k == OsStr::new("KUBECONFIG") && *v == Some(expected_kubeconfig.as_os_str())),
        "expected KUBECONFIG env {:?}, got {:?}",
        expected_kubeconfig,
        envs
    );

    let args: Vec<String> = cmd
        .as_std()
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        vec![
            "--context",
            "staging-ctx",
            "port-forward",
            "-n",
            "default",
            "service/api",
            "8080:80",
        ]
    );
}

#[test]
fn test_configure_kubectl_port_forward_omits_kubeconfig_env_when_paths_empty() {
    let mut cmd = tokio::process::Command::new("kubectl");
    let request = PortForwardRequest {
        namespace: "default".to_string(),
        kind: "Pod".to_string(),
        name: "web-0".to_string(),
        local_port: 9090,
        remote_port: 8080,
    };

    configure_kubectl_port_forward_command(&mut cmd, &[], Some("ctx"), &request);

    let has_kubeconfig_override = cmd
        .as_std()
        .get_envs()
        .any(|(k, _)| k == OsStr::new("KUBECONFIG"));
    assert!(
        !has_kubeconfig_override,
        "KUBECONFIG must not be overridden when resolved paths are empty"
    );

    let args: Vec<String> = cmd
        .as_std()
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        vec![
            "--context",
            "ctx",
            "port-forward",
            "-n",
            "default",
            "pod/web-0",
            "9090:8080",
        ]
    );
}
