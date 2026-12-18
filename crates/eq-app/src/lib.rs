//! rustyeq: the window.

pub mod autoeq;
pub mod engine_status;
pub mod fonts;
pub mod i18n;
mod i18n_en;
pub mod image;
pub mod installer;
pub mod mcp;
pub mod listening;
pub mod model;
pub mod own_engine;
pub mod settings;
pub mod tones;
pub mod view;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

use crate::settings::Settings;
use crate::view::{EqWindow, WINDOW_H, WINDOW_W};

pub fn main() {
    // first of all: during install, update and uninstall Velopack runs the app for a moment, and those runs end in here
    installer::startup();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,eq_app=info")).init();
    // asked to be an assistant's tool instead of a window: serve on standard input and output and leave
    if std::env::args().any(|a| a == "--mcp") {
        mcp::run();
        return;
    }
    // asked, as administrator, to put rustyeq's own engine on a device or take it off: do it and leave
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--engine") {
        std::process::exit(own_engine::cli(&args[1..]));
    }
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        // the kit's own controls (the name field in the tone menu) in their dark colours
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
        fonts::register(cx);
        let settings = Settings::load();
        i18n::set_language(i18n::pick_language(settings.language.as_deref(), &i18n::windows_locale()));
        cx.set_global(settings);

        let window_size = size(px(WINDOW_W), px(WINDOW_H));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, window_size, cx))),
            window_min_size: Some(window_size),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| EqWindow::new(window, cx))).expect("the window could not be opened");
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
    });
}

#[cfg(test)]
mod wiring {
    /// 0.1.0 to 0.1.2 were built without the owner's fork of GPUI's Windows layer although the workspace patches it in:
    /// the lock file had settled on a newer release from the registry, the patch no longer matched and cargo said so
    /// in a warning nobody read. The fork is what draws frames only when one is wanted; without it the window cost
    /// 2 % of a core doing nothing, minimized included.
    #[test]
    fn the_windows_layer_is_the_owners_fork() {
        let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock")).unwrap();
        let copies: Vec<&str> = lock.split("[[package]]").filter(|p| p.contains("name = \"gpui-pre-windows\"")).collect();
        assert_eq!(copies.len(), 1, "one copy of gpui-pre-windows in the lock file, found {}", copies.len());
        assert!(copies[0].contains("source = \"git+https://github.com/gelenmedya/gpui-pre-windows"), "it comes from the fork, not the registry:{}", copies[0]);
    }
}
