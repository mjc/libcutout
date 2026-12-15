# Ride cockpit design mockups

Interactive HTML mockups and PNG renders for the cross-PEV Ride cockpit, multi-vehicle Garage, Map, and synced Ride Detail screens. All readings are simulated.

## Horizon app walkthrough

Open [the interactive app](horizon-apex-echo.html#app) or [download the offline walkthrough and 21 screen sheets](horizon-app.zip). Extract the archive and open `horizon-app.html` in a browser.

**Explore** opens six independent examples on larger displays — Devices, Live Map, Ride history, Tune, Pack and More. The other groups show three examples each. Expand one phone to follow a task at full size. On a phone, use the screen menu to jump to any of the 59 views. To open a specific view directly, append its screen key to the filename, as in [Camera offline](horizon-apex-echo.html#app/screen-cameraOffline).

- On [Devices](horizon-apex-echo.html#app), **Connect** opens Ride. Turn off **Record on connect** first to try starting manually on Map. Tap the last ride to inspect it directly.
- In [Garage](horizon-apex-echo.html#app/connect), tap a vehicle to connect or use the pencil to manage it. The board and unicycle show different tools in Tune and More.
- On [Map](horizon-apex-echo.html#app/map), pause or stop a ride, search History, then drag the time slider in a saved ride. On [Charging](horizon-apex-echo.html#app/charging), a pin and its list entry open the same spot.
- Inspect [cell voltages](horizon-apex-echo.html#app/vehicle), review [board settings](horizon-apex-echo.html#app/board), or search [More](horizon-apex-echo.html#app/more) and [Setup](horizon-apex-echo.html#app/setup). Try [camera controls](horizon-apex-echo.html#app/camera), [music and watches](horizon-apex-echo.html#app/media), [Bluetooth captures](horizon-apex-echo.html#app/captures) and [recovery states](horizon-apex-echo.html#app/recovery).

The screen and group menus reset the selected example. In-app navigation keeps the current session’s draft values and searches. All vehicles, rides, maps, permissions and transfers are simulated. The prototype makes no device changes, requests no permissions and saves nothing after reload. Privacy and support links open the website.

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
