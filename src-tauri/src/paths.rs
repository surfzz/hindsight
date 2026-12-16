use hindsight_store::Settings;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Paths {
    pub data: PathBuf,
    pub cache: PathBuf,
    pub videos: PathBuf,
}

impl Paths {
    pub fn new() -> Self {
        if let Ok(root) = std::env::var("HINDSIGHT_HOME") {
            let root = PathBuf::from(root);
            return Self {
                data: root.join("data"),
                cache: root.join("cache"),
                videos: root.join("videos"),
            };
        }
        let env = |k: &str| PathBuf::from(std::env::var(k).unwrap_or_else(|_| ".".into()));
        Self {
            data: env("APPDATA").join("Hindsight"),
            cache: env("LOCALAPPDATA").join("Hindsight").join("cache"),
            videos: videos_folder()
                .unwrap_or_else(|| env("USERPROFILE").join("Videos"))
                .join("Hindsight"),
        }
    }

    pub fn library(&self, s: &Settings) -> PathBuf {
        if s.storage.library_dir.trim().is_empty() {
            self.videos.clone()
        } else {
            PathBuf::from(&s.storage.library_dir)
        }
    }

    pub fn clips(&self, s: &Settings) -> PathBuf {
        self.library(s).join("Clips")
    }

    pub fn recordings(&self, s: &Settings) -> PathBuf {
        self.library(s).join("Recordings")
    }

    pub fn exports(&self, s: &Settings) -> PathBuf {
        self.library(s).join("Exports")
    }

    /// Imported LUTs (looks), copied in so the originals can move.
    pub fn luts(&self) -> PathBuf {
        self.data.join("luts")
    }

    pub fn buffer(&self) -> PathBuf {
        self.cache.join("replay-buffer")
    }
}

fn videos_folder() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

pub fn safe_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned: String = cleaned.trim_matches(['.', ' ']).chars().take(80).collect();
    let upper = cleaned.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.ends_with(|c: char| c.is_ascii_digit()));
    if cleaned.is_empty() || reserved {
        format!("_{cleaned}")
    } else {
        cleaned
    }
}

pub fn unique(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let stem = safe_name(stem);
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}).{ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

pub fn timestamp() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}-{:02}-{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

#[cfg(test)]
mod tests {
    use super::safe_name;

    #[test]
    fn names_are_safe_for_windows() {
        assert_eq!(safe_name("Half-Life: Alyx"), "Half-Life Alyx");
        assert_eq!(safe_name("a/b\\c?"), "a b c");
        assert_eq!(safe_name("NUL"), "_NUL");
        assert_eq!(safe_name("com1"), "_com1");
        assert_eq!(safe_name("..."), "_");
    }
}
