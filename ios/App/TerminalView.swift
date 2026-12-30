import CoreText
import UIKit

/// Shows one pane, wrapped to the width of this view.
final class TerminalView: UIScrollView, UIKeyInput {
    private let session: HostSession
    private let pane: UInt64
    private let canvas = TerminalCanvas()
    private let keyBar = KeyBar()
    private let handles = (start: SelectionHandle(), end: SelectionHandle())
    private lazy var editMenu = UIEditMenuInteraction(delegate: self)

    private var isFollowing = true
    private var isReloading = false
    private var wheelDistance: CGFloat = 0
    private var selectionAnchor: Selection?
    private var selection: Selection? {
        didSet { showSelection() }
    }

    var isFitted = false {
        didSet {
            guard isFitted != oldValue else { return }
            isFitted ? fit() : leaveFit()
        }
    }

    init(session: HostSession, pane: UInt64) {
        self.session = session
        self.pane = pane
        super.init(frame: .zero)
        overrideUserInterfaceStyle = .dark
        backgroundColor = .black
        delegate = self
        alwaysBounceVertical = true
        keyboardDismissMode = .interactive
        contentInset = UIEdgeInsets(top: 4, left: 0, bottom: 8, right: 0)
        addSubview(canvas)
        for handle in [handles.start, handles.end] {
            addSubview(handle)
            handle.isHidden = true
            handle.addGestureRecognizer(
                UIPanGestureRecognizer(target: self, action: #selector(dragHandle)))
        }
        addInteraction(editMenu)
        addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tap)))
        addGestureRecognizer(UILongPressGestureRecognizer(target: self, action: #selector(longPress)))
        panGestureRecognizer.addTarget(self, action: #selector(wheel))
        keyBar.onKey = { [weak self] in self?.press($0) }
        keyBar.onPaste = { [weak self] in self?.paste(nil) }
        keyBar.onDismiss = { [weak self] in self?.resignFirstResponder() }
        session.observe(pane) { [weak self] in self?.update() }
        session.perform { try $0.refresh(paneId: pane) }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func stop() { session.observe(pane, nil) }

    // MARK: Layout

    private var metrics: Metrics { canvas.metrics }
    private var grid: (columns: UInt32, rows: UInt32) {
        let height = bounds.height - contentInset.top - contentInset.bottom
        return (
            UInt32(max(1, (bounds.width - 2 * Metrics.margin) / metrics.cell.width)),
            UInt32(max(1, height / metrics.cell.height))
        )
    }

    private var top: CGFloat { -adjustedContentInset.top }
    private var bottom: CGFloat {
        max(top, contentSize.height + adjustedContentInset.bottom - bounds.height)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.width > 0, !isReloading else { return }
        if canvas.bounds.size != bounds.size {
            canvas.bounds.size = bounds.size
            update()
            if isFitted { fit() }
        } else {
            reload()
        }
    }

    private func update() {
        guard bounds.width > 0 else { return }
        let anchor = isFollowing ? nil : canvas.position(atRow: 0)
        let inset = contentOffset.y.truncatingRemainder(dividingBy: metrics.cell.height)
        session.client.setWidth(paneId: pane, width: grid.columns)
        reload()
        if isFollowing {
            contentOffset.y = bottom
        } else if let anchor, !isTracking, !isDecelerating {
            let row = session.client.rowOf(paneId: pane, position: anchor)
            contentOffset.y = CGFloat(row) * metrics.cell.height + max(0, inset)
        }
        reload()
        if isFitted { fit() }
    }

    private func reload() {
        isReloading = true
        defer { isReloading = false }
        let height = metrics.cell.height
        let first = UInt64(max(0, contentOffset.y / height))
        let count = UInt32(bounds.height / height) + 2
        guard let snapshot = try? session.client.snapshot(paneId: pane, firstRow: first, count: count)
        else { return }
        session.flush()
        let size = CGSize(width: bounds.width, height: CGFloat(snapshot.totalRows) * height)
        if contentSize != size { contentSize = size }
        canvas.snapshot = snapshot
        canvas.center = CGPoint(x: bounds.midX, y: bounds.midY)
        canvas.origin = CGFloat(snapshot.firstRow) * height - contentOffset.y
        showSelection()
    }

    private func fit() {
        guard bounds.width > 0, UIApplication.shared.applicationState != .background,
            let summary = session.panes.first(where: { $0.paneId == pane })
        else { return }
        FittedTabs.fit(summary, in: session, columns: grid.columns, rows: grid.rows)
    }

    private func leaveFit() {
        guard let summary = session.panes.first(where: { $0.paneId == pane }) else { return }
        FittedTabs.leave(summary.tabId, in: session)
    }

    /// Past either end, full-screen programs scroll themselves.
    @objc private func wheel(_ gesture: UIPanGestureRecognizer) {
        guard canvas.snapshot?.alternateScreen == true, gesture.state == .changed else {
            wheelDistance = 0
            return
        }
        let distance = gesture.translation(in: self).y
        gesture.setTranslation(.zero, in: self)
        let isPastEnd = distance > 0 ? contentOffset.y <= top : contentOffset.y >= bottom
        guard isPastEnd else { return }
        wheelDistance += distance
        let lines = Int32(wheelDistance / metrics.cell.height)
        guard lines != 0 else { return }
        wheelDistance -= CGFloat(lines) * metrics.cell.height
        session.perform { try $0.scroll(paneId: pane, lines: lines) }
    }

    // MARK: Selection

    @objc private func tap(_ gesture: UITapGestureRecognizer) {
        if selection != nil {
            selection = nil
            return
        }
        if let link = canvas.link(at: gesture.location(in: canvas)), let url = URL(string: link) {
            UIApplication.shared.open(url)
        } else {
            becomeFirstResponder()
        }
    }

    @objc private func longPress(_ gesture: UILongPressGestureRecognizer) {
        guard let position = canvas.position(at: gesture.location(in: canvas)) else { return }
        switch gesture.state {
        case .began:
            selectionAnchor = session.client.wordAt(paneId: pane, position: position)
            selection = selectionAnchor
            UISelectionFeedbackGenerator().selectionChanged()
        case .changed:
            guard let anchor = selectionAnchor else { return }
            selection = Selection(from: min(anchor.from, position), to: max(anchor.to, position))
        case .ended:
            showEditMenu()
        default:
            break
        }
    }

    @objc private func dragHandle(_ gesture: UIPanGestureRecognizer) {
        var point = gesture.location(in: canvas)
        point.y -= metrics.cell.height
        guard var changed = selection, let position = canvas.position(at: point) else { return }
        if gesture.view === handles.start {
            changed.from = min(position, changed.to)
        } else {
            changed.to = max(position, changed.from)
        }
        selection = changed
        if gesture.state == .ended { showEditMenu() }
    }

    private func showSelection() {
        canvas.selection = selection
        place(handles.start, at: selection.flatMap { canvas.point(of: $0.from, trailing: false) })
        place(handles.end, at: selection.flatMap { canvas.point(of: $0.to, trailing: true) })
    }

    private func place(_ handle: UIView, at point: CGPoint?) {
        handle.isHidden = point == nil
        if let point { handle.center = canvas.convert(point, to: self) }
    }

    private func showEditMenu() {
        guard let from = selection?.from, let point = canvas.point(of: from, trailing: false) else { return }
        var source = canvas.convert(point, to: self)
        source.y -= metrics.cell.height
        editMenu.presentEditMenu(with: .init(identifier: nil, sourcePoint: source))
    }

    override func copy(_ sender: Any?) {
        guard let selection else { return }
        UIPasteboard.general.string = session.client.text(
            paneId: pane, from: selection.from, to: selection.to)
        self.selection = nil
    }

    override func paste(_ sender: Any?) {
        guard let text = UIPasteboard.general.string else { return }
        isFollowing = true
        session.perform { try $0.paste(paneId: pane, text: text) }
    }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        switch action {
        case #selector(copy(_:)): selection != nil
        case #selector(paste(_:)): UIPasteboard.general.hasStrings
        default: false
        }
    }

    // MARK: Typing

    var onKeyboardDismissed: (() -> Void)?
    var showsKeys = false {
        didSet {
            guard showsKeys != oldValue else { return }
            if !showsKeys { keyBar.reset() }
            if isFirstResponder {
                reloadInputViews()
            } else if showsKeys {
                becomeFirstResponder()
            }
        }
    }

    override var canBecomeFirstResponder: Bool { true }
    override var inputAccessoryView: UIView? { showsKeys ? keyBar : nil }

    @discardableResult
    override func resignFirstResponder() -> Bool {
        guard super.resignFirstResponder() else { return false }
        keyBar.reset()
        if showsKeys { onKeyboardDismissed?() }
        return true
    }

    var hasText: Bool { true }
    var autocorrectionType: UITextAutocorrectionType { get { .no } set {} }
    var autocapitalizationType: UITextAutocapitalizationType { get { .none } set {} }
    var spellCheckingType: UITextSpellCheckingType { get { .no } set {} }
    var smartQuotesType: UITextSmartQuotesType { get { .no } set {} }
    var smartDashesType: UITextSmartDashesType { get { .no } set {} }
    var smartInsertDeleteType: UITextSmartInsertDeleteType { get { .no } set {} }
    var keyboardAppearance: UIKeyboardAppearance { get { .dark } set {} }

    func insertText(_ text: String) {
        if text == "\n" {
            press(.enter)
            return
        }
        let modifiers = keyBar.takeModifiers()
        if modifiers.control || modifiers.option {
            send(.character(value: text.lowercased()), modifiers)
        } else {
            isFollowing = true
            session.perform { try $0.write(paneId: pane, text: text) }
        }
    }

    func deleteBackward() { press(.backspace) }

    private func press(_ key: Key) { send(key, keyBar.takeModifiers()) }

    private func send(_ key: Key, _ modifiers: Modifiers) {
        isFollowing = true
        session.perform { try $0.press(paneId: pane, key: key, modifiers: modifiers) }
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let unhandled = presses.filter { press in
            guard let key = press.key, let (named, modifiers) = Key.hardware(key) else { return true }
            send(named, modifiers)
            return false
        }
        if !unhandled.isEmpty { super.pressesBegan(unhandled, with: event) }
    }
}

extension TerminalView: UIScrollViewDelegate {
    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard isTracking || isDecelerating else { return }
        isFollowing = contentOffset.y >= bottom - metrics.cell.height
    }
}

extension TerminalView: @MainActor UIEditMenuInteractionDelegate {
    func editMenuInteraction(
        _ interaction: UIEditMenuInteraction, menuFor configuration: UIEditMenuConfiguration,
        suggestedActions: [UIMenuElement]
    ) -> UIMenu? {
        UIMenu(children: [
            UIAction(title: "Copy") { [weak self] _ in self?.copy(nil) },
            UIAction(title: "Paste") { [weak self] _ in self?.paste(nil) },
        ])
    }
}

extension Key {
    /// Hardware keys that text input does not deliver.
    @MainActor static func hardware(_ key: UIKey) -> (Key, Modifiers)? {
        let flags = key.modifierFlags
        guard !flags.contains(.command) else { return nil }
        let modifiers = Modifiers(
            control: flags.contains(.control), option: flags.contains(.alternate),
            shift: flags.contains(.shift))
        let named: Key? =
            switch key.keyCode {
            case .keyboardEscape: .escape
            case .keyboardTab: .tab
            case .keyboardUpArrow: .up
            case .keyboardDownArrow: .down
            case .keyboardLeftArrow: .left
            case .keyboardRightArrow: .right
            case .keyboardHome: .home
            case .keyboardEnd: .end
            case .keyboardPageUp: .pageUp
            case .keyboardPageDown: .pageDown
            case .keyboardDeleteForward: .delete
            case .keyboardReturnOrEnter where modifiers.shift || modifiers.option: .enter
            default: nil
            }
        if let named { return (named, modifiers) }
        guard modifiers.control, !key.charactersIgnoringModifiers.isEmpty else { return nil }
        return (.character(value: key.charactersIgnoringModifiers), modifiers)
    }
}

extension Position: Comparable {
    public static func < (a: Position, b: Position) -> Bool {
        (a.line, a.column) < (b.line, b.column)
    }
}

private final class SelectionHandle: UIView {
    init() {
        super.init(frame: CGRect(x: 0, y: 0, width: 44, height: 44))
        let dot = UIView(frame: CGRect(x: 15, y: 15, width: 14, height: 14))
        dot.backgroundColor = .tintColor
        dot.layer.cornerRadius = 7
        dot.isUserInteractionEnabled = false
        addSubview(dot)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}
