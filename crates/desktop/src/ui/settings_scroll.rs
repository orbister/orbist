use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Div, Element, ElementId, Entity, FocusHandle, Focusable, Global,
    GlobalElementId, InspectorElementId, InteractiveElement, IntoElement, LayoutId, ParentElement,
    Pixels, Point, ScrollHandle, Stateful, Styled, Window, canvas, point, px,
};
use gpui_component::input::InputState;

use crate::theme;

const MARGIN: f32 = 16.0;

#[derive(Default)]
struct FocusRegistry {
    handles: HashMap<ElementId, FocusHandle>,
}

impl Global for FocusRegistry {}

pub(super) fn tab_stop_handle(id: &ElementId, cx: &mut App) -> FocusHandle {
    orbist_trace::skip!("Pure UI focus handle lookup for settings scroll reveal");
    if let Some(handle) = cx
        .default_global::<FocusRegistry>()
        .handles
        .get(id)
        .cloned()
    {
        return handle;
    }
    let handle = cx.focus_handle().tab_stop(true);
    cx.default_global::<FocusRegistry>()
        .handles
        .insert(id.clone(), handle.clone());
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
) -> RevealHost {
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
