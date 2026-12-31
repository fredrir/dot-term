# dot-term (WiP)

## Installation

```sh
git clone https://github.com/fredrir/dot-term.git
cd dot-term
just deploy
```

## Configuration

See [config.md](docs/config.md) for full config reference.

## iOS App

```sh
cargo xtask prepare
APPLE_TEAM_ID=TEAM just ios install "DEVICE"
```

See [ios.md](docs/ios.md) for more info.