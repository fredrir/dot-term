# iPhone app

Tabs of every mux in one list, over SSH.

```sh
cargo xtask prepare
APPLE_TEAM_ID=TEAM just ios install "DEVICE"
```

| Setup | Value |
| --- | --- |
| Hosts | Name, address, user, port; the name must match the short hostname |
| Key | Copy the `authorized_keys` line from Hosts and add it on every host |
| Access | The line allows the mux proxy command only |
| Key storage | Secure Enclave; Face ID or passcode; a new install creates a new key |
| Host key | Trusted on first connection; a changed key is refused |
| Mux socket | `~/.local/share/wezterm/localmux.sock` |

| Behavior | Value |
| --- | --- |
| List | Grouped by the machine the shell runs on |
| `__backing:HOST` tabs | Listed only while `HOST` is not connected |
| Other `__` workspaces | Hidden |
| Width | Lines wrap on the phone; the tab keeps its size |
| Fit | Resizes the tab for every client; restored on leaving, in the background or at the next connection |
| Split tabs | One row per pane; no Fit |
| Full-screen programs | Scrolling past either end sends wheel events |
| Background | Disconnects; reconnects when opened |
| Version | Refused if the mux protocol version differs |

| Recipe | Value |
| --- | --- |
| `just ios install DEVICE` | Builds, signs and installs; registers the iPhone with the Apple team |
| `just ios stage` | Copies `cache/worktree` to `ios/.build/wezterm` and applies `ios/patches` |
| `just ios core` | Rust core, Swift bindings and XCFramework |
| `just ios project` | `Vtabs.xcodeproj` |
| `just ios test` | Core tests |

| Path | Value |
| --- | --- |
| `ios/App` | SwiftUI and UIKit app |
| `ios/core` | Mux protocol, line cache, wrapping; no I/O |
| `ios/core/vendor/termios` | 0.3.3 with iOS support |
| `ios/patches` | iOS-only WezTerm patches; outside `mux_digest` |
| `ios/App/Fonts` | Hack Nerd Font Mono, for icons |
