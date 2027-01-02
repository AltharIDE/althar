# Words that aren't English

What both apps did with the same words, side by side, on 2026-12-23: Chinese, Japanese, Korean, Arabic, Hebrew, Thai, Hindi,
emoji and combining accents, in titles, the board's cards, the tabs, a thread's bubbles and Markdown, code, the composer, a
task's name, the finder and the terminal. On Linux under Xvfb and openbox, with Noto, WenQuanYi and DejaVu fonts. macOS and
Windows choose fonts and drive input methods themselves, and weren't seen.

`apps/desktop/e2e/otherWords.spec.ts` holds what a spec can: whole characters, what is sent, names, finding. `hardWords.spec.ts`
goes on: a project renamed, words heard among others, and a file opened and searched.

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
| Linux: Hebrew in another font than Chrome's, which asks fontconfig for one | patch 143 |
| The finder, and any field, looked for what was being composed only once it was picked | the kit's `Field` |
| Thai, Lao, Khmer and Burmese broke only at spaces. They break between words as Chromium's ICU does, by its own four lists (0.53 MB in the app, 0.36 MB in the download, read only once such a letter is laid out): all of 362 passages of the Declaration of Human Rights and Chromium's own 2,628 Thai strings, in every word | `crates/kit/src/text/words.rs`, `bun run breaks`, patch 199 |
| Japanese never broke before a small kana or "ー", where Chromium does: 861 of 2,000 of Chromium's own Japanese strings broke in the same places, and 1,979 now. Chinese broke after an opening quote | patch 199 |
| A cut title from the right lost its last words and its "…" | the kit's inline text |
| Linux: letter-spacing went between an accent and its letter. Everywhere: between Arabic's joined letters | patch 195 |
| Linux: Chinese, Korean, Arabic, Thai and Hindi in bold were thickened twice as much as Chrome's | patch 196 |
| Linux: ✍🏾 was a sign and a box | patch 197 |
| A tab in a field stopped every two spaces, not eight, and one in a heading wasn't a space | patch 198, the kit's `Heading` |
| Ctrl with an arrow, Backspace or Delete took signs one at a time (`).`), `a.example` whole and Thai a letter at a time | patch 201 |
| A comment on a line of a change drew a ring round the whole change from its first letter, and Tab after Escape went behind the view | the kit's `El::holding`, `ChangeView` |
| A title that fitted was cut with "…", and one a hair too wide wasn't: a flex item's share was cut to a 64th of a pixel, where Chromium rounds it | patch 204 |
| A file's name longer than its line ran past it, and left an empty line under it | the kit's inline text |
| An emoji after the caret stayed under the words being heard | patch 207 |
| A caption in Hebrew, a worker's project in Arabic and a name with "v2" after it went by their own first letter where Electron's stand from the left; now only what the web's CSS says so of does (`unicode-bidi: plaintext`, `dir="auto"`) | the kit's CSS engine |
| Windows: 1️⃣ was a 1 in an empty box, and ✍🏾 two signs | patch 210, checked by Windows' CI |
| A project's new name kept with Enter put the caret, and what a long one shows, back at its start | the kit's `Field` |

## Electron's own faults, mended in the kit both share

- A project's name with no space in it ran over a task's whole header, its title gone.
- A long word in an artifact's note made the thread scroll sideways.
- A word longer than its line ran out of its card or scrolled the page sideways: a question, "Remove … from Althar?", a plan's
  step, a review's summary, a call's option, a connection's name and more. The kit's root now breaks one
  (`overflow-wrap: break-word`), and what stands in a row or a grid is told so itself. Stories: `--long-word`, `--long-name`.
- An artifact's name, an automation's, what a task did and what the finder found were set from the left in Arabic and Hebrew.

## Native still differs

| What | Where |
| --- | --- |
| Ctrl+Backspace takes a word of Chinese or Japanese in Chrome (だけ), one character natively: [what it would cost](left.md#what-a-browser-gives-by-itself) | |
| A title from the right cut inside an English word shows how the word starts (Kestrel API [coord…), where Chrome shows how it ends | kept: it reads better |
| Shift and an arrow in an Arabic paragraph go the way the arrow points; in Chrome against it, though the arrow alone goes with it. Ctrl and Left at the start of a line go to the word before; Chrome stays | kept: Chrome's own faults |
| The candidates stand a character behind the caret in a one-line field | Linux |

## How it was walked

`apt-get install fonts-noto-cjk fonts-noto-core xdotool openbox ibus ibus-gtk3 ibus-libpinyin ibus-kkc ibus-hangul`; under one
`xvfb-run` and `dbus-run-session`: openbox, then `ibus-daemon -x`, and the app given `IBUS_ADDRESS`, `GTK_IM_MODULE=ibus` and
`XMODIFIERS=@im=ibus`. Keys go by `xdotool key`, not the driver, which has no input method. Without a window manager native's
window is never active, and draws no selection.

macOS and Windows compose by other code, which nothing here ran. What to try there: Pinyin, kana and Hangul in the composer and the
terminal, Escape while composing (nothing is left, and the next Enter works), Enter while composing (nothing is sent), and the
spec, which runs on both. On Windows, brackets around English in an Arabic sentence, which DirectWrite is asked to set from the left.

On 2026-12-24, Pinyin and kana again in the composer, a task's title and a comment on a line of a change: the same in both, letter by
letter and in the pictures. And every screen of both apps with four sets of hard words (`bun run windows --words`): 200 letters with
no space, Chinese, Japanese, Korean and Thai, Arabic and Hebrew, and emoji, accents, tabs and quotes.

On 2026-12-25, with the same words: renaming a project, dictation between words of another script, and a Word file named by them,
opened and searched. The same in both.

Not walked: an input method on Wayland.
