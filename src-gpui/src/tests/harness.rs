use std::cell::RefCell;

use gpui::{
    AnyWindowHandle, App, Bounds, Element, ElementId, Entity, GlobalElementId, InspectorElementId,
    Keystroke, LayoutId, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    PlatformInput, Render, Window, WindowOptions,
};

/// Opens a GPUI test window and returns both its [`AnyWindowHandle`] and root [`Entity`].
pub fn open_test_window<V: Render + 'static>(
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> gpui::Result<(AnyWindowHandle, Entity<V>)> {
    let handle = cx.open_window(options, build)?;
    let entity = handle.entity(cx)?;
    Ok((*handle, entity))
}

#[derive(Clone, Debug)]
struct RecordedTestNode {
    id: Option<ElementId>,
    label: Option<String>,
    bounds: Bounds<Pixels>,
}

thread_local! {
    static TEST_NODES: RefCell<Vec<RecordedTestNode>> = const { RefCell::new(Vec::new()) };
}

fn clear_recorded_nodes() {
    TEST_NODES.with(|nodes| nodes.borrow_mut().clear());
}

fn record_node(id: Option<ElementId>, label: Option<String>, bounds: Bounds<Pixels>) {
    TEST_NODES.with(|nodes| {
        nodes.borrow_mut().push(RecordedTestNode { id, label, bounds });
    });
}

/// Handle to an element located in the latest rendered test frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TestElementHandle {
    bounds: Bounds<Pixels>,
}

impl TestElementHandle {
    /// Returns the painted window-space bounds of the located element.
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }
}

/// Wrapper [`Element`] that records its inner element's `ElementId`, optional label, and
/// painted bounds during `prepaint` for [`TestQueryExt`] lookups.
pub struct TestSupportElement<E: Element> {
    inner: E,
    label: Option<String>,
}

impl<E: Element> TestSupportElement<E> {
    /// Attaches an accessible label searchable via [`TestWindowExt::try_find_by_label`].
    pub fn test_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Idempotent chain terminator matching the legacy `.test_support()` idiom.
    pub fn test_support(self) -> Self {
        self
    }
}

impl<E: Element> Element for TestSupportElement<E> {
    type RequestLayoutState = E::RequestLayoutState;
    type PrepaintState = E::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        self.inner.id()
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        self.inner.source_location()
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.inner.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let state = self
            .inner
            .prepaint(id, inspector_id, bounds, request_layout, window, cx);
        record_node(self.inner.id(), self.label.clone(), bounds);
        state
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inner
            .paint(id, inspector_id, bounds, request_layout, prepaint, window, cx);
    }
}

/// Extension trait allowing any GPUI [`Element`] to opt into test-frame bounds and label capture.
pub trait TestSupportExt: Element + Sized {
    fn test_support(self) -> TestSupportElement<Self> {
        TestSupportElement {
            inner: self,
            label: None,
        }
    }

    fn test_label(self, label: impl Into<String>) -> TestSupportElement<Self> {
        TestSupportElement {
            inner: self,
            label: Some(label.into()),
        }
    }
}

impl<E: Element> TestSupportExt for E {}

/// Combined window rendering, element query, click, and input helpers for GPUI headless tests.
pub trait TestWindowExt {
    fn render_frame(&mut self, cx: &mut App);
    fn try_find(&self, id: impl Into<ElementId>) -> Option<TestElementHandle>;
    fn find(&self, id: impl Into<ElementId>) -> TestElementHandle;
    fn try_find_by_label(&self, label: &str) -> Option<TestElementHandle>;
    fn click(&mut self, id: impl Into<ElementId>, cx: &mut App);
    fn input(&mut self, text: &str, cx: &mut App);
    fn key_down(&mut self, key: &str, repeat: bool, cx: &mut App);
}

impl TestWindowExt for Window {
    fn render_frame(&mut self, cx: &mut App) {
        clear_recorded_nodes();
        let _ = self.draw(cx);
    }

    fn try_find(&self, id: impl Into<ElementId>) -> Option<TestElementHandle> {
        let target: ElementId = id.into();
        TEST_NODES.with(|nodes| {
            nodes
                .borrow()
                .iter()
                .rev()
                .find(|node| node.id.as_ref() == Some(&target))
                .map(|node| TestElementHandle {
                    bounds: node.bounds,
                })
        })
    }

    fn find(&self, id: impl Into<ElementId>) -> TestElementHandle {
        let target: ElementId = id.into();
        if let Some(found) = self.try_find(target.clone()) {
            return found;
        }
        let recorded: Vec<String> = TEST_NODES.with(|nodes| {
            nodes
                .borrow()
                .iter()
                .filter_map(|n| n.id.as_ref().map(|i| format!("{i:?}")))
                .collect()
        });
        panic!(
            "TestWindowExt::find could not locate element {target:?}; recorded IDs: {recorded:?}"
        );
    }

    fn try_find_by_label(&self, label: &str) -> Option<TestElementHandle> {
        TEST_NODES.with(|nodes| {
            nodes
                .borrow()
                .iter()
                .rev()
                .find(|node| node.label.as_deref() == Some(label))
                .map(|node| TestElementHandle {
                    bounds: node.bounds,
                })
        })
    }

    fn click(&mut self, id: impl Into<ElementId>, cx: &mut App) {
        let handle = self.find(id);
        let center = handle.bounds.center();
        let _ = self.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: center,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
        let _ = self.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: center,
                modifiers: Modifiers::default(),
                click_count: 1,
            }),
            cx,
        );
    }

    fn input(&mut self, text: &str, cx: &mut App) {
        for ch in text.chars() {
            let s = ch.to_string();
            let ks = Keystroke {
                modifiers: Modifiers::default(),
                key: s.clone(),
                key_char: Some(s),
            };
            self.dispatch_keystroke(ks, cx);
        }
    }

    fn key_down(&mut self, key: &str, _repeat: bool, cx: &mut App) {
        let mut modifiers = Modifiers::default();
        let mut parts: Vec<&str> = key.split('-').collect();
        let base_key = parts.pop().unwrap_or(key).to_lowercase();
        for part in parts {
            match part.to_lowercase().as_str() {
                "ctrl" | "control" => modifiers.control = true,
                "shift" => modifiers.shift = true,
                "alt" | "option" => modifiers.alt = true,
                "cmd" | "super" | "platform" => modifiers.platform = true,
                _ => {}
            }
        }
        let key_char = if base_key.chars().count() == 1 && !modifiers.control && !modifiers.platform
        {
            Some(base_key.clone())
        } else {
            None
        };
        let ks = Keystroke {
            modifiers,
            key: base_key,
            key_char,
        };
        self.dispatch_keystroke(ks, cx);
    }
}
