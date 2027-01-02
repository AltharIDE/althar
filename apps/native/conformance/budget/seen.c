// What a person sees of an app and when, from outside it, for feel.ts: does something at the display as a hand does it (a
// key, a click, the wheel, a drag, the window's edge), and says when what is on the display changed after it. It knows
// nothing of the app, so two are timed alike: it looks at the display every EVERY ms, as DAMAGE, asked to say when there is
// something to see, leaves out half of what a software Vulkan presents. X11 alone, with XTEST and MIT-SHM (Xvfb has both).
//
//   seen X Y WIDTH HEIGHT    then a line of stdin each time, answered by one of JSON:
//   key NAME… | type EVERY_MS LETTERS X Y WIDTH HEIGHT | click X Y | wheel NOTCHES EVERY_MS X Y | drag X Y X Y MS | size WINDOW W H W H MS | wait MS |
//   send NAME… | watch MS | still MS | hold X Y X Y | drop
//
// `still` leaves out from then on what moves by itself: each part of the box, TILE px a side, that changed in so long with
// nothing done; `last` then says when what is left last changed. `hold` presses at X Y, waits, and moves to the other in one
// go, holding it, and `drop` lets it go where it is. A click may name what is pressed, `click X Y X Y WIDTH HEIGHT`: `apart` is the first change outside it, as a
// button's own look as it is pressed isn't what it does.
//
// Each ends once nothing changed for QUIET ms, but the last two: keys sent and left to do what they do, and so long watched. `first` is when the box first changed after the act began, `whole` when it first
// was as it stayed, but for one pixel in 200, and `frames` when each change showed, in ms from the act's start. A press's
// first change counts where MOST_CARET pixels changed: less is a caret's blink. Letters typed are each timed to the change
// after it in the field at X Y, in `letters`, the next kept back until it showed: typed on, a caret doesn't blink.
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/XShm.h>
#include <X11/keysym.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ipc.h>
#include <sys/shm.h>
#include <time.h>
#include <unistd.h>

// Its library is there wherever an app with a page runs; its header often isn't.
extern int XTestFakeKeyEvent(Display *, unsigned, Bool, unsigned long);
extern int XTestFakeButtonEvent(Display *, unsigned, Bool, unsigned long);
extern int XTestFakeMotionEvent(Display *, int, int, int, unsigned long);

#define MOST 900
#define EVERY 3.
#define QUIET 350.
#define MOST_CARET 45
#define TILE 16
#define SHADES 4
// How long an act is watched at most: where what goes on by itself is left out, no longer than an answer's own motion.
#define LONGEST 15000.
#define LONGEST_BESIDE 2500.
#define GOES_ON 700.
// How long nothing changes before an act is over there: a screen that takes long to draw comes after what the press itself showed.
#define QUIET_BESIDE 900.
#define ACROSS ((W + TILE - 1) / TILE)

static Display *display;
static int X, Y, W, H;
static XImage *image;
static unsigned *kept[MOST], *before;
static double at[MOST];
static int count, over, typed;
static char *moves;
static int part[4];
static double longest = LONGEST;
static double letters[64];

static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static void look(unsigned *into) {
  XShmGetImage(display, DefaultRootWindow(display), image, X, Y, AllPlanes);
  for (int row = 0; moves && row < H; row++)
    for (int tile = 0; tile < ACROSS; tile++)
      if (moves[row / TILE * ACROSS + tile])
        memset((unsigned *)image->data + row * W + tile * TILE, 0, 4 * (size_t)(W - tile * TILE < TILE ? W - tile * TILE : TILE));
  if (into) memcpy(into, image->data, (size_t)W * H * 4);
}

// Whether two pixels are other than each other to an eye: a light that drifts moves most of a page by a shade or two.
static int other(unsigned a, unsigned b) {
  if (a == b) return 0;
  for (int shift = 0; shift < 24; shift += 8)
    if (abs((int)(a >> shift & 255) - (int)(b >> shift & 255)) > SHADES) return 1;
  return 0;
}

static int differs(const unsigned *a, const unsigned *b, int enough) {
  int found = 0;
  for (int i = 0; i < W * H && found < enough; i++) found += other(a[i], b[i]);
  return found;
}

// Whether two differ within a part of the box.
static int within(const unsigned *a, const unsigned *b, int x, int y, int w, int h) {
  for (int row = y; row < y + h && row < H; row++)
    for (int i = row * W + x; i < row * W + x + w && i < (row + 1) * W; i++)
      if ((a[i] ^ b[i]) & 0xffffff) return 1;
  return 0;
}

// Marks each part of the box that differs between two.
static void moving(const unsigned *a, const unsigned *b) {
  for (int i = 0; i < W * H; i++)
    if (other(a[i], b[i])) moves[i / W / TILE * ACROSS + i % W / TILE] = 1;
}

// Whether more than a caret's worth differs outside what was pressed.
static int beside(const unsigned *a, const unsigned *b) {
  int found = 0;
  for (int i = 0; i < W * H && found <= MOST_CARET; i++) {
    int x = i % W, y = i / W;
    if (x >= part[0] && x < part[0] + part[2] && y >= part[1] && y < part[1] + part[3]) continue;
    found += other(a[i], b[i]);
  }
  return found > MOST_CARET;
}

// Keeps the box as it is now, where it isn't as it was.
static void keep(double began) {
  static double looked;
  if (now() - looked < EVERY) return;
  looked = now();
  look(NULL);
  if (!memcmp(image->data, count ? kept[count - 1] : before, (size_t)W * H * 4)) return;
  if (count == MOST) {
    over = 1;
    return;
  }
  if (!kept[count]) kept[count] = malloc((size_t)W * H * 4);
  memcpy(kept[count], image->data, (size_t)W * H * 4);
  at[count++] = looked - began;
}

static void until(double began, double end) {
  while (now() < end) {
    keep(began);
    usleep(300);
  }
}

static void key(const char *name) {
  KeySym sym = XStringToKeysym(name);
  KeyCode code = XKeysymToKeycode(display, sym);
  if (!code) {
    fprintf(stderr, "seen: no key %s\n", name);
    exit(1);
  }
  int shifted = XKeycodeToKeysym(display, code, 0) != sym;
  KeyCode shift = XKeysymToKeycode(display, XK_Shift_L);
  if (shifted) XTestFakeKeyEvent(display, shift, True, 0);
  XTestFakeKeyEvent(display, code, True, 0);
  XTestFakeKeyEvent(display, code, False, 0);
  if (shifted) XTestFakeKeyEvent(display, shift, False, 0);
}

static void said(void) {
  int first = -1, whole = -1, apart = -1, last = -1;
  for (int i = 0; i < count && apart < 0; i++)
    if (beside(kept[i], before)) apart = i;
  // What still moves as the watch ends goes on by itself: it isn't the answer's last.
  if (moves && count && at[count - 1] > longest - 100) {
    char *before_it = moves;
    moves = calloc((size_t)ACROSS * ((H + TILE - 1) / TILE), 1);
    for (int i = 1; i < count; i++)
      if (at[i] > longest - GOES_ON) moving(kept[i], kept[i - 1]);
    for (int i = 0; i <= count; i++) {
      unsigned *one = i < count ? kept[i] : before;
      for (int j = 0; j < W * H; j++)
        if (moves[j / W / TILE * ACROSS + j % W / TILE]) one[j] = 0;
    }
    free(moves);
    moves = before_it;
  }
  for (int i = count - 1; i >= 0 && last < 0; i--)
    if (differs(kept[i], i ? kept[i - 1] : before, MOST_CARET + 1) > MOST_CARET) last = i;
  for (int i = 0; i < count && first < 0; i++)
    if (differs(kept[i], before, MOST_CARET + 1) > MOST_CARET) first = i;
  for (int i = 0; i < count && whole < 0; i++)
    if (differs(kept[i], kept[count - 1], W * H / 200 + 1) <= W * H / 200) whole = i;
  printf("{\"first\":");
  first < 0 ? printf("null") : printf("%.2f", at[first]);
  printf(",\"whole\":");
  whole < 0 ? printf("null") : printf("%.2f", at[whole]);
  printf(",\"apart\":");
  apart < 0 ? printf("null") : printf("%.2f", at[apart]);
  printf(",\"last\":");
  last < 0 ? printf("null") : printf("%.2f", at[last]);
  printf(",\"over\":%s,\"frames\":[", over ? "true" : "false");
  for (int i = 0; i < count; i++) printf("%s%.2f", i ? "," : "", at[i]);
  printf("],\"letters\":[");
  for (int i = 0; i < typed; i++) printf("%s%.2f", i ? "," : "", letters[i]);
  printf("]}\n");
  fflush(stdout);
}

int main(int argc, char **argv) {
  display = XOpenDisplay(NULL);
  if (!display || argc < 5 || !XShmQueryExtension(display)) {
    fprintf(stderr, "seen X Y WIDTH HEIGHT, on a display with MIT-SHM of 32 bits a pixel\n");
    return 1;
  }
  X = atoi(argv[1]), Y = atoi(argv[2]), W = atoi(argv[3]), H = atoi(argv[4]);
  XShmSegmentInfo shared;
  image = XShmCreateImage(display, DefaultVisual(display, 0), DefaultDepth(display, 0), ZPixmap, NULL, &shared, W, H);
  if (image->bits_per_pixel != 32 || image->bytes_per_line != W * 4) {
    fprintf(stderr, "seen: not 32 bits a pixel\n");
    return 1;
  }
  shared.shmid = shmget(IPC_PRIVATE, (size_t)image->bytes_per_line * H, IPC_CREAT | 0600);
  shared.shmaddr = image->data = shmat(shared.shmid, NULL, 0);
  shared.readOnly = False;
  XShmAttach(display, &shared);
  XSync(display, False);
  shmctl(shared.shmid, IPC_RMID, NULL);
  before = malloc((size_t)W * H * 4);
  char line[512];
  while (fgets(line, sizeof line, stdin)) {
    XSync(display, False);
    look(before);
    count = over = typed = 0;
    memset(part, 0, sizeof part);
    double began = now(), last = began + 1500;
    int a, b, c, d;
    double ms;
    unsigned long window;
    char text[64];
    int ends = !strncmp(line, "send ", 5) || !strncmp(line, "watch ", 6);
    if (!strncmp(line, "key ", 4) || !strncmp(line, "send ", 5)) {
      for (char *name = strtok(strchr(line, ' '), " \n"); name; name = strtok(NULL, " \n")) {
        // `ctrl+k`: held with it.
        int held = !strncmp(name, "ctrl+", 5);
        KeyCode control = XKeysymToKeycode(display, XK_Control_L);
        if (held) XTestFakeKeyEvent(display, control, True, 0);
        key(held ? name + 5 : name);
        if (held) XTestFakeKeyEvent(display, control, False, 0);
      }
      XFlush(display);
    } else if (sscanf(line, "type %lf %63s %d %d %d %d", &ms, text, &a, &b, &c, &d) == 6) {
      for (char *letter = text; *letter; letter++) {
        char name[2] = {*letter, 0};
        int had = count;
        double pressed = now();
        key(name);
        XFlush(display);
        const unsigned *was = had ? kept[had - 1] : before;
        int shown = had;
        while (now() < pressed + 1000 && !(shown < count && within(kept[shown], was, a, b, c, d))) {
          if (shown < count) shown++;
          else until(began, now() + 0.3);
        }
        letters[typed++] = (shown < count ? at[shown] + began : now()) - pressed;
        if (letter[1]) until(began, pressed + ms);
      }
      last = now();
    } else if (sscanf(line, "still %lf", &ms) == 1) {
      free(moves);
      moves = NULL;
      look(before);
      until(began, began + ms);
      char *none = calloc((size_t)ACROSS * ((H + TILE - 1) / TILE), 1);
      moves = none;
      for (int i = 0; i < count; i++) moving(kept[i], i ? kept[i - 1] : before);
      // And beside it, as what drifts is a moment later.
      int down = (H + TILE - 1) / TILE;
      char *wide = calloc((size_t)ACROSS * down, 1);
      for (int i = 0; i < ACROSS * down; i++)
        for (int y = -1; y <= 1; y++)
          for (int x = -1; x <= 1; x++) {
            int row = i / ACROSS + y, tile = i % ACROSS + x;
            if (row >= 0 && row < down && tile >= 0 && tile < ACROSS && moves[row * ACROSS + tile]) wide[i] = 1;
          }
      free(moves);
      moves = wide;
      ends = 1;
      longest = LONGEST_BESIDE;
    } else if (sscanf(line, "hold %d %d %d %d", &a, &b, &c, &d) == 4) {
      XTestFakeMotionEvent(display, -1, a, b, 0);
      XTestFakeButtonEvent(display, 1, True, 0);
      XFlush(display);
      until(began, began + 400);
      look(before);
      count = 0;
      // In a few steps, as a hand's: one is less than a drag's least.
      began = now();
      for (int i = 1; i <= 4; i++) XTestFakeMotionEvent(display, -1, a + (c - a) * i / 4, b + (d - b) * i / 4, 0);
      XFlush(display);
      last = began + 1500;
    } else if (!strncmp(line, "drop", 4)) {
      began = now();
      XTestFakeButtonEvent(display, 1, False, 0);
      XFlush(display);
      last = began + 1500;
    } else if (sscanf(line, "click %d %d %d %d %d %d", &a, &b, &part[0], &part[1], &part[2], &part[3]) >= 2) {
      XTestFakeMotionEvent(display, -1, a, b, 0);
      XFlush(display);
      until(began, began + 400);
      // What hovering showed isn't the press's.
      look(before);
      count = 0;
      XTestFakeButtonEvent(display, 1, True, 0);
      began = now();
      XTestFakeButtonEvent(display, 1, False, 0);
      XFlush(display);
      last = began + 1500;
    } else if (sscanf(line, "wheel %d %lf %d %d", &a, &ms, &b, &c) == 4) {
      XTestFakeMotionEvent(display, -1, b, c, 0);
      XFlush(display);
      until(began, began + 300);
      look(before);
      count = 0;
      began = now();
      for (int i = 0; i < abs(a); i++) {
        XTestFakeButtonEvent(display, a < 0 ? 4 : 5, True, 0);
        XTestFakeButtonEvent(display, a < 0 ? 4 : 5, False, 0);
        XFlush(display);
        until(began, began + (i + 1) * ms);
      }
      last = now();
    } else if (sscanf(line, "drag %d %d %d %d %lf", &a, &b, &c, &d, &ms) == 5) {
      XTestFakeMotionEvent(display, -1, a, b, 0);
      XTestFakeButtonEvent(display, 1, True, 0);
      XFlush(display);
      until(began, began + 300);
      look(before);
      count = 0;
      began = now();
      for (double t = 0; t < ms; t = now() - began) {
        XTestFakeMotionEvent(display, -1, a + (c - a) * t / ms, b + (d - b) * t / ms, 0);
        XFlush(display);
        until(began, now() + 8);
      }
      last = now();
    } else if (sscanf(line, "size %lu %d %d %d %d %lf", &window, &a, &b, &c, &d, &ms) == 6) {
      for (double t = 0; t < ms; t = now() - began) {
        XResizeWindow(display, window, a + (c - a) * t / ms, b + (d - b) * t / ms);
        XFlush(display);
        until(began, now() + 16);
      }
      XResizeWindow(display, window, c, d);
      XFlush(display);
      last = now();
    } else if (sscanf(line, "wait %lf", &ms) == 1 || sscanf(line, "watch %lf", &ms) == 1) {
      until(began, began + ms);
      last = now();
    } else {
      fprintf(stderr, "seen: not %s", line);
      return 1;
    }
    // Until it stays: a second and a half for the first change, then a quiet while after each.
    while (!ends) {
      keep(began);
      double t = now(), since = count ? began + at[count - 1] : began, quiet = moves ? QUIET_BESIDE : QUIET;
      if (t > began + longest || (count ? t - since > quiet && t >= (last < since ? last : since) + quiet : t > last)) break;
      usleep(300);
    }
    // Escape puts what is dragged back, so nothing comes of the drag.
    if (!strncmp(line, "drag", 4)) key("Escape"), XTestFakeButtonEvent(display, 1, False, 0), XFlush(display);
    said();
  }
  return 0;
}
