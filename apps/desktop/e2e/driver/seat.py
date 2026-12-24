"""A keyboard and a pointer that stay plugged in, on a headless Wayland session, which has none of its own: without a
keyboard a compositor gives no window the keys. By the wlroots compositors' virtual ones, spoken to in Wayland's own words,
as nothing on a distribution holds them for longer than one press.

    python3 seat.py serve                    holds them until it is ended, and hears what follows on a socket
    python3 seat.py key ctrl+shift+equal     a chord, by xdotool's names, on a US keyboard
    python3 seat.py down|up shift            one key held, let go
    python3 seat.py type "some words"        letters, one by one
    python3 seat.py to 400 300 1600 1000     the pointer, at a place of the outputs, which are so wide and high in all
    python3 seat.py press|release left|middle|right
    python3 seat.py wheel 3                  notches down, or up where less than nothing
    python3 seat.py compose nihao 5          an input method's words not yet chosen, and where its caret is in them, in bytes
    python3 seat.py commit 你好               the words chosen, in place of those
    python3 seat.py field                    says what the input method was told: whether a field has it, and the words round the caret
    python3 seat.py token                    says one a launch may bring a window forward by, as a launcher gives it
    python3 seat.py wait 60                  milliseconds, between two of these said in one: words may be joined with a comma

It says each once the compositor has taken it.
"""
import json, os, socket, struct, sys, tempfile, time

WHERE = os.path.join(os.environ['XDG_RUNTIME_DIR'], 'althar-seat')
KEYMAP = '''xkb_keymap {
xkb_keycodes { include "evdev+aliases(qwerty)" };
xkb_types { include "complete" };
xkb_compat { include "complete" };
xkb_symbols { include "pc+us+inet(evdev)" };
};'''
# By their places on the keyboard (linux/input-event-codes.h).
ROWS = {2: '1234567890', 16: 'qwertyuiop', 30: 'asdfghjkl', 44: 'zxcvbnm'}
KEYS = {letter: first + at for first, row in ROWS.items() for at, letter in enumerate(row)}
KEYS.update({
    'escape': 1, 'minus': 12, '-': 12, 'equal': 13, '=': 13, 'backspace': 14, 'tab': 15, 'bracketleft': 26, '[': 26, 'bracketright': 27, ']': 27,
    'return': 28, 'enter': 28, 'semicolon': 39, ';': 39, 'apostrophe': 40, "'": 40, 'grave': 41, '`': 41, 'backslash': 43, '\\': 43,
    'comma': 51, ',': 51, 'period': 52, '.': 52, 'slash': 53, '/': 53, 'space': 57, ' ': 57, 'home': 102, 'up': 103, 'prior': 104,
    'left': 105, 'right': 106, 'end': 107, 'down': 108, 'next': 109, 'insert': 110, 'delete': 111,
    **{'f%d' % n: 58 + n for n in range(1, 11)}, 'f11': 87, 'f12': 88,
})
HELD = {'shift': (42, 1), 'ctrl': (29, 4), 'control': (29, 4), 'alt': (56, 8), 'super': (125, 64)}
SHIFTED = dict(zip('!@#$%^&*()_+{}:"~|<>?', "1234567890-=[];'`\\,./"))
BUTTONS = {'left': 272, 'right': 273, 'middle': 274}


class Wayland:
    def __init__(self):
        self.on = socket.socket(socket.AF_UNIX)
        self.on.connect(os.path.join(os.environ['XDG_RUNTIME_DIR'], os.environ['WAYLAND_DISPLAY']))
        self.last, self.read, self.found, self.hears = 1, b'', {}, {}
        self.registry = self.new()
        self.ask(1, 1, 'I', self.registry)
        self.settle()

    def new(self):
        self.last += 1
        return self.last

    def ask(self, thing, what, kinds='', *given, fd=None):
        body = b''
        for kind, one in zip(kinds, given):
            if kind == 's':
                said = one.encode() + b'\0'
                body += struct.pack('=I', len(said)) + said + b'\0' * (-len(said) % 4)
            else:
                body += struct.pack('=' + kind, one)
        head = struct.pack('=II', thing, (len(body) + 8) << 16 | what)
        self.on.sendmsg([head + body], [] if fd is None else [(socket.SOL_SOCKET, socket.SCM_RIGHTS, struct.pack('i', fd))])

    def settle(self):
        done = self.new()
        self.ask(1, 0, 'I', done)
        while True:
            while len(self.read) < 8 or len(self.read) < struct.unpack('=I', self.read[4:8])[0] >> 16:
                more = self.on.recv(65536)
                if not more:
                    raise SystemExit('The compositor has gone')
                self.read += more
            thing, word = struct.unpack('=II', self.read[:8])
            body, self.read = self.read[8:word >> 16], self.read[word >> 16:]
            if thing == done:
                return
            if thing == 1 and word & 0xFFFF == 0:
                raise SystemExit('The compositor refused: %r' % body)
            if thing in self.hears:
                self.hears[thing](word & 0xFFFF, body)
            if thing == self.registry and word & 0xFFFF == 0:
                name, long = struct.unpack('=II', body[:8])
                self.found[body[8:7 + long].decode()] = name

    def bind(self, interface, version=1):
        made = self.new()
        self.ask(self.registry, 0, 'IsII', self.found[interface], interface, version, made)
        return made


class Seat:
    def __init__(self):
        self.way = way = Wayland()
        # A compositor takes what is made in the order it was numbered.
        seat, keyboards, pointers = [
            way.bind(one) for one in ('wl_seat', 'zwp_virtual_keyboard_manager_v1', 'zwlr_virtual_pointer_manager_v1')
        ]
        self.keyboard, self.pointer, self.held = way.new(), way.new(), []
        way.ask(keyboards, 0, 'II', seat, self.keyboard)
        way.ask(pointers, 0, 'II', seat, self.pointer)
        with tempfile.TemporaryFile() as file:
            file.write(KEYMAP.encode() + b'\0')
            file.flush()
            way.ask(self.keyboard, 0, 'II', 1, len(KEYMAP.encode()) + 1, fd=file.fileno())
            way.settle()
        # What an input method is: it is told of the field the person is in, and puts words there.
        self.launches = None
        self.method, self.field, self.done = None, {'has': False, 'words': ''}, 0
        if 'zwp_input_method_manager_v2' in way.found:
            methods = way.bind('zwp_input_method_manager_v2')
            self.method = way.new()
            way.hears[self.method] = self.told
            way.ask(methods, 0, 'II', seat, self.method)
            way.settle()

    def told(self, what, body):
        if what in (0, 1):
            self.field['has'] = what == 0
        elif what == 2:
            long = struct.unpack('=I', body[:4])[0]
            self.field['words'] = body[4:3 + long].decode()
        elif what == 5:
            self.done += 1

    def now(self):
        return int(time.monotonic() * 1000) & 0xFFFFFFFF

    def key(self, name, down):
        name = name.lower()
        self.way.ask(self.keyboard, 1, 'III', self.now(), HELD[name][0] if name in HELD else KEYS[name], int(down))
        if name in HELD:
            self.held = [one for one in self.held if one != name] + ([name] if down else [])
            self.way.ask(self.keyboard, 2, 'IIII', sum({HELD[one][1] for one in self.held}), 0, 0, 0)

    def chord(self, names):
        for name in names:
            self.key(name, True)
        for name in reversed(names):
            self.key(name, False)

    def does(self, words):
        what, *given = words
        if what == 'key':
            self.chord(given[0].split('+'))
        elif what in ('down', 'up'):
            self.key(given[0], what == 'down')
        elif what == 'type':
            for letter in ' '.join(given):
                plain = SHIFTED.get(letter, letter.lower())
                self.chord(['shift', plain] if plain != letter else [plain])
        elif what == 'to':
            x, y, width, height = [round(float(one) * 64) for one in given]
            self.way.ask(self.pointer, 1, 'IIIII', self.now(), max(x, 0), max(y, 0), width, height)
            self.way.ask(self.pointer, 4)
        elif what in ('press', 'release'):
            self.way.ask(self.pointer, 2, 'III', self.now(), BUTTONS[given[0] if given else 'left'], int(what == 'press'))
            self.way.ask(self.pointer, 4)
        elif what == 'wheel':
            notches = int(given[0])
            self.way.ask(self.pointer, 5, 'I', 0)
            self.way.ask(self.pointer, 7, 'IIii', self.now(), 0, notches * 15 * 256, notches)
            self.way.ask(self.pointer, 4)
        elif what == 'compose':
            self.way.ask(self.method, 1, 'sii', given[0], int(given[1]), int(given[1]))
            self.way.ask(self.method, 3, 'I', self.done)
        elif what == 'commit':
            self.way.ask(self.method, 0, 's', given[0])
            self.way.ask(self.method, 3, 'I', self.done)
        elif what == 'field':
            self.way.settle()
            return '%s %s' % ('in' if self.field['has'] else 'out', self.field['words'])
        elif what == 'token':
            if self.launches is None:
                self.launches = self.way.bind('xdg_activation_v1')
            token, said = self.way.new(), []
            self.way.hears[token] = lambda what, body: said.append(body[4:3 + struct.unpack('=I', body[:4])[0]].decode())
            self.way.ask(self.launches, 1, 'I', token)
            self.way.ask(token, 3)
            while not said:
                self.way.settle()
            return said[0]
        elif what == 'wait':
            time.sleep(float(given[0]) / 1000)
        else:
            raise ValueError('No %s' % what)
        self.way.settle()


def serve():
    seat = Seat()
    if os.path.exists(WHERE):
        os.unlink(WHERE)
    hears = socket.socket(socket.AF_UNIX)
    hears.bind(WHERE)
    hears.listen()
    print('ready', flush=True)
    while True:
        asked, _ = hears.accept()
        try:
            said = [seat.does(words) for words in json.loads(asked.recv(65536))]
            asked.sendall(('ok' + ''.join('\n' + one for one in said if one)).encode())
        except (ValueError, KeyError, IndexError) as why:
            asked.sendall(repr(why).encode())
        asked.close()


if sys.argv[1:] == ['serve']:
    serve()
else:
    says = socket.socket(socket.AF_UNIX)
    says.connect(WHERE)
    groups, words = [[]], sys.argv[1:]
    for word in words:
        if word == ',':
            groups.append([])
        else:
            groups[-1].append(word)
    says.sendall(json.dumps(groups).encode())
    said = says.recv(65536).decode()
    if not said.startswith('ok'):
        sys.exit(said or 'The seat has gone')
    if len(said) > 3:
        print(said[3:])
