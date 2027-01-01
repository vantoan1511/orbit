use std::collections::VecDeque;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, Entity, FontWeight, InteractiveElement, IntoElement,
    ListHorizontalSizingBehavior, MouseButton, MouseDownEvent, SharedString, Styled,
    UniformListScrollHandle, Window, div, point, prelude::*, px, uniform_list,
};
use lucide_icons::Icon;
use orbit_core::kubernetes::logs::{LogExportRow, WorkloadPodTarget, parse_k8s_log_line};
use orbit_ui::{
    Alert as UiAlert, AlertSize as UiAlertSize, Button as UiButton, ButtonSize as UiButtonSize,
    ButtonVariant as UiButtonVariant, CopyButton, DropdownMenu, InputState, MenuItem, Scrollbar,
};

use crate::components::CopiedCallback;
use crate::components::text_input::{TextInputProps, render_text_input};

use crate::icons::render_icon;
use crate::navigation::LogsTabTarget;
use crate::state::LogLineChunk;
use crate::theme::{OrbitTheme, apply_text_step};

pub const LOG_LINE_LIMIT_OPTIONS: [i64; 5] = [50, 100, 200, 500, 1000];
pub const LOG_SINCE_PRESET_OPTIONS: [LogSincePreset; 5] = [
    LogSincePreset::All,
    LogSincePreset::FiveMinutes,
    LogSincePreset::FifteenMinutes,
    LogSincePreset::OneHour,
    LogSincePreset::TwentyFourHours,
];
pub const DEFAULT_LOG_TAIL_LINES: i64 = 50;
pub const LOG_BUFFER_CAP: usize = 10_000;
pub const LOG_LINE_HEIGHT: f32 = 20.0;
pub const DEFAULT_LOG_WRAP_CHARS: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualLogRow {
    pub entry_seq: u64,
    pub visible_seq: u64,
    pub byte_range: std::ops::Range<usize>,
    pub text: SharedString,
    pub is_continuation: bool,
}

impl VisualLogRow {
    pub fn visible_idx(&self, base_visible_seq: u64) -> usize {
        self.visible_seq.saturating_sub(base_visible_seq) as usize
    }
}

pub fn wrap_log_message_slices(message: &str, max_chars: usize) -> Vec<std::ops::Range<usize>> {
    let mut slices = Vec::new();
    let mut start_byte = 0usize;
    let mut char_count = 0usize;
    let mut last_space_byte: Option<usize> = None;
    let mut last_space_next_byte = 0usize;

    if !message.is_empty() && max_chars > 0 {
        for (byte_idx, ch) in message.char_indices() {
            if char_count == max_chars {
                if let Some(space_idx) = last_space_byte
                    && space_idx > start_byte
                {
                    slices.push(start_byte..space_idx);
                    start_byte = last_space_next_byte;
                    char_count = message[start_byte..byte_idx].chars().count();
                    last_space_byte = None;
                } else {
                    slices.push(start_byte..byte_idx);
                    start_byte = byte_idx;
                    char_count = 0;
                    last_space_byte = None;
                }
            }
            if ch.is_whitespace() {
                last_space_byte = Some(byte_idx);
                last_space_next_byte = byte_idx + ch.len_utf8();
            }
            char_count += 1;
        }
    }

    if start_byte < message.len() || slices.is_empty() {
        slices.push(start_byte..message.len());
    }
    slices
}

pub fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogsKeyShortcut {
    SelectAll,
    CopyLogs,
    CopySearchQuery,
    IgnoreForSearch,
}

pub fn resolve_logs_selection_shortcut(
    key: &str,
    has_ctrl_or_cmd: bool,
    search_focused: bool,
) -> Option<LogsKeyShortcut> {
    if !has_ctrl_or_cmd {
        return None;
    }
    match (key, search_focused) {
        ("a", false) => Some(LogsKeyShortcut::SelectAll),
        ("c", false) => Some(LogsKeyShortcut::CopyLogs),
        ("a", true) => Some(LogsKeyShortcut::IgnoreForSearch),
        ("c", true) => Some(LogsKeyShortcut::CopySearchQuery),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogExportFormat {
    Json,
    Csv,
}

/// Extracts the last `-`-delimited segment of a pod name (e.g. `api-7d9f8c-x4k2p` -> `x4k2p`).
/// Falls back to the full pod name when there is no `-` or the trailing segment is empty.
pub fn pod_shorthand(pod: &str) -> &str {
    pod.rsplit('-')
        .next()
        .filter(|segment| !segment.is_empty())
        .unwrap_or(pod)
}

fn build_source_label(pod_shorthand: &SharedString, container: &str) -> SharedString {
    if container.is_empty() {
        pod_shorthand.clone()
    } else {
        SharedString::from(format!("{pod_shorthand}/{container}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub timestamp: Option<SharedString>,
    pub pod: SharedString,
    pub pod_shorthand: SharedString,
    pub container: SharedString,
    /// Pre-formatted `"{pod_shorthand}/{container}"` (or `pod_shorthand` when container is empty).
    pub source_label: SharedString,
    pub message: SharedString,
}

impl LogEntry {
    pub fn from_raw(pod: &str, container: &str, raw: String) -> Self {
        let pod_shared = SharedString::from(pod.to_string());
        let shorthand_shared = SharedString::from(pod_shorthand(pod).to_string());
        let container_shared = SharedString::from(container.to_string());
        let source_label = build_source_label(&shorthand_shared, container);
        Self::from_parts(
            pod_shared,
            shorthand_shared,
            container_shared,
            source_label,
            raw,
        )
    }

    fn from_parts(
        pod: SharedString,
        pod_shorthand: SharedString,
        container: SharedString,
        source_label: SharedString,
        raw: String,
    ) -> Self {
        let (ts, msg) = parse_k8s_log_line(&raw);
        Self {
            timestamp: ts.map(|s| SharedString::from(s.to_string())),
            pod,
            pod_shorthand,
            container,
            source_label,
            message: SharedString::from(msg.to_string()),
        }
    }

    pub fn display_source_label(&self, show_container: bool) -> &SharedString {
        if show_container {
            &self.source_label
        } else {
            &self.pod_shorthand
        }
    }

    pub fn format_line_with_container(&self, show_container: bool) -> String {
        let source = self.display_source_label(show_container);
        match &self.timestamp {
            Some(ts) => format!("{ts}  {source}  {}", self.message),
            None => format!("{source}  {}", self.message),
        }
    }

    pub fn format_line(&self) -> String {
        self.format_line_with_container(true)
    }

    pub fn to_export_row(&self) -> LogExportRow {
        LogExportRow {
            timestamp: self.timestamp.as_ref().map(ToString::to_string),
            pod: self.pod.to_string(),
            container: self.container.to_string(),
            message: self.message.to_string(),
        }
    }
}

/// Monospace display character estimate for a single unwrapped log row
/// (timestamp + source label + message).
pub fn log_entry_display_chars(entry: &LogEntry, show_container: bool) -> usize {
    let ts_chars = entry.timestamp.as_ref().map_or(0, |ts| ts.chars().count());
    let source_chars = entry.display_source_label(show_container).chars().count();
    let msg_chars = entry.message.chars().count();
    ts_chars + source_chars + msg_chars
}

fn push_wrapped_visual_rows(
    visual_rows: &mut VecDeque<VisualLogRow>,
    entry_seq: u64,
    visible_seq: u64,
    message: &SharedString,
) {
    for (sub_idx, byte_range) in wrap_log_message_slices(message, DEFAULT_LOG_WRAP_CHARS)
        .into_iter()
        .enumerate()
    {
        let text = if byte_range == (0..message.len()) {
            message.clone()
        } else {
            SharedString::from(message.get(byte_range.clone()).unwrap_or("").to_string())
        };
        visual_rows.push_back(VisualLogRow {
            entry_seq,
            visible_seq,
            byte_range,
            text,
            is_continuation: sub_idx > 0,
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogSincePreset {
    #[default]
    All,
    FiveMinutes,
    FifteenMinutes,
    OneHour,
    TwentyFourHours,
}

impl LogSincePreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::FiveMinutes => "5m",
            Self::FifteenMinutes => "15m",
            Self::OneHour => "1h",
            Self::TwentyFourHours => "24h",
        }
    }

    pub fn since_seconds(self) -> Option<i64> {
        match self {
            Self::All => None,
            Self::FiveMinutes => Some(300),
            Self::FifteenMinutes => Some(900),
            Self::OneHour => Some(3600),
            Self::TwentyFourHours => Some(86400),
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::FiveMinutes,
            Self::FiveMinutes => Self::FifteenMinutes,
            Self::FifteenMinutes => Self::OneHour,
            Self::OneHour => Self::TwentyFourHours,
            Self::TwentyFourHours => Self::All,
        }
    }
}

fn contains_word_ignore_ascii_case(haystack: &str, word: &str) -> bool {
    let h = haystack.as_bytes();
    let w = word.as_bytes();
    if w.is_empty() || w.len() > h.len() {
        return false;
    }
    for start in 0..=(h.len() - w.len()) {
        if !h[start..start + w.len()].eq_ignore_ascii_case(w) {
            continue;
        }
        let before_ok = start == 0 || !(h[start - 1].is_ascii_alphanumeric() || h[start - 1] == b'_');
        let after_idx = start + w.len();
        let after_ok = after_idx == h.len() || !(h[after_idx].is_ascii_alphanumeric() || h[after_idx] == b'_');
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

fn entry_matches_severity(entry: &LogEntry, filter_error: bool, filter_warn: bool) -> bool {
    if !filter_error && !filter_warn {
        return true;
    }
    let msg = entry.message.as_ref();
    let matches_err = filter_error
        && (contains_word_ignore_ascii_case(msg, "error")
            || contains_word_ignore_ascii_case(msg, "err"));
    let matches_warn = filter_warn
        && (contains_word_ignore_ascii_case(msg, "warn")
            || contains_word_ignore_ascii_case(msg, "warning"));
    matches_err || matches_warn
}

fn entry_matches_query(entry: &LogEntry, query: &str) -> bool {
    contains_ignore_ascii_case(&entry.message, query)
        || contains_ignore_ascii_case(&entry.pod, query)
        || contains_ignore_ascii_case(&entry.container, query)
        || entry
            .timestamp
            .as_deref()
            .is_some_and(|ts| contains_ignore_ascii_case(ts, query))
}

fn entry_matches_regex(entry: &LogEntry, re: &regex::Regex) -> bool {
    re.is_match(&entry.message)
        || re.is_match(&entry.pod)
        || re.is_match(&entry.container)
        || entry
            .timestamp
            .as_deref()
            .is_some_and(|ts| re.is_match(ts))
}

fn entry_matches_filters(
    entry: &LogEntry,
    query: &str,
    regex_enabled: bool,
    compiled_regex: Option<&regex::Regex>,
    filter_error: bool,
    filter_warn: bool,
) -> bool {
    if !entry_matches_severity(entry, filter_error, filter_warn) {
        return false;
    }
    if query.is_empty() {
        return true;
    }
    if regex_enabled {
        compiled_regex.is_some_and(|re| entry_matches_regex(entry, re))
    } else {
        entry_matches_query(entry, query)
    }
}

#[derive(Debug, Clone)]
pub struct LogViewerState {
    pub target: LogsTabTarget,
    pub stream_id: u64,
    pub is_streaming: bool,
    pub is_paused: bool,
    pub is_following: bool,
    pub wrap_lines: bool,
    pub include_unavailable_pods: bool,
    pub previous_container: bool,
    pub since_preset: LogSincePreset,
    pub filter_error: bool,
    pub filter_warn: bool,
    pub regex_enabled: bool,
    compiled_regex: Option<regex::Regex>,
    pub regex_error: Option<String>,
    pub tail_lines: i64,
    pub pods: Vec<WorkloadPodTarget>,
    pub selected_pod: Option<String>,
    pub selected_container: Option<String>,
    pub excluded_unavailable_count: usize,
    pub entries: Rc<VecDeque<LogEntry>>,
    pub paused_buffer: VecDeque<LogEntry>,
    pub base_seq: u64,
    pub next_seq: u64,
    pub base_visible_seq: u64,
    pub next_visible_seq: u64,
    pub filtered_seqs: Rc<VecDeque<u64>>,
    pub visual_rows: Rc<VecDeque<VisualLogRow>>,
    longest_unwrapped_visible_idx: Option<usize>,
    longest_unwrapped_chars: usize,
    pub status_message: Option<String>,
    pub status_is_error: bool,
    pub search_query: String,
    pub search_focused: bool,
    pub active_match_pos: Option<usize>,
    pub selected_anchor: Option<usize>,
    pub selected_range: Option<(usize, usize)>,
    pub is_dragging_selection: bool,
    pub scroll_handle: UniformListScrollHandle,
    pub pending_scroll_to_bottom: bool,
    pub pending_scroll_to_match: bool,
}

impl LogViewerState {
    pub fn new(target: LogsTabTarget, stream_id: u64) -> Self {
        Self {
            target,
            stream_id,
            is_streaming: true,
            is_paused: false,
            is_following: true,
            wrap_lines: true,
            include_unavailable_pods: false,
            previous_container: false,
            since_preset: LogSincePreset::default(),
            filter_error: false,
            filter_warn: false,
            regex_enabled: false,
            compiled_regex: None,
            regex_error: None,
            tail_lines: DEFAULT_LOG_TAIL_LINES,
            pods: Vec::new(),
            selected_pod: None,
            selected_container: None,
            excluded_unavailable_count: 0,
            entries: Rc::new(VecDeque::new()),
            paused_buffer: VecDeque::new(),
            base_seq: 0,
            next_seq: 0,
            base_visible_seq: 0,
            next_visible_seq: 0,
            filtered_seqs: Rc::new(VecDeque::new()),
            visual_rows: Rc::new(VecDeque::new()),
            longest_unwrapped_visible_idx: None,
            longest_unwrapped_chars: 0,
            status_message: None,
            status_is_error: false,
            search_query: String::new(),
            search_focused: false,
            active_match_pos: None,
            selected_anchor: None,
            selected_range: None,
            is_dragging_selection: false,
            scroll_handle: UniformListScrollHandle::new(),
            pending_scroll_to_bottom: false,
            pending_scroll_to_match: false,
        }
    }

    pub fn reset_for_restart(&mut self, new_stream_id: u64) {
        self.stream_id = new_stream_id;
        self.is_streaming = true;
        Rc::make_mut(&mut self.entries).clear();
        self.paused_buffer.clear();
        self.base_seq = 0;
        self.next_seq = 0;
        self.base_visible_seq = 0;
        self.next_visible_seq = 0;
        Rc::make_mut(&mut self.filtered_seqs).clear();
        Rc::make_mut(&mut self.visual_rows).clear();
        self.longest_unwrapped_visible_idx = None;
        self.longest_unwrapped_chars = 0;
        self.reset_horizontal_scroll();
        if self.previous_container {
            self.status_message =
                Some("Showing previous terminated container logs (snapshot).".to_string());
        } else {
            self.status_message = None;
        }
        self.status_is_error = false;
        self.active_match_pos = None;
        self.clear_selection();
        self.pending_scroll_to_bottom = self.is_following && !self.is_paused;
    }

    pub fn push_lines(&mut self, pod: &str, container: &str, lines: Vec<String>) {
        if lines.is_empty() {
            return;
        }
        self.push_chunks(vec![LogLineChunk {
            pod: pod.to_string(),
            container: container.to_string(),
            lines,
        }]);
    }

    pub fn push_chunks(&mut self, chunks: Vec<LogLineChunk>) {
        if chunks.is_empty() {
            return;
        }
        let total_lines: usize = chunks.iter().map(|c| c.lines.len()).sum();
        if total_lines == 0 {
            return;
        }
        let mut converted = Vec::with_capacity(total_lines);
        for chunk in chunks {
            let shorthand_shared = SharedString::from(pod_shorthand(&chunk.pod).to_string());
            let pod_shared = SharedString::from(chunk.pod);
            let container_shared = SharedString::from(chunk.container);
            let source_label = build_source_label(&shorthand_shared, &container_shared);
            for raw in chunk.lines {
                converted.push(LogEntry::from_parts(
                    pod_shared.clone(),
                    shorthand_shared.clone(),
                    container_shared.clone(),
                    source_label.clone(),
                    raw,
                ));
            }
        }
        self.ingest_entries(converted);
    }

    fn ingest_entries(&mut self, converted: Vec<LogEntry>) {
        if self.is_paused {
            self.paused_buffer.extend(converted);
            while self.paused_buffer.len() > LOG_BUFFER_CAP {
                self.paused_buffer.pop_front();
            }
            return;
        }

        self.append_entries_capped(converted);
        if self.is_following {
            self.pending_scroll_to_bottom = true;
        }
    }

    pub fn has_active_filter(&self) -> bool {
        !self.search_query.trim().is_empty() || self.filter_error || self.filter_warn
    }

    fn append_entries_capped(&mut self, items: Vec<LogEntry>) {
        let query = self.search_query.trim();
        let has_filter = self.has_active_filter();
        let regex_enabled = self.regex_enabled;
        let compiled_regex = self.compiled_regex.as_ref();
        let filter_error = self.filter_error;
        let filter_warn = self.filter_warn;
        let wrap_lines = self.wrap_lines;
        let show_container = self.selected_container.is_some();
        let mut longest_idx = self.longest_unwrapped_visible_idx;
        let mut longest_chars = self.longest_unwrapped_chars;
        let entries = Rc::make_mut(&mut self.entries);
        let filtered = Rc::make_mut(&mut self.filtered_seqs);
        let visual_rows = Rc::make_mut(&mut self.visual_rows);

        for entry in items {
            let seq = self.next_seq;
            self.next_seq += 1;
            let is_visible = if has_filter {
                if entry_matches_filters(
                    &entry,
                    query,
                    regex_enabled,
                    compiled_regex,
                    filter_error,
                    filter_warn,
                ) {
                    filtered.push_back(seq);
                    true
                } else {
                    false
                }
            } else {
                true
            };

            if is_visible {
                let visible_seq = self.next_visible_seq;
                self.next_visible_seq += 1;
                let visible_idx = visible_seq.saturating_sub(self.base_visible_seq) as usize;
                let row_chars = log_entry_display_chars(&entry, show_container);
                if longest_idx.is_none() || row_chars > longest_chars {
                    longest_idx = Some(visible_idx);
                    longest_chars = row_chars;
                }
                if wrap_lines {
                    push_wrapped_visual_rows(visual_rows, seq, visible_seq, &entry.message);
                }
            }

            entries.push_back(entry);
        }

        self.longest_unwrapped_visible_idx = longest_idx;
        self.longest_unwrapped_chars = longest_chars;

        if entries.len() > LOG_BUFFER_CAP {
            let overflow = entries.len() - LOG_BUFFER_CAP;
            for _ in 0..overflow {
                entries.pop_front();
            }
            self.base_seq += overflow as u64;
            let mut evicted_visible = 0usize;
            if has_filter {
                while filtered.front().is_some_and(|&seq| seq < self.base_seq) {
                    filtered.pop_front();
                    evicted_visible += 1;
                }
            } else {
                evicted_visible = overflow;
            }
            self.base_visible_seq += evicted_visible as u64;
            if wrap_lines {
                while visual_rows
                    .front()
                    .is_some_and(|row| row.entry_seq < self.base_seq)
                {
                    visual_rows.pop_front();
                }
            }
            if let Some(idx) = self.longest_unwrapped_visible_idx {
                if idx >= evicted_visible {
                    self.longest_unwrapped_visible_idx = Some(idx - evicted_visible);
                } else {
                    self.recompute_longest_unwrapped_row();
                }
            }
            self.clear_selection();
        }
        self.reconcile_match_pos();
    }

    pub fn toggle_pause(&mut self) {
        self.is_paused = !self.is_paused;
        if !self.is_paused && !self.paused_buffer.is_empty() {
            let buffered: Vec<LogEntry> = std::mem::take(&mut self.paused_buffer)
                .into_iter()
                .collect();
            self.append_entries_capped(buffered);
            if self.is_following {
                self.pending_scroll_to_bottom = true;
            }
        }
    }

    pub fn toggle_follow(&mut self) {
        self.is_following = !self.is_following;
        if self.is_following && !self.is_paused {
            self.pending_scroll_to_bottom = true;
        }
    }

    pub fn longest_unwrapped_row_idx(&self) -> Option<usize> {
        self.longest_unwrapped_visible_idx
    }

    pub fn reset_horizontal_scroll(&self) {
        let base_handle = &self.scroll_handle.0.borrow().base_handle;
        let offset = base_handle.offset();
        if offset.x != px(0.0) {
            base_handle.set_offset(point(px(0.0), offset.y));
        }
    }

    fn recompute_longest_unwrapped_row(&mut self) {
        let show_container = self.selected_container.is_some();
        let mut best: Option<(usize, usize)> = None;
        let len = self.visible_len();
        for visible_idx in 0..len {
            if let Some(entry) = self.visible_entry(visible_idx) {
                let chars = log_entry_display_chars(entry, show_container);
                if best.is_none_or(|(_, best_chars)| chars > best_chars) {
                    best = Some((visible_idx, chars));
                }
            }
        }
        match best {
            Some((idx, chars)) => {
                self.longest_unwrapped_visible_idx = Some(idx);
                self.longest_unwrapped_chars = chars;
            }
            None => {
                self.longest_unwrapped_visible_idx = None;
                self.longest_unwrapped_chars = 0;
            }
        }
    }

    pub fn toggle_wrap(&mut self) {
        self.wrap_lines = !self.wrap_lines;
        if self.wrap_lines {
            self.reset_horizontal_scroll();
        }
        self.rebuild_visual_rows();
    }

    pub fn toggle_previous(&mut self) {
        self.previous_container = !self.previous_container;
    }

    pub fn set_since_preset(&mut self, preset: LogSincePreset) {
        self.since_preset = preset;
    }

    pub fn toggle_filter_error(&mut self) {
        self.filter_error = !self.filter_error;
        self.apply_filter_change();
    }

    pub fn toggle_filter_warn(&mut self) {
        self.filter_warn = !self.filter_warn;
        self.apply_filter_change();
    }

    pub fn toggle_regex(&mut self) {
        self.regex_enabled = !self.regex_enabled;
        self.recompile_regex();
        self.apply_filter_change();
    }

    pub fn set_search_query(&mut self, query: String) {
        self.search_query = query;
        self.recompile_regex();
        self.apply_filter_change();
    }

    fn recompile_regex(&mut self) {
        let query = self.search_query.trim();
        if !self.regex_enabled || query.is_empty() {
            self.compiled_regex = None;
            self.regex_error = None;
            return;
        }
        match regex::RegexBuilder::new(query)
            .case_insensitive(true)
            .build()
        {
            Ok(re) => {
                self.compiled_regex = Some(re);
                self.regex_error = None;
            }
            Err(_) => {
                self.compiled_regex = None;
                self.regex_error = Some("Invalid regex".to_string());
            }
        }
    }

    fn apply_filter_change(&mut self) {
        self.clear_selection();
        self.rebuild_filtered_seqs();
        self.rebuild_visual_rows();
        self.recompute_longest_unwrapped_row();
        let visible_len = self.visible_len();
        if !self.has_active_filter() || visible_len == 0 {
            self.active_match_pos = None;
        } else {
            self.active_match_pos = Some(0);
            self.pending_scroll_to_match = true;
        }
    }

    fn rebuild_visual_rows(&mut self) {
        self.base_visible_seq = 0;
        let has_filter = self.has_active_filter();
        let visible_count = if has_filter {
            self.filtered_seqs.len()
        } else {
            self.entries.len()
        };
        self.next_visible_seq = visible_count as u64;

        let visual_rows = Rc::make_mut(&mut self.visual_rows);
        visual_rows.clear();
        if !self.wrap_lines {
            return;
        }
        if has_filter {
            for (visible_idx, &seq) in self.filtered_seqs.iter().enumerate() {
                if let Some(idx) = seq.checked_sub(self.base_seq)
                    && let Some(entry) = self.entries.get(idx as usize)
                {
                    push_wrapped_visual_rows(visual_rows, seq, visible_idx as u64, &entry.message);
                }
            }
        } else {
            for (visible_idx, entry) in self.entries.iter().enumerate() {
                let seq = self.base_seq + visible_idx as u64;
                push_wrapped_visual_rows(visual_rows, seq, visible_idx as u64, &entry.message);
            }
        }
    }

    pub fn visual_row_count(&self) -> usize {
        if self.wrap_lines {
            self.visual_rows.len()
        } else {
            self.visible_len()
        }
    }

    pub fn visual_row_for_visible_idx(&self, visible_idx: usize) -> Option<usize> {
        if !self.wrap_lines {
            return (visible_idx < self.visible_len()).then_some(visible_idx);
        }
        let target_seq = self.base_visible_seq.saturating_add(visible_idx as u64);
        let pos = self
            .visual_rows
            .partition_point(|row| row.visible_seq < target_seq);
        self.visual_rows
            .get(pos)
            .filter(|row| row.visible_seq == target_seq)
            .map(|_| pos)
    }

    fn rebuild_filtered_seqs(&mut self) {
        let query = self.search_query.trim();
        let has_filter = self.has_active_filter();
        let regex_enabled = self.regex_enabled;
        let compiled_regex = self.compiled_regex.as_ref();
        let filter_error = self.filter_error;
        let filter_warn = self.filter_warn;
        let filtered = Rc::make_mut(&mut self.filtered_seqs);
        filtered.clear();
        if !has_filter {
            return;
        }
        for (idx, entry) in self.entries.iter().enumerate() {
            if entry_matches_filters(
                entry,
                query,
                regex_enabled,
                compiled_regex,
                filter_error,
                filter_warn,
            ) {
                filtered.push_back(self.base_seq + idx as u64);
            }
        }
    }

    fn reconcile_match_pos(&mut self) {
        if !self.has_active_filter() {
            self.active_match_pos = None;
            return;
        }
        let len = self.visible_len();
        if len == 0 {
            self.active_match_pos = None;
        } else if self.active_match_pos.is_none_or(|p| p >= len) {
            self.active_match_pos = Some(0);
        }
    }

    pub fn visible_len(&self) -> usize {
        if !self.has_active_filter() {
            self.entries.len()
        } else {
            self.filtered_seqs.len()
        }
    }

    pub fn visible_entry(&self, visible_idx: usize) -> Option<&LogEntry> {
        if !self.has_active_filter() {
            self.entries.get(visible_idx)
        } else {
            self.filtered_seqs
                .get(visible_idx)
                .and_then(|&seq| seq.checked_sub(self.base_seq))
                .and_then(|idx| self.entries.get(idx as usize))
        }
    }

    pub fn visible_indices(&self) -> Vec<usize> {
        if !self.has_active_filter() {
            return (0..self.entries.len()).collect();
        }
        self.filtered_seqs
            .iter()
            .filter_map(|&seq| seq.checked_sub(self.base_seq).map(|idx| idx as usize))
            .collect()
    }

    pub fn next_match(&mut self) {
        let len = self.visible_len();
        if len == 0 || !self.has_active_filter() {
            self.active_match_pos = None;
            return;
        }
        let next = match self.active_match_pos {
            Some(pos) => (pos + 1) % len,
            None => 0,
        };
        self.active_match_pos = Some(next);
        self.pending_scroll_to_match = true;
    }

    pub fn prev_match(&mut self) {
        let len = self.visible_len();
        if len == 0 || !self.has_active_filter() {
            self.active_match_pos = None;
            return;
        }
        let prev = match self.active_match_pos {
            Some(0) | None => len - 1,
            Some(pos) => pos - 1,
        };
        self.active_match_pos = Some(prev);
        self.pending_scroll_to_match = true;
    }

    pub fn select_line(&mut self, visible_idx: usize, shift: bool) {
        if shift {
            if let Some(anchor) = self.selected_anchor {
                let start = anchor.min(visible_idx);
                let end = anchor.max(visible_idx);
                self.selected_range = Some((start, end));
                return;
            }
        }
        self.selected_anchor = Some(visible_idx);
        self.selected_range = Some((visible_idx, visible_idx));
    }

    pub fn extend_drag_selection(&mut self, visible_idx: usize) {
        if !self.is_dragging_selection {
            return;
        }
        let anchor = self.selected_anchor.unwrap_or(visible_idx);
        let start = anchor.min(visible_idx);
        let end = anchor.max(visible_idx);
        self.selected_range = Some((start, end));
    }

    pub fn clear_selection(&mut self) {
        self.selected_anchor = None;
        self.selected_range = None;
        self.is_dragging_selection = false;
    }

    /// Selects all currently visible log lines (`0..=visible_len - 1`).
    /// Clears selection when `visible_len() == 0`.
    pub fn select_all(&mut self) {
        let len = self.visible_len();
        if len == 0 {
            self.clear_selection();
            return;
        }
        self.selected_anchor = Some(0);
        self.selected_range = Some((0, len - 1));
        self.is_dragging_selection = false;
    }

    pub fn is_visible_index_selected(&self, visible_idx: usize) -> bool {
        self.selected_range
            .is_some_and(|(start, end)| visible_idx >= start && visible_idx <= end)
    }

    pub fn copy_text(&self) -> String {
        let visible = self.visible_indices();
        if visible.is_empty() {
            return String::new();
        }
        let slice = match self.selected_range {
            Some((start, end)) if start <= end && start < visible.len() => {
                let clamped_end = end.min(visible.len() - 1);
                &visible[start..=clamped_end]
            }
            _ => &visible[..],
        };
        let show_container = self.selected_container.is_some();
        slice
            .iter()
            .filter_map(|&idx| self.entries.get(idx))
            .map(|entry| entry.format_line_with_container(show_container))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn build_export_rows(&self) -> Vec<LogExportRow> {
        self.visible_indices()
            .into_iter()
            .filter_map(|idx| self.entries.get(idx))
            .map(LogEntry::to_export_row)
            .collect()
    }

    pub fn has_multiple_containers(&self) -> bool {
        let mut first: Option<&str> = None;
        for pod in &self.pods {
            if let Some(ref filter_pod) = self.selected_pod
                && &pod.name != filter_pod
            {
                continue;
            }
            for c in &pod.containers {
                match first {
                    None => first = Some(c.as_str()),
                    Some(prev) if prev != c.as_str() => return true,
                    Some(_) => {}
                }
            }
        }
        false
    }

    pub fn available_containers(&self) -> Vec<String> {
        let mut containers = Vec::new();
        for pod in &self.pods {
            if let Some(ref filter_pod) = self.selected_pod
                && &pod.name != filter_pod
            {
                continue;
            }
            for c in &pod.containers {
                if !containers.contains(c) {
                    containers.push(c.clone());
                }
            }
        }
        containers
    }

    pub fn set_selected_pod(&mut self, pod: Option<String>) {
        self.selected_pod = pod;
        if let Some(ref c) = self.selected_container
            && !self.available_containers().contains(c)
        {
            self.selected_container = None;
            self.recompute_longest_unwrapped_row();
        }
    }

    pub fn set_selected_container(&mut self, container: Option<String>) {
        self.selected_container = container;
        self.recompute_longest_unwrapped_row();
    }

    pub fn set_tail_lines(&mut self, tail_lines: i64) {
        self.tail_lines = tail_lines;
    }
}

pub type LogActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type LogOptionCallback<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
pub type LazyCopyValueFn = Rc<dyn Fn(&mut Window, &mut App) -> SharedString>;
pub type LogLineSelectCallback = Rc<dyn Fn(usize, bool, &mut Window, &mut App)>;
pub type LogLineHoverCallback = Rc<dyn Fn(usize, &mut Window, &mut App)>;
pub type LogExportCallback = Rc<dyn Fn(LogExportFormat, &mut Window, &mut App)>;

pub fn format_logs_copy_label(
    selected_range: Option<(usize, usize)>,
    visible_len: usize,
) -> String {
    match selected_range {
        Some((start, end)) if start <= end && start < visible_len => {
            let count = end.min(visible_len - 1) - start + 1;
            format!("Copy ({count})")
        }
        _ => "Copy".to_string(),
    }
}

pub struct LogViewerCallbacks {
    pub on_select_pod: LogOptionCallback<Option<String>>,
    pub on_select_container: LogOptionCallback<Option<String>>,
    pub on_toggle_include_unavailable: LogActionCallback,
    pub on_toggle_previous: LogActionCallback,
    pub on_select_since_preset: LogOptionCallback<LogSincePreset>,
    pub on_toggle_filter_error: LogActionCallback,
    pub on_toggle_filter_warn: LogActionCallback,
    pub on_toggle_regex: LogActionCallback,
    pub on_select_tail_lines: LogOptionCallback<i64>,
    pub on_focus_search: LogActionCallback,
    pub on_clear_search: LogActionCallback,
    pub on_prev_match: LogActionCallback,
    pub on_next_match: LogActionCallback,
    pub on_toggle_pause: LogActionCallback,
    pub on_toggle_follow: LogActionCallback,
    pub on_toggle_wrap: LogActionCallback,
    pub copy_value_fn: LazyCopyValueFn,
    pub on_copied: CopiedCallback,
    pub on_export: LogExportCallback,
    pub on_line_mouse_down: LogLineSelectCallback,
    pub on_line_mouse_move: LogLineHoverCallback,
    pub on_scroll_wheel_up: LogActionCallback,
    pub on_reconnect: LogActionCallback,
}

fn toolbar_pill_button(
    id: impl Into<ElementId>,
    icon: Icon,
    label: impl Into<SharedString>,
    active: bool,
    theme: &OrbitTheme,
    on_click: LogActionCallback,
) -> AnyElement {
    let bg = if active {
        theme.accent.soft
    } else {
        theme.surface.bg_card
    };
    let border_col = if active {
        theme.accent.accent
    } else {
        theme.border.default
    };
    let text_col = if active {
        theme.accent.accent
    } else {
        theme.text.secondary
    };
    let hover_bg = theme.surface.bg_hover;

    div()
        .id(id)
        .h(px(26.0))
        .px_2()
        .flex()
        .items_center()
        .gap_1()
        .rounded(theme.style.radius_control)
        .bg(bg)
        .border_1()
        .border_color(border_col)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_mouse_down(MouseButton::Left, move |_event, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            on_click(window, cx);
        })
        .child(render_icon(icon, px(12.0), text_col))
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .font_weight(FontWeight::MEDIUM)
                .text_color(text_col)
                .child(label.into()),
        )
        .into_any_element()
}

fn status_banner_content(
    is_streaming: bool,
    status_message: Option<&str>,
    status_is_error: bool,
) -> Option<(String, bool)> {
    if let Some(msg) = status_message {
        return Some((msg.to_string(), status_is_error));
    }
    if !is_streaming {
        return Some(("Log stream ended.".to_string(), false));
    }
    None
}

pub fn render_logs_view(
    state: &mut LogViewerState,
    theme: &OrbitTheme,
    search_input: &Entity<InputState>,
    callbacks: LogViewerCallbacks,
) -> AnyElement {
    let visible_len = state.visible_len();
    let row_count = state.visual_row_count();

    if state.pending_scroll_to_bottom && row_count > 0 {
        state
            .scroll_handle
            .scroll_to_item(row_count - 1, gpui::ScrollStrategy::Bottom);
        state.pending_scroll_to_bottom = false;
    } else if state.pending_scroll_to_match {
        if let Some(pos) = state.active_match_pos
            && let Some(visual_idx) = state.visual_row_for_visible_idx(pos)
        {
            state
                .scroll_handle
                .scroll_to_item(visual_idx, gpui::ScrollStrategy::Center);
        }
        state.pending_scroll_to_match = false;
    }

    let pod_label = state
        .selected_pod
        .clone()
        .map(SharedString::from)
        .unwrap_or_else(|| SharedString::new_static("All Pods"));
    let container_label = state
        .selected_container
        .clone()
        .map(SharedString::from)
        .unwrap_or_else(|| SharedString::new_static("All Containers"));
    let has_multiple_containers = state.has_multiple_containers();

    let unavail_label = if state.excluded_unavailable_count > 0 && !state.include_unavailable_pods {
        SharedString::from(format!(
            "Include unavailable ({})",
            state.excluded_unavailable_count
        ))
    } else {
        SharedString::new_static("Include unavailable")
    };

    let pause_icon = if state.is_paused {
        Icon::Play
    } else {
        Icon::Pause
    };
    let pause_label = if state.is_paused {
        if state.paused_buffer.is_empty() {
            SharedString::new_static("Resume")
        } else {
            SharedString::from(format!("Resume (+{})", state.paused_buffer.len()))
        }
    } else {
        SharedString::new_static("Pause")
    };

    let wrap_label = if state.wrap_lines {
        SharedString::new_static("Wrap")
    } else {
        SharedString::new_static("No Wrap")
    };

    let copy_label = format_logs_copy_label(state.selected_range, visible_len);

    let has_active_filter = state.has_active_filter();

    let match_badge = if !has_active_filter {
        None
    } else if visible_len == 0 {
        Some("0/0".to_string())
    } else {
        let cur = state.active_match_pos.map_or(1, |p| p + 1);
        Some(format!("{cur}/{visible_len}"))
    };

    let on_prev_match = callbacks.on_prev_match.clone();
    let on_next_match = callbacks.on_next_match.clone();
    let on_toggle_regex = callbacks.on_toggle_regex.clone();
    let on_export_json = callbacks.on_export.clone();
    let on_export_csv = callbacks.on_export.clone();
    let hover_bg = theme.surface.bg_hover;

    let regex_bg = if state.regex_enabled {
        theme.accent.soft
    } else {
        theme.surface.bg_card
    };
    let regex_border = if state.regex_enabled {
        theme.accent.accent
    } else {
        theme.border.default
    };
    let regex_text = if state.regex_enabled {
        theme.accent.accent
    } else {
        theme.text.secondary
    };

    let search_box = div()
        .id("logs-search-box")
        .flex()
        .items_center()
        .gap_1p5()
        .child(
            div().w(px(220.0)).min_w_0().child(render_text_input(
                TextInputProps::new("logs-search-input", search_input)
                    .prefix_icon(Icon::Search)
                    .cleanable(true),
                theme,
            )),
        )
        .child(
            div()
                .id("logs-regex-toggle")
                .h(px(26.0))
                .px_2()
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme.style.radius_control)
                .bg(regex_bg)
                .border_1()
                .border_color(regex_border)
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_mouse_down(MouseButton::Left, move |_event, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    on_toggle_regex(window, cx);
                })
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(regex_text)
                        .child(".*"),
                ),
        )
        .when_some(state.regex_error.clone(), |el, err_msg| {
            el.child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.semantic.danger.solid)
                    .child(err_msg),
            )
        })
        .when_some(match_badge, |el, badge| {
            el.child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child(badge),
            )
        })
        .when(has_active_filter, |el| {
            el.child(
                div()
                    .id("logs-search-prev")
                    .p_0p5()
                    .rounded(px(3.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_mouse_down(MouseButton::Left, move |_e, window, cx| {
                        cx.stop_propagation();
                        on_prev_match(window, cx);
                    })
                    .child(render_icon(Icon::ChevronUp, px(12.0), theme.text.secondary)),
            )
            .child(
                div()
                    .id("logs-search-next")
                    .p_0p5()
                    .rounded(px(3.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_mouse_down(MouseButton::Left, move |_e, window, cx| {
                        cx.stop_propagation();
                        on_next_match(window, cx);
                    })
                    .child(render_icon(
                        Icon::ChevronDown,
                        px(12.0),
                        theme.text.secondary,
                    )),
            )
        });

    let severity_chip = |id: &'static str, label: &'static str, active: bool, is_error: bool, on_click: LogActionCallback| {
        let (bg, border_col, text_col) = if active && is_error {
            (
                theme.semantic.danger.soft,
                theme.semantic.danger.solid,
                theme.semantic.danger.solid,
            )
        } else if active {
            (
                theme.semantic.warning.soft,
                theme.semantic.warning.solid,
                theme.semantic.warning.solid,
            )
        } else {
            (
                theme.surface.bg_card,
                theme.border.default,
                theme.text.secondary,
            )
        };
        div()
            .id(id)
            .h(px(26.0))
            .px_2()
            .flex()
            .items_center()
            .rounded(theme.style.radius_control)
            .bg(bg)
            .border_1()
            .border_color(border_col)
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .on_mouse_down(MouseButton::Left, move |_event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                on_click(window, cx);
            })
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(text_col)
                    .child(label),
            )
    };

    let pod_names: Vec<String> = state.pods.iter().map(|p| p.name.clone()).collect();
    let available_containers = state.available_containers();
    let selected_pod = state.selected_pod.clone();
    let selected_container = state.selected_container.clone();
    let current_tail_lines = state.tail_lines;
    let current_since_preset = state.since_preset;

    let toolbar = div()
        .id("logs-toolbar")
        .w_full()
        .px_3()
        .py_2()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap_1p5()
        .bg(theme.surface.bg_panel)
        .border_b_1()
        .border_color(theme.border.default)
        .child(
            div()
                .id("logs-toolbar-primary")
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .id("logs-toolbar-sources")
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .h(px(26.0))
                                .px_2()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .rounded(theme.style.radius_control)
                                .bg(theme.surface.bg_card)
                                .border_1()
                                .border_color(theme.border.default)
                                .child(render_icon(
                                    Icon::ScrollText,
                                    px(12.0),
                                    theme.text.secondary,
                                ))
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text.primary)
                                        .child(format!(
                                            "{}/{}",
                                            state.target.kind, state.target.name
                                        )),
                                )
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .text_color(theme.text.muted)
                                        .child(state.target.namespace.clone()),
                                ),
                        )
                        .when(state.pods.len() > 1 || state.selected_pod.is_some(), |el| {
                            let on_select_pod = callbacks.on_select_pod.clone();
                            let active_pod = selected_pod.clone();
                            let pods = pod_names.clone();
                            el.child(DropdownMenu::new(
                                "logs-pod-filter-menu",
                                UiButton::new("logs-pod-filter", pod_label)
                                    .variant(UiButtonVariant::Outline)
                                    .size(UiButtonSize::Xs)
                                    .selected(active_pod.is_some())
                                    .leading(render_icon(
                                        Icon::Box,
                                        px(12.0),
                                        if active_pod.is_some() {
                                            theme.accent.accent
                                        } else {
                                            theme.text.secondary
                                        },
                                    ))
                                    .trailing(render_icon(
                                        Icon::ChevronDown,
                                        px(11.0),
                                        theme.text.muted,
                                    )),
                                move |mut menu, _, _| {
                                    let cb_all = on_select_pod.clone();
                                    menu = menu.item(
                                        MenuItem::new("All Pods")
                                            .checked(active_pod.is_none())
                                            .on_click(move |window, cx| {
                                                cb_all(None, window, cx);
                                            }),
                                    );
                                    for pod_name in &pods {
                                        let cb = on_select_pod.clone();
                                        let name = pod_name.clone();
                                        let is_checked =
                                            active_pod.as_deref() == Some(pod_name.as_str());
                                        menu = menu.item(
                                            MenuItem::new(SharedString::from(pod_name.clone()))
                                                .checked(is_checked)
                                                .on_click(move |window, cx| {
                                                    cb(Some(name.clone()), window, cx);
                                                }),
                                        );
                                    }
                                    menu
                                },
                            ))
                        })
                        .when(
                            has_multiple_containers || state.selected_container.is_some(),
                            |el| {
                                let on_select_container = callbacks.on_select_container.clone();
                                let active_container = selected_container.clone();
                                let containers = available_containers.clone();
                                el.child(DropdownMenu::new(
                                    "logs-container-filter-menu",
                                    UiButton::new("logs-container-filter", container_label)
                                        .variant(UiButtonVariant::Outline)
                                        .size(UiButtonSize::Xs)
                                        .selected(active_container.is_some())
                                        .leading(render_icon(
                                            Icon::Layers,
                                            px(12.0),
                                            if active_container.is_some() {
                                                theme.accent.accent
                                            } else {
                                                theme.text.secondary
                                            },
                                        ))
                                        .trailing(render_icon(
                                            Icon::ChevronDown,
                                            px(11.0),
                                            theme.text.muted,
                                        )),
                                    move |mut menu, _, _| {
                                        let cb_all = on_select_container.clone();
                                        menu = menu.item(
                                            MenuItem::new("All Containers")
                                                .checked(active_container.is_none())
                                                .on_click(move |window, cx| {
                                                    cb_all(None, window, cx);
                                                }),
                                        );
                                        for container_name in &containers {
                                            let cb = on_select_container.clone();
                                            let name = container_name.clone();
                                            let is_checked = active_container.as_deref()
                                                == Some(container_name.as_str());
                                            menu = menu.item(
                                                MenuItem::new(SharedString::from(
                                                    container_name.clone(),
                                                ))
                                                .checked(is_checked)
                                                .on_click(move |window, cx| {
                                                    cb(Some(name.clone()), window, cx);
                                                }),
                                            );
                                        }
                                        menu
                                    },
                                ))
                            },
                        )
                        .child(toolbar_pill_button(
                            "logs-include-unavailable",
                            Icon::Eye,
                            unavail_label,
                            state.include_unavailable_pods,
                            theme,
                            callbacks.on_toggle_include_unavailable.clone(),
                        ))
                        .child({
                            let on_select_tail = callbacks.on_select_tail_lines.clone();
                            DropdownMenu::new(
                                "logs-tail-lines-menu",
                                UiButton::new(
                                    "logs-tail-lines",
                                    format!("{current_tail_lines} lines"),
                                )
                                .variant(UiButtonVariant::Outline)
                                .size(UiButtonSize::Xs)
                                .leading(render_icon(
                                    Icon::ListOrdered,
                                    px(12.0),
                                    theme.text.secondary,
                                ))
                                .trailing(render_icon(
                                    Icon::ChevronDown,
                                    px(11.0),
                                    theme.text.muted,
                                )),
                                move |mut menu, _, _| {
                                    for &limit in &LOG_LINE_LIMIT_OPTIONS {
                                        let cb = on_select_tail.clone();
                                        menu = menu.item(
                                            MenuItem::new(format!("{limit} lines"))
                                                .checked(current_tail_lines == limit)
                                                .on_click(move |window, cx| {
                                                    cb(limit, window, cx);
                                                }),
                                        );
                                    }
                                    menu
                                },
                            )
                        }),
                )
                .child(
                    div()
                        .id("logs-toolbar-actions")
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1p5()
                        .child(toolbar_pill_button(
                            "logs-pause-toggle",
                            pause_icon,
                            pause_label,
                            state.is_paused,
                            theme,
                            callbacks.on_toggle_pause.clone(),
                        ))
                        .child(toolbar_pill_button(
                            "logs-reconnect-btn",
                            Icon::RefreshCw,
                            SharedString::new_static("Reconnect"),
                            false,
                            theme,
                            callbacks.on_reconnect.clone(),
                        ))
                        .child(toolbar_pill_button(
                            "logs-follow-toggle",
                            Icon::ArrowDownToLine,
                            SharedString::new_static("Follow"),
                            state.is_following,
                            theme,
                            callbacks.on_toggle_follow.clone(),
                        ))
                        .child(toolbar_pill_button(
                            "logs-wrap-toggle",
                            Icon::WrapText,
                            wrap_label,
                            state.wrap_lines,
                            theme,
                            callbacks.on_toggle_wrap.clone(),
                        ))
                        .child({
                            if visible_len > 0 {
                                let copy_value_fn = callbacks.copy_value_fn.clone();
                                let on_copied = callbacks.on_copied.clone();
                                CopyButton::new("logs-copy-btn")
                                    .icon(render_icon(Icon::Copy, px(12.0), theme.text.secondary))
                                    .label(copy_label)
                                    .tooltip("Copy log lines")
                                    .size(UiButtonSize::Sm)
                                    .value_fn(move |window, cx| copy_value_fn(window, cx))
                                    .on_copied(move |copied, window, cx| {
                                        on_copied(copied, window, cx)
                                    })
                                    .into_any_element()
                            } else {
                                UiButton::new("logs-copy-btn", copy_label)
                                    .leading(render_icon(Icon::Copy, px(12.0), theme.text.disabled))
                                    .variant(UiButtonVariant::Ghost)
                                    .size(UiButtonSize::Sm)
                                    .disabled(true)
                                    .into_any_element()
                            }
                        })
                        .child(toolbar_pill_button(
                            "logs-export-json",
                            Icon::FileJson,
                            SharedString::new_static("JSON"),
                            false,
                            theme,
                            Rc::new(move |window, cx| {
                                on_export_json(LogExportFormat::Json, window, cx)
                            }),
                        ))
                        .child(toolbar_pill_button(
                            "logs-export-csv",
                            Icon::FileSpreadsheet,
                            SharedString::new_static("CSV"),
                            false,
                            theme,
                            Rc::new(move |window, cx| {
                                on_export_csv(LogExportFormat::Csv, window, cx)
                            }),
                        )),
                ),
        )
        .child(
            div()
                .id("logs-toolbar-secondary")
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .id("logs-toolbar-filters")
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1p5()
                        .child(toolbar_pill_button(
                            "logs-previous-toggle",
                            Icon::History,
                            SharedString::new_static("Previous"),
                            state.previous_container,
                            theme,
                            callbacks.on_toggle_previous.clone(),
                        ))
                        .child({
                            let on_select_since = callbacks.on_select_since_preset.clone();
                            let is_filtered = current_since_preset != LogSincePreset::All;
                            DropdownMenu::new(
                                "logs-since-preset-menu",
                                UiButton::new("logs-since-preset", current_since_preset.label())
                                    .variant(UiButtonVariant::Outline)
                                    .size(UiButtonSize::Xs)
                                    .selected(is_filtered)
                                    .leading(render_icon(
                                        Icon::Clock,
                                        px(12.0),
                                        if is_filtered {
                                            theme.accent.accent
                                        } else {
                                            theme.text.secondary
                                        },
                                    ))
                                    .trailing(render_icon(
                                        Icon::ChevronDown,
                                        px(11.0),
                                        theme.text.muted,
                                    )),
                                move |mut menu, _, _| {
                                    for &preset in &LOG_SINCE_PRESET_OPTIONS {
                                        let cb = on_select_since.clone();
                                        menu = menu.item(
                                            MenuItem::new(preset.label())
                                                .checked(current_since_preset == preset)
                                                .on_click(move |window, cx| {
                                                    cb(preset, window, cx);
                                                }),
                                        );
                                    }
                                    menu
                                },
                            )
                        })
                        .child(severity_chip(
                            "logs-severity-error",
                            "ERROR",
                            state.filter_error,
                            true,
                            callbacks.on_toggle_filter_error.clone(),
                        ))
                        .child(severity_chip(
                            "logs-severity-warn",
                            "WARN",
                            state.filter_warn,
                            false,
                            callbacks.on_toggle_filter_warn.clone(),
                        )),
                )
                .child(search_box),
        );

    let status_banner = status_banner_content(
        state.is_streaming,
        state.status_message.as_deref(),
        state.status_is_error,
    )
    .map(|(msg, is_error)| {
        let alert = if is_error {
            UiAlert::danger("logs-status-banner", msg)
        } else {
            UiAlert::info("logs-status-banner", msg)
        };
        alert.banner(true).size(UiAlertSize::Sm)
    });

    let scroll_handle = state.scroll_handle.clone();
    let on_scroll_wheel_up = callbacks.on_scroll_wheel_up.clone();
    let mut viewport = div()
        .id("logs-viewport")
        .flex_1()
        .min_h_0()
        .min_w_0()
        .p_2()
        .flex()
        .flex_col()
        .when(!theme.style.is_translucent, |el| {
            el.bg(theme.surface.bg_app)
        })
        .font(theme.typography.mono_font(FontWeight::NORMAL))
        .on_scroll(move |event, window, cx| {
            let delta = event.delta.pixel_delta(px(16.0));
            if !event.modifiers.shift && delta.y > px(0.0) {
                on_scroll_wheel_up(window, cx);
            }
        });

    if row_count == 0 {
        let empty_text = if has_active_filter
            && (!state.entries.is_empty() || state.regex_error.is_some())
        {
            "No log lines match the current filter."
        } else if state.is_streaming {
            "Waiting for log lines..."
        } else if has_active_filter {
            "No log lines match the current filter."
        } else {
            "No log lines available."
        };
        viewport = viewport.child(
            div()
                .w_full()
                .py_8()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .text_color(theme.text.muted)
                        .child(empty_text),
                ),
        );
    } else {
        let entries_snap = Rc::clone(&state.entries);
        let filtered_snap = Rc::clone(&state.filtered_seqs);
        let visual_snap = Rc::clone(&state.visual_rows);
        let base_seq = state.base_seq;
        let base_visible_seq = state.base_visible_seq;
        let has_filter = has_active_filter;
        let wrap_lines = state.wrap_lines;
        let longest_unwrapped_idx = state.longest_unwrapped_row_idx();
        let show_container = state.selected_container.is_some();
        let selected_range = state.selected_range;
        let is_dragging_selection = state.is_dragging_selection;
        let active_match_pos = if has_filter {
            state.active_match_pos
        } else {
            None
        };
        let theme_snap = theme.clone();
        let on_down = callbacks.on_line_mouse_down.clone();
        let on_move = callbacks.on_line_mouse_move.clone();

        let list = uniform_list(
            ElementId::Name(SharedString::new_static("logs-uniform-list")),
            row_count,
            move |range: std::ops::Range<usize>, _window: &mut Window, _cx: &mut App| {
                let mut items = Vec::with_capacity(range.len());
                for row_idx in range {
                    let (visible_idx, entry, msg_text, is_continuation) = if wrap_lines {
                        let Some(vrow) = visual_snap.get(row_idx) else {
                            continue;
                        };
                        let Some(entry_idx) = vrow.entry_seq.checked_sub(base_seq) else {
                            continue;
                        };
                        let Some(entry) = entries_snap.get(entry_idx as usize) else {
                            continue;
                        };
                        (
                            vrow.visible_idx(base_visible_seq),
                            entry,
                            vrow.text.clone(),
                            vrow.is_continuation,
                        )
                    } else {
                        let visible_idx = row_idx;
                        let entry_idx = if has_filter {
                            let Some(idx) = filtered_snap
                                .get(visible_idx)
                                .and_then(|&seq| seq.checked_sub(base_seq))
                            else {
                                continue;
                            };
                            idx as usize
                        } else {
                            visible_idx
                        };
                        let Some(entry) = entries_snap.get(entry_idx) else {
                            continue;
                        };
                        (visible_idx, entry, entry.message.clone(), false)
                    };

                    let is_selected = selected_range
                        .is_some_and(|(start, end)| visible_idx >= start && visible_idx <= end);
                    let is_active_match = active_match_pos == Some(visible_idx);

                    let row_bg = if is_selected {
                        theme_snap.accent.soft
                    } else if is_active_match {
                        theme_snap.semantic.warning.soft
                    } else {
                        gpui::rgba(0x0000_0000)
                    };

                    let on_down = on_down.clone();
                    let line_id =
                        ElementId::NamedInteger(SharedString::new_static("log-line"), row_idx as u64);

                    let mut row = div()
                        .id(line_id)
                        .h(px(LOG_LINE_HEIGHT))
                        .px_2()
                        .rounded(px(2.0))
                        .bg(row_bg)
                        .hover(move |s| s.bg(hover_bg))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            move |event: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                on_down(visible_idx, event.modifiers.shift, window, cx);
                            },
                        )
                        .when(is_dragging_selection, |el| {
                            let on_move = on_move.clone();
                            el.on_mouse_move(move |_event, window, cx| {
                                on_move(visible_idx, window, cx);
                            })
                        });

                    if wrap_lines {
                        row = row.w_full().min_w_0();
                    } else {
                        row = row.min_w_full().whitespace_nowrap();
                    }

                    if !is_continuation {
                        let ts_text = entry.timestamp.clone().unwrap_or_default();
                        if !ts_text.is_empty() {
                            row = row.child(
                                apply_text_step(div(), theme_snap.typography.size_xs)
                                    .flex_shrink_0()
                                    .text_color(theme_snap.text.muted)
                                    .child(ts_text),
                            );
                        }
                        row = row.child(
                            apply_text_step(div(), theme_snap.typography.size_xs)
                                .flex_shrink_0()
                                .px_1()
                                .rounded(px(2.0))
                                .bg(theme_snap.surface.bg_card)
                                .text_color(theme_snap.text.secondary)
                                .child(entry.display_source_label(show_container).clone()),
                        );
                    } else {
                        row = row.pl_4();
                    }

                    row = row.child(
                        apply_text_step(div(), theme_snap.typography.size_xs)
                            .when(wrap_lines, |el| el.flex_1().min_w_0().truncate())
                            .text_color(theme_snap.text.primary)
                            .child(msg_text),
                    );

                    items.push(row);
                }
                items
            },
        )
        .track_scroll(&scroll_handle)
        .flex_1()
        .w_full()
        .min_h(px(0.0));

        let list = if wrap_lines {
            list.with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::FitList)
        } else {
            list.with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .with_width_from_item(longest_unwrapped_idx)
        };

        let scrollbar = if wrap_lines {
            Scrollbar::vertical(&scroll_handle)
        } else {
            Scrollbar::new(&scroll_handle)
        };

        viewport = viewport.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .flex()
                .flex_col()
                .child(list)
                .child(scrollbar),
        );
    }

    div()
        .id("logs-view-root")
        .flex_1()
        .min_h_0()
        .min_w_0()
        .flex()
        .flex_col()
        .when(!theme.style.is_translucent, |el| {
            el.bg(theme.surface.bg_app)
        })
        .child(toolbar)
        .when_some(status_banner, |el, banner| el.child(banner))
        .child(viewport)
        .into_any_element()
}

#[cfg(test)]
#[path = "tests/logs.rs"]
mod tests;
