import CoreText
import UIKit

struct Metrics {
    static let margin: CGFloat = 8

    let regular: CTFont
    let bold: CTFont
    let italic: CTFont
    let boldItalic: CTFont
    let icons: CTFont
    let cell: CGSize
    let ascent: CGFloat

    init(size: CGFloat) {
        func font(_ weight: UIFont.Weight, italic: Bool) -> CTFont {
            let base = UIFont.monospacedSystemFont(ofSize: size, weight: weight)
            var descriptor = base.fontDescriptor
            if italic, let slanted = descriptor.withSymbolicTraits([.traitItalic, .traitMonoSpace]) {
                descriptor = slanted
            }
            return UIFont(descriptor: descriptor, size: size)
        }
        regular = font(.regular, italic: false)
        bold = font(.bold, italic: false)
        italic = font(.regular, italic: true)
        boldItalic = font(.bold, italic: true)
        icons = CTFontCreateWithName("HackNFM-Regular" as CFString, size, nil)
        ascent = CTFontGetAscent(regular)
        var character: UniChar = 0x4D
        var glyph = CGGlyph()
        CTFontGetGlyphsForCharacters(regular, &character, &glyph, 1)
        let width = CTFontGetAdvancesForGlyphs(regular, .horizontal, &glyph, nil, 1)
        cell = CGSize(width: width, height: ceil(ascent + CTFontGetDescent(regular)) + 2)
    }

    func font(for run: Run) -> CTFont {
        // Prompt and file icons are private use characters.
        if run.text.unicodeScalars.first?.properties.generalCategory == .privateUse { return icons }
        return switch (run.bold, run.italic) {
        case (false, false): regular
        case (true, false): bold
        case (false, true): italic
        case (true, true): boldItalic
        }
    }
}

/// Draws the visible rows.
final class TerminalCanvas: UIView {
    let metrics = Metrics(size: UIFontMetrics(forTextStyle: .footnote).scaledValue(for: 12.5))
    var snapshot: Snapshot? { didSet { setNeedsDisplay() } }
    var selection: Selection? { didSet { if selection != oldValue { setNeedsDisplay() } } }
    var origin: CGFloat = 0

    init() {
        super.init(frame: .zero)
        isOpaque = true
        backgroundColor = .black
        contentMode = .redraw
        isUserInteractionEnabled = false
        isAccessibilityElement = true
        accessibilityLabel = "Terminal"
    }

    override var accessibilityValue: String? {
        get { snapshot?.rows.map { $0.runs.map(\.text).joined() }.joined(separator: "\n") }
        set {}
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private func frame(row: Int, column: UInt32, width: UInt32) -> CGRect {
        CGRect(
            x: Metrics.margin + CGFloat(column) * metrics.cell.width,
            y: origin + CGFloat(row) * metrics.cell.height,
            width: CGFloat(width) * metrics.cell.width, height: metrics.cell.height)
    }

    override func draw(_ rect: CGRect) {
        guard let snapshot, let context = UIGraphicsGetCurrentContext() else { return }
        context.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        for (index, row) in snapshot.rows.enumerated() {
            for run in row.runs {
                if let background = run.background {
                    UIColor(rgb: background).setFill()
                    context.fill(frame(row: index, column: run.column, width: run.width))
                }
            }
            if let selected = selectedColumns(in: row, index: index) {
                UIColor.tintColor.withAlphaComponent(0.4).setFill()
                context.fill(
                    frame(row: index, column: selected.lowerBound, width: UInt32(selected.count)))
            }
            for run in row.runs where !run.text.allSatisfy(\.isWhitespace) {
                draw(run, in: frame(row: index, column: run.column, width: run.width), context)
            }
        }
        drawCursor(snapshot, context)
    }

    private func draw(_ run: Run, in frame: CGRect, _ context: CGContext) {
        let color = UIColor(rgb: run.foreground)
        let isSymbol = run.width == 1 && !run.text.utf8.allSatisfy { $0 < 0x80 }
        let text = NSAttributedString(
            string: isSymbol ? run.text + "\u{FE0E}" : run.text,
            attributes: [.font: metrics.font(for: run), .foregroundColor: color, .ligature: 0])
        let line = CTLineCreateWithAttributedString(text)
        context.saveGState()
        context.translateBy(x: frame.minX, y: frame.minY + 1 + metrics.ascent)
        let width = CTLineGetTypographicBounds(line, nil, nil, nil)
        if isSymbol, width > frame.width { context.scaleBy(x: frame.width / width, y: frame.width / width) }
        context.textPosition = .zero
        CTLineDraw(line, context)
        context.restoreGState()
        color.setFill()
        if run.underline || run.link != nil {
            context.fill(CGRect(x: frame.minX, y: frame.maxY - 2, width: frame.width, height: 1))
        }
        if run.strikethrough {
            context.fill(CGRect(x: frame.minX, y: frame.midY, width: frame.width, height: 1))
        }
    }

    private func drawCursor(_ snapshot: Snapshot, _ context: CGContext) {
        guard let cursor = snapshot.cursor, cursor.row >= snapshot.firstRow else { return }
        let row = Int(cursor.row - snapshot.firstRow)
        guard row < snapshot.rows.count else { return }
        UIColor.tintColor.withAlphaComponent(0.7).setFill()
        context.fill(frame(row: row, column: cursor.column, width: 1))
    }

    // MARK: Positions

    private func endColumn(of row: Row, index: Int) -> UInt32 {
        if let next = snapshot?.rows[safe: index + 1], next.line == row.line {
            return max(next.firstColumn, row.firstColumn + 1)
        }
        return row.firstColumn + max(1, row.runs.last.map { $0.column + $0.width } ?? 0)
    }

    private func selectedColumns(in row: Row, index: Int) -> Range<UInt32>? {
        guard let selection, (selection.from.line...selection.to.line).contains(row.line) else { return nil }
        let end = endColumn(of: row, index: index)
        let from = row.line == selection.from.line ? max(selection.from.column, row.firstColumn) : row.firstColumn
        let to = row.line == selection.to.line ? min(selection.to.column + 1, end) : end
        guard from < to else { return nil }
        return from - row.firstColumn..<to - row.firstColumn
    }

    func position(atRow index: Int) -> Position? {
        snapshot?.rows[safe: index].map { Position(line: $0.line, column: $0.firstColumn) }
    }

    func position(at point: CGPoint) -> Position? {
        guard let rows = snapshot?.rows, !rows.isEmpty else { return nil }
        let index = min(max(0, Int((point.y - origin) / metrics.cell.height)), rows.count - 1)
        let column = UInt32(max(0, (point.x - Metrics.margin) / metrics.cell.width))
        let row = rows[index]
        return Position(
            line: row.line, column: min(row.firstColumn + column, endColumn(of: row, index: index) - 1))
    }

    func point(of position: Position, trailing: Bool) -> CGPoint? {
        guard let rows = snapshot?.rows,
            let index = rows.lastIndex(where: {
                $0.line == position.line && $0.firstColumn <= position.column
            })
        else { return nil }
        let cell = frame(row: index, column: position.column - rows[index].firstColumn, width: 1)
        return CGPoint(x: trailing ? cell.maxX : cell.minX, y: cell.maxY + 5)
    }

    func link(at point: CGPoint) -> String? {
        guard let rows = snapshot?.rows else { return nil }
        let index = Int((point.y - origin) / metrics.cell.height)
        let column = (point.x - Metrics.margin) / metrics.cell.width
        return rows[safe: index]?.runs.first {
            (CGFloat($0.column)..<CGFloat($0.column + $0.width)).contains(column)
        }?.link
    }
}

extension Array {
    subscript(safe index: Int) -> Element? { indices.contains(index) ? self[index] : nil }
}

extension UIColor {
    convenience init(rgb: UInt32) {
        self.init(
            red: CGFloat(rgb >> 16 & 0xFF) / 255, green: CGFloat(rgb >> 8 & 0xFF) / 255,
            blue: CGFloat(rgb & 0xFF) / 255, alpha: 1)
    }
}
