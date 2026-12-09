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
        let mut cards = div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_1()
            .min_h_0();
        for control in CONTROLS {
            let value = options.get(control.option);
            let title = label(control.title);
            let toggle = self.toggle(
                control.id,
                title.clone(),
                value,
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
            .child(cards)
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

const CONTROLS: [Control; 7] = [
    Control {
        id: "window-alt-wheel",
        option: crate::settings::WindowOption::AltWheel,
        icon: "KeyboardIcon",
        title: "shell.window.altWheel",
    },
    Control {
        id: "window-alt-arrows",
        option: crate::settings::WindowOption::AltArrows,
        icon: "KeyboardIcon",
        title: "shell.window.altArrows",
    },
    Control {
        id: "window-alt-digits",
        option: crate::settings::WindowOption::AltDigits,
        icon: "KeyboardIcon",
        title: "shell.window.altDigits",
    },
    Control {
        id: "window-drag-move",
        option: crate::settings::WindowOption::DragMove,
        icon: "AppIcon",
        title: "shell.window.dragMove",
    },
    Control {
        id: "window-drag-resize",
        option: crate::settings::WindowOption::DragResize,
        icon: "ResizeIcon",
        title: "shell.window.dragResize",
    },
    Control {
        id: "window-drag-snap",
        option: crate::settings::WindowOption::DragSnap,
        icon: "AppIcon",
        title: "shell.window.dragSnap",
    },
    Control {
        id: "window-animate",
        option: crate::settings::WindowOption::Animate,
        icon: "MotionIcon",
        title: "shell.window.animate",
    },
];
