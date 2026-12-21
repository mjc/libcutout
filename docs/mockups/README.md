# CutOut interactive mockups

**[Open the library](index.html)** in a browser from a checkout of `main`. Choose **Try a demo** on the Devices screen and select a vehicle. Use the tabs to explore the app. The view menu also opens individual instrument and transition examples. **Open separately** gives you the underlying HTML and its route. The examples use simulated readings.

The [hosted library](https://cutout.lol/demo) uses the same [catalog](catalog.js). Visitors with the demo password can open a collection, search for a task and copy a link to share it. For example, [My clubs](https://cutout.lol/demo#community/groups) goes straight to club memberships after sign-in. See [server setup](cutout-site/README.md#password-protected-demo-library) for publishing changes.

## Which design to implement

Horizon is the only Ride design. Open the **current interactive HTML on main** and perform the task before implementing or reviewing a screen. Record the route and states you checked. Use the links below even when a ticket has an older attachment. The phone or watch inside the viewer is the design. The surrounding selectors, zoom controls and simulation tools belong to the viewer.

| Surface | Interactive reference | What to follow |
| --- | --- | --- |
| Ride | [All six vehicles](ride-cockpit/horizon-drive.html#vehicles) · [Type pending](ride-cockpit/horizon-drive.html#unknown) · [Pressure](ride-cockpit/horizon-drive.html#pressure) · [Footpads](ride-cockpit/horizon-drive.html#pads) | Balance and Drive layouts, vehicle context and sensor states |
| Skateboard controls | [Disabled, Buttons and Screen area](ride-cockpit/horizon-app.html#app/skateboard) · [Settings](ride-cockpit/horizon-app.html#app/screen-remote) | Use this walkthrough for the Ride gear, illuminated Brake and Throttle ridges in Screen area, hold feedback, release and cancellation on eligible connections. Use Horizon Ride for the underlying instruments |
| Operating states | [Interactive sequences](ride-cockpit/horizon-drive.html#states) · [Vehicle and transition matrix](ride-cockpit/operating-states.md) | Use the live examples for balancing, charging, dismount, parked, stopping and signal recovery |
| Ride transitions | [Power flow](ride-cockpit/horizon-drive.html#power) · [Warnings](ride-cockpit/horizon-drive.html#alerts) · [Missing data](ride-cockpit/horizon-drive.html#gaps) · [Stopped](ride-cockpit/horizon-drive.html#idle) | Run Play ride, change season and time, compare normal and reduced motion |
| Phone | [Devices](ride-cockpit/horizon-app.html#app) · [Map](ride-cockpit/horizon-app.html#app/map) · [Tune](ride-cockpit/horizon-app.html#app/tune) · [Pack](ride-cockpit/horizon-app.html#app/pack) · [More](ride-cockpit/horizon-app.html#app/more) | Navigation, forms, controls, feedback, recovery and return paths |
| Battery settings | [Estimator](ride-cockpit/horizon-app.html#app/estimator) · [Capacity and replacement](ride-cockpit/horizon-app.html#app/battery) | Tune → On this phone → Battery. Check automatic stock chemistry, chemistry overrides during replacement, Wh, Reported charge fallback, parked OCV and missing readings. |
| External lighting | [Lighting](ride-cockpit/horizon-app.html#app/lighting) · [Patterns](ride-cockpit/horizon-app.html#app/screen-lightPatterns) | Open More → Lighting. Try a solid color, choose a pattern, set its speed or switch to controller music. The strip uses the selected RGB value for solid colors. The tempo display makes no prediction about effect colors. |
| Community | [Social](ride-cockpit/horizon-app.html#app/social) · [My clubs](ride-cockpit/horizon-app.html#app/groups) · [Events](ride-cockpit/horizon-app.html#app/calendar) · [Progress](ride-cockpit/horizon-app.html#app/progress) · [Contributions](ride-cockpit/horizon-app.html#app/contribute) | Shared rides, invitations, clubs, exploration, reviews and privacy |
| Apple Watch | [Horizon](watch/index.html#horizon) · [Complications](watch/index.html#faces) · [Ride details](watch/index.html#ride) · [Pairing from a phone](ride-cockpit/horizon-app.html#app/media) | Use Horizon for the watch app and Faces for the CutOut accessories on the system clock. Pairing belongs to the phone. |
| Charging locations | [Horizon map](ride-cockpit/horizon-app.html#app/charging) · [Outlet and voting details](charging-spots/index.html?theme=dark) | Use Horizon for shared screens. The specialist prototype covers additional connector, placement and voting interactions |
| Competition | [Friends’ league](ride-cockpit/horizon-app.html#app/quests) · [Connected providers](ride-competition/index.html?theme=dark) | Use the provider prototype for its submission and ranking flows, with Horizon phone styling |
| Website | [Site preview instructions](cutout-site/README.md) · [Screenshot gallery](cutout-site/assets/screenshots/en/index.html) | Serve the website from its own root for localization and page routes. Marketing images describe the website only |

On [Apple Watch](watch/index.html#horizon), select a watch to enlarge it. Use the arrow keys to step through the gallery and Escape to return. Try the charge slider, dim display, warning and reconnection states. [Balance](watch/index.html#horizon/balance) and [Parked](watch/index.html#horizon/parked) simulate Refloat data that the current phone snapshot lacks. Vary contact and the two voltages separately. Never infer engagement from pressure or zero speed. Night shows elapsed time with motion stopped. [Faces](watch/index.html#faces) shows where each complication appears. Only an explicitly marked last observation may retain an expired value.

[Walkthrough instructions](ride-cockpit/README.md) cover additional routes, gestures and fixtures. Each example phone has independent state. Try the relevant actions and return paths before implementing a screen. Use the real Rust data and capabilities to decide what is available. Sample numbers, thresholds and names are illustrative.

## Comparing an implementation

Match each native platform to the same interactive example. Fix the viewport, insets, scale, units, text size, fixture and clock. Compare lossless frames pixel for pixel, including animation timing, easing, warning entry, recovery and reduced motion. Keep the expected image, native result and difference image with the build identity. Record any missing state or unresolved difference. A still image cannot verify motion.

## Earlier studies and exports

[Archive](index.html#archive) contains the older face concepts, [iOS v3](ios-test-ui/v3/index.html), and the interactive scenery study. The [iOS v2 notes](ios-test-ui/v2/README.md) describe the earlier screens. The [Horizon scenery study](ride-cockpit/horizon-app.html#horizon/cruise/sample) shows seasonal transitions. Use [Horizon Ride](ride-cockpit/horizon-drive.html) for current instruments.

Use screenshots, exported sheets, videos and ZIPs only to document or reproduce a comparison. Always open the interactive source on `main` to determine layout, behavior and motion. Keep new prototypes here and add their routes to the library and this table.
