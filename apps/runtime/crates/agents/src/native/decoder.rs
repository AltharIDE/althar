//! Text out of bytes as they come, as JavaScript's `TextDecoder` reads a stream: a character may come in pieces, and what
//! is no UTF-8 is the replacement character.

/// What is left of a character begun and not ended, between one piece and the next.
#[derive(Default)]
pub(super) struct Decoder {
    held: Vec<u8>,
    /// Whether anything has been read: a mark of the byte order is dropped at the very start alone.
    begun: bool,
}

impl Decoder {
    /// The text a piece ends.
    pub fn read(&mut self, piece: &[u8]) -> String {
        self.decoded(piece, false)
    }

    /// What is left once there is no more: a character never ended.
    pub fn end(&mut self) -> String {
        self.decoded(&[], true)
    }

    fn decoded(&mut self, piece: &[u8], over: bool) -> String {
        let mut all = std::mem::take(&mut self.held);
        all.extend_from_slice(piece);
        let mut rest = all.as_slice();
        let mut text = String::with_capacity(rest.len());
        loop {
            let error = match std::str::from_utf8(rest) {
                Ok(whole) => {
                    text.push_str(whole);
                    break;
                }
                Err(error) => error,
            };
            let (well, odd) = rest.split_at(error.valid_up_to());
            text.push_str(&String::from_utf8_lossy(well));
            match error.error_len() {
                None if !over => {
                    self.held = odd.to_vec();
                    break;
                }
                length => {
                    text.push('\u{fffd}');
                    rest = odd.get(length.unwrap_or(odd.len())..).unwrap_or_default();
                }
            }
        }
        if !self.begun && !text.is_empty() {
            self.begun = true;
            if text.starts_with('\u{feff}') {
                text.drain(..'\u{feff}'.len_utf8());
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::Decoder;

    #[test]
    fn a_text_is_the_same_however_it_comes() {
        let bytes = "\u{feff}Olá 🙂\u{feff}, "
            .bytes()
            .chain([0xE2, 0x82, b'a', 0xFF, 0xF0, 0x9F]);
        let bytes: Vec<u8> = bytes.collect();
        let whole = "Olá 🙂\u{feff}, \u{fffd}a\u{fffd}\u{fffd}";
        for by in 1..=bytes.len() {
            let mut decoder = Decoder::default();
            let mut text: String = bytes.chunks(by).map(|piece| decoder.read(piece)).collect();
            text.push_str(&decoder.end());
            assert_eq!(text, whole, "{by} at a time");
        }
    }
}
