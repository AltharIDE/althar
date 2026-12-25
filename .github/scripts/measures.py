"""Counts over the tree that may only fall, checked against main's baselines.

Each counted measure in .github/measures.json is something a refactor brings down and nothing should bring back up:
the runtime's import cycles, its json_extract calls, its comparisons of a code host's or an agent's name, its tests
that sleep on the real clock, the places that write a node attempt's, an attention request's, a task's or a run's
state or what an external link last saw, its forks that don't start by name through its registry of background work, its listeners on Live, the
reads in its queries that run on the store's writer, the errors it sends with no code, the places the fake agent reads
Althar's own words to know what to do, the desktop client's methods written by hand, the window's features' imports of
each other, the window's presses that still wait on an answer, the window's decisions by a change's kind written out, the
places the window and the command line decide by an error's words rather than its code, and the packages not yet moved into folders, whose
structure tables are exempt (docs/decisions/foundations.md, "What CI gates" and "How the code is laid out").
Run on a pull request as merged with main, and on a merge-queue group as it will land, this refuses a count above
main's baseline, and a baseline the file raises: a pull request may lower a baseline, never raise it. A count below its
baseline is a warning, which `--update` settles. It reads only the tree and, for the baselines, main's file.

  python3 .github/scripts/measures.py [--base REV] [--update]

--base is main as it is (in the queue, the group's base), whose .github/measures.json holds the baselines; without
it, or where main has no such file yet, the tree's own file does. --update writes the tree's counts into the file,
and fails nothing.
"""

import argparse
import json
import os
import re
import subprocess
import sys
from dataclasses import dataclass

FILE = '.github/measures.json'
RUNTIME = 'packages/runtime/src'
RUNTIME_TESTS = 'packages/runtime/tests'
CLIENT = 'apps/desktop/src/renderer/data/client.ts'
FEATURES = 'apps/desktop/src/renderer/features'
WINDOW = 'apps/desktop/src/renderer'
# The clients that decide by what an error says: the desktop app, its main process too, and the command line.
CLIENTS = ('apps/desktop/src', 'apps/cli/src')

# A value import or re-export of a file beside it: not `import type` or `export type`, which nothing runs.
VALUE_IMPORT = re.compile(r"""(?:^|\n)\s*(?:import|export)\s+(?!type\b)[^'"]*?from\s+['"](\.[^'"]+)['"]""", re.S)
# Any import of a file beside it, types too: `import … from`, `export … from`, `import '…'` and `import('…')`.
ANY_IMPORT = re.compile(r"""(?:^|\n)\s*(?:import|export)\s[^'"]*?from\s*['"](\.[^'"]+)['"]|(?:^|\n)\s*import\s*['"](\.[^'"]+)['"]|\bimport\(\s*['"](\.[^'"]+)['"]\s*\)""")
JSON_EXTRACT = re.compile(r'\bjson_extract\b', re.I)
CODE_HOSTS = ('github', 'gitlab', 'bitbucket')
# The agent registry's ids (packages/provider-adapters/src/registry/registry.ts), and `claude`, the runtime's name for Claude Code.
AGENTS = ('claude-code', 'claude', 'codex', 'opencode', 'copilot', 'copilot-direct', 'junie', 'grok', 'kimi', 'mistral-vibe', 'qwen-code',
          'antigravity')
TEST = re.compile(r'\bit\.(live|effect)(?:\.\w+(?:\([^)]*\))?)?\(')
SLEEPS = re.compile(r'Effect\.sleep\(|\bsleep\(|setTimeout\(')
STATES = {
    'node_attempts': 'runtime-node-attempt-writers',
    'attention_requests': 'runtime-attention-writers',
    'tasks': 'runtime-task-writers',
    'runs': 'runtime-run-writers',
    'external_links': 'runtime-link-snapshot-writers',
    'task_plans': 'runtime-plan-writers',
    'review_drafts': 'runtime-review-draft-writers',
    'issue_drafts': 'runtime-issue-draft-writers',
}
# What a write sets that is the table's state: an external link's is what it last saw, its snapshot and the state kept
# beside it (linkSnapshots.ts).
STATE_KEYS = {'external_links': 'state|snapshot'}
CHANGE = re.compile(r"\bchange\(\s*'(%s)'\s*," % '|'.join(STATES))
UPDATE = re.compile(r'\bUPDATE\s+(%s)\s+SET\b(.*?)(?:\bWHERE\b|`)' % '|'.join(STATES), re.S)
# A row of a table with a lifecycle made by hand, not through `make` (records.ts), which checks it starts where its
# lifecycle does. An external link has no lifecycle: it is made with its snapshot's columns (linkSnapshots.ts).
MADE = re.compile(r'\bINSERT\s+(?:OR\s+\w+\s+)?INTO\s+(%s)\b' % '|'.join(table for table in STATES if table != 'external_links'), re.I)
# A move of a row's state along its lifecycle (records.ts), which always writes it.
MOVE = re.compile(r"\bmove\(\s*[\w.]+\s*,\s*'(%s)'\s*," % '|'.join(STATES))
# The workspace's worker ledger, its own SQLite file (api/workerWorkspace/store.ts), and an UPDATE of one of its tables with a
# state, its attempts' and agent runs', by name or by a table given it as it is written (`${table}`).
LEDGER = 'packages/runtime/src/api/workerWorkspace/'
LEDGER_UPDATE = re.compile(r'\bUPDATE\s+(?:diagnostic|project_attempt|agent_worker_run|\$\{\w+\})\s+SET\b(.*?)(?:\bWHERE\b|`)', re.S)
# A comment, or a string's words, which can hold a bracket or a colon that isn't code.
LITERALS = re.compile(r"""//[^\n]*|/\*.*?\*/|'(?:\\.|[^'\\\n])*'|"(?:\\.|[^"\\\n])*"|`(?:\\.|[^`\\])*`""", re.S)
# A decision by a change's kind written out in the window: its `aggregateType` compared, looked for among others or
# switched on. What a change touches is the contract's one rule (`touches`, `collectionsTouched`), which the window asks.
KIND_DECIDED = re.compile(
    r'\baggregateType\s*[!=]==?|[!=]==?\s*[\w.?]*\baggregateType\b'
    r'|\.(?:has|includes|indexOf)\(\s*[\w.?]*\baggregateType\s*\)'
    r'|\bswitch\s*\(\s*[\w.?]*\baggregateType\s*\)')
# A press `althar/press-at-once` lets wait on its answer, as the line before it says why.
WAITS = re.compile(r'(?:eslint|oxlint)-disable(?:-next-line|-line)?\s+[^\n]*\balthar/press-at-once\b')
# The client's object of calls written by hand, in `connect`.
WRITTEN = re.compile(r'\bconst\s+written\b[^=]*=\s*')
# A property at the start of its line, as the formatter puts each of a long object's.
PROPERTY = re.compile(r'^\s*[A-Za-z_$][\w$]*\s*:', re.M)
# An error the workspace makes for a client itself; and where the runtime says its errors in words, and gives them their codes.
API_ERROR = re.compile(r'\bnew\s+ApiError\(')
EXPECTED = re.compile(r'\bexport\s+const\s+expected\s*=\s*new\s+Set\(\[(.*?)\]\)', re.S)
# A runtime error words.ts says, by its tag: a case of its switches. ApiError, worded already, passes through as it is.
WORDED_CASE = re.compile(r"\bcase\s+'([A-Z]\w*)'\s*:")
# A tag errorCodes.ts gives a code: a case of what it makes of an error, or one of its lists of tags, comments apart.
CODED_LIST = re.compile(r'\bconst\s+(?:BARE|CARRIED)\s*=\s*\[(.*?)\]', re.S)
# The parts of the desktop app and the host that are the workspace's, and send its errors: the desktop's runtime process.
HOME_SIDE = ('apps/desktop/src/runtime', 'apps/host/src')
# Each file and folder counted by name is named from the root, so the reorganization's mover rewrites it as it moves
# (scripts/structure/move.ts).
WORDS_FILE = 'packages/runtime/src/store/words/words.ts'
CODES_FILE = 'packages/runtime/src/kit/errors/errorCodes.ts'
# A decision made by an error's reason, why or message, rather than its code (the contract's `refusalOf`): one of them
# compared with words, a constant or another value, searched or looked for among others, or a switch on it; or what a
# client says of an error, searched. Not a test of its type, or of it being empty.
ERRORISH = r'(?:failure|error|failed|refused|err|e|cause|read\??\.error|result\.failure|failed\.value|\w+\.error)'
SAID = r'\??\.(?:reason|why|message)'
WORD = r'''(?:'[^'\n]+'|"[^"\n]+"|`[^`\n]+`|\b(?!(?:undefined|null|true|false)\b)[A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)*)'''
DECIDES = re.compile(
    rf'(?<!typeof )\b{ERRORISH}{SAID}\s*[!=]==?\s*{WORD}'
    rf'|{WORD}\s*[!=]==?\s*{ERRORISH}{SAID}\b'
    rf'|\b{ERRORISH}{SAID}\??\.(?:includes|startsWith|endsWith|match|test)\('
    rf'|\.(?:includes|has|indexOf|test)\(\s*(?:String\(\s*)?{ERRORISH}{SAID}\b'
    r'|\.has\([^)\n]*\.reason\b'
    rf'|\bswitch\s*\(\s*{ERRORISH}\??\.(?:reason|why)\s*\)'
    r'|\b(?:messageOf|errorWords)\([^()\n]*\)\??\.(?:includes|startsWith|endsWith|match)\('
    r'|\.test\(\s*(?:messageOf|errorWords)\(')
# A reason or why taken out of an error, and decided by: where a file destructures one, its comparisons with words.
DESTRUCTURED = re.compile(rf'\{{[^}}\n]*\b(reason|why)\b[^}}\n]*\}}\s*=\s*{ERRORISH}\b')


def decisions(source):
    """The places a client decides by an error's words in a file: its own, and those of a reason or why it took out."""
    found = len(DECIDES.findall(source))
    for name in set(DESTRUCTURED.findall(source)):
        found += len(re.findall(rf'(?<![.\w]){name}\s*[!=]==?\s*{WORD}|{WORD}\s*[!=]==?\s*(?<![.\w]){name}\b', source))
    return found


# A fork of the runtime's own, called or passed to pipe; those in the registry that starts background work by name don't count.
FORK = re.compile(r'\bEffect\.(?:fork(?:Scoped|In|Child|Detach)|runFork(?:With)?)\b')
REGISTRY = 'packages/runtime/src/kit/background/background.ts'
# A listener on what happens now, in the runtime: Live's own file apart, which makes it.
LISTENS = re.compile(r'\b[lL]ive\)?\.(?:listen|subscribe|events)\b')
LIVE = 'packages/runtime/src/store/instance/live.ts'
# A read of the queries' that runs on the store's writer: `run(…)`, not given `onReaders(…)` at once (queries/kit.ts).
WRITER_READ = re.compile(r'(?<![\w.$])run\((?!\s*onReaders\()')
QUERIES = 'packages/runtime/src/read/queries/'
# The fake agent, in the adapters' package: Althar's words an agent reads are the runtime's and the adapters' but for it.
ADAPTERS = 'packages/provider-adapters/src'
FAKE = 'packages/provider-adapters/src/testing'
# A package's structure table: structure.js at its root, or the layers.js that says it (lint/tables.js), and its switch.
TABLES = ('structure.js', 'layers.js')
EXEMPT = re.compile(r'^\s*exempt:\s*true\b', re.M)
# A regex literal, after what can't end a value (so not a division), or a string a text is searched for.
REGEX = re.compile(r"""(?:^|[=(,:?!&|{}\[;]|\breturn)\s*/(?![/*])((?:\\.|\[(?:\\.|[^\]\\\n])*\]|[^/\\\n\[])+)/[dgimsuy]*""", re.M)
SEARCHED = re.compile(r"""\.(?:includes|startsWith|endsWith|indexOf|lastIndexOf)\(\s*(?:'((?:\\.|[^'\\\n])*)'|"((?:\\.|[^"\\\n])*)")""")
# Two words or more in a row, of what a literal says between its regex's syntax.
WORDS = re.compile(r"[A-Za-z']+(?: [A-Za-z']+)+")


def compared(names):
    """A string literal of one of `names` beside ===, !==, == or !=, on either side, or as a case."""
    quoted = '|'.join(re.escape(name) for name in names)
    return re.compile(rf"[!=]==?\s*'(?:{quoted})'|'(?:{quoted})'\s*[!=]==?|\bcase\s+'(?:{quoted})'\s*:")


class Tree:
    """The checked-out tree."""

    def __init__(self, root='.'):
        self.root = root

    def sources(self, folder, tests=False):
        """The TypeScript files under `folder`, from it, with what each holds; tests and stories apart unless asked."""
        found = {}
        top = os.path.join(self.root, folder)
        for directory, _, names in os.walk(top):
            for name in names:
                if not name.endswith(('.ts', '.tsx')) or (not tests and ('.test.' in name or '.stories.' in name)):
                    continue
                path = os.path.join(directory, name)
                with open(path, encoding='utf-8') as handle:
                    found[os.path.relpath(path, top).replace(os.sep, '/')] = handle.read()
        return found

    def read(self, path):
        """What one file holds; nothing where there is none."""
        try:
            with open(os.path.join(self.root, path), encoding='utf-8') as handle:
                return handle.read()
        except FileNotFoundError:
            return ''


def cycles(sources):
    """The sizes of the import graph's strongly connected components of more than one file, largest first."""
    modules = {re.sub(r'\.tsx?$', '', path): path for path in sources}
    edges = {key: set() for key in modules}
    for key, path in modules.items():
        for match in VALUE_IMPORT.finditer(sources[path]):
            target = os.path.normpath(os.path.join(os.path.dirname(key), re.sub(r'\.(?:tsx?|m?js)$', '', match.group(1)))).replace(os.sep, '/')
            if target in modules:
                edges[key].add(target)
            elif f'{target}/index' in modules:
                edges[key].add(f'{target}/index')
    # Tarjan's, without recursion: a long chain of imports would pass Python's limit.
    index, low, stack, on, sizes, counter = {}, {}, [], set(), [], [0]
    for start in sorted(modules):
        if start in index:
            continue
        work = [(start, iter(sorted(edges[start])))]
        index[start] = low[start] = counter[0]
        counter[0] += 1
        stack.append(start)
        on.add(start)
        while work:
            node, rest = work[-1]
            step = next(rest, None)
            if step is not None:
                if step not in index:
                    index[step] = low[step] = counter[0]
                    counter[0] += 1
                    stack.append(step)
                    on.add(step)
                    work.append((step, iter(sorted(edges[step]))))
                elif step in on:
                    low[node] = min(low[node], index[step])
                continue
            work.pop()
            if work:
                low[work[-1][0]] = min(low[work[-1][0]], low[node])
            if low[node] == index[node]:
                size = 0
                while True:
                    member = stack.pop()
                    on.discard(member)
                    size += 1
                    if member == node:
                        break
                if size > 1:
                    sizes.append(size)
    return sorted(sizes, reverse=True)


def across_features(sources):
    """Imports in one of the window's features of a module in another: each feature is the first folder of its path."""
    found = 0
    for path, source in sources.items():
        feature = path.split('/')[0]
        for match in ANY_IMPORT.finditer(source):
            target = os.path.normpath(os.path.join(os.path.dirname(path), next(group for group in match.groups() if group))).replace(os.sep, '/')
            # Out of the features' folder and back in is an import of a feature too.
            target = target.removeprefix('../features/')
            if not target.startswith('../') and target.split('/')[0] != feature:
                found += 1
    return found


def live_tests(sources):
    """The runtime's tests on the real clock and on the test's, and of the former those that sleep."""
    live = effect = sleeping = 0
    for source in sources.values():
        starts = list(TEST.finditer(source))
        for at, match in enumerate(starts):
            body = source[match.start():starts[at + 1].start() if at + 1 < len(starts) else len(source)]
            if match.group(1) == 'effect':
                effect += 1
                continue
            live += 1
            if SLEEPS.search(body):
                sleeping += 1
    return live, effect, sleeping


def keys(source, start):
    """What the object literal at the first `{` from `start` says at its own level: not inside a value's brackets."""
    opened = source.find('{', start)
    if opened < 0:
        return ''
    depth, said = 0, []
    for at in range(opened, len(source)):
        character = source[at]
        if character in '{[(':
            depth += 1
        elif character in '}])':
            depth -= 1
        if depth == 0:
            break
        if depth == 1 and character not in '{[(':
            said.append(character)
    return ''.join(said) + '}'


def arguments(source, start):
    """What the call whose `(` is at `start` is given: all of it, to its closing parenthesis."""
    depth = 0
    for at in range(start, len(source)):
        depth += {'(': 1, ')': -1}.get(source[at], 0)
        if depth == 0:
            return source[start + 1:at]
    return source[start + 1:]


def uncoded(sources, workspace=()):
    """The ApiErrors the workspace makes with no code, and the runtime's errors it says in words that it gives none."""
    made = 0
    for source in [*sources.values(), *workspace]:
        # Strings and comments apart: `code` in words isn't a code given.
        bare = LITERALS.sub(lambda literal: "''" if literal.group(0)[0] in '\'"`' else '', source)
        made += sum(not re.search(r'\bcode\b', arguments(bare, match.end() - 1)) for match in API_ERROR.finditer(bare))
    words = sources.get(within(WORDS_FILE), '')
    expected = EXPECTED.search(words)
    # Each error words.ts says: the person's to put right (its `expected`), and every other it has words for.
    reasons = (set(re.findall(r"'(\w+)'", expected.group(1))) if expected else set()) | set(WORDED_CASE.findall(words))
    reasons.discard('ApiError')
    codes = re.sub(r'//[^\n]*|/\*.*?\*/', '', sources.get(within(CODES_FILE), ''), flags=re.S)
    coded = set(WORDED_CASE.findall(codes)) | {tag for listed in CODED_LIST.findall(codes) for tag in re.findall(r"'([A-Z]\w*)'", listed)}
    return made, len(reasons - coded)


def within(path, folder=RUNTIME):
    """A path from the root as a path from `folder`, as Tree.sources names the files it reads."""
    return path[len(folder) + 1:] if path.startswith(f'{folder}/') else path


def exempt(tree):
    """The packages with src/ whose structure table is missing or exempt: those not moved into folders yet."""
    found = []
    for parent in ('packages', 'apps', None):
        names = ['brand'] if parent is None else sorted(os.listdir(os.path.join(tree.root, parent))) if os.path.isdir(os.path.join(tree.root, parent)) else []
        for name in names:
            folder = name if parent is None else f'{parent}/{name}'
            if not os.path.isfile(os.path.join(tree.root, folder, 'package.json')) or not os.path.isdir(os.path.join(tree.root, folder, 'src')):
                continue
            table = next((text for text in (tree.read(f'{folder}/{file}') for file in TABLES) if text != ''), '')
            if table == '' or EXEMPT.search(table):
                found.append(folder)
    return found


def state_writers(sources):
    """Per table, the places that write its state: through `change('<table>', id, {…})`, an UPDATE's SET or a `move`."""
    counts = dict.fromkeys(STATES.values(), 0)
    for source in sources.values():
        for match in MOVE.finditer(source):
            counts[STATES[match.group(1)]] += 1
        for match in CHANGE.finditer(source):
            if re.search(r'(?<![\w.])(?:%s)\s*[:,}]' % STATE_KEYS.get(match.group(1), 'state'), keys(source, match.end())):
                counts[STATES[match.group(1)]] += 1
        for match in UPDATE.finditer(source):
            if re.search(r'\b(?:%s)\s*=' % STATE_KEYS.get(match.group(1), 'state|status'), match.group(2)):
                counts[STATES[match.group(1)]] += 1
    return counts


def ledger_writers(sources):
    """The places in the worker ledger that write a row's state: an UPDATE of its attempts or runs that sets it."""
    return sum(1 for path, source in sources.items() if path.startswith(within(LEDGER))
               for match in LEDGER_UPDATE.finditer(source) if re.search(r'\bstate\s*=', match.group(1)))


def written(source):
    """The desktop client's methods written by hand: the properties of its object `written`, one a line."""
    code = LITERALS.sub(lambda literal: "''" if literal.group(0)[0] in '\'"`' else '', source)
    match = WRITTEN.search(code)
    return len(PROPERTY.findall(keys(code, match.end()))) if match else 0


def reads(fake, says):
    """The fake's regexes and searched strings that hold two words in a row Althar's own sources say."""
    said = '\0'.join(says).replace('\u2019', "'")
    found = 0
    for source in fake.values():
        for match in [*REGEX.finditer(source), *SEARCHED.finditer(source)]:
            literal = re.sub(r'\\[dDsSwWbBnrt]', '\0', next(group for group in match.groups() if group is not None))
            phrases = [phrase.strip() for part in re.split(r"[^A-Za-z' ]+", literal) for phrase in WORDS.findall(part)]
            found += any(phrase in said for phrase in phrases)
    return found


def count(tree):
    """Each counted measure's count over the tree, and what more it says, by name."""
    runtime = tree.sources(RUNTIME)
    sizes = cycles(runtime)
    live, effect, sleeping = live_tests(tree.sources(RUNTIME_TESTS, tests=True))
    hosts, agents = compared(CODE_HOSTS), compared(AGENTS)
    made, worded = uncoded(runtime, [source for folder in HOME_SIDE for source in tree.sources(folder).values()])
    found = {
        'runtime-cycle-files': (sum(sizes), {'sizes': sizes}),
        'runtime-largest-cycle': (sizes[0] if sizes else 0, {}),
        'runtime-json-extract': (sum(len(JSON_EXTRACT.findall(source)) for source in runtime.values()), {}),
        'runtime-code-host-names': (sum(len(hosts.findall(source)) for source in runtime.values()), {}),
        'runtime-agent-ids': (sum(len(agents.findall(source)) for source in runtime.values()), {}),
        'runtime-live-sleeps': (sleeping, {'it.live': live, 'it.effect': effect}),
        'runtime-unnamed-forks': (sum(len(FORK.findall(source)) for path, source in runtime.items() if path != within(REGISTRY)), {}),
        'runtime-live-listeners': (sum(len(LISTENS.findall(source)) for path, source in runtime.items() if path != within(LIVE)), {}),
        'runtime-writer-reads': (sum(len(WRITER_READ.findall(source)) for path, source in runtime.items()
                                     if path.startswith(within(QUERIES))), {}),
        'runtime-uncoded-errors': (made + worded, {'made': made, 'worded': worded}),
        'fake-agent-reads': (reads(tree.sources(FAKE), [*runtime.values(), *(source for path, source in tree.sources(ADAPTERS).items()
                                                                              if not path.startswith('testing/'))]), {}),
    }
    found.update({name: (value, {}) for name, value in state_writers(runtime).items()})
    found['runtime-worker-ledger-writers'] = (ledger_writers(runtime), {})
    found['runtime-rows-made-by-hand'] = (sum(len(MADE.findall(source)) for source in runtime.values()), {})
    found['desktop-client-methods'] = (written(tree.read(CLIENT)), {})
    found['desktop-cross-feature-imports'] = (across_features(tree.sources(FEATURES)), {})
    found['desktop-presses-that-wait'] = (sum(len(WAITS.findall(source)) for source in tree.sources(WINDOW).values()), {})
    found['desktop-kinds-decided-by-hand'] = (sum(len(KIND_DECIDED.findall(source)) for source in tree.sources(WINDOW).values()), {})
    found['client-decisions-by-words'] = (sum(decisions(source) for folder in CLIENTS for source in tree.sources(folder).values()), {})
    unmoved = exempt(tree)
    found['structure-exempt-packages'] = (len(unmoved), {'packages': unmoved} if unmoved else {})
    return found


@dataclass(frozen=True)
class Problem:
    measure: str
    message: str


def baselines(measures):
    """The baselines a measures file holds, by name."""
    return {name: entry['baseline'] for name, entry in (measures or {}).get('counted', {}).items() if isinstance(entry.get('baseline'), int)}


def check(counts, head, base):
    """What refuses this tree, and what only warns: a count or a baseline above main's, or a count above its own baseline."""
    problems, warnings = [], []
    own, mains = baselines(head), baselines(base)
    for name, (value, _) in counts.items():
        if name not in own:
            problems.append(Problem(name, f'{name} has no baseline in {FILE}: run `python3 .github/scripts/measures.py --update` and commit it.'))
            continue
        what = head['counted'][name].get('what', name)
        if name in mains and value > mains[name]:
            problems.append(Problem(name, f'{name} is {value} here, above main\'s {mains[name]}: it may only fall. {what}'))
        elif name in mains and own[name] > mains[name]:
            problems.append(Problem(name, f'{name}\'s baseline is raised here from main\'s {mains[name]} to {own[name]}: a baseline may only fall. Put back {mains[name]}.'))
        elif value > own[name]:
            problems.append(Problem(name, f'{name} is {value} here, above its baseline of {own[name]}: it may only fall. {what}'))
        elif value < own[name]:
            warnings.append(Problem(name, f'{name} is {value} here, below its baseline of {own[name]}: lower the baseline with `python3 .github/scripts/measures.py --update`, so it stays down.'))
    return problems, warnings


def at(rev):
    """The measures file at a git revision; None where it has none."""
    subprocess.run(['git', 'rev-parse', '--verify', '--quiet', f'{rev}^{{commit}}'], capture_output=True, check=True)
    shown = subprocess.run(['git', 'show', f'{rev}:{FILE}'], capture_output=True, text=True)
    return json.loads(shown.stdout) if shown.returncode == 0 else None


def update(measures, counts):
    """The file with the tree's counts as its baselines, keeping what each says it is."""
    for name, (value, detail) in counts.items():
        entry = measures.setdefault('counted', {}).setdefault(name, {'what': name})
        entry['baseline'] = value
        if detail:
            entry['detail'] = detail
        else:
            entry.pop('detail', None)
    return measures


def summary(counts, head, base):
    """The run's summary: each measure, its count and the baselines."""
    own, mains = baselines(head), baselines(base)
    rows = [f'| {name} | {value} | {own.get(name, "none")} | {mains.get(name, "none")} |' for name, (value, _) in counts.items()]
    return '\n'.join(['### Measures that only fall', '', '| Measure | Here | Its baseline | Main\'s |', '| --- | ---: | ---: | ---: |', *rows, ''])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--base')
    parser.add_argument('--update', action='store_true')
    args = parser.parse_args()
    with open(FILE, encoding='utf-8') as handle:
        head = json.load(handle)
    counts = count(Tree())
    if args.update:
        with open(FILE, 'w', encoding='utf-8') as handle:
            json.dump(update(head, counts), handle, indent=2, ensure_ascii=False)
            handle.write('\n')
        for name, (value, _) in counts.items():
            print(f'{name}: {value}')
        return 0
    base = at(args.base) if args.base else None
    problems, warnings = check(counts, head, base)
    if os.environ.get('GITHUB_STEP_SUMMARY'):
        with open(os.environ['GITHUB_STEP_SUMMARY'], 'a', encoding='utf-8') as handle:
            handle.write(summary(counts, head, base))
    for name, (value, _) in counts.items():
        print(f'{name}: {value}')
    for warning in warnings:
        print(f'::warning file={FILE},title={warning.measure}::{warning.message}')
    for problem in problems:
        print(f'::error file={FILE},title={problem.measure}::{problem.message}')
    return 1 if problems else 0


if __name__ == '__main__':
    sys.exit(main())
