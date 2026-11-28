use crate::library::Library;
use crate::state::AppState;
use anyhow::Result;
use hindsight_media::export::{self, ExportSettings, RenderedText};
use hindsight_media::project::ProjectDoc;
use hindsight_media::{process, CancelToken, Tools};
use hindsight_store::ClipKind;
use parking_lot::Mutex;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportJob {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub state: ExportState,
    pub paused: bool,
    pub progress: f64,
    pub fps: f64,
    pub speed: f64,
    pub remaining: Option<f64>,
    pub bytes: u64,
    pub encoder: String,
    pub error: Option<String>,
    pub clip_id: Option<i64>,
}

pub struct ExportRequest {
    pub name: String,
    pub project_id: Option<i64>,
    pub doc: ProjectDoc,
    pub settings: ExportSettings,
    pub texts: Vec<RenderedText>,
    pub path: PathBuf,
    pub scratch: Option<PathBuf>,
}

struct Entry {
    job: ExportJob,
    request: Option<ExportRequest>,
    cancel: CancelToken,
}

pub struct Exports {
    app: AppHandle,
    library: Arc<Library>,
    tools: Option<Tools>,
    entries: Mutex<Vec<Entry>>,
    running: Mutex<bool>,
    counter: AtomicU64,
}

impl Exports {
    pub fn new(app: AppHandle, library: Arc<Library>, tools: Option<Tools>) -> Self {
        Self {
            app,
            library,
            tools,
            entries: Mutex::default(),
            running: Mutex::new(false),
            counter: AtomicU64::new(1),
        }
    }

    pub fn list(&self) -> Vec<ExportJob> {
        self.entries.lock().iter().map(|e| e.job.clone()).collect()
    }

    fn publish(&self, id: u64) {
        let job = self
            .entries
            .lock()
            .iter()
            .find(|e| e.job.id == id)
            .map(|e| e.job.clone());
        if let Some(job) = job {
            let _ = self.app.emit("export", job);
        }
    }

    fn update(&self, id: u64, f: impl FnOnce(&mut ExportJob)) {
        if let Some(e) = self.entries.lock().iter_mut().find(|e| e.job.id == id) {
            f(&mut e.job);
        }
        self.publish(id);
    }

    pub fn enqueue(self: &Arc<Self>, request: ExportRequest) -> u64 {
        let id = self.counter.fetch_add(1, Relaxed);
        self.entries.lock().push(Entry {
            job: ExportJob {
                id,
                name: request.name.clone(),
                path: request.path.clone(),
                state: ExportState::Queued,
                paused: false,
                progress: 0.0,
                fps: 0.0,
                speed: 0.0,
                remaining: None,
                bytes: 0,
                encoder: String::new(),
                error: None,
                clip_id: None,
            },
            request: Some(request),
            cancel: CancelToken::default(),
        });
        self.publish(id);
        self.pump();
        id
    }

    pub fn cancel(&self, id: u64) {
        let mut queued = false;
        if let Some(e) = self.entries.lock().iter_mut().find(|e| e.job.id == id) {
            e.cancel.cancel();
            if e.job.state == ExportState::Queued {
                e.job.state = ExportState::Cancelled;
                e.request = None;
                queued = true;
            }
        }
        if queued {
            self.publish(id);
        }
    }

    pub fn cancel_all(&self) {
        for e in self.entries.lock().iter() {
            e.cancel.cancel();
        }
    }

    pub fn dismiss(&self, id: u64) {
        self.entries.lock().retain(|e| {
            e.job.id != id
                || matches!(e.job.state, ExportState::Running | ExportState::Queued)
        });
    }

    fn pump(self: &Arc<Self>) {
        let mut running = self.running.lock();
        if *running {
            return;
        }
        *running = true;
        drop(running);
        let me = self.clone();
        let spawned = std::thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                while let Some((id, request, cancel)) = me.next() {
                    me.render(id, request, cancel);
                }
                *me.running.lock() = false;
            });
        if spawned.is_err() {
            *self.running.lock() = false;
        }
    }

    fn next(&self) -> Option<(u64, ExportRequest, CancelToken)> {
        let mut entries = self.entries.lock();
        let e = entries
            .iter_mut()
            .find(|e| e.job.state == ExportState::Queued)?;
        e.job.state = ExportState::Running;
        Some((e.job.id, e.request.take()?, e.cancel.clone()))
    }

    fn render(self: &Arc<Self>, id: u64, r: ExportRequest, cancel: CancelToken) {
        self.publish(id);
        let finished = Arc::new(AtomicBool::new(false));
        self.yield_to_games(id, cancel.clone(), finished.clone());
        let result = self.try_render(id, &r, &cancel);
        finished.store(true, Relaxed);
        if let Some(dir) = &r.scratch {
            let _ = std::fs::remove_dir_all(dir);
        }
        match result {
            Ok(clip_id) => {
                self.update(id, |j| {
                    j.state = ExportState::Done;
                    j.progress = 1.0;
                    j.remaining = None;
                    j.clip_id = Some(clip_id);
                    j.bytes = std::fs::metadata(&j.path).map(|m| m.len()).unwrap_or(0);
                });
                self.library.changed();
            }
            Err(e) if e.to_string() == process::CANCELLED => {
                self.update(id, |j| j.state = ExportState::Cancelled)
            }
            Err(e) => {
                log::error!("export failed: {e}");
                self.update(id, |j| {
                    j.state = ExportState::Failed;
                    j.error = Some(e.to_string());
                });
            }
        }
    }

    fn yield_to_games(self: &Arc<Self>, id: u64, cancel: CancelToken, finished: Arc<AtomicBool>) {
        let me = self.clone();
        let _ = std::thread::Builder::new()
            .name("export-yield".into())
            .spawn(move || {
                while !finished.load(Relaxed) {
                    let playing = me
                        .app
                        .try_state::<AppState>()
                        .is_some_and(|s| s.controller.game_in_focus());
                    if playing != cancel.is_paused() {
                        cancel.set_paused(playing);
                        me.update(id, |j| j.paused = playing);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(1000));
                }
            });
    }

    fn try_render(&self, id: u64, r: &ExportRequest, cancel: &CancelToken) -> Result<i64> {
        let tools = self
            .tools
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("FFmpeg is missing. Reinstall Hindsight to restore it."))?;
        let label = export::choose_encoder(tools, &r.settings).label;
        self.update(id, |j| j.encoder = label.to_string());
        let started = std::time::Instant::now();
        let encoder = export::run(
            tools,
            &r.doc,
            &r.settings,
            &r.texts,
            &r.path,
            cancel,
            |done, p| {
                let elapsed = started.elapsed().as_secs_f64();
                self.update(id, |j| {
                    j.progress = done;
                    j.fps = p.fps;
                    j.speed = p.speed;
                    j.bytes = p.bytes;
                    j.remaining = (done > 0.02).then(|| elapsed * (1.0 - done) / done);
                });
            },
        )?;
        self.update(id, |j| j.encoder = encoder.label.to_string());
        let clip = self
            .library
            .add_file(&r.path, ClipKind::Export, None, r.project_id)?;
        Ok(clip.id)
    }
}
