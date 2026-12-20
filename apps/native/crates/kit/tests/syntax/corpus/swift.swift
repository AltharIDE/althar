import Foundation

/// A thread's item.
struct Item: Codable, Hashable {
    let id: String
    var kind: Kind = .reply
    var tags: [String] = []

    enum Kind: String, Codable { case reply, tool }
}

@MainActor
final class Store: ObservableObject {
    @Published private(set) var items: [Item] = []
    private let limit = 1_000

    func load(from url: URL) async throws -> Int {
        let (data, _) = try await URLSession.shared.data(from: url)
        let decoded = try JSONDecoder().decode([Item].self, from: data)
        items = Array(decoded.prefix(limit))
        guard !items.isEmpty else { return 0 }
        return items.count
    }

    func label(for item: Item?) -> String {
        guard let item else { return "none" }
        switch item.kind {
        case .reply: return "Reply \(item.id) — café"
        case .tool where item.tags.count > 2: return #"Tool "\#(item.id)""#
        default: return "Tool"
        }
    }
}

protocol Reading { func read() -> Item? }
extension Store: Reading { func read() -> Item? { items.first } }
