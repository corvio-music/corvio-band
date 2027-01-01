// Corvio Band: this computer plays the song, and everyone in the room sees
// their part on their phone. What the people do is in `room.rs`, where songs
// come from in `songs.rs`, what they see in `web/room.html`.
mod chords;
mod room;
mod songs;

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use corvio_core::audio::buffer::{Quiet, Track};
use corvio_core::audio::decode::{decode_file, TrackMeta};
use corvio_core::audio::engine::{Command, Engine, Region, RegionMode, VocalMode};
use corvio_core::dsp::synth::Sound;
use corvio_core::dsp::tempo::{self, Grid};
use corvio_core::lyrics::lrc::Lyrics;

use chords::Chord;
use room::{qr, Do, Now, Room, PORT};
use songs::Song;

fn main() {
    // Opened with a double-click, the window would close before it can be read.
    if let Err(e) = run() {
        println!("{e:#}\nEnter: close");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
}

/// A song that has been opened, and then its chords.
enum News {
    Opened(Box<(Arc<Track>, TrackMeta, Option<Grid>)>),
    Chords(Vec<Chord>),
    Failed(String),
    Chosen(PathBuf),
}

/// The song everyone has now.
struct Open {
    title: String,
    artist: String,
    lyrics: Lyrics,
    grid: Option<Grid>,
    chords: Vec<Chord>,
    guessed: bool,
    rate: f64,
    secs: f64,
}

/// Counting before the song starts.
struct Count {
    /// Beats already heard.
    beats: u32,
    first: Instant,
    beat: f64,
}

impl Count {
    const BEATS: u32 = 4;
    fn at(&self, beat: u32) -> Instant {
        self.first + Duration::from_secs_f64(self.beat * beat as f64)
    }
}

struct Band {
    engine: Engine,
    room: Room,
    songs: Vec<Song>,
    /// What is being opened, by its number, so that an old one is not taken.
    opening: (u64, Option<Song>),
    news: (Sender<(u64, News)>, Receiver<(u64, News)>),
    open: Option<Open>,
    speed: f64,
    key: i32,
    voice: bool,
    repeat: Option<(f64, f64)>,
    counts: bool,
    counting: Option<Count>,
    /// Just told to start: its position is not to be trusted yet.
    fresh: Instant,
    /// Where it was sent and has not arrived yet.
    sent: Option<f64>,
    status: String,
}

fn run() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|a| a == "licences") {
        println!(
            "{}\n{}",
            include_str!("../web/LICENCES.txt"),
            include_str!("../LICENCES.txt")
        );
        return Ok(());
    }
    // For tests: no sound, and no page is opened.
    let silent = args.next_if(|a| a == "silent").is_some();
    let engine = if silent {
        Engine::silent()
    } else {
        Engine::new("")?
    };
    let (room, asks) = Room::open(PORT)?;
    let mut band = Band {
        engine,
        room,
        songs: if silent {
            Vec::new()
        } else {
            songs::of_corvio()
        },
        opening: (0, None),
        news: channel(),
        open: None,
        speed: 1.0,
        key: 0,
        voice: true,
        repeat: None,
        counts: true,
        counting: None,
        fresh: Instant::now(),
        sent: None,
        status: String::new(),
    };
    band.tell_lead();
    band.tell_now();
    if let Some(file) = args.next() {
        band.open_file(file.into());
    }
    let link = band.room.own_link();
    println!("Corvio Band\n{link}\nClose this window to close the room.");
    if silent {
        // A test cannot always read what is printed.
        std::fs::write(std::env::temp_dir().join("corvio-band-test.txt"), &link)?;
    } else {
        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &link])
            .spawn();
    }
    loop {
        match asks.recv_timeout(band.wait()) {
            Ok(todo) => band.does(todo),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        band.tick();
    }
}

/// Counted beats must be exact, and Windows may sleep 16 ms too long.
const EARLY: Duration = Duration::from_millis(17);

impl Band {
    fn wait(&self) -> Duration {
        let usual = Duration::from_millis(20);
        let Some(c) = &self.counting else {
            return usual;
        };
        let left = c.at(c.beats).saturating_duration_since(Instant::now());
        usual.min(left.saturating_sub(EARLY))
    }

    fn pos(&self) -> f64 {
        let rate = self.open.as_ref().map_or(1.0, |o| o.rate);
        let heard = self.engine.status().position() as f64 / rate;
        self.sent.unwrap_or(heard)
    }

    fn seek(&mut self, secs: f64) {
        let rate = self.open.as_ref().map_or(1.0, |o| o.rate);
        self.engine.send(Command::Seek((secs * rate) as usize));
        (self.fresh, self.sent) = (Instant::now(), Some(secs));
    }

    fn now(&self, pos: f64, playing: bool) -> Now {
        Now {
            pos,
            speed: self.speed,
            playing,
            repeat: self.repeat,
            key: self.key,
            voice: self.voice,
        }
    }

    fn tell_now(&self) {
        let now = self.now(self.pos(), self.engine.status().is_playing());
        self.room.now(now);
    }

    fn tell_lead(&self) {
        let songs: Vec<_> = self
            .songs
            .iter()
            .map(|s| (&s.title, &s.artist, s.words.is_some()))
            .collect();
        let link = self.room.link();
        let picture = link.as_deref().and_then(qr).unwrap_or_default();
        let rows: Vec<String> = picture
            .iter()
            .map(|r| r.iter().map(|d| if *d { '1' } else { '0' }).collect())
            .collect();
        self.room.lead(&serde_json::json!({
            "songs": songs, "link": link, "code": self.room.code(), "qr": rows,
            "status": self.status, "count": self.counts,
        }));
    }

    fn tell_song(&self) {
        if let Some(o) = &self.open {
            self.room
                .song(&o.title, &o.artist, &o.lyrics, &o.chords, o.guessed);
        }
    }

    fn say(&mut self, status: impl Into<String>) {
        self.status = status.into();
        self.tell_lead();
    }

    fn open_file(&mut self, path: PathBuf) {
        let known = self.songs.iter().find(|s| s.path == path).cloned();
        self.open_song(known.unwrap_or(Song {
            path,
            title: String::new(),
            artist: String::new(),
            words: None,
        }));
    }

    /// In the background; the song before goes on until this one is there.
    fn open_song(&mut self, song: Song) {
        let n = self.opening.0 + 1;
        let (path, tx) = (song.path.clone(), self.news.0.clone());
        self.opening = (n, Some(song));
        self.say("Opening");
        thread::spawn(move || {
            let (buf, meta) = match decode_file(&path) {
                Ok(x) => x,
                Err(e) => {
                    let _ = tx.send((n, News::Failed(format!("Can't open it: {e:#}"))));
                    return;
                }
            };
            let grid = tempo::grid(&buf);
            let track = Arc::new(Track::new(buf, Quiet::Cancel));
            let news = News::Opened(Box::new((track.clone(), meta, grid)));
            if tx.send((n, news)).is_ok() {
                let found = chords::guess(&track.original, grid);
                let _ = tx.send((n, News::Chords(found)));
            }
        });
    }

    fn hears(&mut self, n: u64, news: News) {
        if let News::Chosen(path) = news {
            return self.open_file(path);
        }
        if n != self.opening.0 {
            return;
        }
        match news {
            News::Opened(all) => {
                let (track, meta, grid) = *all;
                let Some(song) = self.opening.1.take() else {
                    return;
                };
                let buf = &track.original;
                let (rate, secs) = (buf.sample_rate as f64, buf.duration_secs());
                let (title, artist, lyrics) = songs::words(&song, &meta, secs);
                let file = songs::chord_file(&title, &artist, secs);
                let kept = file.and_then(|f| songs::load_chords(&f));
                self.counting = None;
                self.engine.send(Command::Pause);
                self.engine.load(track);
                (self.speed, self.key, self.voice, self.repeat) = (1.0, 0, true, None);
                self.engine.send(Command::SetSpeed(1.0));
                self.engine.send(Command::SetPitch(0.0));
                self.engine.send(Command::SetVocal(VocalMode::Original));
                self.engine.send(Command::SetRegion(None));
                (self.fresh, self.sent) = (Instant::now(), Some(0.0));
                self.open = Some(Open {
                    title,
                    artist,
                    lyrics,
                    grid,
                    guessed: kept.is_none(),
                    chords: kept.unwrap_or_default(),
                    rate,
                    secs,
                });
                self.tell_song();
                self.say("");
            }
            News::Chords(found) => {
                if let Some(o) = self.open.as_mut().filter(|o| o.guessed) {
                    o.chords = found;
                    self.tell_song();
                }
            }
            News::Failed(why) => self.say(why),
            News::Chosen(_) => {}
        }
    }

    fn does(&mut self, todo: Do) {
        match todo {
            Do::Song(i) => {
                if let Some(s) = self.songs.get(i).cloned() {
                    self.open_song(s);
                }
                return;
            }
            Do::File => {
                let tx = self.news.0.clone();
                thread::spawn(move || {
                    let sound = ["mp3", "flac", "wav", "ogg", "m4a", "aac", "opus"];
                    let ask = rfd::FileDialog::new().add_filter("Songs", &sound);
                    if let Some(path) = ask.pick_file() {
                        let _ = tx.send((0, News::Chosen(path)));
                    }
                });
                return;
            }
            Do::Count(on) => {
                self.counts = on;
                return self.tell_lead();
            }
            _ => {}
        }
        let Some(o) = self.open.as_mut() else {
            return;
        };
        let (rate, secs, grid) = (o.rate, o.secs, o.grid);
        let frame = |s: f64| (s.clamp(0.0, secs) * rate) as usize;
        match todo {
            Do::Play => self.play(),
            Do::Pause => {
                self.counting = None;
                self.engine.send(Command::Pause);
                self.fresh = Instant::now();
            }
            Do::Go(s) if s.is_finite() => {
                // On a beat, so that the count-in leads into it.
                let s = on_beat(grid, s.clamp(0.0, secs));
                self.seek(s);
                // Counting, it would start from the old place.
                self.counting = None;
            }
            Do::Speed(s) if s.is_finite() => {
                self.speed = s.clamp(0.25, 1.5);
                self.engine.send(Command::SetSpeed(self.speed));
            }
            Do::Key(k) => {
                self.key = k.clamp(-12, 12);
                self.engine.send(Command::SetPitch(self.key as f64));
            }
            Do::Voice(on) => {
                self.voice = on;
                let mode = if on {
                    VocalMode::Original
                } else {
                    VocalMode::Karaoke
                };
                self.engine.send(Command::SetVocal(mode));
            }
            Do::Repeat(None) => {
                self.repeat = None;
                self.engine.send(Command::SetRegion(None));
            }
            Do::Repeat(Some((a, b))) if a.is_finite() && b.is_finite() => {
                let (a, b) = whole_beats(grid, a.clamp(0.0, secs), b.clamp(0.0, secs), secs);
                if b - a < 0.2 {
                    return;
                }
                self.repeat = Some((a, b));
                self.engine.send(Command::SetRegion(Some(Region {
                    start: frame(a),
                    end: frame(b),
                    mode: RegionMode::Loop,
                })));
                self.counting = None;
                self.seek(a);
            }
            Do::Chords(i, text) => {
                let Some(line) = o.lyrics.lines.get(i) else {
                    return;
                };
                let Some(new) = chords::written(line, &text) else {
                    return;
                };
                let (Some(a), Some(b)) = (line.start, line.end) else {
                    return;
                };
                change(&mut o.chords, a, b, new);
                o.guessed = false;
                let saved = songs::chord_file(&o.title, &o.artist, secs)
                    .map_or(Ok(()), |f| songs::save_chords(&f, &o.chords));
                self.tell_song();
                if let Err(e) = saved {
                    self.say(format!("The chords were not saved: {e}"));
                }
            }
            _ => {}
        }
    }

    fn play(&mut self) {
        let Some(o) = &self.open else { return };
        if self.counting.is_some() || self.engine.status().is_playing() {
            return;
        }
        let mut pos = self.pos();
        if pos >= o.secs - 0.1 {
            pos = self.repeat.map_or(0.0, |r| r.0);
            self.seek(pos);
        }
        let Some(o) = &self.open else { return };
        self.fresh = Instant::now();
        if !self.counts {
            self.engine.send(Command::Play);
            return;
        }
        let beat = o.grid.map_or(0.6, |g| g.beat) / self.speed;
        // Phones have to hear of it before the first beat.
        let count = Count {
            beats: 0,
            first: Instant::now() + Duration::from_millis(250),
            beat,
        };
        let late = Duration::from_secs_f64(self.engine.status().delay().clamp(0.0, 0.5));
        self.room
            .starts(self.now(pos, true), count.at(Count::BEATS) + late, beat);
        self.counting = Some(count);
    }

    fn tick(&mut self) {
        while let Ok((n, news)) = self.news.1.try_recv() {
            self.hears(n, news);
        }
        if let Some(c) = &mut self.counting {
            let at = c.at(c.beats);
            if Instant::now() + EARLY < at {
                return;
            }
            while Instant::now() < at {
                thread::yield_now();
            }
            if c.beats < Count::BEATS {
                let note = if c.beats == 0 { 96 } else { 84 };
                self.engine
                    .send(Command::Press(note, Sound::Keys, Some(0.05)));
                c.beats += 1;
                return;
            }
            self.engine.send(Command::Play);
            self.counting = None;
            self.fresh = Instant::now();
            return;
        }
        // The engine takes a moment to do what it was told.
        if self.fresh.elapsed() > Duration::from_millis(120) {
            self.sent = None;
            self.tell_now();
        }
        self.engine.link().collect_garbage();
    }
}

/// The beat this moment belongs to. A word may begin a little before its own.
fn on_beat(grid: Option<Grid>, at: f64) -> f64 {
    let beat = |g: Grid| g.first + ((at + 0.1 - g.first) / g.beat).floor() * g.beat;
    grid.map(beat).filter(|t| *t >= 0.0).unwrap_or(at)
}

/// A repeated part keeps the rhythm only if it is whole beats long.
fn whole_beats(grid: Option<Grid>, a: f64, b: f64, secs: f64) -> (f64, f64) {
    let Some(g) = grid else { return (a, b) };
    let from = on_beat(grid, a);
    let beats = ((b - from) / g.beat).round().max(1.0);
    let to = from + beats * g.beat;
    if to > secs {
        return (a, b);
    }
    (from, to)
}

/// Other chords between two moments. What sounded there before goes on
/// afterwards.
fn change(all: &mut Vec<Chord>, a: f64, b: f64, new: Vec<Chord>) {
    let before = all.iter().rev().find(|c| c.0 <= b).cloned();
    let starts = all.iter().any(|c| (c.0 - b).abs() < 0.05);
    all.retain(|c| c.0 < a - 0.001 || c.0 >= b - 0.001);
    if let Some((_, name)) = before.filter(|_| !starts) {
        if new.last().is_some_and(|n| n.1 != name) {
            all.push((b, name));
        }
    }
    all.extend(new);
    all.sort_by(|x, y| x.0.total_cmp(&y.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_whole_beats_long() {
        let g = Some(Grid {
            first: 0.2,
            beat: 0.5,
        });
        let (a, b) = whole_beats(g, 2.3, 4.05, 60.0);
        assert!((a - 2.2).abs() < 1e-9 && (b - 4.2).abs() < 1e-9, "{a} {b}");
        // A word just before its beat belongs to it.
        assert!((whole_beats(g, 2.15, 4.0, 60.0).0 - 2.2).abs() < 1e-9);
        assert_eq!(whole_beats(None, 1.0, 2.0, 60.0), (1.0, 2.0));
        assert_eq!(whole_beats(g, 0.0, 1.0, 60.0), (0.0, 1.0));
    }

    #[test]
    fn a_changed_line_leaves_the_others() {
        let c = |t: f64, n: &str| (t, n.to_string());
        let mut all = vec![c(0.0, "C"), c(5.0, "F"), c(12.0, "G")];
        change(&mut all, 4.0, 8.0, vec![c(4.0, "Am")]);
        assert_eq!(all, [c(0.0, "C"), c(4.0, "Am"), c(8.0, "F"), c(12.0, "G")]);
        change(&mut all, 4.0, 8.0, Vec::new());
        assert_eq!(all, [c(0.0, "C"), c(8.0, "F"), c(12.0, "G")]);
    }
}
