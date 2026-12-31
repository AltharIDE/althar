import { patternOf } from '@althar/contracts'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

/*
 * What a pattern the person narrows an automation's event with matches, for the Rust to match as JavaScript does
 * (apps/runtime/crates/kit/tests/given.rs): what each part of the language means, without a unicode flag and in any case.
 */

const kept = vectors(new URL('../../../../../apps/runtime/crates/kit/tests/vectors/givenPatterns.json', import.meta.url))
afterAll(kept.kept)

const TEXTS = [
  '',
  'fix',
  'Fix: the login',
  'prefix the logs',
  'feat(api)!: refunds, a fix',
  'one\ntwo\r\nthree\u2028four',
  'a-b_c 1.2.3',
  'aa abab abba',
  'release/2.0',
  '{2} {x} a{,2} ]',
  '\u0000\u0001\u0008\t\u000b\u000c\u001f\u00a0\ufeff',
  'x2 u0041 cA \\c \\',
  'Straße STRASSE ſ ß ẞ',
  'σ ς Σ µ μ Μ K k å Å Å İ ı i I',
  'Ünïcode ünïcode é É',
  '😀 😁 👩‍💻',
  '😀',
  'ab',
  '10-20-10',
  '日本語 テスト',
]

const PATTERNS: Readonly<Record<string, ReadonlyArray<string>>> = {
  'words and choices': ['fix', '^fix', 'fix$', '^(fix|feat)(\\(.+\\))?!?:', '^$', 'login|logs', '(?:a|b)+$', 'STRASSE', 'É'],
  'the ends of a word': ['\\bfix\\b', '\\Bfix', 'fix\\b.', '^\\b', '\\B$', '\\bé', 'é\\b'],
  'sets of characters': [
    '^\\d',
    '\\D\\d\\.\\d',
    '^\\w+$',
    '\\W\\W',
    '^\\S+$',
    '\\s\\s',
    '[\\s]$',
    '[^\\S]',
    '[^\\s\\w]',
    '^[^\\d\\D]',
    '[\\w-]{5}$',
  ],
  classes: [
    '[a-c]{4}',
    '[^a-z]',
    '^[]',
    '^[^]$',
    '[^]\\n',
    '[-a]b',
    '[a-]b',
    '[\\w-a]-',
    '[.]\\d',
    '[$^]',
    '[\\]]',
    '[[]',
    '[&&]',
    '[a&&b]',
    '[~~-]',
    '[|]',
  ],
  'a dot': ['one.two', 'three.four', '^.$', '^..$', '^.{5}$', 'e..th'],
  'how often': ['a{2}', '(ab){2}', 'a{2,}', '^a{0,1}b', 'a{,2}', '{x}', '\\{2,?\\}', 'b*?c', 'a+?b', 'o??n', 'x{0}y{0}', '(?=a){0}b'],
  'braces and brackets alone': ['}', ']', '^{', 'a{', 'x{1'],
  escapes: [
    '\\t',
    '\\v\\f',
    '\\x46ix',
    '\\x4',
    '\\u0066ix',
    '\\u004',
    '\\u{2}',
    '\\cA',
    '\\c',
    '\\c1',
    '[\\c]',
    '[\\c1]',
    '[\\c_]',
    '\\0',
    '\\00',
    '\\101',
    '\\8',
    '\\a',
    '\\-',
    '\\/',
    '\\e',
    '[\\b]',
    '[\\B]',
    '\\p{L}',
    '\\k',
    '\\k<a>',
  ],
  'what a group matched': [
    '(a)\\1',
    '(ab)\\1',
    '(\\d+)-\\d+-\\1',
    '^(a)?\\1b',
    '\\1(a)',
    '(a)\\2',
    '(?<x>a)\\k<x>',
    '(?<x>a)(?<y>b)\\k<y>\\k<x>',
    '(A)\\1',
    '(?:(a)|b)\\1a',
    '(a)\\10',
    '(é)|(.)\\2',
  ],
  'what is around': [
    'fix(?=:)',
    'fix(?!:)',
    '(?<=pre)fix',
    '(?<!pre)fix',
    '(?<=a.*)b$',
    '^(?!.*fix)',
    '(?=.*one)(?=.*two)',
    '(?!)',
    '(?=a)*b',
    '(?<=\\b)a',
  ],
  'another case': ['ſ', '^s', 'σ', 'ς', 'µ', 'K', 'å', 'İ', 'ı', 'ß', 'ẞ', '[k-l]', '[α-ω]', '[^σ]$', '[À-Þ]', '\\u00c9', '[^é]$', '日'],
  'halves of a character': [
    '😀',
    '^😀$',
    '^[😀]$',
    '^[😀]{2}$',
    '[😀]$',
    '[^a]{2}$',
    '\\ud83d',
    '\\ud83d\\ude01',
    '\\ude00$',
    '[\\ud800-\\udbff]',
    '[\\u0000-\\uffff]{2}$',
    '^[^\\ud83d]',
    '[ -\\uffff]$',
    '\\w\\W$',
  ],
}

describe('what a pattern of the person’s matches', () => {
  for (const [name, patterns] of Object.entries(PATTERNS))
    it(name, () => {
      const matched = patterns.map((pattern) => {
        const read = patternOf(pattern)
        if (read === null) throw new Error(`/${pattern}/ isn’t a pattern`)
        return TEXTS.flatMap((text, at) => (read.test(text) ? [at] : []))
      })
      kept.vector(name, { patterns, texts: TEXTS }, matched)
    })
})
