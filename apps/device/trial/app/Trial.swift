import SwiftUI

/// What the trial drives: a list to add to, a screen that changes colour whole at a press, and one that never stops moving.
@main
struct TrialApp: App {
  var body: some Scene { WindowGroup { Home() } }
}

struct Home: View {
  @State private var items = ["Bread"]
  @State private var draft = ""

  var body: some View {
    NavigationStack {
      List {
        Section {
          TextField("New item", text: $draft).accessibilityIdentifier("new-item")
          Button("Add item") {
            guard !draft.isEmpty else { return }
            items.append(draft)
            draft = ""
          }
        }
        Section("Shopping") { ForEach(items, id: \.self) { Text($0) } }
        NavigationLink("Flash") { Flash() }
        NavigationLink("Motion") { Motion() }
      }
      .navigationTitle("\(items.count) to buy")
    }
  }
}

/// Turns from one colour to another with no animation: the first picture that differs is the press's.
struct Flash: View {
  @State private var on = false
  var body: some View {
    (on ? Color.red : Color.blue)
      .ignoresSafeArea()
      .contentShape(Rectangle())
      .onTapGesture {
        var still = Transaction()
        still.disablesAnimations = true
        withTransaction(still) { on.toggle() }
      }
      .toolbar(.hidden)
      .statusBarHidden()
  }
}

/// Bright things moving over the whole screen, as a game's do.
struct Motion: View {
  var body: some View {
    TimelineView(.animation) { time in
      Canvas { context, size in
        let now = time.date.timeIntervalSinceReferenceDate
        for i in 0..<60 {
          let at = Double(i)
          let x = (sin(now * 1.3 + at) + 1) / 2 * size.width
          let y = (cos(now * 0.9 + at * 1.7) + 1) / 2 * size.height
          context.fill(
            Path(ellipseIn: CGRect(x: x - 24, y: y - 24, width: 48, height: 48)),
            with: .color(Color(hue: at / 60, saturation: 0.8, brightness: 0.9)))
        }
      }
    }
    .ignoresSafeArea()
  }
}
