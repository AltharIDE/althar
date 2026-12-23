# Words that aren't English

What both apps did with the same words, side by side, on 2026-12-23: Chinese, Japanese, Korean, Arabic, Hebrew, Thai, Hindi,
emoji and combining accents, in titles, the board's cards, the tabs, a thread's bubbles and Markdown, code, the composer, a
task's name, the finder and the terminal. On Linux under Xvfb and openbox, with Noto, WenQuanYi and DejaVu fonts. macOS and
Windows choose fonts and drive input methods themselves, and weren't seen.

`apps/desktop/e2e/otherWords.spec.ts` holds what a spec can: whole characters, what is sent, names, finding.

## The same in both

- A real input method (ibus: libpinyin, kkc for Japanese, hangul), its keys pressed on the display: what is being composed is
  underlined in the field, Backspace and the arrows go to the input method, Space and Down pick, and Enter while composing
  takes the letters and sends nothing. Its candidates stand under the caret. Korean's Enter ends the syllable and sends, in both.
- Backspace over a family, a skin tone and a flag, and the arrows over each; Ctrl+Backspace in Arabic and Hebrew.
- Chinese, Japanese and Korean lines wrap in the same places, and code, tables and lists hold them.

## Words that read from the right

Both apps set a paragraph from the side its first letter reads from, as `dir="auto"` has it, each by its own: a message, the
agent's prose, a title, a name, a field. Code keeps to the left. In the web it is `unicode-bidi: plaintext` on what holds
paragraphs and fields (`packages/ui/src/styles/base.css`) and `dir="auto"` on a name or a title; natively GPUI's text and the
kit's inline text do it themselves (patch 129, `crates/kit/src/text/inline.rs`), and the kit's fixtures hold it to what
Chromium makes of the same words. Stories: `thread-markdown--from-the-right`, `board-boardcard--titled-from-the-right`.

- A line wraps in the order it is read, and each row is put in the order it is seen: bold words, code, a chip and a number
  stand where they should, and a cut title ends in its "…" at its left.
- The caret, a press and a selection go by the same letters. Left goes on through a paragraph that starts at its right.
- A list's marks stay at the left in both.
- What it costs a line with none of it: asking whether it has any, about half a percent of shaping it (2,000 paragraphs of 230
  letters: 0.7 ms of 140).

## Fixed since the walk

| What | How |
| --- | --- |
| A line that is mostly Arabic or Hebrew never wrapped; bold and slanted words in one stood in the wrong order | patch 129 and the kit's inline text |
| Home, End and what selects to them went to the paragraph's ends, not the row's | patch 130 |
| Backspace took a letter with its accent, vowel sign or point whole | patch 130 |
| The composer's rows broke after "/" and "\|", where a browser's don't | patch 130 |
| Linux: Escape while composing left the words behind, and the terminal lost the next Enter | patch 131 |
| Linux: Arabic at a title's weight in a monospaced face; bold and slanted words in a fallback's font upright and regular; flags and keycaps as boxed letters; Hindi misshapen after a word of another script | patch 132 |

## Native still differs

| What | Where |
| --- | --- |
| The finder draws what is being composed but looks for nothing until it is picked; Chrome looks as it is composed | |
| Ctrl+Backspace takes a word of Chinese or Japanese in Chrome (だけ), one character natively, which has no dictionary | |
| Thai breaks only at spaces, as nothing here knows its words | |
| The candidates stand a character behind the caret in a one-line field | Linux |
| Which font a fallback is can differ from Chrome's, which asks fontconfig: the two stories above differ by it where both Noto's Hebrew and DejaVu are installed | Linux |

## How it was walked

`apt-get install fonts-noto-cjk fonts-noto-core xdotool openbox ibus ibus-gtk3 ibus-libpinyin ibus-kkc ibus-hangul`; under one
`xvfb-run` and `dbus-run-session`: openbox, then `ibus-daemon -x`, and the app given `IBUS_ADDRESS`, `GTK_IM_MODULE=ibus` and
`XMODIFIERS=@im=ibus`. Keys go by `xdotool key`, not the driver, which has no input method. Without a window manager native's
window is never active, and draws no selection.

macOS and Windows compose by other code, which nothing here ran. What to try there: Pinyin, kana and Hangul in the composer and the
terminal, Escape while composing (nothing is left, and the next Enter works), Enter while composing (nothing is sent), and the
spec, which runs on both. On Windows, brackets around English in an Arabic sentence, which DirectWrite is asked to set from the left.

Not walked: a comment on a line of a change, a file's own page and a diff, renaming a project, dictation, and an input method on
Wayland.
