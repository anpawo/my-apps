# scribe

Dictation for any app: press the left ⌘S, speak, press it again, and the text is written at the caret. French and English
can be mixed in one sentence, and nothing leaves the Mac.

![The bubble at the bottom of the screen: a red microphone, then "Fais un push sur le repo", the corrected word and the new ones fading in from left to right](docs/words.png)

A bubble at the bottom of the screen shows the words as they are said. Every half second the sentence is heard again whole,
and the words it corrects are swept in again. Past four lines, only the last ones stay in view.

![A long dictation: the bubble shows its last four lines](docs/long.png)

- **Keys.** Left ⌘S starts. Return, or left ⌘S again, writes the text, and that Return does not reach the app: a message is not
  sent. Escape cancels. The right ⌘S still saves.
- **Clipboard.** The text is pasted, then the clipboard gets back what it held.
- **Menu bar.** Its menu copies the last dictation, for when no text field had the caret.
- **Left on.** After a minute without a word, it stops and writes what it heard.

The speech engine is [vcx](https://github.com/anpawo/vcx)'s `dictation/` (Parakeet v3 on the Neural Engine, through
FluidAudio), copied into the app and running only while you dictate.

## Install

```sh
./install.sh    # builds, installs to ~/apps (else ~/Applications), starts it at login
```

It takes the engine from `../../vcx`, or clones it. The first install downloads the speech model. Scribe needs Accessibility,
for the shortcut and the paste, and asks for the microphone at the first dictation. Quit Handy first if it holds the same
shortcut.

`Scribe --selftest` runs the checks, `Scribe --hear <16 kHz mono wav>` prints what it hears in a recording, and
`Scribe --render-docs <folder>` draws the bubble in each of its states without showing it.
