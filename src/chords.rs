//! Chords: guessed from the sound, or written above the words as in ChordPro
//! ("[Am]Sing it [F]back").
use corvio_core::audio::buffer::AudioBuffer;
use corvio_core::dsp::tempo::Grid;
use corvio_core::lyrics::lrc::LyricLine;
use corvio_core::practice::harmony::{chroma, Key};

/// When it starts, in seconds, and its name.
pub type Chord = (f64, String);

const SHARPS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const FLATS: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];

/// Major and minor chords, one for each beat at most.
/// shortcut: no sevenths and no silence, until real songs with known chords
/// are there to measure them with.
pub fn guess(sound: &AudioBuffer, grid: Option<Grid>) -> Vec<Chord> {
    let sounds = chroma(sound);
    let long = sound.duration_secs();
    let beat = grid.map_or(0.5, |g| g.beat);
    let first = grid.map_or(0.0, |g| g.first.rem_euclid(g.beat));
    let beats = ((long - first) / beat) as usize;
    if beats == 0 {
        return Vec::new();
    }
    let key = Key::find(&sounds, &[]);
    // The first twelve are major, the others minor.
    let fits = |k: usize| -> [f32; 24] {
        let at = |b: usize| ((first + b as f64 * beat) * 10.0) as usize;
        let part = &sounds[at(k).min(sounds.len())..at(k + 1).min(sounds.len())];
        let mut c = [0f32; 12];
        for s in part {
            for (c, s) in c.iter_mut().zip(s) {
                *c += s;
            }
        }
        let all = c.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
        std::array::from_fn(|i| {
            let (root, minor) = (i % 12, i >= 12);
            let notes = [0, if minor { 3 } else { 4 }, 7].map(|n| (root + n) % 12);
            let own = notes.iter().all(|n| key.has(*n as i32));
            let sum: f32 = notes.iter().map(|n| c[*n]).sum();
            sum / 3f32.sqrt() / all + if own { 0.04 } else { 0.0 }
        })
    };
    // The best way through all beats, where a change has its price.
    const CHANGE: f32 = 0.25;
    let mut sum = fits(0);
    let mut came = Vec::with_capacity(beats);
    for k in 1..beats {
        let best = (0..24)
            .max_by(|a, b| sum[*a].total_cmp(&sum[*b]))
            .unwrap_or(0);
        let now = fits(k);
        let from: [usize; 24] = std::array::from_fn(|i| {
            if sum[i] >= sum[best] - CHANGE {
                i
            } else {
                best
            }
        });
        sum = std::array::from_fn(|i| {
            let price = if from[i] == i { 0.0 } else { CHANGE };
            sum[from[i]] - price + now[i]
        });
        came.push(from);
    }
    let mut i = (0..24)
        .max_by(|a, b| sum[*a].total_cmp(&sum[*b]))
        .unwrap_or(0);
    let mut way = vec![i];
    for from in came.iter().rev() {
        i = from[i];
        way.push(i);
    }
    way.reverse();
    // Flats where the key is written with them.
    let major = (key.tonic + if key.minor { 3 } else { 0 }).rem_euclid(12);
    let names = if [1, 3, 5, 8, 10].contains(&major) {
        FLATS
    } else {
        SHARPS
    };
    let mut out: Vec<Chord> = Vec::new();
    let mut last = None;
    for (k, i) in way.into_iter().enumerate() {
        if last != Some(i) {
            let minor = if i >= 12 { "m" } else { "" };
            let at = if k == 0 { 0.0 } else { first + k as f64 * beat };
            out.push((at, format!("{}{minor}", names[i % 12])));
            last = Some(i);
        }
    }
    out
}

/// Whether this can be a chord: a note, then a few signs.
pub fn is_chord(s: &str) -> bool {
    s.len() <= 12
        && s.starts_with(|c| ('A'..='G').contains(&c))
        && s.chars()
            .skip(1)
            .all(|c| c.is_ascii_alphanumeric() || "#+-/()°ø".contains(c))
}

/// The chords someone wrote into a line, put in time by the words they stand
/// before. None if something in brackets is no chord.
pub fn written(line: &LyricLine, text: &str) -> Option<Vec<Chord>> {
    let (start, end) = (line.start?, line.end?);
    let mut plain = String::new();
    let mut found = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('[') {
        let (name, after) = after.split_once(']')?;
        let name = name.trim();
        if !is_chord(name) {
            return None;
        }
        plain.push_str(before);
        found.push((plain.trim_end().chars().count(), name.to_string()));
        rest = after;
    }
    plain.push_str(rest);
    // Where each word of the line begins, in letters.
    let mut words = Vec::new();
    let mut letters = 0;
    for w in &line.words {
        words.push((letters, w.start));
        letters += w.text.trim().chars().count() + 1;
    }
    let all = line.text.chars().count().max(1) as f64;
    let sung = plain.trim_end().chars().count();
    let (last, n) = (words.last().map_or(start, |w| w.1), found.len());
    let mut out: Vec<Chord> = Vec::new();
    for (i, (at, name)) in found.into_iter().enumerate() {
        let t = if at >= sung && sung > 0 {
            // After the last word: shared out until the next line.
            let left = (n - i) as f64;
            let from = out.last().map_or(last, |c| c.0.max(last));
            from + (end - from) / (left + 1.0)
        } else if let Some(w) = words.iter().rev().find(|w| w.0 <= at + 1) {
            w.1
        } else {
            start + (end - start) * (at as f64 / all).min(1.0)
        };
        out.push((t.max(start), name));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use corvio_core::audio::decode::decode_file;
    use corvio_core::dsp::tempo;
    use corvio_core::lyrics::lrc;

    /// The demo song's chords are known: make_demo.py wrote them.
    #[test]
    fn the_demo_songs_chords_are_found() {
        let (buf, _) = decode_file("demo/Corvio Demo - Line by Line.wav".as_ref()).unwrap();
        let grid = tempo::grid(&buf);
        let found = guess(&buf, grid);
        println!("{grid:?} {found:?}");
        let at = |t: f64| found.iter().rev().find(|c| c.0 <= t).unwrap().1.clone();
        // The middle of each half of the first line: C, then A minor.
        assert_eq!((at(3.9), at(6.6)), ("C".into(), "Am".into()));
    }

    #[test]
    fn chords_are_read_from_a_line() {
        let mut l = lrc::parse("[00:10.00]<00:10.00>Sing <00:11.00>it <00:12.00>back\n[00:16.00]x");
        l.compute_ends(20.0);
        let line = &l.lines[0];
        let c = written(line, "[Am]Sing it [F/A]back [G][C]").unwrap();
        let names: Vec<_> = c.iter().map(|c| c.1.as_str()).collect();
        assert_eq!(names, ["Am", "F/A", "G", "C"]);
        assert_eq!((c[0].0, c[1].0), (10.0, 12.0));
        assert!(c[2].0 > 12.0 && c[3].0 > c[2].0 && c[3].0 < 16.0, "{c:?}");
        // Without word times: by letters.
        let mut l = lrc::parse("[00:10.00]Sing it\n[00:17.00]x");
        l.compute_ends(20.0);
        let c = written(&l.lines[0], "Sing [Em7]it").unwrap();
        assert!((c[0].0 - 14.0).abs() < 1.1, "{c:?}");
        assert_eq!(written(line, "[<b>]Sing"), None);
        assert_eq!(written(line, "no chords"), Some(Vec::new()));
    }
}
