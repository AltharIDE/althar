// What a person sees of an app and when, from outside it, for feel.ts: does something at the display as a hand does it (a
// key, a click, the wheel, a drag, the window's edge), and says when what is on the display changed after it. It knows
// nothing of the app, so two are timed alike: it looks at the display every EVERY ms, as DAMAGE, asked to say when there is
// something to see, leaves out half of what a software Vulkan presents. X11 alone, with XTEST and MIT-SHM (Xvfb has both).
//
//   seen X Y WIDTH HEIGHT    then a line of stdin each time, answered by one of JSON:
//   key NAME… | type EVERY_MS LETTERS X Y WIDTH HEIGHT | click X Y | wheel NOTCHES EVERY_MS X Y | drag X Y X Y MS | size WINDOW W H W H MS | wait MS |
//   send NAME… | watch MS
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

static Display *display;
static int X, Y, W, H;
static XImage *image;
static unsigned *kept[MOST], *before;
static double at[MOST];
static int count, over, typed;
static double letters[64];

static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static void look(unsigned *into) {
  XShmGetImage(display, DefaultRootWindow(display), image, X, Y, AllPlanes);
  if (into) memcpy(into, image->data, (size_t)W * H * 4);
}

static int differs(const unsigned *a, const unsigned *b, int enough) {
  int found = 0;
  for (int i = 0; i < W * H && found < enough; i++) found += ((a[i] ^ b[i]) & 0xffffff) != 0;
  return found;
}

// Whether two differ within a part of the box.
static int within(const unsigned *a, const unsigned *b, int x, int y, int w, int h) {
  for (int row = y; row < y + h && row < H; row++)
    for (int i = row * W + x; i < row * W + x + w && i < (row + 1) * W; i++)
      if ((a[i] ^ b[i]) & 0xffffff) return 1;
  return 0;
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
  int first = -1, whole = -1;
  for (int i = 0; i < count && first < 0; i++)
    if (differs(kept[i], before, MOST_CARET + 1) > MOST_CARET) first = i;
  for (int i = 0; i < count && whole < 0; i++)
    if (differs(kept[i], kept[count - 1], W * H / 200 + 1) <= W * H / 200) whole = i;
  printf("{\"first\":");
  first < 0 ? printf("null") : printf("%.2f", at[first]);
  printf(",\"whole\":");
  whole < 0 ? printf("null") : printf("%.2f", at[whole]);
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
  Window root = DefaultRootWindow(display);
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
    } else if (sscanf(line, "click %d %d", &a, &b) == 2) {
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
      double t = now(), since = count ? began + at[count - 1] : began;
      if (t > began + 15000 || (count ? t - since > QUIET && t >= (last < since ? last : since) + QUIET : t > last)) break;
      usleep(300);
    }
    // Escape puts what is dragged back, so nothing comes of the drag.
    if (!strncmp(line, "drag", 4)) key("Escape"), XTestFakeButtonEvent(display, 1, False, 0), XFlush(display);
    said();
  }
  return 0;
}
