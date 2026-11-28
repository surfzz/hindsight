use hindsight_store::settings::CaptureMode;
use hindsight_store::Store;
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let store = Store::open(&Path::new(&a[0]).join("data").join("library.db"))?;
    let mut s = store.settings();
    s.recording.mode = CaptureMode::Window;
    s.recording.window = Some(hindsight_store::settings::WindowChoice {
        exe: a[1].clone(),
        title: a[2].clone(),
    });
    s.audio.desktop_source = "game".into();
    s.general.sound_on_clip = false;
    store.save_settings(&s)?;
    Ok(())
}
