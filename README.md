# CalderaOS

An offline desktop app for roasting coffee: live graph, one-tap stage marks, automations, and a
history you own as plain files.

**Status: early.** On a Kaleido M2 Lite over Bluetooth on macOS, connecting, live readings,
preheat, stop preheat and the cooling fan have been checked. USB, a roast with beans and reconnecting mid-roast
have **not**. The roaster stops heating when the beans reach the Target, so keep it above where
you mean to drop. Do not leave a roaster unattended.

## Download

Get the newest build for Macs with Apple silicon from the
[latest release](https://github.com/asynchroza/CalderaOS/releases/latest).

The app is not signed with an Apple certificate, so macOS blocks it the first time. Open it once,
then choose **Open Anyway** under System Settings → Privacy & Security. If macOS says the app is
damaged instead, run `xattr -dr com.apple.quarantine /Applications/CalderaOS.app`.

## Run it

Needs [Rust](https://rustup.rs), Node 24+, pnpm, and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/).

    pnpm install
    pnpm tauri dev                                        # with a roaster
    CALDERA_SIM=1 CALDERA_SIM_SPEED=10 pnpm tauri dev     # without one

Roasts are saved in `Documents/CalderaOS`. You can change this in Settings.

## Profiles

How to make and follow a roast profile: [docs/help/profiles.md](docs/help/profiles.md). Why it
behaves as it does: [docs/profiles.md](docs/profiles.md).

The guides in `docs/help/` are built into the app and searchable under **Help**. The rest of `docs/`
is for developers and is not.

## Contribute

To add your roaster, see [docs/adding-a-machine.md](docs/adding-a-machine.md).

## License

Source available under the [PolyForm Noncommercial License 1.0.0](LICENSE).
