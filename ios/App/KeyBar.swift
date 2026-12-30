import UIKit

/// Keys the software keyboard lacks.
final class KeyBar: UIInputView {
    var onKey: ((Key) -> Void)?
    var onPaste: (() -> Void)?
    var onDismiss: (() -> Void)?

    private let control = KeyBar.button("ctrl", label: "Control")
    private let option = KeyBar.button("alt", label: "Option")
    private var repeating: Task<Void, Never>?

    init() {
        super.init(frame: CGRect(x: 0, y: 0, width: 0, height: 52), inputViewStyle: .keyboard)
        allowsSelfSizing = true
        let keys = UIStackView(arrangedSubviews: [
            key("esc", label: "Escape", .escape), key("tab", label: "Tab", .tab), control, option,
            key(symbol: "arrow.left", label: "Left", .left), key(symbol: "arrow.down", label: "Down", .down),
            key(symbol: "arrow.up", label: "Up", .up), key(symbol: "arrow.right", label: "Right", .right),
            action(symbol: "doc.on.clipboard", label: "Paste") { [weak self] in self?.onPaste?() },
            action(symbol: "keyboard.chevron.compact.down", label: "Hide keyboard") { [weak self] in
                self?.onDismiss?()
            },
        ])
        keys.spacing = 6
        for latch in [control, option] {
            latch.addAction(UIAction { _ in latch.isSelected.toggle() }, for: .touchUpInside)
        }
        let scroll = UIScrollView()
        scroll.showsHorizontalScrollIndicator = false
        for (child, parent) in [(scroll, self), (keys, scroll)] as [(UIView, UIView)] {
            child.translatesAutoresizingMaskIntoConstraints = false
            parent.addSubview(child)
        }
        let content = scroll.contentLayoutGuide
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 52),
            scroll.topAnchor.constraint(equalTo: topAnchor),
            scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: safeAreaLayoutGuide.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: safeAreaLayoutGuide.trailingAnchor),
            keys.topAnchor.constraint(equalTo: content.topAnchor, constant: 4),
            keys.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -4),
            keys.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 8),
            keys.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -8),
            keys.heightAnchor.constraint(equalTo: scroll.frameLayoutGuide.heightAnchor, constant: -8),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    /// The latched modifiers, which apply to one key.
    func takeModifiers() -> Modifiers {
        defer {
            control.isSelected = false
            option.isSelected = false
        }
        return Modifiers(control: control.isSelected, option: option.isSelected, shift: false)
    }

    private static func button(_ title: String? = nil, symbol: String? = nil, label: String) -> UIButton {
        var configuration = UIButton.Configuration.gray()
        configuration.title = title
        configuration.image = symbol.flatMap { UIImage(systemName: $0) }
        configuration.cornerStyle = .capsule
        configuration.contentInsets = .init(top: 0, leading: 12, bottom: 0, trailing: 12)
        configuration.preferredSymbolConfigurationForImage = .init(textStyle: .subheadline)
        let button = UIButton(configuration: configuration)
        button.accessibilityLabel = label
        button.tintColor = .label
        button.widthAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
        button.configurationUpdateHandler = { button in
            button.configuration?.baseBackgroundColor = button.isSelected ? .tintColor : .tertiarySystemFill
            button.configuration?.baseForegroundColor = button.isSelected ? .white : .label
        }
        return button
    }

    private func action(symbol: String, label: String, _ handler: @escaping () -> Void) -> UIButton {
        let button = Self.button(symbol: symbol, label: label)
        button.addAction(UIAction { _ in handler() }, for: .touchUpInside)
        return button
    }

    private func key(_ title: String? = nil, symbol: String? = nil, label: String, _ key: Key) -> UIButton {
        let button = Self.button(title, symbol: symbol, label: label)
        button.addAction(UIAction { [weak self] _ in self?.startRepeating(key) }, for: .touchDown)
        button.addAction(
            UIAction { [weak self] _ in self?.repeating?.cancel() },
            for: [.touchUpInside, .touchUpOutside, .touchCancel])
        return button
    }

    private func startRepeating(_ key: Key) {
        UIDevice.current.playInputClick()
        onKey?(key)
        repeating?.cancel()
        repeating = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(400))
            while !Task.isCancelled {
                self?.onKey?(key)
                try? await Task.sleep(for: .milliseconds(60))
            }
        }
    }
}

extension KeyBar: UIInputViewAudioFeedback {
    var enableInputClicksWhenVisible: Bool { true }
}
