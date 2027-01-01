//! Where songs, their words and their chords come from: the file, the .lrc
//! beside it, and what Corvio knows already. Corvio's library is only read.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use corvio_core::audio::decode::TrackMeta;
use corvio_core::lyrics::lrc::{self, Lyrics};
use corvio_core::store::Store;

use crate::chords::{is_chord, Chord};

#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    /// The words Corvio has for it.
    pub words: Option<String>,
}

fn app_data(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(name))
}

/// The songs in Corvio's library. Empty without Corvio.
pub fn of_corvio() -> Vec<Song> {
    app_data("Corvio")
        .and_then(|root| read(&root).ok())
        .unwrap_or_default()
}

fn read(root: &Path) -> anyhow::Result<Vec<Song>> {
    // Whoever uses Corvio now has a folder of their own.
    let n = std::fs::read_to_string(root.join("person.txt")).unwrap_or_default();
    let own = n.trim().parse::<u32>().ok();
    let own = own.map(|n| root.join("People").join(n.to_string()));
    let dir = own.filter(|d| d.join("corvio.db").exists());
    let dir = dir.unwrap_or_else(|| root.to_path_buf());
    // A copy: opening it could change it for a Corvio of another version.
    let copy = std::env::temp_dir().join(format!("corvio-band-{}", std::process::id()));
    std::fs::create_dir_all(&copy)?;
    let songs = (|| {
        std::fs::copy(dir.join("corvio.db"), copy.join("corvio.db"))?;
        // What was not yet written into the file itself.
        let _ = std::fs::copy(dir.join("corvio.db-wal"), copy.join("corvio.db-wal"));
        let store = Store::open(&copy.join("corvio.db"))?;
        let mut words = HashMap::new();
        let mut all = Vec::new();
        for s in store.songs()? {
            let w = store.lyrics(s.id)?.filter(|w| !w.trim().is_empty());
            words.insert(s.path.clone(), w.clone());
            all.push(Song {
                path: s.path.into(),
                title: s.title,
                artist: s.artist,
                words: w,
            });
        }
        for t in store.tracks()? {
            if !words.contains_key(&t.path) {
                all.push(Song {
                    path: t.path.into(),
                    title: t.title,
                    artist: t.artist,
                    words: None,
                });
            }
        }
        all.sort_by_key(|s| (s.title.to_lowercase(), s.artist.to_lowercase()));
        anyhow::Ok(all)
    })();
    let _ = std::fs::remove_dir_all(&copy);
    songs
}

/// Title, artist and words: from the .lrc, from Corvio, or from the file.
pub fn words(song: &Song, meta: &TrackMeta, secs: f64) -> (String, String, Lyrics) {
    let beside = std::fs::read_to_string(song.path.with_extension("lrc")).ok();
    let mut lyrics = [&beside, &song.words, &meta.lyrics]
        .into_iter()
        .flatten()
        .map(|t| lrc::parse(t))
        .find(|l| !l.lines.is_empty())
        .unwrap_or_default();
    lyrics.compute_ends(secs);
    let first = |all: [Option<&String>; 3]| {
        let mut all = all.into_iter().flatten().filter(|s| !s.trim().is_empty());
        all.next().cloned()
    };
    let name = song.path.file_stem().unwrap_or_default().to_string_lossy();
    let title = first([
        Some(&song.title),
        meta.title.as_ref(),
        lyrics.title.as_ref(),
    ]);
    let artist = first([
        Some(&song.artist),
        meta.artist.as_ref(),
        lyrics.artist.as_ref(),
    ]);
    (
        title.unwrap_or_else(|| name.into_owned()),
        artist.unwrap_or_default(),
        lyrics,
    )
}

/// The file with the chords someone corrected, one for each song.
pub fn chord_file(title: &str, artist: &str, secs: f64) -> Option<PathBuf> {
    let name: String = format!("{artist} - {title} ({secs:.0})")
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(150)
        .collect();
    Some(app_data("Corvio Band")?.join("Chords").join(name + ".txt"))
}

pub fn save_chords(file: &Path, chords: &[Chord]) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text: String = chords
        .iter()
        .map(|(t, n)| format!("{t:.3} {n}\n"))
        .collect();
    // Never half a file.
    let new = file.with_extension("new");
    std::fs::write(&new, text)?;
    std::fs::rename(new, file)
}

pub fn load_chords(file: &Path) -> Option<Vec<Chord>> {
    let text = std::fs::read_to_string(file).ok()?;
    let one = |l: &str| {
        let (t, n) = l.split_once(' ')?;
        let t: f64 = t.parse().ok()?;
        (t.is_finite() && is_chord(n)).then(|| (t, n.to_string()))
    };
    Some(text.lines().filter_map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("band-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn corvios_library_is_read_and_not_changed() {
        let d = folder("library");
        assert!(read(&d).is_err());
        let store = Store::open(&d.join("corvio.db")).unwrap();
        let row = |path: &str, title: &str| corvio_core::library::TrackRow {
            path: path.into(),
            title: title.into(),
            artist: "Ada".into(),
            album: String::new(),
            album_artist: String::new(),
            number: 0,
            genre: String::new(),
            year: 0,
            duration: 60.0,
            size: 1,
            modified: 1,
        };
        store
            .save_tracks(&[row("b.wav", "Two"), row("a.wav", "one")])
            .unwrap();
        drop(store);
        let before = std::fs::read(d.join("corvio.db")).unwrap();
        let songs = read(&d).unwrap();
        let names: Vec<_> = songs.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(names, ["one", "Two"]);
        assert!(before == std::fs::read(d.join("corvio.db")).unwrap());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn corrected_chords_are_kept() {
        let d = folder("chords");
        let f = d.join("in").join("x.txt");
        let all = vec![(0.0, "C".to_string()), (2.5, "F/A".to_string())];
        save_chords(&f, &all).unwrap();
        save_chords(&f, &all).unwrap();
        assert_eq!(load_chords(&f), Some(all));
        std::fs::write(&f, "1 <b>\nx C\n2 G").unwrap();
        assert_eq!(load_chords(&f), Some(vec![(2.0, "G".into())]));
        let name = chord_file("A/B: C?", "..\\", 61.2).unwrap();
        let name = name.file_name().unwrap().to_string_lossy();
        assert_eq!(name, ".._ - A_B_ C_ (61).txt");
        let _ = std::fs::remove_dir_all(d);
    }
}
