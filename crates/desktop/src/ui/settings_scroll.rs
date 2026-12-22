use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Div, Element, ElementId, Entity, FocusHandle, Focusable, Global,
    GlobalElementId, InspectorElementId, InteractiveElement, IntoElement, LayoutId, ParentElement,
    Pixels, Point, ScrollHandle, Stateful, Styled, Window, canvas, point, px,
};
use gpui_component::input::InputState;

use crate::pages::SettingsTab;
use crate::theme;

const MARGIN: f32 = 16.0;

#[derive(Default)]
struct FocusRegistry {
    page: Option<SettingsTab>,
    drawing: bool,
    handles: HashMap<(ElementId, usize), FocusHandle>,
    seen: HashMap<ElementId, usize>,
}

impl Global for FocusRegistry {}

pub(super) fn begin_page(tab: SettingsTab, cx: &mut App) {
    orbist_trace::skip!("Resets per-page tab stop disambiguation and prunes on page change");
    let registry = cx.default_global::<FocusRegistry>();
    if registry.page != Some(tab) {
        registry.handles.clear();
        registry.page = Some(tab);
    }
    registry.drawing = true;
    registry.seen.clear();
}

pub(super) fn end_page(cx: &mut App) {
    orbist_trace::skip!("Prunes focus handles for collapsed or removed controls");
    let registry = cx.default_global::<FocusRegistry>();
    registry
        .handles
        .retain(|(id, index), _| registry.seen.get(id).is_some_and(|count| index < count));
    registry.drawing = false;
    registry.seen.clear();
}

pub(super) fn clear_page(cx: &mut App) {
    orbist_trace::skip!("Drops cached settings focus handles when closing settings");
    let registry = cx.default_global::<FocusRegistry>();
    registry.page = None;
    registry.drawing = false;
    registry.handles.clear();
    registry.seen.clear();
}

pub(super) fn tab_stop_handle(id: &ElementId, cx: &mut App) -> FocusHandle {
    orbist_trace::skip!("Pure UI focus handle lookup disambiguated per occurrence on a page");
    let registry = cx.default_global::<FocusRegistry>();
    let count = registry.seen.entry(id.clone()).or_default();
    let key = (id.clone(), *count);
    *count += 1;
    if let Some(handle) = registry.handles.get(&key) {
        return handle.clone();
    }
    let handle = cx.focus_handle().tab_stop(true);
    cx.default_global::<FocusRegistry>()
        .handles
        .insert(key, handle.clone());
    handle
}

pub(super) fn reveal_probe(handle: FocusHandle) -> impl IntoElement {
    orbist_trace::skip!("Zero-layout probe requesting autoscroll when focused");
    canvas(
        move |bounds, window, cx| {
            if handle.contains_focused(window, cx) {
                window.request_autoscroll(bounds);
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .size_full()
}

pub(super) fn reveal_input(state: Entity<InputState>) -> impl IntoElement {
    orbist_trace::skip!("Zero-layout probe requesting autoscroll when an input is focused");
    canvas(
        move |bounds, window, cx| {
            if state.focus_handle(cx).is_focused(window) {
                window.request_autoscroll(bounds);
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .size_full()
}

pub(super) fn reveal_tab_stop(
    el: Stateful<Div>,
    id: impl Into<ElementId>,
    cx: &mut App,
) -> Stateful<Div> {
    orbist_trace::skip!("Attaches stable tab stop handle and autoscroll probe");
    if !cx.default_global::<FocusRegistry>().drawing {
        return el;
    }
    let handle = tab_stop_handle(&id.into(), cx);
    el.track_focus(&handle)
        .focus(|style| style.border_2().border_color(theme::accent()))
        .child(reveal_probe(handle))
}

pub(super) fn scroll_into_view(
    scroll: &ScrollHandle,
    bounds: Bounds<Pixels>,
) -> Option<Point<Pixels>> {
    orbist_trace::skip!("Pure vertical scroll offset calculation for Tab navigation");
    let viewport = scroll.bounds();
    if viewport.size.height <= px(0.0) {
        return None;
    }
    if bounds.top() >= viewport.top() && bounds.bottom() <= viewport.bottom() {
        return None;
    }
    let margin = px(MARGIN);
    let delta = if bounds.size.height > viewport.size.height {
        viewport.top() - bounds.top()
    } else if bounds.top() < viewport.top() {
        (viewport.top() + margin) - bounds.top()
    } else {
        (viewport.bottom() - margin) - bounds.bottom()
    };
    let current = scroll.offset();
    let unclamped = (current.y + delta).min(px(0.0));
    let max_y = scroll.max_offset().y.max(px(0.0));
    let next_y = if max_y > px(0.0) {
        unclamped.max(-max_y)
    } else {
        unclamped
    };
    (next_y != current.y).then_some(point(current.x, next_y))
}

pub(super) struct RevealHost {
    scroll: ScrollHandle,
    pending: Rc<Cell<bool>>,
    child: AnyElement,
}

pub(super) fn reveal_host(
    scroll: ScrollHandle,
    pending: Rc<Cell<bool>>,
    child: impl IntoElement,
) -> impl IntoElement {
    orbist_trace::skip!("Wraps settings scroll content to reveal Tab-focused controls");
    RevealHost {
        scroll,
        pending,
        child: child.into_any_element(),
    }
}

impl Element for RevealHost {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        orbist_trace::skip!("RevealHost carries no element id");
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        orbist_trace::skip!("RevealHost delegates source location to its child");
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        orbist_trace::skip!("Delegates layout to settings scroll body");
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        orbist_trace::skip!("Scrolls the focused settings control into view after Tab");
        let _ = window.take_autoscroll();
        let _ = self.child.prepaint(window, cx);
        if self.pending.replace(false)
            && let Some(bounds) = window.take_autoscroll()
            && let Some(next) = scroll_into_view(&self.scroll, bounds)
        {
            self.scroll.set_offset(next);
            window.refresh();
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        orbist_trace::skip!("Delegates paint to settings scroll body");
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn controls_outside_settings_keep_their_own_focus(cx: &mut gpui::TestAppContext) {
        let id = ElementId::from("Reset");
        cx.update(|cx| {
            for _frame in 0..3 {
                let _button = reveal_tab_stop(gpui::div().id(id.clone()), id.clone(), cx);
            }
            let registry = cx.default_global::<FocusRegistry>();
            assert!(registry.handles.is_empty());
            assert!(registry.seen.is_empty());
            begin_page(SettingsTab::Devices, cx);
            let _button = reveal_tab_stop(gpui::div().id(id.clone()), id.clone(), cx);
            end_page(cx);
            assert_eq!(cx.default_global::<FocusRegistry>().handles.len(), 1);
        });
    }

    #[gpui::test]
    fn duplicate_labels_get_distinct_handles_and_prune_with_page(cx: &mut gpui::TestAppContext) {
        let (first, second, third) = cx.update(|cx| {
            begin_page(SettingsTab::Devices, cx);
            let a = tab_stop_handle(&ElementId::from("Reset"), cx);
            let b = tab_stop_handle(&ElementId::from("Reset"), cx);
            end_page(cx);
            assert_eq!(cx.default_global::<FocusRegistry>().handles.len(), 2);
            begin_page(SettingsTab::Devices, cx);
            let c = tab_stop_handle(&ElementId::from("Reset"), cx);
            end_page(cx);
            assert_eq!(cx.default_global::<FocusRegistry>().handles.len(), 1);
            begin_page(SettingsTab::Devices, cx);
            end_page(cx);
            assert!(cx.default_global::<FocusRegistry>().handles.is_empty());
            tab_stop_handle(&ElementId::from("Reset"), cx);
            begin_page(SettingsTab::Appearance, cx);
            assert!(cx.default_global::<FocusRegistry>().handles.is_empty());
            end_page(cx);
            (a, b, c)
        });
        assert_ne!(first, second);
        assert_eq!(first, third);
    }
}
