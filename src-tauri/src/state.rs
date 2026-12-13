use crate::controller::Controller;
use crate::exports::Exports;
use crate::library::Library;
use crate::media::MediaRegistry;
use crate::paths::Paths;
use crate::perf::PerfMonitor;
use anyhow::Result;
use hindsight_media::Tools;
use hindsight_store::{Settings, Store};
use parking_lot::RwLock;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

pub struct AppState {
    pub app: AppHandle,
    pub store: Arc<Store>,
    pub paths: Paths,
    pub tools: Option<Tools>,
    pub controller: Arc<Controller>,
    pub media: Arc<MediaRegistry>,
    pub library: Arc<Library>,
    pub exports: Arc<Exports>,
    pub perf: PerfMonitor,
    settings: RwLock<Settings>,
    quitting: AtomicBool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub level: &'static str,
    pub title: String,
    pub detail: Option<String>,
}

impl AppState {
    pub fn init(app: &AppHandle) -> Result<()> {
        let paths = Paths::new();
        crate::logging::init(&paths.data.join("logs"));
        log::info!("Hindsight {} starting", env!("CARGO_PKG_VERSION"));
        remove_old_ffprobe();
        remove_old_updates(&paths);
        let database = paths.data.join("library.db");
        let first_run = !database.exists();
        let store = Arc::new(Store::open(&database)?);
        let mut settings = store.settings();
        if first_run && settings.seen_version.is_empty() {
            // A new install has nothing new to show: "What's new" starts with the next update.
            settings.seen_version = env!("CARGO_PKG_VERSION").to_string();
            if let Err(e) = store.save_settings(&settings) {
                log::warn!("could not save the first settings: {e}");
            }
        }
        let resources = app
            .path()
            .resource_dir()
            .map(|d| vec![d.join("ffmpeg"), d])
            .unwrap_or_default();
        let tools = match Tools::locate(&resources) {
            Ok(t) => {
                log::info!("ffmpeg: {}", t.ffmpeg.display());
                Some(t)
            }
            Err(e) => {
                log::error!("{e}");
                None
            }
        };
        let media = Arc::new(MediaRegistry::new(paths.cache.clone(), tools.clone()));
        let library = Arc::new(Library::new(
            app.clone(),
            store.clone(),
            tools.clone(),
            media.clone(),
        ));
        let controller = Arc::new(Controller::new(
            app.clone(),
            library.clone(),
            paths.clone(),
            settings.clone(),
        ));
        let exports = Arc::new(Exports::new(app.clone(), library.clone(), tools.clone()));
        app.manage(AppState {
            app: app.clone(),
            store,
            paths,
            tools,
            controller,
            media,
            library,
            exports,
            perf: PerfMonitor::default(),
            settings: RwLock::new(settings),
            quitting: AtomicBool::new(false),
        });
        Ok(())
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().clone()
    }

    pub fn update_settings(&self, next: Settings) -> Result<Settings> {
        let mut next = next.sanitized();
        let previous = self.settings();
        crate::appaudio::prepare(&previous, &mut next);
        self.store.save_settings(&next)?;
        *self.settings.write() = next.clone();
        if previous.hotkeys != next.hotkeys {
            crate::hotkeys::rebind(&self.app, &next.hotkeys);
        }
        if previous.general.launch_on_startup != next.general.launch_on_startup
            || previous.general.start_minimized != next.general.start_minimized
        {
            if let Err(e) = crate::startup::set(
                next.general.launch_on_startup,
                next.general.start_minimized,
            ) {
                self.notify("error", "Could not change the startup setting", Some(e.to_string()));
            }
        }
        crate::overlay::set_accent(&next.general.accent);
        crate::sound::set_volume(next.general.sound_volume);
        crate::nowplaying::apply(&next);
        crate::inputs::apply(&next);
        crate::appaudio::apply(&previous, &next);
        crate::tray::set_startup(&self.app, next.general.launch_on_startup);
        self.controller.apply_settings(next.clone());
        let _ = self.app.emit("settings-changed", &next);
        Ok(next)
    }

    pub fn notify(&self, level: &'static str, title: &str, detail: Option<String>) {
        notify(&self.app, level, title, detail);
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Relaxed)
    }

    pub fn quit(&self) {
        self.begin_quit();
        self.app.exit(0);
    }

    pub fn begin_quit(&self) {
        self.quitting.store(true, Relaxed);
    }

    pub fn shutdown(&self) {
        log::info!("shutting down");
        self.exports.cancel_all();
        self.controller.shutdown();
        crate::hotkeys::stop();
    }
}

pub fn notify(app: &AppHandle, level: &'static str, title: &str, detail: Option<String>) {
    if level == "error" {
        log::error!("{title}: {}", detail.as_deref().unwrap_or(""));
    }
    let _ = app.emit(
        "notice",
        Notice {
            level,
            title: title.into(),
            detail,
        },
    );
}

fn remove_old_updates(paths: &Paths) {
    let _ = std::fs::remove_dir_all(paths.cache.join("updates"));
}

fn remove_old_ffprobe() {
    let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("ffmpeg"))) else {
        return;
    };
    let old = dir.join("ffprobe.exe");
    if old.is_file() && dir.join("ffmpeg.exe").is_file() {
        match std::fs::remove_file(&old) {
            Ok(()) => log::info!("removed {}, which is no longer needed", old.display()),
            Err(e) => log::info!("could not remove {}: {e}", old.display()),
        }
    }
}
