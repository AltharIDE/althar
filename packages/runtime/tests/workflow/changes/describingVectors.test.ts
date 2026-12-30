import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { forHost } from '../../../src/connections/codeHosts/credit'
import {
  bodyOf,
  descriptionAsk,
  framedOf,
  sameDescription,
  titleWords,
  withDescribed,
} from '../../../src/connections/codeHosts/pullRequestWords'
import { answersOf, followUpBody, followUpWords } from '../../../src/workflow/changes/followUpWords'
import { detailsOf, sealOf, type ReviewRecord, SEAL_STYLES, unreviewedNote } from '../../../src/workflow/changes/pullRequestReview'

/*
 * What a pull request Althar opens is called and says, kept for the Rust to say the same (apps/runtime/crates/place/src/
 * code_hosts/pull_request_words.rs and descriptions.rs; crates/workflow/src/changes/follow_up_words.rs and review_shown.rs).
 */

const AGENTS = ['Claude Code', 'Codex']
const LONG = 'The rounding of a line’s total is wrong where a discount leaves half a cent, and every receipt after it is off. '.repeat(4)

/** Made up: as long as a credential, with a digit. */
const VALUE = 'words-4-'.repeat(3)

const TITLES = [
  ['Round up', null],
  ['  Round\n up\tthe  totals ', null],
  ['Round up\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)', null],
  ['Co-Authored-By: Codex <noreply@openai.com>', null],
  ['MER-231: Round up', 'MER-231'],
  ['[mer-231] Round up', 'MER-231'],
  ['MER-231 – Round up', 'MER-231'],
  ['MER-231Round up', 'MER-231'],
  ['MER-2310: Round up', 'MER-231'],
  [`MER-231: Round up, not sk-${VALUE}`, 'MER-231'],
  ['Adds basic tests/e2e/login.spec.ts checks', null],
  ['MER-231', 'MER-231'],
  ['[MER-231 Round up', 'MER-231'],
  ['After #12: MER-231: after !7:  Round up', 'MER-231'],
  ['After #12: Round up', null],
  ['#12 Round up', '#12'],
  ['A.B: up', 'A.B'],
  ['AxB: up', 'A.B'],
  ['É-1: up', 'é-1'],
] as const

/* What a lead writes, as its host gets it: a made-up value goes; words stay. */
const WRITTEN = [
  'Adds basic validation for the bearer token, reads `?token=` and `?key=name`, and drops sk-loading-dots.',
  `Sent \`Bearer ${VALUE}\`, sk-${VALUE} and /x?token=${VALUE}&a=1 to https://me:${VALUE}@host.test/x.`,
  `Rounds up, tried with sk-${VALUE}.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)`,
  // Words after `basic` and `bearer` that name a file, or are joined as one's name is.
  'Adds basic tests/e2e/login.spec.ts checks, and bearer src/auth/BearerToken2.test.tsx.',
  'fix(auth): basic packages/runtime-2/src/index.ts loads; auth: basic docs/2026-12-30-release-notes.md',
  // What is a header's: by its name, whatever it is but a word that stands for one; by a quote, what is long with a digit.
  `Authorization: Bearer ${VALUE}, authorization: basic made4, Proxy-Authorization = Basic MADEup, x-auth-token:bearer made/up`,
  'Authorization: Bearer token. `"authorization": "Bearer your-token"`, "Bearer token" and \'basic checks\'.',
  `{"authorization": "Bearer ${VALUE}"}, {\\"Authorization\\":\\"Basic made+up=\\"}, "bearer ${VALUE}", 'Basic ${VALUE}'`,
  // Encoded or made at random, wherever it stands.
  'Send basic V29yZHM6bWFkZS11cC1mb3ItYS10ZXN0 or Bearer Wm9yZHM2.bWFkZS11/cC1mb3I_dGVz4dA on, never bearer made4upfora4test4.',
  'With basic words/words/words/4=, bearer 4444-4444-4444-4444 or bearer 3a4b5c6d-7e8f-9a0b-1c2d-3e4f5a6b7c8d.',
]

const HERE = { key: '#12', url: 'https://github.com/meridian/api/issues/12', sameHost: true }
const AWAY = { key: 'MER-231', url: 'https://linear.app/meridian/issue/MER-231', sameHost: false }
const TEMPLATE = '## What changed\n\n<!-- Say it here. -->\n\n## Checklist\n\n- [x] Tested\n- [ ] Documented\n'
const PLACELESS = '- [x] I read the guide\n'
const FOLLOW = { text: 'Follows #2, which merged, with more work on the same task.', answers: false }
const ANSWER = { text: 'The review after #2 merged found a problem in it.', answers: true }
const REVIEW = { seal: '<picture></picture>', details: '<details></details>', note: '> **Once**' }

const bodies = [
  {},
  { lead: 'Rounded up.' },
  { lead: 'Rounded up.', built: ' Totals round up. ' },
  { lead: '  ', built: '', followUp: FOLLOW },
  { lead: 'Rounded up.', followUp: FOLLOW },
  { lead: 'Rounded up.', followUp: ANSWER },
  { built: ANSWER.text, followUp: ANSWER },
  { followUp: ANSWER },
  { written: 'Written.', built: 'Built.', followUp: ANSWER },
  ...[TEMPLATE, PLACELESS].flatMap((template) => [
    { template },
    { template, lead: 'Rounded up.' },
    { template, lead: 'Rounded up.', followUp: ANSWER },
    { template, written: 'Written.', lead: 'Rounded up.' },
    { template, written: '## What changed\n\nWritten.\n\n## Checklist\n\n- [x] Tested\n- [x] Documented\n' },
  ]),
  { issues: [{ ...HERE, partOf: false }] },
  {
    lead: 'Rounded up.',
    issues: [
      { ...HERE, partOf: false },
      { ...AWAY, partOf: false },
    ],
  },
  {
    issues: [
      { ...AWAY, partOf: true },
      { ...HERE, partOf: false },
    ],
  },
  { issues: [{ ...AWAY, partOf: true }], credit: false },
  { lead: 'Rounded up.', credit: false },
  { lead: 'Rounded up.', credit: false, automation: 'Weekly *tidy*' },
  { lead: 'Rounded up.', automation: 'Tidy', review: REVIEW, issues: [{ ...HERE, partOf: false }] },
  { lead: 'Rounded up.', review: { seal: null, details: null, note: REVIEW.note } },
] as const

interface Asked {
  readonly lead?: string
  readonly built?: string
  readonly written?: string
  readonly template?: string
  readonly followUp?: { readonly text: string; readonly answers: boolean }
  readonly issues?: ReadonlyArray<{ readonly key: string; readonly url: string; readonly sameHost: boolean; readonly partOf: boolean }>
  readonly credit?: boolean
  readonly automation?: string
  readonly review?: { readonly seal: string | null; readonly details: string | null; readonly note: string | null }
}

const finding = (claim: string, more: object = {}) => ({ severity: 'major', file: null, line: null, claim, ...more })
const FIX = { subject: 'Round a discount’s half cent up', body: 'It was\ncut.' }
const follows = [
  { written: 'After #2: MER-231: Round discounts too', commits: [FIX], findings: [] },
  { written: '  ', commits: [FIX, { subject: 'Test it', body: '' }], findings: [] },
  { written: null, commits: [], findings: [finding('It cuts. Then it goes on.', { title: ' ' })] },
  { written: null, commits: [], findings: [finding('It cuts v1.2 off\nat the end', { file: 'src/a.ts', line: 7, title: 'Cut short' })] },
  { written: null, commits: [], findings: [finding(LONG, { file: 'src/a.ts' }), finding('Second!', { title: null, line: 3 })] },
  { written: 'x'.repeat(80), commits: [], findings: [] },
  { written: null, commits: [], findings: [] },
]

const RECORD: ReviewRecord = {
  reviewer: 'GPT-6.1 Sol',
  lead: 'Claude Opus 5.5',
  passes: 1,
  sha: 'a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0',
  date: '2026-11-02',
  changed: [],
  kept: [],
}
const reviews: ReadonlyArray<ReviewRecord> = [
  RECORD,
  {
    ...RECORD,
    passes: 3,
    changed: [
      { what: 'Rounds a <half> cent & up\nnow', commits: ['1234567890', 'abcdef0123'] },
      { what: LONG, commits: [] },
    ],
    kept: [
      { point: 'The name is long', why: 'It is what the host calls it' },
      { point: 'x'.repeat(300), why: null },
    ],
  },
  { ...RECORD, sha: null },
  { ...RECORD, reviewer: 'Modèle' },
  { ...RECORD, reviewer: 'A model with a name too long to set here' },
  { ...RECORD, reviewer: 'R&D "Sol" 1+1' },
  { ...RECORD, passes: 100 },
  { ...RECORD, passes: 2, unreviewed: true },
  { ...RECORD, tiny: { files: ['src/a.ts', 'src/<b>.ts'], lines: 1 } },
  { ...RECORD, tiny: { files: ['src/a.ts'], lines: 4 } },
]

const TAIL = 'Opened by [Althar](https://github.com/AltharIDE/althar).'
const SEAL = '<picture>\n<img src="a">\n</picture>'
const FOLDED = '<details>\n<summary>Reviewed by Sol</summary>\n\nIt read it.\n</details>'
const LINKED = 'Issue: [MER-231](https://linear.app/meridian/issue/MER-231)'
/* A description as a host has it: Althar's, someone's, or some of both. */
const framings = [
  '',
  'Someone’s own words.\n\nAnd more.',
  `${SEAL}\n\n${unreviewedNote(2)}\n\nWritten.\n\n${FOLDED}\n\n${LINKED}\n\n${TAIL}`,
  `${SEAL}\n\n${unreviewedNote(null)}\n\n${TAIL}`,
  `${unreviewedNote(1)}\n\n${SEAL}\n\nWritten.`,
  SEAL,
  `${SEAL} and more`,
  `<picture>\n</picture>\n\nWritten.`,
  `<picture>\n<b>\n</picture>x\n</picture>\n\nWritten.`,
  `Written.\n\n${LINKED}\nPart of #12, MER-9\n\n${TAIL}`,
  `Written.\n\nIssues: #12, #13`,
  `Written.\n\nIssue: #12\n\nSomething else.\n\n${TAIL}`,
  `Written.\n\nIssue: #12 and more\n\n${TAIL}`,
  `Written.\n\nIssue: [a](b)c\n\n${TAIL}`,
  `Written.\n\n\nIssue: #12\n\n\n${TAIL}`,
  `Written.\n\n${TAIL}\n\nAdded on the host.`,
  `Written.\n\n${TAIL} Really.\nNext line.`,
  `Written ${TAIL}`,
  `${TAIL}\n\nBetween.\n\n${TAIL}`,
  `Written.\n\n<details>\n<summary>Reviewed by Sol</summary>\n\nNever closed.`,
  `Written. ${FOLDED}`,
  `  Written.\r\n\r\n${FOLDED.replace(/\n/g, '\r\n')}\r\n\r\n${TAIL}\r\n`,
]
const template = { path: '.github/pull_request_template.md', text: TEMPLATE }
const asks = [
  { undescribed: [{ name: 'api', template: null }], several: false },
  { undescribed: [{ name: 'api', template }], several: false },
  { undescribed: [{ name: 'api', template: { ...template, text: LONG.repeat(20) } }], several: true },
  {
    undescribed: [
      { name: 'api', template: null },
      { name: 'web', template },
      { name: 'docs', template: { path: 'docs/pull_request_template.md', text: PLACELESS } },
    ],
    several: true,
  },
]

describe('what a pull request Althar opens says, held for the Rust', () => {
  const kept = vectors(new URL('../../../../../apps/runtime/crates/workflow/tests/vectors/describing.json', import.meta.url))
  afterAll(() => kept.kept())

  it('says its title', () => {
    for (const [text, key] of TITLES) kept.vector(`title ${JSON.stringify(text)}`, { text, key }, titleWords(text, AGENTS, key))
  })

  it('says what its lead wrote without a credit or a credential', () => {
    for (const [at, text] of WRITTEN.entries()) kept.vector(`written ${at}`, { text }, forHost(text, AGENTS))
  })

  it('says its description', () => {
    for (const [at, given] of (bodies as ReadonlyArray<Asked>).entries()) {
      const { followUp } = given
      const body = bodyOf({
        lead: given.lead ?? null,
        built: given.built ?? null,
        written: given.written ?? null,
        template: given.template ?? null,
        ...(followUp === undefined ? {} : followUp.answers ? { ahead: followUp.text } : { fallback: followUp.text }),
        issue: given.issues ?? [],
        credit: given.credit ?? true,
        automation: given.automation ?? null,
        review: given.review ?? null,
      })
      kept.vector(`body ${at + 1}`, given, body)
    }
  })

  it('says it anew, with what Althar put around it as it was', () => {
    for (const [at, body] of framings.entries()) {
      const anew = ['Said anew.\n', '  '].map((described) => withDescribed(body, described))
      const { head, described, tail } = framedOf(body)
      kept.vector(`framed ${at + 1}`, body, { head, described, tail: tail[0] ?? null, anew })
    }
    for (const [a, b] of [
      ['One\r\ntwo ', 'One\ntwo'],
      ['One\ntwo', 'One\n\ntwo'],
    ] as const)
      kept.vector(`same ${JSON.stringify(a)}`, [a, b], sameDescription(a, b))
  })

  it('asks for the one a lead left out', () => {
    for (const [at, given] of asks.entries()) kept.vector(`asked ${at + 1}`, given, descriptionAsk(given.undescribed, given.several))
  })

  it('says what one that follows another does', () => {
    for (const [at, given] of follows.entries()) {
      const findings = answersOf(JSON.stringify(given.findings))
      const said = {
        words: followUpWords({ ...given, findings }, AGENTS, 'MER-231', 48),
        merged: followUpBody({ follows: '#2', state: 'merged', findings, commits: given.commits }),
        closed: followUpBody({ follows: '!2', state: 'closed', findings, commits: given.commits }),
      }
      kept.vector(`follow-up ${at + 1}`, given, said)
    }
  })

  it('says the review it had', () => {
    for (const [at, record] of reviews.entries())
      kept.vector(`review ${at + 1}`, record, { seals: SEAL_STYLES.map((style) => sealOf(style, record)), details: detailsOf(record) })
    for (const passes of [null, 0, 1, 2, 3]) kept.vector(`note after ${passes}`, passes, unreviewedNote(passes))
  })
})
