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
        super.init(frame: CGRect(x: 0, y: 0, width: 0, height: 44), inputViewStyle: .keyboard)
        overrideUserInterfaceStyle = .dark
        backgroundColor = .black
        allowsSelfSizing = true
        control.changesSelectionAsPrimaryAction = true
        option.changesSelectionAsPrimaryAction = true
        let keys = UIStackView(arrangedSubviews: [
            key("esc", label: "Escape", .escape), key("tab", label: "Tab", .tab), control, option,
            key(symbol: "arrow.left", label: "Left", .left), key(symbol: "arrow.down", label: "Down", .down),
            key(symbol: "arrow.up", label: "Up", .up), key(symbol: "arrow.right", label: "Right", .right),
            action(symbol: "doc.on.clipboard", label: "Paste") { [weak self] in self?.onPaste?() },
            action(symbol: "keyboard.chevron.compact.down", label: "Hide keyboard") { [weak self] in
                self?.onDismiss?()
            },
        ])
        keys.distribution = .fillEqually
        keys.spacing = 3
        keys.translatesAutoresizingMaskIntoConstraints = false
        addSubview(keys)
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 44),
            keys.topAnchor.constraint(equalTo: topAnchor),
            keys.bottomAnchor.constraint(equalTo: bottomAnchor),
            keys.leadingAnchor.constraint(equalTo: safeAreaLayoutGuide.leadingAnchor, constant: 4),
            keys.trailingAnchor.constraint(equalTo: safeAreaLayoutGuide.trailingAnchor, constant: -4),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func reset() {
        repeating?.cancel()
        _ = takeModifiers()
    }

    /// The latched modifiers, which apply to one key.
    func takeModifiers() -> Modifiers {
        defer {
            control.isSelected = false
            option.isSelected = false
        }
        return Modifiers(control: control.isSelected, option: option.isSelected, shift: false)
    }

    private static func button(_ title: String? = nil, symbol: String? = nil, label: String) -> UIButton {
        var configuration = UIButton.Configuration.filled()
        configuration.title = title
        configuration.image = symbol.flatMap { UIImage(systemName: $0) }
        configuration.cornerStyle = .medium
        configuration.contentInsets = .zero
        configuration.background.backgroundInsets = .init(top: 4, leading: 0, bottom: 4, trailing: 0)
        configuration.titleTextAttributesTransformer = .init { attributes in
            var attributes = attributes
            attributes.font = .systemFont(ofSize: 14, weight: .medium)
            return attributes
        }
        configuration.preferredSymbolConfigurationForImage = .init(pointSize: 15)
        let button = UIButton(configuration: configuration)
        button.accessibilityLabel = label
        button.configurationUpdateHandler = { button in
            button.configuration?.baseBackgroundColor = button.isSelected ? .systemBlue : .tertiarySystemFill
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
