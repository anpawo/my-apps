import SwiftUI

/// The kinds of line Watcher shows, in this order, named above the line. One that holds none is hidden
/// (`Inbox.topics`). A new kind is a case here, and the compiler asks for its name, its colour and the tools that feed it.
enum Topic: CaseIterable {
    case needs, errors, news, answers, money, upkeep

    var title: String {
        switch self {
        case .needs: "Human action"
        case .errors: "Errors"
        case .news: "News"
        case .answers: "Answers"
        case .money: "Money"
        case .upkeep: "Mac upkeep"
        }
    }

    var color: Color {
        switch self {
        case .needs: Color(red: 0.15, green: 0.39, blue: 0.92)
        case .errors: Color(red: 0.85, green: 0.21, blue: 0.24)
        case .news: Color(red: 0.51, green: 0.31, blue: 0.87)
        case .answers: Color(red: 0.16, green: 0.62, blue: 0.28)
        case .money: Color(red: 0.78, green: 0.47, blue: 0)
        case .upkeep: Color(red: 0.37, green: 0.42, blue: 0.49)
        }
    }

    /// What the ids of its tools' lines start with. Human action and Answers take the lines no tool here claims, by
    /// whether they wait on him.
    private var tools: [String] {
        switch self {
        case .errors: ["job.", "audit-", "update-failed", "recovery-coverage", "freebox-", "feed-archive", "my-hub-ci-local"]
        case .news: ["trending-", "scout-", "arxiv-watch-", "model-watch-"]
        case .money: ["stock-", "options-", "plan-", "reversal-", "momentum-"]
        case .upkeep: ["sweeper-", "updates-", "mac-guard-"]
        case .needs, .answers: []
        }
    }

    static func of(_ line: InboxItem) -> Topic {
        // A follow-up's id is the checker's own, whatever it starts with.
        if line.entries?.isEmpty ?? true,
           let topic = allCases.first(where: { $0.tools.contains { line.id.hasPrefix($0) } }) { return topic }
        return line.kind == "needs" ? .needs : .answers
    }
}
