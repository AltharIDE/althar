import type { PermissionRequest } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'

import { MVP_RULES, type ProjectRuleSet, type RuleContext } from '../../../src/policy/rules/ruleContext'
import {
  alwaysOf,
  decide,
  decideInside,
  decideReader,
  gitRunsOf,
  hostsOfRemote,
  irreversibleOf,
  lasting,
  programOf,
  readsWeb,
  shortCommand,
  tallyKindOf,
  tearsDown,
} from '../../support/heldRules'

/*
 * Commands a line plainly shows whose words could be read as another's: an option's value for the subcommand or for
 * `--help`, the last of several methods for the only one, a name every object of JavaScript's has for a table's entry.
 */

const context: RuleContext = {
  worktree: '/work/meridian/retry/app',
  defaultBranch: 'main',
  taskBranch: 'althar/retry',
  currentBranch: 'althar/retry',
}
const everything: ProjectRuleSet = { mode: 'allow', ask: [], never: [], allow: [], commands: [] }
const runs = (command: string) =>
  ({ sessionId: 's', toolCallId: 't', title: command, kind: 'execute', paths: [], options: [], rawInput: { command } }) as PermissionRequest

/** What a command gets with everything allowed. */
const verdictOf = (command: string, project = everything) => decide(runs(command), { ...context, project })

describe('a call for help', () => {
  it.each([
    'gh --help',
    'gh pr merge --help',
    'gh pr merge 12 --help',
    'gh pr merge 12 --squash --delete-branch --help',
    'gh pr merge 12 --body=done --help',
    'gh release create v1 --help --title x',
    'gh api -X DELETE repos/o/r --help',
    'gh --version',
    'glab mr merge 4 --help',
    'glab mr approve 4 --help',
  ])('does nothing on the host: %s', (command) => {
    assert.strictEqual(verdictOf(command).verdict, 'allow')
  })

  it.each([
    // The value of another flag, posted or merged with.
    ['gh pr merge 5 --body --help', 'ask'],
    ['gh pr merge 5 -b --help', 'ask'],
    ['gh pr merge 5 --subject --version', 'ask'],
    ['gh pr comment 5 --body --help', 'ask'],
    ['gh issue create -t --help', 'ask'],
    ['gh release create v1 --notes --version', 'ask'],
    ['gh api -X DELETE repos/o/r -f --help', 'ask'],
    ['glab mr merge 4 -m --help', 'ask'],
    ['glab mr note 4 --message --help', 'ask'],
    ['gh pr review 5 --approve --body --version', 'deny'],
    ['gh pr review 5 --approve --body --help', 'deny'],
    ['glab mr approve 4 --sha --help', 'deny'],
    // A flag that isn't known to take none, one turned off again, an argument after `--`, and where the output goes.
    ['gh pr merge 5 --unheard-of --help', 'ask'],
    ['gh pr merge 5 --help --help=false', 'ask'],
    ['gh pr merge 5 -h=false --help', 'ask'],
    ['gh pr merge -- 5 --help', 'ask'],
    ['gh pr merge 5 > --help', 'ask'],
    // What the shell makes of a word could be any of those.
    ['gh pr merge 5 $MORE --help', 'ask'],
    ['gh pr merge 5 "$MORE" --help', 'ask'],
  ])('is only where the program would show it: %s, %s', (command, verdict) => {
    assert.strictEqual(verdictOf(command).verdict, verdict)
  })
})

describe('the methods of a call to a code host’s API', () => {
  it.each([
    ['gh api -X GET -X DELETE repos/o/r', 'ask'],
    ['gh api -X DELETE -X GET repos/o/r', 'ask'],
    ['gh api --method GET --method DELETE repos/o/r', 'ask'],
    ['gh api --method=GET --method=DELETE repos/o/r', 'ask'],
    ['gh api -XGET -XDELETE repos/o/r', 'ask'],
    ['gh api --method GET -X DELETE repos/o/r', 'ask'],
    ['gh api --method GET -XDELETE repos/o/r', 'ask'],
    ['gh api -X=GET -X=DELETE repos/o/r', 'ask'],
    ['gh api -Xdelete repos/o/r', 'ask'],
    ['gh api -iXDELETE repos/o/r', 'ask'],
    ['gh api -iX DELETE repos/o/r', 'ask'],
    ['glab api -X GET -X POST projects/1/issues/2/comments', 'ask'],
    ['glab api -X GET -X POST projects/1/merge_requests/4/approve', 'deny'],
    ['gh api -X GET --method PUT repos/o/r/branches/main/protection', 'deny'],
    // A field joined to its flag makes the call a POST too.
    ['gh api repos/o/r/issues -ftitle=x', 'ask'],
    ['gh api repos/o/r/issues -Ftitle=x', 'ask'],
  ])('count, whichever comes last: %s, %s', (command, verdict) => {
    assert.strictEqual(verdictOf(command).verdict, verdict)
  })

  it.each([
    'gh api -X GET repos/o/r/releases',
    'gh api -XGET repos/o/r/releases -f per_page=100',
    'gh api --method GET --method HEAD repos/o/r/releases',
    'gh api -i repos/o/r/releases',
    'gh api -HX-GitHub-Api-Version:2022-11-28 repos/o/r/releases',
    'gh api repos/o/r/releases -q .[].name',
  ])('let what only reads through: %s', (command) => {
    assert.strictEqual(verdictOf(command).verdict, 'allow')
  })
})

describe('options before the subcommand', () => {
  it.each([
    'kubectl -n prod delete deployment api',
    'kubectl --namespace prod --context live delete deployment api',
    'kubectl -l app=api delete pods',
    'helm -n prod uninstall api',
    'helm --kube-context live --namespace prod uninstall api',
    'npm --registry https://npm.example.com publish',
    'npm -w packages/api publish',
    'npm --tag next --access public publish',
    'pnpm -C packages/api publish',
    'pnpm --filter api publish',
    'yarn --cwd packages/api publish',
    'bun --cwd packages/api publish',
    'cargo +nightly publish',
    'cargo --config net.offline=false publish',
    'cargo -Z unstable-options publish',
    'poetry -C packages/api publish',
    'gem --config-file x push api.gem',
    'cdk --profile live destroy',
    'cdk -a bin/app.js --context env=live destroy',
    'pulumi -C infra destroy',
    'pulumi --cwd infra -s live destroy',
    'wrangler --config live.toml delete',
    'vercel --token x remove api',
    'vercel -S team rm api',
    'netlify --auth x sites:delete',
    'fly -a api destroy',
    'fly --access-token x apps destroy api',
    'fly apps --config live.toml destroy api',
    'gh -R o/r pr merge 5',
    'gh pr -R o/r merge 5',
    'gh pr --body done merge 5',
    'gh pr --subject x --body done merge 5',
    'gh release --title x create v1',
    'glab --repo o/r mr merge 4',
    'terraform -chdir=infra destroy',
    'sudo kubectl -n prod delete deployment api',
    'npx -y vercel --token x remove api',
    `sh -c 'kubectl -n prod delete deployment api'`,
  ])('hide nothing that can’t be undone: %s', (command) => {
    const decided = verdictOf(command)
    assert.strictEqual(decided.verdict, 'ask')
    assert.include((decided as { reason: string }).reason, 'asks even with everything allowed')
    assert.isTrue(lasting(runs(command), context))
    assert.isDefined(irreversibleOf(runs(command), context))
  })

  it('hide nothing an agent may never do', () => {
    for (const command of [
      'gh pr --body x review 5 --approve',
      'gh -R o/r secret set KEY',
      'glab mr -m x approve 4',
      'gh repo --description x edit --visibility public',
      'gh --hostname ghe.example.com auth token',
      'gh auth --hostname ghe.example.com token',
      'gh --hostname ghe.example.com auth status --show-token',
    ])
      assert.strictEqual(verdictOf(command).verdict, 'deny', command)
  })

  it('ask under the first rules where they deploy, and stay what a teardown is', () => {
    for (const command of [
      'kubectl -n prod apply -f api.yaml',
      'helm -n prod upgrade api .',
      'fly -a api deploy',
      'npm --prefix web run deploy',
    ])
      assert.strictEqual(decide(runs(command), context).verdict, 'ask', command)
    assert.isTrue(tearsDown('kubectl -n prod delete deployment api'))
    assert.isFalse(tearsDown('kubectl -n delete-me get pods'))
  })

  it('leave ordinary commands as they were', () => {
    for (const command of [
      'kubectl -n prod get pods',
      'kubectl -n prod logs deploy/api',
      'helm -n prod list',
      'helm --kube-context live status api',
      'npm --registry https://npm.example.com install',
      'npm --silent run publish-docs',
      'npm --workspace api run build',
      'pnpm -w run build',
      'pnpm --filter api test',
      'cargo +nightly build',
      'cargo --color always test',
      'terraform -chdir=infra plan -destroy',
      'cdk --profile live diff',
      'gh -R o/r pr view 5',
      'gh pr -R o/r list --label merge',
      'gh pr edit 5 --title merge',
      'fly -a api status',
      'vercel --token x ls',
    ])
      assert.strictEqual(verdictOf(command).verdict, 'allow', command)
  })
})

describe('a teardown and a dry run', () => {
  it.each([
    'terraform apply -destroy',
    'terraform apply --destroy',
    'terraform apply -destroy=true',
    'terraform apply -destroy=1 -auto-approve',
    'terraform apply -auto-approve -destroy=TRUE',
    'terraform apply -destroy=false -destroy=true',
    'tofu apply -destroy=true',
    'terraform -chdir=infra apply -destroy=true',
    // A dry run said and taken back, or only another flag's value.
    'npm publish --dry-run --dry-run=false',
    'npm publish --dry-run --no-dry-run',
    'helm uninstall api --description --dry-run',
    'kubectl delete deployment api --dry-run=client --dry-run=none',
  ])('are read as given: %s asks', (command) => {
    assert.strictEqual(verdictOf(command).verdict, 'ask')
  })

  it('are read as given: these go ahead', () => {
    for (const command of [
      'terraform apply',
      'terraform apply -destroy=false',
      'terraform plan -destroy=true',
      'npm publish --tag next --dry-run',
      'npm --registry https://npm.example.com publish --dry-run',
      'kubectl -n prod delete deployment api --dry-run=server',
    ])
      assert.strictEqual(verdictOf(command).verdict, 'allow', command)
  })
})

describe('a name every object has', () => {
  const NAMES = ['constructor', 'toString', 'valueOf', 'hasOwnProperty', '__proto__', 'isPrototypeOf']

  it('is a program like any other the rules don’t know', () => {
    for (const name of NAMES)
      for (const rest of ['', ' x', ' -x', " <<'EOF'\nx\nEOF", ' && git push --force', '; cp a b']) {
        const said = (program: string, answer: (request: PermissionRequest) => unknown) =>
          JSON.stringify(answer(runs(program + rest))).replaceAll(program, 'it')
        for (const answer of [
          (request: PermissionRequest) => decide(request, context),
          (request: PermissionRequest) => decide(request, { ...context, project: everything }),
          (request: PermissionRequest) => decideReader(request),
          (request: PermissionRequest) => decideReader(request, { trusted: true }),
          (request: PermissionRequest) => alwaysOf(request, context),
        ])
          assert.strictEqual(said(name, answer), said('unheardof', answer), name + rest)
      }
  })

  it('is no stash command, code host or folder flag', () => {
    for (const name of NAMES) {
      assert.deepStrictEqual(hostsOfRemote(`https://${name.toLowerCase()}/o/r.git`), [name.toLowerCase()])
      const decided = decide(runs(`git stash ${name}`), context)
      assert.deepStrictEqual(decided, decide(runs('git stash unheardof'), context), name)
    }
  })
})

describe('a rule of the person’s that names a host', () => {
  const project = (commands: ProjectRuleSet['commands'], mode: ProjectRuleSet['mode'] = 'allow'): ProjectRuleSet => ({
    ...MVP_RULES,
    mode,
    commands,
  })
  const line = 'curl https://api.example.com/x'

  it('asks or refuses whatever an allow rule beside it says, first or last', () => {
    const allow = { pattern: 'example.com', decision: 'allow' } as const
    const asks = { pattern: 'api.example.com', decision: 'ask' } as const
    const never = { pattern: 'api.example.com', decision: 'never' } as const
    for (const mode of ['allow', 'rules', 'ask', 'coordinator'] as const) {
      for (const commands of [
        [allow, asks],
        [asks, allow],
      ]) {
        const decided = verdictOf(line, project(commands, mode))
        assert.strictEqual(decided.verdict, 'ask', mode)
        assert.include((decided as { reason: string }).reason, 'api.example.com', mode)
      }
      assert.strictEqual(verdictOf(line, project([allow, asks, never], mode)).verdict, 'deny', mode)
    }
  })

  it('refuses before a rule by how the command starts asks', () => {
    const commands = [
      { pattern: 'curl', decision: 'ask' },
      { pattern: 'example.com', decision: 'never' },
    ] as const
    assert.strictEqual(verdictOf(line, project(commands)).verdict, 'deny')
    assert.strictEqual(decideInside(runs(line), { ...context, project: project(commands) }).verdict, 'deny')
  })
})

describe('a line that would take too much to read', () => {
  const TOO_MUCH = "Althar can't read all of this command: it is too long, or hands itself on too many times. Run it in smaller parts."

  it('is refused, and gets no pass, no rule and no other name', () => {
    for (const start of ['xargs ', 'eval ']) {
      const command = `${start.repeat(100)}rm -rf /`
      const request = runs(command)
      const refused = { verdict: 'deny', reason: TOO_MUCH } as const
      assert.deepStrictEqual(decide(request, context), refused)
      assert.deepStrictEqual(verdictOf(command), refused)
      assert.deepStrictEqual(decideInside(request, { ...context, project: everything }), refused)
      assert.strictEqual(decideReader(request).verdict, 'deny')
      assert.deepStrictEqual(alwaysOf(request, context), { command: null, prefix: null, kind: null, allow: [], deny: [] })
      assert.isUndefined(irreversibleOf(request, context))
      assert.isFalse(lasting(request, context))
      assert.strictEqual(tallyKindOf(request, context), 'other')
    }
    const deep = `${'eval '.repeat(100)}git push --force`
    assert.deepStrictEqual(gitRunsOf(deep, context), [])
    assert.isTrue(tearsDown(deep))
    assert.isUndefined(programOf(deep))
    assert.isFalse(readsWeb(deep))
    assert.strictEqual(shortCommand(deep), deep)
  })
})
