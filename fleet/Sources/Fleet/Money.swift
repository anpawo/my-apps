import SwiftUI

/// What left the bank account, month by month, read off `~/self/money/bank/state/payments.csv`.
///
/// Fleet only draws it: a routine outside this repository reads the bank once a day and adds
/// the lines the file lacks. A login the bank refuses stops that routine until someone has
/// looked, so the block says how old its newest payment is rather than pass a stale month for
/// today's.
enum Money {
    static let file = URL(fileURLWithPath: NSHomeDirectory()).appending(path: "self/money/bank/state/payments.csv")
    private static let smallSpendingLimit = 10

    enum Kind: CaseIterable {
        case food, transport, shopping, clothes, drinks, sport, subscriptions, ai, health, loan, other
        case groceries, restaurants, trainBistro, foodDelivery, uberEats, possibleMonster
        case train, transit, uber, claude, codex, ebay, smallShopping

        private static let possibleMonsterPrice = 2.90
        private static let smallShoppingPrice = 2.05
        private static let groceryMealLimit = 20.0

        var title: String {
            switch self {
            case .food: "Food"
            case .transport: "Transport"
            case .shopping: "Shopping"
            case .clothes: "Clothes"
            case .drinks: "Drinks"
            case .sport: "Sport"
            case .subscriptions: "Subscriptions"
            case .ai: "AI"
            case .health: "Health"
            case .loan: "Loan"
            case .other: "Other"
            case .groceries: "Groceries"
            case .restaurants: "Restaurants"
            case .trainBistro: "Train bistro"
            case .foodDelivery: "Delivery"
            case .uberEats: "Uber Eats"
            case .possibleMonster: "Possible Monster"
            case .train: "Train"
            case .transit: "Bus & metro"
            case .uber: "Uber"
            case .claude: "Claude"
            case .codex: "Codex"
            case .ebay: "eBay"
            case .smallShopping: "€2.05 charges"
            }
        }

        var group: Kind {
            switch self {
            case .groceries, .foodDelivery, .uberEats, .possibleMonster: .food
            case .trainBistro: .restaurants
            case .train, .transit, .uber: .transport
            case .claude, .codex: .ai
            case .ebay, .smallShopping: .shopping
            default: self
            }
        }

        var splitsByMerchant: Bool {
            switch self {
            case .trainBistro, .uberEats, .possibleMonster, .train, .transit, .uber, .claude, .codex, .ebay, .smallShopping:
                false
            default:
                true
            }
        }

        /// Checked as a set against the block's green: lightness, 3:1 on the ground. Grey for
        /// what has no name of its own.
        var tint: Color {
            switch self {
            case .food, .groceries, .restaurants, .trainBistro, .foodDelivery, .uberEats, .possibleMonster:
                Color(red: 0.224, green: 0.529, blue: 0.898)
            case .transport, .train, .transit, .uber: Color(red: 0.851, green: 0.349, blue: 0.149)
            case .shopping, .ebay, .smallShopping: Color(red: 0.098, green: 0.620, blue: 0.439)
            case .clothes: Color(red: 0.902, green: 0.404, blue: 0.404)
            case .drinks: Color(red: 0.565, green: 0.522, blue: 0.914)
            case .sport: Color(red: 0.890, green: 0.780, blue: 0.200)
            case .subscriptions: Color(red: 0.788, green: 0.522, blue: 0.0)
            case .ai, .claude, .codex: Color(red: 0.180, green: 0.700, blue: 0.800)
            case .health: Color(red: 0.110, green: 0.588, blue: 0.110)
            case .loan: Color(red: 0.835, green: 0.318, blue: 0.506)
            case .other: Color(white: 0.45)
            }
        }

        /// By the words of the export's own category, so a category it starts using tomorrow
        /// lands in Other instead of nowhere. Clothes are the exception: the export has them
        /// under Shopping, and only the bank's own code for the line (104) tells them apart. AI
        /// too, by its merchant: Claude is filed under Subscriptions, ChatGPT under Other. Sport
        /// is Leisure & sport's code 705; the rest of that category (bowling, the cinema) is Other.
        init(category: String, bankCode: String, merchant: String, wording: String, amount: Double) {
            let name = category.lowercased(), merchant = merchant.lowercased()
            func has(_ words: String...) -> Bool { words.contains { name.contains($0) } }
            if amount < 0, merchant == "la pizza verte" || merchant == "nguyen thanh" {
                self = -amount <= Self.groceryMealLimit ? .groceries : .restaurants
            }
            else if ["anthropic", "claude"].contains(where: merchant.contains) { self = .claude }
            else if ["openai", "chatgpt", "codex"].contains(where: merchant.contains) { self = .codex }
            else if merchant.contains("uber eats") || merchant.contains("ubereats") { self = .uberEats }
            else if merchant == "newrest" || wording.localizedCaseInsensitiveContains("newrest wagons") { self = .trainBistro }
            else if ["etalon noir", "l etalon noir", "l'etalon noir", "l’etalon noir"].contains(
                merchant.trimmingCharacters(in: .whitespaces).folding(options: .diacriticInsensitive, locale: nil)
            ) { self = .drinks }
            else if has("loan") { self = .loan }
            else if has("subscription") { self = .subscriptions }
            else if has("cloth") || bankCode == "104" { self = .clothes }
            else if merchant.contains("ebay") { self = .ebay }
            else if bankCode == "106", amount == -Self.smallShoppingPrice { self = .smallShopping }
            else if has("shopping", "tobacco") { self = .shopping }
            else if has("train") { self = .train }
            else if has("bus", "metro") { self = .transit }
            else if has("uber") { self = .uber }
            else if has("taxi") { self = .transport }
            else if has("food delivery") { self = .foodDelivery }
            else if has("restaurant") { self = .restaurants }
            else if has("grocer"), merchant == "casino", amount == -Self.possibleMonsterPrice,
                    wording.localizedCaseInsensitiveContains("casino shop") { self = .possibleMonster }
            else if has("grocer") { self = .groceries }
            else if has("food") { self = .food }
            else if bankCode == "705" { self = .sport }
            else if has("bars") { self = .drinks }
            else if has("health", "vet", "pharmac") { self = .health }
            else { self = .other }
        }
    }

    /// Who pays a debit back, from `payback.json` beside the export: his own arrangement, kept
    /// out of this repository. A rule gives `share` of a debit (all of it, unless told) to `who`
    /// when its category or merchant holds `match`, from the day or month `from` and for a debit of
    /// `atLeast` that much; a debit takes the rules in order until it is all given.
    struct Rule: Decodable {
        let who: String
        let match: String
        let share: Double?
        let atLeast: Double?
        let from: String?
    }

    /// One account and what it held on `date`, written by whatever reads that account.
    /// `invested`: a broker's account (Bourse Direct, Trade Republic), its value in the market.
    struct Balance: Decodable {
        let name: String
        let amount: Double
        let date: String?
        var invested: Bool?
    }

    struct Row: Identifiable, Equatable {
        let kind: Kind
        var merchant = ""
        var amount = 0.0
        var payers: Set<String> = []
        var waitingPayers: Set<String> = []
        var isSmallSpendingTotal = false
        var share = 0

        var id: String { isSmallSpendingTotal ? "small:\(kind)" : "\(kind):\(merchant.lowercased())" }
        var title: String {
            if isSmallSpendingTotal { return "€\(Money.smallSpendingLimit) and under" }
            return merchant.isEmpty ? kind.title : merchant
        }
    }

    struct Month: Identifiable, Equatable {
        /// `2026-10`.
        let id: String
        /// What the month cost, by kind: its debits, less what somebody else paid of them. A
        /// loan's instalment and the transfer that covers it are money passing through the
        /// account, not spending (asked 2026-10-12): see `months`.
        var spent: [Kind: Double] = [:]
        var merchantRows: [Kind: [String: Row]] = [:]
        var backByKind: [Kind: [String: Double]] = [:]
        /// What came in that is his: his salary, and what a sender of `income.json` sent.
        var earned: Double = 0
        /// Whether the month's salary is in.
        var salaried = false
        var paidBackByKind: [Kind: Set<String>] = [:]
        var total: Double { spent.values.reduce(0, +) }
        var back: [String: Double] {
            backByKind.values.reduce(into: [:]) { totals, amounts in
                for (payer, amount) in amounts { totals[payer, default: 0] += amount }
            }
        }
        var expected: Double { back.values.reduce(0, +) }
        var paidBack: Bool {
            backByKind.allSatisfy { kind, payers in
                payers.allSatisfy { payer, amount in amount <= 0 || paidBackByKind[kind]?.contains(payer) == true }
            }
        }
        /// What is left of the month his own once all of that is in.
        var yours: Double { max(0, total - expected) }

        mutating func recordMerchant(_ row: Row) {
            guard row.kind.splitsByMerchant else { return }
            let key = row.merchant.lowercased()
            let empty = Row(kind: row.kind, merchant: row.merchant)
            merchantRows[row.kind, default: [:]][key, default: empty].amount += row.amount
            merchantRows[row.kind]?[key]?.payers.formUnion(row.payers)
        }

        /// Give the remaining percentage points to the rows with the largest fractional shares.
        private var rows: [Row] {
            let total = total
            guard total > 0 else { return [] }
            let entries = Kind.allCases.flatMap { kind -> [Row] in
                guard let amount = spent[kind], amount > 0 else { return [] }
                if let merchants = merchantRows[kind] { return Array(merchants.values) }
                let payers = Set((backByKind[kind] ?? [:]).filter { $0.value > 0 }.keys)
                return [Row(kind: kind, amount: amount, payers: payers)]
            }.map { entry in
                var entry = entry
                entry.waitingPayers = entry.payers.subtracting(paidBackByKind[entry.kind] ?? [])
                return entry
            }
            let groups = Dictionary(grouping: entries) { $0.kind.group }
            var rows = Kind.allCases.flatMap { combineSmallRows(groups[$0] ?? [], in: $0) }.sorted {
                if $0.isSmallSpendingTotal != $1.isSmallSpendingTotal { return $1.isSmallSpendingTotal }
                return $0.amount == $1.amount ? $0.id < $1.id : $0.amount > $1.amount
            }
            let exact = rows.map { 100 * $0.amount / total }
            for index in rows.indices { rows[index].share = Int(exact[index]) }
            let left = 100 - rows.reduce(0) { $0 + $1.share }
            let fractions = exact.map { $0 - $0.rounded(.down) }
            let order = rows.indices.sorted { fractions[$0] > fractions[$1] }
            for index in order.prefix(max(0, left)) { rows[index].share += 1 }
            return rows
        }

        private func combineSmallRows(_ rows: [Row], in group: Kind) -> [Row] {
            func isSmall(_ row: Row) -> Bool { (row.amount * 100).rounded() <= Double(Money.smallSpendingLimit * 100) }
            let small = rows.filter(isSmall)
            guard small.count > 1 else { return rows }
            let combined = small.reduce(into: Row(kind: group, isSmallSpendingTotal: true)) { total, row in
                total.amount += row.amount
                total.payers.formUnion(row.payers)
                total.waitingPayers.formUnion(row.waitingPayers)
            }
            return rows.filter { !isSmall($0) } + [combined]
        }

        var groups: [(kind: Kind, rows: [Row])] {
            let groups = Dictionary(grouping: rows) { $0.kind.group }
            let totals = groups.mapValues { $0.reduce(0) { $0 + $1.amount } }
            return Kind.allCases.filter { groups[$0] != nil }
                .sorted { (totals[$0] ?? 0) > (totals[$1] ?? 0) }
                .compactMap { kind in groups[kind].map { (kind, $0) } }
        }

        var name: String {
            let names = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
            guard let month = Int(id.suffix(2)), names.indices.contains(month - 1) else { return id }
            return names[month - 1]
        }
    }

    private struct Repayment {
        let day: String
        let amount: Double
    }

    /// The months of an export, newest first, and the day of its newest line. Only a debit is
    /// spending — a credit is not money spent backwards — and not a debit that only moved to
    /// savings, the PEA at Bourse Direct included, or to a sender of `invested`, his own broker
    /// accounts (Trade Republic): it left the account without being spent.
    ///
    /// One credit does count, against a debit: a cover, by the word in its category ("loan
    /// instalment cover"), pays for the kind that category names, in its own month. That
    /// much of the kind is not spent; what a cover did not reach stays spent. In the newest
    /// month, a debit of a kind earlier months had covered is not spent either while its cover
    /// is not in: the month's figure would otherwise carry an instalment for the weeks its
    /// cover takes to come.
    /// `own`: words of a transfer's wording that name one of his own accounts, money moved, never spent.
    /// `returned`: words that name a sender of `income` he sends money back to: it comes off the month's earned, not on its spending.
    static func months(csv: String, rules: [Rule] = [], income: [String] = [],
                       payers: [String: [String]] = [:], invested: [String] = [],
                       own: [String] = [], returned: [String] = []) -> (months: [Month], latest: String?) {
        var months: [String: Month] = [:]
        var covers: [String: [Kind: Double]] = [:]
        var earned: [String: Double] = [:], salaried: Set<String> = []
        var repayments: [String: [Repayment]] = [:]
        var latest: String?
        for line in csv.split(whereSeparator: \.isNewline).dropFirst() {
            let row = fields(line, 7)
            guard row.count >= 3, row[0].count == 10, let amount = Double(row[1]), amount != 0 else { continue }
            latest = max(latest ?? row[0], row[0])
            let id = String(row[0].prefix(7))
            let merchant = row.count > 3 ? row[3] : ""
            let wording = row.count > 4 ? row[4] : ""
            let kind = Kind(category: row[2], bankCode: row.count > 6 ? row[6] : "",
                            merchant: merchant, wording: wording, amount: amount)
            let names = { (words: [String]) in words.contains { wording.localizedCaseInsensitiveContains($0) } }
            let saving = row[2].localizedCaseInsensitiveContains("saving")
                || row.dropFirst(3).prefix(2).joined(separator: " ").localizedCaseInsensitiveContains("bourse direct")
                || row.count > 3 && invested.contains(row[3])
                || amount < 0 && names(own)
            if saving {
                continue
            } else if amount < 0, names(returned) {
                earned[id, default: 0] += amount
            } else if amount > 0 {
                let salary = row[2].localizedCaseInsensitiveContains("salary")
                if salary { salaried.insert(id) }
                if salary || row.count > 3 && income.contains(row[3]) {
                    earned[id, default: 0] += amount
                }
                let cover = row[2].localizedCaseInsensitiveContains("cover")
                if !salary, !cover, row.count > 3,
                   let payer = payers.first(where: { $0.value.contains(row[3]) })?.key {
                    repayments[payer, default: []].append(Repayment(day: row[0], amount: amount))
                }
                guard cover else { continue }
                covers[id, default: [:]][kind, default: 0] += amount
            } else {
                months[id, default: Month(id: id)].spent[kind, default: 0] -= amount
                let named = row[2] + " " + merchant
                var detail = Row(kind: kind, merchant: merchant.trimmingCharacters(in: .whitespacesAndNewlines), amount: -amount)
                var left = 1.0
                for rule in rules where left > 0 && row[0] >= rule.from ?? "" && -amount >= rule.atLeast ?? 0
                    && named.localizedCaseInsensitiveContains(rule.match) {
                    let share = min(rule.share ?? 1, left)
                    months[id]?.backByKind[kind, default: [:]][rule.who, default: 0] -= amount * share
                    if share > 0 { detail.payers.insert(rule.who) }
                    left -= share
                }
                months[id]?.recordMerchant(detail)
            }
        }
        let newest = months.keys.max()
        for id in months.keys {
            months[id]?.earned = max(0, earned[id] ?? 0)
            months[id]?.salaried = salaried.contains(id)
            for (kind, paid) in months[id]?.spent ?? [:] {
                let cover = min(paid, covers[id]?[kind] ?? 0)
                if cover > 0 {
                    months[id]?.spent[kind] = paid > cover ? paid - cover : nil
                    // The cover identifies the category, so its net amount has no merchant breakdown.
                    months[id]?.merchantRows[kind] = nil
                } else if id == newest, covers.contains(where: { $0.key < id && $0.value[kind] != nil }) {
                    months[id]?.spent[kind] = nil
                    months[id]?.merchantRows[kind] = nil
                }
            }
        }
        let ordered = months.values.sorted { $0.id < $1.id }
        return (Array(settled(ordered, with: repayments).reversed()), latest)
    }

    private static func settled(_ months: [Month], with repayments: [String: [Repayment]]) -> [Month] {
        let centsPerEuro = 100.0
        var available = repayments.mapValues { $0.sorted { $0.day < $1.day } }
        func take(_ amount: Double, from payer: String, since month: String) -> Bool {
            let cents = (amount * centsPerEuro).rounded()
            guard cents > 0, let index = available[payer]?.firstIndex(where: {
                $0.day >= month && ($0.amount * centsPerEuro).rounded() == cents
            }) else { return false }
            available[payer]?.remove(at: index)
            return true
        }
        return months.map { original in
            var month = original
            for (payer, total) in original.back {
                let wholeMonth = take(total, from: payer, since: month.id)
                for kind in Kind.allCases {
                    guard let amount = original.backByKind[kind]?[payer], amount > 0,
                          wholeMonth || take(amount, from: payer, since: month.id) else { continue }
                    month.paidBackByKind[kind, default: []].insert(payer)
                }
            }
            return month
        }
    }

    /// The first `count` fields of a CSV line. Quotes are honoured: "Restaurants, fast food &
    /// coffee" carries its own comma.
    static func fields(_ line: Substring, _ count: Int) -> [String] {
        var out: [String] = [], field = "", quoted = false
        for character in line {
            if character == "\"" {
                quoted.toggle()
            } else if character == ",", !quoted {
                out.append(field)
                field = ""
                if out.count == count { return out }
            } else {
                field.append(character)
            }
        }
        return out + [field]
    }

    static func euros(_ amount: Double) -> String {
        "\(Int(amount.rounded()).formatted(.number.locale(Locale(identifier: "en_US")))) €"
    }

    /// `2026-10-02` as `2 Oct`.
    static func day(_ date: String) -> String {
        let month = Month(id: String(date.prefix(7))).name.capitalized
        return "\(Int(date.suffix(2)) ?? 0) \(month)"
    }
}

/// What the panel reads: the file, read again when it has been written and not before.
@MainActor
final class MoneyStore: ObservableObject {
    @Published private(set) var months: [Money.Month] = []
    @Published private(set) var latest: String?
    /// What each account holds, from `balances.json` beside the export, in its order.
    @Published private(set) var balances: [Money.Balance] = []

    /// The real export, unless a picture of an invented one is being drawn — see
    /// `DemoFleet.fill`. Kept, so the next tick does not read the real one back over it.
    var file = Money.file { didSet { rereadIfWritten() } }
    private var written: [Date?] = []

    init() { rereadIfWritten() }

    func rereadIfWritten() {
        let files = [file] + ["payback.json", "income.json", "payers.json", "balances.json", "invested.json", "moves.json"]
            .map { file.deletingLastPathComponent().appending(path: $0) }
        let dates = files.map { (try? $0.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate }
        guard dates != written || dates[0] == nil else { return }
        written = dates
        let rules = (try? Data(contentsOf: files[1])).flatMap { try? JSONDecoder().decode([Money.Rule].self, from: $0) }
        // The exact merchant names whose transfers are his to keep, beside the salary.
        let income = (try? Data(contentsOf: files[2])).flatMap { try? JSONDecoder().decode([String].self, from: $0) }
        // The exact merchant names a payback comes from, by payer.
        let payers = (try? Data(contentsOf: files[3])).flatMap { try? JSONDecoder().decode([String: [String]].self, from: $0) }
        // The exact merchant names a transfer to his own broker accounts goes to.
        let invested = (try? Data(contentsOf: files[5])).flatMap { try? JSONDecoder().decode([String].self, from: $0) }
        // Words of a transfer's wording: `own`, his own accounts; `returned`, money sent back to an income sender.
        let moves = (try? Data(contentsOf: files[6])).flatMap { try? JSONDecoder().decode([String: [String]].self, from: $0) }
        let read = (try? String(contentsOf: file, encoding: .utf8))
            .map { Money.months(csv: $0, rules: rules ?? [], income: income ?? [], payers: payers ?? [:],
                                invested: invested ?? [], own: moves?["own"] ?? [], returned: moves?["returned"] ?? []) }
        months = read?.months ?? []
        latest = read?.latest
        balances = (try? Data(contentsOf: files[4]))
            .flatMap { try? JSONDecoder().decode([Money.Balance].self, from: $0) } ?? []
    }
}

/// What the month has cost so far: the figure on the heading and, unfolded, the month itself.
///
/// Folded to its heading at rest, the month and its figure and nothing else (asked 2026-10-07,
/// with the name and the green). Unfolded by the pointer alone, no ⌘ (asked 2026-10-12), it is
/// as tall as the current month and shows that one. The month before is a scroll away — the
/// question a figure raises is "against what", and last month is the answer — and the earlier
/// ones wait behind a button under it.
struct MoneyColumn: View {
    @ObservedObject var store: MoneyStore
    /// Off for a render that draws no scroll view: `ImageRenderer` leaves a ScrollView empty.
    var scrolling = true
    /// The most the block takes of its column: a month taller than this scrolls under it
    /// rather than push TODO off the panel.
    var limit: CGFloat = .infinity

    /// Under the pointer — see `OverlayView.sideOpen`.
    var open = false
    /// Whether the block's lower edge cuts a month: scrolled off the top, and not at the end.
    @State private var runsOn = false
    /// How many months the list holds: `recent`, until the button is asked for more.
    @State private var shown = MoneyColumn.recent

    private static let recent = 2

    /// What the block costs around its months: the heading, the gap under it, the frame's own
    /// padding, the two rows of tiles and the line that dates the file.
    private static let chrome: CGFloat = 160

    var body: some View {
        let months = Array(store.months.prefix(shown))
        let room = max(40, limit - Self.chrome)
        HubColumn(title: "MONEY",
                  count: 0,
                  tint: BlockTint.money,
                  fill: BlockTint.money.darkened(0.48),
                  badge: months.first.map { "\($0.name) \(Money.euros($0.total))" },
                  // What the month spent, what all the accounts hold, the brokers' included, and
                  // what of that is invested: the rest only open.
                  badgeText: months.first.map { month in
                      let dot = Text(" \u{00B7} ").foregroundStyle(.white.opacity(0.9))
                      let spent = Text("-\(Money.euros(month.total))").foregroundStyle(SessionState.running.tint)
                      let all = store.balances.isEmpty ? Text("")
                          : dot + Text(Money.euros(allHeld)).foregroundStyle(Self.blue)
                      let invested = store.balances.contains { $0.invested == true }
                          ? dot + Text(Money.euros(allInvested)).foregroundStyle(SessionState.ready.tint) : Text("")
                      // MEMORY's own figure: its font, its dot.
                      return (spent + all + invested).font(.system(size: 11, weight: .medium, design: .monospaced))
                  },
                  topInset: 5,
                  collapsed: months.isEmpty || !open,
                  contentTransition: .modifier(active: Reveal(shown: 0), identity: Reveal(shown: 1))) {
            if !store.balances.isEmpty {
                tiles(store.balances.map { ($0.name, Text(Money.euros($0.amount)).foregroundStyle(.white.opacity(0.85))) })
            }
            if let month = months.first {
                tiles(flows(month))
            }
            if let current = months.first {
                if scrolling {
                    // The current month, not drawn, is what the block is measured by: the
                    // list scrolls in the room it takes.
                    MoneyMonth(month: current)
                        .hidden()
                        .frame(maxHeight: room, alignment: .top)
                        .overlay {
                            ScrollView(.vertical) { list(months) }
                                .scrollIndicators(.hidden)
                                .scrollBounceBehavior(.basedOnSize)
                                // A month the edge cuts fades out, as CRONS's cards do: cut
                                // clean after its fourth line, it read as a month of four
                                // lines. At rest it cuts none: the edge is the month's own.
                                .onScrollGeometryChange(for: Bool.self) {
                                    $0.contentOffset.y > 1
                                        && $0.contentOffset.y + $0.containerSize.height < $0.contentSize.height - 1
                                } action: { _, cut in runsOn = cut }
                                .mask {
                                    VStack(spacing: 0) {
                                        Rectangle()
                                        if runsOn {
                                            LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom)
                                                .frame(height: 36)
                                        }
                                    }
                                }
                        }
                } else {
                    MoneyMonth(month: current)
                        .frame(maxHeight: room, alignment: .top)
                        .clipped()
                }
            }
            if open, let latest = store.latest {
                HubEmptyLine(text: "Last payment read: \(Money.day(latest))")
            }
        }
        .onChange(of: open) { if !open { shown = Self.recent } }
        .fixedSize(horizontal: false, vertical: true)
    }

    private static let blue = Color(red: 0.45, green: 0.68, blue: 1.0)

    /// All the accounts together, as the sum of the figures each tile shows.
    private var allHeld: Double { store.balances.reduce(0) { $0 + $1.amount.rounded() } }
    private var allInvested: Double {
        store.balances.filter { $0.invested == true }.reduce(0) { $0 + $1.amount.rounded() }
    }

    /// What left this month, last month's expected paybacks, and what came in.
    private func flows(_ month: Money.Month) -> [(String, Text)] {
        let last = store.months.dropFirst().first
        let awaited = last?.expected ?? 0
        let back = (last?.paidBack == false ? "~" : "✓") + Money.euros(awaited)
        let earned = month.salaried ? "+\(Money.euros(month.earned))" : "~\(Money.euros(last?.earned ?? 0))"
        return [("Spent", Text("-\(Money.euros(month.total))").foregroundStyle(SessionState.running.tint)),
                ("Back", Text(back).foregroundStyle(.orange)),
                ("Earned", Text(earned).foregroundStyle(SessionState.ready.tint))]
    }

    /// A row of small blocks, each a name over its figure.
    private func tiles(_ items: [(String, Text)]) -> some View {
        HStack(spacing: 6) {
            ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                VStack(spacing: 2) {
                    Text(item.0)
                        .font(.system(size: 9))
                        .foregroundStyle(.white.opacity(0.5))
                    item.1
                        .font(.system(size: 10.5, weight: .medium).monospacedDigit())
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 5)
                .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 6))
            }
        }
    }

    private func list(_ months: [Money.Month]) -> some View {
        LazyVStack(alignment: .leading, spacing: 6) {
            ForEach(Array(months.enumerated()), id: \.element.id) { index, month in
                if index > 0 { rule }
                MoneyMonth(month: month)
            }
            if store.months.count > shown {
                Button { shown += 3 } label: {
                    Text("Load more")
                        .font(.system(size: 10, weight: .medium))
                        .foregroundStyle(.white.opacity(0.7))
                        .titleGround()
                        // The chip's ground hangs past its words, and the scroll view cuts
                        // what hangs past its own edge.
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                }
                .buttonStyle(.plain)
            }
        }
    }

    /// The rule CRONS parts its families with, and for its reason: a frame round a month is a
    /// block inside a block.
    private var rule: some View {
        Rectangle()
            .fill(.white.opacity(0.6))
            .frame(height: 1)
            .scaleEffect(x: 0.85)
            .padding(.vertical, 3)
    }
}

private struct MoneyMonth: View {
    let month: Money.Month

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(month.name)
                    .font(.system(size: 10, weight: .semibold, design: .monospaced))
                    .foregroundStyle(.white.opacity(0.85))
                Spacer()
                Text(Money.euros(month.total))
                    .font(.system(size: 10).monospacedDigit())
                    .foregroundStyle(.white.opacity(0.55))
            }
            Grid(alignment: .trailing, horizontalSpacing: 4, verticalSpacing: 3) {
                ForEach(month.groups, id: \.kind) { group in
                    let hasSubcategories = group.rows.count > 1 || group.rows.first?.title != group.kind.title
                    if hasSubcategories {
                        Text(group.kind.title)
                            .font(.system(size: 9, weight: .semibold))
                            .foregroundStyle(.white.opacity(0.65))
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.top, 3)
                            .gridCellUnsizedAxes(.horizontal)
                    }
                    ForEach(group.rows) { entry in
                        let title = hasSubcategories && entry.title == group.kind.title ? "Other" : entry.title
                        row(entry, title: title)
                    }
                }
            }
            if !month.back.isEmpty {
                line("arrow.uturn.backward", "Back", month.back.sorted { $0.value > $1.value }
                    .map { (payerTitle($0.key), $0.value) })
                line("equal", "Yours", [("", month.yours)], "once it is all back")
            }
        }
    }

    private func row(_ entry: Money.Row, title: String) -> some View {
        let payers = entry.payers.sorted()
        return GridRow {
            Text(entry.share == 0 ? "<1%" : "\(entry.share)%")
                .font(.system(size: 10, weight: .semibold).monospacedDigit())
                .foregroundStyle(.black.opacity(0.9))
                .frame(width: 35)
                .padding(.vertical, 3)
                .background(entry.kind.tint, in: RoundedRectangle(cornerRadius: 4))
            HStack(spacing: 5) {
                Text(title)
                    .foregroundStyle(.white.opacity(0.9))
                Spacer(minLength: 0)
                Text(Money.euros(entry.amount))
                    .monospacedDigit()
                    .foregroundStyle(.white.opacity(0.65))
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 3)
            .background(.white.opacity(0.07), in: RoundedRectangle(cornerRadius: 4))
            if !payers.isEmpty {
                HStack(spacing: 4) {
                    ForEach(payers, id: \.self) { payer in
                        let paid = !entry.waitingPayers.contains(payer)
                        let tint = paid ? SessionState.ready.tint : SessionState.running.tint
                        let title = payerTitle(payer)
                        Text(title)
                            .fontWeight(.semibold)
                            .foregroundStyle(tint)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 3)
                            .background(tint.opacity(0.17), in: RoundedRectangle(cornerRadius: 4))
                            .accessibilityLabel("\(title), \(paid ? "paid back" : "waiting")")
                    }
                }
            }
        }
        .font(.system(size: 10))
        .lineLimit(1)
    }

    private func payerTitle(_ payer: String) -> String {
        payer == "Parents" ? "Family" : payer
    }

    private func line(_ symbol: String, _ lead: String, _ amounts: [(String, Double)], _ note: String = "") -> some View {
        HStack(spacing: 9) {
            HStack(spacing: 5) {
                Image(systemName: symbol)
                    .font(.system(size: 7, weight: .semibold))
                    .foregroundStyle(.white.opacity(0.5))
                Text(lead)
                    .font(.system(size: 9))
                    .foregroundStyle(.white.opacity(0.35))
            }
            ForEach(amounts, id: \.0) { title, amount in
                HStack(spacing: 4) {
                    if !title.isEmpty {
                        Text(title)
                            .font(.system(size: 9))
                            .foregroundStyle(.white.opacity(0.5))
                    }
                    Text(Money.euros(amount))
                        .font(.system(size: 9, weight: .medium).monospacedDigit())
                        .foregroundStyle(.white.opacity(0.75))
                }
            }
            if !note.isEmpty {
                Text(note)
                    .font(.system(size: 9))
                    .foregroundStyle(.white.opacity(0.35))
            }
        }
        .lineLimit(1)
    }
}
