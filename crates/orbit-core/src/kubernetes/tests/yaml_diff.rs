use crate::kubernetes::yaml_diff::{
    build_side_by_side_rows, compute_yaml_diff, DiffLineKind,
};

#[test]
fn identical_yaml_produces_no_added_or_removed_lines() {
    let yaml = "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: app-config\n";
    let diff = compute_yaml_diff(yaml, yaml, false);

    assert!(!diff.is_create);
    assert_eq!(diff.added_count, 0);
    assert_eq!(diff.removed_count, 0);
    assert_eq!(diff.lines.len(), 4);
    for (idx, line) in diff.lines.iter().enumerate() {
        assert_eq!(line.kind, DiffLineKind::Context);
        assert_eq!(line.old_line, Some(idx + 1));
        assert_eq!(line.new_line, Some(idx + 1));
    }
}

#[test]
fn modified_added_and_removed_lines_track_counts_and_line_numbers() {
    let live = "\
apiVersion: apps/v1
kind: Deployment
spec:
  replicas: 2
  oldField: true
  template:
    spec:
      image: nginx:1.25
";
    let proposed = "\
apiVersion: apps/v1
kind: Deployment
spec:
  replicas: 4
  template:
    spec:
      image: nginx:1.27
      newField: yes
";

    let diff = compute_yaml_diff(live, proposed, false);

    assert!(!diff.is_create);
    assert_eq!(diff.removed_count, 3);
    assert_eq!(diff.added_count, 3);

    let removed: Vec<(Option<usize>, &str)> = diff
        .lines
        .iter()
        .filter(|l| l.kind == DiffLineKind::Removed)
        .map(|l| (l.old_line, l.content.as_str()))
        .collect();
    assert_eq!(
        removed,
        vec![
            (Some(4), "  replicas: 2"),
            (Some(5), "  oldField: true"),
            (Some(8), "      image: nginx:1.25"),
        ]
    );

    let added: Vec<(Option<usize>, &str)> = diff
        .lines
        .iter()
        .filter(|l| l.kind == DiffLineKind::Added)
        .map(|l| (l.new_line, l.content.as_str()))
        .collect();
    assert_eq!(
        added,
        vec![
            (Some(4), "  replicas: 4"),
            (Some(7), "      image: nginx:1.27"),
            (Some(8), "      newField: yes"),
        ]
    );
}

#[test]
fn create_mode_marks_all_proposed_lines_as_added() {
    let proposed = "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: app-config\n";
    let diff = compute_yaml_diff("", proposed, true);

    assert!(diff.is_create);
    assert_eq!(diff.added_count, 4);
    assert_eq!(diff.removed_count, 0);
    assert_eq!(diff.lines.len(), 4);
    for (idx, line) in diff.lines.iter().enumerate() {
        assert_eq!(line.kind, DiffLineKind::Added);
        assert_eq!(line.old_line, None);
        assert_eq!(line.new_line, Some(idx + 1));
    }
}

#[test]
fn create_mode_with_empty_yaml_produces_empty_diff() {
    let diff = compute_yaml_diff("", "", true);
    assert!(diff.is_create);
    assert_eq!(diff.added_count, 0);
    assert_eq!(diff.removed_count, 0);
    assert!(diff.lines.is_empty());
}

#[test]
fn build_side_by_side_rows_pairs_adjacent_changes_and_aligns_context() {
    let live = "\
spec:
  replicas: 2
  oldA: 1
  oldB: 2
  keep: true
";
    let proposed = "\
spec:
  replicas: 4
  keep: true
  extra: ok
";

    let diff = compute_yaml_diff(live, proposed, false);
    let rows = build_side_by_side_rows(&diff);

    // Row 0: context `spec:`
    assert_eq!(
        rows[0].left.as_ref().map(|l| l.kind),
        Some(DiffLineKind::Context)
    );
    assert_eq!(
        rows[0].right.as_ref().map(|l| l.kind),
        Some(DiffLineKind::Context)
    );

    // Row 1: paired replicas change
    assert_eq!(
        rows[1].left.as_ref().map(|l| l.content.as_str()),
        Some("  replicas: 2")
    );
    assert_eq!(
        rows[1].right.as_ref().map(|l| l.content.as_str()),
        Some("  replicas: 4")
    );

    // Row 2 & 3: unpaired removals
    assert_eq!(
        rows[2].left.as_ref().map(|l| l.content.as_str()),
        Some("  oldA: 1")
    );
    assert!(rows[2].right.is_none());
    assert_eq!(
        rows[3].left.as_ref().map(|l| l.content.as_str()),
        Some("  oldB: 2")
    );
    assert!(rows[3].right.is_none());

    // Row 4: context `  keep: true`
    assert_eq!(
        rows[4].left.as_ref().map(|l| l.content.as_str()),
        Some("  keep: true")
    );
    assert_eq!(
        rows[4].right.as_ref().map(|l| l.content.as_str()),
        Some("  keep: true")
    );

    // Row 5: unpaired addition
    assert!(rows[5].left.is_none());
    assert_eq!(
        rows[5].right.as_ref().map(|l| l.content.as_str()),
        Some("  extra: ok")
    );
    assert_eq!(rows.len(), 6);
}
