// A window whose CAMetalLayer only clears itself at each tick of the display, and says each wait for a drawable over 100 ms.
import AppKit
import Metal
import QuartzCore

let seconds = Double(CommandLine.arguments.dropFirst().first ?? "120")!
let app = NSApplication.shared
app.setActivationPolicy(.regular)
let window = NSWindow(contentRect: NSRect(x: 10, y: 60, width: 1000, height: 640), styleMask: [.titled, .resizable], backing: .buffered, defer: false)
window.title = "Plain"
let device = MTLCreateSystemDefaultDevice()!
let queue = device.makeCommandQueue()!
let layer = CAMetalLayer()
layer.device = device
layer.pixelFormat = .bgra8Unorm
layer.framebufferOnly = true
layer.maximumDrawableCount = 3
layer.isOpaque = true
layer.drawableSize = CGSize(width: 2000, height: 1280)

final class Ticks: NSObject {
  var frames = 0, stalls = 0, none = 0, longest = 0.0, last = CACurrentMediaTime(), began = CACurrentMediaTime(), gaps = 0
  var gpu = 0.0
  @objc func tick(_ link: CADisplayLink) {
    let asked = CACurrentMediaTime()
    if asked - last > 0.3 { gaps += 1; print(String(format: "GAP between ticks %.0f ms at %.1f s", (asked - last) * 1000, asked - began)) }
    let drawable = layer.nextDrawable()
    let took = CACurrentMediaTime() - asked
    longest = max(longest, took)
    if took > 0.1 || drawable == nil {
      stalls += 1
      if drawable == nil { none += 1 }
      print(String(format: "STALL next drawable %.0f ms, %@, at %.1f s", took * 1000, drawable == nil ? "none" : "given", asked - began))
    }
    last = CACurrentMediaTime()
    if let drawable {
      let pass = MTLRenderPassDescriptor()
      pass.colorAttachments[0].texture = drawable.texture
      pass.colorAttachments[0].loadAction = .clear
      pass.colorAttachments[0].storeAction = .store
      pass.colorAttachments[0].clearColor = MTLClearColor(red: Double(frames % 60) / 60, green: 0.4, blue: 0.5, alpha: 1)
      let buffer = queue.makeCommandBuffer()!
      buffer.makeRenderCommandEncoder(descriptor: pass)!.endEncoding()
      buffer.present(drawable)
      let committed = CACurrentMediaTime()
      let at = asked - began
      buffer.addCompletedHandler { done in
        let lasted = CACurrentMediaTime() - committed
        if lasted > 0.1 { print(String(format: "SLOW buffer %.0f ms from commit to done, GPU %.0f ms, asked at %.1f s", lasted * 1000, (done.gpuEndTime - done.gpuStartTime) * 1000, at)) }
      }
      buffer.commit()
      frames += 1
    }
    if asked - began > seconds {
      print("PLAIN \(frames) frames in \(Int(seconds)) s, \(stalls) stalls, \(none) with none, \(gaps) gaps between ticks, longest wait \(Int(longest * 1000)) ms")
      exit(0)
    }
  }
}
let view = NSView(frame: window.contentLayoutRect)
view.wantsLayer = true
view.layer = layer
window.contentView = view
window.makeKeyAndOrderFront(nil)
app.activate(ignoringOtherApps: true)
setvbuf(stdout, nil, _IOLBF, 0)
let ticks = Ticks()
let link = view.displayLink(target: ticks, selector: #selector(Ticks.tick(_:)))
link.add(to: .main, forMode: .common)
app.run()
