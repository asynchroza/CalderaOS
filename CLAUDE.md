# CalderaOS

Offline desktop app for coffee roasting. Rust + Tauri backend, React + TypeScript frontend.

## Commands

    pnpm install
    pnpm test                      # UI tests, Rust mocked
    pnpm build                     # type check + frontend bundle
    cargo test --workspace         # also regenerates src/ipc/bindings from the Rust types
    cargo clippy --workspace --all-targets -- -D warnings
    CALDERA_SIM=1 CALDERA_SIM_SPEED=10 pnpm tauri dev    # simulated roaster (debug builds only)

Set `CALDERA_DATA_DIR` when trying things out, so real roasts are not touched.

## Layout

- `crates/caldera-core`: roast maths, rules engine, session state machine. No I/O, injected time.
- `crates/caldera-machine`: the connector contract, driver loop, transports, conformance suite, and
  the engine and simulator that run roaster files.
- `roasters/`: one JSON file per roaster, built into the app. Users can add more in their data folder.
- `crates/caldera-bluetooth`: macOS classic Bluetooth, finding devices and opening a serial channel.
  Used instead of the `/dev/cu.` ports, which can open and carry nothing.
- `crates/caldera-store`: files on disk.
- `crates/caldera-app`: one thread that joins session, driver and store.
- `docs/help/`: the in-app Help, in plain words for people who roast. Keep it true to the screens.
  Developer notes go in `docs/`.
- `src-tauri`: thin command layer. `src`: screens; `src/ipc/api.ts` is the only file that calls Rust.

## Rules

- Rust owns the roast. React displays it and sends intents; it never computes roast state.
- Temperatures are °C everywhere in Rust. Only the UI converts (`src/lib/format.ts`).
- The app must work with no network. Add nothing that fetches.
- IPC types are generated. Change the Rust type, then run `cargo test`.
- Protocol facts may come from other software; code may not. Artisan is AGPL and this repo is not.

## Connectors

The app speaks one vocabulary: Bean, Air, Heat, Air, Drum, Target, Cooling. A connector translates it
to one machine. For text-line roasters the connector is a JSON file; write code only for what a
file cannot describe (`crates/connectors/<maker>`). See `docs/adding-a-machine.md`.

- Nothing outside a connector knows a machine's tags, baud rate or quirks. No `if kaleido` in core or UI.
- The UI draws control rows, ranges and setup help from `MachineDescriptor`.
- Every control change is one command through one path (clamp, send, read back, revert).
- A codec does no I/O. Transports carry bytes. Polling, reconnect and confirmation live in the driver.
- Connecting never heats or changes a control.
- Every connector passes `caldera_machine::conformance::run`; `tests/roasters.rs` runs it on every file.
