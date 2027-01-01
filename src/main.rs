//! Corvio Band: play a song here and show its words on phones on the same
//! Wi-Fi. The words come from the .lrc beside the song. It also tells how long
//! each phone's screen has stayed on.
mod room;

use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use corvio_core::audio::buffer::{Quiet, Track};
use corvio_core::audio::decode::decode_file;
use corvio_core::audio::engine::{Command, Engine, Region, RegionMode};
use corvio_core::lyrics::lrc;
use room::{qr, Now, Room, PORT};

fn main() {
    // Opened with a double-click, the window would close before it can be read.
    if let Err(e) = play() {
        println!("{e:#}\nEnter: close");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
}

fn play() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let song = match args.next() {
        Some(s) => s,
        None => {
            println!("Corvio Band. Pull a song onto this window, then press Enter.");
            let mut s = String::new();
            std::io::stdin().read_line(&mut s)?;
            s.trim().trim_matches('"').to_string()
        }
    };
    let song = std::path::PathBuf::from(song);
    let silent = args.next().is_some_and(|a| a == "silent");
    let (buf, _) = decode_file(&song)?;
    let (rate, secs) = (buf.sample_rate as f64, buf.duration_secs());
    let words = std::fs::read_to_string(song.with_extension("lrc")).unwrap_or_else(|_| {
        println!("No .lrc file with the words beside the song.");
        String::new()
    });
    let mut lyrics = lrc::parse(&words);
    lyrics.compute_ends(secs);
    let engine = if silent {
        Engine::silent()
    } else {
        Engine::new("")?
    };
    engine.load(Arc::new(Track::new(buf, Quiet::Same)));

    let room = Room::open(PORT)?;
    let name = song.file_stem().unwrap_or_default().to_string_lossy();
    room.song(
        lyrics.title.as_deref().unwrap_or(&name),
        lyrics.artist.as_deref().unwrap_or_default(),
        &lyrics,
    );
    match room.link() {
        Some(link) => {
            let mut rows = qr(&link).unwrap_or_default();
            // The white border scanners need.
            let blank = vec![false; rows.len()];
            rows.splice(0..0, [blank.clone(), blank.clone()]);
            rows.extend([blank.clone(), blank]);
            for pair in rows.chunks(2) {
                let lower = |x: usize| pair.get(1).is_some_and(|r| r[x]);
                let cell = |x: usize| match (pair[0][x], lower(x)) {
                    (true, true) => '\u{2588}',
                    (true, false) => '\u{2580}',
                    (false, true) => '\u{2584}',
                    (false, false) => ' ',
                };
                let row: String = (0..pair[0].len()).map(cell).collect();
                println!("\x1b[30;107m    {row}    \x1b[0m");
            }
            println!("{link}");
        }
        None => println!("No network. Port {}, code {}", room.port(), room.code()),
    }
    println!("Enter: play or pause. go 30, speed 0.75, loop 10 20, loop, licences, quit");

    let (tx, typed) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    let (mut speed, mut repeat) = (1.0, None);
    let mut seen = Vec::new();
    let mut told = Instant::now();
    loop {
        match typed.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => {
                let mut w = line.split_whitespace();
                let what = w.next().unwrap_or("");
                let n: Vec<f64> = w.filter_map(|x| x.parse().ok()).collect();
                let frame = |s: f64| (s.clamp(0.0, secs) * rate) as usize;
                match (what, n.as_slice()) {
                    ("", _) if engine.status().is_playing() => engine.send(Command::Pause),
                    ("", _) => engine.send(Command::Play),
                    ("go", [s]) => engine.send(Command::Seek(frame(*s))),
                    ("speed", [s]) => {
                        speed = s.clamp(0.25, 2.0);
                        engine.send(Command::SetSpeed(speed));
                    }
                    ("loop", [a, b]) if a < b => {
                        repeat = Some((*a, *b));
                        engine.send(Command::PlayRegion(Region {
                            start: frame(*a),
                            end: frame(*b),
                            mode: RegionMode::Loop,
                        }));
                    }
                    ("loop", []) => {
                        repeat = None;
                        engine.send(Command::SetRegion(None));
                    }
                    ("quit", _) => return Ok(()),
                    ("licences", _) => println!(
                        "{}\n{}",
                        include_str!("../web/LICENCES.txt"),
                        include_str!("../LICENCES.txt")
                    ),
                    _ => println!("?"),
                }
                // Let the engine take it up before its position is read.
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            // Nothing left to read: go on until the program is stopped.
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
        let s = engine.status();
        room.now(Now {
            pos: s.position() as f64 / rate,
            speed,
            playing: s.is_playing(),
            repeat,
        });
        let phones = room.phones();
        let state: Vec<bool> = phones.iter().map(|p| p.awake).collect();
        if state != seen || (!state.is_empty() && told.elapsed() > Duration::from_secs(60)) {
            for (i, p) in phones.iter().enumerate() {
                let screen = if p.awake { "on" } else { "OFF or page hidden" };
                let (min, sec) = (p.here as u64 / 60, p.here as u64 % 60);
                println!(
                    "phone {}: here {min}:{sec:02}, screen {screen}, answers in {:.0} ms",
                    i + 1,
                    p.trip
                );
            }
            if phones.is_empty() {
                println!("no phones");
            }
            (seen, told) = (state, Instant::now());
        }
    }
}
