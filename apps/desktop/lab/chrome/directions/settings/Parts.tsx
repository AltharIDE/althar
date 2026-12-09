import { BranchSelect, Segmented, Select, Switch } from '@althar/ui/primitives'
import { type ReactNode, useState } from 'react'

import { More, Notice, Row, Rows, Section, Sentence, Summary, Table, Tally, Tokens, Well } from './system'
import s from './parts.module.css'

/*
 * 8 · P: the settings system, part by part. Each part live, with its name and the rule it keeps beside it, in the order a
 * page is read: the page's lede, its summary, a section, its rows and sentences, then the parts for what a row can't
 * hold.
 */

function Specimen({ name, rule, children }: { readonly name: string; readonly rule: ReactNode; readonly children: ReactNode }) {
  return (
    <div className={s.specimen}>
      <div className={s.caption}>
        <span className={s.name}>{name}</span>
        <span className={s.rule}>{rule}</span>
      </div>
      <div className={s.live}>{children}</div>
    </div>
  )
}

const pick = (word: string) => <span className={s.pick}>{word}</span>

export function Parts() {
  const [push, setPush] = useState(true)
  const [shots, setShots] = useState(false)
  const [starts, setStarts] = useState<'checkout' | 'worktree'>('worktree')
  const [review, setReview] = useState<'major' | 'all' | 'none'>('major')
  return (
    <div className={s.parts}>
      <Specimen name="Page" rule="Its title, and a lede under it: what the page governs, in one line. The sheet is the only card.">
        <div className={s.page}>
          <span className={s.pageTitle}>Tasks</span>
          <span className={s.pageLede}>How althar’s tasks start, go and finish.</span>
        </div>
      </Specimen>
      <Specimen name="Summary" rule="The page read back in a sentence, as it stands now. It changes as the page does.">
        <Summary>
          New tasks start in <b>a worktree of their own</b>, from <b>main</b>. A finished one <b>opens a pull request for review</b>, pushes
          as it goes and moves its issue along.
        </Summary>
      </Specimen>
      <Specimen
        name="Section"
        rule="A name, a line on it, and an ⓘ for the rest. What is done for all of it sits at its end. Apart by space and one hairline: never a box."
      >
        <Section
          title="When they finish"
          lede="What a finished task opens, and what goes on by itself after."
          tip="Each switch here is this project’s own. New projects start with what Settings › Tasks says."
        />
      </Specimen>
      <Specimen
        name="Row"
        rule="A name and one line; its control at the end, every row’s at the same edge. What doesn’t fit a line waits under ⓘ, on hover or focus. No glyphs."
      >
        <Rows>
          <Row
            label="Push as it goes"
            line="What the lead commits goes up as each turn ends."
            tip="Even after you’ve looked. If someone else pushed to its branch, it waits for you."
            control={<Switch checked={push} onChange={setPush} label="Push as it goes" />}
          />
          <Row
            label="New tasks start in"
            line={starts === 'worktree' ? 'A worktree each, side by side.' : 'Your own checkout, one task at a time.'}
            tip="Local works in your own checkout, with your builds and services: one task at a time. A worktree gives each task a copy of its own that builds from cold."
            control={
              <Segmented
                label="New tasks start in"
                value={starts}
                onChange={setStarts}
                options={[
                  { value: 'checkout', label: 'Local' },
                  { value: 'worktree', label: 'Worktree' },
                ]}
              />
            }
          />
          <Row
            label="When a review is set after merge"
            line="Minor findings and nits stay in the task’s thread."
            control={
              <Select
                label="When a review is set after merge"
                value={review}
                onChange={setReview}
                options={[
                  { value: 'major', label: 'Bring back major findings' },
                  { value: 'all', label: 'Bring back every finding' },
                  { value: 'none', label: 'Bring back nothing' },
                ]}
                width={230}
              />
            }
          />
          <Row
            label="Post screenshots"
            line="Outputs’ screenshots go on the pull request, in one comment."
            indent
            control={<Switch checked={shots} onChange={setShots} label="Post screenshots" />}
          />
        </Rows>
      </Specimen>
      <Specimen
        name="Sentence"
        rule="A setting with several picks, said as a sentence. Its name where a row’s is; the sentence where a row’s line is. Picks are underlined."
      >
        <Rows>
          <Sentence label="Finished">
            A finished task opens {pick('a pull request for review')}, on a branch named{' '}
            <code className={s.code}>althar/ALT-128-fix-login</code> and titled <code className={s.code}>Fix login</code>, described in{' '}
            {pick('Althar’s own words')}.
          </Sentence>
          <Sentence label="Limits">
            When an account runs out, the work goes on with the agent’s next account, then{' '}
            {pick('moves to the strongest model with usage left')}.
          </Sentence>
        </Rows>
      </Specimen>
      <Specimen name="Table" rule="One row per repository, one column per setting each has. Never a row per repository per setting.">
        <Table
          columns={['Repository', 'Works toward']}
          rows={['althar', 'althar-mobile', 'althar-cloud', 'althar-brand'].map((name, i) => ({
            id: name,
            name,
            cells: [
              <BranchSelect
                key="b"
                label={`Work toward in ${name}`}
                variant="quiet"
                value={i === 1 ? 'release/0.10' : 'main'}
                branches={['main', 'release/0.10']}
                defaultBranch="main"
                onChange={() => undefined}
              />,
            ],
          }))}
          foot="New tasks start from it, and their pull requests go into it."
        />
      </Specimen>
      <Specimen name="Well" rule="Code, flat on the page, numbered. Never a card inside the sheet.">
        <div className={s.wells}>
          <Well label="Setup" lines={['bun install --frozen-lockfile']} />
          <Well label="Teardown, as its folder goes" lines={[]} empty="Nothing to undo." />
        </div>
      </Specimen>
      <Specimen
        name="Tokens"
        rule="A long list, grouped by what each is for, counted, and folded after a few. Open, it’s found by typing, and each goes with ×."
      >
        <Tokens
          noun="commands"
          groups={[
            {
              name: 'Tests',
              items: ['playwright', 'vitest', 'bunx vp test run', 'bunx vp test run --coverage', 'node scripts/e2e.ts', 'jest'],
            },
            { name: 'Mobile', items: ['xcrun simctl', 'xcodebuild', 'pod install', 'expo run:ios', 'expo run:android', './gradlew'] },
            { name: 'Servers', items: ['vp dev', 'bunx wrangler dev', 'next dev', 'storybook dev'] },
          ]}
          onRemove={() => undefined}
          onAdd={() => undefined}
          addLabel="Add a command"
        />
      </Specimen>
      <Specimen name="Tally" rule="What happened, as figures and bars on one scale: never a paragraph of numbers.">
        <Tally
          none=""
          rows={[
            { name: 'Writing outside the task’s worktree', asked: 52, allowed: 47, refused: 20, around: 22 },
            { name: 'What a reader may not do', asked: 0, allowed: 0, refused: 362, around: 311 },
            { name: 'Commands Althar couldn’t read', asked: 3, allowed: 3, refused: 2, around: 2 },
          ]}
        />
      </Specimen>
      <Specimen name="More" rule="What’s rarely needed, a click away at the foot of its section, with what it holds named.">
        <More label="Review bots and repository files" names="0 bots heard · Kept on this Mac">
          <Notice>Nothing here yet.</Notice>
        </More>
      </Specimen>
      <Specimen name="Notice" rule="A line that waits on you, in violet with its dot; one that only says how it stands, plain.">
        <div className={s.notices}>
          <Notice tone="yours">GitHub isn’t connected: pull requests can’t open.</Notice>
          <Notice>Tasks already made keep theirs.</Notice>
        </div>
      </Specimen>
    </div>
  )
}
