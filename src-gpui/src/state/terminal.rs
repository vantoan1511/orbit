pub const DEFAULT_TERMINAL_PANEL_HEIGHT: f32 = 280.0;
pub const MIN_TERMINAL_PANEL_HEIGHT: f32 = 140.0;
pub const MIN_WORKSPACE_HEADROOM: f32 = 140.0;
pub const TERMINAL_SCROLLBACK_LEN: usize = 2000;
pub const TERMINAL_CELL_WIDTH_PX: f32 = 7.4;
pub const TERMINAL_CELL_HEIGHT_PX: f32 = 17.0;
pub const TERMINAL_VIEWPORT_PAD_X: f32 = 16.0;
pub const TERMINAL_VIEWPORT_PAD_Y: f32 = 12.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalSessionKind {
    Local {
        shell: Option<String>,
    },
    PodExec {
        cluster_id: String,
        namespace: String,
        pod: String,
        container: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalSessionStatus {
    Connecting,
    Running,
    Exited(Option<i32>),
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TerminalCellPos {
    pub row: u16,
    pub col: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSelection {
    pub anchor: TerminalCellPos,
    pub focus: TerminalCellPos,
    pub is_dragging: bool,
    pub has_dragged: bool,
}

impl TerminalSelection {
    pub fn new_drag(pos: TerminalCellPos) -> Self {
        Self {
            anchor: pos,
            focus: pos,
            is_dragging: true,
            has_dragged: false,
        }
    }

    pub fn select_all(rows: u16, cols: u16) -> Option<Self> {
        if rows == 0 || cols == 0 {
            return None;
        }
        Some(Self {
            anchor: TerminalCellPos { row: 0, col: 0 },
            focus: TerminalCellPos {
                row: rows.saturating_sub(1),
                col: cols.saturating_sub(1),
            },
            is_dragging: false,
            has_dragged: true,
        })
    }

    pub fn is_active(self) -> bool {
        self.has_dragged || self.anchor != self.focus
    }

    pub fn ordered_bounds(self) -> (TerminalCellPos, TerminalCellPos) {
        if self.anchor <= self.focus {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }

    pub fn contains(self, row: u16, col: u16) -> bool {
        if !self.is_active() {
            return false;
        }
        let pos = TerminalCellPos { row, col };
        let (start, end) = self.ordered_bounds();
        pos >= start && pos <= end
    }
}

pub struct TerminalSessionTab {
    pub id: String,
    pub title: String,
    pub kind: TerminalSessionKind,
    pub status: TerminalSessionStatus,
    pub parser: vt100::Parser,
    pub cols: u16,
    pub rows: u16,
    pub scrollback_offset: usize,
    pub selection: Option<TerminalSelection>,
}

impl TerminalSessionTab {
    pub fn is_pod(&self) -> bool {
        matches!(self.kind, TerminalSessionKind::PodExec { .. })
    }

    pub fn application_cursor(&self) -> bool {
        self.parser.screen().application_cursor()
    }

    pub fn bracketed_paste(&self) -> bool {
        self.parser.screen().bracketed_paste()
    }
}

pub struct TerminalPanelState {
    pub is_open: bool,
    pub is_maximized: bool,
    pub panel_height: f32,
    pub is_resizing: bool,
    pub sessions: Vec<TerminalSessionTab>,
    pub active_session_id: Option<String>,
    next_session_seq: u64,
}

impl Default for TerminalPanelState {
    fn default() -> Self {
        Self {
            is_open: false,
            is_maximized: false,
            panel_height: DEFAULT_TERMINAL_PANEL_HEIGHT,
            is_resizing: false,
            sessions: Vec::new(),
            active_session_id: None,
            next_session_seq: 1,
        }
    }
}

impl TerminalPanelState {
    pub fn clamp_height(height: f32, viewport_height: f32) -> f32 {
        let max_height = (viewport_height - MIN_WORKSPACE_HEADROOM).max(MIN_TERMINAL_PANEL_HEIGHT);
        height.clamp(MIN_TERMINAL_PANEL_HEIGHT, max_height)
    }

    pub fn set_panel_height(&mut self, height: f32, viewport_height: f32) -> bool {
        let clamped = Self::clamp_height(height, viewport_height);
        if (self.panel_height - clamped).abs() <= f32::EPSILON {
            return false;
        }
        self.panel_height = clamped;
        true
    }

    pub fn effective_height(&self, viewport_height: f32) -> f32 {
        if self.is_maximized {
            (viewport_height - MIN_WORKSPACE_HEADROOM).max(MIN_TERMINAL_PANEL_HEIGHT)
        } else {
            Self::clamp_height(self.panel_height, viewport_height)
        }
    }

    pub fn toggle_open(&mut self) -> bool {
        self.is_open = !self.is_open;
        self.is_open
    }

    pub fn toggle_maximize(&mut self) {
        self.is_maximized = !self.is_maximized;
    }

    pub fn active_session(&self) -> Option<&TerminalSessionTab> {
        let active_id = self.active_session_id.as_deref()?;
        self.sessions.iter().find(|s| s.id == active_id)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut TerminalSessionTab> {
        let active_id = self.active_session_id.as_deref()?;
        self.sessions.iter_mut().find(|s| s.id == active_id)
    }

    pub fn select_session(&mut self, session_id: &str) -> bool {
        if self.sessions.iter().any(|s| s.id == session_id) {
            self.active_session_id = Some(session_id.to_string());
            true
        } else {
            false
        }
    }

    fn allocate_session_id(&mut self, prefix: &str) -> String {
        let seq = self.next_session_seq;
        self.next_session_seq = self.next_session_seq.saturating_add(1);
        format!("{prefix}-{seq}")
    }

    pub fn create_local_session(
        &mut self,
        shell: Option<String>,
        cols: u16,
        rows: u16,
    ) -> String {
        let id = self.allocate_session_id("local");
        let cols = cols.max(1);
        let rows = rows.max(1);
        let title = shell
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Local Shell")
            .to_string();

        self.sessions.push(TerminalSessionTab {
            id: id.clone(),
            title,
            kind: TerminalSessionKind::Local { shell },
            status: TerminalSessionStatus::Connecting,
            parser: vt100::Parser::new(rows, cols, TERMINAL_SCROLLBACK_LEN),
            cols,
            rows,
            scrollback_offset: 0,
            selection: None,
        });
        self.active_session_id = Some(id.clone());
        self.is_open = true;
        id
    }

    pub fn create_pod_session(
        &mut self,
        cluster_id: String,
        namespace: String,
        pod: String,
        container: Option<String>,
        cols: u16,
        rows: u16,
    ) -> String {
        let id = self.allocate_session_id("pod");
        let cols = cols.max(1);
        let rows = rows.max(1);
        let title = format!("{pod} ({namespace})");

        self.sessions.push(TerminalSessionTab {
            id: id.clone(),
            title,
            kind: TerminalSessionKind::PodExec {
                cluster_id,
                namespace,
                pod,
                container,
            },
            status: TerminalSessionStatus::Connecting,
            parser: vt100::Parser::new(rows, cols, TERMINAL_SCROLLBACK_LEN),
            cols,
            rows,
            scrollback_offset: 0,
            selection: None,
        });
        self.active_session_id = Some(id.clone());
        self.is_open = true;
        id
    }

    pub fn remove_session(&mut self, session_id: &str) -> bool {
        let Some(pos) = self.sessions.iter().position(|s| s.id == session_id) else {
            return false;
        };
        let was_active = self.active_session_id.as_deref() == Some(session_id);
        self.sessions.remove(pos);

        if was_active {
            if self.sessions.is_empty() {
                self.active_session_id = None;
            } else {
                let next_idx = pos.min(self.sessions.len().saturating_sub(1));
                self.active_session_id = self.sessions.get(next_idx).map(|s| s.id.clone());
            }
        }
        true
    }

    pub fn apply_started(&mut self, session_id: &str, shell: String) -> bool {
        let Some(session) = self.sessions.iter_mut().find(|s| s.id == session_id) else {
            return false;
        };
        session.status = TerminalSessionStatus::Running;
        if let TerminalSessionKind::Local { .. } = session.kind
            && !shell.trim().is_empty()
        {
            session.title = shell;
        }
        true
    }

    pub fn apply_output(&mut self, session_id: &str, data: &[u8]) -> bool {
        let Some(session) = self.sessions.iter_mut().find(|s| s.id == session_id) else {
            return false;
        };
        if matches!(session.status, TerminalSessionStatus::Connecting) {
            session.status = TerminalSessionStatus::Running;
        }
        session.parser.process(data);
        if session.scrollback_offset == 0 {
            session.parser.set_scrollback(0);
        }
        true
    }

    pub fn apply_closed(&mut self, session_id: &str, exit_code: Option<i32>) -> bool {
        let Some(session) = self.sessions.iter_mut().find(|s| s.id == session_id) else {
            return false;
        };
        session.status = TerminalSessionStatus::Exited(exit_code);
        true
    }

    pub fn apply_error(&mut self, session_id: &str, message: String) -> bool {
        let Some(session) = self.sessions.iter_mut().find(|s| s.id == session_id) else {
            return false;
        };
        session.status = TerminalSessionStatus::Error(message);
        true
    }

    pub fn resize_session(&mut self, session_id: &str, cols: u16, rows: u16) -> bool {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let Some(session) = self.sessions.iter_mut().find(|s| s.id == session_id) else {
            return false;
        };
        if session.cols == cols && session.rows == rows {
            return false;
        }
        session.cols = cols;
        session.rows = rows;
        session.selection = None;
        session.parser.set_size(rows, cols);
        true
    }

    pub fn scroll_active(&mut self, delta_lines: isize) -> bool {
        let Some(session) = self.active_session_mut() else {
            return false;
        };
        let target = if delta_lines >= 0 {
            session.scrollback_offset.saturating_add(delta_lines as usize)
        } else {
            session
                .scrollback_offset
                .saturating_sub(delta_lines.unsigned_abs())
        };
        session.parser.set_scrollback(target);
        let actual = session.parser.screen().scrollback();
        if actual == session.scrollback_offset {
            return false;
        }
        session.scrollback_offset = actual;
        session.selection = None;
        true
    }

    pub fn start_selection_drag(&mut self, pos: TerminalCellPos) -> bool {
        let Some(session) = self.active_session_mut() else {
            return false;
        };
        session.selection = Some(TerminalSelection::new_drag(pos));
        true
    }

    pub fn update_selection_drag(&mut self, pos: TerminalCellPos) -> bool {
        let Some(session) = self.active_session_mut() else {
            return false;
        };
        let Some(sel) = session.selection.as_mut() else {
            return false;
        };
        if !sel.is_dragging || sel.focus == pos {
            return false;
        }
        sel.focus = pos;
        sel.has_dragged = true;
        true
    }

    pub fn end_selection_drag(&mut self) -> bool {
        let Some(session) = self.active_session_mut() else {
            return false;
        };
        let Some(mut sel) = session.selection else {
            return false;
        };
        if !sel.is_dragging {
            return false;
        }
        sel.is_dragging = false;
        session.selection = sel.is_active().then_some(sel);
        true
    }

    pub fn select_all_active(&mut self) -> bool {
        let Some(session) = self.active_session_mut() else {
            return false;
        };
        let (rows, cols) = session.parser.screen().size();
        let Some(sel) = TerminalSelection::select_all(rows, cols) else {
            return false;
        };
        if session.selection == Some(sel) {
            return false;
        }
        session.selection = Some(sel);
        true
    }

    pub fn clear_active_selection(&mut self) -> bool {
        let Some(session) = self.active_session_mut() else {
            return false;
        };
        session.selection.take().is_some()
    }

    pub fn clear_active_screen(&mut self) -> bool {
        let Some(session) = self.active_session_mut() else {
            return false;
        };
        session.scrollback_offset = 0;
        session.parser.set_scrollback(0);
        session.parser.process(b"\x1b[2J\x1b[3J\x1b[H");
        session.selection = None;
        true
    }

    pub fn close_pod_sessions_for_cluster(&mut self, cluster_id: Option<&str>) -> Vec<String> {
        let to_remove: Vec<String> = self
            .sessions
            .iter()
            .filter_map(|session| match &session.kind {
                TerminalSessionKind::PodExec {
                    cluster_id: cid, ..
                } if cluster_id.is_none() || cluster_id == Some(cid.as_str()) => {
                    Some(session.id.clone())
                }
                _ => None,
            })
            .collect();

        for id in &to_remove {
            self.remove_session(id);
        }
        to_remove
    }
}

pub fn compute_terminal_grid_size(width_px: f32, height_px: f32) -> (u16, u16) {
    let usable_w = (width_px - TERMINAL_VIEWPORT_PAD_X).max(0.0);
    let usable_h = (height_px - TERMINAL_VIEWPORT_PAD_Y).max(0.0);
    let cols = (usable_w / TERMINAL_CELL_WIDTH_PX)
        .floor()
        .clamp(10.0, 300.0) as u16;
    let rows = (usable_h / TERMINAL_CELL_HEIGHT_PX)
        .floor()
        .clamp(2.0, 120.0) as u16;
    (cols, rows)
}

#[cfg(test)]
#[path = "../tests/terminal.rs"]
mod tests;
