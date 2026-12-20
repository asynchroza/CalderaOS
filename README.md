# CalderaOS

An offline desktop app for roasting coffee: live graph, one-tap stage marks, automations, and a
history you own as plain files.

**Status: early.** On a Kaleido M2 Lite over Bluetooth on macOS, connecting, live readings,
preheat, stop preheat and the cooling fan have been checked. USB, a roast with beans and reconnecting mid-roast
have **not**. The roaster stops heating when the beans reach the Target, so keep it above where
you mean to drop. Do not leave a roaster unattended.

## Run it

Needs [Rust](https://rustup.rs), Node 24+, pnpm, and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/).

    pnpm install
    pnpm tauri dev                                        # with a roaster
    CALDERA_SIM=1 CALDERA_SIM_SPEED=10 pnpm tauri dev     # without one

Roasts are saved in `Documents/CalderaOS`. You can change this in Settings.

## Profiles

How to make and follow a roast profile, and why it behaves as it does:
[docs/profiles.md](docs/profiles.md).

Every guide in `docs/` is built into the app and searchable under **Help**.

## Contribute

To add your roaster, see [docs/adding-a-machine.md](docs/adding-a-machine.md).

## License

Source available under the [PolyForm Noncommercial License 1.0.0](LICENSE).
