use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// The clusters of a text that are drawn as emoji (UTS #51): a flag, a keycap, what a variation selector asks to be one,
/// what a skin tone makes one, and what is one unless it is asked not to be.
pub fn emoji_clusters(text: &str) -> Vec<Range<usize>> {
    let may =
        |letter: char| matches!(letter, '\u{20e3}' | '\u{fe0f}') || is_emoji_by_itself(letter);
    // The signs a skin tone may follow; after any other letter it is a swatch of its own.
    let takes_a_tone = |letter: char| {
        matches!(letter, '\u{261d}' | '\u{26f9}' | '\u{270c}'..='\u{270d}')
            || matches!(letter, '\u{1f3cb}'..='\u{1f3cc}' | '\u{1f574}'..='\u{1f575}' | '\u{1f590}')
    };
    let toned =
        |cluster: &str| cluster.contains(|letter| matches!(letter, '\u{1f3fb}'..='\u{1f3ff}'));
    if text.is_ascii() || !text.chars().any(may) {
        return Vec::new();
    }
    text.grapheme_indices(true)
        .filter(|(_, cluster)| {
            let first = cluster.chars().next();
            !cluster.contains('\u{fe0e}')
                && (cluster.contains(['\u{20e3}', '\u{fe0f}'])
                    || (first.is_some_and(takes_a_tone) && toned(cluster))
                    || first.is_some_and(is_emoji_by_itself))
        })
        .map(|(at, cluster)| at..at + cluster.len())
        .collect()
}

/// `Emoji_Presentation`, as Unicode's `emoji-data.txt` lists it, and what it leaves for later emoji.
fn is_emoji_by_itself(letter: char) -> bool {
    matches!(letter as u32,
        0x231a..=0x231b
        | 0x23e9..=0x23ec
        | 0x23f0
        | 0x23f3
        | 0x25fd..=0x25fe
        | 0x2614..=0x2615
        | 0x2648..=0x2653
        | 0x267f
        | 0x2693
        | 0x26a1
        | 0x26aa..=0x26ab
        | 0x26bd..=0x26be
        | 0x26c4..=0x26c5
        | 0x26ce
        | 0x26d4
        | 0x26ea
        | 0x26f2..=0x26f3
        | 0x26f5
        | 0x26fa
        | 0x26fd
        | 0x2705
        | 0x270a..=0x270b
        | 0x2728
        | 0x274c
        | 0x274e
        | 0x2753..=0x2755
        | 0x2757
        | 0x2795..=0x2797
        | 0x27b0
        | 0x27bf
        | 0x2b1b..=0x2b1c
        | 0x2b50
        | 0x2b55
        | 0x1f004
        | 0x1f0cf
        | 0x1f18e
        | 0x1f191..=0x1f19a
        | 0x1f1e6..=0x1f1ff
        | 0x1f201
        | 0x1f21a
        | 0x1f22f
        | 0x1f232..=0x1f236
        | 0x1f238..=0x1f23a
        | 0x1f250..=0x1f251
        | 0x1f300..=0x1f320
        | 0x1f32d..=0x1f335
        | 0x1f337..=0x1f37c
        | 0x1f37e..=0x1f393
        | 0x1f3a0..=0x1f3ca
        | 0x1f3cf..=0x1f3d3
        | 0x1f3e0..=0x1f3f0
        | 0x1f3f4
        | 0x1f3f8..=0x1f43e
        | 0x1f440
        | 0x1f442..=0x1f4fc
        | 0x1f4ff..=0x1f53d
        | 0x1f54b..=0x1f54e
        | 0x1f550..=0x1f567
        | 0x1f57a
        | 0x1f595..=0x1f596
        | 0x1f5a4
        | 0x1f5fb..=0x1f64f
        | 0x1f680..=0x1f6c5
        | 0x1f6cc
        | 0x1f6d0..=0x1f6d2
        | 0x1f6d5..=0x1f6d8
        | 0x1f6dc..=0x1f6df
        | 0x1f6eb..=0x1f6ec
        | 0x1f6f4..=0x1f6fc
        | 0x1f7e0..=0x1f7eb
        | 0x1f7f0
        | 0x1f90c..=0x1f93a
        | 0x1f93c..=0x1f945
        | 0x1f947..=0x1f9ff
        | 0x1fa70..=0x1faff)
}

#[cfg(test)]
mod tests {
    use super::emoji_clusters;

    #[test]
    fn emoji_are_the_clusters_drawn_as_one() {
        let found = |text: &'static str| -> Vec<&'static str> {
            let clusters = emoji_clusters(text).into_iter();
            clusters.map(|at| &text[at]).collect()
        };
        // What is one by itself, and what a selector or a keycap makes one; a flag is two letters.
        assert_eq!(found("a🇭🇺b 1️⃣ ❤️ 👩🏽‍💻 ✅."), ["🇭🇺", "1️⃣", "❤️", "👩🏽‍💻", "✅"]);
        // A sign with a skin tone, as the hand that writes.
        assert_eq!(found("✍ ✍🏾 ☝🏿"), ["✍🏾", "☝🏿"]);
        // What is a sign unless it is asked to be one, one asked not to be, and words.
        assert!(found("❤ ☎ ✔ ™ → ✅\u{fe0e} 1 #").is_empty());
        assert!(found("plain, “quoted” — 日本語 हिन्दी").is_empty());
    }
}
