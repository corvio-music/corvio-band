//! A room: everyone on the same Wi-Fi sees their part of the song this
//! computer plays, each by their own clock, and can start, slow down and repeat
//! it. The sound is never sent.
//!
//! One port serves the page (`web/room.html`) and the WebSocket behind it.
//! Each connection has its own thread, so a phone asking for the time is
//! answered at once and a slow one holds up nobody. The network part began as
//! `gigcraft-live-net` by Sven Würth (MIT, see `web/LICENCES.txt`); the code,
//! the clock and the song position are ours.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Message, WebSocket};

use crate::chords::Chord;
use corvio_core::lyrics::lrc::Lyrics;

pub const PORT: u16 = 8787;
const PAGE: &str = include_str!("../web/room.html");
const NO_SLEEP: &str = include_str!("../web/nosleep.min.js");

/// How long a new position may wait before it is sent.
const TURN: Duration = Duration::from_millis(20);
/// A phone asks for the time every two seconds. Quiet for longer: it is gone.
const GONE: Duration = Duration::from_secs(12);
/// Phones and pages being loaded, together.
const MOST: usize = 32;
/// Phones may be this far off before they are told, in seconds of the song.
const NEAR: f64 = 0.03;
/// No 0/O or 1/I/L, which look alike.
const LETTERS: &[u8; 31] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

/// What the song is doing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Now {
    /// Seconds into the song.
    pub pos: f64,
    pub speed: f64,
    pub playing: bool,
    /// The part being repeated, from and to in seconds.
    pub repeat: Option<(f64, f64)>,
    /// Semitones up or down.
    pub key: i32,
    /// The singer is heard, not only the band.
    pub voice: bool,
}

/// What someone in the room asks for.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Do {
    Play,
    Pause,
    /// To this second of the song.
    Go(f64),
    Speed(f64),
    Repeat(Option<(f64, f64)>),
    Key(i32),
    Voice(bool),
    /// Count four beats before the song starts.
    Count(bool),
    /// The chords of a line, written as in ChordPro.
    Chords(usize, String),
    /// A line is hard for them, or no longer.
    Hard(usize),
    /// Only on this computer: whether phones may do the above.
    Open(bool),
    /// Only on this computer: another song, by its place in the list.
    Song(usize),
    /// Only on this computer: choose a file.
    File,
}

impl Now {
    /// Where the song will be after so many seconds. The page does the same sum.
    fn after(&self, secs: f64) -> f64 {
        if !self.playing {
            return self.pos;
        }
        let p = self.pos + secs * self.speed;
        match self.repeat {
            Some((a, b)) if b > a && self.pos < b && p >= b => a + (p - a) % (b - a),
            _ => p,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Phone {
    pub name: String,
    /// What they play: voice, guitar and so on.
    pub part: String,
    /// The page on this computer.
    pub lead: bool,
    /// Seconds since it joined.
    pub here: f64,
    /// Its page can be seen: the screen is on.
    pub awake: bool,
    /// Its quickest answer lately, there and back, in milliseconds. Its clock
    /// is off by half of that at most.
    pub trip: f64,
}

/// What a phone sends. Its own time, to get ours back; who it is; or what it
/// wants done.
#[derive(Deserialize)]
struct Says {
    ask: Option<f64>,
    #[serde(default)]
    trip: f64,
    #[serde(default)]
    awake: bool,
    me: Option<(String, String)>,
    #[serde(rename = "do")]
    todo: Option<Do>,
}

/// The last message of each kind and its number, for whoever has not had it.
#[derive(Default)]
struct Said {
    song: (u64, Arc<str>),
    now: (u64, Arc<str>),
    people: (u64, Arc<str>),
    /// Only for this computer: how to join, and its songs.
    lead: (u64, Arc<str>),
    last: Option<(Now, Instant)>,
}

/// Who finds which line hard, and for which song.
#[derive(Default)]
struct Hard {
    song: String,
    lines: BTreeMap<usize, BTreeSet<String>>,
}

struct Shared {
    code: String,
    /// Known only to the page this computer opens for itself.
    key: String,
    /// Phones may start, slow down and repeat the song.
    free: AtomicBool,
    hard: Mutex<Hard>,
    asked: Mutex<Sender<Do>>,
    epoch: Instant,
    stop: AtomicBool,
    open: AtomicUsize,
    said: Mutex<Said>,
    phones: Mutex<BTreeMap<usize, (Instant, Phone)>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// Milliseconds since the room opened: the clock all phones follow.
    fn ms(&self, t: Instant) -> f64 {
        t.duration_since(self.epoch).as_secs_f64() * 1000.0
    }

    /// Tell everyone who is here and what is hard.
    fn tell_people(&self) {
        let people: Vec<_> = lock(&self.phones)
            .values()
            .map(|(_, p)| {
                serde_json::json!({
                    "name": p.name, "part": p.part, "awake": p.awake, "lead": p.lead
                })
            })
            .collect();
        let hard: Vec<_> = {
            let h = lock(&self.hard);
            h.lines.iter().map(|(l, n)| (*l, n.clone())).collect()
        };
        let free = self.free.load(Ordering::Relaxed);
        let text = serde_json::json!({"people": people, "hard": hard, "free": free}).to_string();
        let mut said = lock(&self.said);
        if *said.people.1 != *text {
            said.people = (said.people.0 + 1, text.into());
        }
    }

    /// What someone wants. Most of it is for whoever plays the song.
    fn does(&self, id: usize, lead: bool, todo: Do) {
        match todo {
            Do::Hard(line) => {
                let Some(name) = lock(&self.phones).get(&id).map(|p| p.1.name.clone()) else {
                    return;
                };
                let mut h = lock(&self.hard);
                let names = h.lines.entry(line).or_default();
                if !names.remove(&name) && names.len() < MOST {
                    names.insert(name);
                }
                h.lines.retain(|_, n| !n.is_empty());
                // Nobody has more lines than this in a song.
                while h.lines.len() > 1000 {
                    h.lines.pop_last();
                }
                drop(h);
                self.tell_people();
            }
            Do::Open(free) if lead => {
                self.free.store(free, Ordering::Relaxed);
                self.tell_people();
            }
            Do::Open(_) => {}
            Do::Song(_) | Do::File if !lead => {}
            _ if !lead && !self.free.load(Ordering::Relaxed) => {}
            todo => {
                let _ = lock(&self.asked).send(todo);
            }
        }
    }
}

/// Open while it is held.
pub struct Room {
    shared: Arc<Shared>,
    port: u16,
}

impl Room {
    /// On this port, or on any free one if it is taken.
    /// Also what the people in it ask for.
    pub fn open(port: u16) -> io::Result<(Self, Receiver<Do>)> {
        let any = Ipv4Addr::UNSPECIFIED;
        let listener = TcpListener::bind((any, port)).or_else(|_| TcpListener::bind((any, 0)))?;
        let port = listener.local_addr()?.port();
        let (asked, asks) = channel();
        let shared = Arc::new(Shared {
            code: new_code(),
            key: new_code() + &new_code(),
            free: AtomicBool::new(true),
            hard: Mutex::default(),
            asked: Mutex::new(asked),
            epoch: Instant::now(),
            stop: AtomicBool::new(false),
            open: AtomicUsize::new(0),
            said: Mutex::default(),
            phones: Mutex::default(),
        });
        let s = shared.clone();
        thread::Builder::new()
            .name("room".into())
            .spawn(move || accept(&listener, &s))?;
        shared.tell_people();
        Ok((Self { shared, port }, asks))
    }

    /// What someone types who can't scan the picture.
    pub fn code(&self) -> &str {
        &self.shared.code
    }

    #[cfg(test)]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The address with the code in it, for the QR picture. None without a
    /// network.
    pub fn link(&self) -> Option<String> {
        // The code stands after the #, so it is not in the page request.
        Some(format!(
            "http://{}:{}/#{}",
            own_address()?,
            self.port,
            self.code()
        ))
    }

    /// The page for this computer itself, which may choose the song.
    pub fn own_link(&self) -> String {
        let (port, code, key) = (self.port, self.code(), &self.shared.key);
        format!("http://127.0.0.1:{port}/#{code}.{key}")
    }

    /// Only for the page on this computer.
    pub fn lead(&self, news: &serde_json::Value) {
        let mut said = lock(&self.shared.said);
        said.lead = (said.lead.0 + 1, news.to_string().into());
    }

    /// Another song, or other words or chords for it. `guessed`: nobody has
    /// looked at the chords yet.
    pub fn song(
        &self,
        title: &str,
        artist: &str,
        lyrics: &Lyrics,
        chords: &[Chord],
        guessed: bool,
    ) {
        let lines: Vec<_> = lyrics
            .lines
            .iter()
            .map(|l| {
                let words: Vec<_> = l.words.iter().map(|w| (w.start, w.text.trim())).collect();
                serde_json::json!({"start": l.start, "end": l.end, "text": l.text, "words": words})
            })
            .collect();
        let text = serde_json::json!({"song": {
            "title": title, "artist": artist, "lines": lines, "chords": chords, "guessed": guessed
        }});
        let song = format!("{title}\n{artist}\n{}", lines.len());
        {
            let mut h = lock(&self.shared.hard);
            if h.song != song {
                *h = Hard {
                    song,
                    ..Default::default()
                };
            }
        }
        self.shared.tell_people();
        let mut said = lock(&self.shared.said);
        said.song = (said.song.0 + 1, text.to_string().into());
    }

    /// Where the song is. Call it as often as you like: phones are only told
    /// what they can't work out themselves.
    pub fn now(&self, now: Now) {
        let t = Instant::now();
        let mut said = lock(&self.shared.said);
        if let Some((old, then)) = said.last {
            let same = Now {
                pos: now.pos,
                ..old
            } == now;
            let off = old.after(t.duration_since(then).as_secs_f64()) - now.pos;
            // At the seam of a repeated part, both ends are the same moment.
            let off = match now.repeat {
                Some((a, b)) if now.playing => off.abs().min((off.abs() - (b - a)).abs()),
                _ => off.abs(),
            };
            if same && off <= NEAR {
                return;
            }
        }
        said.last = Some((now, t));
        let text = serde_json::json!({"now": now, "at": self.shared.ms(t)});
        said.now = (said.now.0 + 1, text.to_string().into());
    }

    /// The song will start at this moment, after four beats of so many seconds.
    pub fn starts(&self, now: Now, at: Instant, beat: f64) {
        let mut said = lock(&self.shared.said);
        said.last = Some((now, at));
        let text = serde_json::json!({"now": now, "at": self.shared.ms(at), "beat": beat});
        said.now = (said.now.0 + 1, text.to_string().into());
    }

    /// Everyone here, in the order they came.
    #[cfg(test)]
    pub fn phones(&self) -> Vec<Phone> {
        let here = |(since, p): &(Instant, Phone)| Phone {
            here: since.elapsed().as_secs_f64(),
            ..p.clone()
        };
        lock(&self.shared.phones).values().map(here).collect()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        // Wakes the thread that waits for connections, so that it ends.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

fn new_code() -> String {
    // The standard library seeds these from the system's random numbers.
    let mut n = HashMap::<(), ()>::new().hasher().build_hasher().finish();
    let mut letter = || {
        let c = LETTERS[(n % 31) as usize] as char;
        n /= 31;
        c
    };
    (0..6).map(|_| letter()).collect()
}

/// This computer's address on the Wi-Fi. Nothing is sent: a UDP socket only
/// asks Windows which way it would go.
/// shortcut: one address, a list if someone's VPN takes the first place.
fn own_address() -> Option<Ipv4Addr> {
    // Towards the internet, or to the phones on this computer's own hotspot.
    ["192.0.2.1:9", "192.168.137.2:9"].iter().find_map(|to| {
        let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        s.connect(to).ok()?;
        match s.local_addr().ok()?.ip() {
            std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
            _ => None,
        }
    })
}

/// Rows of a QR picture, true for dark. None if the text is too long.
pub fn qr(text: &str) -> Option<Vec<Vec<bool>>> {
    let code = qrcode::QrCode::new(text).ok()?;
    let dark = |c: &qrcode::Color| *c == qrcode::Color::Dark;
    let colours = code.to_colors();
    let rows = colours.chunks(code.width());
    Some(rows.map(|r| r.iter().map(dark).collect()).collect())
}

/// Counts a connection for as long as it is held.
struct Place(Arc<Shared>);
impl Drop for Place {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::Relaxed);
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    let mut id = 0;
    loop {
        let got = listener.accept();
        if shared.stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok((stream, _)) = got else {
            thread::sleep(TURN);
            continue;
        };
        let taken = shared.open.fetch_add(1, Ordering::Relaxed);
        let place = Place(shared.clone());
        if taken >= MOST {
            continue;
        }
        id += 1;
        let _ = thread::Builder::new()
            .name("room phone".into())
            .spawn(move || serve(stream, &place.0, id));
    }
}

fn serve(stream: TcpStream, shared: &Shared, id: usize) {
    let _ = stream.set_nodelay(true);
    // A phone that went dark stops reading; don't wait for it for ever.
    if stream.set_read_timeout(Some(TURN)).is_err()
        || stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .is_err()
    {
        return;
    }
    let Some(first) = first_line(&stream) else {
        return;
    };
    let mut parts = first.split(' ');
    let (method, path) = (parts.next(), parts.next().unwrap_or("/"));
    let (path, code) = path.split_once('?').unwrap_or((path, ""));
    if path != "/ws" {
        let _ = page(stream, method == Some("GET"), path);
        return;
    }
    let small = WebSocketConfig::default()
        .max_message_size(Some(4096))
        .max_frame_size(Some(4096));
    // The handshake reads in one go; a slow phone gets longer for it.
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let Ok(mut ws) = tungstenite::accept_with_config(stream, Some(small)) else {
        return;
    };
    let _ = ws.get_ref().set_read_timeout(Some(TURN));
    let here = ws.get_ref().peer_addr().is_ok_and(|a| a.ip().is_loopback());
    let (code, key) = code.split_once('.').unwrap_or((code, ""));
    let lead = here && key == shared.key;
    if !code.eq_ignore_ascii_case(&shared.code) {
        // Guessing gets slow, and the page can say what is wrong.
        read_on(&mut ws);
        let _ = ws.send(Message::text(r#"{"wrong":true}"#));
        let _ = ws.close(None);
        read_on(&mut ws);
        return;
    }
    let phone = Phone {
        name: String::new(),
        part: String::new(),
        lead,
        here: 0.0,
        awake: true,
        trip: 0.0,
    };
    lock(&shared.phones).insert(id, (Instant::now(), phone));
    shared.tell_people();
    let _ = talk(&mut ws, shared, id, lead);
    lock(&shared.phones).remove(&id);
    shared.tell_people();
}

/// Read for a second at most, and throw it away. Closing with something unread
/// would make Windows drop our last message too.
fn read_on(ws: &mut WebSocket<TcpStream>) {
    let from = Instant::now();
    while from.elapsed() < Duration::from_secs(1) {
        match ws.read() {
            Err(tungstenite::Error::Io(e)) if waiting(&e) => {}
            Err(_) => return,
            Ok(_) => {}
        }
    }
}

/// The request line, left in place: the handshake reads it again.
fn first_line(stream: &TcpStream) -> Option<String> {
    let until = Instant::now() + Duration::from_secs(3);
    let mut buf = [0u8; 512];
    while Instant::now() < until {
        match stream.peek(&mut buf) {
            Ok(0) => return None,
            Ok(n) => {
                let text = String::from_utf8_lossy(&buf[..n]);
                if let Some((line, _)) = text.split_once("\r\n") {
                    return Some(line.to_string());
                }
                if n == buf.len() {
                    return None;
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) if waiting(&e) => {}
            Err(_) => return None,
        }
    }
    None
}

fn waiting(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

fn page(mut stream: TcpStream, get: bool, path: &str) -> io::Result<()> {
    // Read the rest of the request first, or closing would cut the answer off.
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut head = BufReader::new(&stream).take(16 * 1024);
    let mut line = Vec::new();
    while head.read_until(b'\n', &mut line)? > 2 {
        line.clear();
    }
    let (status, kind, body) = match path {
        _ if !get => ("405 Method Not Allowed", "text/plain", ""),
        "/" => ("200 OK", "text/html", PAGE),
        "/nosleep.min.js" => ("200 OK", "text/javascript", NO_SLEEP),
        _ => ("404 Not Found", "text/plain", ""),
    };
    let rules = "default-src 'none'; script-src 'self' 'unsafe-inline'; \
                 style-src 'unsafe-inline'; connect-src ws:; media-src data:";
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: {rules}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Until the phone or the room is gone.
fn talk(
    ws: &mut WebSocket<TcpStream>,
    shared: &Shared,
    id: usize,
    lead: bool,
) -> tungstenite::Result<()> {
    let (mut song, mut now, mut people, mut own) = (0, 0, 0, 0);
    let mut heard = Instant::now();
    while heard.elapsed() < GONE {
        if shared.stop.load(Ordering::Relaxed) {
            ws.close(None)?;
            return ws.flush();
        }
        let news: Vec<Arc<str>> = {
            let said = lock(&shared.said);
            let all = [
                (&said.song, &mut song, true),
                (&said.now, &mut now, true),
                (&said.people, &mut people, true),
                (&said.lead, &mut own, lead),
            ];
            all.into_iter()
                .filter(|(s, had, may)| *may && s.0 != **had)
                .map(|(s, had, _)| {
                    *had = s.0;
                    s.1.clone()
                })
                .collect()
        };
        for text in news {
            ws.send(Message::text(&*text))?;
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                let at = Instant::now();
                heard = at;
                let Ok(says) = serde_json::from_str::<Says>(&t) else {
                    continue;
                };
                if let Some(ask) = says.ask {
                    let mut changed = false;
                    if let Some((_, p)) = lock(&shared.phones).get_mut(&id) {
                        changed = p.awake != says.awake;
                        (p.awake, p.trip) = (says.awake, says.trip);
                    }
                    if changed {
                        shared.tell_people();
                    }
                    let answer = serde_json::json!({"ask": ask, "host": shared.ms(at)});
                    ws.send(Message::text(answer.to_string()))?;
                }
                if let Some((name, part)) = says.me {
                    let short = |s: &str| s.trim().chars().take(20).collect::<String>();
                    if let Some((_, p)) = lock(&shared.phones).get_mut(&id) {
                        (p.name, p.part) = (short(&name), short(&part));
                    }
                    shared.tell_people();
                }
                if let Some(todo) = says.todo {
                    shared.does(id, lead, todo);
                }
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if waiting(&e) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use corvio_core::lyrics::lrc;
    use serde_json::Value;

    type Client = WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>;

    fn join(room: &Room, code: &str) -> Client {
        let url = format!("ws://127.0.0.1:{}/ws?{code}", room.port());
        tungstenite::connect(url).unwrap().0
    }

    fn hear(ws: &mut Client) -> Value {
        serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap()
    }

    /// The next message with this in it.
    fn hear_of(ws: &mut Client, what: &str) -> Value {
        loop {
            let v = hear(ws);
            if !v[what].is_null() {
                return v;
            }
        }
    }

    fn say(ws: &mut Client, what: &str) {
        ws.send(Message::text(what)).unwrap();
    }

    fn get(room: &Room, path: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", room.port())).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    const PLAYS: Now = Now {
        pos: 10.0,
        speed: 0.5,
        playing: true,
        repeat: None,
        key: 0,
        voice: true,
    };

    #[test]
    fn position_goes_on_and_repeats() {
        assert_eq!(PLAYS.after(4.0), 12.0);
        let paused = Now {
            playing: false,
            ..PLAYS
        };
        assert_eq!(paused.after(4.0), 10.0);
        let part = Now {
            repeat: Some((9.0, 11.0)),
            ..PLAYS
        };
        assert_eq!(part.after(1.0), 10.5);
        assert_eq!(part.after(2.0), 9.0);
        assert_eq!(part.after(7.0), 9.5);
        // Begun behind the part: it goes on to the end of the song.
        let behind = Now {
            repeat: Some((2.0, 4.0)),
            ..PLAYS
        };
        assert_eq!(behind.after(4.0), 12.0);
    }

    #[test]
    fn a_phone_gets_song_place_and_time() {
        let (room, _asks) = Room::open(0).unwrap();
        let l = lrc::parse("[00:01.00]<00:01.00>One <00:02.00>two\n[00:03.00]Three");
        room.song("Title", "Artist", &l, &[(1.0, "Am".into())], true);
        room.now(PLAYS);
        let mut ws = join(&room, &room.code().to_lowercase());
        let song = hear(&mut ws);
        assert_eq!(song["song"]["title"], "Title");
        assert_eq!(song["song"]["lines"][0]["words"][1][1], "two");
        assert_eq!(song["song"]["chords"][0][1], "Am");
        let now = hear(&mut ws);
        assert_eq!(now["now"]["pos"], 10.0);

        ws.send(Message::text(r#"{"ask":7.5,"trip":3,"awake":false}"#))
            .unwrap();
        let answer = hear_of(&mut ws, "ask");
        assert_eq!(answer["ask"], 7.5);
        assert!(answer["host"].as_f64().unwrap() >= now["at"].as_f64().unwrap());
        let phones = room.phones();
        assert_eq!((phones.len(), phones[0].awake), (1, false));

        // What the phone can work out itself is not sent; a jump is, at once.
        thread::sleep(Duration::from_millis(100));
        room.now(Now {
            pos: 10.05,
            ..PLAYS
        });
        let mut late: f64 = 0.0;
        for pos in [60.0, 20.0, 70.0, 30.0, 80.0] {
            let t = Instant::now();
            room.now(Now { pos, ..PLAYS });
            assert_eq!(hear_of(&mut ws, "now")["now"]["pos"], pos);
            late = late.max(t.elapsed().as_secs_f64());
        }
        println!("told after {:.0} ms at most", late * 1000.0);
        assert!(late < 0.3, "{late}");

        drop(ws);
        let until = Instant::now() + Duration::from_secs(3);
        while !room.phones().is_empty() {
            assert!(Instant::now() < until);
            thread::sleep(TURN);
        }
    }

    #[test]
    fn people_ask_and_mark_what_is_hard() {
        let (room, asks) = Room::open(0).unwrap();
        room.lead(&serde_json::json!({"songs": []}));
        let mut ws = join(&room, room.code());
        say(&mut ws, r#"{"me":[" Mira ","Bass"]}"#);
        while hear_of(&mut ws, "people")["people"][0]["name"] != "Mira" {}
        say(&mut ws, r#"{"do":{"hard":3}}"#);
        while hear_of(&mut ws, "people")["hard"] != serde_json::json!([[3, ["Mira"]]]) {}
        say(&mut ws, r#"{"do":{"hard":3}}"#);
        while hear_of(&mut ws, "people")["hard"] != serde_json::json!([]) {}

        // A phone may play, but not choose the song or lock the others out.
        let wait = Duration::from_secs(2);
        say(&mut ws, r#"{"do":{"song":1}}"#);
        say(&mut ws, r#"{"do":{"open":false}}"#);
        say(&mut ws, r#"{"do":{"repeat":[1,2.5]}}"#);
        assert_eq!(asks.recv_timeout(wait), Ok(Do::Repeat(Some((1.0, 2.5)))));

        // The page of this computer may do all that, and sees its songs.
        let own = room.own_link();
        let mut lead = join(&room, own.split_once('#').unwrap().1);
        hear_of(&mut lead, "songs");
        say(&mut lead, r#"{"do":{"open":false}}"#);
        while hear_of(&mut ws, "people")["free"] != false {}
        say(&mut ws, r#"{"do":"play"}"#);
        // Told after the phone's wish has been read.
        say(&mut ws, r#"{"me":["Mo",""]}"#);
        while hear_of(&mut lead, "people")["people"][0]["name"] != "Mo" {}
        say(&mut lead, r#"{"do":{"song":1}}"#);
        assert_eq!(asks.recv_timeout(wait), Ok(Do::Song(1)));
    }

    #[test]
    fn nothing_without_the_code() {
        let (room, _asks) = Room::open(0).unwrap();
        room.song("Secret", "", &Lyrics::default(), &[], false);
        let mut ws = join(&room, "WRONG");
        // The page asks for the time meanwhile; that must not lose the answer.
        for _ in 0..5 {
            ws.send(Message::text(r#"{"ask":1}"#)).unwrap();
        }
        assert_eq!(hear(&mut ws)["wrong"], true);
        assert!(ws.read().is_err() || ws.read().is_err());
        assert!(room.phones().is_empty());
        let page = get(&room, "/");
        assert!(page.starts_with("HTTP/1.1 200") && page.ends_with("</html>\n"));
        assert!(!page.contains(room.code()) && !page.contains("Secret"));
        assert!(get(&room, "/nosleep.min.js").contains("NoSleep"));
        assert!(get(&room, "/../Cargo.toml").starts_with("HTTP/1.1 404"));
    }

    #[test]
    fn closing_the_room_frees_the_port() {
        let (room, _asks) = Room::open(0).unwrap();
        let port = room.port();
        let mut ws = join(&room, room.code());
        drop(room);
        while ws.read().is_ok() {}
        let until = Instant::now() + Duration::from_secs(3);
        while TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).is_err() {
            assert!(Instant::now() < until);
            thread::sleep(TURN);
        }
    }

    #[test]
    fn codes_differ_and_fit_a_picture() {
        assert_ne!(new_code(), new_code());
        let rows = qr("http://192.168.100.100:65535/#ABCDEF").unwrap();
        assert!(rows.len() >= 21 && rows.iter().all(|r| r.len() == rows.len()));
    }
}
