//! The Windows page: switches for the window manager.
//!
//! The controls save through the host's settings, beside Argus's own
//! settings; the hooks they drive live in `window_manager`.

use super::*;

impl Desktop {
    pub(in crate::frontend) fn windows_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let options = self.host.settings().get().window;
        let mut cards = div().flex().flex_col().gap_2();
        for control in CONTROLS {
            if matches!(
                control.option,
                crate::settings::WindowOption::SnapScreen
                    | crate::settings::WindowOption::SnapWindow
            ) {
                continue;
            }
            if control.option == crate::settings::WindowOption::DragMove {
                cards = cards.child(self.drag_move_card(options, window, cx));
                continue;
            }
            let title = label(control.title);
            let toggle = self.toggle(
                control.id,
                title.clone(),
                options.get(control.option),
                false,
                move |this, on, window, cx| {
                    this.request(
                        crate::app_command::AppCommand::SetWindowOption {
                            option: control.option,
                            enabled: on,
                        },
                        Some(Answer::Settings),
                        crate::app_command::RequestMeta::default(),
                        window,
                        cx,
                    );
                },
                window,
                cx,
            );
            cards = cards.child(self.setting(
                control.id,
                self.glyph(control.icon),
                title,
                None,
                None,
                vec![toggle],
            ));
        }

        div()
            .size_full()
            .min_h_0()
            .px(px(12.))
            .child(
                div()
                    .id("windows-content")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.nav.windows_scroll)
                    .flex()
                    .items_start()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(780.))
                            .min_w_0()
                            .pt(px(4.))
                            .pb(px(32.))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                div()
                                    .text_size(theme::font(20.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(label("shell.page.windows")),
                            )
                            .child(cards),
                    ),
            )
            .into_any_element()
    }

    /// Alt+left drag, with the two snapping switches as its expandable
    /// sub-configuration: they cannot do anything without the drag switch.
    fn drag_move_card(
        &self,
        options: crate::settings::WindowOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.nav.palette;
        let open = self.nav.windows_snap_open;
        let chevron = div()
            .id("window-drag-move-expand")
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded(px(6.))
            .cursor_pointer()
            .child(
                icon(if open { "ChevronDown" } else { "ChevronRight" }, p.muted)
                    .size(px(14.)),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.nav.windows_snap_open = !this.nav.windows_snap_open;
                cx.notify();
            }))
            .child(crate::frontend::layout::anchor_probe(
                "window-drag-move-expand",
                self.nav.anchors.clone(),
            ))
            .into_any_element();
        let toggle = self.toggle(
            "window-drag-move",
            label("shell.window.dragMove"),
            options.drag_move,
            false,
            |this, on, window, cx| {
                this.request(
                    crate::app_command::AppCommand::SetWindowOption {
                        option: crate::settings::WindowOption::DragMove,
                        enabled: on,
                    },
                    Some(Answer::Settings),
                    crate::app_command::RequestMeta::default(),
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
        let note = None;
        let body = open.then(|| self.snap_body(options, window, cx));
        self.setting_card(
            "window-drag-move",
            self.glyph("MouseMoveIcon"),
            label("shell.window.dragMove"),
            note,
            None,
            vec![chevron, toggle],
            body,
        )
    }

    /// The two snapping rows inside the Alt+left drag card.
    fn snap_body(
        &self,
        options: crate::settings::WindowOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body = div().flex().flex_col().pt(px(2.));
        if !options.drag_move {
            body = body.child(
                div()
                    .pb(px(4.))
                    .text_size(theme::font(11.))
                    .text_color(self.nav.palette.muted)
                    .child(label("shell.window.snapNeedsDrag")),
            );
        }
        for (index, (id, icon_name, title)) in [
            (
                "window-snap-screen",
                "DisplayIcon",
                "shell.window.snapScreen",
            ),
            ("window-snap-window", "AppIcon", "shell.window.snapWindow"),
        ]
        .into_iter()
        .enumerate()
        {
            let option = if index == 0 {
                crate::settings::WindowOption::SnapScreen
            } else {
                crate::settings::WindowOption::SnapWindow
            };
            let disabled = !options.drag_move;
            let toggle = self.toggle(
                id,
                label(title),
                options.get(option),
                disabled,
                move |this, on, window, cx| {
                    this.request(
                        crate::app_command::AppCommand::SetWindowOption {
                            option,
                            enabled: on,
                        },
                        Some(Answer::Settings),
                        crate::app_command::RequestMeta::default(),
                        window,
                        cx,
                    );
                },
                window,
                cx,
            );
            let toggle = if disabled {
                div().opacity(0.45).child(toggle).into_any_element()
            } else {
                toggle
            };
            let row = div()
                .flex()
                .items_center()
                .gap_3()
                .min_h(px(34.))
                .when(index > 0, |row| {
                    row.border_t_1()
                        .border_color(self.nav.palette.stroke.opacity(0.35))
                })
                .child(icon(icon_name, self.nav.palette.muted).size(px(16.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(theme::font(13.))
                        .child(label(title)),
                )
                .child(toggle);
            body = body.child(row);
        }
        body.into_any_element()
    }
}

/// One switch on the page, in reading order.
struct Control {
    id: &'static str,
    option: crate::settings::WindowOption,
    icon: &'static str,
    title: &'static str,
}

const CONTROLS: [Control; 8] = [
    Control {
        id: "window-alt-digits",
        option: crate::settings::WindowOption::AltDigits,
        icon: "GridIcon",
        title: "shell.window.altDigits",
    },
    Control {
        id: "window-alt-arrows",
        option: crate::settings::WindowOption::AltArrows,
        icon: "ArrowsIcon",
        title: "shell.window.altArrows",
    },
    Control {
        id: "window-alt-wheel",
        option: crate::settings::WindowOption::AltWheel,
        icon: "WheelIcon",
        title: "shell.window.altWheel",
    },
    Control {
        id: "window-drag-move",
        option: crate::settings::WindowOption::DragMove,
        icon: "MouseMoveIcon",
        title: "shell.window.dragMove",
    },
    Control {
        id: "window-drag-resize",
        option: crate::settings::WindowOption::DragResize,
        icon: "MouseResizeIcon",
        title: "shell.window.dragResize",
    },
    Control {
        id: "window-snap-screen",
        option: crate::settings::WindowOption::SnapScreen,
        icon: "DisplayIcon",
        title: "shell.window.snapScreen",
    },
    Control {
        id: "window-snap-window",
        option: crate::settings::WindowOption::SnapWindow,
        icon: "AppIcon",
        title: "shell.window.snapWindow",
    },
    Control {
        id: "window-animate",
        option: crate::settings::WindowOption::Animate,
        icon: "MotionIcon",
        title: "shell.window.animate",
    },
];
