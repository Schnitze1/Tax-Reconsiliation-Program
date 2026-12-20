use dioxus::prelude::*;

#[component]
pub(crate) fn Icon(name: &'static str, #[props(default = 20)] size: u32) -> Element {
    rsx! {
        svg {
            class: "tc-icon",
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.75",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            match name {
                "overview" => rsx! {
                    path { d: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" }
                    circle { cx: "12", cy: "12", r: "2.3" }
                },
                "scope" => rsx! { rect { x: "4", y: "4", width: "16", height: "16", rx: "2" } },
                "trial" => rsx! {
                    rect { x: "3", y: "4", width: "18", height: "16", rx: "2" }
                    path { d: "M3 10h18M8 4v16" }
                },
                "adjustments" => rsx! {
                    circle { cx: "12", cy: "12", r: "9" }
                    path { d: "M12 8v8M8 12h8" }
                },
                "income" => rsx! {
                    path { d: "M4 20V10M10 20V4M16 20v-7M22 20H2" }
                },
                "review" => rsx! {
                    path { d: "M8 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h3M16 3h3a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-3M8 12h8M12 8l4 4-4 4" }
                },
                "audit" => rsx! {
                    circle { cx: "12", cy: "12", r: "9" }
                    path { d: "M12 7v5l3 2M12 3v2M21 12h-2" }
                },
                "assistant" => rsx! {
                    rect { x: "3", y: "4", width: "18", height: "15", rx: "3" }
                    path { d: "M8 23l4-4M8 9h8M8 13h5" }
                },
                "search" => rsx! { circle { cx: "11", cy: "11", r: "7" } path { d: "m20 20-4-4" } },
                "close" => rsx! { path { d: "m6 6 12 12M18 6 6 18" } },
                "check" => rsx! { path { d: "m5 12 4 4L19 6" } },
                "chevron" => rsx! { path { d: "m8 10 4 4 4-4" } },
                "arrow" => rsx! { path { d: "M5 12h14M14 7l5 5-5 5" } },
                "upload" => rsx! { path { d: "M12 16V4M7 9l5-5 5 5M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4" } },
                "download" => rsx! { path { d: "M12 4v12M7 11l5 5 5-5M4 19h16" } },
                "send" => rsx! { path { d: "m3 3 18 9-18 9 3-9-3-9ZM6 12h15" } },
                "sparkle" => rsx! { path { d: "m12 3 1.6 5.4L19 10l-5.4 1.6L12 17l-1.6-5.4L5 10l5.4-1.6L12 3ZM19 16l.8 2.2L22 19l-2.2.8L19 22l-.8-2.2L16 19l2.2-.8L19 16Z" } },
                "help" => rsx! { circle { cx: "12", cy: "12", r: "9" } path { d: "M9.5 9a2.6 2.6 0 1 1 4 2.2c-1 .6-1.5 1-1.5 2.3M12 17h.01" } },
                "menu" => rsx! { path { d: "M4 7h16M4 12h16M4 17h16" } },
                "file" => rsx! { path { d: "M6 3h8l4 4v14H6V3ZM14 3v5h4M9 13h6M9 17h6" } },
                "warning" => rsx! { path { d: "m12 3 10 18H2L12 3ZM12 9v5M12 18h.01" } },
                _ => rsx! { circle { cx: "12", cy: "12", r: "9" } },
            }
        }
    }
}
