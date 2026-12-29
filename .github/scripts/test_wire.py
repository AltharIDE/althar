import copy
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

spec = importlib.util.spec_from_file_location('wire', '.github/scripts/wire.py')
wire = importlib.util.module_from_spec(spec)
spec.loader.exec_module(wire)

SCRIPT = os.path.abspath('.github/scripts/wire.py')
FOLDERS = []
# A rule taken from a call, acknowledged as ACKNOWLEDGED would have it: the tests' own, so they hold its machinery while
# main has none.
FIXTURE = {('SetThing', 'socket'): 'no socket could ever make it: its handler refused every socket.'}


def tearDownModule():
    for folder in FOLDERS:
        shutil.rmtree(folder, ignore_errors=True)


# Schemas as the snapshot has them (packages/contracts/scripts/apiSchema.ts), written small.
STRING = {'type': 'string'}
NULL = {'type': 'null'}
BOOLEAN = {'type': 'boolean'}
# Effect's number, which says the ones JSON can't as words.
NUMBER = {'anyOf': [{'type': 'number'}, {'enum': ['Infinity', '-Infinity', 'NaN'], 'type': 'string'}]}
INTEGER = {'maximum': 9007199254740991, 'minimum': -9007199254740991, 'type': 'integer'}
# An empty struct, as a call that takes nothing says its payload.
NOTHING = {'not': {'type': 'null'}}
ERROR = {'$ref': '#/$defs/ApiErrorEncoded'}


def maybe(schema):
    """A field that may be left out."""
    return ('optional', schema)


def struct(**fields):
    return {
        'additionalProperties': True,
        'properties': {name: field[1] if isinstance(field, tuple) else field for name, field in fields.items()},
        'required': [name for name, field in fields.items() if not isinstance(field, tuple)],
        'type': 'object',
    }


def literals(*values):
    return {'enum': list(values), 'type': 'string'}


def union(*members):
    return {'anyOf': list(members)}


def nullable(schema):
    return union(schema, NULL)


def array(items, **limits):
    return {'items': items, 'type': 'array', **limits}


def record(values):
    return {'additionalProperties': values, 'type': 'object'}


def strict(**fields):
    """A struct that takes no field it doesn't know."""
    return {**struct(**fields), 'additionalProperties': False}


def indexed(values, **fields):
    """A struct with an index: any other field, of `values`."""
    return {**struct(**fields), 'additionalProperties': values}


def ref(name):
    return {'$ref': f'#/$defs/{name}'}


def none_of(values):
    return {'allOf': [{'not': {'enum': list(values)}}], 'type': 'string'}


def open_literals(*values):
    """`OpenLiterals`: one a client doesn't know reads as its fallback."""
    return union(literals(*values), none_of(values))


def open_union(key, *members, defs=None):
    """`OpenUnion`: a struct whose `key` a client doesn't know reads as its fallback."""
    structs = [(defs or {})[member['$ref'].rsplit('/', 1)[-1]] if '$ref' in member else member for member in members]
    tags = [tag for member in structs for tag in member['properties'][key]['enum']]
    return union(*members, {'additionalProperties': True, 'properties': {key: none_of(tags)}, 'required': [key], 'type': 'object'})


def call(payload=NOTHING, success=STRING, error=ERROR, socket=True, kind='call', lane='immediate', admin=False, here=False):
    shape = {'error': error, 'kind': kind, 'lane': lane, 'payload': payload, 'socket': socket, 'success': success}
    shape = shape if admin is None else {**shape, 'admin': admin}
    return shape if here is None else {**shape, 'here': here}


API_ERROR = struct(_tag=literals('ApiError'), reason=STRING, message=STRING, detail=maybe(nullable(STRING)))


def snapshot(version=1, defs=None, **rpcs):
    return {
        '$defs': {'ApiErrorEncoded': API_ERROR, **(defs or {})},
        '$schema': 'https://json-schema.org/draft/2020-12/schema',
        'apiVersion': version,
        'rpcs': rpcs,
    }


def breaks(before, after):
    return [problem.message for problem in wire.check(before, after)]


def answers(before, after, **defs):
    """A call whose answer is `before`, then `after`."""
    return breaks(snapshot(GetThing=call(success=before), defs=defs), snapshot(GetThing=call(success=after), defs=defs))


def payloads(before, after, **defs):
    """A call whose payload is `before`, then `after`."""
    return breaks(snapshot(SetThing=call(payload=before), defs=defs), snapshot(SetThing=call(payload=after), defs=defs))


READS = 'GetThing: an older desktop or phone fails to read its answer'
BEHIND = 'GetThing: a newer desktop or phone fails to read its answer from an older workspace'
CALLS = "SetThing: an older desktop or phone can't make this call. Its payload"


# A thread's items, as #717 changed a notice's role from four to six: the break this check was made for.
AGENT_MESSAGE = struct(kind=literals('agent_message'), id=STRING, text=STRING)


def notice(role):
    return struct(kind=literals('notice'), id=STRING, content=struct(title=STRING, role=maybe(role)))


def thread(role):
    defs = {'NoticeItem': notice(role), 'AgentMessageItem': AGENT_MESSAGE}
    return snapshot(GetThread=call(payload=struct(threadId=STRING), success=struct(items=array(union(ref('NoticeItem'), ref('AgentMessageItem'))))), defs=defs)


ROLES = ('aside', 'relayed', 'folder', 'brought')


class Calls(unittest.TestCase):
    def test_refuses_a_call_removed(self):
        self.assertEqual(breaks(snapshot(GetThing=call(), GetOther=call()), snapshot(GetOther=call())),
                         ["GetThing is gone: an older desktop or phone can't make this call."])

    def test_lets_a_call_be_added(self):
        self.assertEqual(breaks(snapshot(GetThing=call()), snapshot(GetThing=call(), GetOther=call())), [])

    def test_refuses_a_call_a_socket_can_no_longer_make_and_lets_it_make_one_more(self):
        self.assertEqual(breaks(snapshot(GetThing=call(socket=True)), snapshot(GetThing=call(socket=False))),
                         ["GetThing: a socket can't make it now, and an older phone, which calls through one, can't make this call."])
        self.assertEqual(breaks(snapshot(GetThing=call(socket=False)), snapshot(GetThing=call(socket=True))), [])

    def test_refuses_a_call_only_the_persons_own_clients_may_make_now(self):
        self.assertEqual(breaks(snapshot(GetThing=call(admin=False)), snapshot(GetThing=call(admin=True))),
                         ["GetThing: only the person's own clients may make it now, and an older phone, paired over the network, can't make this call."])
        self.assertEqual(breaks(snapshot(GetThing=call(admin=True)), snapshot(GetThing=call(admin=False))), [])

    def test_takes_the_admin_rule_from_a_snapshot_that_had_none(self):
        # Before calls said so, the rule was in their handlers: saying it now refuses no call that was taken.
        self.assertEqual(breaks(snapshot(GetThing=call(admin=None)), snapshot(GetThing=call(admin=True))), [])

    def test_refuses_a_call_only_a_window_on_its_workspaces_computer_may_make_now(self):
        self.assertEqual(breaks(snapshot(GetThing=call(socket=False)), snapshot(GetThing=call(socket=False, here=True))),
                         ["GetThing: only a window on its workspace's computer may make it now, and an older window paired with a workspace on another computer can't make this call."])
        self.assertEqual(breaks(snapshot(GetThing=call(socket=False, here=True)), snapshot(GetThing=call(socket=False))), [])
        # Before 19 Dec 2026 no client on another computer was the person: saying it then refuses none that was taken.
        self.assertEqual(breaks(snapshot(GetThing=call(socket=False, here=None)), snapshot(GetThing=call(socket=False, here=True))), [])

    def test_refuses_a_call_that_streams_now_or_no_longer(self):
        self.assertEqual(breaks(snapshot(GetThing=call()), snapshot(GetThing=call(kind='stream'))),
                         ['GetThing streams now, where it answered once: an older desktop or phone fails to read its answer.'])
        self.assertEqual(breaks(snapshot(GetThing=call(kind='stream')), snapshot(GetThing=call())),
                         ['GetThing answers once now, where it streamed: an older desktop or phone fails to read its answer.'])

    def test_lets_a_call_change_its_lane(self):
        self.assertEqual(breaks(snapshot(GetThing=call()), snapshot(GetThing=call(lane='background'))), [])

    @mock.patch.dict(wire.ACKNOWLEDGED, FIXTURE)
    def test_lets_through_only_the_rule_acknowledged_taken_from_the_call_it_names(self):
        def judged(before, after):
            passed, kept = wire.acknowledged(wire.check(before, after))
            return [problem.message for problem in passed], [problem.message for problem in kept]
        taken = "SetThing: a socket can't make it now, and an older phone, which calls through one, can't make this call."
        self.assertEqual(judged(snapshot(SetThing=call(socket=True)), snapshot(SetThing=call(socket=False))), ([taken], []))
        # Another rule taken from it, or the same rule taken from another call, is refused as ever.
        self.assertEqual(judged(snapshot(SetThing=call(admin=False)), snapshot(SetThing=call(admin=True)))[0], [])
        self.assertEqual(judged(snapshot(SetThread=call(socket=True)), snapshot(SetThread=call(socket=False)))[0], [])
        # And so is any other break of its own.
        self.assertEqual(judged(snapshot(SetThing=call(socket=True)), snapshot(SetThing=call(socket=False, kind='stream'))),
                         ([taken], ['SetThing streams now, where it answered once: an older desktop or phone fails to read its answer.']))

    def test_lets_through_nothing_acknowledged_where_none_is(self):
        passed, kept = wire.acknowledged(wire.check(snapshot(SetThing=call(socket=True)), snapshot(SetThing=call(socket=False))))
        self.assertEqual((passed, [problem.message for problem in kept]),
                         ([], ["SetThing: a socket can't make it now, and an older phone, which calls through one, can't make this call."]))


class Payloads(unittest.TestCase):
    """What an older client sends, which a newer workspace must take."""

    def test_refuses_a_field_added_as_required(self):
        self.assertEqual(payloads(struct(id=STRING), struct(id=STRING, title=STRING)),
                         [f"{CALLS} at title: the workspace requires it now, and an older client doesn't send it."])

    def test_refuses_a_field_required_that_was_optional(self):
        self.assertEqual(payloads(struct(id=STRING, title=maybe(STRING)), struct(id=STRING, title=STRING)),
                         [f'{CALLS} at title: the workspace requires it now, and an older client may leave it out.'])

    def test_refuses_a_command_made_of_a_call(self):
        self.assertEqual(payloads(struct(id=STRING), struct(id=STRING, commandId=STRING)),
                         [f"{CALLS} at commandId: the workspace requires it now, and an older client doesn't send it."])

    def test_lets_a_field_be_added_as_optional_made_optional_or_dropped(self):
        self.assertEqual(payloads(struct(id=STRING), struct(id=STRING, title=maybe(STRING))), [])
        self.assertEqual(payloads(struct(id=STRING, title=STRING), struct(id=STRING, title=maybe(STRING))), [])
        # The workspace drops a key it doesn't know, as Effect's structs do.
        self.assertEqual(payloads(struct(id=STRING, title=STRING), struct(id=STRING)), [])

    def test_lets_a_payload_that_took_nothing_take_an_optional_field_but_not_a_required_one(self):
        self.assertEqual(payloads(NOTHING, struct(refresh=maybe(nullable(BOOLEAN)))), [])
        self.assertEqual(payloads(NOTHING, struct(projectId=STRING)),
                         [f"{CALLS} at projectId: the workspace requires it now, and an older client doesn't send it."])

    def test_refuses_a_payload_that_takes_fewer_values_and_lets_it_take_more(self):
        self.assertEqual(payloads(struct(mode=literals('fast', 'careful')), struct(mode=literals('careful'))),
                         [f'{CALLS} at mode: the workspace refuses "fast" now, which an older client may send.'])
        self.assertEqual(payloads(struct(mode=literals('careful')), struct(mode=literals('fast', 'careful'))), [])
        self.assertEqual(payloads(struct(mode=literals('careful')), struct(mode=STRING)), [])
        self.assertEqual(payloads(struct(mode=STRING), struct(mode=literals('careful'))),
                         [f'{CALLS} at mode: the workspace takes only "careful" now, where an older client sends any value.'])

    def test_refuses_a_union_of_structs_that_takes_fewer(self):
        fast, careful = struct(kind=literals('fast')), struct(kind=literals('careful'), why=STRING)
        self.assertEqual(payloads(struct(plan=union(fast, careful)), struct(plan=fast)),
                         [f'{CALLS} at plan: the workspace refuses a member whose kind is "careful" now, which an older client may send.'])

    def test_refuses_a_type_changed_and_lets_a_payload_take_null_too(self):
        self.assertEqual(payloads(struct(limit=INTEGER), struct(limit=STRING)),
                         [f'{CALLS} at limit: the workspace takes only a string now, where an older client sends a whole number.'])
        self.assertEqual(payloads(struct(limit=INTEGER), struct(limit=nullable(INTEGER))), [])
        self.assertEqual(payloads(struct(limit=nullable(INTEGER)), struct(limit=INTEGER)),
                         [f'{CALLS} at limit: the workspace takes only a whole number now, where an older client sends null.'])
        self.assertEqual(payloads(struct(limit=INTEGER), struct(limit=NUMBER)), [])

    def test_refuses_a_tighter_limit_and_lets_a_looser_one(self):
        self.assertEqual(payloads(struct(title={'maxLength': 200, 'type': 'string'}), struct(title={'maxLength': 100, 'type': 'string'})),
                         [f'{CALLS} at title: the workspace refuses longer than 100 characters now, which an older client may send.'])
        self.assertEqual(payloads(struct(title={'maxLength': 100, 'type': 'string'}), struct(title=STRING)), [])
        self.assertEqual(payloads(struct(limit={'maximum': 100, 'minimum': 1, 'type': 'integer'}), struct(limit={'maximum': 50, 'minimum': 1, 'type': 'integer'})),
                         [f'{CALLS} at limit: the workspace refuses above 50 now, which an older client may send.'])
        self.assertEqual(payloads(struct(ids=array(STRING)), struct(ids=array(STRING, maxItems=10))),
                         [f'{CALLS} at ids: the workspace refuses more than 10 items now, which an older client may send.'])
        self.assertEqual(payloads(struct(slug=STRING), struct(slug={'pattern': '^[a-z]+$', 'type': 'string'})),
                         [f"{CALLS} at slug: the workspace refuses a string that doesn't match ^[a-z]+$ now, which an older client may send."])
        self.assertEqual(payloads(struct(note=STRING), struct(note={'minLength': 1, 'type': 'string'})),
                         [f'{CALLS} at note: the workspace refuses shorter than 1 characters now, which an older client may send.'])
        self.assertEqual(payloads(struct(ids=array(STRING)), struct(ids=array(STRING, minItems=1))),
                         [f'{CALLS} at ids: the workspace refuses fewer than 1 items now, which an older client may send.'])
        # A bound the older client's schema didn't say is none.
        self.assertEqual(payloads(struct(limit={'type': 'integer'}), struct(limit={'minimum': 0, 'type': 'integer'})),
                         [f'{CALLS} at limit: the workspace refuses below 0 now, which an older client may send.'])

    def test_refuses_a_limit_the_workspace_requires_besides_its_type(self):
        also = lambda kind, **limits: {'allOf': [{'type': kind, **limits}], 'type': kind}
        self.assertEqual(payloads(struct(note=STRING), struct(note=also('string', maxLength=10))),
                         [f'{CALLS} at note: the workspace refuses longer than 10 characters now, which an older client may send.'])
        self.assertEqual(payloads(struct(limit=INTEGER), struct(limit=also('integer', minimum=0))),
                         [f'{CALLS} at limit: the workspace refuses below 0 now, which an older client may send.'])
        self.assertEqual(payloads(struct(mode=literals('a', 'abc')), struct(mode=also('string', maxLength=2))),
                         [f'{CALLS} at mode: the workspace refuses "abc" now, which an older client may send.'])

    def test_judges_each_value_an_older_client_may_send(self):
        sends = lambda *values: struct(mode=literals(*values))
        self.assertEqual(payloads(sends('fast'), struct(mode=NOTHING)), [])
        self.assertEqual(payloads(sends('careful'), struct(mode={'maxLength': 4, 'type': 'string'})),
                         [f'{CALLS} at mode: the workspace refuses "careful" now, which an older client may send.'])
        self.assertEqual(payloads(sends('Fast'), struct(mode={'pattern': '^[a-z]+$', 'type': 'string'})),
                         [f'{CALLS} at mode: the workspace refuses "Fast" now, which an older client may send.'])
        # A pattern Python can't read, as JavaScript's \p, takes nothing it could be sure of.
        self.assertEqual(payloads(sends('fast'), struct(mode={'pattern': '^\\p{Ll}+$', 'type': 'string'})),
                         [f'{CALLS} at mode: the workspace refuses "fast" now, which an older client may send.'])
        self.assertEqual(payloads(struct(limit={'enum': [5], 'type': 'integer'}), struct(limit={'minimum': 10, 'type': 'integer'})),
                         [f'{CALLS} at limit: the workspace refuses 5 now, which an older client may send.'])
        self.assertEqual(payloads(struct(level=INTEGER), struct(level={'enum': [1, 2], 'type': 'integer'})),
                         [f'{CALLS} at level: the workspace takes only 1 or 2 now, where an older client sends any value.'])
        self.assertEqual(payloads(sends('today'), struct(mode={'format': 'date', 'type': 'string'})),
                         [f"{CALLS} at mode: this check can't judge what format takes: compare it by hand, and teach .github/scripts/wire.py to read it."])

    def test_refuses_a_string_the_workspace_takes_now_as_any_but_a_few(self):
        self.assertEqual(payloads(struct(note=STRING), struct(note=NOTHING)), [])
        self.assertEqual(payloads(struct(mode=STRING), struct(mode=none_of(['auto']))),
                         [f'{CALLS} at mode: the workspace refuses "auto" now, which an older client may send.'])
        # Unless the older client's can't be that one.
        self.assertEqual(payloads(struct(mode={'minLength': 5, 'type': 'string'}), struct(mode=none_of(['auto']))), [])
        self.assertEqual(payloads(struct(mode={'pattern': '^[0-9]+$', 'type': 'string'}), struct(mode=none_of(['auto']))), [])

    def test_refuses_a_field_the_workspace_doesnt_know_where_it_takes_none_or_takes_them_by_a_schema(self):
        self.assertEqual(payloads(struct(id=STRING, note=STRING), strict(id=STRING)),
                         [f'{CALLS} at note: the workspace refuses it now, and an older client sends it.'])
        self.assertEqual(payloads(struct(id=STRING, count=INTEGER), indexed(STRING, id=STRING)),
                         [f'{CALLS} at count: the workspace takes only a string now, where an older client sends a whole number.'])

    def test_judges_what_a_payload_with_an_index_sends_by_each_field_the_workspace_takes(self):
        self.assertEqual(payloads(indexed(STRING, id=STRING), struct(id=STRING, count=maybe(INTEGER))),
                         [f'{CALLS} at count: the workspace takes only a whole number now, where an older client sends a string.'])
        self.assertEqual(payloads(indexed(STRING, id=STRING), strict(id=STRING)),
                         [f'{CALLS} at [*]: the workspace refuses it now, and an older client sends it.'])

    def test_says_a_break_once_where_a_union_sends_it_twice(self):
        self.assertEqual(payloads(union(STRING, {'maxLength': 5, 'type': 'string'}), INTEGER),
                         ["SetThing: an older desktop or phone can't make this call. Its payload: the workspace takes only a whole number now, where an older client sends a string."])


class Answers(unittest.TestCase):
    """What a newer workspace sends, as success, each element of a stream and error, which an older client must read."""

    def test_refuses_a_closed_union_with_a_new_member_as_a_notices_role_was(self):
        reads = "GetThread: an older desktop or phone fails to read its answer at items[kind=notice].content.role, in NoticeItem"
        self.assertEqual(breaks(thread(literals(*ROLES)), thread(literals(*ROLES, 'compacted', 'interrupted'))), [
            f"{reads}: \"compacted\" is new there, and the union it reads isn't open.",
            f"{reads}: \"interrupted\" is new there, and the union it reads isn't open.",
        ])

    def test_lets_an_open_union_have_a_new_member_and_be_opened(self):
        self.assertEqual(breaks(thread(open_literals(*ROLES)), thread(open_literals(*ROLES, 'compacted'))), [])
        self.assertEqual(breaks(thread(literals(*ROLES)), thread(open_literals(*ROLES))), [])
        self.assertEqual(breaks(thread(open_literals(*ROLES)), thread(literals(*ROLES))), [])

    def test_refuses_a_union_opened_and_added_to_at_once(self):
        self.assertEqual(breaks(thread(literals(*ROLES)), thread(open_literals(*ROLES, 'compacted'))), [
            'GetThread: an older desktop or phone fails to read its answer at items[kind=notice].content.role, in NoticeItem: '
            '"compacted" is new there, and the union it reads isn\'t open.',
        ])

    def test_refuses_a_closed_union_of_structs_with_a_new_member(self):
        task = struct(kind=literals('task'), taskId=STRING)
        self.assertEqual(answers(array(union(ref('NoticeItem'), ref('AgentMessageItem'))), array(union(ref('NoticeItem'), ref('AgentMessageItem'), task)),
                                 NoticeItem=notice(literals(*ROLES)), AgentMessageItem=AGENT_MESSAGE),
                         [f"{READS} at []: a member whose kind is \"task\" is new there, and the union it reads isn't open."])

    def test_lets_an_open_union_of_structs_a_known_list_and_a_known_one_have_a_new_member(self):
        defs = {'NoticeItem': notice(literals(*ROLES)), 'AgentMessageItem': AGENT_MESSAGE}
        task = struct(kind=literals('task'), taskId=STRING)
        known = [ref('NoticeItem'), ref('AgentMessageItem')]
        # OpenUnion; KnownArray, a list of one; KnownOrNull, one or null.
        for shape in (lambda *members: open_union('kind', *members, defs=defs),
                      lambda *members: array(open_union('kind', *members, defs=defs)),
                      lambda *members: nullable(open_union('kind', *members, defs=defs))):
            self.assertEqual(answers(shape(*known), shape(*known, task), **defs), [])

    def test_refuses_a_required_field_removed_made_optional_or_made_null(self):
        before = struct(id=STRING, title=STRING)
        self.assertEqual(answers(before, struct(id=STRING)), [f'{READS} at title: it is gone, and an older client needs it.'])
        self.assertEqual(answers(before, struct(id=STRING, title=maybe(STRING))), [f'{READS} at title: it can be left out now, and an older client needs it.'])
        self.assertEqual(answers(before, struct(id=STRING, title=nullable(STRING))), [f'{READS} at title: it can be null now, where it reads only a string.'])

    def test_refuses_a_field_whose_type_changed(self):
        self.assertEqual(answers(struct(count=INTEGER), struct(count=STRING)), [
            f'{READS} at count: it can be a string now, where it reads only a whole number.',
            f'{BEHIND} at count: it reads only a string now, where an older workspace sends a whole number.',
        ])
        # Effect's number says what JSON can't as words, which a whole number doesn't take either.
        self.assertEqual(answers(struct(count=INTEGER), struct(count=NUMBER)), [
            f'{READS} at count: it can be a number now, where it reads only a whole number.',
            f'{READS} at count: it can be "Infinity" now, where it reads only a whole number.',
            f'{READS} at count: it can be "-Infinity" now, where it reads only a whole number.',
            f'{READS} at count: it can be "NaN" now, where it reads only a whole number.',
        ])

    def test_refuses_any_string_where_it_read_a_few(self):
        self.assertEqual(answers(struct(state=literals('open', 'done')), struct(state=STRING)),
                         [f'{READS} at state: it can be any value now, where it reads only "open" or "done".'])

    def test_refuses_a_looser_limit(self):
        self.assertEqual(answers(struct(title={'maxLength': 100, 'type': 'string'}), struct(title=STRING)),
                         [f'{READS} at title: it can be longer than 100 characters now, which an older client refuses.'])

    def test_lets_a_field_be_added_as_optional_and_an_optional_one_dropped(self):
        self.assertEqual(answers(struct(id=STRING), struct(id=STRING, note=maybe(STRING))), [])
        self.assertEqual(answers(struct(id=STRING, note=maybe(STRING)), struct(id=STRING)), [])

    def test_tells_a_struct_by_each_value_of_its_tag(self):
        # Two structs merged into one that says either kind: each kind is still read as it was.
        message, thought = struct(kind=literals('agent_message'), text=STRING), struct(kind=literals('agent_thought'), text=STRING)
        self.assertEqual(answers(union(message, thought), struct(kind=literals('agent_message', 'agent_thought'), text=STRING)), [])
        self.assertEqual(answers(union(message, thought), struct(kind=literals('agent_message', 'agent_said'), text=STRING)), [
            f'{READS}: a member whose kind is "agent_said" is new there, and the union it reads isn\'t open.',
            f'{BEHIND}: a member whose kind is "agent_thought" is gone there, which an older workspace may send, and the union it reads isn\'t open.',
        ])

    def test_judges_each_element_of_a_stream_and_the_error(self):
        heard = lambda *tags: union(*(struct(_tag=literals(tag), at=STRING) for tag in tags))
        self.assertEqual(breaks(snapshot(Watch=call(kind='stream', success=heard('Changed'))), snapshot(Watch=call(kind='stream', success=heard('Changed', 'Moved')))),
                         ['Watch: an older desktop or phone fails to read each element of its stream: '
                          'a member whose _tag is "Moved" is new there, and the union it reads isn\'t open.'])
        closed = {'ApiErrorEncoded': struct(_tag=literals('ApiError'), reason=literals('NotFound'), message=STRING)}
        wider = {'ApiErrorEncoded': struct(_tag=literals('ApiError'), reason=literals('NotFound', 'Gone'), message=STRING)}
        self.assertEqual(breaks(snapshot(GetThing=call(), defs=closed), snapshot(GetThing=call(), defs=wider)),
                         ['GetThing: an older desktop or phone fails to read its error at reason, in ApiErrorEncoded: "Gone" is new there, and the union it reads isn\'t open.'])

    def test_refuses_a_field_added_where_an_older_client_takes_none_it_doesnt_know(self):
        self.assertEqual(answers(strict(id=STRING), strict(id=STRING, note=maybe(STRING))),
                         [f"{READS} at note: it is new, and an older client takes no field it doesn't know there."])

    def test_refuses_anything_where_it_read_a_string_and_lets_it_read_anything(self):
        for anything in (True, {}, {'title': 'Anything'}):
            with self.subTest(anything=anything):
                self.assertEqual(answers(STRING, anything), [f'{READS}: it can be anything now, where it reads only a string.'])

    def test_reads_a_value_said_alone_or_values_of_several_types(self):
        self.assertEqual(answers({'const': 'a', 'type': 'string'}, literals('a', 'b')),
                         [f'{READS}: "b" is new there, and the union it reads isn\'t open.'])
        self.assertEqual(answers({'enum': ['a', 1]}, {'enum': ['a', 1, 1.5, None]}), [
            f'{READS}: it can be null now, where it reads only 1 or "a".',
            f'{READS}: it can be 1.5 now, where it reads only 1 or "a".',
        ])

    def test_says_a_break_once_where_an_answer_could_be_it_twice(self):
        self.assertEqual(answers(INTEGER, union(STRING, {'maxLength': 5, 'type': 'string'})), [
            f'{READS}: it can be a string now, where it reads only a whole number.',
            f'{BEHIND}: it reads only a string now, where an older workspace sends a whole number.',
        ])


class OlderWorkspaces(unittest.TestCase):
    """What an older workspace sends, as success, each element of a stream and error, which a newer client must read, for a call both have."""

    def test_refuses_a_field_added_as_required_or_made_required(self):
        self.assertEqual(answers(struct(id=STRING), struct(id=STRING, title=STRING)),
                         [f"{BEHIND} at title: it is new and required, and an older workspace doesn't send it."])
        self.assertEqual(answers(struct(id=STRING, title=maybe(STRING)), struct(id=STRING, title=STRING)),
                         [f'{BEHIND} at title: it is required now, and an older workspace may leave it out.'])

    def test_lets_a_call_be_added_whatever_it_answers(self):
        # A newer client doesn't make a call its home doesn't say it has.
        self.assertEqual(breaks(snapshot(GetThing=call()), snapshot(GetThing=call(), GetOther=call(success=struct(id=STRING)))), [])

    def test_refuses_a_closed_union_that_loses_a_member_and_lets_an_open_one(self):
        reads = 'GetThread: a newer desktop or phone fails to read its answer from an older workspace at items[kind=notice].content.role, in NoticeItem'
        self.assertEqual(breaks(thread(literals(*ROLES, 'compacted')), thread(literals(*ROLES))),
                         [f'{reads}: "compacted" is gone there, which an older workspace may send, and the union it reads isn\'t open.'])
        self.assertEqual(breaks(thread(open_literals(*ROLES, 'compacted')), thread(open_literals(*ROLES))), [])

    def test_refuses_a_union_of_structs_that_loses_a_member_and_lets_an_open_one(self):
        defs = {'NoticeItem': notice(literals(*ROLES)), 'AgentMessageItem': AGENT_MESSAGE}
        self.assertEqual(answers(union(ref('NoticeItem'), ref('AgentMessageItem')), ref('AgentMessageItem'), **defs),
                         [f'{BEHIND}: a member whose kind is "notice" is gone there, which an older workspace may send, and the union it reads isn\'t open.'])
        known, task = [ref('NoticeItem'), ref('AgentMessageItem')], struct(kind=literals('task'), taskId=STRING)
        for shape in (lambda *members: open_union('kind', *members, defs=defs), lambda *members: array(open_union('kind', *members, defs=defs))):
            self.assertEqual(answers(shape(*known, task), shape(*known), **defs), [])

    def test_refuses_an_answer_narrowed(self):
        self.assertEqual(answers(struct(title=nullable(STRING)), struct(title=STRING)),
                         [f'{BEHIND} at title: it reads only a string now, where an older workspace sends null.'])
        self.assertEqual(answers(struct(state=STRING), struct(state=literals('open', 'done'))),
                         [f'{BEHIND} at state: it reads only "open" or "done" now, where an older workspace sends any value.'])
        self.assertEqual(answers(struct(title=STRING), struct(title={'maxLength': 100, 'type': 'string'})),
                         [f'{BEHIND} at title: it refuses longer than 100 characters now, which an older workspace may send.'])
        self.assertEqual(answers(struct(count=NUMBER), struct(count=INTEGER))[0],
                         f'{BEHIND} at count: it reads only a whole number now, where an older workspace sends a number.')

    def test_judges_the_error_too(self):
        closed = {'ApiErrorEncoded': struct(_tag=literals('ApiError'), reason=literals('NotFound'), message=STRING)}
        wider = {'ApiErrorEncoded': struct(_tag=literals('ApiError'), reason=literals('NotFound', 'Gone'), message=STRING)}
        self.assertEqual(breaks(snapshot(GetThing=call(), defs=wider), snapshot(GetThing=call(), defs=closed)),
                         ['GetThing: a newer desktop or phone fails to read its error from an older workspace at reason, in ApiErrorEncoded: '
                          '"Gone" is gone there, which an older workspace may send, and the union it reads isn\'t open.'])

    def test_lets_a_field_be_dropped_or_made_optional_and_a_union_be_opened_or_widened(self):
        # Each of these an older client may not survive, which the checks above judge; a newer one reads the older workspace.
        self.assertEqual(answers(struct(id=STRING, note=STRING), struct(id=STRING)), [f'{READS} at note: it is gone, and an older client needs it.'])
        self.assertEqual(answers(struct(id=STRING, note=STRING), struct(id=STRING, note=maybe(STRING))),
                         [f'{READS} at note: it can be left out now, and an older client needs it.'])
        self.assertEqual(answers(struct(state=literals('open')), struct(state=open_literals('open'))), [])
        self.assertEqual(answers(struct(state=open_literals('open')), struct(state=open_literals('open', 'done'))), [])
        self.assertEqual(answers(struct(count=INTEGER), struct(count=NUMBER))[-1],
                         f'{READS} at count: it can be "NaN" now, where it reads only a whole number.')

    def test_refuses_a_newer_client_that_takes_no_field_it_doesnt_know(self):
        self.assertEqual(answers(struct(id=STRING, note=maybe(STRING)), strict(id=STRING)),
                         [f"{BEHIND} at note: it takes no field it doesn't know there now, and an older workspace sends it."])

    def test_refuses_a_type_an_older_workspace_may_send_of_those_it_said(self):
        self.assertEqual(answers({'type': ['string', 'null']}, STRING),
                         [f'{BEHIND}: it reads only a string now, where an older workspace sends null.'])
        self.assertEqual(answers(union(STRING, {'maxLength': 5, 'type': 'string'}), INTEGER), [
            f'{READS}: it can be a whole number now, where it reads only a string.',
            f'{BEHIND}: it reads only a whole number now, where an older workspace sends a string.',
        ])


class Definitions(unittest.TestCase):
    def test_reads_a_definition_by_its_shape_not_its_name(self):
        self.assertEqual(answers(ref('Thing'), ref('Renamed'), Thing=struct(id=STRING), Renamed=struct(id=STRING)), [])

    def test_judges_a_definition_that_refers_to_itself(self):
        tree = lambda leaf: {'Tree': struct(name=STRING, leaf=leaf, children=array(ref('Tree')))}
        self.assertEqual(answers(ref('Tree'), ref('Tree'), **tree(STRING)), [])
        self.assertEqual(breaks(snapshot(GetTree=call(success=ref('Tree')), defs=tree(STRING)), snapshot(GetTree=call(success=ref('Tree')), defs=tree(INTEGER))),
                         ['GetTree: an older desktop or phone fails to read its answer at leaf, in Tree: it can be a whole number now, where it reads only a string.',
                          'GetTree: a newer desktop or phone fails to read its answer from an older workspace at leaf, in Tree: it reads only a whole number now, where an older workspace sends a string.'])

    def test_judges_a_records_values_and_a_lists_items(self):
        self.assertEqual(answers(struct(env=record(STRING)), struct(env=record(INTEGER))),
                         [f'{READS} at env[*]: it can be a whole number now, where it reads only a string.',
                          f'{BEHIND} at env[*]: it reads only a whole number now, where an older workspace sends a string.'])
        self.assertEqual(answers(struct(ids=array(STRING)), struct(ids=array(nullable(STRING)))),
                         [f'{READS} at ids[]: it can be null now, where it reads only a string.'])
        self.assertEqual(payloads(struct(env=record(STRING)), struct(env=record(nullable(STRING)))), [])

    def test_says_what_it_cant_judge(self):
        self.assertEqual(answers(struct(at={'format': 'date', 'type': 'string'}), struct(at=STRING)),
                         [f"{READS} at at: this check can't judge what format takes: compare it by hand, and teach .github/scripts/wire.py to read it."])
        self.assertEqual(answers(struct(at={'format': 'date', 'type': 'string'}), struct(at={'format': 'date', 'type': 'string'})), [])

    def test_judges_a_definition_alike_in_both_that_refers_to_one_that_changed(self):
        defs = lambda *roles: {'Item': struct(role=ref('Role')), 'Role': literals(*roles)}
        self.assertEqual(breaks(snapshot(GetThing=call(success=ref('Item')), defs=defs('aside')),
                                snapshot(GetThing=call(success=ref('Item')), defs=defs('aside', 'relayed'))),
                         [f'{READS} at role, in Item: "relayed" is new there, and the union it reads isn\'t open.'])

    def test_refuses_a_reference_outside_the_snapshot(self):
        with self.assertRaisesRegex(ValueError, 'other.json#/Thing names no definition of the snapshot'):
            answers({'$ref': 'other.json#/Thing'}, STRING)

    def test_names_each_type_of_a_value_as_a_schema_does(self):
        self.assertEqual([wire.typed(value) for value in (None, True, 3, 3.0, 1.5, 'a', [1], {'a': 1})],
                         ['null', 'boolean', 'integer', 'integer', 'number', 'string', 'array', 'object'])


class Output(unittest.TestCase):
    def test_says_a_break_that_calls_share_once_naming_them(self):
        problems = [wire.Problem(rpc, f'{rpc}: an older desktop or phone fails to read its error.') for rpc in ('A', 'B', 'C', 'D')]
        self.assertEqual(wire.grouped([*problems[:3], wire.Problem('E', 'E is gone.')]), [
            wire.Problem('3 calls', 'A, B and C: an older desktop or phone fails to read its error.'),
            wire.Problem('E', 'E is gone.'),
        ])
        self.assertEqual(wire.grouped(problems), [wire.Problem('4 calls', 'A, B and 2 more calls: an older desktop or phone fails to read its error.')])

    def test_says_on_the_jobs_summary_what_breaks_and_whether_it_passes(self):
        problems = [wire.Problem('GetThing', 'GetThing: it breaks.')]
        self.assertEqual(wire.summary(problems, 1, 1, False),
                         f'### The wire\n\nThese break a client of another release. {wire.ADVICE}\n\n- GetThing: it breaks.\n')
        self.assertEqual(wire.summary(problems, 1, 2, True),
                         '### The wire\n\nAPI_VERSION goes from 1 to 2, so these breaks pass:\n\n- GetThing: it breaks.\n')
        self.assertEqual(wire.summary([], 1, 1, False), '### The wire\n\nNo change breaks a client of another release (API_VERSION 1).\n\n')
        self.assertEqual(wire.summary([], 1, 2, True), f'### The wire\n\n{wire.UNNEEDED.format(was=1, now=2)}\n\n')


class Contract(unittest.TestCase):
    def test_the_contracts_own_snapshot_fits_itself_walked_whole(self):
        with open(wire.FILE, encoding='utf-8') as handle:
            document = json.load(handle)
        self.assertEqual(wire.check(document, copy.deepcopy(document), walk_all=True), [])

    def test_acknowledges_only_a_rule_the_contract_has_taken_from_a_call_it_has(self):
        with open(wire.FILE, encoding='utf-8') as handle:
            rpcs = json.load(handle)['rpcs']
        for (rpc, rule), why in wire.ACKNOWLEDGED.items():
            self.assertIn(rpc, rpcs)
            self.assertIn(rule, ('socket', 'admin', 'here'))
            # Taken: a socket may no longer make it, or only the person's own clients, or a window on its computer, may now.
            self.assertEqual(rpcs[rpc][rule], rule != 'socket', rpc)
            self.assertTrue(why.strip(), rpc)


class Run(unittest.TestCase):
    """The script as CI runs it, against main as a git revision."""

    def setUp(self):
        self.root = tempfile.mkdtemp()
        FOLDERS.append(self.root)
        self.git('init', '--quiet')

    def git(self, *args):
        subprocess.run(['git', '-c', 'user.name=CI', '-c', 'user.email=ci@example.com', *args], cwd=self.root, check=True, capture_output=True)

    def write(self, document):
        path = os.path.join(self.root, wire.FILE)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, 'w', encoding='utf-8') as handle:
            json.dump(document, handle)

    def run_script(self, *args, acknowledged=None, summary=''):
        if acknowledged is None:
            environment = {**os.environ, 'GITHUB_STEP_SUMMARY': summary}
            return subprocess.run([sys.executable, SCRIPT, *args], cwd=self.root, capture_output=True, text=True, env=environment)
        # The script as CI runs it, with what a test acknowledges in ACKNOWLEDGED.
        run = (f'import importlib.util, sys\n'
               f'spec = importlib.util.spec_from_file_location("wire", {SCRIPT!r})\n'
               f'wire = importlib.util.module_from_spec(spec)\n'
               f'spec.loader.exec_module(wire)\n'
               f'wire.ACKNOWLEDGED.update({acknowledged!r})\n'
               f'sys.exit(wire.main())\n')
        return subprocess.run([sys.executable, '-c', run, *args], cwd=self.root, capture_output=True, text=True)

    def test_passes_where_main_has_no_snapshot(self):
        with open(os.path.join(self.root, 'README.md'), 'w', encoding='utf-8') as handle:
            handle.write('# Althar\n')
        self.git('add', '.')
        self.git('commit', '--quiet', '-m', 'main')
        self.write(thread(literals(*ROLES)))
        passed = self.run_script('--base', 'HEAD')
        self.assertEqual(passed.returncode, 0)
        self.assertIn('HEAD has no packages/contracts/api.schema.json yet', passed.stdout)

    def test_refuses_a_break_against_main_unless_api_version_goes_up(self):
        self.write(thread(literals(*ROLES)))
        self.git('add', '.')
        self.git('commit', '--quiet', '-m', 'main')
        self.assertEqual(self.run_script('--base', 'HEAD').returncode, 0)
        self.write(thread(literals(*ROLES, 'compacted')))
        refused = self.run_script('--base', 'HEAD')
        self.assertEqual(refused.returncode, 1)
        self.assertIn('::error file=packages/contracts/api.schema.json,title=GetThread::GetThread: an older desktop or phone fails to read its answer '
                      'at items[kind=notice].content.role, in NoticeItem: "compacted" is new there', refused.stdout)
        self.assertIn('raise API_VERSION', refused.stdout)
        raised = thread(literals(*ROLES, 'compacted'))
        raised['apiVersion'] = 2
        self.write(raised)
        passed = self.run_script('--base', 'HEAD')
        self.assertEqual(passed.returncode, 0)
        self.assertIn('::warning file=packages/contracts/api.schema.json,title=GetThread::', passed.stdout)
        self.assertIn('API_VERSION goes from 1 to 2 here', passed.stdout)

    def test_refuses_a_newer_clients_break_on_an_older_workspace_unless_api_version_goes_up(self):
        self.write(thread(literals(*ROLES, 'compacted')))
        self.git('add', '.')
        self.git('commit', '--quiet', '-m', 'main')
        self.write(thread(literals(*ROLES)))
        refused = self.run_script('--base', 'HEAD')
        self.assertEqual(refused.returncode, 1)
        self.assertIn('GetThread: a newer desktop or phone fails to read its answer from an older workspace '
                      'at items[kind=notice].content.role, in NoticeItem: "compacted" is gone there', refused.stdout)
        raised = thread(literals(*ROLES))
        raised['apiVersion'] = 2
        self.write(raised)
        self.assertEqual(self.run_script('--base', 'HEAD').returncode, 0)

    def test_passes_an_acknowledged_change_with_a_notice_and_why(self):
        self.write(snapshot(SetThing=call(socket=True)))
        self.git('add', '.')
        self.git('commit', '--quiet', '-m', 'main')
        self.write(snapshot(SetThing=call(socket=False)))
        passed = self.run_script('--base', 'HEAD', acknowledged=FIXTURE)
        self.assertEqual(passed.returncode, 0)
        self.assertIn("::notice file=packages/contracts/api.schema.json,title=SetThing::SetThing: a socket can't make it now", passed.stdout)
        self.assertIn('It passes: no socket could ever make it', passed.stdout)
        self.assertNotIn('::error', passed.stdout)
        # Unacknowledged, as the script stands, it is refused.
        refused = self.run_script('--base', 'HEAD')
        self.assertEqual(refused.returncode, 1)
        self.assertIn("::error file=packages/contracts/api.schema.json,title=SetThing::SetThing: a socket can't make it now", refused.stdout)

    def test_warns_of_api_version_raised_with_no_break(self):
        self.write(thread(literals(*ROLES)))
        self.git('add', '.')
        self.git('commit', '--quiet', '-m', 'main')
        raised = thread(literals(*ROLES))
        raised['apiVersion'] = 2
        self.write(raised)
        passed = self.run_script('--base', 'HEAD')
        self.assertEqual(passed.returncode, 0)
        self.assertIn('::warning file=packages/contracts/api.schema.json,title=API_VERSION::API_VERSION goes from 1 to 2 here, '
                      'though no change to the wire breaks a client of another release', passed.stdout)

    def test_refuses_api_version_falling(self):
        higher = thread(literals(*ROLES))
        higher['apiVersion'] = 2
        before = os.path.join(self.root, 'before.json')
        with open(before, 'w', encoding='utf-8') as handle:
            json.dump(higher, handle)
        self.write(thread(literals(*ROLES)))
        fell = self.run_script('--before', before)
        self.assertEqual(fell.returncode, 1)
        self.assertIn('API_VERSION falls from 2 to 1 here: it only goes up.', fell.stdout)

    def test_says_what_to_compare_with_where_it_is_told_nothing(self):
        told = self.run_script()
        self.assertEqual(told.returncode, 2)
        self.assertIn('say what to compare with: --base REV or --before FILE', told.stderr)

    def test_refuses_a_tree_whose_snapshot_is_gone(self):
        before = os.path.join(self.root, 'before.json')
        with open(before, 'w', encoding='utf-8') as handle:
            json.dump(thread(literals(*ROLES)), handle)
        gone = self.run_script('--before', before)
        self.assertEqual(gone.returncode, 1)
        self.assertEqual(gone.stdout, '::error file=packages/contracts/api.schema.json,title=The wire::packages/contracts/api.schema.json '
                                      'is gone: write it with `bun run snapshot` in packages/contracts.\n')

    def test_says_on_the_jobs_summary_what_it_found(self):
        before = os.path.join(self.root, 'before.json')
        with open(before, 'w', encoding='utf-8') as handle:
            json.dump(thread(literals(*ROLES)), handle)
        self.write(thread(literals(*ROLES, 'compacted')))
        summary = os.path.join(self.root, 'summary.md')
        self.assertEqual(self.run_script('--before', before, summary=summary).returncode, 1)
        with open(summary, encoding='utf-8') as handle:
            said = handle.read()
        self.assertTrue(said.startswith('### The wire\n\nThese break a client of another release.'), said)
        self.assertIn('- GetThread: an older desktop or phone fails to read its answer at items[kind=notice].content.role', said)


if __name__ == '__main__':
    unittest.main()
