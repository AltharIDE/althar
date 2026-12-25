import { execFileSync, spawn } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { launch } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { macWindow, processOf, secondScreen } from './driver/system'

test.skip(process.platform !== 'darwin', 'a Mac’s')

const SOURCE = `#import <AppKit/AppKit.h>
static NSDate *began;
@interface W : NSWindow
@property int way;
@end
@implementation W
- (NSRect)constrainFrameRect:(NSRect)r toScreen:(NSScreen *)s {
  NSRect to = [super constrainFrameRect:r toScreen:s];
  printf("%.2f way %d constrain %s to %s on %s\\n", -began.timeIntervalSinceNow, self.way, NSStringFromRect(r).UTF8String, NSStringFromRect(to).UTF8String, s ? NSStringFromRect(s.frame).UTF8String : "none"); fflush(stdout);
  return self.way == 2 ? r : to;
}
- (void)setFrame:(NSRect)r display:(BOOL)d { printf("%.2f way %d setFrame %s\\n", -began.timeIntervalSinceNow, self.way, NSStringFromRect(r).UTF8String); fflush(stdout); [super setFrame:r display:d]; }
@end
int main(void) { @autoreleasepool {
  began = [NSDate date];
  [NSApplication sharedApplication]; [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
  NSMutableArray *all = [NSMutableArray new];
  for (int way = 0; way < 6; way++) {
    W *w = [[W alloc] initWithContentRect:NSMakeRect(320, 100, 1280, 840) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable | NSWindowStyleMaskMiniaturizable | (way == 5 ? 0 : NSWindowStyleMaskFullSizeContentView) backing:NSBackingStoreBuffered defer:NO];
    w.way = way; w.releasedWhenClosed = NO; w.titlebarAppearsTransparent = way != 5;
    if (way == 1) w.collectionBehavior = NSWindowCollectionBehaviorFullScreenPrimary;
    if (way == 3) w.movable = NO;
    if (way == 4) w.restorable = NO;
    [w makeKeyAndOrderFront:nil]; [w center]; [all addObject:w];
  }
  [NSApp activateIgnoringOtherApps:YES];
  NSScreen *main = NSScreen.screens[0];
  __block BOOL moved = NO;
  [NSTimer scheduledTimerWithTimeInterval:0.5 repeats:YES block:^(NSTimer *t) {
    printf("%.2f screens %lu", -began.timeIntervalSinceNow, NSScreen.screens.count);
    for (W *w in all) { NSRect f = w.frame; printf(" | %g top %g", f.origin.x, NSScreen.screens[0].frame.size.height - NSMaxY(f)); }
    printf("\\n"); fflush(stdout);
    if (!moved && NSScreen.screens.count > 1 && -began.timeIntervalSinceNow > 6) { moved = YES; NSRect s = NSScreen.screens[1].frame; for (W *w in all) [w setFrameOrigin:NSMakePoint(s.origin.x + 60, NSMaxY(s) - 110 - w.frame.size.height)]; }
  }];
  [NSApp run]; (void)main;
} return 0; }
`

test('screens', async () => {
  const beside = mkdtempSync(join(tmpdir(), 'probe-'))
  writeFileSync(join(beside, 'w.m'), SOURCE)
  execFileSync('clang', ['-fobjc-arc', '-framework', 'AppKit', join(beside, 'w.m'), '-o', join(beside, 'w')])
  const program = spawn(join(beside, 'w'), { stdio: ['ignore', 'inherit', 'inherit'] })
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  await openFirstProject(app, repository(home))
  const of = processOf(app)
  const says = (what: string) => console.warn('PROBE', what, macWindow(of))
  says('before')
  // Somewhere else than the middle, to see what it comes back to.
  macWindow(of, [200, 50])
  says('put')
  const second = await secondScreen()
  const [, , x = 0, y = 0] = second.at.split(' ').map(Number)
  execFileSync('sleep', ['8'])
  macWindow(of, [x + 60, y + 110])
  says('on second')
  execFileSync('sleep', ['3'])
  second.unplug()
  for (const at of Array.from({ length: 12 }).keys()) {
    says(`unplugged ${at}`)
    execFileSync('sleep', ['0.4'])
  }
  program.kill()
  await app.close()
})
