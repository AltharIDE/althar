// How late a wait of 16 ms ends on this Mac, by what it waits on: what the driver's hand is worth there (`sampled`,
// .github/workflows/native-budget.yml). An app with a window, as Althar is, whose main thread hears it as Althar's does.
//
//   clang -fobjc-arc -framework AppKit timers.m -o timers && ./timers
#import <AppKit/AppKit.h>
#import <mach/mach_time.h>

static const int TIMES = 120;
static const uint64_t EVERY = 16 * NSEC_PER_MSEC;

static uint64_t now(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }

static int byTime(const void *a, const void *b) {
  double one = *(const double *)a, other = *(const double *)b;
  return (one > other) - (one < other);
}

// `wait` calls what it is given once `due` has come, on whichever thread; the main thread is told from there.
static void measure(NSString *name, void (^wait)(uint64_t due, dispatch_block_t then), dispatch_block_t over) {
  __block double *late = calloc(TIMES, sizeof(double));
  __block int n = 0;
  __block void (^next)(void) = nil;
  uint64_t began = now();
  next = ^{
    uint64_t due = began + EVERY * (n + 1);
    wait(due, ^{
      dispatch_async(dispatch_get_main_queue(), ^{
        late[n++] = (double)(now() - due) / NSEC_PER_MSEC;
        if (n < TIMES) return next();
        qsort(late, TIMES, sizeof(double), byTime);
        printf("%-44s late by %.1f ms at the median, %.1f at 9 in 10, %.1f at most\n", name.UTF8String, late[TIMES / 2],
               late[TIMES * 9 / 10], late[TIMES - 1]);
        fflush(stdout);
        next = nil;
        over();
      });
    });
  };
  next();
}

int main(void) {
  @autoreleasepool {
    NSApplication *app = NSApplication.sharedApplication;
    [app setActivationPolicy:NSApplicationActivationPolicyRegular];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(40, 40, 400, 300)
                                                   styleMask:NSWindowStyleMaskTitled
                                                     backing:NSBackingStoreBuffered
                                                       defer:NO];
    [window orderFrontRegardless];
    void (^timer)(uint64_t, dispatch_block_t) = ^(uint64_t due, dispatch_block_t then) {
      uint64_t at = now();
      dispatch_after(dispatch_time(DISPATCH_TIME_NOW, due > at ? (int64_t)(due - at) : 0),
                     dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_HIGH, 0), then);
    };
    void (^strict)(uint64_t, dispatch_block_t) = ^(uint64_t due, dispatch_block_t then) {
      uint64_t at = now();
      __block dispatch_source_t source = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, DISPATCH_TIMER_STRICT,
                                                                dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_HIGH, 0));
      dispatch_source_set_timer(source, dispatch_time(DISPATCH_TIME_NOW, due > at ? (int64_t)(due - at) : 0),
                                DISPATCH_TIME_FOREVER, 0);
      dispatch_source_set_event_handler(source, ^{
        dispatch_source_cancel(source);
        source = nil;
        then();
      });
      dispatch_resume(source);
    };
    void (^spin)(uint64_t, dispatch_block_t) = ^(uint64_t due, dispatch_block_t then) {
      [NSThread detachNewThreadWithBlock:^{
        while (now() < due) {
        }
        then();
      }];
    };
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
      printf("the app is %s\n", app.isActive ? "active" : "not active");
      measure(@"dispatch_after, as GPUI's timer", timer, ^{
        measure(@"a strict timer", strict, ^{
          measure(@"a thread that spins", spin, ^{
            id<NSObject> kept = [NSProcessInfo.processInfo
                beginActivityWithOptions:NSActivityUserInitiated | NSActivityLatencyCritical
                                  reason:@"timed"];
            measure(@"dispatch_after, its timing said to matter", timer, ^{
              [NSProcessInfo.processInfo endActivity:kept];
              [app activateIgnoringOtherApps:YES];
              dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
                printf("then %s\n", app.isActive ? "active" : "not active");
                measure(@"dispatch_after, once brought to the front", timer, ^{
                  exit(0);
                });
              });
            });
          });
        });
      });
    });
    [app run];
  }
}
