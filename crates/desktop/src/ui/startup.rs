use std::path::PathBuf;

use gpui::{
    Context, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render, Role,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use orbist_store::recovery::OpenFailure;

use super::{
    common::{button, control},
    views::blocked_copy,
};
use crate::{live, theme};

pub struct Startup {
    pub folder: PathBuf,
    pub failure: OpenFailure,
    pub focus: FocusHandle,
    pub error: Option<String>,
}

impl Render for Startup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        orbist_trace::skip!("Renders startup errors before a desktop workspace can be opened");
        let (title, lead) = blocked_copy(self.failure);
        let action = |id: &'static str, label: &'static str| {
            button(id, label)
                .px(px(14.))
                .py(px(10.))
                .bg(theme::accent_fill())
                .text_color(theme::accent())
                .child(label)
        };
        let mut actions = div().flex().flex_wrap().gap(px(10.));
        if self.failure == OpenFailure::Locked && live::running_window_available(&self.folder) {
            actions = actions.child(
                action("show-owner", tr!("Show the running Orbist")).on_click(cx.listener(
                    |view, _, _, cx| match live::show_running_window(&view.folder) {
                        Ok(()) => cx.quit(),
                        Err(error) => {
                            view.error = Some(error.to_string());
                            cx.notify();
                        }
                    },
                )),
            );
        }
        if self.failure == OpenFailure::Permission && std::fs::read_dir(&self.folder).is_ok() {
            actions = actions.child(action("show-folder", tr!("Open data folder")).on_click(
                cx.listener(|view, _, _, cx| {
                    view.error = orbist_engine::execution::open_folder(&view.folder)
                        .err()
                        .map(|error| error.to_string());
                    cx.notify();
                }),
            ));
        }
        let retry = if self.failure == OpenFailure::MissingFolder {
            tr!("Create data folder")
        } else {
            tr!("Try again")
        };
        actions = actions.child(action("retry-open", retry).on_click(cx.listener(
            |view, _, _, cx| {
                if view.failure == OpenFailure::MissingFolder
                    && let Err(error) = live::create_data_folder(&view.folder)
                {
                    view.failure = OpenFailure::from_io(&error);
                    view.error = Some(error.to_string());
                    cx.notify();
                    return;
                }
                cx.restart();
            },
        )));
        div()
            .size_full()
            .bg(theme::void())
            .text_color(theme::text())
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(560.))
                    .max_w_full()
                    .p(px(24.))
                    .rounded(px(16.))
                    .bg(theme::surface())
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        control("startup-title", Role::Heading, title)
                            .track_focus(&self.focus)
                            .tab_stop(true)
                            .text_size(px(20.))
                            .child(title),
                    )
                    .child(
                        control("startup-reason", Role::Alert, format!("{title}. {lead}"))
                            .child(lead),
                    )
                    .child(self.folder.display().to_string())
                    .child(actions)
                    .children(self.error.clone()),
            )
    }
}
