# MELK-OC21 lighting

The rider's [Beidou NOSFET Aero kit](https://ewheels.com/products/beidou-nosfet-aero-led-lighting-kit)
has two flexible LED strips and one controller. This installation advertises as
`MELK-OC21 6A`. It is a separate BLE peripheral from the wheel's telemetry connection. The historical
official app name, LotusLamp X, is provenance, not a discovery or protocol key.

## Protocol source and evidence

Commands are based on [dave-code-ruiz/elkbledom](https://github.com/dave-code-ruiz/elkbledom/tree/f41b8a27838f5b76f2b8b2c628b61cd700fe5fc3),
specifically `models.json`, `definitions.json`, `model.py`, and `elkbledom.py`.
The user's nRF Connect inventory establishes FFF0 service, FFF3 read/write
without response, and FFF4 notify. The advertisement does not include FFF0:
scan without a service filter. Names are display metadata and never determine
support. Rust runs bounded, sequential, read-only connection probes to inspect
FFF0, FFF3 write-without-response, and FFF4 notify/indicate. Only devices with
all three roles appear in the picker. A probe disconnects without subscribing,
initializing, or sending control commands. Each probe has a three-second
connection deadline and a separate three-second discovery deadline; failed
probes advance to the next device while scanning continues. Remembered devices
reconnect by UUID and pass the same GATT verification before commands.
Rust retains up to 32 candidates and reports rejected or overflow identities to
the native cache. A bounded negative cache prevents immediate repeat probes of
confirmed GATT mismatches. Timeouts and transport errors remain retryable. Names, including absent names, never affect these decisions.

Pairing saves the accessory against the selected vehicle's stable platform
identity. A Rust-owned collection retains each vehicle's name, presets and
restore preference across switches and restarts. The previous single-accessory
record migrates once; an unassigned legacy accessory is associated with the
first selected vehicle. Forgetting one accessory leaves other vehicles intact.

The same upstream integration documents a MELK initialization handshake: send
`7e 07 83`, wait one second, then send `7e 04 04`. Production performs this
one-time sequence after FFF3 discovery and before admitting user commands; it is
initialization, not command confirmation.
At the pinned upstream commit, `models.json` has no `MELK-OC21` entry. Its closest `MELK-OA21` entry selects the `EFFECTS_STRIPX` catalog (228 symbolic entries), while the separate OA21 reference list used by the UI supplies verified wire names only for IDs 1–212. The shared effect frame shape is useful protocol evidence, but it is not enough to assign the remaining names or claim those modes on OC21.
The same source also has a generic `MELK` profile with a smaller, different
effect-name mapping and the controller-microphone frames. We retain those
frames as a future capability path, but do not transplant its names into the
OC21 catalog while the model-specific mapping is absent.
An independent [LotusLamp X reverse-engineering project](https://l0lsec.github.io/LotusLampX/)
corroborates the FFF0/FFF3/FFF4 transport and documents scenes, microphone
reactivity, and timers for its tested MELK-OA10/SYMPHONY profile. Its basic
frame templates are not identical to the OC21 captures, so this is family-level
corroboration only, not OC21 capability proof.
The [Lotus Lamp X manual for a MELK-OC21 product](https://manuals.plus/yisibo/yisibo-rbr-024w-rainbow-table-lamp-user-manual)
also shows the app's color, mode, music-rhythm, scene, and timing surfaces for
that model family. It confirms product-level feature intent, but it does not
publish OC21 command bytes or replace a capture-backed write check.


Power, solid RGB, and brightness were physically confirmed before this extension.
On 2026-09-06 the user reported that effect IDs 1–10 and the four offered
shortcuts (IDs 1, 16, 22, 75) visibly worked. Native speed 0 was the fastest
observed, but it remains substantially slower than the official app. Music and
schedules have not been physically tested. That observation is diagnostic only:
the production UI exposes and sends every bounded command the MELK protocol
defines, and the user reports controller-specific failures for follow-up.
The upstream catalog contains generic MELK and model-specific mappings; exposing
pattern IDs 0–227 does not prove that this firmware implements every visual mode.

| Control | Parameters | Nine-byte frame (hex) |
| --- | --- | --- |
| Pattern | ID 0–227 | `7e 05 03 ID 06 ff ff 00 ef` |
| Speed | Native 0–255 | `7e 04 02 SPEED ff ff ff 00 ef` |
| Microphone effect | Index 0–7 | `7e 05 03 (80+INDEX) 04 ff ff 00 ef` |
| Microphone sensitivity | 0–100 | `7e 04 06 GAIN ff ff ff 00 ef` |
| Microphone enabled | 0 or 1 | `7e 04 07 ENABLED ff ff ff 00 ef` |
| Timer | On slot 0, off slot 1 | `7e 00 82 HH MM 00 SLOT FLAGS ef` |
| Clock | ISO weekday Monday=1 | `7e 00 83 HH MM SS WEEKDAY 00 ef` |

Timer flags contain Monday through Sunday in bits 0–6 and enabled in bit 7.
No repeating days means a one-shot timer. Saving sends current local clock time
before the selected slot. Merely opening the editor never writes a timer. There
is no implemented timer readback: the editor presents drafts, not controller state.

## Pattern names and speed

The UI displays wire IDs 1–212 from the [MELK OA21 reference catalog](https://gist.github.com/clienthax/5b3cc5fa68f7c4c943f2252eaa21d804), and the current Aero-installed MELK-OC21 evidence record observes IDs 1–10, 16, 22, and 75; these remain candidate templates until exact OC21 traffic is captured.
These are reference names, not a claim that OC21 renders every mode identically.
The catalog contains duplicate names at different wire IDs; those IDs are
preserved, not collapsed by parsing names as unique dictionary keys. The UI gives
ID 0 and 213–227 generic STRIPX reference labels marked “(reference)” so every
wire ID has a human-readable name; these entries remain unverified reference
labels until exact OC21 capture, but their bounded commands are still sendable.
The official-app screenshot labels its first Basic card “Auto Play”; the UI
preserves that as an ID 0 reference label until an OC21 capture ties the name to
a wire ID.
The mobile FFI restore and preset boundary permits every bounded effect ID (0–227), all eight
controller-local microphone modes, and validated controller timer values. The Rust profile keeps
candidate nine-byte templates as generated examples rather than captured traffic. Observations
remain useful diagnostic evidence, but they are not a hardware acceptance gate for sending a
defined command.

The production picker groups the reference IDs into Basic, Curtain, Trans, Water,
Flow, Tail, Run, Run Back, and Unmapped. The grouping covers each ID 0–227 exactly
once, while the names remain reference data pending exact OC21 matching. The
user's official-app screenshot corroborates Basic/Curtain/Trans/Water and the
Magic Forward, Magic Back, and 7-Color Energy names, but it is disconnected and
contains no wire IDs. An official-app list from this controller is needed to
finish name matching.
The [interactive lighting walkthrough](mockups/ride-cockpit/horizon-app.html#app/lighting)
shows the same requested RGB value on both strips in solid mode. Its dot count
and spacing are illustrative. The effect and music displays show timing in
neutral tones because the controller chooses the colors. A command that
produces a visible effect does not establish its palette. Record the controller,
pattern ID, speed, brightness and observed output before adding a color preview.
The eight controller-microphone choices use the pinned catalog's names: Music Flow Flash, Music Flash, Music Rainbow, Music Snake, Music Rainbow 2, Music Pulse, Music Flow, and Music Pulse 2. They are displayed with a “(reference)” suffix because the OC21 has not yet been physically checked for each mode; the protocol's microphone indices remain 0–7.


Moving the speed slider right sends a lower native byte: 100% sends 0 and 0%
sends 255. It spans the same full byte range as the reference. Changing speed
sends only the speed frame, without reselecting the pattern or changing power.
Complete mode application powers the controller first, then selects the pattern before applying
speed. This lets an effect replace an off or solid state without a separate Play action. It does
not establish speed parity with the official app.

## Production behavior

- Lighting is accessible from Ride or directly from the device picker. Its
  independent central remains separate from EUC/VESC telemetry.
  Schedules are presented as their own Lighting page alongside Color, Effects, and Music.
- MELK readiness is gated on both the FFF4 notification subscription and the
  documented two-frame initialization handshake. Reconnect and failure paths
  cancel any delayed second frame before clearing the session.
- When CoreBluetooth restores a remembered MELK peripheral, the session
  recovers it by its platform identity before starting a broad advertisement
  scan. First pairing requires an advertisement; the current adapter does not
  claim recovery of an already-connected, never-advertising peripheral. This
  keeps arbitrary FFF0 devices from being treated as the controller.
- Color drag retains the existing 30 Hz preview path; queued superseded solid-color frames are coalesced so the newest drag value is preserved under BLE backpressure. Complete playback changes
  are validated in Rust and admitted together to a bounded Bluetooth write queue.
  CoreBluetooth backpressure pauses draining; writes are also paced at 50 ms because a burst can exhaust the controller-side queue. Disconnect discards pending writes.
- App-local scenes support the complete save, replace-from-current-state, and delete lifecycle through the versioned Rust-backed record. Effects are saved with named presets across the bounded 0–227 ID domain. Controller-native named scenes are not claimed; controller-microphone music and schedules are exposed and sent as bounded protocol commands, while physical observations remain diagnostic evidence rather than an admission gate.
  Schema version 2 reads version 1 records as solid RGB.
- Optional reconnect restore uses the last confirmed settings for the same
  accessory identity. Requested state is not a claim of physical confirmation.
- Manual clock scheduling sends validated controller-local clock and slot writes. The editor shows the protocol shape without claiming timer readback or physical device state.
- The Mac-only MelkLightingLiveValidator executable uses CoreBluetooth to discover the Aero-installed MELK-OC21, verify FFF0/FFF3/FFF4, and exercise candidate commands without sharing the ride telemetry connection. Run `devenv shell -- cutout-melk-live`; set `CUTOUT_MELK_VALIDATION_TIMEOUT` to change the timeout or `CUTOUT_MELK_PLATFORM_IDENTIFIER` to retry a previously observed CoreBluetooth identity. The identity is parsed fail-closed. For a fresh pairing, enter `select <UUID>` for the printed candidate before the timeout expires.
  If recovery and the subsequent scan do not reach `ready` before timeout, the
  validator exits nonzero.
- Saving a schedule sends a clock sync followed by the selected slot; opening the editor never writes. The controller has no timer readback, so the editor retains drafts rather than claiming device state.
- Music modes use the accessory controller's local microphone only; Cutout does not record or analyze phone audio and requests no audio permission.
- Unknown zone, pixel-count, calibration, status-query, and turn-signal-topology
  commands are not sent.
  The reference does not establish these capabilities for this exact controller.

## Follow-up controller diagnostics

Try several supported pattern IDs and both ends of speed, transitions back to
solid color, save an effect, reconnect, and check the opted-in restore and final
power state. Confirm lighting interactions do not interrupt the wheel telemetry
connection. Automated payload tests do not replace these observations.

For a future capture-backed profile, test all eight microphone effects and
sensitivity endpoints, save a music preset, and test on/off timers shortly ahead
of local time, including disabling both slots and checking repeat-day behavior.

On 2026-09-07, the Mac validator confirmed that CoreBluetooth was powered on
and scanning, but observed neither a connected MELK link nor a `MELK-OC21`
advertisement during 20-second, 30-second, 45-second, 60-second, 90-second,
120-second, and 180-second runs. A ten-minute validator run also ended with
`validation=timeout` and `state=disconnected`. An unrestricted 20-second
CoreBluetooth scan also found no MELK advertisement. The upstream LotusLampX
`bleak` CoreBluetooth backend independently found 22 nearby devices in a
ten-second scan and also found no MELK device. This is a discovery-state
observation, not evidence that the controller is unsupported.

The validator advertisement trace also observed unrelated nearby names (including Govee, GAFVent, `uac088`, and iPhone) and repeated RSSI updates during that run. This confirms the Mac callback path is active while the exact MELK controller remains absent from the radio environment.

A later Mac validator run on 2026-09-07 found `MELK-OC21   6A` at RSSI -68 and connected successfully. It discovered the expected `FFF0` service with `FFF3` write and `FFF4` notify characteristics, completed the `7e 07 83` / `7e 04 04` initialization handshake, subscribed to FFF4 notifications, and reached `ready`. The run did not record an FFF4 payload receipt, so notification receipt and command confirmation remained unverified. Live writes for power, solid red (`255,0,0`), brightness 50%, and effect ID 1 at speed 0 emitted the expected `7e…ef` frames; confirmation remained an explicit operator action. A rapid burst of effect IDs 2–10 was followed by a CoreBluetooth timeout; controller queue exhaustion is a hypothesis, not a measured cause. A remembered-UUID retry later timed out while the device was no longer advertising. This is evidence for a paced/coalesced write follow-up, not proof that every effect in the burst was physically observed.

On 2026-09-08, a Mac validator retry using the remembered identity reached `connecting` but did not receive `didConnect` within 15 seconds. The session emitted `connect_timeout`, canceled the stale attempt, resumed the broad scan, and ended without a MELK advertisement. This validates bounded recovery from a stale CoreBluetooth identity; it is not evidence that the controller is unsupported.

The same 2026-09-08 scan observed a nearby `ELK-BLEDOB 44` identity, but it did
not connect or expose GATT evidence during the bounded retry. The name is not
accepted as `MELK-OC21`; no commands were sent and this observation does not
establish that it is the user's controller.

A subsequent fresh 180-second Mac scan on 2026-09-08 again saw the CoreBluetooth
callback path and many unrelated advertisements, but no `MELK-OC21` name. This
extends the current discovery evidence without changing the controller profile
or the availability of its defined commands.
