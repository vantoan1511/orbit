use super::*;

fn sample_target() -> LogsTabTarget {
    LogsTabTarget {
        kind: "Deployment".to_string(),
        namespace: "default".to_string(),
        name: "api".to_string(),
    }
}

#[test]
fn test_log_viewer_defaults() {
    let state = LogViewerState::new(sample_target(), 1);
    assert_eq!(state.tail_lines, 50);
    assert!(!state.include_unavailable_pods);
    assert!(state.is_following);
    assert!(!state.is_paused);
    assert!(state.wrap_lines);
    assert_eq!(LOG_LINE_LIMIT_OPTIONS, [50, 100, 200, 500, 1000]);
}

#[test]
fn test_log_line_formatting_includes_timestamp_pod_container_and_message() {
    let entry = LogEntry::from_raw(
        "api-7f9b",
        "app",
        "2026-11-25T12:00:00Z started server".to_string(),
    );
    assert_eq!(entry.timestamp.as_deref(), Some("2026-11-25T12:00:00Z"));
    assert_eq!(entry.pod, "api-7f9b");
    assert_eq!(entry.container, "app");
    assert_eq!(entry.message, "started server");
    assert_eq!(
        entry.format_line(),
        "2026-11-25T12:00:00Z  api-7f9b/app  started server"
    );
}

#[test]
fn test_pause_buffers_incoming_lines_and_resume_flushes() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.push_lines("pod-1", "app", vec!["line 1".to_string()]);
    assert_eq!(state.entries.len(), 1);

    state.toggle_pause();
    assert!(state.is_paused);
    state.push_lines("pod-1", "app", vec!["line 2".to_string(), "line 3".to_string()]);
    assert_eq!(state.entries.len(), 1);
    assert_eq!(state.paused_buffer.len(), 2);

    state.toggle_pause();
    assert!(!state.is_paused);
    assert!(state.paused_buffer.is_empty());
    assert_eq!(state.entries.len(), 3);
    assert_eq!(state.entries[1].message, "line 2");
    assert_eq!(state.entries[2].message, "line 3");
}

#[test]
fn test_search_filters_and_navigates_matches() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.push_lines(
        "pod-1",
        "app",
        vec![
            "INFO starting".to_string(),
            "ERROR connection refused".to_string(),
            "INFO healthy".to_string(),
            "error timeout".to_string(),
        ],
    );

    state.set_search_query("ERROR".to_string());
    let visible = state.visible_indices();
    assert_eq!(visible, vec![1, 3]);
    assert_eq!(state.active_match_pos, Some(0));

    state.next_match();
    assert_eq!(state.active_match_pos, Some(1));
    state.next_match();
    assert_eq!(state.active_match_pos, Some(0));

    state.prev_match();
    assert_eq!(state.active_match_pos, Some(1));
}

#[test]
fn test_line_selection_click_shift_click_and_copy_selected_text() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.push_lines(
        "pod-1",
        "app",
        vec![
            "first".to_string(),
            "second".to_string(),
            "third".to_string(),
        ],
    );

    // No selection -> copies all visible lines
    assert_eq!(
        state.copy_text(),
        "pod-1/app  first\npod-1/app  second\npod-1/app  third"
    );

    // Single click on line 2
    state.select_line(2, false);
    assert_eq!(state.selected_range, Some((2, 2)));
    assert_eq!(state.copy_text(), "pod-1/app  third");

    // Shift+click backward to line 0
    state.select_line(0, true);
    assert_eq!(state.selected_range, Some((0, 2)));
    assert_eq!(
        state.copy_text(),
        "pod-1/app  first\npod-1/app  second\npod-1/app  third"
    );

    // Drag selection from line 1 to line 2
    state.select_line(1, false);
    state.is_dragging_selection = true;
    state.extend_drag_selection(2);
    state.is_dragging_selection = false;
    assert_eq!(state.selected_range, Some((1, 2)));
    assert_eq!(state.copy_text(), "pod-1/app  second\npod-1/app  third");
}

#[test]
fn test_wrap_toggle_switches_between_wrap_and_no_wrap() {
    let mut state = LogViewerState::new(sample_target(), 1);
    assert!(state.wrap_lines);
    state.toggle_wrap();
    assert!(!state.wrap_lines);
    state.toggle_wrap();
    assert!(state.wrap_lines);
}

#[test]
fn test_export_rows_reflect_visible_filtered_logs() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.push_lines(
        "pod-1",
        "app",
        vec![
            "2026-11-25T12:00:00Z ok".to_string(),
            "2026-11-25T12:00:01Z fail".to_string(),
        ],
    );
    state.set_search_query("fail".to_string());
    let rows = state.build_export_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].message, "fail");
    assert_eq!(rows[0].timestamp.as_deref(), Some("2026-11-25T12:00:01Z"));
}

#[test]
fn test_contains_ignore_ascii_case_matches_without_case_sensitivity() {
    assert!(contains_ignore_ascii_case("ERROR connection refused", "error"));
    assert!(contains_ignore_ascii_case("error timeout", "ERROR"));
    assert!(contains_ignore_ascii_case("anything", ""));
    assert!(!contains_ignore_ascii_case("short", "longer needle"));
    assert!(!contains_ignore_ascii_case("INFO healthy", "error"));
    assert!(contains_ignore_ascii_case("🚀 Rocket ERROR", "error"));
}

#[test]
fn test_ring_buffer_evicts_oldest_entries_at_cap_and_updates_filtered_indices() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.set_search_query("match".to_string());

    let lines: Vec<String> = (0..(LOG_BUFFER_CAP + 50))
        .map(|i| {
            if i % 2 == 0 {
                format!("match line {i}")
            } else {
                format!("other line {i}")
            }
        })
        .collect();
    state.push_lines("pod-1", "app", lines);

    assert_eq!(state.entries.len(), LOG_BUFFER_CAP);
    assert_eq!(state.entries[0].message.as_ref(), "match line 50");
    assert_eq!(state.visible_len(), LOG_BUFFER_CAP / 2);

    let visible = state.visible_indices();
    assert_eq!(visible.len(), LOG_BUFFER_CAP / 2);
    assert_eq!(visible[0], 0);
    assert_eq!(
        state.visible_entry(0).map(|e| e.message.as_ref()),
        Some("match line 50")
    );
    assert_eq!(state.active_match_pos, Some(0));
}

#[test]
fn test_push_chunks_ingests_multi_pod_batch_and_respects_pause() {
    use crate::state::LogLineChunk;

    let mut state = LogViewerState::new(sample_target(), 1);
    state.push_chunks(vec![
        LogLineChunk {
            pod: "pod-a".to_string(),
            container: "app".to_string(),
            lines: vec!["a1".to_string(), "a2".to_string()],
        },
        LogLineChunk {
            pod: "pod-b".to_string(),
            container: "".to_string(),
            lines: vec!["b1".to_string()],
        },
    ]);
    assert_eq!(state.entries.len(), 3);
    assert_eq!(state.entries[0].source_label.as_ref(), "pod-a/app");
    assert_eq!(state.entries[2].source_label.as_ref(), "pod-b");

    state.toggle_pause();
    state.push_chunks(vec![LogLineChunk {
        pod: "pod-a".to_string(),
        container: "app".to_string(),
        lines: vec!["paused-1".to_string()],
    }]);
    assert_eq!(state.entries.len(), 3);
    assert_eq!(state.paused_buffer.len(), 1);

    state.toggle_pause();
    assert_eq!(state.entries.len(), 4);
    assert!(state.paused_buffer.is_empty());
    assert_eq!(state.entries[3].message.as_ref(), "paused-1");
}

#[test]
fn test_wrap_log_message_slices_splits_long_lines_on_utf8_boundaries() {
    assert_eq!(wrap_log_message_slices("", 10), vec![0..0]);
    assert_eq!(wrap_log_message_slices("hello", 10), vec![0..5]);

    let spaced = "alpha beta gamma delta";
    let slices = wrap_log_message_slices(spaced, 11);
    let parts: Vec<&str> = slices.iter().map(|r| &spaced[r.clone()]).collect();
    assert_eq!(parts, vec!["alpha beta", "gamma delta"]);

    let unbroken = "abcdefghijklmno";
    let slices = wrap_log_message_slices(unbroken, 6);
    let parts: Vec<&str> = slices.iter().map(|r| &unbroken[r.clone()]).collect();
    assert_eq!(parts, vec!["abcdef", "ghijkl", "mno"]);

    let utf8 = "🚀🔥🌟✨🎉🎈";
    let slices = wrap_log_message_slices(utf8, 2);
    assert_eq!(slices.len(), 3);
    for r in &slices {
        assert!(utf8.is_char_boundary(r.start));
        assert!(utf8.is_char_boundary(r.end));
        assert_eq!(utf8[r.clone()].chars().count(), 2);
    }
}

#[test]
fn test_visual_rows_map_wrapped_subrows_to_logical_visible_index_and_evict_cleanly() {
    let mut state = LogViewerState::new(sample_target(), 1);
    let long_msg = "word ".repeat(40); // 200 chars -> wraps into 2 rows at DEFAULT_LOG_WRAP_CHARS (120)
    state.push_lines("pod-1", "app", vec![long_msg, "short".to_string()]);

    assert!(state.wrap_lines);
    assert_eq!(state.visible_len(), 2);
    assert!(state.visual_row_count() >= 3);
    assert_eq!(state.visual_rows[0].visible_idx, 0);
    assert!(!state.visual_rows[0].is_continuation);
    assert_eq!(state.visual_rows[1].visible_idx, 0);
    assert!(state.visual_rows[1].is_continuation);
    assert_eq!(state.visual_row_for_visible_idx(0), Some(0));

    let second_row = state
        .visual_row_for_visible_idx(1)
        .expect("second visible line should have visual row");
    assert!(second_row >= 2);
    assert!(!state.visual_rows[second_row].is_continuation);

    state.toggle_wrap();
    assert!(!state.wrap_lines);
    assert_eq!(state.visual_row_count(), 2);
    assert_eq!(state.visual_row_for_visible_idx(1), Some(1));

    state.toggle_wrap();
    assert!(state.wrap_lines);
    assert!(state.visual_row_count() >= 3);
}
