"""A pointer and a keyboard, US English, on a Wayland desktop that has neither, for as long as this runs. Sway moves the
pointer by its own commands once the seat has one; the keyboard presses what this is asked, a chord or words a line, over the
socket `hand` beside the display's.

    waylandHand.py                       holds them
    waylandHand.py key ctrl+a Return     asks the one that does: X's names, one chord after another
    waylandHand.py type 'Some words'
    waylandHand.py token                 says one a launch may bring a window forward by, as a launcher gives it

It speaks the protocols itself (wlr-virtual-pointer-unstable-v1, virtual-keyboard-unstable-v1, xdg-activation-v1)."""

import ctypes
import os
import queue
import socket
import struct
import sys
import threading
import time

ROOM = os.environ["XDG_RUNTIME_DIR"]
ASKED_AT = os.path.join(ROOM, "hand")

if len(sys.argv) > 1:
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as asked:
        asked.connect(ASKED_AT)
        asked.sendall("\0".join(sys.argv[1:]).encode())
        asked.shutdown(socket.SHUT_WR)
        said = asked.recv(4096).decode()
        print(said)
        sys.exit(0 if said else 1)

# Each key's code as Linux numbers it, by what it writes, alone and with Shift.
ROWS = [
    (2, "1234567890-=", "!@#$%^&*()_+"),
    (16, "qwertyuiop[]", "QWERTYUIOP{}"),
    (30, "asdfghjkl;'`", 'ASDFGHJKL:"~'),
    (43, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
    (57, " ", " "),
]
LETTERS = {}
for first, alone, shifted in ROWS:
    for at, (one, other) in enumerate(zip(alone, shifted)):
        LETTERS.setdefault(one, (first + at, False))
        LETTERS.setdefault(other, (first + at, True))
NAMED = {"Escape": 1, "BackSpace": 14, "Tab": 15, "Return": 28, "Home": 102, "Up": 103, "Left": 105, "Right": 106}
NAMED |= {"End": 107, "Down": 108, "Delete": 111}
# Each modifier's key, and its bit in the keymap.
HELD = {"shift": (42, 1), "ctrl": (29, 4), "alt": (56, 8)}

# Its objects, numbered in the order they are made, as the protocol has it.
DISPLAY, REGISTRY, SAID_ALL, SEAT, POINTERS, POINTER, KEYBOARDS, KEYBOARD, TOKENS = range(1, 10)
wire = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
wire.connect(os.path.join(ROOM, os.environ["WAYLAND_DISPLAY"]))


def asks(of, opcode, *words, fd=None):
    body = b"".join(word if isinstance(word, bytes) else struct.pack("=I", word) for word in words)
    message = struct.pack("=II", of, (8 + len(body)) << 16 | opcode) + body
    if fd is None:
        wire.sendall(message)
    else:
        socket.send_fds(wire, [message], [fd])


def string(said):
    said += b"\0"
    return struct.pack("=I", len(said)) + said + b"\0" * (-len(said) % 4)


def keymap():
    xkb = ctypes.CDLL("libxkbcommon.so.0")
    for name in ("xkb_context_new", "xkb_keymap_new_from_names", "xkb_keymap_get_as_string"):
        getattr(xkb, name).restype = ctypes.c_void_p
    names = (ctypes.c_char_p * 5)(b"evdev", b"pc105", b"us", None, None)
    made = xkb.xkb_keymap_new_from_names(ctypes.c_void_p(xkb.xkb_context_new(0)), names, 0)
    said = xkb.xkb_keymap_get_as_string(ctypes.c_void_p(made), 1)
    return ctypes.string_at(said) + b"\0"


def now():
    return time.monotonic_ns() // 1_000_000 & 0xFFFFFFFF


def press(code, held):
    for key, _ in (HELD[one] for one in held):
        asks(KEYBOARD, 1, now(), key, 1)
    asks(KEYBOARD, 2, sum(bit for _, bit in (HELD[one] for one in held)), 0, 0, 0)
    for down in (1, 0):
        asks(KEYBOARD, 1, now(), code, down)
        time.sleep(0.008)
    for key, _ in (HELD[one] for one in held):
        asks(KEYBOARD, 1, now(), key, 0)
    asks(KEYBOARD, 2, 0, 0, 0, 0)


tokens = queue.Queue()


def token(made=iter(range(TOKENS + 1, 1 << 16))):
    one = next(made)
    asks(TOKENS, 1, one)
    asks(one, 3)
    return tokens.get(timeout=5)


def presses():
    """Hears what is asked of the keyboard, from the moment it is there."""
    if os.path.exists(ASKED_AT):
        os.unlink(ASKED_AT)
    hearing = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    hearing.bind(ASKED_AT)
    hearing.listen()
    while True:
        asked, _ = hearing.accept()
        with asked:
            said = b""
            while more := asked.recv(65536):
                said += more
            does, *what = said.decode().split("\0")
            answer = "done"
            if does == "token":
                answer = token()
            elif does == "type":
                for letter in what[0]:
                    code, shifted = LETTERS[letter]
                    press(code, ["shift"] if shifted else [])
            else:
                for chord in what:
                    *held, key = chord.split("+")
                    press(NAMED[key] if key in NAMED else LETTERS[key][0], held)
                    time.sleep(0.04)
            asked.sendall(answer.encode())


def bind(name, interface, version, new):
    asks(REGISTRY, 0, name, string(interface), version, new)


asks(DISPLAY, 1, REGISTRY)
# And to be told once it has said all it has.
asks(DISPLAY, 0, SAID_ALL)
heard, has = b"", {}
while more := wire.recv(65536):
    heard += more
    while len(heard) >= 8:
        of, second = struct.unpack_from("=II", heard)
        size, opcode = second >> 16, second & 0xFFFF
        if len(heard) < size:
            break
        body, heard = heard[8:size], heard[size:]
        if of == REGISTRY and opcode == 0:
            name, length = struct.unpack_from("=II", body)
            has[body[8 : 8 + length - 1]] = name
        elif of == DISPLAY and opcode == 0:
            sys.exit(f"The display refused it: {body[12:].decode(errors='replace')}")
        elif of > TOKENS:
            tokens.put(body[4 : 4 + struct.unpack_from("=I", body)[0] - 1].decode())
        elif of == SAID_ALL:
            bind(has[b"wl_seat"], b"wl_seat", 1, SEAT)
            bind(has[b"zwlr_virtual_pointer_manager_v1"], b"zwlr_virtual_pointer_manager_v1", 1, POINTERS)
            asks(POINTERS, 0, SEAT, POINTER)
            bind(has[b"zwp_virtual_keyboard_manager_v1"], b"zwp_virtual_keyboard_manager_v1", 1, KEYBOARDS)
            asks(KEYBOARDS, 0, SEAT, KEYBOARD)
            bind(has[b"xdg_activation_v1"], b"xdg_activation_v1", 1, TOKENS)
            layout = keymap()
            kept = os.memfd_create("keymap")
            os.write(kept, layout)
            asks(KEYBOARD, 0, 1, len(layout), fd=kept)
            threading.Thread(target=presses, daemon=True).start()
