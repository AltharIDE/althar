// A display that isn't there, at a rate this Mac's own hasn't: a runner's is 60 Hz, and an app paces itself by the display
// its window is on (budget/README.md, "How evenly it moves"). It is made by what CoreGraphics gives a screen shared or
// extended (`CGVirtualDisplay`, in no header of Apple's), put where the menu bar is, so what opens next opens on it, and
// kept until this ends. It says what a display link really ticks at there, which is what counts: no line, no such display.
//
//   clang -fobjc-arc -framework AppKit -framework QuartzCore display.m -o display && ./display 120 1440 900
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>

@interface CGVirtualDisplayMode : NSObject
- (instancetype)initWithWidth:(unsigned int)width height:(unsigned int)height refreshRate:(double)rate;
@end
@interface CGVirtualDisplaySettings : NSObject
@property(retain, nonatomic) NSArray<CGVirtualDisplayMode *> *modes;
@property(nonatomic) unsigned int hiDPI;
@end
@interface CGVirtualDisplayDescriptor : NSObject
@property(retain, nonatomic) dispatch_queue_t queue;
@property(retain, nonatomic) NSString *name;
@property(nonatomic) unsigned int maxPixelsWide, maxPixelsHigh, productID, vendorID, serialNum;
@property(nonatomic) CGSize sizeInMillimeters;
@property(copy, nonatomic) void (^terminationHandler)(id, id);
@end
@interface CGVirtualDisplay : NSObject
- (instancetype)initWithDescriptor:(CGVirtualDisplayDescriptor *)descriptor;
- (BOOL)applySettings:(CGVirtualDisplaySettings *)settings;
@property(readonly, nonatomic) unsigned int displayID;
@end

@interface Ticks : NSObject
@property int count;
@property double first, last;
@end
@implementation Ticks
- (void)tick:(CADisplayLink *)link {
  if (self.count++ == 0) self.first = link.timestamp;
  self.last = link.timestamp;
}
@end

int main(int argc, char **argv) {
  @autoreleasepool {
    double rate = argc > 1 ? atof(argv[1]) : 120;
    unsigned int width = argc > 2 ? atoi(argv[2]) : 1440, height = argc > 3 ? atoi(argv[3]) : 900;
    if (NSClassFromString(@"CGVirtualDisplay") == nil) return fprintf(stderr, "this system makes no display\n"), 1;
    [NSApplication sharedApplication];
    CGVirtualDisplayDescriptor *made = [NSClassFromString(@"CGVirtualDisplayDescriptor") new];
    made.queue = dispatch_get_main_queue();
    made.name = @"Althar's measure";
    made.maxPixelsWide = width * 2;
    made.maxPixelsHigh = height * 2;
    made.sizeInMillimeters = CGSizeMake(width / 5.0, height / 5.0);
    made.productID = 0x1234;
    made.vendorID = 0x3456;
    made.serialNum = 1;
    CGVirtualDisplay *display = [[NSClassFromString(@"CGVirtualDisplay") alloc] initWithDescriptor:made];
    CGVirtualDisplaySettings *settings = [NSClassFromString(@"CGVirtualDisplaySettings") new];
    settings.hiDPI = 1;
    settings.modes = @[ [[NSClassFromString(@"CGVirtualDisplayMode") alloc] initWithWidth:width height:height refreshRate:rate] ];
    if (display == nil || ![display applySettings:settings]) return fprintf(stderr, "no display was made\n"), 1;
    CGDirectDisplayID own = CGMainDisplayID();
    dispatch_after(dispatch_time(0, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
      CGDisplayConfigRef config;
      CGBeginDisplayConfiguration(&config);
      CGConfigureDisplayOrigin(config, display.displayID, 0, 0);
      CGConfigureDisplayOrigin(config, own, (int)width, 0);
      CGError failed = CGCompleteDisplayConfiguration(config, kCGConfigureForSession);
      if (failed != kCGErrorSuccess) fprintf(stderr, "it isn't the main one: %d\n", failed);
    });
    Ticks *ticks = [Ticks new];
    __block CADisplayLink *link;
    dispatch_after(dispatch_time(0, 4 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
      for (NSScreen *screen in NSScreen.screens)
        if ([screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue] == display.displayID) {
          link = [screen displayLinkWithTarget:ticks selector:@selector(tick:)];
          [link addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
        }
    });
    dispatch_after(dispatch_time(0, 7 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
      [link invalidate];
      double hertz = ticks.count > 1 ? (ticks.count - 1) / (ticks.last - ticks.first) : 0;
      if (hertz == 0) {
        fprintf(stderr, "its display link never ticked\n");
        exit(1);
      }
      printf("a display of %u by %u ticks %.1f times a second; %s the main one\n", width, height, hertz,
             CGMainDisplayID() == display.displayID ? "it is" : "it isn't");
      fflush(stdout);
    });
    [NSApp run];
  }
}
