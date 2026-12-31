# iPhone app

| Setup | Value |
| --- | --- |
| Hosts | Name, address, user, port; the name must match the short hostname |
| Key | Copy the `authorized_keys` line from Hosts and add it on every host |
| Access | The line allows the mux proxy command only |
| Key storage | Secure Enclave; Face ID or passcode; a new install creates a new key |
| Host key | Trusted on first connection; a changed key is refused |
| Mux socket | `~/.local/share/dot-term/localmux.sock` |

| Recipe | Value |
| --- | --- |
| `just ios install DEVICE` | Builds, signs and installs; registers the iPhone with the Apple team |
| `just ios testflight` | Archives, signs and uploads to App Store Connect; needs an app record for `com.fredrir.dot-term` |
| `just ios stage` | Copies `cache/worktree` to `ios/.build/wezterm` and applies `ios/patches` |
| `just ios core` | Rust core, Swift bindings and XCFramework |
| `just ios project` | `DotTerm.xcodeproj` |