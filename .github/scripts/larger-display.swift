// Gives a Mac runner's display its largest mode up to 1920 by 1080: it starts at 1024 by 768, where a window is 681 high at
// most, less than some of the shared specs ask for. Prints what the display offers, and never fails a run: a spec that wants
// more room than there is says so itself.
//
//   swift .github/scripts/larger-display.swift
import CoreGraphics

let display = CGMainDisplayID()
// Those doubled for a Retina screen are left out: a spec's pictures are measured at a scale of 1.
let modes = (CGDisplayCopyAllDisplayModes(display, nil) as? [CGDisplayMode] ?? []).filter { $0.pixelWidth == $0.width }
let size = { (mode: CGDisplayMode) in "\(mode.width)x\(mode.height)" }

print("The display offers:", Set(modes.map(size)).sorted().joined(separator: " "))
if let now = CGDisplayCopyDisplayMode(display) { print("It is at", size(now)) }

let fits = modes.filter { $0.width <= 1920 && $0.height <= 1080 && $0.isUsableForDesktopGUI() }
if let best = fits.max(by: { $0.width * $0.height < $1.width * $1.height }) {
  var change: CGDisplayConfigRef?
  CGBeginDisplayConfiguration(&change)
  CGConfigureDisplayWithDisplayMode(change, display, best, nil)
  // For the session, not for this program alone.
  let done = CGCompleteDisplayConfiguration(change, .forSession)
  print("Asked for", size(best), done == .success ? "and given" : "and refused: \(done.rawValue)")
}
if let now = CGDisplayCopyDisplayMode(display) { print("It is at", size(now)) }
