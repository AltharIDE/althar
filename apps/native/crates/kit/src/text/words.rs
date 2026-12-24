//! Where a line may break in Thai, Lao, Khmer and Burmese, which put no space between words: found as Chromium finds it,
//! by ICU's word lists (`assets/breaks`, taken from the Electron the other app ships by `bun run breaks`) and its way of
//! choosing among them (`dictbe.cpp`): the longest word that two more can follow, and what is in no list put to the word
//! beside it. The lists are read where they lie in the app's file, so nobody who writes none of the four pays for them.

/// One of the four: its list, and which of its letters end and start a word where the list has none.
struct Script {
    /// The list, as ICU keeps one: `BytesTrie` of a letter's distance from `base`.
    words: &'static [u8],
    base: u32,
    ends: fn(char) -> bool,
    starts: fn(char) -> bool,
    /// A run of no more letters than this is one word.
    alone: usize,
    /// A word shorter than this takes what follows it where that is in no list, unless as many of its letters as `known`
    /// start a word that is.
    short: usize,
    known: usize,
}

static THAI: Script = Script {
    words: include_bytes!("../../assets/breaks/thai.trie"),
    base: 0x0e00,
    ends: |letter| !matches!(letter, '\u{e31}' | '\u{e40}'..='\u{e44}'),
    starts: |letter| matches!(letter, '\u{e01}'..='\u{e2e}' | '\u{e40}'..='\u{e44}'),
    alone: 4,
    short: 3,
    known: 3,
};
static LAO: Script = Script {
    words: include_bytes!("../../assets/breaks/lao.trie"),
    base: 0x0e80,
    ends: |letter| !matches!(letter, '\u{ec0}'..='\u{ec4}'),
    starts: |letter| matches!(letter, '\u{e81}'..='\u{eae}' | '\u{edc}'..='\u{edd}' | '\u{ec0}'..='\u{ec4}'),
    alone: 3,
    short: 3,
    known: 3,
};
static BURMESE: Script = Script {
    words: include_bytes!("../../assets/breaks/burmese.trie"),
    base: 0x1000,
    ends: |_| true,
    starts: |letter| matches!(letter, '\u{1000}'..='\u{102a}'),
    alone: 3,
    short: 3,
    known: 3,
};
static KHMER: Script = Script {
    words: include_bytes!("../../assets/breaks/khmer.trie"),
    base: 0x1780,
    ends: |letter| letter != '\u{17d2}',
    starts: |letter| matches!(letter, '\u{1780}'..='\u{17b3}'),
    alone: 3,
    short: 10,
    known: 5,
};

/// Whether any of the four is in `text`: asked first, as almost no text has one.
fn needs_words(text: &str) -> bool {
    // The four are in U+0E00–U+17FF and U+A9E0–U+AA7F, whose first byte is one of these two.
    text.bytes().any(|byte| matches!(byte, 0xe0..=0xe1 | 0xea))
        && text.chars().any(|letter| script_of(letter).is_some())
}

/// Where a word ends in `text`, in order, but where its run of one script does: what stands there says that.
pub fn word_breaks(text: &str) -> Vec<usize> {
    let mut breaks = Vec::new();
    if !needs_words(text) {
        return breaks;
    }
    let mut run: Option<(&'static Script, Vec<(usize, char)>)> = None;
    for (at, letter) in text.char_indices() {
        let script = script_of(letter);
        if let Some((of, letters)) = &mut run {
            if script.is_some_and(|script| std::ptr::eq(script, *of)) {
                letters.push((at, letter));
                continue;
            }
            divide(of, letters, &mut breaks);
        }
        run = script.map(|script| (script, vec![(at, letter)]));
    }
    if let Some((of, letters)) = &run {
        divide(of, letters, &mut breaks);
    }
    breaks
}

/// The script whose words are looked up for `letter`: those of its letters whose line break is `SA`, so not its figures.
fn script_of(letter: char) -> Option<&'static Script> {
    match letter {
        '\u{e01}'..='\u{e3a}' | '\u{e40}'..='\u{e4e}' => Some(&THAI),
        '\u{e81}'..='\u{ebd}' | '\u{ec0}'..='\u{ece}' | '\u{edc}'..='\u{edf}' => Some(&LAO),
        '\u{1780}'..='\u{17d3}' | '\u{17d7}' | '\u{17dc}'..='\u{17dd}' => Some(&KHMER),
        '\u{1000}'..='\u{103f}'
        | '\u{1050}'..='\u{108f}'
        | '\u{109a}'..='\u{109f}'
        | '\u{a9e0}'..='\u{a9ef}'
        | '\u{a9fa}'..='\u{a9fe}'
        | '\u{aa60}'..='\u{aa7f}' => Some(&BURMESE),
        _ => None,
    }
}

/// Whether `letter` stands on the one before it, so that no word starts with it.
fn is_mark(letter: char) -> bool {
    matches!(letter,
        '\u{e31}' | '\u{e34}'..='\u{e3a}' | '\u{e47}'..='\u{e4e}'
        | '\u{eb1}' | '\u{eb4}'..='\u{ebc}' | '\u{ec8}'..='\u{ece}'
        | '\u{17b4}'..='\u{17d3}' | '\u{17dd}'
        | '\u{102b}'..='\u{103e}' | '\u{1056}'..='\u{1059}' | '\u{105e}'..='\u{1060}'
        | '\u{1062}'..='\u{1064}' | '\u{1067}'..='\u{106d}' | '\u{1071}'..='\u{1074}'
        | '\u{1082}'..='\u{108d}' | '\u{108f}' | '\u{109a}'..='\u{109d}'
        | '\u{a9e5}' | '\u{aa7b}'..='\u{aa7d}')
}

/// The most words of a list tried from one place.
const TRIED: usize = 20;
/// `ฯ`, which cuts a word short, and `ๆ`, which says it twice: each is of the word before it.
const CUT: char = '\u{e2f}';
const TWICE: char = '\u{e46}';

/// The words of the list that start at one place, the shortest first.
#[derive(Default)]
struct Found {
    lengths: Vec<usize>,
    /// How many letters were read before none of its words went on.
    read: usize,
}

impl Found {
    fn at(script: &Script, letters: &[(usize, char)], from: usize) -> Found {
        let mut found = Found::default();
        let mut trie = Trie::new(script.words);
        for (_, letter) in &letters[from.min(letters.len())..] {
            found.read += 1;
            let next = u8::try_from(u32::from(*letter).wrapping_sub(script.base));
            match next.ok().map_or(Step::Nothing, |byte| trie.step(byte)) {
                Step::Nothing => break,
                Step::On => {}
                step @ (Step::Word | Step::LastWord) => {
                    if found.lengths.len() < TRIED {
                        found.lengths.push(found.read);
                    }
                    if matches!(step, Step::LastWord) {
                        break;
                    }
                }
            }
        }
        found
    }

    fn any(&self) -> bool {
        !self.lengths.is_empty()
    }
}

/// The word to take from `from`: the longest that two more can follow, else the shortest that one can, else the longest.
fn best(script: &Script, letters: &[(usize, char)], from: usize) -> usize {
    let first = Found::at(script, letters, from);
    let Some(&longest) = first.lengths.last() else {
        return 0;
    };
    if first.lengths.len() == 1 || from + longest >= letters.len() {
        return longest;
    }
    let mut best = longest;
    for &length in first.lengths.iter().rev() {
        let second = Found::at(script, letters, from + length);
        let Some(&reach) = second.lengths.last() else {
            continue;
        };
        best = length;
        if from + length + reach >= letters.len() {
            return best;
        }
        for &next in second.lengths.iter().rev() {
            if Found::at(script, letters, from + length + next).any() {
                return length;
            }
        }
    }
    best
}

/// Adds where the words of `letters`, one run of `script`, end, but at the run's own end.
fn divide(script: &'static Script, letters: &[(usize, char)], breaks: &mut Vec<usize>) {
    let end = letters.len();
    if end <= script.alone {
        return;
    }
    let mut from = 0;
    while from < end {
        let mut length = best(script, letters, from);
        if from + length < end && length < script.short {
            // What follows a short word, or stands where none is: of the list, or else read on to where a word may start.
            let next = Found::at(script, letters, from + length);
            if !next.any() && (length == 0 || next.read < script.known) {
                loop {
                    length += 1;
                    if from + length >= end {
                        break;
                    }
                    let (last, first) = (letters[from + length - 1].1, letters[from + length].1);
                    if (script.ends)(last)
                        && (script.starts)(first)
                        && Found::at(script, letters, from + length).any()
                    {
                        break;
                    }
                }
            }
        }
        while from + length < end && is_mark(letters[from + length].1) {
            length += 1;
        }
        if from + length < end && !Found::at(script, letters, from + length).any() {
            let at = |index: usize| letters.get(index).map(|(_, letter)| *letter);
            if at(from + length) == Some(CUT) && !matches!(at(from + length - 1), Some(CUT | TWICE))
            {
                length += 1;
            }
            if at(from + length) == Some(TWICE) && at(from + length - 1) != Some(TWICE) {
                length += 1;
            }
        }
        from += length;
        if from < end {
            breaks.push(letters[from].0);
        }
    }
}

/// What a letter more leads to.
enum Step {
    Nothing,
    On,
    Word,
    /// A word that none goes on from.
    LastWord,
}

/// ICU's `BytesTrie`, stepped through a letter at a time. A list that isn't one gives no words, and never a panic.
struct Trie {
    bytes: &'static [u8],
    at: usize,
    /// How many bytes are left of a run that must all match.
    run: usize,
}

const RUNS: u8 = 0x10;
const VALUES: u8 = 0x20;

impl Trie {
    fn new(bytes: &'static [u8]) -> Trie {
        Trie {
            bytes,
            at: 0,
            run: 0,
        }
    }

    fn byte(&mut self) -> Option<u8> {
        let byte = self.bytes.get(self.at).copied();
        self.at += 1;
        byte
    }

    /// The next `count` bytes as a number, the highest first.
    fn number(&mut self, high: usize, count: usize) -> Option<usize> {
        (0..count).try_fold(high, |sum, _| Some(sum << 8 | usize::from(self.byte()?)))
    }

    fn step(&mut self, byte: u8) -> Step {
        self.next(byte).unwrap_or(Step::Nothing)
    }

    fn next(&mut self, byte: u8) -> Option<Step> {
        if self.run == 0 {
            loop {
                let node = self.byte()?;
                if node < RUNS {
                    return self.branch(node, byte);
                }
                if node < VALUES {
                    self.run = usize::from(node - RUNS) + 1;
                    break;
                }
                if node & 1 == 1 {
                    return None;
                }
                self.skip_value(node);
            }
        }
        if self.byte()? != byte {
            return None;
        }
        self.run -= 1;
        match self.run {
            0 => self.stands(),
            _ => Some(Step::On),
        }
    }

    /// Whether a word ends where it stands.
    fn stands(&self) -> Option<Step> {
        let node = *self.bytes.get(self.at)?;
        Some(match node {
            ..VALUES => Step::On,
            _ if node & 1 == 1 => Step::LastWord,
            _ => Step::Word,
        })
    }

    fn branch(&mut self, node: u8, byte: u8) -> Option<Step> {
        let mut length = match node {
            0 => usize::from(self.byte()?),
            _ => usize::from(node),
        } + 1;
        while length > 5 {
            let less = byte < self.byte()?;
            let by = self.byte()?;
            let by = match by {
                ..0xc0 => usize::from(by),
                0xc0..0xf0 => self.number(usize::from(by - 0xc0), 1)?,
                0xf0..0xfe => self.number(usize::from(by - 0xf0), 2)?,
                0xfe => self.number(0, 3)?,
                _ => self.number(0, 4)?,
            };
            if less {
                length >>= 1;
                self.at += by;
            } else {
                length -= length >> 1;
            }
        }
        for _ in 1..length {
            if self.byte()? == byte {
                let node = *self.bytes.get(self.at)?;
                if node & 1 == 1 {
                    return Some(Step::LastWord);
                }
                self.at += 1;
                let lead = node >> 1;
                let by = match lead {
                    ..0x51 => usize::from(lead.checked_sub(0x10)?),
                    0x51..0x6c => self.number(usize::from(lead - 0x51), 1)?,
                    0x6c..0x7e => self.number(usize::from(lead - 0x6c), 2)?,
                    0x7e => self.number(0, 3)?,
                    _ => self.number(0, 4)?,
                };
                self.at += by;
                return self.stands();
            }
            let node = self.byte()?;
            self.skip_value(node);
        }
        if self.byte()? != byte {
            return None;
        }
        self.stands()
    }

    /// Past the value whose first byte, `node`, was read.
    fn skip_value(&mut self, node: u8) {
        self.at += match node >> 1 {
            ..0x51 => 0,
            0x51..0x6c => 1,
            0x6c..0x7e => 2,
            0x7e => 3,
            _ => 4,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines as Chromium breaks them where each may hold no more than one word: of the Universal Declaration of Human
    /// Rights, and of Chromium's own words in Thai. A break after a space is the rules', not the lists'.
    const BROKEN: &[&str] = &[
        "โดยที่|รัฐ|สมา|ชิ|ก|ต่าง|ปฎิ|ญาณ|จะ|ให้|บรรลุ|ถึง|ซึ่ง|การ|ส่ง|เสริม|การ|เคารพ|และ|การ|ปฎิบัติ|ตาม|ทั่ว|สากล|ต่อ|สิทธิ|มนุษย|ชน|และ|อิสรภาพ|หลัก|มูล |โดย|ร่วม|มือ|กับ|สหประชาชาติ",
        "ทุก|คน|มี|สิทธิ|ที่|จะ|เป็น|เจ้าของ|ทรัพย์สิน|โดย|ลำพัง|ตนเอง |เช่น|เดียว|กับ|โดย|ร่วม|กับ|ผู้|อื่น",
        "บุคคล|ใด |ๆ |จะ|ถูก|ตัด|สัญชาติ|ของ|ตน|โดย|พลการ |หรือ|ถูก|ปฏิเสธ|สิทธิ|ที่|จะ|เปลี่ยน|สัญชาติ|ไม่|ได้",
        "การ|สมรส |จะ|กระทำ|กัน|ก็|แต่|ด้วย|ความ|ยินยอม|โดย|อิสระ|และ|เต็ม|ที่|ของ|ผู้|ที่|เจตนา|จะ|เป็น|คู่|สมรส",
        "หมาย|เลข|ซีเรีย|ล: |$1",
        "สมา|ร์ท|โฟน",
        "ทำงาน|ใน|เบื้อง|หลัง|เมื่อ|มี|การ|ขอ|จาก|แอปพลิเคชัน|ที่มา|พร้อม|เครื่อง|ที่|ประสาน|งาน|กัน",
        "ทำงาน|ด้าน|ความ|ปลอดภัย|ให้|องค์กร |เช่น |จัดการ|ใบรับ|รอง|และ|คีย์|ที่|จัด|เก็บ|ไว้|ใน|อุปกรณ์",
        "ດ້ວຍ|ເຫດ|ວ່າ: |ການ|ຮັບຮູ້|ກຽດຕິສັກ|ອັນ|ມີ|ປະຈຳ|ຢູ່|ຕົວ|ບຸກຄົນ|ໃນ|ວົງ|ສະກຸນ|ຂອງ|ມະນຸດ|ທຸກ|ໆ|ຄົນ |ແລະ |ການ|ຮັບຮູ້|ສິດ|ສະເໝີພາບ |ແລະ |ສະ|ເຖຍ|ລະ|ພາບ|ຂອງ|ບຸກຄົນ|ເຫຼົ່າ|ນັ້ນ |ປະກອບ|ເປັນ|ຮາກຖານ|ຂອງ|ສິດ|ເສລີພາບ |ຍຸດຕິທຳ |ແລະ |ສັນຕິພາບ|ຂອງ|ໂລກ.",
        "សេចក្ដី|ប្រកាស|ជាសកល|ស្ដីពី|សិទ្ធិ|មនុស្ស",
        "មនុស្ស|គ្រប់|រូប |មាន|សិទ្ធិ|សេរី|ភាព|ក្នុង|ការ|ប្រជុំ |ឬ|ការ|រួម|គ្នា|ជា|សមាគម |ដោយ|សន្ដិ|វិធី។",
        "ជន|គ្រប់|រូប |មាន|សិទ្ធិឱ្យ|គេ|ទទួល|ស្គាល់|បុគ្គលិកលក្ខណៈ|គតិយុត្ដ|របស់|ខ្លួន |នៅ|គ្រប់ទី|កន្លែង។",
        "មនុស្ស|គ្រប់|រូប |មាន|សិទ្ធិ|ចូល|បម្រើ|មុខងារសាធារណៈ|នៃ|ប្រទេស|របស់|ខ្លួន |ក្នុង|លក្ខ|ខណ្ឌ|សមភាព។",
        "အဆိုပါ |အခွင့်အရေး|များ|နှင့် |လွတ်လပ် |ခွင့်|များ|ကို |မည်|သ|ည့် |အမှု|ကိစ္စ|တွင်|မျှ |ကုလသမဂ္ဂ၏ |ရည်ရွယ်ချက်|များ|နှင့် |လည်းကောင်း၊ |အခြေခံ|မူ|များ|နှင့် |လည်းကောင်း |ဆ|န့်|ကျင်၍ |မ|သုံးစွဲ|ရ။",
        "လူ|တိုင်း|တွင် |လွတ်လပ် |အေးချမ်း|စွာ |စုဝေး|နိုင်|ခွင့် |နှင့် |ဖွဲ့စည်း|နိုင်|ခွင့် |တို့ |ရှိ|သည်။",
        "လူ|တိုင်း|တွင် |ခွဲခြား|ခြင်း|မ|ခံ|ရ|စေ|ဘဲ၊ |တူညီ|သော |အလုပ်|အတွက် |တူညီ|သော |အခကြေးငွေ |ရ|နိုင်|ခွင့်|ရှိ|သည်။",
    ];

    #[test]
    fn words_end_where_chromium_breaks_them() {
        for line in BROKEN {
            let text = line.replace('|', "");
            let mut broken = String::new();
            let mut breaks = word_breaks(&text).into_iter().peekable();
            for (at, letter) in text.char_indices() {
                if breaks.next_if_eq(&at).is_some() {
                    broken.push('|');
                }
                broken.push(letter);
            }
            assert_eq!(broken, line.replace(" |", " "));
        }
    }

    #[test]
    fn only_the_four_scripts_are_looked_up() {
        for text in [
            "",
            "Repair the checkout",
            "ギフトカードを販売する",
            "환불 요청을 제한",
            "تمت المهمة",
            "฿100",
        ] {
            assert!(!needs_words(text), "{text}");
            assert!(word_breaks(text).is_empty(), "{text}");
        }
        assert!(needs_words("Kestrel ไทย"));
        // A short run is a word of its own.
        assert!(word_breaks("ไทย Kestrel ใคร").is_empty());
    }

    /// A list cut short, or one that isn't a list, gives no words.
    #[test]
    fn a_list_that_isnt_one_has_no_words() {
        for words in [&b""[..], &[0x1f], &[0x00], &[0x05, 0x20, 0xff], &[0xff; 9]] {
            let mut trie = Trie::new(words);
            for byte in 0..40 {
                trie.step(byte);
            }
        }
    }
}
