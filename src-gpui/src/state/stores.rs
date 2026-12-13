use gpui::{Context, EventEmitter};

use crate::navigation::{LogsTabTarget, WorkspaceTab};
use crate::state::{TerminalPanelState, WatchResourceKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalEvent {
    VisibilityOrCountChanged,
    OutputOrResizeChanged,
}

pub struct TerminalStore {
    pub state: TerminalPanelState,
}

impl TerminalStore {
    pub fn new() -> Self {
        Self {
            state: TerminalPanelState::default(),
        }
    }

    pub fn emit_visibility_or_count_changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(TerminalEvent::VisibilityOrCountChanged);
        cx.notify();
    }

    pub fn emit_output_or_resize_changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(TerminalEvent::OutputOrResizeChanged);
        cx.notify();
    }
}

impl Default for TerminalStore {
    fn default() -> Self {
        Self::new()
    }
}

impl EventEmitter<TerminalEvent> for TerminalStore {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerEvent {
    ContentChanged,
}

#[derive(Default)]
pub struct DrawerStore;

impl DrawerStore {
    pub fn new() -> Self {
        Self
    }

    pub fn emit_content_changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(DrawerEvent::ContentChanged);
        cx.notify();
    }
}

impl EventEmitter<DrawerEvent> for DrawerStore {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchFilterEvent {
    TabChanged(WorkspaceTab),
}

#[derive(Default)]
pub struct SearchFilterStore;

impl SearchFilterStore {
    pub fn new() -> Self {
        Self
    }

    pub fn emit_tab_changed(&mut self, tab: WorkspaceTab, cx: &mut Context<Self>) {
        cx.emit(SearchFilterEvent::TabChanged(tab));
        cx.notify();
    }
}

impl EventEmitter<SearchFilterEvent> for SearchFilterStore {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourcesEvent {
    WatchUpdated {
        kind: WatchResourceKind,
        namespaces_changed: bool,
    },
    LogLinesUpdated {
        target: LogsTabTarget,
    },
}

#[derive(Default)]
pub struct ResourcesStore;

impl ResourcesStore {
    pub fn new() -> Self {
        Self
    }

    pub fn emit_watch_updated(
        &mut self,
        kind: WatchResourceKind,
        namespaces_changed: bool,
        cx: &mut Context<Self>,
    ) {
        cx.emit(ResourcesEvent::WatchUpdated {
            kind,
            namespaces_changed,
        });
        cx.notify();
    }

    pub fn emit_log_lines_updated(&mut self, target: LogsTabTarget, cx: &mut Context<Self>) {
        cx.emit(ResourcesEvent::LogLinesUpdated { target });
        cx.notify();
    }
}

impl EventEmitter<ResourcesEvent> for ResourcesStore {}
