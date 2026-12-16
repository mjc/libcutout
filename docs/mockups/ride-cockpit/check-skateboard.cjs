"use strict";
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const { pathToFileURL } = require("node:url");
const { resolve } = require("node:path");
const assert = require("node:assert/strict");

(async () => {
  const browser = await chromium.launch({
    ...(process.env.CUTOUT_BROWSER_EXECUTABLE
      ? { executablePath: process.env.CUTOUT_BROWSER_EXECUTABLE }
      : { channel: "chrome" }),
    headless: true,
  });
  try {
    const page = await browser.newPage({ viewport: { width: 1250, height: 1220 }, hasTouch: true });
    page.setDefaultTimeout(4000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    const library = pathToFileURL(resolve(__dirname, "../index.html")).href;
    await page.goto(library + "#ride/skateboard-controls");
    const frame = page.frameLocator("iframe");
    const phones = frame.locator(".phone");
    const first = phones.first();
    const click = (id) => first.locator('[data-to="' + id + '"]').first().click();
    const down = (label) => first.locator('[data-hold="' + label + '"]');
    const active = async () =>
      frame.locator('[data-hold][aria-pressed="true"]').evaluateAll((els) => els.map((e) => e.dataset.hold));
    await first.locator(".gear").waitFor();
    assert.deepEqual(await phones.evaluateAll((ps) => ps.map((p) => p.querySelectorAll("[data-hold]").length)), [0, 2, 2]);
    assert.equal(await frame.locator(".gear").evaluateAll((gs) => gs.filter((g) => getComputedStyle(g).opacity === "1").length), 3);

    await click("remote");
    await click("mode-buttons");
    const brake = first.locator('[data-limit="brake"]');
    for (const value of ["0", "3.0001", "501", "1e2"]) {
      await brake.fill(value);
      await click("activateControl");
      assert.match(await first.locator('[role="alert"]').textContent(), /decimal/);
    }
    await brake.fill("2.125");
    await click("activateControl");
    await down("Throttle").hover();
    await page.mouse.down();
    assert.deepEqual(await active(), ["Throttle"]);
    await down("Brake").hover({ force: true });
    assert.deepEqual(await active(), []);
    await page.mouse.up();
    await down("Brake").focus();
    await page.keyboard.down("Space");
    assert.deepEqual(await active(), ["Brake"]);
    await page.keyboard.up("Space");
    assert.deepEqual(await active(), []);

    await click("remote");
    assert.equal(await brake.inputValue(), "2.125");
    assert.equal(await first.locator('[data-limit="throttle"]').inputValue(), "3");
    await click("mode-area");
    await click("activateControl");
    const lights = () => first.locator(".ridgeLight").evaluateAll((ridges) =>
      ridges.map((ridge) => Number(getComputedStyle(ridge).opacity)));
    await page.emulateMedia({ reducedMotion: "reduce" });
    assert.deepEqual(await lights(), [0.24, 0.24]);
    const box = await first.boundingBox();
    const point = (x, y) => ({ x: box.x + box.width * x, y: box.y + box.height * y });
    const left = point(0.15, 0.04), right = point(0.9, 0.04);
    await page.mouse.move(left.x, left.y);
    await page.mouse.down();
    assert.deepEqual(await active(), ["Brake"]);
    assert.deepEqual(await lights(), [1, 0.24]);
    await page.mouse.move(right.x, right.y);
    assert.deepEqual(await lights(), [0.24, 0.24]);
    assert.deepEqual(await active(), []);
    await page.mouse.move(left.x, left.y);
    assert.deepEqual(await active(), []);
    await page.mouse.up();

    const cdp = await page.context().newCDPSession(page);
    const touch = (type, touchPoints) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints });
    await touch("touchStart", [right]);
    assert.deepEqual(await active(), ["Throttle"]);
    assert.deepEqual(await lights(), [0.24, 1]);
    await touch("touchStart", [right, left]);
    assert.deepEqual(await lights(), [0.24, 0.24]);
    assert.deepEqual(await active(), []);
    await touch("touchEnd", []);
    await touch("touchStart", [left]);
    assert.deepEqual(await active(), ["Brake"]);
    await touch("touchCancel", []);
    assert.deepEqual(await active(), []);

    await click("remote");
    await click("mode-buttons");
    await click("saveControl");
    assert.equal(await first.locator("[data-hold]").count(), 0);
    await click("remote");
    await click("activateControl");
    await click("map");
    await click("ride");
    assert.equal(await first.locator("[data-hold]").count(), 0);

    await page.goto(library + "#app/tune");
    await phones.first().locator('[data-to="ride"]').waitFor();
    await phones.evaluateAll((ps) => ps.forEach((p) => p.querySelector('[data-to="ride"]').click()));
    const types = await phones.evaluateAll((ps) => ps.map((p) => [
      p.querySelector(".rideArt").textContent.includes("PWM headroom"),
      !!p.querySelector(".gear"),
      !!p.querySelector(".pads"),
    ]));
    assert.deepEqual(types, [
      [true, false, false], [false, true, false], [true, false, true],
      [false, false, false], [false, false, false], [false, false, false],
    ]);
    assert.deepEqual(errors, []);
    console.log("Six vehicle layouts, skateboard settings, limits, holds, crossing, multitouch and release passed.");
  } finally {
    await browser.close();
  }
})().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
