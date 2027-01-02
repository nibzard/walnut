import Charts
import SwiftUI

struct NutView: Decodable, Identifiable, Equatable, Sendable {
    let id: Int64
    let blocks: [ViewBlock]

    private enum CodingKeys: String, CodingKey { case id, blocks }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(Int64.self, forKey: .id)
        blocks = ViewBlock.parse(try c.decode(String.self, forKey: .blocks))
    }

    static func == (left: NutView, right: NutView) -> Bool { left.id == right.id }
}

enum ViewValue: Codable, Hashable, Comparable {
    case number(Double)
    case text(String)
    case flag(Bool)
    case none

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let value = try? c.decode(Bool.self) {
            self = .flag(value)
        } else if let value = try? c.decode(Double.self) {
            self = .number(value)
        } else if let value = try? c.decode(String.self) {
            self = .text(value)
        } else {
            self = .none
        }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .number(let value):
            if let whole = Int64(exactly: value) { try c.encode(whole) } else { try c.encode(value) }
        case .text(let value): try c.encode(value)
        case .flag(let value): try c.encode(value)
        case .none: try c.encodeNil()
        }
    }

    var number: Double? {
        if case .number(let value) = self { return value }
        return nil
    }

    var label: String { label(digits: 0...2) }

    func label(digits: ClosedRange<Int>) -> String {
        switch self {
        case .number(let value):
            return value.formatted(.number.precision(.fractionLength(digits)).grouping(abs(value) < 10_000 ? .never : .automatic))
        case .text(let value): return value
        case .flag(let value): return value ? "Yes" : "No"
        case .none: return ""
        }
    }

    static func digits(in values: [ViewValue]) -> ClosedRange<Int> {
        let needed = values.compactMap(\.number).map { value in
            (0...2).first { abs(value * pow(10, Double($0)) - (value * pow(10, Double($0))).rounded()) < 0.001 } ?? 2
        }.max() ?? 0
        return needed...needed
    }

    private var rank: Int {
        switch self {
        case .none: return 0
        case .flag: return 1
        case .number: return 2
        case .text: return 3
        }
    }

    static func < (left: ViewValue, right: ViewValue) -> Bool {
        switch (left, right) {
        case (.number(let a), .number(let b)): return a < b
        case (.text(let a), .text(let b)): return a.localizedStandardCompare(b) == .orderedAscending
        default: return left.rank < right.rank
        }
    }
}

typealias ViewRow = [String: ViewValue]

struct ViewBlock: Decodable {
    struct Stat: Decodable {
        let label: ViewValue
        let value: ViewValue
        let note: ViewValue?
    }

    struct Column: Decodable, Hashable {
        let key: String
        let heading: String

        init(key: String, heading: String? = nil) {
            self.key = key
            self.heading = heading ?? Self.words(key)
        }

        private static func words(_ key: String) -> String {
            var words = key.split(separator: "_").map(String.init)
            let signs = ["eur": "€", "usd": "$", "gbp": "£"]
            if words.count > 1, let last = words.last {
                if let sign = signs[last.lowercased()] {
                    words[words.count - 1] = "(\(sign))"
                } else if CalculatorRow.units.contains(last.lowercased()) {
                    words[words.count - 1] = "(\(last))"
                }
            }
            return words.joined(separator: " ").sentenceCased
        }

        init(from decoder: Decoder) throws {
            if let pair = try? decoder.singleValueContainer().decode([String].self), let key = pair.first {
                self.init(key: key, heading: pair.count > 1 ? pair[1] : nil)
            } else {
                self.init(key: try decoder.singleValueContainer().decode(String.self))
            }
        }
    }

    struct Choice: Decodable, Hashable {
        let label: String
        let value: ViewValue

        private enum Key: String, CodingKey { case label, value }

        init(from decoder: Decoder) throws {
            if let c = try? decoder.container(keyedBy: Key.self) {
                value = try c.decode(ViewValue.self, forKey: .value)
                label = (try? c.decode(ViewValue.self, forKey: .label))?.label ?? value.label
            } else {
                value = try ViewValue(from: decoder)
                label = value.label
            }
        }
    }

    struct Shape: Decodable {
        let shape: String
        let x: Double
        let y: Double
        let x2, y2, w, h, r, rx, ry: Double?
        let text: ViewValue?
        let color: String?
    }

    struct Drawing: Decodable {
        let width: Double
        let height: Double
        let shapes: [Shape]
    }

    struct Chart {
        let kind: String
        let title: String
        let rows: [ViewRow]
        let x, y: String
        let by: String?
    }

    enum Content {
        case stats([Stat])
        case chart(Chart)
        case table([ViewRow], [Column])
        case text(String)
        case choice(name: String, label: String, [Choice], start: ViewValue?)
        case slider(name: String, label: String, ClosedRange<Double>, step: Double, start: Double)
        case button(String, say: String)
        case draw(Drawing)
        case image(ReplyPhoto)
        case unknown
    }

    let content: Content

    private enum Key: String, CodingKey {
        case stats, chart, title, data, x, y, by, table, columns, text, input, label, choices, value, min, max, step, button, say, draw, image
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        func read<T: Decodable>(_ type: T.Type, _ key: Key) -> T? { try? c.decode(type, forKey: key) }
        let title = read(ViewValue.self, .title)?.label ?? ""
        if let id = read(Int64.self, .image) {
            content = .image(ReplyPhoto(id: id, label: title.isEmpty ? "Image" : title))
        } else if let kind = read(String.self, .chart), let x = read(String.self, .x), let y = read(String.self, .y) {
            content = .chart(Chart(kind: kind, title: title, rows: read([ViewRow].self, .data) ?? [], x: x, y: y, by: read(String.self, .by)))
        } else if c.contains(.table) {
            let rows = read([ViewRow].self, .table) ?? []
            let keys = Set(rows.flatMap(\.keys)).sorted().map { Column(key: $0) }
            content = .table(rows, read([Column].self, .columns).flatMap { $0.isEmpty ? nil : $0 } ?? keys)
        } else if let stats = read([Stat].self, .stats) {
            content = .stats(stats)
        } else if let drawing = read(Drawing.self, .draw), drawing.width > 0, drawing.height > 0 {
            content = .draw(drawing)
        } else if let name = read(String.self, .input) {
            let label = read(ViewValue.self, .label)?.label ?? Column(key: name).heading
            let start = read(ViewValue.self, .value)
            if let choices = read([Choice].self, .choices), !choices.isEmpty {
                content = .choice(name: name, label: label, choices, start: start)
            } else if let low = read(Double.self, .min), let high = read(Double.self, .max), low < high {
                let step = read(Double.self, .step).flatMap { $0 > 0 && $0 <= high - low ? $0 : nil }
                    ?? (high - low >= 20 ? 1 : (high - low) / 100)
                content = .slider(name: name, label: label, low...high, step: step, start: start?.number ?? low)
            } else {
                content = .unknown
            }
        } else if let label = read(ViewValue.self, .button)?.label, let say = read(String.self, .say) {
            content = .button(label, say: say)
        } else if let text = read(ViewValue.self, .text)?.label {
            content = .text(text)
        } else {
            content = .unknown
        }
    }

    static func parse(_ json: String) -> [ViewBlock] {
        (try? JSONDecoder().decode([ViewBlock].self, from: Data(json.utf8))) ?? []
    }
}

enum ViewPalette {
    static let series: [Color] = [
        WalnutTheme.dynamic(light: 0x9A5B3C, dark: 0xC98A68),
        WalnutTheme.dynamic(light: 0x2F7F9E, dark: 0x66B1CE),
        WalnutTheme.dynamic(light: 0x5B8C2A, dark: 0x93C262),
        WalnutTheme.dynamic(light: 0xC08A1E, dark: 0xE3B352),
        WalnutTheme.dynamic(light: 0x8C5480, dark: 0xC28AB5),
        WalnutTheme.dynamic(light: 0x5E6B78, dark: 0x9DABB9)
    ]

    private static let names: [String: Color] = [
        "brown": series[0], "blue": series[1], "green": series[2], "yellow": series[3], "purple": series[4],
        "gray": series[5], "grey": series[5], "orange": WalnutTheme.glow, "black": WalnutTheme.ink,
        "tan": WalnutTheme.dynamic(light: 0xB08D57, dark: 0xCBAE80), "white": WalnutTheme.surface, "red": WalnutTheme.dynamic(light: 0xB3402E, dark: 0xE58473),
        "teal": WalnutTheme.dynamic(light: 0x2A7F74, dark: 0x66BDB1), "pink": WalnutTheme.dynamic(light: 0xB65476, dark: 0xE394AF)
    ]

    static func color(_ name: String?) -> Color {
        guard let name = name?.lowercased() else { return series[0] }
        if let color = names[name] { return color }
        let hex = name.dropFirst()
        guard name.hasPrefix("#"), hex.count == 6, let value = UInt32(hex, radix: 16) else { return series[0] }
        return WalnutTheme.dynamic(light: value, dark: value)
    }
}

struct ReplyView: View {
    let store: NutStore
    let nut: NutRecord
    let view: NutView
    let canSay: Bool
    let onSay: (String) -> Void

    @State private var blocks: [ViewBlock]
    @State private var values: ViewRow = [:]
    @State private var problem: String?
    @State private var isDrawing = false

    init(store: NutStore, nut: NutRecord, view: NutView, canSay: Bool, onSay: @escaping (String) -> Void) {
        self.store = store
        self.nut = nut
        self.view = view
        self.canSay = canSay
        self.onSay = onSay
        _blocks = State(initialValue: view.blocks)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                row(block.content)
            }
            if let problem {
                Label(problem, systemImage: "exclamationmark.triangle")
                    .font(.footnote)
                    .foregroundStyle(WalnutTheme.caution)
            }
        }
        .foregroundStyle(WalnutTheme.ink)
        .frame(maxWidth: .infinity, alignment: .leading)
        .onChange(of: values) { redraw() }
    }

    @ViewBuilder
    private func row(_ content: ViewBlock.Content) -> some View {
        switch content {
        case .stats(let stats): StatCards(stats: stats)
        case .chart(let chart): ChartCard(chart: chart)
        case .table(let rows, let columns): ViewTable(rows: rows, columns: columns)
        case .text(let text): ChatTextView(text: text)
        case .choice(let name, let label, let choices, let start):
            ChoiceRow(label: label, choices: choices, value: binding(name, start ?? choices[0].value))
        case .slider(let name, let label, let range, let step, let start):
            SliderRow(label: label, range: range, step: step, value: binding(name, .number(start)))
        case .button(let label, let say):
            Button(label) { onSay(say) }
                .font(.body.weight(.medium))
                .padding(.horizontal, 18)
                .frame(minHeight: 44)
                .background(WalnutTheme.pill, in: Capsule())
                .overlay { Capsule().strokeBorder(WalnutTheme.border) }
                .buttonStyle(.plain)
                .disabled(!canSay)
                .opacity(canSay ? 1 : 0.5)
        case .image(let photo): ReplyPhotosView(store: store, nut: nut, photos: [photo])
        case .draw(let drawing): DrawingCard(drawing: drawing)
        case .unknown: EmptyView()
        }
    }

    private func binding(_ name: String, _ start: ViewValue) -> Binding<ViewValue> {
        Binding { values[name] ?? start } set: { values[name] = $0 }
    }

    private func redraw() {
        guard !isDrawing else { return }
        isDrawing = true
        Task {
            var drawn: ViewRow
            repeat {
                drawn = values
                let (path, id, input) = (nut.url.path, view.id, drawn)
                let result = await Task.detached(priority: .userInitiated) {
                    Result { try RustBridge.redraw(path: path, view: id, values: input) }
                }.value
                switch result {
                case .success(let json):
                    blocks = ViewBlock.parse(json)
                    problem = nil
                case .failure(let error):
                    problem = error.localizedDescription
                }
            } while drawn != values
            isDrawing = false
        }
    }
}

private struct StatCards: View {
    let stats: [ViewBlock.Stat]
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let width: CGFloat = typeSize.isAccessibilitySize ? 260 : 140
        LazyVGrid(columns: [GridItem(.adaptive(minimum: width), spacing: 10, alignment: .top)], spacing: 10) {
            ForEach(Array(stats.enumerated()), id: \.offset) { _, stat in
                VStack(alignment: .leading, spacing: 4) {
                    Text(stat.label.label)
                        .font(.subheadline)
                        .foregroundStyle(WalnutTheme.inkMuted)
                        .lineLimit(2)
                    Text(stat.value.label)
                        .font(.system(.title, design: .rounded).weight(.semibold))
                        .monospacedDigit()
                        .lineLimit(1)
                        .minimumScaleFactor(0.5)
                        .contentTransition(.numericText())
                    if let note = stat.note?.label, !note.isEmpty {
                        Text(note)
                            .font(.footnote)
                            .foregroundStyle(WalnutTheme.inkMuted)
                            .lineLimit(2)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .padding(14)
                .background(WalnutTheme.surface, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                .accessibilityElement(children: .combine)
            }
        }
    }
}

private struct ChartCard: View {
    let chart: ViewBlock.Chart

    private struct Mark: Identifiable {
        let id: Int
        let x: ViewValue
        let y: Double
        let series: String
    }

    private var marks: [Mark] {
        let groups = Set(chart.rows.compactMap { row in chart.by.flatMap { row[$0]?.label } })
        let by = ["bar", "point"].contains(chart.kind) && groups.count > ViewPalette.series.count ? nil : chart.by
        return chart.rows.enumerated().compactMap { index, row in
            guard let y = row[chart.y]?.number, let x = row[chart.x], x != .none else { return nil }
            return Mark(id: index, x: x, y: y, series: by.flatMap { row[$0]?.label } ?? "")
        }
    }

    var body: some View {
        let marks = marks
        let groups = marks.reduce(into: [String]()) { if !$0.contains($1.series) { $0.append($1.series) } }
        let names = marks.reduce(into: [String]()) { if !$0.contains($1.x.label) { $0.append($1.x.label) } }
        let isWide = chart.kind == "bar" && names.count > 2 && (names.map(\.count).max() ?? 0) > 6
            && marks.contains { $0.x.number == nil }
        VStack(alignment: .leading, spacing: 12) {
            if !chart.title.isEmpty {
                Text(chart.title).font(.subheadline).foregroundStyle(WalnutTheme.inkMuted)
            }
            if marks.isEmpty {
                Text("Nothing to show").foregroundStyle(WalnutTheme.inkMuted)
            } else if chart.kind == "pie" {
                pie(marks, names: names)
            } else if isWide {
                styled(Chart(marks) { mark in
                    BarMark(x: .value(heading(chart.y), mark.y), y: .value(heading(chart.x), mark.x.label))
                        .foregroundStyle(by: .value("Group", mark.series))
                        .cornerRadius(4)
                }, groups: groups, names: names)
                .frame(height: min(560, CGFloat(names.count) * 34 + 30))
            } else {
                let isContinuous = (chart.kind != "bar" || names.count > 24) && marks.allSatisfy { $0.x.number != nil }
                styled(Chart(marks) { mark in
                    if isContinuous, let x = mark.x.number {
                        content(mark, x: .value(heading(chart.x), x))
                    } else {
                        content(mark, x: .value(heading(chart.x), mark.x.label))
                    }
                }, groups: groups, names: names)
                .chartXAxisLabel(heading(chart.x), alignment: .center)
                .chartYAxisLabel(heading(chart.y))
                .frame(height: 220)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(14)
        .background(WalnutTheme.surface, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(chart.title.isEmpty ? "Chart" : "Chart: \(chart.title)")
    }

    private func heading(_ key: String) -> String { ViewBlock.Column(key: key).heading }

    @ChartContentBuilder
    private func content<X: Plottable>(_ mark: Mark, x: PlottableValue<X>) -> some ChartContent {
        let y = PlottableValue.value(heading(chart.y), mark.y)
        let group = PlottableValue.value("Group", mark.series)
        switch chart.kind {
        case "line":
            LineMark(x: x, y: y).foregroundStyle(by: group).lineStyle(StrokeStyle(lineWidth: 2.5, lineCap: .round))
            PointMark(x: x, y: y).foregroundStyle(by: group).symbolSize(28)
        case "area":
            AreaMark(x: x, y: y).foregroundStyle(by: group).opacity(0.35)
            LineMark(x: x, y: y).foregroundStyle(by: group)
        case "point":
            PointMark(x: x, y: y).foregroundStyle(by: group).symbolSize(64).opacity(0.85)
        default:
            BarMark(x: x, y: y).foregroundStyle(by: group).cornerRadius(4)
        }
    }

    private func styled(_ chart: some View, groups: [String], names: [String]) -> some View {
        chart
            .chartForegroundStyleScale(domain: groups, range: groups.indices.map { ViewPalette.series[$0 % ViewPalette.series.count] })
            .chartLegend(groups.count > 1 && groups != names ? .visible : .hidden)
    }

    private func pie(_ marks: [Mark], names: [String]) -> some View {
        styled(Chart(marks) { mark in
            SectorMark(angle: .value(heading(chart.y), mark.y), innerRadius: .ratio(0.58), angularInset: 1.5)
                .foregroundStyle(by: .value(heading(chart.x), mark.x.label))
                .cornerRadius(4)
        }, groups: names, names: [])
        .frame(height: 260)
    }
}

private struct ViewTable: View {
    let rows: [ViewRow]
    let columns: [ViewBlock.Column]
    @State private var sorted: ViewBlock.Column?
    @State private var isDescending = false
    @State private var search = ""
    @State private var showsAll = false

    private static let firstRows = 12

    private var shown: [ViewRow] {
        var result = rows
        if !search.isEmpty {
            result = result.filter { row in columns.contains { row[$0.key]?.label.localizedStandardContains(search) == true } }
        }
        if let key = sorted?.key {
            result.sort { left, right in
                let (a, b) = (left[key] ?? .none, right[key] ?? .none)
                return isDescending ? b < a : a < b
            }
        }
        return result
    }

    var body: some View {
        let shown = shown
        VStack(alignment: .leading, spacing: 10) {
            if rows.count > 8 {
                HStack(spacing: 8) {
                    Image(systemName: "magnifyingglass").foregroundStyle(WalnutTheme.inkMuted)
                    TextField("Search \(rows.count) rows", text: $search)
                        .autocorrectionDisabled()
                        .submitLabel(.done)
                }
                .padding(.horizontal, 12)
                .frame(minHeight: 44)
                .background(WalnutTheme.surface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            }
            if columns.count <= 3 {
                grid(shown)
            } else {
                ScrollView(.horizontal) { grid(shown) }
                    .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
            }
            if shown.isEmpty {
                Text(rows.isEmpty ? "No rows" : "No match").foregroundStyle(WalnutTheme.inkMuted)
            } else if shown.count > Self.firstRows {
                Button(showsAll ? "Show fewer" : "Show all \(shown.count)") { showsAll.toggle() }
                    .foregroundStyle(WalnutTheme.glow)
                    .frame(minHeight: 44)
            }
        }
    }

    private func grid(_ shown: [ViewRow]) -> some View {
        let numbers = Set(columns.filter { column in rows.contains { $0[column.key]?.number != nil } }.map(\.key))
        let digits = Dictionary(uniqueKeysWithValues: numbers.map { key in (key, ViewValue.digits(in: rows.compactMap { $0[key] })) })
        return Grid(alignment: .topLeading, horizontalSpacing: columns.count > 3 ? 14 : 18, verticalSpacing: 0) {
            GridRow {
                ForEach(columns, id: \.self) { column in
                    Button {
                        isDescending = sorted == column ? !isDescending : false
                        sorted = column
                    } label: {
                        HStack(spacing: 4) {
                            Text(column.heading)
                            if sorted == column {
                                Image(systemName: isDescending ? "chevron.down" : "chevron.up").font(.caption2.bold())
                            }
                        }
                        .font(.subheadline)
                        .foregroundStyle(sorted == column ? WalnutTheme.ink : WalnutTheme.inkMuted)
                        .frame(maxWidth: .infinity, minHeight: 44, alignment: numbers.contains(column.key) ? .trailing : .leading)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Sort by \(column.heading)")
                    .accessibilityValue(sorted == column ? (isDescending ? "Descending" : "Ascending") : "")
                }
            }
            ForEach(Array(shown.prefix(showsAll ? shown.count : Self.firstRows).enumerated()), id: \.offset) { _, row in
                Divider().overlay(WalnutTheme.border).gridCellUnsizedAxes(.horizontal)
                GridRow {
                    ForEach(columns, id: \.self) { column in
                        let value = row[column.key]?.label(digits: digits[column.key] ?? 0...2) ?? ""
                        Text(value)
                            .monospacedDigit()
                            .fixedSize(horizontal: false, vertical: true)
                            .frame(maxWidth: .infinity, alignment: numbers.contains(column.key) ? .trailing : .leading)
                            .padding(.vertical, 9)
                            .accessibilityLabel("\(column.heading): \(value)")
                    }
                }
            }
        }
    }
}

private struct ChoiceRow: View {
    let label: String
    let choices: [ViewBlock.Choice]
    @Binding var value: ViewValue

    var body: some View {
        HStack {
            Text(label)
            Spacer()
            Picker(label, selection: $value) {
                ForEach(choices, id: \.self) { Text($0.label).tag($0.value) }
            }
            .pickerStyle(.menu)
            .tint(WalnutTheme.glow)
        }
        .frame(minHeight: 44)
    }
}

private struct SliderRow: View {
    let label: String
    let range: ClosedRange<Double>
    let step: Double
    @Binding var value: ViewValue

    var body: some View {
        let number = Binding { min(max(value.number ?? range.lowerBound, range.lowerBound), range.upperBound) }
            set: { value = .number($0) }
        VStack(alignment: .leading, spacing: 2) {
            LabeledContent(label) {
                Text(ViewValue.number(number.wrappedValue).label)
                    .monospacedDigit()
                    .foregroundStyle(WalnutTheme.ink)
            }
            Slider(value: number, in: range, step: step) { Text(label) }
                .tint(WalnutTheme.glow)
        }
    }
}

private struct DrawingCard: View {
    let drawing: ViewBlock.Drawing
    @ScaledMetric(relativeTo: .footnote) private var textSize: CGFloat = 13

    private var bounds: CGRect {
        let bounds = drawing.shapes.reduce(CGRect.null) { bounds, shape in
            let box: CGRect
            switch shape.shape {
            case "rect": box = CGRect(x: shape.x, y: shape.y, width: shape.w ?? 0, height: shape.h ?? 0)
            case "circle", "ellipse":
                let (rx, ry) = (shape.rx ?? shape.r ?? 0, shape.ry ?? shape.r ?? 0)
                box = CGRect(x: shape.x - rx, y: shape.y - ry, width: rx * 2, height: ry * 2)
            case "line":
                let (x, y) = (shape.x2 ?? shape.x, shape.y2 ?? shape.y)
                box = CGRect(x: min(x, shape.x), y: min(y, shape.y), width: abs(x - shape.x), height: abs(y - shape.y))
            default: box = CGRect(x: shape.x, y: shape.y, width: 0, height: 0)
            }
            return bounds.union(box)
        }
        guard !bounds.isNull, bounds.width > 0, bounds.height > 0 else {
            return CGRect(x: 0, y: 0, width: drawing.width, height: drawing.height)
        }
        let edge = max(bounds.width, bounds.height) * 0.02
        return bounds.insetBy(dx: -edge, dy: -edge)
    }

    var body: some View {
        let bounds = bounds
        let words = drawing.shapes.compactMap { $0.shape == "text" ? $0.text?.label : nil }
        Canvas { context, size in
            let scale = min(size.width / bounds.width, size.height / bounds.height)
            for shape in drawing.shapes { draw(shape, from: bounds.origin, scale: scale, size: size, in: &context) }
        }
        .aspectRatio(min(4, max(0.5, bounds.width / bounds.height)), contentMode: .fit)
        .frame(maxWidth: .infinity, maxHeight: 420)
        .padding(14)
        .background(WalnutTheme.surface, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .accessibilityElement()
        .accessibilityAddTraits(.isImage)
        .accessibilityLabel(words.isEmpty ? "Drawing" : "Drawing: \(words.joined(separator: ", "))")
    }

    private func draw(_ shape: ViewBlock.Shape, from origin: CGPoint, scale: CGFloat, size: CGSize, in context: inout GraphicsContext) {
        let (x, y) = ((shape.x - origin.x) * scale, (shape.y - origin.y) * scale)
        let color = shape.color == nil && shape.shape == "text" ? WalnutTheme.ink : ViewPalette.color(shape.color)
        func fill(_ path: Path) {
            context.fill(path, with: .color(color.opacity(0.22)))
            context.stroke(path, with: .color(color), lineWidth: 1.5)
        }
        switch shape.shape {
        case "rect":
            fill(Path(roundedRect: CGRect(x: x, y: y, width: (shape.w ?? 0) * scale, height: (shape.h ?? 0) * scale), cornerRadius: 3))
        case "circle", "ellipse":
            let (rx, ry) = ((shape.rx ?? shape.r ?? 0) * scale, (shape.ry ?? shape.r ?? 0) * scale)
            fill(Path(ellipseIn: CGRect(x: x - rx, y: y - ry, width: rx * 2, height: ry * 2)))
        case "line":
            var path = Path()
            path.move(to: CGPoint(x: x, y: y))
            path.addLine(to: CGPoint(x: ((shape.x2 ?? shape.x) - origin.x) * scale, y: ((shape.y2 ?? shape.y) - origin.y) * scale))
            context.stroke(path, with: .color(color), lineWidth: 2)
        default:
            let text = context.resolve(Text(shape.text?.label ?? "").font(.system(size: textSize, weight: .medium)).foregroundStyle(color))
            let box = text.measure(in: size)
            let left = max(0, min(x, size.width - box.width))
            let top = max(0, min(y + textSize * 0.25 - box.height, size.height - box.height))
            context.draw(text, in: CGRect(origin: CGPoint(x: left, y: top), size: box))
        }
    }
}
