# Horizon operating states

Open [Operating states](horizon-drive.html#states) on main. Choose a sequence and select a phone to enlarge it. **Next state** steps through the samples. **Compare all** restores the three phones. **Play sequence** advances every 2.6 seconds for review. Highlights compares three independent examples. The controls outside the phones belong to the viewer.

## Which states can appear

The table describes the fixtures available in this study. Check the connected device's capabilities and each reading's freshness. An unsupported fixture means this study has no reliable input for it. An unknown reading means a supported value is missing or stale. Show a dash for that value.

| Vehicle | Live instruments | Stationary | External charge | Moving |
| --- | --- | --- | --- | --- |
| EUC | Balance, PWM headroom, no pads | Stopped or idle draw. Engagement and parked status unknown | Only when the protocol reports charging | Draw, coast, regen with signed power |
| Onewheel / Refloat | Balance, PWM headroom, independent pad contact and voltage where available | Ready, balancing and parked with explicit package evidence. Otherwise stopped or unknown | Refloat charging report | Draw, coast, regen with signed power |
| Skateboard | Drive, signed power | Stopped or idle draw | Unsupported in this fixture | Draw, coast, regen with signed power |
| Scooter | Drive, signed power | Stopped or idle draw | Unsupported in this fixture | Draw, coast, regen with signed power |
| E-bike | Drive, signed power | Stopped or idle draw | Unsupported in this fixture | Draw, coast, regen with signed power |
| E-moto | Drive, signed power | Stopped or idle draw | Unsupported in this fixture | Draw, coast, regen with signed power |

All six support the connection examples. Power on, power off, sleep, shutdown and calibration progress lack a shared trustworthy report here. Leave the underlying vehicle state unknown when the link drops. Connecting describes the app. A future protocol with reliable evidence needs its own interactive example before visual acceptance.

## Transitions to exercise

| Open the live example | Evidence and expected change |
| --- | --- |
| [Mount and dismount](horizon-drive.html#states/balance) | A Ready report with left contact precedes Running at zero speed with both pads active. The glow builds along both ridges over 800 ms. After dismount the package returns to Ready and both contacts clear. Show Parked. Contact alone never establishes engagement. |
| [Charging](horizon-drive.html#states/charge) | With charging reported and the vehicle stationary, replace speed with the percentage. Move **Charge** from 0 to 100. The arc and lit road show the same fraction. At 100% show Battery full and stop the spark. A subsequent end report returns speed to the top and moves the last fresh percentage to Battery. |
| [Charge interrupted](horizon-drive.html#states/interrupt) | End charging before full, then restore it at the same level. A fresh end report says Charging stopped. The cause, charge power, range and time remaining can be unknown. Loss of communication never implies unplugging. |
| [Power and regen](horizon-drive.html#states/ride) | Positive draw gives way to coasting, then negative power while riding. Keep speed visible. Drive moves the power marker left. Balance retains headroom and shows signed power in the lower row. |
| [Coming to a stop](horizon-drive.html#states/stop) | Coasting becomes Stopped with fresh zero speed, then Idle draw with positive power. The moving trail stops. Zero speed alone leaves engagement and parking unknown. |
| [Connecting](horizon-drive.html#states/connect) | Connecting and Waiting for data both keep the instruments empty. The first fresh stationary sample can establish Stopped. |
| [Signal recovery](horizon-drive.html#states/recovery) | Stale and lost samples freeze and desaturate the scene. Clear readings, gradients, warnings and active contact markers immediately. Restore values on a fresh sample. Color returns over 450 ms. |

In Highlights, mount, charge, interruption, power and stop, switch **Live data** through Warning, Critical alert, Stale data, Signal lost, Reconnecting and Signal restored. Warnings tint the whole phone and keep the state legible. The temperatures are simulated readings. Severity comes from the warning report. After recovery select Live data to dismiss the recovery message. A fresh state can differ from the one before the interruption.

Follow [RideOperatingState::resolve](../../../crates/cutout-core/src/telemetry.rs), [battery current classification](../../../crates/cutout-core/src/battery_current.rs) and [Refloat decoding](../../../crates/cutout-protocols/src/refloat_codec.rs). Explicit riding or current movement overrides charging. Use only signed power whose direction is known. Each charge example supplies a separate sample voltage. The slider changes the charge level for visual review and provides no voltage model or charge rate.

## iOS and Android comparison

Use the [interactive sequences](horizon-drive.html#states) for implementation and review. Match the same data, units, season, time, viewport, scale, insets and animation clock on each platform. For a repeatable comparison, use 390 × 814 phones at 1×, Summer, Sunset, miles and reduced motion. Exclude the viewer controls and captions from phone comparisons.

| Existing view | What carries over and what changes |
| --- | --- |
| [Compare](horizon-drive.html#compare) and [All six](horizon-drive.html#vehicles) | Keep the header, scenery, instrument baseline and tabs fixed. The state sits next to the speed unit. Charging replaces the hero and instrument pair with battery progress and pack readings. |
| [Pressure](horizon-drive.html#pressure) and [Footpads](horizon-drive.html#pads) | Keep voltage gradients independent of contact. Preserve the unknown markers during link loss. Only pad-capable boards show the ridges. |
| [Power flow](horizon-drive.html#power) and [Stopped](horizon-drive.html#idle) | Preserve the signed flow scale. Stopped now includes an EUC with a charge report. Only external charging lights the road in proportion to battery level. |
| [Warnings](horizon-drive.html#alerts) and [Missing data](horizon-drive.html#gaps) | Reuse the edge, screen tint and badge. A single missing field leaves other fresh values visible. A missing stream clears all live values together. |

Record matched lossless frames from each native app before, during and after transitions. Include the 3.6 s spark cycle, 450 ms charge fill, pad glow, sky motion, warning appearance and interruption mid-animation. Repeat with reduced motion, which disables autoplay and retains manual stepping and static charge and pad levels. Require **zero differing pixels per synchronized frame** per [LIBCU-DOC-84](https://lific.mjc.lol/LIBCU/pages/308). Attach actual frames, diffs, counts and build identity separately for iOS and Android. Browser checks alone cannot establish native parity.

Run `node docs/mockups/ride-cockpit/check-states.cjs` with Playwright and Chrome available. Set `PLAYWRIGHT_MODULE` to a local module path or `CUTOUT_BROWSER_EXECUTABLE` to a browser path as needed. Set `HORIZON_SHEETS` to an output directory to export the nine example sheets.
