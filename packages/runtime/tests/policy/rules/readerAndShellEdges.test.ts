import type { PermissionRequest } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'

import { decideReader } from '../../../src/policy/rules/readerRules'
import {
  commandsIn,
  copied,
  onlyRedirects,
  parseCommandLine,
  programOf,
  readings,
  readsWeb,
  shortCommand,
  splitCommandLine,
  takesScript,
  unwrap,
  withoutQuotedHeredocs,
  writes,
  xargsRuns,
} from '../../../src/policy/rules/shellCommands'

/*
 * What a reader may run and how a command line is read, on the rarer shapes: flags that take a value, a count handed to
 * a flag, a variable a loop sets, a script given to PowerShell, and the wrappers around a program. Each is read as the
 * shell (or Windows) would run it.
 */

const executing = (command: string): PermissionRequest => ({
  sessionId: 's',
  toolCallId: 't',
  title: command,
  kind: 'execute',
  paths: [],
  options: [],
  rawInput: { command },
})

const reader = (command: string) => {
  const decided = decideReader(executing(command))
  return decided.verdict === 'deny' ? decided.reason : 'allowed'
}

const coordinator = (command: string) => {
  const decided = decideReader(executing(command), { cwd: '/work/meridian/.coordinator', trusted: true })
  return decided.verdict === 'deny' ? decided.reason : 'allowed'
}

const refusedWith = (reason: string, fragment: string) => assert.include(reason, fragment)

describe('the flags a reader may give a program', () => {
  it('reads a flag that takes a value joined, as the next word, or at the end of the line', () => {
    assert.strictEqual(reader('sort -k1 notes.md'), 'allowed')
    assert.strictEqual(reader('sort -k 1 notes.md'), 'allowed')
    assert.strictEqual(reader('sort -S1 -k'), 'allowed')
    assert.strictEqual(reader('sort --key=1 notes.md'), 'allowed')
    assert.strictEqual(reader('sort -t: notes.md'), 'allowed')
  })

  it('takes a number for a count, and everything after `--` for a file', () => {
    assert.strictEqual(reader('sort -5 notes.md'), 'allowed')
    assert.strictEqual(reader('sort -- -o notes.md'), 'allowed')
  })

  it('refuses a flag the list leaves out, short or long, naming it', () => {
    refusedWith(reader('sort -o out notes.md'), '`sort -o` isn')
    refusedWith(reader('sort --foo notes.md'), '`sort --foo` isn')
  })

  it('refuses any flag of a program that lists none, and a name where it would be written to', () => {
    refusedWith(coordinator('arch -x'), '`arch -x` isn')
    refusedWith(coordinator('arch --foo'), '`arch --foo` isn')
    refusedWith(coordinator('arch x'), '`arch` would write to its last operand')
    assert.strictEqual(coordinator('arch'), 'allowed')
  })

  it('reads a file name the shell expands where it stands, though a quoted `)` ends the line', () => {
    // A `)` alone at the end closes a subshell where one is open; quoted, it is a name, and moves no other word.
    for (const read of [reader, coordinator]) {
      refusedWith(read("rg x * ')'"), 'The shell would expand `*`')
      refusedWith(read("rg x * ')' ')'"), 'The shell would expand `*`')
      assert.strictEqual(read("rg env x ')' ')'"), 'allowed')
    }
  })
})

describe('an `awk` program', () => {
  it('may be given a separator, a variable and `--` before it, and none at all', () => {
    assert.strictEqual(reader('awk -F: "{print 1}" notes.md'), 'allowed')
    assert.strictEqual(reader('awk -v x=1 "{print x}"'), 'allowed')
    assert.strictEqual(reader('awk -- "{print}" notes.md'), 'allowed')
    assert.strictEqual(reader('awk'), 'allowed')
    assert.strictEqual(reader('awk "{print x || y}"'), 'allowed')
  })

  it('is refused when it loads its program from a file, or runs a command or writes a file', () => {
    refusedWith(reader('awk -f p.awk notes.md'), '`awk -f` reads its program from a file')
    refusedWith(reader('awk "BEGIN{system(\\"x\\")}"'), '`awk` may only print what it reads here')
    refusedWith(reader('awk "{print > \\"f\\"}"'), '`awk` may only print what it reads here')
  })
})

describe('a read a reviewer ran, as Codex reviewers ran them in the week of 2 December', () => {
  // Each was refused, and each refusal ended its reviewer's turn: a refusal beyond the irreversible list is a bug.
  it('is let through wherever it only prints', () => {
    for (const command of [
      "sed -n '1850,1885p;2035,2060p;2720,2758p' packages/worker-protocol/src/agentRuns/agentRuns.ts",
      "sed -n '455,535{=;p;}' apps/host/src/setup/workerSetup.ts",
      "sed -n '/^## The UI is instant/,/^## /p' docs/decisions/foundations.md",
      "nl -ba apps/desktop/src/renderer/features/project/Card.tsx | sed -n '270,420p;485,550p'",
      "git tag --list 'host-v*' --sort=-version:refname",
      'git merge-tree --trivial-merge 4e890c0 33eda3b origin/claude/awesome-archimedes-vr31en',
      "rg -n 'outside|worktrees' packages/runtime/src/{irreversible,ruleContext,rules}.ts",
      "rg -n 'const (start|placeOn)' packages/runtime/src/session*.ts",
      'rg -n placed apps/host packages/worker*',
      'file ../.evidence/*.png',
      'cmp ../.evidence/5-christmas-dock-cocoa.png apps/desktop/resources/icons/cocoa.png',
      'shasum ../.evidence/4-christmas-dock-fireside.png apps/desktop/resources/icons/fireside.png',
      'git worktree list',
    ])
      assert.strictEqual(reader(command), 'allowed', command)
  })

  it('is still refused where it would write or run what it was handed', () => {
    for (const [command, said] of [
      ["sed -n '1,4p;5w out.txt' f", '`sed` may only print lines'],
      ["sed -n '1p;e date' f", '`sed` may only print lines'],
      ["sed -n '1,4{p;s/a/b/w out}' f", '`sed` may only print lines'],
      ["sed -n '1p;' f; sed 'r /etc/passwd' f", '`sed` may only print lines'],
      ['rg x *', 'The shell would expand'],
      ['rg x {--pre=./run.sh,a}', 'The shell would expand'],
      ['git tag -d v1', '`git tag -d`'],
      ['git worktree add ../x', '`git worktree` can change'],
      // Its modern mode, and `--write-tree`, write the merge's objects into the repository.
      ['git merge-tree main feature', '`git merge-tree` writes'],
      ['git merge-tree --write-tree main feature', '`git merge-tree` writes'],
      ['git merge-tree --write-tree base main feature', '`git merge-tree` writes'],
      // A word that looks like a listing flag, as a flag's value or after `--`, still makes a branch or a tag.
      ['git branch -- --list', '`git branch` with a name makes a branch'],
      ['git branch --sort --list topic', '`git branch` with a name makes a branch'],
      ['git branch --format --contains topic', '`git branch` with a name makes a branch'],
      ['git tag --sort --list v9', '`git tag` with a name makes a tag'],
    ] as const)
      refusedWith(reader(command), said)
  })

  it('reads a commit after a flag that takes one as its value, never as a branch to make', () => {
    for (const command of [
      'git branch --contains HEAD~3',
      'git branch --merged main',
      'git tag --no-contains v1.2',
      'git branch -r --merged',
    ])
      assert.strictEqual(reader(command), 'allowed', command)
    assert.strictEqual(reader('git merge-tree base main feature'), 'allowed')
  })
})

describe('git as a reader runs it', () => {
  it('may take `-C` and a branch listing, and refuses `-c` and a branch or remote named `show`', () => {
    assert.strictEqual(reader('git -C . log'), 'allowed')
    assert.strictEqual(reader('git branch -a'), 'allowed')
    refusedWith(reader('git -c a=b log'), '`git -c` can set git')
    refusedWith(reader('git branch show'), '`git branch` with a name makes a branch')
    refusedWith(reader('git remote show origin'), '`git remote` can change the repository')
  })

  it('lists tags and branches for any reader, with a pattern or a sort, and refuses one that would make or remove one', () => {
    // A review's lead lists them as the coordinator does: `git tag --list 'host-v*'` only reads.
    assert.strictEqual(reader("git tag --list 'host-v*' --sort=-version:refname"), 'allowed')
    assert.strictEqual(reader("git branch --list 'althar/*'"), 'allowed')
    assert.strictEqual(reader("git branch --contains HEAD~3 '--format=%(refname:short)'"), 'allowed')
    refusedWith(reader('git branch topic'), '`git branch` with a name makes a branch')
    refusedWith(reader('git branch -D topic'), '`git branch -D` makes, moves or removes a branch')
    refusedWith(reader('git tag v1'), '`git tag` with a name makes a tag')
    assert.strictEqual(coordinator('git tag'), 'allowed')
    assert.strictEqual(coordinator('git tag -l "v*"'), 'allowed')
    assert.strictEqual(coordinator('git tag --sort=-v:refname'), 'allowed')
    assert.strictEqual(coordinator('git tag --sort -v:refname -l x'), 'allowed')
    assert.strictEqual(coordinator('git tag -n5'), 'allowed')
    refusedWith(coordinator('git tag v1'), '`git tag` with a name makes a tag')
    refusedWith(coordinator('git tag -- v1'), '`git tag` with a name makes a tag')
    refusedWith(coordinator('git tag -d x'), '`git tag -d` makes, removes or verifies a tag')
  })
})

describe('a count the coordinator hands to a program that reads its flags closely', () => {
  it('is let through where the command prints only digits: a `wc`, a `tr`, or a `grep` that keeps its digits', () => {
    assert.strictEqual(coordinator('rg x $(wc -l < f)'), 'allowed')
    assert.strictEqual(coordinator('rg x $(wc -cl < f)'), 'allowed')
    assert.strictEqual(coordinator('rg x $(tr -cd 0-9 < f)'), 'allowed')
    assert.strictEqual(coordinator('rg x $(grep -oE "[0-9]+" < f)'), 'allowed')
    assert.strictEqual(coordinator('rg x $(grep -E "^[0-9]+$" < f)'), 'allowed')
    assert.strictEqual(coordinator('rg x $(grep -x "[0-9][0-9]*" < f)'), 'allowed')
    assert.strictEqual(coordinator('rg x $((1))'), 'allowed')
  })

  it('is let through after a pipeline that only keeps lines, and for a commit count', () => {
    assert.strictEqual(coordinator('rg x $(grep -oE "[0-9]+" < f | sort -n)'), 'allowed')
    assert.strictEqual(coordinator('rg x $(grep -oE "[0-9]+" < f | sort -nru)'), 'allowed')
    assert.strictEqual(coordinator('rg x $(grep -oE "[0-9]+" < f | head -n 3)'), 'allowed')
    assert.strictEqual(coordinator('rg x $(grep -oE "[0-9]+" < f | tail -2)'), 'allowed')
    assert.strictEqual(coordinator('rg x $(cat f | grep -oE "[0-9]+")'), 'allowed')
    assert.strictEqual(coordinator('rg x $(git rev-list --count HEAD)'), 'allowed')
    assert.strictEqual(coordinator('rg x $(git rev-list --count HEAD 2>&1)'), 'allowed')
    assert.strictEqual(coordinator('sed -n $(wc -l < f)p f'), 'allowed')
  })

  it('is refused where what it prints may be more than digits, saying it could be taken for a flag', () => {
    const dash = 'could start with a dash'
    refusedWith(coordinator('rg x $(wc -x < f)'), dash)
    refusedWith(coordinator('rg x $(wc -l f)'), dash)
    refusedWith(coordinator('rg x $(tr -cd a-z < f)'), dash)
    refusedWith(coordinator('rg x $(tr -d 0-9 < f)'), dash)
    refusedWith(coordinator('rg x $(grep -o "[0-9]+" < f)'), dash)
    refusedWith(coordinator('rg x $(grep -x "[0-9]*" < f)'), dash)
    refusedWith(coordinator('rg x $(grep -c "[0-9]" < f)'), dash)
    refusedWith(coordinator('rg x $(grep -oE "[0-9]+" < f | sort -k1)'), dash)
    refusedWith(coordinator('rg x $(grep -oE "[0-9]+" < f | head -x)'), dash)
    refusedWith(coordinator('rg x $(grep -oE "[0-9]+" < f; echo)'), dash)
    refusedWith(coordinator('rg x $(wc -l < f && echo)'), dash)
    refusedWith(coordinator('rg x $(git rev-list --count HEAD | cat)'), dash)
    refusedWith(coordinator('rg x $(echo 1)'), dash)
    refusedWith(coordinator('rg x $(git rev-list --count HEAD $(echo))'), dash)
  })

  it('is refused as `sed`’s script when it is not digits, and where it writes a file', () => {
    refusedWith(coordinator('sed $(wc -l < f) f'), '`sed` may only print lines')
    refusedWith(coordinator('rg x $(wc -l < f > o)'), 'It would write to o')
  })
})

describe('variables and arithmetic in the coordinator’s line', () => {
  it('reads what a loop, a `read` and an assignment set, and what arithmetic works out from them', () => {
    assert.strictEqual(coordinator('for f in a b; do rg x $f; done'), 'allowed')
    assert.strictEqual(coordinator('while read -r a b; do echo $a; done < f'), 'allowed')
    assert.strictEqual(coordinator('IFS=: read x y < f'), 'allowed')
    assert.strictEqual(coordinator('x=1; echo $x'), 'allowed')
    assert.strictEqual(coordinator('x=a y=b; echo $x$y'), 'allowed')
    assert.strictEqual(coordinator('x=1; done'), 'allowed')
    assert.strictEqual(coordinator('n=$(wc -l < f); echo $((n+1))'), 'allowed')
    assert.strictEqual(coordinator('echo $(())'), 'allowed')
  })

  it('refuses a `for` or `read` it cannot read, arithmetic that sets a variable, and a name not known to hold a number', () => {
    refusedWith(coordinator('for 1x in a; do echo; done'), '`for` isn')
    refusedWith(coordinator('read'), '`read` can set a variable')
    refusedWith(coordinator('x=1 > out'), 'It would write to out')
    refusedWith(coordinator('echo $((a=1))'), 'sets a variable')
    refusedWith(coordinator('echo $((1++2))'), 'sets a variable')
    refusedWith(coordinator('echo $((x))'), 'works out what `x` holds')
    refusedWith(coordinator('echo $((1 + $(wc -l < f)))'), 'holds more than numbers')
    refusedWith(coordinator('for f; do rg x $f; done'), 'could start with a dash')
  })

  it('reads arithmetic in a quoted heredoc as the text it is, whether or not the line sets a variable first', () => {
    assert.strictEqual(coordinator("cat <<'EOF'\n$((1+1))\nEOF"), 'allowed')
    assert.strictEqual(coordinator("x=1; cat <<'EOF'\n$((1+1))\nEOF"), 'allowed')
  })

  it('refuses a word spelled as its own stand-in for arithmetic, which the shell would take for a variable', () => {
    const unread = "can't tell what this `$((…))` works out"
    refusedWith(coordinator('rg x ${ALTHAR_ARITH5}'), unread)
    refusedWith(coordinator('ALTHAR_ARITH0=1; echo $ALTHAR_ARITH0'), unread)
    refusedWith(coordinator('x=1; echo $x ALTHAR_ARITH0'), unread)
  })
})

describe('where the coordinator’s tools may read', () => {
  const reads = { allowed: ['/work/meridian/.coordinator'], denied: ['/work/meridian', '/Users/person/Keep'] }
  const reading = (path: string, kind: 'read' | 'search' = 'read', rawInput: Record<string, unknown> = {}) =>
    decideReader(
      { sessionId: 's', toolCallId: 't', title: 'Read', kind, paths: [path], options: [], rawInput: { path, ...rawInput } },
      { cwd: '/work/meridian/.coordinator', trusted: true, reads },
    ).verdict

  it('reads a place in the folder it is given back, and refuses one beside it', () => {
    assert.strictEqual(reading('/work/meridian/.coordinator/a.md'), 'allow')
    assert.strictEqual(reading('/work/meridian/other/a.md'), 'deny')
  })

  it('takes a place spelled in another case for the same place where the computer’s files are caseless', () => {
    const caseless = process.platform === 'darwin' || process.platform === 'win32'
    assert.strictEqual(reading('/Users/person/KEEP/a.md'), caseless ? 'deny' : 'allow')
  })

  it('refuses a search whose pattern climbs out of the folder, and one that is only `..`', () => {
    assert.strictEqual(reading('/work/meridian/.coordinator', 'search', { pattern: '../other/*.md' }), 'deny')
    assert.strictEqual(reading('/work/meridian/.coordinator', 'search', { pattern: '..' }), 'deny')
    assert.strictEqual(reading('/work/meridian/.coordinator', 'search', { glob: '/Users/person/Keep/**' }), 'deny')
    assert.strictEqual(reading('/work/meridian/.coordinator', 'search', { glob: '*.md' }), 'allow')
  })
})

describe('a case pattern and what stands around it', () => {
  it('reads past a pattern of several names, and one on a line of its own', () => {
    assert.deepStrictEqual(parseCommandLine('case x in a|b) rm y;; esac').commands, [['a'], ['rm', 'y'], ['esac']])
    assert.deepStrictEqual(parseCommandLine('case x in a) rm y;; b) rm z;; esac').commands, [['rm', 'y'], ['rm', 'z'], ['esac']])
    assert.deepStrictEqual(parseCommandLine('case x in\na) rm y;;\nb|c) rm z;; esac').commands, [
      ['case', 'x', 'in'],
      ['rm', 'y'],
      ['b'],
      ['rm', 'z'],
      ['esac'],
    ])
    assert.deepStrictEqual(parseCommandLine('case x in a)').commands, [['case', 'x', 'in', 'a)']])
  })

  it('keeps the subshell a pattern opens inside, and reads a script handed to a shell or `eval`', () => {
    assert.deepStrictEqual(parseCommandLine('( case x in a) rm y;; esac )').scopes, [
      { opens: 1, closes: 0 },
      { opens: 0, closes: 1 },
    ])
    assert.deepStrictEqual(parseCommandLine("sh -c 'rm x' > out").commands, [
      ['rm', 'x'],
      ['>', 'out'],
    ])
    assert.deepStrictEqual(parseCommandLine("sh -c 'rm x' 2>&1").commands, [
      ['rm', 'x'],
      ['2>', '&1'],
    ])
    assert.deepStrictEqual(parseCommandLine('bash -c "cd a; rm b"').commands, [
      ['cd', 'a'],
      ['rm', 'b'],
    ])
    assert.deepStrictEqual(parseCommandLine('bash -c').commands, [['bash', '-c']])
    assert.deepStrictEqual(parseCommandLine('eval git stash drop').commands, [
      ['eval', 'git', 'stash', 'drop'],
      ['git', 'stash', 'drop'],
    ])
    assert.strictEqual(parseCommandLine('eval git stash drop').opaque, true)
  })

  it('puts each side of a pipe, and what runs in the background, in a subshell of its own', () => {
    assert.deepStrictEqual(parseCommandLine('echo a | sh -c "cat"').scopes, [
      { opens: 1, closes: 1 },
      { opens: 2, closes: 2, keeps: true },
    ])
    assert.deepStrictEqual(parseCommandLine('echo a & rm b').scopes, [
      { opens: 1, closes: 1 },
      { opens: 0, closes: 0 },
    ])
    assert.deepStrictEqual(parseCommandLine('echo a 2>&1 | cat').commands, [['echo', 'a', '2>', '&1'], ['cat']])
    assert.deepStrictEqual(parseCommandLine('(a; b) | c').commands, [['a'], ['b)'], ['c']])
  })

  it('reads a quote left open and an escaped quote as the shell would', () => {
    assert.deepStrictEqual(parseCommandLine("echo 'a").commands, [['echo', 'a']])
    assert.deepStrictEqual(parseCommandLine('echo "a\\"b"').commands, [['echo', 'a"b']])
    assert.deepStrictEqual(parseCommandLine('echo \\\\').commands, [['echo', '\\']])
    assert.deepStrictEqual(parseCommandLine('a=1 b=2 echo').commands, [['echo']])
  })
})

describe('a pattern of several names, and a line the shell expands', () => {
  it('reads each name of a `case` pattern as a command of its own, as the shell’s `|` splits them', () => {
    assert.deepStrictEqual(parseCommandLine('case x in a|b|c) rm;; esac').commands, [['a'], ['b'], ['rm'], ['esac']])
    assert.deepStrictEqual(parseCommandLine('case x in a ;; esac').commands, [['a'], ['esac']])
    assert.deepStrictEqual(parseCommandLine('case x in a b) rm;; esac').commands, [['a', 'b)', 'rm'], ['esac']])
  })

  it('joins the commands that `||`, `;;`, `;&` and `|&` end, saying them as a `;` or a pipe', () => {
    assert.deepStrictEqual(parseCommandLine('a || b').commands, [['a'], ['b']])
    assert.strictEqual(shortCommand('a ;; b'), 'a; b')
    assert.strictEqual(shortCommand('a ;& b'), 'a; b')
    assert.strictEqual(shortCommand('a |& b'), 'a | b')
  })

  it('marks a word of braces as expanded only where they hold a list or a range', () => {
    assert.deepStrictEqual([...(splitCommandLine('ls {a,b}').expanded[0] ?? [])], [1])
    assert.deepStrictEqual([...(splitCommandLine('ls {1..3}').expanded[0] ?? [])], [1])
    assert.deepStrictEqual([...(splitCommandLine('ls {a.b} {x}').expanded[0] ?? [])], [])
  })
})

describe('a variable set where it may not run', () => {
  it('is read for the commands after it, and a quote left open in the line is no more than text', () => {
    assert.strictEqual(coordinator('if true; then x=1; fi; echo $x'), 'allowed')
    assert.strictEqual(coordinator('for f in a; do x=1; done; echo $x'), 'allowed')
    assert.strictEqual(coordinator("echo 'a $x"), 'allowed')
  })
})

describe('a script handed to cmd or PowerShell', () => {
  it('is read as the commands it runs, in a shell of its own', () => {
    assert.deepStrictEqual(parseCommandLine("powershell -Command 'Remove-Item x'").commands, [['Remove-Item', 'x']])
    assert.deepStrictEqual(parseCommandLine('cmd /c rm x').commands, [['rm', 'x']])
    assert.deepStrictEqual(parseCommandLine('pwsh -NoProfile -Command rm x').commands, [['rm', 'x']])
    assert.deepStrictEqual(parseCommandLine('pwsh Remove-Item x').commands, [['Remove-Item', 'x']])
    assert.deepStrictEqual(parseCommandLine('pwsh -ExecutionPolicy Bypass Remove-Item x').commands, [['Remove-Item', 'x']])
    assert.deepStrictEqual(parseCommandLine('cmd /c rm x').scopes, [{ opens: 1, closes: 1 }])
  })

  it('is left unread, and the line opaque, where it is encoded, empty or taken from its input', () => {
    for (const line of ['pwsh -EncodedCommand abc', 'pwsh -e abc', 'pwsh -c -', 'pwsh -Command'])
      assert.strictEqual(parseCommandLine(line).opaque, true)
  })

  it('is no script where the line names a file, a bare option or a switch cmd takes for itself', () => {
    for (const line of ['pwsh -File x.ps1', 'pwsh -NoLogo', 'cmd /d']) {
      const parsed = parseCommandLine(line)
      assert.strictEqual(parsed.opaque, false)
      assert.strictEqual(parsed.commands.length, 1)
    }
  })
})

describe('the words that only run a command', () => {
  it('are dropped with their own options: `flatpak-spawn`, `timeout`, `sudo`, `env` and `nice`', () => {
    assert.deepStrictEqual(unwrap(['flatpak-spawn', '--env', 'X=1', '--directory', '/x', '--', 'rm', 'a']), ['rm', 'a'])
    assert.deepStrictEqual(unwrap(['flatpak-spawn', '--host', 'rm', 'a']), ['rm', 'a'])
    assert.deepStrictEqual(unwrap(['flatpak-spawn', '--env']), [])
    assert.deepStrictEqual(unwrap(['timeout', '-s', 'KILL', '5', 'rm', 'a']), ['rm', 'a'])
    assert.deepStrictEqual(unwrap(['timeout', '--kill-after', '1', '5', 'rm']), ['rm'])
    assert.deepStrictEqual(unwrap(['timeout', '-v', '5', 'rm']), ['rm'])
    assert.deepStrictEqual(unwrap(['sudo', '-u', 'root', 'rm', 'a']), ['rm', 'a'])
    assert.deepStrictEqual(unwrap(['sudo', '-n', 'rm']), [])
    assert.deepStrictEqual(unwrap(['env', '-i', 'A=1', 'rm']), ['rm'])
    assert.deepStrictEqual(unwrap(['nice', '-n', '5', 'rm']), ['rm'])
  })

  it('are dropped with the parentheses and keywords around it, however they are spread', () => {
    assert.deepStrictEqual(unwrap(['(', '(', 'rm', 'x', ')', ')']), ['rm', 'x'])
    assert.deepStrictEqual(unwrap(['(rm', 'x)']), ['rm', 'x'])
    assert.deepStrictEqual(unwrap(['(rm', 'x', ')', ')']), ['rm', 'x'])
    assert.deepStrictEqual(unwrap(['((rm', 'x))']), ['rm', 'x'])
    assert.deepStrictEqual(unwrap(['if', '!', 'rm']), ['rm'])
    assert.deepStrictEqual(unwrap(['(', 'rm']), ['rm'])
    assert.deepStrictEqual(unwrap(['rm', 'x)']), ['rm', 'x)'])
    assert.deepStrictEqual(unwrap([')']), [')'])
    assert.deepStrictEqual(unwrap([]), [])
    assert.deepStrictEqual(unwrap(['(']), [])
  })
})

describe('a command line as the person reads it at a glance', () => {
  it('drops the `cd` before it, the plumbing after it and the flags that only name a file', () => {
    assert.strictEqual(shortCommand('cd a && cd b && npm test'), 'npm test')
    assert.strictEqual(shortCommand('cd a; ls'), 'ls')
    assert.strictEqual(shortCommand('pushd a && ls'), 'ls')
    assert.strictEqual(shortCommand('FOO=1 timeout 5 vp test | tail -20 2>&1'), 'vp test')
    assert.strictEqual(shortCommand('a | head | grep x'), 'a')
    assert.strictEqual(shortCommand('a > out.log; b'), 'a; b')
    assert.strictEqual(shortCommand('a ; b\nc'), 'a; b; c')
    assert.strictEqual(shortCommand('./node_modules/.bin/vp dev --config=../../a/b.ts'), 'vp dev')
    assert.strictEqual(shortCommand('npx -y vp test --config ../x/y.ts'), 'vp test')
    assert.strictEqual(shortCommand('vp --tsconfig ./a/tsconfig.json'), 'vp')
    assert.strictEqual(shortCommand('vp --tsconfig=./a/t.json'), 'vp')
    assert.strictEqual(shortCommand('vp --config /a/b test'), 'vp test')
  })

  it('drops the runner that fetches a program, whichever it is', () => {
    assert.strictEqual(shortCommand('bunx --bun vp'), 'vp')
    assert.strictEqual(shortCommand('pnpm dlx x'), 'x')
    assert.strictEqual(shortCommand('bun x tool'), 'tool')
    assert.strictEqual(shortCommand('npx'), 'npx')
  })

  it('keeps a flag whose value is not a place, and a line that has nothing else to show', () => {
    assert.strictEqual(shortCommand('vp --config https://x/y'), 'vp --config https://x/y')
    assert.strictEqual(shortCommand('vp --config x test'), 'vp --config x test')
    assert.strictEqual(shortCommand('vp --config'), 'vp --config')
    assert.strictEqual(shortCommand('vp --cwd=. x'), 'vp --cwd=. x')
    assert.strictEqual(shortCommand('cd x'), 'cd x')
    assert.strictEqual(shortCommand('cd a || ls'), 'cd a || ls')
    assert.strictEqual(shortCommand('pushd'), 'pushd')
    assert.strictEqual(shortCommand('a | tail && b'), 'a | tail && b')
    assert.strictEqual(shortCommand('  '), '')
  })

  it('says each part between the operators that join them, quoting a word that needs it', () => {
    assert.strictEqual(shortCommand('echo "a b" && ls || true & x'), "echo 'a b' && ls || true & x")
    assert.strictEqual(shortCommand('a | b | c'), 'a | b | c')
    assert.strictEqual(shortCommand('"" x'), "'' x")
  })

  it('shows a line as written where it holds a heredoc or what the shell works out', () => {
    assert.strictEqual(shortCommand('echo $(pwd)'), 'echo $(pwd)')
    assert.strictEqual(shortCommand('cat <<EOF\nx\nEOF'), 'cat <<EOF\nx\nEOF')
  })
})

describe('a command’s name, said without its arguments', () => {
  it('is its program and its subcommand where the next word reads as one', () => {
    assert.strictEqual(programOf('a b'), 'a b')
    assert.strictEqual(programOf('/usr/bin/git push'), 'git push')
    assert.strictEqual(programOf('FOO=1 sudo -u x /bin/rm y'), 'rm y')
    assert.strictEqual(programOf('vercel deploy --prod'), 'vercel deploy')
    assert.strictEqual(programOf('vercel Deploy'), 'vercel')
    assert.strictEqual(programOf('x aaaaaaaaaaaaaaaaaaaaaaaaaa'), 'x')
    assert.strictEqual(programOf('x a1'), 'x a1')
    assert.strictEqual(programOf('cd a && git log'), 'git log')
    assert.strictEqual(programOf('( rm x )'), 'rm x')
  })

  it('is none where the line only changes folder, redirects or is empty', () => {
    assert.strictEqual(programOf('cd a'), undefined)
    assert.strictEqual(programOf('> f'), undefined)
    assert.strictEqual(programOf(''), undefined)
  })
})

describe('a Windows command read as the POSIX one that does the same', () => {
  it('reads a removal with its recurse and force switches, in PowerShell’s spelling or cmd’s', () => {
    assert.deepStrictEqual(readings(['Remove-Item', '-Recurse', '-Force', 'C:/x']), [
      ['Remove-Item', '-Recurse', '-Force', 'C:/x'],
      ['rm', '-rf', 'C:/x'],
    ])
    assert.deepStrictEqual(readings(['rd', '/s', '/q', 'C:/x'])[1], ['rm', '-rf', 'C:/x'])
    assert.deepStrictEqual(readings(['del', '/f', 'a.txt'])[1], ['rm', '-f', 'a.txt'])
    assert.deepStrictEqual(readings(['Remove-Item', '-Path:a', '-fo'])[1], ['rm', '-f', 'a'])
    assert.deepStrictEqual(readings(['Remove-Item', '-LiteralPath', 'a,b'])[1], ['rm', 'a', 'b'])
    assert.deepStrictEqual(readings(['ri', 'a', '-r'])[1], ['rm', '-r', 'a'])
    assert.deepStrictEqual(readings(['del', 'a,b'])[1], ['rm', 'a', 'b'])
    assert.deepStrictEqual(readings(['Remove-Item', '-Bogus', 'a'])[1], ['rm', 'a'])
    assert.deepStrictEqual(readings(['Remove-Item', '-Path'])[1], ['rm'])
    assert.deepStrictEqual(readings(['Remove-Item', 'a', '>', 'o'])[1], ['rm', 'a'])
  })

  it('reads a move, a rename and a copy by name or by position', () => {
    assert.deepStrictEqual(readings(['move-item', '-Path', 'a', '-Destination', 'b'])[1], ['mv', 'a', 'b'])
    assert.deepStrictEqual(readings(['move', 'a', 'b'])[1], ['mv', 'a', 'b'])
    assert.deepStrictEqual(readings(['Move-Item', 'a'])[1], ['mv', 'a', '.'])
    assert.deepStrictEqual(readings(['rename-item', '-Path', 'a', '-NewName', 'b'])[1], ['mv', 'a', 'b'])
    assert.deepStrictEqual(readings(['ren', 'a', 'b'])[1], ['mv', 'a', 'b'])
    assert.deepStrictEqual(readings(['ren'])[1], ['mv', '.'])
    assert.deepStrictEqual(readings(['copy-item', 'a', 'b'])[1], ['cp', 'a', 'b'])
    assert.deepStrictEqual(readings(['xcopy', 'a', 'b', '/s'])[1], ['cp', 'a', 'b'])
    assert.deepStrictEqual(readings(['Copy-Item', '-Path', 'a', '-Destination', 'b'])[1], ['cp', 'a', 'b'])
  })

  it('reads `robocopy` as `rsync`, deleting where it mirrors or purges and removing sources where it moves', () => {
    assert.deepStrictEqual(readings(['robocopy', 'a', 'b', '/MIR'])[1], ['rsync', '--delete', 'a', 'b'])
    assert.deepStrictEqual(readings(['robocopy', 'a', 'b', '/MOV'])[1], ['rsync', '--remove-source-files', 'a', 'b'])
    assert.deepStrictEqual(readings(['robocopy', 'a', 'b', '/purge', '/move'])[1], ['rsync', '--delete', '--remove-source-files', 'a', 'b'])
    assert.deepStrictEqual(readings(['robocopy'])[1], ['rsync', '.', '.'])
  })

  it('reads a write as `truncate` where it replaces a file and as `touch` where it adds or makes one', () => {
    assert.deepStrictEqual(readings(['set-content', 'f', 'x'])[1], ['truncate', 'f'])
    assert.deepStrictEqual(readings(['out-file', 'f'])[1], ['truncate', 'f'])
    assert.deepStrictEqual(readings(['tee-object', 'f'])[1], ['truncate', 'f'])
    assert.deepStrictEqual(readings(['New-Item', 'f', '-Force'])[1], ['truncate', 'f'])
    assert.deepStrictEqual(readings(['Add-Content', '-Path', 'f'])[1], ['touch', 'f'])
    assert.deepStrictEqual(readings(['Out-File', 'f', '-Append'])[1], ['touch', 'f'])
    assert.deepStrictEqual(readings(['ni', 'f'])[1], ['touch', 'f'])
    assert.deepStrictEqual(readings(['mkdir', 'd'])[1], ['touch', 'd'])
    assert.deepStrictEqual(readings(['md'])[1], ['touch'])
  })

  it('reads a change of folder, a program with `.exe` and a name in another case, and leaves a POSIX command alone', () => {
    assert.deepStrictEqual(readings(['Set-Location', 'a'])[1], ['cd', 'a'])
    assert.deepStrictEqual(readings(['cd', '/d', 'a'])[1], ['cd', 'a'])
    assert.deepStrictEqual(readings(['sl'])[1], ['cd'])
    assert.deepStrictEqual(readings(['GIT.EXE', 'push'])[1], ['git', 'push'])
    assert.deepStrictEqual(readings(['Get-Content', 'a'])[1], ['get-content', 'a'])
    assert.deepStrictEqual(readings(['git', 'push']), [['git', 'push']])
    assert.deepStrictEqual(readings(['cp', 'a', 'b']), [['cp', 'a', 'b']])
  })
})

describe('what a copy or a move takes and where it puts it', () => {
  it('reads the folder given with `-t`, joined, as the next word or with `--target-directory`', () => {
    assert.deepStrictEqual(copied(['cp', '-t', 'd', 'a', 'b']), { sources: ['a', 'b'], target: 'd' })
    assert.deepStrictEqual(copied(['cp', '-td', 'a']), { sources: ['a'], target: 'd' })
    assert.deepStrictEqual(copied(['cp', '--target-directory=d', 'a']), { sources: ['a'], target: 'd' })
    assert.deepStrictEqual(copied(['cp', '--target-directory', 'd', 'a']), { sources: ['a'], target: 'd' })
    assert.deepStrictEqual(copied(['cp', '--target-dir=d', 'a']), { sources: ['a'], target: 'd' })
    assert.deepStrictEqual(copied(['cp', '--tar', 'd', 'a']), { sources: ['a'], target: 'd' })
    assert.deepStrictEqual(copied(['mv', '-ftd', 'a']), { sources: ['a'], target: 'd' })
  })

  it('skips the flags that take a value of their own, and one that is not `-t`', () => {
    assert.deepStrictEqual(copied(['install', '-m', '644', 'a', 'b']), { sources: ['a'], target: 'b' })
    assert.deepStrictEqual(copied(['install', '-m644', 'a', 'b']), { sources: ['a'], target: 'b' })
    assert.deepStrictEqual(copied(['install', '-t', 'd', 'a']), { sources: ['a'], target: 'd' })
    assert.deepStrictEqual(copied(['mv', '-S', 'x', 'a', 'b']), { sources: ['a'], target: 'b' })
    assert.deepStrictEqual(copied(['cp', '-aT', 'a', 'b']), { sources: ['a'], target: 'b' })
    assert.deepStrictEqual(copied(['cp', '--no-clobber', 'a', 'b']), { sources: ['a'], target: 'b' })
    assert.deepStrictEqual(copied(['cp', '--tar=x']), { sources: [], target: 'x' })
    assert.deepStrictEqual(copied(['cp', '--', 'a', 'b']), { sources: ['a'], target: 'b' })
    assert.deepStrictEqual(copied(['cp', 'a', '>', 'o', 'b']), { sources: ['a'], target: 'b' })
    assert.deepStrictEqual(copied(['/bin/mv', 'a', 'b']), { sources: ['a'], target: 'b' })
  })

  it('names no place where it has one operand, no flag that takes a folder, or no words', () => {
    assert.deepStrictEqual(copied(['cp', '-']), { sources: [], target: undefined })
    assert.deepStrictEqual(copied(['cp', 'a']), { sources: [], target: undefined })
    assert.deepStrictEqual(copied(['ls', '-t', 'a']), { sources: [], target: undefined })
    assert.deepStrictEqual(copied([]), { sources: [], target: undefined })
  })
})

describe('the places a command writes', () => {
  it('are its redirect targets, `of=`, the last operand of a copy and the files `sed -i` edits', () => {
    assert.deepStrictEqual(writes(['echo', 'a', '>', 'f']), ['f'])
    assert.deepStrictEqual(writes(['echo', 'a', '>>', 'f', '2>&1']), ['f'])
    assert.deepStrictEqual(writes(['dd', 'if=a', 'of=b']), ['b'])
    assert.deepStrictEqual(writes(['rsync', 'a', 'b']), ['b'])
    assert.deepStrictEqual(writes(['mv', '-t', 'd', 'a']), ['d'])
    assert.deepStrictEqual(writes(['sed', '-i', 's/a/b/', 'f']), ['f'])
    assert.deepStrictEqual(writes(['sed', '--in-place', 'x', 'f']), ['f'])
    assert.deepStrictEqual(writes(['/bin/rm', 'x']), ['x'])
    assert.deepStrictEqual(writes(['tee', 'a', 'b']), ['a', 'b'])
  })

  it('are none for a read, a redirect with no target, a copy with one operand, and cmd’s `/s /q` for `rmdir`', () => {
    assert.deepStrictEqual(writes(['sed', '-n', 'p', 'f']), [])
    assert.deepStrictEqual(writes(['echo', 'a', '<', 'f']), [])
    assert.deepStrictEqual(writes(['echo', '>']), [])
    assert.deepStrictEqual(writes(['cp', 'a']), [])
    assert.deepStrictEqual(writes(['rmdir', '/s', '/q', 'a']), ['a'])
  })

  it('are only redirects where a command is made of them alone', () => {
    assert.strictEqual(onlyRedirects(['>', 'f']), true)
    assert.strictEqual(onlyRedirects(['<', 'f']), true)
    assert.strictEqual(onlyRedirects(['rm']), false)
    assert.strictEqual(onlyRedirects([]), false)
  })
})

describe('a command and what a runner, an interpreter, `xargs` or `eval` runs for it', () => {
  it('reads the program a package runner fetches, past its own options', () => {
    assert.deepStrictEqual(commandsIn(['npx', '-y', 'vercel', 'deploy']), [
      ['npx', '-y', 'vercel', 'deploy'],
      ['vercel', 'deploy'],
    ])
    assert.deepStrictEqual(commandsIn(['pnpm', 'exec', 'prisma', 'migrate'])[1], ['prisma', 'migrate'])
    assert.deepStrictEqual(commandsIn(['pnpm', 'dlx', 'x'])[1], ['x'])
    assert.deepStrictEqual(commandsIn(['yarn', 'exec', 'x'])[1], ['x'])
    assert.deepStrictEqual(commandsIn(['npm', 'exec', '--', 'x'])[1], ['x'])
    assert.deepStrictEqual(commandsIn(['npm', 'exec', '-p', 'a', 'b'])[1], ['b'])
    assert.deepStrictEqual(commandsIn(['bun', 'x', '-c', 'a', 'b'])[1], ['b'])
    assert.deepStrictEqual(commandsIn(['uvx', 'tool'])[1], ['tool'])
  })

  it('is only the command where a runner names nothing to run, or is not one', () => {
    assert.deepStrictEqual(commandsIn(['npx']), [['npx']])
    assert.deepStrictEqual(commandsIn(['pnpm', 'install']), [['pnpm', 'install']])
    assert.deepStrictEqual(commandsIn(['npm', 'run']), [['npm', 'run']])
    assert.deepStrictEqual(commandsIn(['yarn', 'install']), [['yarn', 'install']])
    assert.deepStrictEqual(commandsIn(['bun', 'run']), [['bun', 'run']])
    assert.deepStrictEqual(commandsIn(['bun']), [['bun']])
    assert.deepStrictEqual(commandsIn([]), [])
  })

  it('reads the script an interpreter runs, and what `eval` and `xargs` run', () => {
    assert.deepStrictEqual(commandsIn(['bash', 'ops/run.sh', 'x'])[1], ['ops/run.sh', 'x'])
    assert.deepStrictEqual(commandsIn(['bash', '-x']), [['bash', '-x']])
    assert.deepStrictEqual(commandsIn(['python', '-u', 'a.py'])[1], ['a.py'])
    assert.deepStrictEqual(commandsIn(['/usr/bin/node', 'a.js'])[1], ['a.js'])
    assert.deepStrictEqual(commandsIn(['eval', 'rm', 'x'])[1], ['rm', 'x'])
    assert.deepStrictEqual(commandsIn(['xargs', 'rm'])[1], ['rm'])
  })

  it('reads what `xargs` runs past its options that take a value and `--`', () => {
    assert.deepStrictEqual(xargsRuns(['xargs', '-n', '1', 'rm']), ['rm'])
    assert.deepStrictEqual(xargsRuns(['xargs', '-I', '{}', 'rm', '{}']), ['rm', '{}'])
    assert.deepStrictEqual(xargsRuns(['xargs', '--', 'rm']), ['rm'])
    assert.deepStrictEqual(xargsRuns(['xargs', '-0', 'rm']), ['rm'])
    assert.deepStrictEqual(xargsRuns(['xargs', '-n']), [])
    assert.deepStrictEqual(xargsRuns(['xargs']), [])
    assert.deepStrictEqual(xargsRuns(['/usr/bin/xargs', 'rm']), ['rm'])
    assert.strictEqual(xargsRuns(['rm']), undefined)
    assert.strictEqual(xargsRuns([]), undefined)
  })
})

describe('a plain read of the web', () => {
  it('is `curl` with its config switched off and a URL, with the options that only say how to fetch', () => {
    assert.strictEqual(readsWeb('curl -q https://x.dev'), true)
    assert.strictEqual(readsWeb('curl --disable -sSL https://x.dev'), true)
    assert.strictEqual(readsWeb('curl -q --max-time 5 https://x.dev'), true)
    assert.strictEqual(readsWeb('curl -q -sf -L -I https://x.dev --compressed --get --location'), true)
  })

  it('is `wget` with its config switched off, printing to the output', () => {
    const off = 'wget --no-config --no-netrc --no-hsts'
    assert.strictEqual(readsWeb(`${off} -qO- https://x.dev`), true)
    assert.strictEqual(readsWeb(`${off} --output-document=- https://x.dev`), true)
    assert.strictEqual(readsWeb(`${off} -O- --https-only --quiet https://x.dev`), true)
  })

  it('may be a program the system or a package manager installed, and not one from the folder it runs in', () => {
    assert.strictEqual(readsWeb('/usr/bin/curl -q https://x.dev'), true)
    assert.strictEqual(readsWeb('/opt/homebrew/bin/curl -q https://x.dev'), true)
    assert.strictEqual(readsWeb('/home/u/.cargo/bin/curl -q https://x.dev'), true)
    assert.strictEqual(readsWeb('node_modules/.bin/curl -q https://x.dev'), true)
    assert.strictEqual(readsWeb('./curl -q https://x.dev'), false)
  })

  it('is not one that could write, send, reach a URL with a login, or print nowhere', () => {
    assert.strictEqual(readsWeb('curl https://x.dev'), false)
    assert.strictEqual(readsWeb('curl -q --max-time x https://x.dev'), false)
    assert.strictEqual(readsWeb('curl -q -o f https://x'), false)
    assert.strictEqual(readsWeb('curl -q https://u:p@x.dev'), false)
    assert.strictEqual(readsWeb('curl -q https://[bad'), false)
    assert.strictEqual(readsWeb('curl -q ftp://x'), false)
    assert.strictEqual(readsWeb('curl -q'), false)
    assert.strictEqual(readsWeb('curl -q --max-time 5'), false)
    assert.strictEqual(readsWeb('wget --no-config --no-netrc --no-hsts https://x.dev'), false)
    assert.strictEqual(readsWeb('wget --no-config --no-netrc --no-hsts -O- -x https://x.dev'), false)
    assert.strictEqual(readsWeb('wget -qO- https://x'), false)
    assert.strictEqual(readsWeb('curl -q https://x | cat'), false)
    assert.strictEqual(readsWeb('ls'), false)
  })
})

describe('the body of a quoted heredoc', () => {
  it('is left out where the command reading it takes only text, whichever quoting the shell takes literally', () => {
    assert.strictEqual(withoutQuotedHeredocs('cat <<"EOF"\n`x`\nEOF'), 'cat <<"EOF"\n')
    assert.strictEqual(withoutQuotedHeredocs("cat <<-'EOF'\n\tx\n\tEOF"), "cat <<-'EOF'\n")
    assert.strictEqual(withoutQuotedHeredocs('cat <<\\EOF\nx\nEOF'), 'cat <<\\EOF\n')
    assert.strictEqual(withoutQuotedHeredocs("VAR=1 cat <<'EOF'\nx\nEOF"), "VAR=1 cat <<'EOF'\n")
    assert.strictEqual(withoutQuotedHeredocs("git commit -F - <<'EOF'\nx\nEOF"), "git commit -F - <<'EOF'\n")
    assert.strictEqual(withoutQuotedHeredocs("cat <<'EOF' | grep x\nx\nEOF"), "cat <<'EOF' | grep x\n")
    assert.strictEqual(withoutQuotedHeredocs("gh pr create --body-file - <<'EOF'\nx\nEOF"), "gh pr create --body-file - <<'EOF'\n")
  })

  it('stays where it could be run: an interpreter, an unquoted body, an unclosed one, or a command that is not known to take text', () => {
    for (const text of [
      "sh <<'EOF'\nrm\nEOF",
      'cat <<EOF\n$(rm x)\nEOF',
      "PATH=. cat <<'EOF'\nx\nEOF",
      "git -c a=b commit <<'EOF'\nx\nEOF",
      "alias cat=sh; cat <<'EOF'\nx\nEOF",
      "cat <<'EOF' | sh\nx\nEOF",
      "git push <<'EOF'\nx\nEOF",
    ])
      assert.strictEqual(withoutQuotedHeredocs(text), `${text}\n`)
    assert.strictEqual(withoutQuotedHeredocs("cat <<'EOF'\nx"), "cat <<'EOF'\nx")
  })
})

describe('a command that takes a script', () => {
  it('is an interpreter of another language, or a program that takes text', () => {
    assert.strictEqual(takesScript(['python3', '-']), true)
    assert.strictEqual(takesScript(['node']), true)
    assert.strictEqual(takesScript(['/usr/bin/python3']), true)
    assert.strictEqual(takesScript(['FOO=1', 'node']), true)
    assert.strictEqual(takesScript(['ruby', 'a']), true)
    assert.strictEqual(takesScript(['cat']), true)
    assert.strictEqual(takesScript(['git', 'commit']), true)
    assert.strictEqual(takesScript(['gh', 'api']), true)
  })

  it('is not a shell, one that changes what names run, or a git command that does more than take text', () => {
    assert.strictEqual(takesScript(['bash']), false)
    assert.strictEqual(takesScript(['bash', '-c']), false)
    assert.strictEqual(takesScript(['PATH=.', 'cat']), false)
    assert.strictEqual(takesScript(['alias', 'x']), false)
    assert.strictEqual(takesScript(['git', 'push']), false)
    assert.strictEqual(takesScript(['git']), false)
    assert.strictEqual(takesScript(['eval', 'x']), false)
  })
})
