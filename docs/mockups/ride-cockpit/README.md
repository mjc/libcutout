# Ride cockpit design mockups

Interactive HTML mockups and PNG renders for the cross-PEV Ride cockpit, multi-vehicle Garage, Map, and synced Ride Detail screens. All readings are simulated.

## Horizon, Apex and Echo

Open [the comparison](horizon-apex-echo.html) locally in a browser. The file works offline. Choose a face or tap a screen to zoom, then switch between Cruise, Push, Alarm and Signal lost. Copy the URL fragment to share a specific combination, such as [Echo with a sample estimate](horizon-apex-echo.html#echo/cruise/sample) or [Apex during an alarm](horizon-apex-echo.html#apex/alarm/unavailable).

The range selector shows sample mileage, a learning state, or the temperature fallback. The prototype does no range calculation. Echo's wave illustrates motion and pauses with Reduce Motion enabled. The landscape in Horizon is artwork. The vehicle controls and tab bar show placement only.

See the [comparison image](horizon-apex-echo.png) and the four ride states for [Horizon](horizon-states.png), [Apex](apex-states.png) and [Echo](echo-states.png).

## Earlier studies

- [index.html](index.html) — interactive cockpit mockup covering all six headroom faces (`Fused`, `Trail Map`, `Envelope`, `Road Sign`, `Mechanical`, `Swept Arc`), `Trail Pine` and `Graphite Signal` palettes, Dark and Daylight modes, `EUC`, `VESC Riding`, and `VESC Idle (-- mph)`, plus `Garage`, `Map`, and `Detail` views.
- [faces-comparison.html](faces-comparison.html) — three-way comparison of `Road Sign`, `Trail Map`, and `Mechanical Counter` across cruising, pushing, warning, and telemetry-lost states in Dark and Daylight modes.
- [trailmap-vs-ribbon.html](trailmap-vs-ribbon.html) — head-to-head comparison of `Trail Map` vs `Envelope Ribbon` alongside VESC footpad telemetry, stable-slot Garage rows, sunlight Map drawer, and synced Ride Detail time cursor.
- [original-system.html](original-system.html) — `Graphite Signal` eight-screen reference across EUC, VESC, E-Skate, Garage, Map, History, Ride Detail, and More.

Rendered PNGs in this directory capture the browser output of each view for side-by-side comparison against iOS and Android builds.
