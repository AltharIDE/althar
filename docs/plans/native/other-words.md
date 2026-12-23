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

## Native differs: anywhere, by what the code does

| # | What | Where, as read |
| --- | --- | --- |
| 1 | A line that is mostly Arabic or Hebrew never wraps: a card's title and a bubble run past their edge and are cut, from the words' start | `compute_wrap_boundaries` (`vendor/gpui/src/text_system/line_layout.rs`) walks the glyphs left to right, by growing `x` |
| 2 | Bold or slanted words in an Arabic or Hebrew sentence stand in the wrong order: each piece is set apart, left to right | the kit's inline text (`crates/kit/src/text/inline.rs`), which knows no direction |
| 3 | Home, End and Shift+Home in a field whose words wrap go to the paragraph's ends, not the line's; English too | `start_of_line_at` and `end_of_line_at` (`vendor/gpui-base/src/input/base/state.rs`) mind the wrap only in a code editor |
| 4 | The finder draws what is being composed but looks for nothing until it is picked; Chrome looks as it is composed | |

## Native differs: seen on Linux, where cosmic-text picks the font

| # | What |
| --- | --- |
| 5 | Escape while composing Pinyin leaves the words behind. In the terminal they stay under the cursor and the next Enter is lost. The input method ends its composing with "preedit done", which `x11/xim_handler.rs` doesn't handle |
| 6 | Flags draw as boxed letters, `1️⃣`, `❤️` and `☎️` as black signs, at the regular weight; at a card's weight flags are right |
| 7 | Bold Chinese, Japanese and Arabic aren't bold (a heading, a project's name, `**words**`), and slanted ones aren't slanted |
| 8 | Hindi in the agent's prose is misshapen (हिन्दी, विफल), and right in a bubble |
| 9 | Arabic at a title's weight falls back to a monospaced face |
| 10 | Thai breaks only at spaces, as nothing here knows its words |
| 11 | The candidates stand a character behind the caret in a one-line field |

## Backspace and words, where the two choose differently

- Backspace over a letter with a combining accent takes the accent alone in Chrome, the whole letter natively. In Thai, Hindi
  and pointed Hebrew or Arabic people expect Chrome's way: a vowel sign is typed by itself.
- Ctrl+Backspace takes a word of Chinese or Japanese in Chrome (だけ), and one character natively, which has no dictionary.

## The web's own

- Nothing says which way words run (`dir="auto"`), so a message, a title or the composer in Arabic or Hebrew is set left to
  right: a full stop lands at the wrong end, and a sentence with a file's name in it reads in the wrong order. Native goes by
  the first letter, as `dir="auto"` does, and puts the composer's words at the right.
- A very long word in an agent's message runs out of the thread. Native breaks it.

## How it was walked

`apt-get install fonts-noto-cjk fonts-noto-core xdotool openbox ibus ibus-gtk3 ibus-libpinyin ibus-kkc ibus-hangul`; under one
`xvfb-run` and `dbus-run-session`: openbox, then `ibus-daemon -x`, and the app given `IBUS_ADDRESS`, `GTK_IM_MODULE=ibus` and
`XMODIFIERS=@im=ibus`. Keys go by `xdotool key`, not the driver, which has no input method. Without a window manager native's
window is never active, and draws no selection.

Not walked: a comment on a line of a change, a file's own page and a diff, renaming a project, dictation, and an input method on
Wayland.
