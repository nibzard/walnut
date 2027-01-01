import SwiftUI
import UIKit

enum ChatBlock: Equatable {
    case heading(level: Int, text: String)
    case paragraph(String)
    case item(marker: String, depth: Int, text: String)
    case quote(String)
    case code(language: String, text: String)
    case table([[String]])
    case rule

    static func parse(_ text: String) -> [ChatBlock] {
        let lines = text.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
        var result: [ChatBlock] = []
        var paragraph: [String] = []
        var quote: [String] = []
        var index = 0

        func flush() {
            if !paragraph.isEmpty { result.append(.paragraph(paragraph.joined(separator: "\n"))) }
            if !quote.isEmpty { result.append(.quote(quote.joined(separator: "\n"))) }
            paragraph.removeAll()
            quote.removeAll()
        }

        while index < lines.count {
            let line = lines[index]
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            index += 1

            if let fence = ["```", "~~~"].first(where: trimmed.hasPrefix) {
                flush()
                var code: [String] = []
                while index < lines.count, lines[index].trimmingCharacters(in: .whitespaces) != fence {
                    code.append(lines[index])
                    index += 1
                }
                index += 1
                let language = trimmed.dropFirst(3).trimmingCharacters(in: .whitespaces)
                result.append(.code(language: language, text: code.joined(separator: "\n")))
            } else if trimmed.isEmpty {
                flush()
            } else if trimmed.hasPrefix(">") {
                if !paragraph.isEmpty { flush() }
                quote.append(trimmed.dropFirst().trimmingCharacters(in: .whitespaces))
            } else if trimmed.contains("|"), index < lines.count, isDivider(lines[index]) {
                flush()
                var rows = [cells(trimmed)]
                index += 1
                while index < lines.count, lines[index].contains("|") {
                    rows.append(cells(lines[index]))
                    index += 1
                }
                let width = rows[0].count
                result.append(.table(rows.map { row in
                    (0..<width).map { $0 < row.count ? row[$0] : "" }
                }))
            } else if let heading = heading(trimmed) {
                flush()
                result.append(heading)
            } else if trimmed.count >= 3, ["-", "*", "_"].contains(where: { mark in trimmed.allSatisfy { String($0) == mark } }) {
                flush()
                result.append(.rule)
            } else if let (marker, body) = listItem(trimmed) {
                flush()
                let indent = line.prefix { $0 == " " || $0 == "\t" }.reduce(0) { $0 + ($1 == "\t" ? 4 : 1) }
                result.append(.item(marker: marker, depth: min(3, (indent + 1) / 2), text: body))
            } else if !quote.isEmpty {
                quote.append(trimmed)
            } else {
                paragraph.append(trimmed)
            }
        }
        flush()
        return result
    }

    static func tickable(in blocks: [ChatBlock], lists: [Int]) -> Set<Int> {
        var result: Set<Int> = []
        var list = -1
        var isOpen = false
        for (index, block) in blocks.enumerated() {
            guard case .item(let marker, _, _) = block, ["•", "☐", "☑"].contains(marker) else {
                isOpen = false
                continue
            }
            if !isOpen {
                list += 1
                isOpen = true
            }
            if marker != "•" || lists.contains(list) { result.insert(index) }
        }
        return result
    }

    private static func heading(_ line: String) -> ChatBlock? {
        let level = line.prefix { $0 == "#" }.count
        guard (1...6).contains(level), line.dropFirst(level).first == " " else { return nil }
        return .heading(level: level, text: line.dropFirst(level).trimmingCharacters(in: .whitespaces))
    }

    private static func listItem(_ line: String) -> (String, String)? {
        for mark in ["- ", "* ", "+ "] where line.hasPrefix(mark) {
            let body = line.dropFirst(2).trimmingCharacters(in: .whitespaces)
            if body.hasPrefix("[ ] ") { return ("☐", String(body.dropFirst(4))) }
            if body.lowercased().hasPrefix("[x] ") { return ("☑", String(body.dropFirst(4))) }
            return ("•", body)
        }
        let digits = line.prefix { $0.isNumber }
        let rest = line.dropFirst(digits.count)
        guard !digits.isEmpty, digits.count < 4, rest.hasPrefix(". ") || rest.hasPrefix(") ") else { return nil }
        return ("\(digits).", rest.dropFirst(2).trimmingCharacters(in: .whitespaces))
    }

    private static func isDivider(_ line: String) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        return trimmed.contains("-") && trimmed.contains("|") && trimmed.allSatisfy { "|-: ".contains($0) }
    }

    private static func cells(_ line: String) -> [String] {
        var text = line.trimmingCharacters(in: .whitespaces)
        if text.hasPrefix("|") { text.removeFirst() }
        if text.hasSuffix("|") { text.removeLast() }
        return text.replacingOccurrences(of: "\\|", with: "\u{1}")
            .components(separatedBy: "|")
            .map { $0.replacingOccurrences(of: "\u{1}", with: "|").trimmingCharacters(in: .whitespaces) }
    }
}

struct ChatTextView: View {
    let text: String
    var checklists: [Int] = []
    var tickKey: String?

    var body: some View {
        let blocks = ChatBlock.parse(text)
        let tickable = tickKey == nil ? [] : ChatBlock.tickable(in: blocks, lists: checklists)
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { index, block in
                row(block, index: index, isTickable: tickable.contains(index))
                    .padding(.top, index == 0 ? 0 : spacing(before: block, after: blocks[index - 1]))
            }
        }
        .foregroundStyle(WalnutTheme.ink)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func row(_ block: ChatBlock, index: Int, isTickable: Bool) -> some View {
        if isTickable, let tickKey, case .item(let marker, let depth, let text) = block {
            TickRow(text: text, depth: depth, key: "\(tickKey).\(index)", startsTicked: marker == "☑")
        } else {
            view(for: block)
        }
    }

    private func spacing(before block: ChatBlock, after previous: ChatBlock) -> CGFloat {
        switch (previous, block) {
        case (.item, .item): return 6
        case (_, .heading): return 20
        case (.heading, _): return 8
        default: return 12
        }
    }

    @ViewBuilder
    private func view(for block: ChatBlock) -> some View {
        switch block {
        case .heading(let level, let text):
            Self.inline(text)
                .font(level <= 2 ? .title3.weight(.semibold) : .headline)
                .accessibilityAddTraits(.isHeader)
        case .paragraph(let text):
            Self.inline(text).lineSpacing(2)
        case .item(let marker, let depth, let text):
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(marker)
                    .monospacedDigit()
                    .foregroundStyle(WalnutTheme.inkMuted)
                    .frame(minWidth: 18, alignment: .trailing)
                Self.inline(text).lineSpacing(2)
            }
            .padding(.leading, CGFloat(depth) * 18)
            .accessibilityElement(children: .combine)
        case .quote(let text):
            Self.inline(text)
                .foregroundStyle(WalnutTheme.inkMuted)
                .padding(.leading, 14)
                .overlay(alignment: .leading) {
                    Capsule().fill(WalnutTheme.border).frame(width: 3)
                }
        case .code(let language, let text):
            CodeBlockView(language: language, text: text)
        case .table(let rows):
            TableBlockView(rows: rows)
        case .rule:
            Divider().overlay(WalnutTheme.border)
        }
    }

    static func inline(_ source: String) -> Text {
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        guard var text = try? AttributedString(markdown: source, options: options) else { return Text(source) }
        for run in text.runs where run.link != nil {
            text[run.range].swiftUI.underlineStyle = .single
        }
        return Text(text)
    }
}

private struct CodeBlockView: View {
    let language: String
    let text: String
    @State private var copied = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(language.isEmpty ? "Code" : language)
                    .font(.caption)
                    .foregroundStyle(WalnutTheme.inkMuted)
                Spacer()
                Button {
                    UIPasteboard.general.string = text
                    copied = true
                } label: {
                    Image(systemName: copied ? "checkmark" : "doc.on.doc")
                        .font(.footnote)
                        .foregroundStyle(WalnutTheme.inkMuted)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(copied ? "Code copied" : "Copy code")
            }
            .padding(.leading, 14)
            ScrollView(.horizontal) {
                Text(text)
                    .font(.callout.monospaced())
                    .padding(.horizontal, 14)
                    .padding(.bottom, 14)
            }
            .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        }
        .background(WalnutTheme.surface, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .task(id: copied) {
            guard copied else { return }
            try? await Task.sleep(for: .seconds(2))
            copied = false
        }
    }
}

private struct TableBlockView: View {
    let rows: [[String]]

    var body: some View {
        let columns = rows[0].count
        if columns <= 3 {
            grid(cellWidth: nil)
        } else {
            ScrollView(.horizontal) {
                grid(cellWidth: 190)
            }
            .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        }
    }

    private func grid(cellWidth: CGFloat?) -> some View {
        Grid(alignment: .topLeading, horizontalSpacing: 18, verticalSpacing: 0) {
            ForEach(Array(rows.enumerated()), id: \.offset) { index, row in
                GridRow {
                    ForEach(Array(row.enumerated()), id: \.offset) { column, cell in
                        ChatTextView.inline(cell)
                            .font(index == 0 ? .subheadline : .body)
                            .foregroundStyle(index == 0 ? WalnutTheme.inkMuted : WalnutTheme.ink)
                            .fixedSize(horizontal: false, vertical: true)
                            .frame(maxWidth: cellWidth ?? .infinity, alignment: .leading)
                            .padding(.vertical, 9)
                            .accessibilityLabel(index > 0 && !rows[0][column].isEmpty ? "\(rows[0][column]): \(cell)" : cell)
                    }
                }
                Divider().overlay(WalnutTheme.border).gridCellUnsizedAxes(.horizontal)
            }
        }
    }
}
