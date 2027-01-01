//! The lines typed, one pulled at a time: no more is read while a call is under way, so nothing piles up here
//! (apps/cli/src/attachment/attachmentInput.ts). One typed to a workspace elsewhere is no longer than it says.

use althar_kit::js::Decoder;
use tokio::io::{AsyncRead, AsyncReadExt as _};

use crate::failure::Failure;

pub struct Lines<R> {
    from: R,
    decoder: Decoder,
    pending: String,
    ended: bool,
    /// The longest a line may be, where one may not be any.
    most: Option<usize>,
}

impl<R: AsyncRead + Unpin> Lines<R> {
    pub fn of(from: R, most: Option<usize>) -> Self {
        Self {
            from,
            decoder: Decoder::default(),
            pending: String::new(),
            ended: false,
            most,
        }
    }

    /// The next line; none once there are no more.
    pub async fn next(&mut self) -> Result<Option<String>, Failure> {
        let longest = self.most.unwrap_or(usize::MAX);
        let most = |text: &str| match text.len() > longest {
            true => Err(Failure::said("Input lines must be at most 1 MiB.")),
            false => Ok(()),
        };
        let mut piece = vec![0; 64 * 1024];
        loop {
            if let Some(end) = self.pending.find('\n') {
                let rest = self.pending.split_off(end + 1);
                let line = std::mem::replace(&mut self.pending, rest);
                let line = &line[..end];
                most(line)?;
                return Ok(Some(line.strip_suffix('\r').unwrap_or(line).to_owned()));
            }
            most(&self.pending)?;
            if self.ended {
                let last = std::mem::take(&mut self.pending);
                return Ok(Some(last).filter(|last| !last.is_empty()));
            }
            let read = self.from.read(&mut piece).await;
            let read = read.map_err(|error| Failure::said(error.to_string()))?;
            if read == 0 {
                self.ended = true;
                self.pending += &self.decoder.end();
            } else {
                self.pending += &self.decoder.read(&piece[..read]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOST: usize = 1024 * 1024;

    async fn lines(from: &[u8]) -> Result<Vec<String>, Failure> {
        let (mut lines, mut all) = (Lines::of(from, Some(MOST)), Vec::new());
        while let Some(line) = lines.next().await? {
            all.push(line);
        }
        Ok(all)
    }

    #[tokio::test]
    async fn each_line_comes_whole_the_last_with_no_end_too_and_none_too_long() {
        let said = lines("one\r\n\ntwo é\nthree".as_bytes()).await;
        assert_eq!(said.unwrap(), ["one", "", "two é", "three"]);
        assert!(lines(b"").await.unwrap().is_empty());
        let most = "a".repeat(MOST);
        assert_eq!(
            lines(format!("{most}\n").as_bytes()).await.unwrap(),
            [most.as_str()]
        );
        for long in [format!("{most}a\n"), format!("{most}a")] {
            let failed = lines(long.as_bytes()).await.unwrap_err();
            assert_eq!(failed.words(), "Input lines must be at most 1 MiB.");
        }
    }
}
