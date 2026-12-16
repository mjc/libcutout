"""Keep the offline walkthrough's embedded Ride renderer in sync with Horizon Ride."""

from pathlib import Path
from textwrap import indent, dedent

root = Path(__file__).parent
drive = (root / "horizon-drive.html").read_text()
walkthrough = root / "horizon-app.html"


def section(start, end):
    first = drive.index(start)
    return drive[first : drive.index(end, first)]


def sync(html, start, end, content):
    first = html.index(start) + len(start)
    return html[:first] + "\n" + content + html[html.index(end, first) :]


# The walkthrough already provides the landscape, vector primitives and tab bar.
# Keep Ride warning helpers scoped to the embedded renderer.
renderer = (
    section("      function warningLight(", "      const seasons =")
    + section("      const ivory =", "      const examples =")
    + section("      function formatWatts(", "      function phone(")
)
motion = indent(dedent(section("      .flow {", "      [data-stop]")), "    ")
html = sync(
    walkthrough.read_text(),
    "    /* Begin Ride motion from sync-ride.py */",
    "    /* End Ride motion */",
    motion,
)
html = sync(
    html,
    "    // Begin Ride renderer from sync-ride.py",
    "    // End Ride renderer",
    "    const horizonRide = (() => {\n      const metric = false;\n"
    + renderer
    + "      return { vehicles, rideSvg };\n    })();\n",
)
walkthrough.write_text(html)
