# Ride cockpit design mockups

Interactive HTML mockups and PNG renders for the cross-PEV Ride cockpit, multi-vehicle Garage, Map, and synced Ride Detail screens. All readings are simulated.

## Horizon Social

Open [Social](horizon-apex-echo.html#app/social) or [download the offline walkthrough and sixteen screen sheets](horizon-social.zip). Extract the ZIP and open `horizon-social.html`. From inside the app, choose **More → Community**.

The phones are independent examples. Stay on one phone to follow a task. Use the screen menu to reset that phone or jump to any of the 53 Community screens. Changing groups resets all examples. On narrow displays, use the screen menu in place of the group buttons.

- [Social](horizon-apex-echo.html#app/social) opens the feed, a live ride and a club. Tap the heart, add a comment, save the route or use **+** to share your own ride.
- [Groups](horizon-apex-echo.html#app/groups) starts with three memberships. Open Mesa, mute it and check that Foothills still has updates on. Plan a ride with Mesa as host and add Foothills. In **Club calendar**, filter by either club to find the same ride. Leave one club, then rejoin as a member. The other clubs keep their own settings.
- [Invites](horizon-apex-echo.html#app/invites) lets you preview a planned ride or club for Facebook, Reddit or a copied link. Switch to **Request only**, tap **Open as a visitor**, then go back and turn off the link. Try the old link to see what a visitor gets.
- [Calendar](horizon-apex-echo.html#app/calendar) lets you choose a sample calendar event, open an example .ics file or enter a Facebook event or Reddit post link. A link stays on the phone while you enter the details. Choose an audience and confirm you can organize the ride before publishing. Import Creek loop again to see the duplicate warning. Try **Add to calendar** on the Saturday ride for the reverse flow.
- [Contribute](horizon-apex-echo.html#app/contribute) lets you report a trail rule for a specific device or add a charging spot. Choose a pin, enter an access note and select Free or Paid. Try an offline save, then reconnect. You can also reach these forms from Trail explorer and the charging map.
- [Reviews](horizon-apex-echo.html#app/reviews) lets you correct a charging spot, track your contributions and simulate an independent review. Try an inconclusive decision, request a second review, then confirm the evidence. Open **Contributor reputation** to see the separate trail and charging totals. Eight verified contributions earn the example Local guide badge. Withdraw a contribution to see the count change.
- [Progress](horizon-apex-echo.html#app/progress) opens Trail explorer, My progress and the patch collection. In Hollow Creek, choose EUC and finish Glassfern Loop. The fog clears over 1.8 of 5 eligible miles, bringing city coverage to 36%. Tap **City coverage** for the district breakdown. Finish Moonbridge Cut to reach 100%. Switch to Scooter to try the same trails with different access. XP counts each trail once across devices. The city, trail geometry and access decisions are fictional.
- [Quests](horizon-apex-echo.html#app/quests) lets you complete a weekly quest, inspect XP history and change your goal. Join the friends’ league and review your entries to see how a correction changes the standings.
- [Rewards](horizon-apex-echo.html#app/rewards) shows a locked patch, a result under review and a customizable year in review. From **My progress**, add a sample ride, open **Patch collection** and pin High country to your profile.
- [Reminders](horizon-apex-echo.html#app/reminders) lets you simulate allowing or denying daily push notifications, choose a local time and preview a private Lock Screen alert. Choose a time after 10 PM to see the quiet hours adjustment. Tap the alert to open the selected update.
- [People](horizon-apex-echo.html#app/people) starts with Kai. Open Alex’s profile, invite Alex and choose **View as Alex** to accept. Send a message and open the ride invitation in the conversation.
- [Meetups](horizon-apex-echo.html#app/meetups) shows the meeting point after you join. Simulate a route change, confirm it and check in. Open **Share my location** to opt in for this ride. Try **Simulate signal loss → Stop sharing → Reconnect**.
- [Sharing](horizon-apex-echo.html#app/sharing) lets you compare a distance-only post with ride stats. Publish to friends, then remove the post. The saved ride stays on the phone.
- [Clubs](horizon-apex-echo.html#app/clubs) separates membership, distance challenges and territory contributions. Leave the club through **Members** to end both activities.
- [Discover](horizon-apex-echo.html#app/discover) lets you save a route, preview guidance, inspect a segment or bookmark a build and its read-only tune.
- [Privacy](horizon-apex-echo.html#app/privacy) covers profile visibility, notification choices, muting, reporting and blocking. Try blocking Alex from the shield on the live ride.

Riders, messages, positions, source checks, reputation and network changes are simulated. Reports cannot grant permission to ride or use an outlet. Sharing, calendar access and file selection are simulated too. The walkthrough runs locally. It never sends messages or notifications, requests GPS or changes a vehicle.

## Horizon Ride by vehicle type

Open [Balance and Drive](horizon-drive.html) locally or [download the HTML and eight screen sheets](horizon-drive.zip). This study updates the Ride instrument in the earlier app walkthrough. Select a phone to enlarge it. Select it again to return to the comparison.

- [All six vehicles](horizon-drive.html#vehicles) shows Balance for EUC and Onewheel, and Drive for skateboard, scooter, e-bike and e-moto. The connected vehicle determines the layout automatically.
- [Pressure](horizon-drive.html#pressure) compares light, medium and firm pressure with both pads active. As the signal rises, the light grows longer, wider and brighter along each ridge toward the center. The examples illustrate relative sensor strength. Measuring force would require calibration.
- [Footpads](horizon-drive.html#pads) lets you vary each foreground ridge on the first phone. The sliders use a sample 0–3.3 V range. Use the contact selector to compare both, left, right, neither and unknown. A device reporting contact alone gets the markers without an analog glow. Devices without footpad support keep the uninterrupted landscape.
- Both layouts show rolling efficiency in Wh/mi or Wh/km. Balance keeps power in the lower row. Drive puts it next to the battery.
- [Power flow](horizon-drive.html#power) compares acceleration, coasting and regenerative braking. Choose **Play ride** for a 13-second example. Orange moves right for draw and turquoise moves left for regen. The scale illustrates direction and magnitude. It does not measure available power or braking capacity.
- [Warnings](horizon-drive.html#alerts) compares low headroom on Balance with motor heat and a reported power restriction on Drive. [Missing data](horizon-drive.html#gaps) covers a learning estimate, unknown flow and lost telemetry. [Stopped](horizon-drive.html#idle) separates zero power, external charging and idle draw.

Change the season, time and units in the viewer. The scene respects reduced motion. All states can be inspected without playing the ride. Range, efficiency, accessory readings and warnings use sample data. The numbers are neither controller limits nor predictions for a real vehicle.

## Horizon app walkthrough

Open [the interactive app](horizon-apex-echo.html#app) or [download the offline walkthrough and 24 screen sheets](horizon-app.zip). Extract the archive and open `horizon-app.html` in a browser.

**Explore** opens six independent examples on larger displays — Devices, Live Map, Ride history, Tune, Pack and More. [Tune](horizon-apex-echo.html#app/tune) compares six vehicle types. The remaining groups show three examples each. Expand one phone to follow a task at full size. The original app archive has 71 views. The HTML source and Social archive include those views and 53 Community screens. To open a specific view directly, append its screen key to the filename, as in [Camera offline](horizon-apex-echo.html#app/screen-cameraOffline).

- On [Devices](horizon-apex-echo.html#app), **Connect** opens Ride. Turn off **Record on connect** first to try starting manually on Map. Tap the last ride to inspect it directly.
- In [Garage](horizon-apex-echo.html#app/connect), tap a vehicle to connect or use the pencil to manage it. Use **Try a demo** to explore another vehicle type.
- On [Map](horizon-apex-echo.html#app/map), pause or stop a ride, search History, then drag the time slider in a saved ride. On [Charging](horizon-apex-echo.html#app/charging), a pin and its list entry open the same spot.
- Open [More](horizon-apex-echo.html#app/more) for accessories, permissions, your community account and support. Music preferences live inside the player. Try [camera controls](horizon-apex-echo.html#app/camera), [music and watches](horizon-apex-echo.html#app/media), [Bluetooth captures](horizon-apex-echo.html#app/captures) and [recovery states](horizon-apex-echo.html#app/recovery).

The screen and group menus reset the selected example. In-app navigation keeps the current session’s draft values and searches. All vehicles, rides, maps, permissions and transfers are simulated. The prototype makes no device changes, requests no permissions and saves nothing after reload. Privacy and support links open the website.

### Report a bug or an unknown device

Open [Reports](horizon-apex-echo.html#app/reports) or choose **More → Report a bug**. Describe what happened, then review and send a text-only report. For an unrecognized device, choose **Device support**. You can leave the description blank and send a Bluetooth capture.

Select **Record a Bluetooth capture → Unknown device → Start read-only recording**. Add a settings observation if useful, then **Stop and save**. Check the file and choose **Attach to report**. Removing it from the draft leaves it in [Bluetooth captures](horizon-apex-echo.html#app/captures). You can also start either report from a saved file.

The [review](horizon-apex-echo.html#app/screen-reviewBug) shows a sample file that includes location. Try [retrying offline](horizon-apex-echo.html#app/screen-pendingBug) to see the simulated receipt. The preview records no Bluetooth traffic and sends nothing.

### Configure a vehicle

[Tune](horizon-apex-echo.html#app/tune) compares EUC, skateboard, Onewheel with Refloat, scooter, e-bike and e-moto. The examples show different connections. The vehicle type describes what you ride. The active connection determines which controls appear.

- On the EUC, open **Pedals**, enter a value for **Pedal hardness**, review it and discard the draft. Compare [another EUC](horizon-apex-echo.html#app/controls) with a pedal mode selector. [Pack](horizon-apex-echo.html#app/pack) shows cell readings for a vehicle reporting them.
- On the [skateboard](horizon-apex-echo.html#app/screen-deck), open [Drivetrain](horizon-apex-echo.html#app/drivetrain) to review a local speed and distance profile. Change the vehicle type and check that the available controller settings still follow the same connection.
- On [Onewheel](horizon-apex-echo.html#app/screen-board), search **All Refloat settings**. The [e-bike example](horizon-apex-echo.html#app/screen-ebike) shows a connection without controller settings.
- [Phone alarms and Ride display](horizon-apex-echo.html#app/phone) belong to the current vehicle. Try changing the phone threshold, closing the preview and switching vehicles through Garage. The display marker and vehicle limits stay independent. **Record on connect** lives beside Connect on Devices.

### Where the controls come from

The HTML embeds a snapshot of Rust descriptors from [device_settings.rs](../../../crates/cutout-protocols/src/device_settings.rs). The [session](../../../crates/cutout-protocols/src/device_session.rs) and [VESC settings session](../../../crates/cutout-protocols/src/vesc_settings_session.rs) select the profile. The [mobile settings interface](../../../crates/cutout-mobile-ffi/src/device_settings.rs) provides descriptors separately from observed values and actions.

The snapshot uses ordinary access with validation off and excludes diagnostic and unverified rows, as both phone apps do. It includes 14 and 8 rows for the two EUC examples, 91 for Refloat with internal lighting, 39 for the motor controller and 35 for the VESC app. The standard VESC examples lack fresh disengagement evidence, so their firmware fields are read only. Labels come from the app’s English strings. The snapshot is static. Recheck it after catalog changes. Sample values are illustrative and the browser never sends a command.

## Horizon, Apex and Echo

Open [the comparison](horizon-apex-echo.html) locally in a browser. The file works offline. Choose a face or tap a screen to zoom, then switch between Cruise, Push, Alarm and Signal lost. Copy the URL fragment to share a specific combination, such as [Echo with a sample estimate](horizon-apex-echo.html#echo/cruise/sample) or [Apex during an alarm](horizon-apex-echo.html#apex/alarm/unavailable).

The range selector shows sample mileage, a learning state, or the temperature fallback. The prototype does no range calculation. Echo's wave illustrates motion and pauses with Reduce Motion enabled. The landscape in Horizon is artwork. The vehicle controls and tab bar show placement only.

See the [comparison image](horizon-apex-echo.png) and the four ride states for [Horizon](horizon-states.png), [Apex](apex-states.png) and [Echo](echo-states.png).

Compare [low headroom](horizon-apex-echo.html#all/push/sample) with [an alarm](horizon-apex-echo.html#all/alarm/sample). An amber edge becomes a thicker coral outline, with a steady tint behind the readings. The warning text and symbol stay visible alongside the instruments. Signal lost clears the live values and warning tint, pauses Horizon and keeps the recorded trip distance.

### Horizon through the seasons

Open [Horizon at sunset](horizon-apex-echo.html#horizon/cruise/sample/summer/sunset) and choose a season and time. **All times** shows the eight skies for that season. Choose a thumbnail to see the full instrument. **Play day** cycles through dawn, sunrise, morning, noon, afternoon, sunset, dusk and night in 28 seconds. **Stop day** holds the current time while the scenery keeps moving. **Pause scene** stops both. With Reduce Motion enabled, the landscape starts still.

| Season | Interactive gallery | Still image |
| --- | --- | --- |
| Spring | [Drifting petals](horizon-apex-echo.html#horizon/cruise/sample/spring/sunrise/gallery) | [Spring](horizon-spring.png) |
| Summer | [Fireflies](horizon-apex-echo.html#horizon/cruise/sample/summer/sunset/gallery) | [Summer](horizon-summer.png) |
| Autumn | [Falling leaves](horizon-apex-echo.html#horizon/cruise/sample/autumn/afternoon/gallery) | [Autumn](horizon-autumn.png) |
| Winter | [Snow and northern lights](horizon-apex-echo.html#horizon/cruise/sample/winter/night/gallery) | [Winter](horizon-winter.png) |

The landscape and moving trail light are illustrations. Season and time are manual choices. They use no location, clock or weather data and have no effect on the ride readings.

## Earlier studies

- [index.html](index.html) — interactive cockpit mockup covering all six headroom faces (`Fused`, `Trail Map`, `Envelope`, `Road Sign`, `Mechanical`, `Swept Arc`), `Trail Pine` and `Graphite Signal` palettes, Dark and Daylight modes, `EUC`, `VESC Riding`, and `VESC Idle (-- mph)`, plus `Garage`, `Map`, and `Detail` views.
- [faces-comparison.html](faces-comparison.html) — three-way comparison of `Road Sign`, `Trail Map`, and `Mechanical Counter` across cruising, pushing, warning, and telemetry-lost states in Dark and Daylight modes.
- [trailmap-vs-ribbon.html](trailmap-vs-ribbon.html) — head-to-head comparison of `Trail Map` vs `Envelope Ribbon` alongside VESC footpad telemetry, stable-slot Garage rows, sunlight Map drawer, and synced Ride Detail time cursor.
- [original-system.html](original-system.html) — `Graphite Signal` eight-screen reference across EUC, VESC, E-Skate, Garage, Map, History, Ride Detail, and More.

Rendered PNGs in this directory capture the browser output of each view for side-by-side comparison against iOS and Android builds.
