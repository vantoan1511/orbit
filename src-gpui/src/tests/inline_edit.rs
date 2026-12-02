use super::*;

#[test]
fn test_begin_replicas_edit_populates_draft_and_matches_cell() {
    let mut state = InlineEditState::default();
    let draft = state.begin_replicas("Deployment", "default", "web", 3);
    assert_eq!(draft, "3");
    assert!(state.is_active());
    assert!(state.is_editing_cell("Deployment", "default", "web", InlineEditColumn::Replicas));
    assert!(!state.is_editing_cell("Deployment", "default", "web", InlineEditColumn::Images));
    assert!(!state.is_editing_cell("Deployment", "default", "api", InlineEditColumn::Replicas));
    assert_eq!(state.active_error(), None);
}

#[test]
fn test_begin_image_edit_uses_primary_container_for_multi_container_workload() {
    let mut state = InlineEditState::default();
    let containers = vec![
        ContainerImageInfo {
            name: "app".to_string(),
            image: "nginx:1.25".to_string(),
        },
        ContainerImageInfo {
            name: "sidecar".to_string(),
            image: "envoy:1.30".to_string(),
        },
    ];
    let images = vec!["nginx:1.25".to_string(), "envoy:1.30".to_string()];

    let draft = state
        .begin_image("StatefulSet", "prod", "db", &containers, &images)
        .expect("primary container should start inline image edit");
    assert_eq!(draft, "nginx:1.25");
    assert!(state.is_editing_cell("StatefulSet", "prod", "db", InlineEditColumn::Images));

    state.update_draft("nginx:1.27");
    let commit = state
        .validate_and_commit()
        .expect("valid image should commit");
    assert_eq!(
        commit,
        InlineEditCommit::UpdateImage {
            target: InlineEditTarget {
                kind: "StatefulSet".to_string(),
                namespace: "prod".to_string(),
                name: "db".to_string(),
                column: InlineEditColumn::Images,
            },
            container_name: "app".to_string(),
            image: "nginx:1.27".to_string(),
        }
    );
    assert!(!state.is_active());
}

#[test]
fn test_validate_and_commit_replicas_valid_numeric_change() {
    let mut state = InlineEditState::default();
    state.begin_replicas("Deployment", "default", "web", 2);
    state.update_draft(" 5 ");

    let commit = state
        .validate_and_commit()
        .expect("valid replica count should commit");
    assert_eq!(
        commit,
        InlineEditCommit::Scale {
            target: InlineEditTarget {
                kind: "Deployment".to_string(),
                namespace: "default".to_string(),
                name: "web".to_string(),
                column: InlineEditColumn::Replicas,
            },
            replicas: 5,
        }
    );
    assert!(!state.is_active());
}

#[test]
fn test_validate_and_commit_replicas_rejects_negative_non_numeric_empty_and_over_max() {
    let mut state = InlineEditState::default();
    state.begin_replicas("Deployment", "default", "web", 2);

    for invalid in ["", "   ", "-1", "abc", "10001"] {
        state.update_draft(invalid);
        let err = state
            .validate_and_commit()
            .expect_err(&format!("expected '{invalid}' to be rejected"));
        assert!(!err.is_empty());
        assert!(state.is_active());
        assert_eq!(state.active_error(), Some(err.as_str()));
    }
}

#[test]
fn test_validate_and_commit_unchanged_value_returns_no_change() {
    let mut state = InlineEditState::default();
    state.begin_replicas("ReplicaSet", "default", "web-rs", 3);
    state.update_draft("3");
    assert_eq!(
        state.validate_and_commit().expect("unchanged should succeed"),
        InlineEditCommit::NoChange
    );
    assert!(!state.is_active());

    let containers = vec![ContainerImageInfo {
        name: "app".to_string(),
        image: "nginx:1.25".to_string(),
    }];
    state.begin_image("DaemonSet", "kube-system", "fluentd", &containers, &[]);
    state.update_draft("  nginx:1.25  ");
    assert_eq!(
        state.validate_and_commit().expect("unchanged image should succeed"),
        InlineEditCommit::NoChange
    );
    assert!(!state.is_active());
}

#[test]
fn test_validate_and_commit_image_trims_and_rejects_empty_or_whitespace() {
    let mut state = InlineEditState::default();
    let containers = vec![ContainerImageInfo {
        name: "app".to_string(),
        image: "nginx:1.25".to_string(),
    }];
    state.begin_image("Deployment", "default", "web", &containers, &[]);

    for invalid in ["", "   ", "nginx 1.27", "nginx\t1.27"] {
        state.update_draft(invalid);
        let err = state
            .validate_and_commit()
            .expect_err(&format!("expected '{invalid}' to be rejected"));
        assert!(!err.is_empty());
        assert!(state.is_active());
        assert_eq!(state.active_error(), Some(err.as_str()));
    }

    state.update_draft("  ghcr.io/org/web:v2.1.0  ");
    assert_eq!(
        state.validate_and_commit().expect("trimmed image should commit"),
        InlineEditCommit::UpdateImage {
            target: InlineEditTarget {
                kind: "Deployment".to_string(),
                namespace: "default".to_string(),
                name: "web".to_string(),
                column: InlineEditColumn::Images,
            },
            container_name: "app".to_string(),
            image: "ghcr.io/org/web:v2.1.0".to_string(),
        }
    );
}

#[test]
fn test_cancel_clears_active_edit_and_error() {
    let mut state = InlineEditState::default();
    state.begin_replicas("Deployment", "default", "web", 2);
    state.update_draft("invalid");
    assert!(state.validate_and_commit().is_err());
    assert!(state.active_error().is_some());

    state.cancel();
    assert!(!state.is_active());
    assert_eq!(state.active_error(), None);
}

#[test]
fn test_starting_new_edit_replaces_previous_active_edit() {
    let mut state = InlineEditState::default();
    state.begin_replicas("Deployment", "default", "web", 2);
    state.update_draft("bad");
    let _ = state.validate_and_commit();
    assert!(state.active_error().is_some());

    let draft = state.begin_replicas("StatefulSet", "prod", "db", 4);
    assert_eq!(draft, "4");
    assert!(!state.is_editing_cell("Deployment", "default", "web", InlineEditColumn::Replicas));
    assert!(state.is_editing_cell("StatefulSet", "prod", "db", InlineEditColumn::Replicas));
    assert_eq!(state.active_error(), None);
}
