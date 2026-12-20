import contextlib
import importlib.util
import io
import os
import runpy
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import Mock, patch

SCRIPT = os.path.abspath('.github/scripts/numbers.py')
spec = importlib.util.spec_from_file_location('numbers', SCRIPT)
numbers = importlib.util.module_from_spec(spec)
spec.loader.exec_module(numbers)

FOLDERS = []


def tearDownModule():
    for folder in FOLDERS:
        shutil.rmtree(folder, ignore_errors=True)


MAIN_MIGRATIONS = ['0001_initial', '0002_threads', '0003_tags']
MAIN_ROWS = '| 001 | First | [x](x.md) |\n| 002 | Second | [y](y.md) |\n| [003](proposed/003-pools.md) | Pools | Proposed |\n'
# 0001 in parts, as the store's is, with a helper later migrations import too.
COLUMNS = "export const at = (name: string) => `${name} TEXT NOT NULL`\n"
INITIAL = "import { at } from './0001_initial/columns'\n\nexport const statements = [`CREATE TABLE devices (${at('created_at')}) STRICT`]\n"
LOADER = "export const migrations = import.meta.glob('./[0-9][0-9][0-9][0-9]_*.ts', { eager: true })\n"


def migration(key):
    return f"export const statements = ['CREATE TABLE {key[5:]} (id TEXT) STRICT']\n"


def sql(key):
    """The SQL `bun run sql` would make of `migration(key)`."""
    return f'-- {key}: generated from src/migrations by scripts/sql.ts.\n\n-- statement 1\nCREATE TABLE {key[5:]} (id TEXT) STRICT;\n'


class Tree:
    """A repository with three migrations, each with its SQL, and ADR-001 to 003, 003 still proposed: main, until a test adds to it."""

    def __init__(self):
        self.root = tempfile.mkdtemp()
        FOLDERS.append(self.root)
        self.files = {'index.ts': LOADER, '0001_initial.ts': INITIAL, '0001_initial/columns.ts': COLUMNS}
        self.files.update({f'{key}.ts': migration(key) for key in MAIN_MIGRATIONS[1:]})
        self.main = {path: numbers.blob_id(text.encode()) for path, text in self.files.items()}
        # The SQL folder's files, as `bun run sql` keeps them, with the migrations; None, no folder at all.
        self.sql = {f'{key}.sql': sql(key) for key in MAIN_MIGRATIONS}
        self.main_sql = {name: numbers.blob_id(text.encode()) for name, text in self.sql.items()}
        self.rows = MAIN_ROWS
        self.proposals = ['003-pools.md']

    @property
    def keys(self):
        return [path[:-3] for path in self.files if numbers.MIGRATION.match(path)]

    @keys.setter
    def keys(self, keys):
        # Main's migrations under other numbers, or none: the loader and 0001's parts stay.
        self.files = {path: text for path, text in self.files.items() if not numbers.MIGRATION.match(path)}
        self.files.update({f'{key}.ts': INITIAL if key.endswith('_initial') else migration(key) for key in keys})
        # And their SQL, as `bun run sql` would write it again.
        self.sql = {f'{key}.sql': sql(key) for key in keys}

    def add_migration(self, key, text=None):
        self.files[f'{key}.ts'] = migration(key) if text is None else text
        self.sql[f'{key}.sql'] = sql(key)
        return self

    def write(self):
        for top, files in ((numbers.MIGRATIONS, self.files), (numbers.SQL, self.sql)):
            folder = os.path.join(self.root, top)
            for path, text in (files or {}).items():
                os.makedirs(os.path.dirname(os.path.join(folder, path)), exist_ok=True)
                with open(os.path.join(folder, path), 'w') as file:
                    file.write(text)
        if self.sql is not None:
            os.makedirs(os.path.join(self.root, numbers.SQL), exist_ok=True)
        proposed = os.path.join(self.root, numbers.PROPOSED)
        os.makedirs(proposed)
        for name in self.proposals:
            open(os.path.join(proposed, name), 'w').close()
        with open(os.path.join(self.root, numbers.DECISIONS), 'w') as readme:
            readme.write('| ADR | What | Where |\n|---|---|---|\n' + self.rows)
        return numbers.WorkingTree(self.root)

    def check(self):
        return numbers.check(self.write(), self.main, ['003-pools.md'], self.main_sql)


class Migrations(unittest.TestCase):
    def messages(self, tree):
        return [problem.message for problem in tree.check()]

    def test_main_as_it_is_passes(self):
        self.assertEqual(Tree().check(), [])

    def test_the_next_number_passes(self):
        self.assertEqual(Tree().add_migration('0004_labels').check(), [])

    def test_a_number_main_has_is_refused_naming_the_one_to_renumber(self):
        problems = Tree().add_migration('0003_labels').check()
        self.assertEqual(problems, [numbers.Problem(
            f'{numbers.MIGRATIONS}/0003_labels.ts',
            'Migration 0003 is taken: main already has 0003_tags. Renumber 0003_labels to 0004: '
            'rename the file, and its folder if it has one.',
        )])

    def test_two_pull_requests_with_one_number_are_refused_together(self):
        # In the merge queue: neither is on main yet, and each passed alone.
        messages = self.messages(Tree().add_migration('0004_labels').add_migration('0004_colours'))
        self.assertEqual(messages, [
            'Migration 0004 is claimed by 0004_colours and 0004_labels, none of them on main yet: two pull requests took the '
            'same number. Only one keeps it; the one queued later renumbers to 0005: rename the file, and its folder if it '
            'has one.',
        ])

    def test_a_migration_main_has_cannot_move_to_another_number(self):
        # Main's 0002 and 0003 swapped: a store at 0003 would run neither, one at 0002 would skip tags and run threads again.
        tree = Tree()
        tree.keys = ['0001_initial', '0002_tags', '0003_threads']
        problems = tree.check()
        self.assertEqual(len(problems), 2)
        self.assertEqual(problems[0].file, f'{numbers.MIGRATIONS}/0003_threads.ts')
        self.assertIn("0002_threads is main's migration 0002, renumbered here to 0003.", problems[0].message)
        self.assertIn("0003_tags is main's migration 0003, renumbered here to 0002.", problems[1].message)

    def test_a_migration_main_has_cannot_go(self):
        # Dropping the last one would free its number for a migration stores at it never run.
        tree = Tree()
        tree.keys = ['0001_initial', '0002_threads']
        messages = [problem.message for problem in tree.check()]
        self.assertEqual(len(messages), 1)
        self.assertIn("0003_tags is main's migration 0003, gone here.", messages[0])

    def test_every_migration_main_has_cannot_go(self):
        tree = Tree()
        tree.keys = []
        messages = [problem.message for problem in tree.check()]
        self.assertEqual([message.split(',')[0] for message in messages], [
            "0001_initial is main's migration 0001", "0002_threads is main's migration 0002", "0003_tags is main's migration 0003",
        ])
        self.assertTrue(all('gone here.' in message for message in messages))

    def test_a_number_below_0001_is_refused(self):
        tree = Tree()
        tree.keys = ['0000_labels', *MAIN_MIGRATIONS]
        messages = [problem.message for problem in tree.check()]
        self.assertEqual(messages, [
            '0000_labels is numbered below 0001: a store that has run 0001 or later would never run it. Number it 0004.',
        ])

    def test_a_gap_is_refused(self):
        # A store that ran 0005 would never run a 0004 that landed after it.
        messages = self.messages(Tree().add_migration('0005_labels'))
        self.assertEqual(len(messages), 1)
        self.assertIn('skip 0004', messages[0])

    def test_a_migration_main_has_cannot_change(self):
        # A store that ran 0002 never runs it again: only a new store would have the column.
        tree = Tree()
        tree.files['0002_threads.ts'] = migration('0002_threads').replace('(id TEXT)', '(id TEXT, title TEXT)')
        self.assertEqual(tree.check(), [numbers.Problem(
            f'{numbers.MIGRATIONS}/0002_threads.ts',
            "0002_threads.ts is main's, changed here. A store runs a migration once, so one that ran main's keeps what it made, "
            'and only a new store would have this. Put it back as main has it, and make the change in a new migration, 0004.',
        )])

    def test_what_a_migration_main_has_imports_cannot_change_or_go(self):
        tree = Tree()
        tree.files['0001_initial/columns.ts'] = COLUMNS.replace('NOT NULL', 'NOT NULL DEFAULT ""')
        # A file main hasn't is a new migration's to use.
        tree.files['0001_initial/more.ts'] = COLUMNS
        messages = self.messages(tree)
        self.assertEqual(len(messages), 1)
        self.assertIn("0001_initial/columns.ts is main's, changed here.", messages[0])

        tree = Tree()
        del tree.files['0001_initial/columns.ts']
        messages = self.messages(tree)
        self.assertEqual(len(messages), 1)
        self.assertIn("0001_initial/columns.ts is part of main's migrations, gone here.", messages[0])

    def test_the_loader_may_change(self):
        tree = Tree()
        tree.files['index.ts'] = LOADER + '// Sorted by number.\n'
        self.assertEqual(tree.check(), [])

    def test_what_sat_beside_main_s_migrations_may_go(self):
        # Main still lists its migrations and their checksums; this change finds them by name instead.
        tree = Tree()
        tree.main['checksums.ts'] = numbers.blob_id(b"export const checksums = { '0001_initial': 'abc' }\n")
        self.assertEqual(tree.check(), [])

    def test_a_migration_imports_only_from_the_migrations(self):
        # What it imports could change under it, unseen: types alone, and the SQL's own `from`, are no import.
        text = (
            "import { at } from './0001_initial/columns'\n"
            "import type { Word } from '@althar/domain'\n"
            "import { WORDS } from '@althar/domain'\n"
            "export { more } from '../maintenance'\n"
            "export const statements = [`ALTER TABLE devices ADD COLUMN ${at('seen_at')}`, 'SELECT 1 from x']\n"
        )
        messages = self.messages(Tree().add_migration('0004_labels', text))
        self.assertEqual([message.split(',')[0] for message in messages], [
            '0004_labels.ts imports @althar/domain', '0004_labels.ts imports ../maintenance',
        ])

    def test_a_file_named_otherwise_is_refused(self):
        tree = Tree()
        root = tree.write().root
        open(os.path.join(root, numbers.MIGRATIONS, '96_labels.ts'), 'w').close()
        problems = numbers.check(numbers.WorkingTree(root))
        self.assertEqual(len(problems), 1)
        self.assertIn('96_labels.ts is not named as a migration', problems[0].message)

    def test_what_sits_beside_main_s_migrations_may_stay(self):
        tree = Tree()
        tree.files['checksums.ts'] = "export const checksums = { '0001_initial': 'abc' }\n"
        tree.main['checksums.ts'] = numbers.blob_id(tree.files['checksums.ts'].encode())
        self.assertEqual(tree.check(), [])

    def test_checksums_come_back_is_refused(self):
        # The hand-kept list of checksums is gone: this check compares the migrations with main's instead.
        tree = Tree()
        tree.files['checksums.ts'] = "export const checksums = { '0001_initial': 'abc' }\n"
        messages = self.messages(tree)
        self.assertEqual(len(messages), 1)
        self.assertIn('checksums.ts is not named as a migration', messages[0])


class Sql(unittest.TestCase):
    """The Rust store runs each migration's SQL file: one for each, as `bun run sql` makes it, and main's as main has them."""

    def test_a_new_migration_with_its_sql_passes(self):
        tree = Tree().add_migration('0004_labels')
        self.assertIn('0004_labels.sql', tree.sql)
        self.assertEqual(tree.check(), [])

    def test_sql_new_to_main_passes(self):
        # Main from before the SQL files: each here is new, and need only match its migration.
        tree = Tree()
        tree.main_sql = {}
        self.assertEqual(tree.check(), [])

    def test_a_migration_needs_its_sql(self):
        tree = Tree().add_migration('0004_labels')
        del tree.sql['0004_labels.sql']
        self.assertEqual(tree.check(), [numbers.Problem(
            f'{numbers.SQL}/0004_labels.sql',
            f'Migration 0004_labels has no 0004_labels.sql in {numbers.SQL}: the Rust store runs that file, made from the '
            'migration. Run `bun run sql` in packages/persistence-sqlite to write it.',
        )])

    def test_every_migration_needs_its_sql_without_the_folder_too(self):
        tree = Tree()
        tree.sql, tree.main_sql = None, {}
        self.assertEqual([problem.file for problem in tree.check()], [f'{numbers.SQL}/{key}.sql' for key in MAIN_MIGRATIONS])

    def test_sql_needs_its_migration(self):
        tree = Tree()
        tree.sql['0004_labels.sql'] = sql('0004_labels')
        self.assertEqual(tree.check(), [numbers.Problem(
            f'{numbers.SQL}/0004_labels.sql',
            f'0004_labels.sql has no migration: {numbers.MIGRATIONS} has no 0004_labels.ts. An SQL file is made from its '
            'migration and goes with it: run `bun run sql` in packages/persistence-sqlite, which writes one for each '
            'migration and removes the rest.',
        )])

    def test_sql_goes_with_its_renumbered_migration(self):
        # 0003_labels, taken by main's 0003_tags, renumbered by hand: its SQL left under the old number.
        tree = Tree().add_migration('0004_labels')
        tree.sql['0003_labels.sql'] = tree.sql.pop('0004_labels.sql')
        messages = [problem.message for problem in tree.check()]
        self.assertEqual(len(messages), 2)
        self.assertIn('Migration 0004_labels has no 0004_labels.sql', messages[0])
        self.assertEqual(messages[1], '0003_labels.sql is left from migration 0003_labels, renumbered here to 0004. An SQL file '
                                      'goes with its migration: run `bun run sql` in packages/persistence-sqlite, which writes '
                                      '0004_labels.sql and removes this one.')

    def test_main_s_sql_cannot_change(self):
        # As a change to how `bun run sql` writes would make it, were it to rewrite main's files.
        tree = Tree()
        tree.sql['0002_threads.sql'] = sql('0002_threads').replace('-- statement 1\n', '')
        self.assertEqual(tree.check(), [numbers.Problem(
            f'{numbers.SQL}/0002_threads.sql',
            "0002_threads.sql is main's, changed here. It is made from main's migration 0002_threads, which never changes, "
            "and a store that ran it keeps what it made. Put it back as main has it: a change to how `bun run sql` in "
            "packages/persistence-sqlite writes its files must not rewrite main's.",
        )])

    def test_main_s_sql_cannot_go_or_be_renamed(self):
        tree = Tree()
        del tree.sql['0002_threads.sql']
        self.assertEqual(tree.check(), [numbers.Problem(
            f'{numbers.SQL}/0002_threads.sql',
            "0002_threads.sql is main's, gone here. It is made from main's migration 0002_threads, which never changes, so it "
            'stays as main has it: put it back.',
        )])

        # Renamed, it is said once, as main's.
        tree = Tree()
        tree.sql['0004_threads.sql'] = tree.sql.pop('0002_threads.sql')
        self.assertEqual(tree.check(), [numbers.Problem(
            f'{numbers.SQL}/0004_threads.sql',
            "0002_threads.sql is main's, renamed here to 0004_threads.sql. It is made from main's migration 0002_threads, "
            'which never changes, so it stays as main has it: put it back.',
        )])

    def test_the_sql_of_main_s_migration_gone_is_said_once(self):
        # check_migrations names main's migration renumbered; its SQL, moved with it, is not said again.
        tree = Tree()
        tree.keys = ['0001_initial', '0002_threads', '0004_tags']
        messages = [problem.message for problem in tree.check()]
        self.assertEqual(len(messages), 2)
        self.assertIn("0003_tags is main's migration 0003, renumbered here to 0004.", messages[0])
        self.assertIn('skip 0003', messages[1])

    def test_nothing_else_sits_beside_the_sql(self):
        tree = Tree()
        tree.sql['README.md'] = 'What the Rust store runs.\n'
        tree.sql['96_labels.sql'] = sql('0096_labels')
        problems = tree.check()
        self.assertEqual([problem.file for problem in problems], [f'{numbers.SQL}/96_labels.sql', f'{numbers.SQL}/README.md'])
        self.assertIn(f'96_labels.sql does not belong in {numbers.SQL}', problems[0].message)


class Proposals(unittest.TestCase):
    def test_a_number_main_has_is_refused(self):
        tree = Tree()
        tree.proposals.append('003-canvases.md')
        tree.rows += '| [003](proposed/003-canvases.md) | Canvases | Proposed |\n'
        messages = [problem.message for problem in tree.check()]
        self.assertEqual(messages, [
            'ADR 003 is taken: main already has 003-pools.md. Renumber 003-canvases.md to 004: '
            f'rename the file and its row in {numbers.DECISIONS}.',
            'ADR-003 has 2 rows in the table. One is the ADR main has; renumber the other to ADR-004.',
        ])

    def test_a_number_a_folded_adr_kept_is_refused(self):
        # ADR-002 was folded into an area document: its file is gone, its row stays.
        tree = Tree()
        tree.proposals.append('002-canvases.md')
        messages = [problem.message for problem in tree.check()]
        self.assertEqual(len(messages), 1)
        self.assertIn("The row for ADR-002 in docs/decisions/README.md is another decision's", messages[0])
        self.assertIn('renumber 002-canvases.md to 004', messages[0])

    def test_two_new_rows_with_one_number_are_refused(self):
        tree = Tree()
        tree.rows += '| 004 | Canvases | [c](c.md) |\n| 004 | Pools again | [p](p.md) |\n'
        messages = [problem.message for problem in tree.check()]
        self.assertEqual(messages, ['ADR-004 has 2 rows in the table. One is the ADR main has; renumber the other to ADR-005.'])

    def test_no_adr_yet_is_nothing_to_check(self):
        tree = Tree()
        tree.rows, tree.proposals = '', []
        self.assertEqual(tree.check(), [])

    def test_a_proposal_needs_its_row(self):
        tree = Tree()
        tree.proposals.append('004-canvases.md')
        messages = [problem.message for problem in tree.check()]
        self.assertEqual(len(messages), 1)
        self.assertIn('ADR-004 has no row in the table', messages[0])


class OpenPullRequests(unittest.TestCase):
    def test_another_open_pull_request_with_the_same_number_is_a_warning(self):
        added = [f'{numbers.MIGRATIONS}/0096_tags.ts', f'{numbers.PROPOSED}/107-numbers.md']
        files = {
            '1090': [f'{numbers.MIGRATIONS}/0096_labels.ts', 'README.md'],
            '1091': [f'{numbers.PROPOSED}/107-canvases.md'],
            '1092': [f'{numbers.MIGRATIONS}/0097_other.ts'],
        }
        with patch.object(numbers, 'gh', return_value=['1089', '1090', '1091', '1092']):
            warnings = numbers.shared_with_open_pulls('owner/repo', 1089, added, files.__getitem__)
        self.assertEqual([(warning.file, warning.message.split(' (')[0]) for warning in warnings], [
            (f'{numbers.MIGRATIONS}/0096_tags.ts', '#1090 adds migration 0096 too'),
            (f'{numbers.PROPOSED}/107-numbers.md', '#1091 adds ADR 107 too'),
        ])

    def test_a_change_that_adds_no_number_asks_nothing(self):
        with patch.object(numbers, 'gh', side_effect=AssertionError('no call')):
            self.assertEqual(numbers.shared_with_open_pulls('owner/repo', 1, ['README.md'], None), [])

    def test_reads_what_each_adds_from_gh(self):
        answered = subprocess.CompletedProcess([], 0, 'packages/a.ts\npackages/b.ts\n', '')
        with patch.object(numbers.subprocess, 'run', return_value=answered) as run:
            self.assertEqual(numbers.files_added_by('owner/repo', 8), ['packages/a.ts', 'packages/b.ts'])
        self.assertEqual(run.call_args.args[0], [
            'gh', 'api', '--paginate', 'repos/owner/repo/pulls/8/files?per_page=100',
            '--jq', '.[] | select(.status == "added" or .status == "renamed") | .filename',
        ])


class Run(unittest.TestCase):
    """The script as CI runs it, in a repository whose main is the tree as Tree makes it."""

    def setUp(self):
        self.root = Tree().write().root
        for args in (['init', '--quiet'], ['add', '.'], ['commit', '--quiet', '-m', 'main']):
            subprocess.run(['git', '-c', 'user.name=CI', '-c', 'user.email=ci@example.com', *args], cwd=self.root, check=True,
                           capture_output=True)

    def add(self, key):
        """A migration, with its SQL."""
        for folder, name, text in ((numbers.MIGRATIONS, f'{key}.ts', migration(key)), (numbers.SQL, f'{key}.sql', sql(key))):
            with open(os.path.join(self.root, folder, name), 'w') as file:
                file.write(text)

    def main(self, *args, actions='true', gh=None):
        """What it prints and says on stderr, and the code it returns; `gh` answers what it asks of GitHub."""
        with contextlib.chdir(self.root), patch.dict('os.environ', GITHUB_ACTIONS=actions, GH_REPO='owner/repo'), \
                patch.object(numbers, 'gh', gh or Mock(side_effect=AssertionError('no call'))), \
                contextlib.redirect_stdout(io.StringIO()) as printed, contextlib.redirect_stderr(io.StringIO()) as said:
            code = numbers.main(list(args))
        return printed.getvalue(), said.getvalue(), code

    def test_passes_main_as_it_is(self):
        with contextlib.chdir(self.root), patch('sys.argv', ['numbers.py', '--base', 'HEAD']), \
                contextlib.redirect_stdout(io.StringIO()) as printed, self.assertRaises(SystemExit) as exited:
            runpy.run_path(SCRIPT, run_name='__main__')
        self.assertEqual(exited.exception.code, 0)
        self.assertEqual(printed.getvalue(), "Migration and ADR numbers: each taken once, each migration with its SQL, and main's as main has them.\n")

    def test_holds_main_s_sql_as_main_has_it(self):
        with open(os.path.join(self.root, numbers.SQL, '0002_threads.sql'), 'a') as file:
            file.write('-- Regenerated.\n')
        printed, _, code = self.main('--base', 'HEAD', actions='')
        self.assertEqual(code, 1)
        self.assertTrue(printed.startswith(f"error: {numbers.SQL}/0002_threads.sql: 0002_threads.sql is main's, changed here."), printed)

    def test_refuses_a_number_main_has_as_an_annotation_in_ci(self):
        self.add('0003_labels')
        printed, said, code = self.main('--base', 'HEAD')
        self.assertEqual(code, 1)
        self.assertEqual(printed, f'::error file={numbers.MIGRATIONS}/0003_labels.ts::Migration 0003 is taken: main already has '
                                  '0003_tags. Renumber 0003_labels to 0004: rename the file, and its folder if it has one.\n')
        self.assertEqual(said, '1 number problem(s): see above.\n')
        # And plainly elsewhere.
        printed, _, _ = self.main('--base', 'HEAD', actions='')
        self.assertTrue(printed.startswith(f'error: {numbers.MIGRATIONS}/0003_labels.ts: Migration 0003 is taken'), printed)

    def test_without_main_the_tree_alone_is_checked(self):
        self.add('0003_labels')
        printed, _, code = self.main()
        self.assertEqual(code, 1)
        self.assertIn('Migration 0003 is claimed by 0003_labels and 0003_tags', printed)

    def test_warns_of_an_open_pull_request_that_adds_the_same_number(self):
        self.add('0004_labels')
        answers = {
            ('--paginate', 'repos/owner/repo/pulls?state=open&per_page=100', '--jq', '.[].number'): ['7', '8'],
            ('--paginate', 'repos/owner/repo/pulls/8/files?per_page=100', '--jq',
             '.[] | select(.status == "added" or .status == "renamed") | .filename'): [f'{numbers.MIGRATIONS}/0004_colours.ts'],
        }
        printed, _, code = self.main('--base', 'HEAD', '--pr', '7', gh=lambda *args: answers[args])
        self.assertEqual(code, 0)
        self.assertTrue(printed.startswith(f'::warning file={numbers.MIGRATIONS}/0004_labels.ts::#8 adds migration 0004 too '
                                           '(0004_colours.ts).'), printed)

    def test_open_pull_requests_it_cannot_read_are_a_notice(self):
        self.add('0004_labels')
        failed = Mock(side_effect=subprocess.CalledProcessError(1, ['gh', 'api']))
        printed, _, code = self.main('--base', 'HEAD', '--pr', '7', gh=failed)
        self.assertEqual(code, 0)
        self.assertTrue(printed.startswith('::notice::Could not read the other open pull requests'), printed)

    def test_a_main_without_the_folders_has_none_of_their_files(self):
        with contextlib.chdir(self.root):
            self.assertEqual((numbers.names_at('HEAD', 'nowhere'), numbers.files_at('HEAD', 'nowhere')), ([], {}))


if __name__ == '__main__':
    unittest.main()
