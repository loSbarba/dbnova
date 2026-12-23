#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// first: its macros (`t!`, `tf!`…) are used by all the others
#[macro_use]
mod i18n;

mod app;
mod applog;
mod complete;
mod connurl;
mod crypt;
mod dashboard;
mod db;
mod dbeaver;
mod diagnostics;
mod docview;
mod fit;
mod grid;
mod guard;
mod highlight;
mod history;
mod icons;
mod instance;
mod launch;
mod licenses;
mod logos;
mod model;
mod platform;
mod sample;
mod secrets;
mod session;
mod snippets;
mod sqlfmt;
mod theme;
mod transfer;
mod update;
mod wizard;

fn main() {
    applog::init();
    let opts = launch::parse();
    // screenshot and demo runs only look: nothing written in the data folder, and they run
    // beside the open Dbnova instead of handing over to it
    if opts.look_only() {
        model::set_look_only();
    }
    let instance = if opts.look_only() {
        None
    } else {
        match instance::start(&model::app_dir(), &opts.files) {
            instance::Start::Primary(i) => Some(i),
            instance::Start::HandedOver => return,
            instance::Start::Alone => None,
        }
    };
    let title = format!("{} {}", opts.name, env!("CARGO_PKG_VERSION"));
    let shot = opts.screenshot.clone();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(title.clone())
        .with_inner_size(opts.size.unwrap_or([1600.0, 900.0]))
        .with_min_inner_size([900.0, 560.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"))) {
        viewport = viewport.with_icon(icon);
    }
    if shot.is_some() {
        // checks must not steal focus; on Windows the window also stays behind the others
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut native = eframe::NativeOptions { viewport, ..Default::default() };
    // Windows: DirectX 12, with OpenGL as fallback. Vulkan is left out because some Intel
    // integrated drivers (igvk64.dll 30.0.101.1960) crash inside it at start. WGPU_BACKEND, when
    // set, still decides. macOS and Linux keep eframe's defaults.
    #[cfg(target_os = "windows")]
    {
        use eframe::wgpu::Backends;
        if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut native.wgpu_options.wgpu_setup {
            c.instance_descriptor.backends = Backends::from_env().unwrap_or(Backends::DX12 | Backends::GL);
        }
    }
    let t = title.clone();
    let demo = opts.demo.clone();
    let lang = opts.lang;
    let files = opts.files.clone();
    let result = eframe::run_native(&title, native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, t, shot, demo, lang, files, instance)))));
    if let Err(e) = result {
        applog::write(&format!("ERRORE: la finestra non si è potuta aprire (eframe::run_native): {e}"));
        // the app may not have got far enough to choose the language
        i18n::set(opts.lang.unwrap_or_else(|| i18n::of_setting_here(&model::Store::load().unwrap_or_default().language)));
        launch::report_error(&opts, &tf!("La finestra non si è potuta aprire: {errore}", errore = e));
        std::process::exit(1);
    }
}
