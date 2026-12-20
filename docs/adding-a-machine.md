# Adding a roaster

If your roaster exchanges **lines of text** over USB serial or classic Bluetooth serial, you add it
with one JSON file and no code. `roasters/kaleido-m2-lite.json` is a complete example.

## Where the file goes

- **To use it yourself:** put it in the `roasters` folder inside your CalderaOS data folder
  (Settings shows where that is), then restart the app. To switch to it, choose **Forget this
  machine** in Settings and pick it during setup. If the file is wrong, Settings says why.
- **To share it:** put it in `roasters/` in this repository. It is built into the app.

**Only install files you trust.** They decide what is sent to a heater.

## What CalderaOS can control

| In the file | In the app | Range |
|---|---|---|
| `beanTemp`, `airTemp` | Bean, Air | the two probes, °C |
| `heat`, `air`, `drum` | Heat, Air, Drum | 0–100 % |
| `target` | Target | °C, at most 300 |
| `cooling` | Cooling tray fan | 0 off, 1 on |

Leave out what your roaster does not have. The app shows only what the file lists.

## The file

```json
{
  "id": "maker-model",
  "name": "Maker Model",
  "setupTips": ["Shown when it will not connect."],
  "usb": { "baud": 115200, "vendorIds": ["1a86"] },
  "bluetooth": { "names": ["maker"] },
  "protocol": {
    "command": "$tag=$value\n",
    "bareCommand": "$tag\n",
    "reply": { "separator": ";", "assign": "=" },
    "connect": [{ "tag": "HELLO", "awaitReply": true }],
    "poll": { "tag": "STATUS" },
    "disconnect": [{ "tag": "BYE" }],
    "beanTemp": "BT",
    "airTemp": "ET"
  },
  "controls": [
    { "channel": "heat", "tag": "HEAT" },
    { "channel": "air", "tag": "FAN", "min": 20, "step": 10 }
  ]
}
```

- `id`: lower-case letters, digits and `-`. It must not be taken.
- `usb`, `bluetooth`: give the links it has. `vendorIds` are hex USB ids, so that other serial
  devices are not tried. `names` are words found in the paired Bluetooth name.
- `command`, `bareCommand`: what a line looks like. `$tag` and `$value` are filled in.
- `reply`: how to take a reply apart. `start` and `end` are what it begins and ends with.
  `numberedStatus` is for replies whose first field is a status number, such as `{0,BT:24.6}`.
- `connect`, `poll`, `disconnect`: `connect` runs in order; `awaitReply` repeats a line until the
  roaster answers. `poll` asks for the temperatures and settings, twice a second.
- `controls`: `tag` is the name used both to set a value and to report it. `min`, `max` and `step`
  default to the usual ones. `decimals` defaults to 0. Set `"inStatus": false` if the reply to
  `poll` leaves it out, so that only the answer to a change reports it.

### When one change takes several commands

`write` lists them in order. A step without `value` sends the value being set.

```json
"write": [
  { "tag": "HS", "value": "1", "when": "on" },
  { "tag": "TS", "value": "250", "when": "on", "ifReads": { "target": 0 } },
  { "tag": "HP" },
  { "tag": "HS", "value": "0", "when": "off" }
]
```

`when` is `on` (value above zero) or `off`. `ifReads` sends a step only if the roaster last
reported those values. The app waits for an answer after every command.

## Rules the app enforces

- `connect` and `poll` may not use a tag that changes a control. `disconnect` may only set one to 0.
- Tags and values are letters, digits and `_ . + -`.
- Fixed values must be within the control's range, and heat must be able to go to 0.
- A control may not send its value to another control's tag.

It cannot tell what a command it does not know will do, so keep `connect` to what is needed to talk.

## Testing without hurting anything

Every file in `roasters/` is run against a simulated copy of itself:

    cargo test -p caldera-machine

Then try the real machine **with no beans, standing next to it**. Read temperatures first and send
changes only once reading works. There is a raw terminal for this:

    cargo run -p caldera-machine --example probe -- --list
    cargo run -p caldera-machine --example probe -- --roaster path/to/file.json --bluetooth --poll

Please say in your pull request which model and firmware you tested, and what you did not test.

## Roasters a file cannot describe

Bluetooth LE, Modbus, binary protocols and temperatures in °F need code. Implement `Connector` (or
`LineProtocol`, for text lines) and `Machine` in a crate under `crates/connectors/<maker>/`,
register it in `crates/caldera-app/src/lib.rs`, and pass `caldera_machine::conformance::run`.
The same safety rules apply: connecting never changes a control, `reading` reports what the
machine says it holds, and a lost link returns an error.
