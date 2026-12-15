# CutOut interactive mockups

**[Open the library](index.html)** in a browser from a checkout of `main`. Select a collection, choose a view and interact with the phones. **Open separately** gives you the underlying HTML and its route. The examples use simulated readings.

## Which design to implement

Copy the **current interactive HTML** for the screen you are building. Follow the links below even when a ticket has an older attachment. The phone or watch inside the viewer is the design. The surrounding selectors, zoom controls and simulation tools belong to the viewer.

| Surface | Interactive reference | What to follow |
| --- | --- | --- |
| Ride | [All six vehicles](ride-cockpit/horizon-drive.html#vehicles) · [Pressure](ride-cockpit/horizon-drive.html#pressure) · [Footpads](ride-cockpit/horizon-drive.html#pads) | Balance and Drive layouts, vehicle context and sensor states |
| Ride transitions | [Power flow](ride-cockpit/horizon-drive.html#power) · [Warnings](ride-cockpit/horizon-drive.html#alerts) · [Missing data](ride-cockpit/horizon-drive.html#gaps) · [Stopped](ride-cockpit/horizon-drive.html#idle) | Run Play ride, change season and time, compare normal and reduced motion |
| Phone | [Devices](ride-cockpit/horizon-apex-echo.html#app) · [Map](ride-cockpit/horizon-apex-echo.html#app/map) · [Tune](ride-cockpit/horizon-apex-echo.html#app/tune) · [Pack](ride-cockpit/horizon-apex-echo.html#app/pack) · [More](ride-cockpit/horizon-apex-echo.html#app/more) | Navigation, forms, controls, feedback, recovery and return paths |
| Community | [Social](ride-cockpit/horizon-apex-echo.html#app/social) · [My clubs](ride-cockpit/horizon-apex-echo.html#app/groups) · [Events](ride-cockpit/horizon-apex-echo.html#app/calendar) · [Progress](ride-cockpit/horizon-apex-echo.html#app/progress) · [Contributions](ride-cockpit/horizon-apex-echo.html#app/contribute) | Shared rides, invitations, clubs, exploration, reviews and privacy |
| Watch | [Apple Watch](watch/index.html) · [Pairing from a phone](ride-cockpit/horizon-apex-echo.html#app/media) | Watch hardware and phone controls each have their own layout |
| Charging locations | [Horizon map](ride-cockpit/horizon-apex-echo.html#app/charging) · [Outlet and voting details](charging-spots/index.html?theme=dark) | Use Horizon for shared screens. The specialist prototype covers additional connector, placement and voting interactions |
| Competition | [Friends’ league](ride-cockpit/horizon-apex-echo.html#app/quests) · [Connected providers](ride-competition/index.html?theme=dark) | Use the provider prototype for its submission and ranking flows, with Horizon phone styling |
| Website | [Site preview instructions](cutout-site/README.md) · [Screenshot gallery](cutout-site/assets/screenshots/en/index.html) | Serve the website from its own root for localization and page routes. Marketing images describe the website only |

[Walkthrough instructions](ride-cockpit/README.md) cover additional routes, gestures and fixtures. Each example phone has independent state. Try the relevant actions and return paths before implementing a screen. Use the real Rust data and capabilities to decide what is available. Sample numbers, thresholds and names are illustrative.

## Comparing an implementation

Match each native platform to the same interactive example. Fix the viewport, insets, scale, units, text size, fixture and clock. Compare lossless frames pixel for pixel, including animation timing, easing, warning entry, recovery and reduced motion. Keep the expected image, native result and difference image with the build identity. Record any missing state or unresolved difference. A still image cannot verify motion.

## Earlier studies and exports

[Archive](index.html#archive) contains the older face concepts, [iOS v3](ios-test-ui/v3/index.html), and [iOS v2 assets](ios-test-ui/v2/README.md), including BMS and Live Activity studies. The original Horizon, Apex and Echo comparison shares a file with the current app. Use the `#app` routes for implementation and [Horizon Ride](ride-cockpit/horizon-drive.html) for the instrument.

PNGs, SVG sheets and ZIP downloads are snapshots for review. If they disagree with the interactive source on `main`, follow the interactive source. Keep new prototypes here and add their routes to the library and this table.
