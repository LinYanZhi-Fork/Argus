//! The Windows page: switches for the window manager.
//!
//! The controls save through the host's settings, beside Argus's own
//! settings; the hooks they will drive are wired up in a later step.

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
            let value = options.get(control.option);
            let title = label(control.title);
            let needs_drag = matches!(
                control.option,
                crate::settings::WindowOption::SnapScreen | crate::settings::WindowOption::SnapWindow
            ) && !options.drag_move;
            let note = needs_drag.then(|| label("shell.window.snapNeedsDrag").into_any_element());
            let toggle = self.toggle(
                control.id,
                title.clone(),
                value,
                needs_drag,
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
            let toggle = if needs_drag {
                div().opacity(0.45).child(toggle).into_any_element()
            } else {
                toggle
            };
            cards = cards.child(self.setting(
                control.id,
                self.glyph(control.icon),
                title,
                note,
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
