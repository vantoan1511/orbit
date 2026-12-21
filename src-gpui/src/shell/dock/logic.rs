use crate::components::ResourceDrawerTarget;
use crate::navigation::{WorkspaceTab, WorkspaceView};
#[cfg(test)]
use crate::shell::coordinator::LogBridgeApplyOutcome;
use crate::shell::coordinator::drawer_target_matches_watch_kind;
use crate::state::{TabDropPosition, WatchResourceKind, calculate_tab_drop_index};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PaneId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SplitId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDirection {
    Right,
    Down,
}

impl SplitDirection {
    pub const fn axis(self) -> SplitAxis {
        match self {
            Self::Right => SplitAxis::Horizontal,
            Self::Down => SplitAxis::Vertical,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitAxis {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneDropZone {
    Left,
    Right,
    Top,
    Bottom,
    Center,
}

impl PaneDropZone {
    pub const fn split_axis_and_side(self) -> Option<(SplitAxis, bool)> {
        match self {
            Self::Left => Some((SplitAxis::Horizontal, false)),
            Self::Right => Some((SplitAxis::Horizontal, true)),
            Self::Top => Some((SplitAxis::Vertical, false)),
            Self::Bottom => Some((SplitAxis::Vertical, true)),
            Self::Center => None,
        }
    }
}

/// Resolves which pane drop zone the pointer hovers inside a pane body rect.
/// Outer 25% edge strips split the pane; the interior moves the tab into the pane.
pub fn resolve_pane_drop_zone(
    pointer_x: f32,
    pointer_y: f32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
) -> PaneDropZone {
    if width <= 0.0 || height <= 0.0 {
        return PaneDropZone::Center;
    }
    let nx = ((pointer_x - left) / width).clamp(0.0, 1.0);
    let ny = ((pointer_y - top) / height).clamp(0.0, 1.0);

    const EDGE: f32 = 0.25;
    let dist_left = nx;
    let dist_right = 1.0 - nx;
    let dist_top = ny;
    let dist_bottom = 1.0 - ny;
    let min_dist = dist_left.min(dist_right).min(dist_top).min(dist_bottom);

    if min_dist >= EDGE {
        PaneDropZone::Center
    } else if min_dist == dist_left {
        PaneDropZone::Left
    } else if min_dist == dist_right {
        PaneDropZone::Right
    } else if min_dist == dist_top {
        PaneDropZone::Top
    } else {
        PaneDropZone::Bottom
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingSplitTarget {
    pub anchor_pane: PaneId,
    pub direction: SplitDirection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneCloseScope {
    Others,
    Right,
    All,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneLeaf {
    pub id: PaneId,
    pub tabs: Vec<WorkspaceTab>,
    pub active_index: usize,
}

impl PaneLeaf {
    pub fn active_tab(&self) -> Option<&WorkspaceTab> {
        self.tabs.get(self.active_index).or_else(|| self.tabs.first())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitNode {
    Leaf(PaneLeaf),
    Split {
        id: SplitId,
        axis: SplitAxis,
        children: Vec<SplitNode>,
    },
}

impl SplitNode {
    fn pane_count(&self) -> usize {
        match self {
            Self::Leaf(_) => 1,
            Self::Split { children, .. } => children.iter().map(Self::pane_count).sum(),
        }
    }

    fn first_pane_id(&self) -> Option<PaneId> {
        match self {
            Self::Leaf(leaf) => Some(leaf.id),
            Self::Split { children, .. } => children.iter().find_map(Self::first_pane_id),
        }
    }

    fn find_pane(&self, pane_id: PaneId) -> Option<&PaneLeaf> {
        match self {
            Self::Leaf(leaf) if leaf.id == pane_id => Some(leaf),
            Self::Leaf(_) => None,
            Self::Split { children, .. } => children.iter().find_map(|c| c.find_pane(pane_id)),
        }
    }

    fn find_pane_mut(&mut self, pane_id: PaneId) -> Option<&mut PaneLeaf> {
        match self {
            Self::Leaf(leaf) if leaf.id == pane_id => Some(leaf),
            Self::Leaf(_) => None,
            Self::Split { children, .. } => {
                children.iter_mut().find_map(|c| c.find_pane_mut(pane_id))
            }
        }
    }

    fn find_pane_of_tab(&self, tab: &WorkspaceTab) -> Option<PaneId> {
        match self {
            Self::Leaf(leaf) => leaf.tabs.contains(tab).then_some(leaf.id),
            Self::Split { children, .. } => children.iter().find_map(|c| c.find_pane_of_tab(tab)),
        }
    }

    fn collect_pane_ids(&self, out: &mut Vec<PaneId>) {
        match self {
            Self::Leaf(leaf) => out.push(leaf.id),
            Self::Split { children, .. } => {
                for child in children {
                    child.collect_pane_ids(out);
                }
            }
        }
    }

    fn collect_visible_tabs(&self, out: &mut Vec<WorkspaceTab>) {
        match self {
            Self::Leaf(leaf) => {
                if let Some(tab) = leaf.active_tab() {
                    out.push(tab.clone());
                }
            }
            Self::Split { children, .. } => {
                for child in children {
                    child.collect_visible_tabs(out);
                }
            }
        }
    }

    fn collect_all_tabs(&self, out: &mut Vec<WorkspaceTab>) {
        match self {
            Self::Leaf(leaf) => out.extend(leaf.tabs.iter().cloned()),
            Self::Split { children, .. } => {
                for child in children {
                    child.collect_all_tabs(out);
                }
            }
        }
    }

    /// Inserts `new_leaf` immediately before or after `anchor_pane`, flattening
    /// into an existing same-axis parent `Split` or wrapping `anchor_pane` otherwise.
    fn insert_split_relative(
        self,
        anchor_pane: PaneId,
        axis: SplitAxis,
        insert_after: bool,
        new_leaf: PaneLeaf,
        next_split_id: &mut u64,
    ) -> Result<Self, (Self, PaneLeaf)> {
        match self {
            Self::Leaf(leaf) if leaf.id == anchor_pane => {
                let split_id = alloc_split_id(next_split_id);
                let children = if insert_after {
                    vec![Self::Leaf(leaf), Self::Leaf(new_leaf)]
                } else {
                    vec![Self::Leaf(new_leaf), Self::Leaf(leaf)]
                };
                Ok(Self::Split {
                    id: split_id,
                    axis,
                    children,
                })
            }
            Self::Leaf(leaf) => Err((Self::Leaf(leaf), new_leaf)),
            Self::Split {
                id,
                axis: node_axis,
                children,
            } => {
                let mut updated = Vec::with_capacity(children.len() + 1);
                let mut pending = Some(new_leaf);
                let mut inserted = false;

                for child in children {
                    if !inserted
                        && let Some(leaf_to_insert) = pending.take()
                    {
                        let is_direct_anchor = matches!(&child, Self::Leaf(l) if l.id == anchor_pane);
                        if is_direct_anchor && node_axis == axis {
                            if insert_after {
                                updated.push(child);
                                updated.push(Self::Leaf(leaf_to_insert));
                            } else {
                                updated.push(Self::Leaf(leaf_to_insert));
                                updated.push(child);
                            }
                            inserted = true;
                            continue;
                        }
                        match child.insert_split_relative(
                            anchor_pane,
                            axis,
                            insert_after,
                            leaf_to_insert,
                            next_split_id,
                        ) {
                            Ok(replaced) => {
                                updated.push(replaced);
                                inserted = true;
                            }
                            Err((original, returned)) => {
                                updated.push(original);
                                pending = Some(returned);
                            }
                        }
                    } else {
                        updated.push(child);
                    }
                }

                let rebuilt = Self::Split {
                    id,
                    axis: node_axis,
                    children: updated,
                };
                if inserted {
                    Ok(rebuilt)
                } else if let Some(returned) = pending {
                    Err((rebuilt, returned))
                } else {
                    Ok(rebuilt)
                }
            }
        }
    }

    fn remove_tab(self, tab: &WorkspaceTab) -> (Option<Self>, bool) {
        match self {
            Self::Leaf(mut leaf) => {
                let Some(pos) = leaf.tabs.iter().position(|t| t == tab) else {
                    return (Some(Self::Leaf(leaf)), false);
                };
                leaf.tabs.remove(pos);
                if leaf.tabs.is_empty() {
                    return (None, true);
                }
                if pos < leaf.active_index || leaf.active_index >= leaf.tabs.len() {
                    leaf.active_index = leaf.active_index.saturating_sub(1).min(leaf.tabs.len() - 1);
                }
                (Some(Self::Leaf(leaf)), true)
            }
            Self::Split { id, axis, children } => {
                let mut changed = false;
                let mut remaining = Vec::with_capacity(children.len());
                for child in children {
                    if changed {
                        remaining.push(child);
                        continue;
                    }
                    let (next_child, child_changed) = child.remove_tab(tab);
                    changed |= child_changed;
                    match next_child {
                        Some(Self::Split {
                            axis: child_axis,
                            children: grand_children,
                            ..
                        }) if child_axis == axis => remaining.extend(grand_children),
                        Some(node) => remaining.push(node),
                        None => {}
                    }
                }
                let node = match remaining.len() {
                    0 => None,
                    1 => remaining.into_iter().next(),
                    _ => Some(Self::Split {
                        id,
                        axis,
                        children: remaining,
                    }),
                };
                (node, changed)
            }
        }
    }
}

fn alloc_pane_id(counter: &mut u64) -> PaneId {
    let id = *counter;
    *counter = counter.wrapping_add(1);
    PaneId(id)
}

fn alloc_split_id(counter: &mut u64) -> SplitId {
    let id = *counter;
    *counter = counter.wrapping_add(1);
    SplitId(id)
}

#[derive(Debug, Clone)]
pub struct SplitTree {
    root: Option<SplitNode>,
    next_pane_id: u64,
    next_split_id: u64,
}

impl Default for SplitTree {
    fn default() -> Self {
        Self::new()
    }
}

impl SplitTree {
    pub const fn new() -> Self {
        Self {
            root: None,
            next_pane_id: 1,
            next_split_id: 1,
        }
    }

    pub fn from_tabs(initial_tabs: &[WorkspaceTab], active_tab: Option<&WorkspaceTab>) -> Self {
        let mut tree = Self::new();
        if initial_tabs.is_empty() {
            return tree;
        }
        let mut deduped = Vec::with_capacity(initial_tabs.len());
        for tab in initial_tabs {
            if !deduped.contains(tab) {
                deduped.push(tab.clone());
            }
        }
        let active_index = active_tab
            .and_then(|active| deduped.iter().position(|t| t == active))
            .unwrap_or(0);
        let pane_id = alloc_pane_id(&mut tree.next_pane_id);
        tree.root = Some(SplitNode::Leaf(PaneLeaf {
            id: pane_id,
            tabs: deduped,
            active_index,
        }));
        tree
    }

    pub fn root(&self) -> Option<&SplitNode> {
        self.root.as_ref()
    }

    pub fn pane_count(&self) -> usize {
        self.root.as_ref().map_or(0, SplitNode::pane_count)
    }

    pub fn first_pane_id(&self) -> Option<PaneId> {
        self.root.as_ref().and_then(SplitNode::first_pane_id)
    }

    pub fn pane_ids(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            root.collect_pane_ids(&mut out);
        }
        out
    }

    pub fn find_pane(&self, pane_id: PaneId) -> Option<&PaneLeaf> {
        self.root.as_ref().and_then(|r| r.find_pane(pane_id))
    }

    pub fn find_pane_of_tab(&self, tab: &WorkspaceTab) -> Option<PaneId> {
        self.root.as_ref().and_then(|r| r.find_pane_of_tab(tab))
    }

    pub fn reconcile_focused_pane(&self, current: Option<PaneId>) -> Option<PaneId> {
        if let Some(pane_id) = current
            && self
                .find_pane(pane_id)
                .is_some_and(|leaf| !leaf.tabs.is_empty())
        {
            return Some(pane_id);
        }
        self.first_pane_id()
    }

    pub fn can_split_pane(&self, pane_id: PaneId) -> bool {
        self.find_pane(pane_id)
            .is_some_and(|leaf| leaf.tabs.len() >= 2)
    }

    pub fn select_tab(&mut self, tab: &WorkspaceTab) -> Option<PaneId> {
        let pane_id = self.find_pane_of_tab(tab)?;
        let leaf = self.root.as_mut()?.find_pane_mut(pane_id)?;
        if let Some(idx) = leaf.tabs.iter().position(|t| t == tab) {
            leaf.active_index = idx;
        }
        Some(pane_id)
    }

    pub fn add_tab_to_pane(&mut self, pane_id: Option<PaneId>, tab: WorkspaceTab) -> PaneId {
        if let Some(existing_pane) = self.select_tab(&tab) {
            return existing_pane;
        }

        let target_pane = self.reconcile_focused_pane(pane_id);
        if let Some(target_id) = target_pane
            && let Some(leaf) = self.root.as_mut().and_then(|r| r.find_pane_mut(target_id))
        {
            leaf.tabs.push(tab);
            leaf.active_index = leaf.tabs.len() - 1;
            return target_id;
        }

        let new_id = alloc_pane_id(&mut self.next_pane_id);
        self.root = Some(SplitNode::Leaf(PaneLeaf {
            id: new_id,
            tabs: vec![tab],
            active_index: 0,
        }));
        new_id
    }

    pub fn split_pane_moving_active(
        &mut self,
        pane_id: PaneId,
        direction: SplitDirection,
    ) -> Option<PaneId> {
        let moved_tab = {
            let leaf = self.root.as_mut()?.find_pane_mut(pane_id)?;
            if leaf.tabs.len() < 2 {
                return None;
            }
            let active_idx = leaf.active_index.min(leaf.tabs.len() - 1);
            let tab = leaf.tabs.remove(active_idx);
            if leaf.active_index >= leaf.tabs.len() {
                leaf.active_index = leaf.tabs.len() - 1;
            }
            tab
        };

        let new_pane_id = alloc_pane_id(&mut self.next_pane_id);
        let new_leaf = PaneLeaf {
            id: new_pane_id,
            tabs: vec![moved_tab],
            active_index: 0,
        };
        let root = self.root.take()?;
        match root.insert_split_relative(
            pane_id,
            direction.axis(),
            true,
            new_leaf,
            &mut self.next_split_id,
        ) {
            Ok(updated) => {
                self.root = Some(updated);
                Some(new_pane_id)
            }
            Err((original, _)) => {
                self.root = Some(original);
                None
            }
        }
    }

    pub fn split_pane_with_new_tab(
        &mut self,
        anchor_pane: PaneId,
        direction: SplitDirection,
        tab: WorkspaceTab,
    ) -> PaneId {
        if let Some(existing_pane) = self.select_tab(&tab) {
            return existing_pane;
        }

        let Some(root) = self.root.take() else {
            return self.add_tab_to_pane(None, tab);
        };
        let new_pane_id = alloc_pane_id(&mut self.next_pane_id);
        let new_leaf = PaneLeaf {
            id: new_pane_id,
            tabs: vec![tab],
            active_index: 0,
        };

        match root.insert_split_relative(
            anchor_pane,
            direction.axis(),
            true,
            new_leaf,
            &mut self.next_split_id,
        ) {
            Ok(updated) => {
                self.root = Some(updated);
                new_pane_id
            }
            Err((original, returned_leaf)) => {
                self.root = Some(original);
                if let Some(fallback_tab) = returned_leaf.tabs.into_iter().next() {
                    self.add_tab_to_pane(None, fallback_tab)
                } else {
                    self.first_pane_id().unwrap_or(new_pane_id)
                }
            }
        }
    }

    pub fn can_drop_tab_on_pane(
        &self,
        tab: &WorkspaceTab,
        target_pane: PaneId,
        zone: PaneDropZone,
    ) -> bool {
        let Some(target_leaf) = self.find_pane(target_pane) else {
            return false;
        };
        let Some(source_pane) = self.find_pane_of_tab(tab) else {
            return false;
        };
        if source_pane == target_pane {
            if zone == PaneDropZone::Center {
                return false;
            }
            return target_leaf.tabs.len() >= 2;
        }
        true
    }

    pub fn move_tab_to_pane_zone(
        &mut self,
        tab: &WorkspaceTab,
        target_pane: PaneId,
        zone: PaneDropZone,
    ) -> Option<PaneId> {
        if !self.can_drop_tab_on_pane(tab, target_pane, zone) {
            return None;
        }

        if zone == PaneDropZone::Center {
            self.remove_tab(tab);
            return Some(self.add_tab_to_pane(Some(target_pane), tab.clone()));
        }

        let (axis, insert_after) = zone.split_axis_and_side()?;
        self.remove_tab(tab);

        let Some(root) = self.root.take() else {
            return Some(self.add_tab_to_pane(None, tab.clone()));
        };
        let new_pane_id = alloc_pane_id(&mut self.next_pane_id);
        let new_leaf = PaneLeaf {
            id: new_pane_id,
            tabs: vec![tab.clone()],
            active_index: 0,
        };
        match root.insert_split_relative(
            target_pane,
            axis,
            insert_after,
            new_leaf,
            &mut self.next_split_id,
        ) {
            Ok(updated) => {
                self.root = Some(updated);
                Some(new_pane_id)
            }
            Err((original, returned_leaf)) => {
                self.root = Some(original);
                if let Some(fallback_tab) = returned_leaf.tabs.into_iter().next() {
                    Some(self.add_tab_to_pane(None, fallback_tab))
                } else {
                    self.first_pane_id()
                }
            }
        }
    }

    pub fn remove_tab(&mut self, tab: &WorkspaceTab) -> bool {
        let Some(root) = self.root.take() else {
            return false;
        };
        let (next_root, changed) = root.remove_tab(tab);
        self.root = next_root;
        changed
    }

    pub fn reorder_tab_in_pane(
        &mut self,
        pane_id: PaneId,
        from_idx: usize,
        hover_idx: usize,
        pos: TabDropPosition,
    ) -> bool {
        let Some(leaf) = self.root.as_mut().and_then(|r| r.find_pane_mut(pane_id)) else {
            return false;
        };
        let len = leaf.tabs.len();
        if from_idx >= len || hover_idx >= len {
            return false;
        }
        let to_idx = calculate_tab_drop_index(from_idx, hover_idx, pos);
        if to_idx == from_idx || to_idx >= len {
            return false;
        }
        let active_tab = leaf.active_tab().cloned();
        let moved = leaf.tabs.remove(from_idx);
        leaf.tabs.insert(to_idx, moved);
        if let Some(active) = active_tab
            && let Some(new_active) = leaf.tabs.iter().position(|t| *t == active)
        {
            leaf.active_index = new_active;
        }
        true
    }

    pub fn visible_tabs(&self) -> Vec<WorkspaceTab> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            root.collect_visible_tabs(&mut out);
        }
        out
    }

    pub fn visible_views(&self) -> Vec<WorkspaceView> {
        let mut views = Vec::new();
        for tab in self.visible_tabs() {
            if let WorkspaceTab::View(view) = tab
                && !views.contains(&view)
            {
                views.push(view);
            }
        }
        views
    }

    pub fn all_tabs_in_tree_order(&self) -> Vec<WorkspaceTab> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            root.collect_all_tabs(&mut out);
        }
        out
    }

    pub fn close_targets_for_scope(
        &self,
        pane_id: PaneId,
        target_tab: &WorkspaceTab,
        scope: PaneCloseScope,
    ) -> Vec<WorkspaceTab> {
        let Some(leaf) = self.find_pane(pane_id) else {
            return Vec::new();
        };
        match scope {
            PaneCloseScope::Others => leaf
                .tabs
                .iter()
                .filter(|tab| *tab != target_tab)
                .cloned()
                .collect(),
            PaneCloseScope::Right => {
                let Some(idx) = leaf.tabs.iter().position(|tab| tab == target_tab) else {
                    return Vec::new();
                };
                leaf.tabs.iter().skip(idx + 1).cloned().collect()
            }
            PaneCloseScope::All => leaf.tabs.clone(),
        }
    }
}

#[cfg(test)]
pub fn log_event_affects_visible_tabs(
    visible_tabs: &[WorkspaceTab],
    outcome: &LogBridgeApplyOutcome,
) -> bool {
    let Some(ref target) = outcome.updated_target else {
        return false;
    };
    visible_tabs
        .iter()
        .any(|tab| matches!(tab, WorkspaceTab::Logs(active) if active == target))
}

pub fn watch_update_affects_visible_views(
    visible_views: &[WorkspaceView],
    updated_kind: WatchResourceKind,
    drawer_target: Option<&ResourceDrawerTarget>,
) -> bool {
    updated_kind == WatchResourceKind::Namespaces
        || visible_views.contains(&updated_kind.workspace_view())
        || drawer_target.is_some_and(|target| drawer_target_matches_watch_kind(target, updated_kind))
}
