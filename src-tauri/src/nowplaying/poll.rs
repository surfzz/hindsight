//! Asks the player what is playing on its own thread, so the overlay never waits on it.
//! Button presses go through here too, followed by a few quick re-checks so the island catches up at once.

use super::island::Action;
use super::media::{self, Art, Reader, Song};
use windows::Media::Control::GlobalSystemMediaTransportControlsSession as Session;
use parking_lot::Mutex;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Found {
    pub song: Song,
    pub art: Option<Art>,
}

enum Ask {
    Want { active: bool, browsers: bool },
    Control(Action),
    /// Move the song to this share of the way through.
    Seek(f64),
}

type Latest = Arc<Mutex<Option<Option<Found>>>>;

pub struct Poller {
    tx: Sender<Ask>,
    latest: Latest,
    wanted: Option<(bool, bool)>,
    /// The player's answer to the last seek, once: whether it took it.
    sought: Arc<Mutex<Option<bool>>>,
}

impl Poller {
    pub fn start() -> Self {
        let (tx, rx) = channel::<Ask>();
        let latest: Latest = Arc::new(Mutex::new(None));
        let out = latest.clone();
        let sought: Arc<Mutex<Option<bool>>> = Arc::new(Mutex::new(None));
        let told = sought.clone();
        let _ = std::thread::Builder::new().name("now-playing-poll".into()).spawn(move || {
            let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
            let mut reader = Reader::new();
            let (mut active, mut browsers) = (false, true);
            let mut session: Option<Session> = None;
            let mut art: Option<((String, String, String), Option<Art>)> = None;
            let mut due = Instant::now();
            let mut quick = 0;
            loop {
                let ask = if active {
                    rx.recv_timeout(due.saturating_duration_since(Instant::now()))
                } else {
                    rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                match ask {
                    Ok(Ask::Want { active: a, browsers: b }) => {
                        (active, browsers) = (a, b);
                        due = Instant::now();
                        if !active {
                            session = None;
                            art = None;
                        }
                        continue;
                    }
                    Ok(Ask::Control(action)) => {
                        if let Some(s) = session.as_ref() {
                            let took = media::control(s, action);
                            if !took {
                                log::info!("now playing: the player did not take {action:?}");
                            }
                        }
                        quick = 4;
                        due = Instant::now() + Duration::from_millis(150);
                        continue;
                    }
                    Ok(Ask::Seek(fraction)) => {
                        let took = session.as_ref().is_some_and(|s| media::seek(s, fraction));
                        if !took {
                            log::info!("now playing: the player did not take a seek to {:.0}%", fraction * 100.0);
                        }
                        *told.lock() = Some(took);
                        // Look again soon, so the bar learns the new position at once.
                        quick = 4;
                        due = Instant::now() + Duration::from_millis(100);
                        continue;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                let found = reader.current(browsers).map(|(song, s)| {
                    let key = song.key();
                    if art.as_ref().is_none_or(|(k, _)| *k != key) {
                        art = Some((key, media::art(&s)));
                    }
                    session = Some(s);
                    Found { song, art: art.as_ref().and_then(|(_, a)| a.clone()) }
                });
                if found.is_none() {
                    session = None;
                    art = None;
                }
                *out.lock() = Some(found);
                due = Instant::now() + Duration::from_millis(if quick > 0 { 250 } else { 1000 });
                quick = (quick - 1).max(0);
            }
        });
        Self { tx, latest, wanted: None, sought }
    }

    /// Turns asking on or off and says whether browsers count as players.
    pub fn want(&mut self, active: bool, browsers: bool) {
        if self.wanted != Some((active, browsers)) {
            self.wanted = Some((active, browsers));
            let _ = self.tx.send(Ask::Want { active, browsers });
        }
    }

    pub fn control(&self, action: Action) {
        let _ = self.tx.send(Ask::Control(action));
    }

    /// Asks the player to move the song to `fraction` of the way through.
    pub fn seek(&self, fraction: f64) {
        *self.sought.lock() = None;
        let _ = self.tx.send(Ask::Seek(fraction));
    }

    /// The player's answer to the last seek, once it has given it.
    pub fn sought(&self) -> Option<bool> {
        self.sought.lock().take()
    }

    /// The newest answer, once: `Some(None)` means nothing is playing.
    pub fn take(&self) -> Option<Option<Found>> {
        self.latest.lock().take()
    }
}
