# Ride cockpit design mockups

Open the [interactive library](../index.html) on `main` and follow the [screen ownership guide](../README.md). Use [Horizon Ride](horizon-drive.html#vehicles) for live instruments and the [Horizon app](horizon-app.html#app) for phone interactions. On Devices, choose **Try a demo** and select a vehicle. Open **Tune → Ride display → Preview Ride**, then close the preview to return to your settings. All readings are simulated.

## Skateboard phone control

Open [Skateboard controls](horizon-app.html#app/skateboard) to compare the same parked board with input disabled, two buttons and a split touch area. On a narrow screen, use the screen menu to switch examples. [Phone control settings](horizon-app.html#app/screen-remote) opens the settings directly.

- On the first phone, tap the gear beside **More**. Choose **Buttons**, enter the separate brake and throttle currents and select **Activate preview**. Hold **Brake** on the left or **Throttle** on the right. Lift to release.
- Choose **Screen area** in the gear menu and activate the preview. The mint ridge on the left marks Brake. The peach ridge on the right marks Throttle. Hold either side to light its ridge. The left and right halves include the header and instruments. Crossing the middle or touching with another finger cancels the hold. Lift all fingers before trying again. The bottom bar stays available for navigation.
- Open the gear again to disable input or save settings without activating. Leaving Ride cancels the preview. Returning to Ride requires explicit activation. Each example keeps its own settings until reset.

The preview only shows input feedback. It never sends commands or simulates a braking distance. The gear represents a verified VESC skateboard connection with no balance application. Use Rust’s phone drive availability for actual connections. Selecting a vehicle type alone cannot enable the controls.

Run `node docs/mockups/ride-cockpit/check-skateboard.cjs` with Chrome and Playwright to check the library route, all six vehicle layouts, current validation, activation, holds and cancellation.

## External lighting

Open [Lighting](horizon-app.html#app/lighting) or choose **More → Lighting**. Choose **Effects** from the Mode row, tap the pattern name and search by name or ID. Changing the collection leaves the current effect in place. Choose **Color** to compare the swatches and an exact RGB value, or **Music** to try controller microphone sensitivity. All changes stay in that phone's demo session.

Run `node docs/mockups/ride-cockpit/check-lighting.cjs` from the repository root with Chrome and Playwright available. Set `PLAYWRIGHT_MODULE` or `CUTOUT_BROWSER_EXECUTABLE` for a custom installation. This checks the interactive library. See the [controller notes](../../melk-oc21.md) for physical verification.

## Horizon Social

Open [Social](horizon-app.html#app/social) or [download the offline walkthrough](horizon-social.zip). Extract the ZIP and open `horizon-social.html`. From inside the app, choose **More → Community**.

The phones are independent examples. Stay on one phone to follow a task. Use the screen menu to reset that phone or jump to any of the 53 Community screens. Changing groups resets all examples. On narrow displays, use the screen menu in place of the group buttons.

- [Social](horizon-app.html#app/social) opens the feed, a live ride and a club. Tap the heart, add a comment, save the route or use **+** to share your own ride.
- [Groups](horizon-app.html#app/groups) starts with three memberships. Open Mesa, mute it and check that Foothills still has updates on. Plan a ride with Mesa as host and add Foothills. In **Club calendar**, filter by either club to find the same ride. Leave one club, then rejoin as a member. The other clubs keep their own settings.
- [Invites](horizon-app.html#app/invites) lets you preview a planned ride or club for Facebook, Reddit or a copied link. Switch to **Request only**, tap **Open as a visitor**, then go back and turn off the link. Try the old link to see what a visitor gets.
- [Calendar](horizon-app.html#app/calendar) lets you choose a sample calendar event, open an example .ics file or enter a Facebook event or Reddit post link. A link stays on the phone while you enter the details. Choose an audience and confirm you can organize the ride before publishing. Import Creek loop again to see the duplicate warning. Try **Add to calendar** on the Saturday ride for the reverse flow.
- [Contribute](horizon-app.html#app/contribute) lets you report a trail rule for a specific device or add a charging spot. Choose a pin, enter an access note and select Free or Paid. Try an offline save, then reconnect. You can also reach these forms from Trail explorer and the charging map.
- [Reviews](horizon-app.html#app/reviews) lets you correct a charging spot, track your contributions and simulate an independent review. Try an inconclusive decision, request a second review, then confirm the evidence. Open **Contributor reputation** to see the separate trail and charging totals. Eight verified contributions earn the example Local guide badge. Withdraw a contribution to see the count change.
- [Progress](horizon-app.html#app/progress) opens Trail explorer, My progress and the patch collection. In Hollow Creek, choose EUC and finish Glassfern Loop. The fog clears over 1.8 of 5 eligible miles, bringing city coverage to 36%. Tap **City coverage** for the district breakdown. Finish Moonbridge Cut to reach 100%. Switch to Scooter to try the same trails with different access. XP counts each trail once across devices. The city, trail geometry and access decisions are fictional.
- [Quests](horizon-app.html#app/quests) lets you complete a weekly quest, inspect XP history and change your goal. Join the friends’ league and review your entries to see how a correction changes the standings.
- [Rewards](horizon-app.html#app/rewards) shows a locked patch, a result under review and a customizable year in review. From **My progress**, add a sample ride, open **Patch collection** and pin High country to your profile.
- [Reminders](horizon-app.html#app/reminders) lets you simulate allowing or denying daily push notifications, choose a local time and preview a private Lock Screen alert. Choose a time after 10 PM to see the quiet hours adjustment. Tap the alert to open the selected update.
- [People](horizon-app.html#app/people) starts with Kai. Open Alex’s profile, invite Alex and choose **View as Alex** to accept. Send a message and open the ride invitation in the conversation.
- [Meetups](horizon-app.html#app/meetups) shows the meeting point after you join. Simulate a route change, confirm it and check in. Open **Share my location** to opt in for this ride. Try **Simulate signal loss → Stop sharing → Reconnect**.
- [Sharing](horizon-app.html#app/sharing) lets you compare a distance-only post with ride stats. Publish to friends, then remove the post. The saved ride stays on the phone.
- [Clubs](horizon-app.html#app/clubs) separates membership, distance challenges and territory contributions. Leave the club through **Members** to end both activities.
- [Discover](horizon-app.html#app/discover) lets you save a route, preview guidance, inspect a segment or bookmark a build and its read-only tune.
- [Privacy](horizon-app.html#app/privacy) covers profile visibility, notification choices, muting, reporting and blocking. Try blocking Alex from the shield on the live ride.

Riders, messages, positions, source checks, reputation and network changes are simulated. Reports cannot grant permission to ride or use an outlet. Sharing, calendar access and file selection are simulated too. The walkthrough runs locally. It never sends messages or notifications, requests GPS or changes a vehicle.

## Horizon Ride by vehicle type

Open [Balance and Drive](horizon-drive.html) locally or [download the HTML and state matrix](horizon-drive.zip). The walkthrough embeds the same instruments. After editing the renderer or power animation here, run `python3 docs/mockups/ride-cockpit/sync-ride.py` and verify the six [Tune → Ride](horizon-app.html#app/tune) examples. Select a phone to enlarge it. Select it again to return to the comparison.

- [Operating states](horizon-drive.html#states) lets you try mounting, dismounting, charging, interruption, regen and signal recovery. Use **Play sequence** or **Next state**. Check the [vehicle and transition matrix](operating-states.md) for the readings that each state needs.
- [All six vehicles](horizon-drive.html#vehicles) shows Balance for EUC and Onewheel, and Drive for skateboard, scooter, e-bike and e-moto. The connected vehicle determines the layout automatically.
- [Type pending](horizon-drive.html#unknown) shows an unclassified connection with speed, battery and trip only. Ride controls read Unavailable and no headroom, power rail, footpads, vehicle context or mode guidance appears. Use **Set vehicle type: Scooter** to resolve the same session into Drive while keeping the speed, battery and trip readings, then **Back to pending type** to return. It never guesses the type from the connection name or telemetry.
- [Pressure](horizon-drive.html#pressure) compares light, medium and firm pressure with both pads active. As the signal rises, the light grows longer, wider and brighter along each ridge toward the center. The examples illustrate relative sensor strength. Measuring force would require calibration.
- [Footpads](horizon-drive.html#pads) lets you vary each foreground ridge on the first phone. The sliders use a sample 0–3.3 V range. Use the contact selector to compare both, left, right, neither and unknown. A device reporting contact alone gets the markers without an analog glow. Devices without footpad support keep the uninterrupted landscape.
- Both layouts show rolling efficiency in Wh/mi or Wh/km. Balance keeps power in the lower row. Drive puts it next to the battery.
- [Power flow](horizon-drive.html#power) compares acceleration, coasting and regenerative braking. Choose **Play ride** for a 13-second example. Orange moves right for draw and turquoise moves left for regen. The scale illustrates direction and magnitude. It does not measure available power or braking capacity.
- [Warnings](horizon-drive.html#alerts) compares low headroom on Balance with motor heat and a reported power restriction on Drive. [Missing data](horizon-drive.html#gaps) covers a learning estimate, unknown flow and lost telemetry. [Stopped](horizon-drive.html#idle) separates zero power, external charging and idle draw.

Change the season, time and units in the viewer. The scene respects reduced motion. All states can be inspected without playing the ride. Range, efficiency, accessory readings and warnings use sample data. The numbers are neither controller limits nor predictions for a real vehicle.

## Horizon app walkthrough

Open [the interactive app](horizon-app.html#app) or [download the offline walkthrough](horizon-app.zip). Extract the archive and open `horizon-app.html` in a browser. The archive’s walkthrough is kept byte-for-byte in sync with the checked-in HTML.

**Explore** opens six independent examples on larger displays — Devices, Live Map, Ride history, Tune, Pack and More. [Tune](horizon-app.html#app/tune) compares six vehicle types. The remaining groups show three examples each. Expand one phone to follow a task at full size. Use the screen menu for individual app and Community screens. To open a specific view directly, append its screen key to the filename, as in [Camera offline](horizon-app.html#app/screen-cameraOffline).

- On [Devices](horizon-app.html#app), **Connect** opens Ride. Toggle **Auto-connect** to control reconnection when your last vehicle is nearby. **Find another vehicle** opens Nearby and starts scanning; Garage has the same action.
- Ride has no display-customization sliders button; use **Tune → On this phone → Ride display**. **Record on connect** also lives under Tune or More → On this phone. Controller settings use inline **Apply** and **Discard** on each setting detail instead of a separate review screen.
- [Battery](horizon-app.html#app/screen-batteryKnown) resolves a known stock pack’s chemistry automatically, shows Reported charge from controller SoC or a baseline voltage fallback, and offers a Battery header with Done. Replacement still lets riders override chemistry. OCV settles to rested voltage after a minute when the chemistry supports it; LFP plateaus are excluded.
- In [Garage](horizon-app.html#app/connect), tap a vehicle to connect or use the pencil to manage it. Use **Try a demo** to explore another vehicle type.
- On [Map](horizon-app.html#app/map), pause or stop a ride, search History, then drag the time slider in a saved ride. On [Charging](horizon-app.html#app/charging), a pin and its list entry open the same spot.
- Open [More](horizon-app.html#app/more) for accessories, permissions, your community account and support. Music preferences live inside the player. Try [camera controls](horizon-app.html#app/camera), [music and watches](horizon-app.html#app/media), [Bluetooth captures](horizon-app.html#app/captures) and [recovery states](horizon-app.html#app/recovery).

The screen and group menus reset the selected example. In-app navigation keeps the current session’s draft values and searches. All vehicles, rides, maps, permissions and transfers are simulated. The prototype makes no device changes, requests no permissions and saves nothing after reload. Privacy and support links open the website.

### Report a bug or an unknown device

Open [Reports](horizon-app.html#app/reports) or choose **More → Report a bug**. Describe what happened, then review and send a text-only report. For an unrecognized device, choose **Device support**. You can leave the description blank and send a Bluetooth capture.

Select **Record a Bluetooth capture → Unknown device → Start read-only recording**. Add a settings observation if useful, then **Stop and save**. Check the file and choose **Attach to report**. Removing it from the draft leaves it in [Bluetooth captures](horizon-app.html#app/captures). You can also start either report from a saved file.

The [review](horizon-app.html#app/screen-reviewBug) shows a sample file that includes location. Try [retrying offline](horizon-app.html#app/screen-pendingBug) to see the simulated receipt. The preview records no Bluetooth traffic and sends nothing.

### Configure a vehicle

[Tune](horizon-app.html#app/tune) compares EUC, skateboard, Onewheel with Refloat, scooter, e-bike and e-moto. The examples show different connections. The vehicle type describes what you ride. The active connection determines which controls appear.

- On the EUC, open **Pedals**, enter a value for **Pedal hardness**, review it and discard the draft. Compare [another EUC](horizon-app.html#app/controls) with a pedal mode selector. [Pack](horizon-app.html#app/pack) shows cell readings for a vehicle reporting them.
- On the [skateboard](horizon-app.html#app/screen-deck), open [Drivetrain](horizon-app.html#app/drivetrain) to review a local speed and distance profile. Change the vehicle type and check that the available controller settings still follow the same connection.
- On [Onewheel](horizon-app.html#app/screen-board), search **All Refloat settings**. The [e-bike example](horizon-app.html#app/screen-ebike) shows a connection without controller settings.
- [Phone alarms, Ride display and Record on connect](horizon-app.html#app/screen-phoneSettings) are local to this phone. Open them from **Tune → On this phone** or **More → On this phone**. Ride no longer has a display-customization sliders button. Controller settings apply or discard inline on each setting detail.

### Battery estimates

Open [Battery estimator](horizon-app.html#app/estimator) or go to **Tune → On this phone → Battery**. Compare the default, an enabled example and a pack with missing details. The two menus above each phone simulate a vehicle and its readings. A voltage-only vehicle or unknown current polarity removes the switch entirely. Stale data pauses the estimate.

Turn on **Battery estimator** to see which calculations are available. Open **How it works** to compare measured voltage, sag correction, estimated open-circuit voltage and charge sources. For an unidentified pack, choose its chemistry and enter the label rating in Wh or use Ah × nominal V. An ambiguous lithium type stays unknown until confirmed. Learning requires a supported Li-ion or LiPo profile, cell count and capacity. LiFePO4 can use charge counting without curve learning. Lead-acid uses voltage only.

Try [Battery capacity](horizon-app.html#app/battery) for automatic capacity, replacement and pack review. A unique factory pack resolves its chemistry and capacity automatically; changing the pack exposes chemistry and Wh inputs. When the controller has no wire SoC, Reported falls back to the voltage estimate. OCV learning only snaps to a rested reading after 60 seconds parked and excludes LiFePO4’s plateau. The walkthrough simulates saved choices separately for each phone and vehicle using browser storage where available. It never writes to a controller. Native clients must use Rust for eligibility, readiness, measurements and persistence. Run `node docs/mockups/ride-cockpit/check-estimator.cjs` with Playwright and Chrome to exercise the flow.

### Where the controls come from

The HTML embeds a snapshot of Rust descriptors from [device_settings.rs](../../../crates/cutout-protocols/src/device_settings.rs). The [session](../../../crates/cutout-protocols/src/device_session.rs) and [VESC settings session](../../../crates/cutout-protocols/src/vesc_settings_session.rs) select the profile. The [mobile settings interface](../../../crates/cutout-mobile-ffi/src/device_settings.rs) provides descriptors separately from observed values and actions.

The snapshot uses ordinary access with validation off and excludes diagnostic and unverified rows, as both phone apps do. It includes 14 and 8 rows for the two EUC examples, 91 for Refloat with internal lighting, 39 for the motor controller and 35 for the VESC app. The standard VESC examples lack fresh disengagement evidence, so their firmware fields are read only. Labels come from the app’s English strings. The snapshot is static. Recheck it after catalog changes. Sample values are illustrative and the browser never sends a command.

## Horizon scenery study

Try [low headroom](horizon-app.html#horizon/push/sample), [an alarm](horizon-app.html#horizon/alarm/sample) and [lost telemetry](horizon-app.html#horizon/signal-lost/unavailable). Switch the range fixture to see the sample, learning and temperature fallback states. This study demonstrates scenery and simulated readings. Use [Horizon Ride](horizon-drive.html#vehicles) for the production instrument layout.

Open [Horizon at sunset](horizon-app.html#horizon/cruise/sample/summer/sunset) and choose a season and time. **All times** shows the eight skies for that season. Choose a thumbnail to see the full instrument. **Play day** cycles through dawn, sunrise, morning, noon, afternoon, sunset, dusk and night in 28 seconds. **Stop day** holds the current time while the scenery keeps moving. **Pause scene** stops both. With Reduce Motion enabled, the landscape starts still.

| Season | Interactive gallery |
| --- | --- |
| Spring | [Drifting petals](horizon-app.html#horizon/cruise/sample/spring/sunrise/gallery) |
| Summer | [Fireflies](horizon-app.html#horizon/cruise/sample/summer/sunset/gallery) |
| Autumn | [Falling leaves](horizon-app.html#horizon/cruise/sample/autumn/afternoon/gallery) |
| Winter | [Snow and northern lights](horizon-app.html#horizon/cruise/sample/winter/night/gallery) |

The landscape and moving trail light are illustrations. Season and time are manual choices. They use no location, clock or weather data and have no effect on the ride readings.

## Earlier studies

- [index.html](index.html) — interactive cockpit mockup covering all six headroom faces (`Fused`, `Trail Map`, `Envelope`, `Road Sign`, `Mechanical`, `Swept Arc`), `Trail Pine` and `Graphite Signal` palettes, Dark and Daylight modes, `EUC`, `VESC Riding`, and `VESC Idle (-- mph)`, plus `Garage`, `Map`, and `Detail` views.
- [faces-comparison.html](faces-comparison.html) — three-way comparison of `Road Sign`, `Trail Map`, and `Mechanical Counter` across cruising, pushing, warning, and telemetry-lost states in Dark and Daylight modes.
- [trailmap-vs-ribbon.html](trailmap-vs-ribbon.html) — head-to-head comparison of `Trail Map` vs `Envelope Ribbon` alongside VESC footpad telemetry, stable-slot Garage rows, sunlight Map drawer, and synced Ride Detail time cursor.
- [original-system.html](original-system.html) — `Graphite Signal` eight-screen reference across EUC, VESC, E-Skate, Garage, Map, History, Ride Detail, and More.

These earlier studies are historical. Follow the current interactive HTML for implementation and review.
