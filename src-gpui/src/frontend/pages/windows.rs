//! The Windows page: the processes that own a visible window.
//!
//! This is the first step of the window-manager feature; the list is read-only
//! until window actions are ported from winsnap.

use super::*;

impl Desktop {
    pub(in crate::frontend) fn windows_page(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(snapshot) = self.snapshot.clone() else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(argus_core::tr!("shell.loadingProcesses"))
                .into_any_element();
        };
        let owners = argus_core::app_windows::owners();
        let mut processes: Vec<&argus_core::ProcessRow> = snapshot
            .processes
            .iter()
            .filter(|process| owners.contains(&process.pid))
            .collect();
        processes.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.pid.cmp(&b.pid))
        });

        let p = self.nav.palette;
        let mut rows = div()
            .id("windows-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for process in processes {
            rows = rows.child(self.window_row(process));
        }

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .px(px(24.))
            .pt(px(16.))
            .pb(px(24.))
            .child(
                div()
                    .text_size(theme::font(20.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(label("shell.page.windows")),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(8.))
                    .bg(p.layer)
                    .border_1()
                    .border_color(p.stroke)
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .h(px(30.))
                            .px(px(10.))
                            .gap_3()
                            .text_size(theme::font(12.))
                            .text_color(p.muted)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(label("processes.column.name.label")),
                            )
                            .child(
                                div()
                                    .w(px(72.))
                                    .flex_shrink_0()
                                    .child(label("processes.column.pid.label")),
                            ),
                    )
                    .child(rows),
            )
            .into_any_element()
    }

    fn window_row(&self, process: &argus_core::ProcessRow) -> AnyElement {
        let p = self.nav.palette;
        let window_icon = process.icon.and_then(|id| self.process_image(id));
        let leading = match window_icon {
            Some(image) => img(image)
                .w(px(16.))
                .h(px(16.))
                .flex_shrink_0()
                .into_any_element(),
            None => icon("AppIcon", p.muted).size(px(16.)).into_any_element(),
        };
        div()
            .id(SharedString::from(format!("window-row-{}", process.pid)))
            .flex()
            .flex_row()
            .items_center()
            .h(px(30.))
            .px(px(10.))
            .gap_3()
            .hover(move |row| row.bg(p.hover))
            .child(leading)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::font(13.))
                    .child(process.name.to_string()),
            )
            .child(
                div()
                    .w(px(72.))
                    .flex_shrink_0()
                    .text_size(theme::font(12.))
                    .text_color(p.faint)
                    .child(process.pid.to_string()),
            )
            .into_any_element()
    }
}
