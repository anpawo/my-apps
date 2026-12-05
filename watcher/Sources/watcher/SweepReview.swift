import AppKit

struct SweepReport: Decodable {
    struct Row: Decodable {
        let key: String
        let kind: String
        let path: String
        let size: Int64
        let keep: String?
        let blocked: String?

        var selectable: Bool { blocked?.isEmpty != false }

        var detail: String {
            if let blocked, !blocked.isEmpty { return blocked }
            if let keep { return "Keep \(keep)" }
            if kind == "Temporary" { return "Committed in Git" }
            return size > 0 ? ByteCountFormatter.string(fromByteCount: size, countStyle: .file) : ""
        }
    }

    struct Result: Decodable {
        let removed: Int
        let errors: [String]
    }

    let id: String
    let rows: [Row]
    let unreadable: Int

    static var latest: URL {
        URL(fileURLWithPath: NSHomeDirectory()).appending(path: ".local/state/sweeper/latest.json")
    }

    static func load(_ file: URL, id: String) throws -> SweepReport {
        let report = try JSONDecoder().decode(Self.self, from: Data(contentsOf: file))
        guard report.id == id else { throw CocoaError(.fileReadNoSuchFile) }
        return report
    }

    func apply(_ keys: [String]) throws -> Result {
        let task = Process()
        let input = Pipe(), output = Pipe()
        task.executableURL = URL(fileURLWithPath: NSHomeDirectory() + "/.local/bin/sweeper")
        task.arguments = ["--apply", id]
        var env = ProcessInfo.processInfo.environment
        env["PATH"] = "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin"
        task.environment = env
        task.standardInput = input
        task.standardOutput = output
        task.standardError = output
        let selection = try JSONEncoder().encode(keys)
        try task.run()
        try input.fileHandleForWriting.write(contentsOf: selection)
        try input.fileHandleForWriting.close()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        task.waitUntilExit()
        guard task.terminationStatus == 0 else {
            let detail = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            throw NSError(domain: "Sweeper", code: Int(task.terminationStatus),
                          userInfo: [NSLocalizedDescriptionKey: detail.isEmpty ? "Sweeper failed." : detail])
        }
        return try JSONDecoder().decode(Result.self, from: data)
    }
}

@MainActor
final class SweepReview: NSObject, NSTableViewDataSource, NSTableViewDelegate {
    private let report: SweepReport
    private let remove: NSButton
    private let table = NSTableView()

    private init(report: SweepReport, remove: NSButton) {
        self.report = report
        self.remove = remove
        super.init()
        table.allowsMultipleSelection = true
        table.dataSource = self
        table.delegate = self
        for (title, width) in [("Type", 88.0), ("Path", 368.0), ("Details", 280.0)] {
            let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(title))
            column.title = title
            column.width = width
            table.addTableColumn(column)
        }
    }

    func numberOfRows(in tableView: NSTableView) -> Int { report.rows.count }

    func tableView(_ tableView: NSTableView, shouldSelectRow row: Int) -> Bool { report.rows[row].selectable }

    func tableView(_ tableView: NSTableView, viewFor column: NSTableColumn?, row index: Int) -> NSView? {
        let row = report.rows[index]
        let value = column?.title == "Type" ? row.kind : column?.title == "Path" ? row.path : row.detail
        let field = NSTextField(labelWithString: value)
        field.toolTip = value
        field.lineBreakMode = .byTruncatingMiddle
        field.textColor = row.selectable ? .labelColor : .secondaryLabelColor
        return field
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        remove.isEnabled = !selection.isEmpty
    }

    private var selection: [String] {
        table.selectedRowIndexes.compactMap { report.rows[$0].selectable ? report.rows[$0].key : nil }
    }

    static func open(id: String) {
        guard let report = try? SweepReport.load(SweepReport.latest, id: id) else {
            message("This scan has expired", "Open the latest Sweeper notification.")
            return
        }
        let alert = NSAlert()
        alert.messageText = "Review Sweeper candidates"
        alert.informativeText = "Select rows to remove, or ⌘-click to select several. Files move to Trash. Git removes worktrees and keeps their branches."
        if report.rows.contains(where: { $0.kind == "Temporary" }) {
            alert.informativeText += " A removed temporary file appears as a deletion in its Git checkout."
        }
        if report.unreadable > 0 { alert.informativeText += " \(report.unreadable) folders could not be read." }
        alert.addButton(withTitle: "Cancel").keyEquivalent = "\r"
        let remove = alert.addButton(withTitle: "Remove Selected")
        remove.keyEquivalent = ""
        remove.hasDestructiveAction = true
        remove.isEnabled = false
        let review = SweepReview(report: report, remove: remove)
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 756, height: 320))
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        review.table.frame.size = scroll.contentSize
        scroll.documentView = review.table
        alert.accessoryView = scroll
        NSApp.activate()
        guard alert.runModal() == .alertSecondButtonReturn, !review.selection.isEmpty else { return }
        let keys = review.selection
        DispatchQueue.global(qos: .userInitiated).async {
            let result = Result { try report.apply(keys) }
            DispatchQueue.main.async { show(result) }
        }
    }

    private static func show(_ result: Result<SweepReport.Result, Error>) {
        switch result {
        case .success(let result):
            message("\(result.removed) removed", result.errors.joined(separator: "\n"))
        case .failure(let error):
            message("Sweeper could not apply the selection", error.localizedDescription)
        }
    }

    private static func message(_ title: String, _ detail: String) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.runModal()
    }
}
