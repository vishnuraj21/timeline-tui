//! Keeps each timeline in its own JSON file.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::model::Timeline;

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn open(dir: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    /// `TIMELINE_TUI_DIR`, or the platform's application data folder.
    pub fn default_dir() -> Option<PathBuf> {
        std::env::var_os("TIMELINE_TUI_DIR")
            .map(PathBuf::from)
            .or_else(|| dirs::data_dir().map(|dir| dir.join("timeline-tui")))
    }

    /// Oldest first, plus the names of files that could not be read.
    pub fn load(&self) -> io::Result<(Vec<Timeline>, Vec<String>)> {
        let (mut timelines, mut unreadable) = (Vec::new(), Vec::new());
        for entry in fs::read_dir(&self.dir)? {
            let path = entry?.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            match read(&path) {
                Some(timeline) => timelines.push(timeline),
                None => unreadable.push(path.display().to_string()),
            }
        }
        timelines.sort_by_key(|timeline| timeline.created_at);
        Ok((timelines, unreadable))
    }

    pub fn save(&self, timeline: &Timeline) -> io::Result<()> {
        // Written aside and renamed, so a crash never leaves half a file.
        let path = self.path(timeline);
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(timeline)?)?;
        fs::rename(temporary, path)
    }

    pub fn remove(&self, timeline: &Timeline) -> io::Result<()> {
        fs::remove_file(self.path(timeline))
    }

    pub fn is_light(&self) -> bool {
        fs::read_to_string(self.dir.join("theme")).is_ok_and(|theme| theme.trim() == "light")
    }

    pub fn set_light(&self, light: bool) -> io::Result<()> {
        fs::write(self.dir.join("theme"), if light { "light\n" } else { "dark\n" })
    }

    fn path(&self, timeline: &Timeline) -> PathBuf {
        self.dir.join(format!("{}.json", timeline.id))
    }
}

fn read(path: &Path) -> Option<Timeline> {
    let timeline: Timeline = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    // The id names the file, so a mismatch would save to the wrong place.
    let matches = path.file_stem()?.to_str()? == timeline.id;
    (matches && timeline.details.validate().is_ok()).then_some(timeline)
}
