# Corvio Band

One computer plays the song, and everyone in the room sees their own part on their phone: the words, the chords, or both. Start it, slow it down and repeat a part, and every phone stays in time.

![A room: the computer counts in, and a phone follows words and chords. A line someone finds hard carries their name](docs/room.webp)

**Alpha.** It works in tests on one computer. It has not been tried on real phones or in a real rehearsal yet, so things will go wrong. **If you play with others, try it and tell me what you want added, whatever it is:** I'm **sumbass3** on Discord, or open an [issue](https://github.com/pranavshantagiri/corvio-band/issues).

## What it does

- **Join** with a QR picture or a code, a name and what you play. No account, nothing to install on the phones.
- **Words, chords or both,** chosen on each phone, with its own text size.
- **Loop the hardest:** tap a line and mark it as hard. Everyone sees who finds what hard, and one button repeats the part most of you marked.
- **From here, loop, slower, another key,** for the whole room at once. The chords change with the key. Loops are whole beats long, so they keep the rhythm.
- **Count-in** on every screen, with a click from the computer.
- **Voice off,** so your singer takes over. This works best when the voice is in the middle of the mix.
- **Chords are guessed** from the sound, in major and minor. Guesses go wrong: choose a line, then **Chords**, and write them as `[Am]Sing it [F]back`. They are kept for next time.
- **Your computer decides** whether phones may start and stop the song.

## Try it

1. [Download CorvioBand.exe](https://github.com/pranavshantagiri/corvio-band/releases/latest/download/CorvioBand.exe) for Windows. **It is still the older test version,** with words only; [build it](#build-it) for everything above.
2. Open it. The room opens in your browser.
3. If Windows asks about the firewall, allow it, or phones can't reach the computer.
4. Choose a song. The list shows those [Corvio](https://github.com/pranavshantagiri/corvio) knows; **Open file** takes any other. Words come from a `.lrc` file with the same name beside the song, from Corvio, or from the song itself. The [demo](demo) has both.
5. Everyone scans the QR picture and taps **Join**.

The song itself is never sent, only its words, its chords and where it is. Anyone with the code can read them while the program runs. The connection is not encrypted, so use it on your own Wi-Fi. Your music files and Corvio's library are only read.

## Build it

With [Rust](https://rustup.rs) on Windows:

```powershell
cargo run --release
```

| File | What is in it |
|---|---|
| `src/main.rs` | Playing: count-in, loops, speed, key |
| `src/room.rs` | The room: code, clock, who is there, what they ask for |
| `src/chords.rs` | Guessing chords, and reading written ones |
| `src/songs.rs` | Songs and words from files and from Corvio |
| `web/room.html` | What everyone sees |

Sound and lyrics come from [Corvio](https://github.com/pranavshantagiri/corvio). [Plan](PLAN.md) · [MIT](LICENSE) · Code from others: [the program](LICENCES.txt), [the page](web/LICENCES.txt)
