# Adding a roaster

CalderaOS talks to every roaster through the same few controls:

| In the app | Meaning |
|---|---|
| Bean, Air | the two temperature probes, °C |
| Heat, Air, Drum | 0–100 % |
| Target | set temperature, °C |
| Cooling | the bean cooling fan, 0 off or 1 on. Leave it out if the machine has none |

A **connector** translates these to your machine. If your roaster fits this list, you do not
need to touch the roast logic or the screens.

## What you write

Create a crate in `crates/connectors/<maker>/`. Use `crates/connectors/kaleido/` as the example.

1. **A description** (`Machine::descriptor`): id, name, supported links, each control's range and
   step, and tips for when it will not connect. The app builds its controls from this.
2. **A codec**. If the machine exchanges lines of text, implement `LineProtocol`:
   - `handshake`, `poll_frame`, `write_frames`, `shutdown_frames` build the text to send.
   - `decode` reads one received line; `reading` returns the latest temperatures and settings.

   The codec does no I/O, so you can test it with lines captured from your machine.
3. **A way in** (`Machine::connector`): wrap the codec in `LineConnector` with a serial transport,
   as `serial_opener` does for Kaleido.

A machine that does not speak text lines (for example Bluetooth LE characteristics) implements
the `Connector` trait directly instead of steps 2 and 3.

Then add one line in `crates/caldera-app/src/lib.rs`:

    registry.register(YourRoaster);

## Safety rules every connector follows

- Connecting and reconnecting never turn on heat or change any control.
- `reading` reports what the machine says it holds, not what was last asked for. The app uses it
  to confirm each change, and shows the machine's value if a change did not take.
- When the link drops, return an error. The driver reconnects; do not retry forever inside `poll`.

## Testing without hurting anything

Write a fake of your machine that implements `FakeMachine` and run the shared suite:

    #[test]
    fn passes_the_connector_suite() {
        let fake = FakeRoaster::new();
        caldera_machine::conformance::run(fake.connector(), &fake, &YourMachine.descriptor().controls);
    }

Then try the real machine **with no beans, standing next to it**. Read temperatures first and send
changes only once reading works. The Kaleido crate has a small tool for this:

    cargo run -p caldera-kaleido --example probe -- --list

Please say in your pull request which model and firmware you tested, and what you did not test.
