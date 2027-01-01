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
fn test_pod_shorthand_extracts_last_hyphen_segment_and_falls_back() {
    assert_eq!(pod_shorthand("api-7d9f8c-x4k2p"), "x4k2p");
    assert_eq!(pod_shorthand("pod-1"), "1");
    assert_eq!(pod_shorthand("standalone"), "standalone");
    assert_eq!(pod_shorthand("api-"), "api-");
    assert_eq!(pod_shorthand(""), "");
}

#[test]
fn test_source_label_omits_container_when_unfiltered_and_includes_when_selected() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.push_lines(
        "api-7d9f8c-x4k2p",
        "app",
        vec!["2026-11-25T12:00:00Z started".to_string()],
    );

    let entry = &state.entries[0];
    assert_eq!(entry.display_source_label(false).as_ref(), "x4k2p");
    assert_eq!(entry.display_source_label(true).as_ref(), "x4k2p/app");

    assert_eq!(state.selected_container, None);
    assert_eq!(state.copy_text(), "2026-11-25T12:00:00Z  x4k2p  started");

    state.selected_container = Some("app".to_string());
    assert_eq!(
        state.copy_text(),
        "2026-11-25T12:00:00Z  x4k2p/app  started"
    );

    let rows = state.build_export_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].pod, "api-7d9f8c-x4k2p");
    assert_eq!(rows[0].container, "app");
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
    assert_eq!(entry.pod_shorthand, "7f9b");
    assert_eq!(entry.container, "app");
    assert_eq!(entry.message, "started server");
    assert_eq!(
        entry.format_line(),
        "2026-11-25T12:00:00Z  7f9b/app  started server"
    );
}

#[test]
fn test_pause_buffers_incoming_lines_and_resume_flushes() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.push_lines("pod-1", "app", vec!["line 1".to_string()]);
    assert_eq!(state.entries.len(), 1);

    state.toggle_pause();
    assert!(state.is_paused);
    state.push_lines(
        "pod-1",
        "app",
        vec!["line 2".to_string(), "line 3".to_string()],
    );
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

    // No selection -> copies all visible lines (unfiltered container omits /app)
    assert_eq!(state.copy_text(), "1  first\n1  second\n1  third");

    // Single click on line 2
    state.select_line(2, false);
    assert_eq!(state.selected_range, Some((2, 2)));
    assert_eq!(state.copy_text(), "1  third");

    // Shift+click backward to line 0
    state.select_line(0, true);
    assert_eq!(state.selected_range, Some((0, 2)));
    assert_eq!(state.copy_text(), "1  first\n1  second\n1  third");

    // Drag selection from line 1 to line 2
    state.select_line(1, false);
    state.is_dragging_selection = true;
    state.extend_drag_selection(2);
    state.is_dragging_selection = false;
    assert_eq!(state.selected_range, Some((1, 2)));
    assert_eq!(state.copy_text(), "1  second\n1  third");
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
    assert!(contains_ignore_ascii_case(
        "ERROR connection refused",
        "error"
    ));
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
    assert_eq!(state.entries[0].source_label.as_ref(), "a/app");
    assert_eq!(state.entries[0].pod_shorthand.as_ref(), "a");
    assert_eq!(state.entries[2].source_label.as_ref(), "b");
    assert_eq!(state.entries[2].pod_shorthand.as_ref(), "b");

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
    assert_eq!(state.visual_rows[0].visible_idx(state.base_visible_seq), 0);
    assert!(!state.visual_rows[0].is_continuation);
    assert_eq!(state.visual_rows[1].visible_idx(state.base_visible_seq), 0);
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

#[test]
fn test_select_all_handles_empty_unfiltered_and_filtered_logs() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.select_all();
    assert_eq!(state.selected_range, None);
    assert_eq!(state.selected_anchor, None);

    state.push_lines(
        "api-7d9f8c-x4k2p",
        "app",
        vec![
            "INFO startup".to_string(),
            "ERROR boom".to_string(),
            "ERROR retry".to_string(),
        ],
    );
    state.select_all();
    assert_eq!(state.selected_range, Some((0, 2)));
    assert_eq!(state.selected_anchor, Some(0));
    assert_eq!(
        state.copy_text(),
        "x4k2p  INFO startup\nx4k2p  ERROR boom\nx4k2p  ERROR retry"
    );

    state.set_search_query("ERROR".to_string());
    state.select_all();
    assert_eq!(state.selected_range, Some((0, 1)));
    assert_eq!(state.selected_anchor, Some(0));
    assert_eq!(state.copy_text(), "x4k2p  ERROR boom\nx4k2p  ERROR retry");
}

#[test]
fn test_resolve_logs_selection_shortcut_respects_search_focus() {
    assert_eq!(
        resolve_logs_selection_shortcut("a", true, false),
        Some(LogsKeyShortcut::SelectAll)
    );
    assert_eq!(
        resolve_logs_selection_shortcut("c", true, false),
        Some(LogsKeyShortcut::CopyLogs)
    );
    assert_eq!(
        resolve_logs_selection_shortcut("a", true, true),
        Some(LogsKeyShortcut::IgnoreForSearch)
    );
    assert_eq!(
        resolve_logs_selection_shortcut("c", true, true),
        Some(LogsKeyShortcut::CopySearchQuery)
    );
    assert_eq!(resolve_logs_selection_shortcut("a", false, false), None);
}

#[test]
fn test_format_logs_copy_label_and_empty_copy_payload() {
    assert_eq!(format_logs_copy_label(None, 0), "Copy");
    assert_eq!(format_logs_copy_label(None, 5), "Copy");
    assert_eq!(format_logs_copy_label(Some((1, 1)), 5), "Copy (1)");
    assert_eq!(format_logs_copy_label(Some((1, 3)), 5), "Copy (3)");
    assert_eq!(format_logs_copy_label(Some((2, 10)), 5), "Copy (3)");
    assert_eq!(format_logs_copy_label(Some((5, 6)), 5), "Copy");

    let state = LogViewerState::new(sample_target(), 1);
    assert_eq!(state.copy_text(), "");
}

#[test]
fn test_logs_status_banner_uses_orbit_ui_alert() {
    let src = include_str!("../logs.rs");
    assert!(src.contains("UiAlert::danger(\"logs-status-banner\""));
    assert!(src.contains("UiAlert::info(\"logs-status-banner\""));
    assert!(src.contains(".banner(true).size(UiAlertSize::Sm)"));
}

#[test]
fn visual_log_row_pre_caches_wrapped_text_slices() {
    let mut state = LogViewerState::new(sample_target(), 1);
    let long_msg = "alpha beta gamma delta ".repeat(10); // > 120 chars -> wraps
    let short_msg = "short message".to_string();
    state.push_lines("pod-1", "app", vec![long_msg.clone(), short_msg.clone()]);

    assert!(state.visual_rows.len() >= 3);
    for vrow in state.visual_rows.iter() {
        let entry_idx = (vrow.entry_seq - state.base_seq) as usize;
        let entry = &state.entries[entry_idx];
        assert_eq!(
            vrow.text.as_ref(),
            &entry.message[vrow.byte_range.clone()],
            "pre-cached VisualLogRow::text must match entry.message[byte_range]"
        );
    }
    let last_vrow = state.visual_rows.back().expect("last visual row");
    assert_eq!(last_vrow.text.as_ref(), short_msg);
}

#[test]
fn log_viewer_ring_buffer_eviction_preserves_visible_idx_and_binary_search_at_10k_lines() {
    let mut state = LogViewerState::new(sample_target(), 1);
    let long_prefix = "x".repeat(DEFAULT_LOG_WRAP_CHARS + 20);
    let total_lines = LOG_BUFFER_CAP + 2_000;
    let lines: Vec<String> = (0..total_lines)
        .map(|i| {
            if i % 4 == 0 {
                format!("{long_prefix} line-{i}")
            } else {
                format!("line-{i}")
            }
        })
        .collect();
    state.push_lines("pod-1", "app", lines);

    assert_eq!(state.entries.len(), LOG_BUFFER_CAP);
    assert_eq!(state.base_seq, 2_000);
    assert_eq!(state.base_visible_seq, 2_000);
    assert_eq!(state.visual_row_for_visible_idx(0), Some(0));

    let last_vrow_pos = state
        .visual_row_for_visible_idx(LOG_BUFFER_CAP - 1)
        .expect("last visible line should resolve via binary search");
    let last_vrow = &state.visual_rows[last_vrow_pos];
    assert_eq!(
        last_vrow.visible_idx(state.base_visible_seq),
        LOG_BUFFER_CAP - 1
    );
    let last_entry_idx = (last_vrow.entry_seq - state.base_seq) as usize;
    assert_eq!(
        state.entries[last_entry_idx].message.as_ref(),
        format!("line-{}", total_lines - 1)
    );

    // Spot-check first visible row maps to line-2000
    let first_vrow = &state.visual_rows[0];
    assert_eq!(first_vrow.visible_idx(state.base_visible_seq), 0);
    let first_entry_idx = (first_vrow.entry_seq - state.base_seq) as usize;
    assert!(state.entries[first_entry_idx].message.ends_with("line-2000"));
}

#[test]
fn has_multiple_containers_matches_available_containers() {
    let mut state = LogViewerState::new(sample_target(), 1);
    assert!(!state.has_multiple_containers());

    state.pods = vec![
        WorkloadPodTarget {
            name: "pod-a".to_string(),
            phase: "Running".to_string(),
            containers: vec!["app".to_string()],
            is_available: true,
            is_terminating: false,
        },
        WorkloadPodTarget {
            name: "pod-b".to_string(),
            phase: "Running".to_string(),
            containers: vec!["app".to_string()],
            is_available: true,
            is_terminating: false,
        },
    ];
    assert!(!state.has_multiple_containers());
    assert_eq!(state.available_containers().len(), 1);

    state.pods[1].containers.push("sidecar".to_string());
    assert!(state.has_multiple_containers());
    assert_eq!(state.available_containers().len(), 2);

    // Selecting pod-a restricts to 1 container
    state.selected_pod = Some("pod-a".to_string());
    assert!(!state.has_multiple_containers());
    assert_eq!(state.available_containers().len(), 1);

    // Selecting pod-b has 2 containers
    state.selected_pod = Some("pod-b".to_string());
    assert!(state.has_multiple_containers());
    assert_eq!(state.available_containers().len(), 2);
}

#[test]
fn test_logs_status_banner_shows_reconnect_state_helper() {
    assert_eq!(status_banner_content(true, None, false), None);
    assert_eq!(
        status_banner_content(false, None, false),
        Some(("Log stream ended.".to_string(), false))
    );
    assert_eq!(
        status_banner_content(true, Some("reconnecting in 2s..."), false),
        Some(("reconnecting in 2s...".to_string(), false))
    );
    assert_eq!(
        status_banner_content(false, Some("forbidden"), true),
        Some(("forbidden".to_string(), true))
    );

    let mut state = LogViewerState::new(sample_target(), 1);
    state.status_message = Some("forbidden".to_string());
    state.status_is_error = true;
    state.is_streaming = false;
    state.reset_for_restart(2);
    assert_eq!(state.stream_id, 2);
    assert_eq!(state.status_message, None);
    assert!(!state.status_is_error);
    assert!(state.is_streaming);
}

#[test]
fn test_since_preset_cycles_and_maps_seconds() {
    let p = LogSincePreset::All;
    assert_eq!(p.label(), "All");
    assert_eq!(p.since_seconds(), None);

    let p = p.next();
    assert_eq!(p, LogSincePreset::FiveMinutes);
    assert_eq!(p.label(), "5m");
    assert_eq!(p.since_seconds(), Some(300));

    let p = p.next();
    assert_eq!(p, LogSincePreset::FifteenMinutes);
    assert_eq!(p.label(), "15m");
    assert_eq!(p.since_seconds(), Some(900));

    let p = p.next();
    assert_eq!(p, LogSincePreset::OneHour);
    assert_eq!(p.label(), "1h");
    assert_eq!(p.since_seconds(), Some(3600));

    let p = p.next();
    assert_eq!(p, LogSincePreset::TwentyFourHours);
    assert_eq!(p.label(), "24h");
    assert_eq!(p.since_seconds(), Some(86400));

    assert_eq!(p.next(), LogSincePreset::All);
}

#[test]
fn test_severity_filter_error_warn_or_combination() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.push_lines(
        "pod-1",
        "app",
        vec![
            "INFO server started".to_string(),
            "WARN slow query".to_string(),
            "ERROR connection refused".to_string(),
            "{\"level\":\"err\",\"msg\":\"timeout\"}".to_string(),
            "WARNING disk usage high".to_string(),
            "INFO override applied".to_string(),
            "INFO request ok err_count=0 on_error=false warn_threshold=10".to_string(),
        ],
    );

    assert_eq!(state.visible_indices(), vec![0, 1, 2, 3, 4, 5, 6]);

    state.toggle_filter_error();
    assert_eq!(state.visible_indices(), vec![2, 3]);

    state.toggle_filter_warn();
    assert_eq!(state.visible_indices(), vec![1, 2, 3, 4]);

    state.toggle_filter_error();
    assert_eq!(state.visible_indices(), vec![1, 4]);

    state.toggle_filter_warn();
    assert_eq!(state.visible_indices(), vec![0, 1, 2, 3, 4, 5, 6]);
}

#[test]
fn test_regex_filter_matches_and_invalid_pattern_sets_error() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.push_lines(
        "pod-1",
        "app",
        vec![
            "INFO starting".to_string(),
            "ERROR connection refused".to_string(),
            "INFO healthy".to_string(),
            "WARN Request Timeout".to_string(),
        ],
    );

    state.toggle_regex();
    assert!(state.regex_enabled);
    state.set_search_query("timeout|refused".to_string());
    assert_eq!(state.regex_error, None);
    assert_eq!(state.visible_indices(), vec![1, 3]);

    state.set_search_query("[unclosed".to_string());
    assert_eq!(state.regex_error.as_deref(), Some("Invalid regex"));
    assert_eq!(state.visible_len(), 0);
    assert!(state.visible_indices().is_empty());

    state.toggle_regex();
    assert!(!state.regex_enabled);
    assert_eq!(state.regex_error, None);
    assert_eq!(state.visible_len(), 0); // literal "[unclosed" matches nothing
}

#[test]
fn test_severity_and_regex_combine_with_and() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.push_lines(
        "pod-1",
        "app",
        vec![
            "INFO timeout ignored".to_string(),
            "WARN timeout retrying".to_string(),
            "ERROR timeout fatal".to_string(),
            "ERROR connection closed".to_string(),
        ],
    );

    state.toggle_regex();
    state.set_search_query("timeout|refused".to_string());
    state.toggle_filter_error();
    assert_eq!(state.visible_indices(), vec![2]);
}

#[test]
fn test_toggle_previous_sets_and_clears_snapshot_status_on_restart() {
    let mut state = LogViewerState::new(sample_target(), 1);
    assert!(!state.previous_container);

    state.toggle_previous();
    assert!(state.previous_container);
    state.reset_for_restart(2);
    assert_eq!(
        state.status_message.as_deref(),
        Some("Showing previous terminated container logs (snapshot).")
    );
    assert!(!state.status_is_error);

    state.toggle_previous();
    assert!(!state.previous_container);
    state.reset_for_restart(3);
    assert_eq!(state.status_message, None);
    assert!(!state.status_is_error);
}

#[test]
fn test_direct_selection_setters_update_pod_container_tail_and_since() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.pods = vec![
        WorkloadPodTarget {
            name: "pod-a".to_string(),
            phase: "Running".to_string(),
            containers: vec!["app".to_string()],
            is_available: true,
            is_terminating: false,
        },
        WorkloadPodTarget {
            name: "pod-b".to_string(),
            phase: "Running".to_string(),
            containers: vec!["app".to_string(), "sidecar".to_string()],
            is_available: true,
            is_terminating: false,
        },
    ];

    state.set_selected_pod(Some("pod-b".to_string()));
    state.set_selected_container(Some("sidecar".to_string()));
    assert_eq!(state.selected_pod.as_deref(), Some("pod-b"));
    assert_eq!(state.selected_container.as_deref(), Some("sidecar"));

    // Switching to pod-a clears container that doesn't exist on pod-a.
    state.set_selected_pod(Some("pod-a".to_string()));
    assert_eq!(state.selected_pod.as_deref(), Some("pod-a"));
    assert_eq!(state.selected_container, None);

    state.set_tail_lines(500);
    assert_eq!(state.tail_lines, 500);

    state.set_since_preset(LogSincePreset::OneHour);
    assert_eq!(state.since_preset, LogSincePreset::OneHour);
    assert_eq!(LOG_SINCE_PRESET_OPTIONS.len(), 5);
}

struct LogsHarness {
    state: LogViewerState,
    search_input: Entity<InputState>,
    theme: OrbitTheme,
}

impl gpui::Render for LogsHarness {
    fn render(
        &mut self,
        _window: &mut Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl IntoElement {
        let callbacks = LogViewerCallbacks {
            on_select_pod: Rc::new(|_, _, _| {}),
            on_select_container: Rc::new(|_, _, _| {}),
            on_toggle_include_unavailable: Rc::new(|_, _| {}),
            on_toggle_previous: Rc::new(|_, _| {}),
            on_select_since_preset: Rc::new(|_, _, _| {}),
            on_toggle_filter_error: Rc::new(|_, _| {}),
            on_toggle_filter_warn: Rc::new(|_, _| {}),
            on_toggle_regex: Rc::new(|_, _| {}),
            on_select_tail_lines: Rc::new(|_, _, _| {}),
            on_focus_search: Rc::new(|_, _| {}),
            on_clear_search: Rc::new(|_, _| {}),
            on_prev_match: Rc::new(|_, _| {}),
            on_next_match: Rc::new(|_, _| {}),
            on_toggle_pause: Rc::new(|_, _| {}),
            on_toggle_follow: Rc::new(|_, _| {}),
            on_toggle_wrap: Rc::new(|_, _| {}),
            copy_value_fn: Rc::new(|_, _| SharedString::default()),
            on_copied: Rc::new(|_, _, _| {}),
            on_export: Rc::new(|_, _, _| {}),
            on_line_mouse_down: Rc::new(|_, _, _, _| {}),
            on_line_mouse_move: Rc::new(|_, _, _| {}),
            on_scroll_wheel_up: Rc::new(|_, _| {}),
            on_reconnect: Rc::new(|_, _| {}),
        };
        render_logs_view(&mut self.state, &self.theme, &self.search_input, callbacks)
    }
}

fn init_test_theme(cx: &mut App) -> OrbitTheme {
    orbit_ui::init(cx);
    let theme = OrbitTheme::resolve(
        crate::theme::ThemeMode::Dark,
        crate::theme::UiStyle::Flat,
        crate::theme::AccentColor::Blue,
        crate::theme::SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );
    crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
    theme
}

#[gpui::test]
fn test_logs_view_renders_toolbar_and_dropdown_pickers(cx: &mut gpui::TestAppContext) {
    use crate::test_harness::TestWindowExt as _;

    let opened = cx.update(|cx| {
        let theme = init_test_theme(cx);
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |window, cx| {
            let mut state = LogViewerState::new(sample_target(), 1);
            state.pods = vec![
                WorkloadPodTarget {
                    name: "pod-a".to_string(),
                    phase: "Running".to_string(),
                    containers: vec!["app".to_string()],
                    is_available: true,
                    is_terminating: false,
                },
                WorkloadPodTarget {
                    name: "pod-b".to_string(),
                    phase: "Running".to_string(),
                    containers: vec!["app".to_string(), "sidecar".to_string()],
                    is_available: true,
                    is_terminating: false,
                },
            ];
            let search_input = cx.new(|cx| InputState::new(window, cx));
            cx.new(|_| LogsHarness {
                state,
                search_input,
                theme,
            })
        })
    });
    let Ok((window, _view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
        });
    });
}

#[test]
fn test_longest_unwrapped_row_idx_tracks_appends_filters_and_evictions() {
    let mut state = LogViewerState::new(sample_target(), 1);
    assert_eq!(state.longest_unwrapped_row_idx(), None);

    state.push_lines(
        "pod-1",
        "app",
        vec![
            "short".to_string(),
            "a very long line that definitely wins the width check".to_string(),
            "medium length line here".to_string(),
        ],
    );
    assert_eq!(state.longest_unwrapped_row_idx(), Some(1));

    // Filter out the longest line -> remaining visible are [0: "short", 1: "medium length line here"]
    state.set_search_query("length".to_string());
    assert_eq!(state.longest_unwrapped_row_idx(), Some(0));

    // Clear filter -> restores original longest index
    state.set_search_query(String::new());
    assert_eq!(state.longest_unwrapped_row_idx(), Some(1));

    // Evicting past LOG_BUFFER_CAP when widest row survives shifts its index
    let mut filler = vec!["tiny".to_string(); LOG_BUFFER_CAP - 10];
    filler.push("x".repeat(200)); // placed at index 3 + LOG_BUFFER_CAP - 10
    state.push_lines("pod-1", "app", filler);
    let expected_idx = 3 + (LOG_BUFFER_CAP - 10);
    assert_eq!(state.longest_unwrapped_row_idx(), Some(expected_idx));

    state.push_lines("pod-1", "app", vec!["small".to_string(); 10]);
    assert_eq!(state.entries.len(), LOG_BUFFER_CAP);
    assert_eq!(state.longest_unwrapped_row_idx(), Some(expected_idx - 4));

    // Evicting past the widest row forces clean recompute within visible_len()
    state.push_lines("pod-1", "app", vec!["z".to_string(); LOG_BUFFER_CAP - 1]);
    let idx = state
        .longest_unwrapped_row_idx()
        .expect("non-empty buffer has widest row");
    assert_eq!(idx, 0);
    assert_eq!(
        state
            .visible_entry(idx)
            .expect("surviving entry")
            .message
            .as_ref(),
        "small"
    );

    // Restart clears widest row
    state.reset_for_restart(2);
    assert_eq!(state.longest_unwrapped_row_idx(), None);
}

#[test]
fn test_toggle_wrap_and_restart_reset_horizontal_scroll_preserving_vertical() {
    let mut state = LogViewerState::new(sample_target(), 1);
    state.toggle_wrap(); // switch to No Wrap
    assert!(!state.wrap_lines);

    state
        .scroll_handle
        .0
        .borrow()
        .base_handle
        .set_offset(gpui::point(gpui::px(-180.0), gpui::px(-40.0)));
    assert_eq!(
        state.scroll_handle.0.borrow().base_handle.offset().x,
        gpui::px(-180.0)
    );

    // Switching back to Wrap resets x to 0 while preserving y
    state.toggle_wrap();
    assert!(state.wrap_lines);
    let offset = state.scroll_handle.0.borrow().base_handle.offset();
    assert_eq!(offset.x, gpui::px(0.0));
    assert_eq!(offset.y, gpui::px(-40.0));

    // Restart also resets horizontal scroll
    state
        .scroll_handle
        .0
        .borrow()
        .base_handle
        .set_offset(gpui::point(gpui::px(-120.0), gpui::px(-20.0)));
    state.reset_for_restart(2);
    assert_eq!(
        state.scroll_handle.0.borrow().base_handle.offset().x,
        gpui::px(0.0)
    );
}

#[gpui::test]
fn test_no_wrap_mode_enables_horizontal_scroll_for_overflowing_lines(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_harness::TestWindowExt as _;

    let opened = cx.update(|cx| {
        let theme = init_test_theme(cx);
        let opts = gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                gpui::point(px(0.0), px(0.0)),
                gpui::size(px(400.0), px(300.0)),
            ))),
            ..Default::default()
        };
        crate::test_harness::open_test_window(opts, cx, |window, cx| {
            let mut state = LogViewerState::new(sample_target(), 1);
            state.toggle_wrap(); // No Wrap
            state.push_lines("pod-1", "app", vec!["short".to_string(), "x".repeat(300)]);
            let search_input = cx.new(|cx| InputState::new(window, cx));
            cx.new(|_| LogsHarness {
                state,
                search_input,
                theme,
            })
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
        });
        let max_x = view
            .read(cx)
            .state
            .scroll_handle
            .0
            .borrow()
            .base_handle
            .max_offset()
            .x;
        assert!(
            max_x > px(0.0),
            "expected horizontal overflow in No Wrap mode, got max_offset.x={max_x:?}"
        );

        view.update(cx, |harness, cx| {
            harness.state.toggle_wrap();
            cx.notify();
        });
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
        });
        let base_handle = &view.read(cx).state.scroll_handle.0.borrow().base_handle;
        assert_eq!(base_handle.max_offset().x, px(0.0));
        assert_eq!(base_handle.offset().x, px(0.0));
    });
}
