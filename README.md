# Corvio Band

The computer plays a song, and phones on the same Wi-Fi show its words in time. No account, nothing to install on the phones.

**A first test version.** It runs in a plain text window and shows words only. No real phone has been tried yet, so the first question is still open: does a phone's screen stay on? If you try it, [tell me](https://github.com/pranavshantagiri/corvio-band/issues).

## Try it

1. [Download CorvioBand.exe](https://github.com/pranavshantagiri/corvio-band/releases/latest/download/CorvioBand.exe) (Windows) and open it.
2. Pull a song onto the window and press Enter. The words come from a `.lrc` file with the same name beside the song. A demo with both is in [demo](demo).
3. If Windows asks about the firewall, allow it, or phones can't reach the computer.
4. Scan the QR picture with a phone and tap **Join**.
5. Enter plays and pauses. `go 30` jumps, `speed 0.75` slows down, `loop 10 20` repeats a part.

The song itself is never sent, only its words and where it is. Anyone with the code can read them while the program runs. The connection is not encrypted, so use it on your own Wi-Fi.

## Build it

```powershell
cargo run --release -- "demo/Corvio Demo - Line by Line.wav"
```

| File | What is in it |
|---|---|
| `src/room.rs` | The room: code, clock, who is there |
| `web/room.html` | What the phones show |
| `src/main.rs` | The text window |

Sound and lyrics come from [Corvio](https://github.com/pranavshantagiri/corvio). [Plan](PLAN.md) · [MIT](LICENSE) · Code from others: [the program](LICENCES.txt), [the page](web/LICENCES.txt)
