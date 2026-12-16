#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod appaudio;
mod commands;
mod controller;
mod display;
mod dragout;
mod exports;
mod hotkeys;
mod imaging;
mod inputs;
mod library;
mod logging;
mod luts;
mod media;
mod memory;
mod nowplaying;
mod ocr;
mod overlay;
mod paths;
mod perf;
mod replace;
mod shrink;
mod sound;
mod startup;
mod state;
mod storage;
mod trash;
mod tray;
mod window;

use state::AppState;
use tauri::{Manager, RunEvent};

fn main() {
    let minimized = std::env::args().any(|a| a == "--minimized");
    match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(8)
        .thread_keep_alive(std::time::Duration::from_secs(4))
        .enable_all()
        .build()
    {
        Ok(rt) => {
            tauri::async_runtime::set(rt.handle().clone());
            std::mem::forget(rt);
        }
        Err(e) => eprintln!("async runtime: {e}"),
    }
    let mut builder = tauri::Builder::default();
    if !(cfg!(feature = "e2e") && std::env::var_os("HINDSIGHT_HOME").is_some()) {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            window::open(app);
        }));
    }
    let result = builder
        .device_event_filter(tauri::DeviceEventFilter::Always)
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol("media", |ctx, request, responder| {
            media::handle(ctx.app_handle(), request, responder);
        })
        .invoke_handler(commands::handler())
        .setup(move |app| {
            let handle = app.handle().clone();
            AppState::init(&handle)?;
            let state = handle.state::<AppState>();
            tray::create(&handle)?;
            let settings = state.settings();
            hotkeys::start(&handle, &settings.hotkeys);
            state.controller.start();
            appaudio::start(&settings);
            nowplaying::apply(&settings);
            nowplaying::start(&handle);
            inputs::apply(&settings);
            inputs::start(&handle);
            library::start_maintenance(&handle);
            let g = &settings.general;
            startup::refresh(g.launch_on_startup, g.start_minimized);
            overlay::set_accent(&g.accent);
            sound::set_volume(g.sound_volume);
            if !(minimized && settings.general.start_minimized) {
                window::open(&handle);
            }
            Ok(())
        })
        .build(tauri::generate_context!());

    let app = match result {
        Ok(app) => app,
        Err(e) => {
            log::error!("startup failed: {e}");
            startup::show_fatal(&format!("Hindsight could not start.\n\n{e}"));
            return;
        }
    };
    app.run(|app, event| match event {
        RunEvent::ExitRequested { api, code, .. } if code.is_none() => {
            let state = app.state::<AppState>();
            if !state.is_quitting() && state.settings().general.close_to_tray {
                api.prevent_exit();
            }
        }
        RunEvent::Exit => {
            app.state::<AppState>().shutdown();
        }
        _ => {}
    });
}
