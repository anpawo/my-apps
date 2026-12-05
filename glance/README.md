# glance

**Unfinished.** ⌘⌥J is reserved for VCX.

Ask about what is on the screen, on ⌘⌥U, what happens on it, on ⌘2, and what the computer plays, on ⌘3. With nothing typed, ↵ works
out what you need from the screen: the fix for the error, the reply to the message, the answer to the exercise;
after listening, from what was said: the answer to the question asked in the call, the gist of the video, the song.

![Glance over a terminal where a Python script failed: the panel opens at the top right, ↵ with nothing typed, and Claude explains that the CSV is semicolon-separated and gives the fixed line; a follow-up typed in French, "et si le fichier est vide ?", gets its answer in French; ⌘C copies its code and ⎋ closes the panel](docs/demo.gif)

⌘⌥U takes a screenshot of the display under the mouse (the panel left out) and starts `claude`; ↵ sends the
screenshot and the question to Claude Opus through Claude Code, on the subscription it is logged in with: no API
key. The first words come 1.5 to 3 s after ↵. Follow-ups go to the same process, which remembers the screen;
⎋ ends it. The buttons on top pick what goes with the next question, each with its key: Photo (⌘1) a new
screenshot, or none when it is already blue; Video (⌘2) films the screen until Video again or ↵, a frame a
second, and sends the frames in place of the screenshot (past 16, every other one goes and the pace halves, so a
long film sends at most 16, spread over all of it; 9 frames of 20 s came to 780 KB and an answer 5 s later). The
question is typed at the bottom. The screenshot stays in memory and no transcript is kept; the `claude` process takes about 150 MB while
the panel is up, nothing otherwise.

Mac Audio (⌘3) and Mic (⌘5) transcribe independently and can run together. In a call, the transcript
labels Mac audio and your microphone separately. Local Whisper Large v3 transcribes French speech with
English words and updates the panel as you speak. Each button stops its own source. ↵ stops both and sends
the transcript with the question. Audio stays on the Mac.

The panel is Watcher's watch list glass, clearer (blurred 5 pt, tinted at 0.1), under white at 0.2, the screen behind it blurred and seen through: a box of the screen's
shape, 512 pt wide, that scrolls, in a corner of the screen (top right at first; ⌃ and an arrow move it to another,
where it opens from then on). With ⌃ held over it, it follows the mouse until ⌃ is let go. ⌘⌥U gives it the focus,
and ⎋ gives it back to the app you were in. It stays up while you click in the app behind; ⌘⌥U closes it from
anywhere, ⎋ from the panel. Screenshots, screen shares and recordings show it as any window; the eye button
(Seen, Hidden) leaves it out of them, and stays as it was set. glance's own screenshot always leaves it out.

| Key | Does |
|---|---|
| ⌘⌥U | open on the screen as it is, with the focus; again, close |
| letters | the question, in French or English: the answer comes in the same |
| ⌘1 | Photo: a new screenshot for the next question; again, none |
| ⌘2 | Video: film the screen for the next question; again, stop (↵ stops it too) |
| ⌘3 | Mac Audio: toggle live transcription of what the Mac plays |
| ⌘4 | the eye: Seen or Hidden by screenshots and screen shares |
| ⌘5 | Mic: toggle live transcription of your microphone |
| ↵ | ask; with nothing typed, help with the screen, or with what it showed or what was heard |
| ⌘C | the selection; with nothing selected, the last answer's code block, or the whole answer |
| ⌘V | paste text into the question |
| ⌫, ⌥⌫, ⌘⌫ | take a letter, a word, all of it |
| ⌃←, ⌃→, ⌃↑, ⌃↓ | move it to that side of the screen: to a corner, where it opens from then on; two together, as ⌃↑ and →, to the corner between |
| ⌃, over it | it follows the mouse until ⌃ is let go |
| ⎋ | close, end the conversation, drop what was heard, give the focus back |

The first ⌘⌥U asks for Screen Recording (System Settings → Privacy & Security → Screen & System Audio
Recording), which also covers Mac audio. Mic asks for Microphone permission to capture your voice.

Made after [cue](https://github.com/Blueturboguy07/cue), a free Cluely clone, without its code: cue is Electron
and GPL, and its downloads send prompts and screenshots through publik's servers by default. Here the sound never
leaves the Mac, only its words.

Needs macOS 26. For transcription, install [whisper.cpp](https://github.com/ggml-org/whisper.cpp) with
`brew install whisper-cpp` and place [ggml-large-v3-q5_0.bin](https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-q5_0.bin)
in `~/.local/share/whisper/`.

```sh
./install.sh   # builds, runs the self-test, copies to ~/apps (else ~/Applications), starts at login
```

`glance --selftest` checks what goes to `claude` and back, the keys, the Markdown and the audio chunks;
`glance --ask <image> [question] [follow-up…]` runs a conversation on a picture in the terminal, with timings;
`glance --listen <seconds> [--mic]` prints live Mac or microphone transcription, then the final text;
`glance --film <seconds> [question]` films the screen as Video does and prints Claude's answer about it;
`glance --render out.png` draws the panel offscreen, over the demo's screen. `docs/make-demo.sh` draws the GIF again;
`--ask-again` asks Claude about its screen once more.
