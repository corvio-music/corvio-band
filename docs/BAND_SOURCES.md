# Corvio: Band, what each section is built from

27 December 2026. For each section of the [full list](BAND_FEATURES.md): the open source work to start from, what it lacks, and what Corvio writes itself. The code and licences were looked at on GitHub and crates.io. **Nothing has been built or run yet.**

## SheetScroll sets the target, it is not a part
SheetScroll's code is not published, and its [terms](https://sheetscroll.com/terms) allow only using the app. So Corvio cannot contain it. What it can do, free and paid, may be built again from other code: a feature belongs to nobody, but its code, pictures, texts and scores do. Nobody unlocks its Pro or takes the app apart for this.

## The rules
| Licence | What Corvio may do |
|---|---|
| MIT, BSD, 0BSD, Unlicense | Copy, change and ship. Keep the notice, except where the licence asks for none |
| Apache-2.0 | The same, and say what was changed |
| MPL-2.0 (alphaTab) | Ship it unchanged as files of its own. Changes to those files stay open |
| LGPL (Verovio) | Avoid: hard to do right in one program |
| GPL, AGPL (ChordSheetJS, Snapcast, Audiveris) | Never copy into Corvio. Not a line |
| No licence | Not allowed to use at all |

- Every borrowed part goes into `licences.txt`; pictures, fonts and sounds also into the credits. `tools/licences.py` finds Rust crates only, so parts for the web page are added by hand.
- **Use** = as a library. **Adapt** = copy a piece, with its notice in the file. **Read** = learn how it is done and write our own.

## The sections at a glance
| Section | Start from | Licence | How | Corvio writes |
|---|---|---|---|---|
| 1 Connecting | **[GigCraft](https://github.com/its-sven/gigcraft)** | MIT or Apache-2.0 | Adapt | Clock, song time, room code |
| 2 Song | Corvio itself | own | | Sections, click, orders for all |
| 3a Words and chords | **[ChordSketch](https://github.com/koedame/chordsketch)** | MIT | Use | Chords in time with the recording |
| 3b Sheet music and tabs | **[alphaTab](https://github.com/CoderLine/alphaTab)** | MPL-2.0 | Use | Own part, same bar for all, pen |
| 3c Listening and practice (paid in SheetScroll) | **[Matchmaker](https://github.com/pymatchmaker/matchmaker)**, [Arabesque](https://github.com/isc/arabesque) | Apache-2.0, MIT | Adapt | The same in Rust, live |
| 4 Learning alone | Corvio itself, [StagePilot](https://github.com/RobyPisco/StagePilot) | MIT | Read | The file to send |
| 5 Rehearsal | GigCraft, StagePilot | see above | Adapt | Marks that go home |
| 6 Stage | GigCraft, [midir](https://github.com/Boddlnagg/midir) | MIT | Use | Two outputs |
| 7 Organising | StagePilot | MIT | Read | Nothing until a group asks |

## 1. Connecting: GigCraft
The best find. It is made like Corvio: Rust, a desktop window in egui, and phones that follow in a browser.

| Has it | Where |
|---|---|
| Web page and live connection on one port | `crates/gigcraft-live-net` (WebSocket by [tungstenite](https://crates.io/crates/tungstenite)) |
| QR picture, addresses of the computer, rooms found by name | the same, with [qrcode](https://crates.io/crates/qrcode), [if-addrs](https://crates.io/crates/if-addrs), [mdns-sd](https://crates.io/crates/mdns-sd) |
| Who is here, ready or not, short messages, marks, notes, joining late, coming back | `crates/gigcraft-live`, without any network code, so it can be tested alone |
| The phone's page | `web/index.html`, one file |

**Lacks**
- **Any song time.** It sends which song, and where the leader has scrolled. No position in a recording, no speed, no loop, no common clock. That is the heart of Band and Corvio writes it.
- **A code.** Its own comment says anyone on the network can join.
- **A way round the dark screen.** Its page asks to stay awake, which a plain page is not allowed.
- By its own words it has not been tried on a real gig. One author, and the crates are not on crates.io. So adapt the two crates, do not depend on them.

**Also**
- [NoSleep.js](https://github.com/richtr/NoSleep.js) (MIT) says it keeps the screen on in any phone browser. Last changed in 2024. **Built into the room since 28 December 2026, not yet tried on a phone:** if it works on a plain page, the largest known problem of step 1 is gone.
- [str0m](https://github.com/algesten/str0m) (MIT or Apache-2.0) for the secure way B.
- Clock: Corvio's own, some 100 lines. [Snapcast](https://github.com/badaix/snapcast) is the known example but GPL: do not copy.

## 2. The song: Corvio
Playing, slowing, key, loops and named parts are done. No other project found is worth swapping in.

- Beats and first beats of a bar, for click and bar numbers: [beat-this](https://github.com/danigb/beat-this-rs) (MIT, Rust, no other program needed). It is a learned model, so it is an add-on, off by default. Without it: tap the beat by hand.
- Own finished tracks (P15): [My Band Practice](https://github.com/kjranyone/mybandpractice) (MIT) mixes four tracks in Rust. Read `client-v2/core/src/engine.rs`.
- Splitting a song into instruments: [StemForge](https://github.com/isaquegozzi/stemforge) (MIT, Rust) shows how to run Demucs without Python. **The licence of the Demucs model itself is [not clear](https://huggingface.co/adefossez/HTDemucs/discussions/1)**; settle that before shipping anything.

## 3a. Words and chords: ChordSketch
- [chordsketch-chordpro](https://crates.io/crates/chordsketch-chordpro) (MIT, Rust 1.89 or newer) reads ChordPro. Use the crate. It is before 1.0 and may change, so fix the version.
- **Only its `crates/` folder and most packages are MIT. Its desktop app, playground and iReal editor are AGPL: leave them alone.**
- Chord pictures: [svguitar](https://github.com/omnibrain/svguitar) (MIT) draws them, [chords-db](https://github.com/tombatossals/chords-db) (MIT) has the finger positions.
- Finding chords in a recording: [ChordFlask](https://github.com/bkl2000/chordflask) (MIT, Python). Read. Corvio already finds the key and the strength of each note (`practice/harmony.rs`), which is the first half.

**Corvio writes:** putting each chord in time through the word it stands on, and the page.

## 3b. Sheet music and tabs: alphaTab
SheetScroll's free half.

| Needed | From | Note |
|---|---|---|
| N1, N2 MusicXML and Guitar Pro drawn as notes or tabs | alphaTab | Its fonts and sounds have [licences of their own](https://github.com/CoderLine/alphaTab/blob/develop/LICENSE) |
| N7 **Notes moving with the real recording** | alphaTab, "external media" with [sync points](https://alphatab.net/docs/guides/audio-video-sync) | SheetScroll was not found to have this |
| Example of both together | [It's MyTabs](https://github.com/louislam/its-mytabs) (MIT) | Tabs in time with an MP3, in a browser |
| N1 If alphaTab draws MusicXML badly | [OpenSheetMusicDisplay](https://github.com/opensheetmusicdisplay/opensheetmusicdisplay) (BSD) | Compare both on ten real files before choosing |
| N3 PDF pages | [PDF.js](https://github.com/mozilla/pdf.js) (Apache-2.0) | |
| N4 ABC | [abcjs](https://github.com/paulrosen/abcjs) (MIT) | |
| N1, N2, N4 Reading files in Rust | [guitarpro](https://crates.io/crates/guitarpro) (MIT) | Reads Guitar Pro 3 to 7, MuseScore 4 and MusicXML. Would bring MuseScore files forward from step 6 |
| N16 Pen | [perfect-freehand](https://github.com/steveruizok/perfect-freehand) (MIT) | Draws the line; fixing it to a bar is ours |

**Corvio writes:** one part out of a score with rests joined, the same bar for everyone, words and chords beside notes (N8), turning by the recording (N9).

## 3c. The paid half of SheetScroll
Its Pro is the [listening](https://sheetscroll.com/help/listening), the turning that follows from it, [leading a group](https://sheetscroll.com/help/play-together) and [practice that listens](https://sheetscroll.com/help/practice-tools). In Corvio all of it is free.

| Pro feature | Start from | Corvio writes | Step |
|---|---|---|---|
| Leading others | GigCraft (section 1) | Position by bar | 1, 3 |
| Turning by the recording | alphaTab's place in the score | "Two beats early" | 3 |
| Following a digital piano (N19) | [midir](https://github.com/Boddlnagg/midir) (MIT); note matching in Arabesque, `public/js/` | The same in Rust | 5, first |
| **Following by microphone** (N18) | Matchmaker: two ways of matching live sound to a score, `matchmaker/dp/oltw_arzt.py` and `oltw_dixon.py` | Rust version on top of `dsp/dtw.rs`, which today needs a finished recording | 5 |
| Holding the page when unsure, "I am here" (N20) | Nothing ready found | Ours | 5 |
| Right notes, in time, in tune (N21) | Corvio's own scoring for singers; Arabesque for piano | One instrument first | 5 |
| Bars to work on, history, speed over weeks | Arabesque, `practiceTracker.js` with its tests | Into the trainer that exists | 5 |
| One hand at a time (N22) | Follows from the above | Choice of staff | 5 |
| Playing along at your pace ("Follow me") | [ACCompanion](https://github.com/CPJKU/accompanion) (Apache-2.0, Python, piano) | Not before listening works | 6 |
| Photo to notes, for own scans (N25) | [oemer](https://github.com/BreezeWhite/oemer) (MIT); [Stavelight](https://github.com/gauransh18/stavelight) (MIT) does it on a phone | AI, so an add-on | 6 |

**Honest:** all the rest of Band can be put together from tested pieces. Following by microphone cannot. Matchmaker is research code in Python, and no ready Rust version was found. SheetScroll's own reviews are too few to tell how well even they do it. Start with the digital piano, where every note arrives exactly.

## 4 and 5. Learning and rehearsing
Corvio has the trainer. From others:
- GigCraft: running order, breaks, marks, notes under a line, short messages ("last chorus"), a chart change that the leader may accept.
- StagePilot (MIT, Kotlin and web): "learn this until then" with a state for each person, play, stop and jump to a section for all. Read `app/src/main/java/it/stagepilot/app/data/LiveRoom.kt`. Its guide and comments are in Italian.
- [AhChord](https://github.com/BunnyDad18/AhChord) (MIT) says it has over 800 tests. Good for ideas on what can go wrong.

**Corvio writes:** the file that takes words, chords and marks home and finds the song there.

## 6. Stage
GigCraft again: click beside the song, changing sounds by MIDI, foot pedals. `midir` for MIDI. Ableton Link stays out: GPL.

## 7. Organising
StagePilot has dates, checklists and stage plans if a group ever asks.

## Phones
The page comes first. For the Android app, My Band Practice runs one Rust engine under a Kotlin screen (`client-v2/android`), under MIT. That is the pattern to read.

## What to do first
1. **An evening:** NoSleep.js on a plain page from the computer, two phones, 15 minutes. Dark or not?
2. **GigCraft as it is:** open a session, join with two phones, lose the Wi-Fi, come back. What feels wrong?
3. **The first own piece:** adapt its two crates into `corvio-core` as `room`, add a code, a clock and the song's position. Test the clock without a network, then measure it.
4. **ChordSketch's crate** for reading chords (7.3 in the [plan](../PLAN.md)).
5. Notes only after a group has used steps 1 and 2. Then alphaTab against OpenSheetMusicDisplay on ten files.

It would be fair to write to GigCraft's author before starting: same tools, same aim, and a clock for a recording may be welcome there too.

## Not checked
- None of these was run. The band projects are small, mostly by one author, with almost no stars. Nothing shows yet that groups use them.
- Licences were read from each project's own licence file or its GitHub or crates.io entry, not file by file.
- How exact alphaTab's place in the score is with a slowed recording.
