"use strict";
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright"),
  { pathToFileURL } = require("node:url"),
  { resolve } = require("node:path"),
  assert = require("node:assert/strict");
(async () => {
  const browser = await chromium.launch({
    ...(process.env.CUTOUT_BROWSER_EXECUTABLE
      ? { executablePath: process.env.CUTOUT_BROWSER_EXECUTABLE }
      : { channel: "chrome" }),
    headless: true,
  });
  try {
    const page = await browser.newPage({ viewport: { width: 1250, height: 980 } });
    page.setDefaultTimeout(7000);
    const errors = [];
    page.on("pageerror", (e) => {
      errors.push(e.message);
      console.log("JS:", e.message);
    });
    const url = pathToFileURL(resolve(__dirname, "../index.html")).href + "#app/";
    await page.goto(url + "more");
    const library = page.frameLocator("iframe"),
      phone = library.locator(".phone").first();
    const led = (key) => phone.locator("[data-led=" + key + "]"),
      go = (id) =>
        phone
          .locator('button[data-to="' + id + '"]')
          .first()
          .click();
    await go("lights");
    const assertStripColor = async (hex) => {
      const expected = "rgb(" + [...Buffer.from(hex.slice(1), "hex")].join(", ") + ")";
      const colors = await phone
        .locator(".ledOutput circle")
        .evaluateAll((dots) => Array.from(new Set(dots.map((dot) => getComputedStyle(dot).fill))));
      assert.deepEqual(colors, [expected], "Every LED should render the selected RGB channels");
    };
    for (const hex of ["#ff8e53", "#ff9ebb", "#c19eff", "#87ceff", "#86e8c6", "#fff3c9", "#ffffff"]) {
      await phone.locator('[data-color="' + hex + '"]').click();
      assert.equal(await led("color").inputValue(), hex);
      await assertStripColor(hex);
    }
    for (const hex of ["#ff0000", "#00ff00", "#0000ff", "#32def0"]) {
      await led("color").fill(hex);
      await assertStripColor(hex);
    }
    await led("power").uncheck();
    assert.equal(await phone.locator(".ledOutput svg").evaluate((e) => e.style.opacity), "0");
    await led("brightness").fill("45");
    await led("power").check();
    assert.equal(await phone.locator(".ledOutput svg").evaluate((e) => e.style.opacity), "0.45");
    await led("mode").selectOption("Effects");
    assert.equal(await phone.locator(".ledOutput [fill=currentColor]").count(), 0);
    await go("lightPatterns");
    assert.deepEqual(
      await phone.locator("[data-pattern]").evaluateAll((a) => a.map((e) => e.dataset.pattern)),
      ["1", "16", "22", "75"],
    );
    const ids = [];
    for (const g of ["Basic", "Curtain", "Trans", "Water", "Flow", "Tail", "Run", "Run Back", "Unmapped"]) {
      await led("group").selectOption(g);
      ids.push(
        ...(await phone.locator("[data-pattern]").evaluateAll((a) => a.map((e) => +e.dataset.pattern))),
      );
    }
    assert.deepEqual(
      ids.sort((a, b) => a - b),
      Array.from({ length: 228 }, (_, i) => i),
    );
    await go("back");
    assert.match(
      await phone.innerText(),
      /Magic Forward/,
      "Browsing a collection should not select a different pattern",
    );
    await go("lightPatterns");
    await phone.locator("input[type=search]").fill("nothing at all");
    assert.equal(await phone.locator("[data-pattern]").count(), 0);
    await phone.locator("input[type=search]").fill("75");
    await phone.locator('[data-pattern="75"]').click();
    assert.match(await phone.innerText(), /White Close/);
    await led("speed").fill("255");
    await go("lightPresets");
    await go("led-save");
    assert.match(await phone.innerText(), /Name this look/);
    await led("name").fill("Sunset");
    await go("led-save");
    await go("back");
    await led("mode").selectOption("Music");
    assert.equal(await led("music").locator("option").count(), 8);
    await led("music").selectOption("Pulse");
    await led("sensitivity").fill("20");
    await go("led-stop");
    assert.equal(await led("color").inputValue(), "#32def0");
    await assertStripColor("#32def0");
    await go("lightPresets");
    await go("led-apply");
    assert.equal(await led("speed").inputValue(), "255");
    assert.equal(await led("speed").locator("..").locator("output").innerText(), "100%");
    await go("lightTimer");
    await phone.locator(".ledDays input").first().check();
    await led("time").fill("19:00");
    await go("led-schedule");
    assert.match(await phone.innerText(), /19:00 · Mon/);
    await go("lightDetails");
    await go("led-disconnect");
    await go("led-connect");
    await go("back");
    await go("lights");
    assert.match(await phone.innerText(), /White Close/);
    await page.goto(url + "lighting");
    await library.locator('[data-screen="lightEffects"]').first().waitFor();
    for (const w of [320, 390, 728, 1250]) {
      await page.setViewportSize({ width: w, height: 960 });
      assert.deepEqual(
        await library.locator(".phone").evaluateAll((a) => a.map((e) => e.scrollWidth - e.clientWidth)),
        [0, 0, 0],
      );
    }
    await page.emulateMedia({ reducedMotion: "reduce" });
    assert.equal(
      await phone
        .locator(".meter")
        .first()
        .evaluate((el) => getComputedStyle(el).animationName),
      "none",
    );
    assert.deepEqual(errors, []);
    console.log(
      "Passed More, RGB values, custom, power, brightness, 9 groups / 228 patterns, search, speed, presets, music, schedule, reconnect, return, 4 widths and reduced motion",
    );
  } finally {
    await browser.close();
  }
})().catch((e) => {
  console.error(e.message);
  process.exitCode = 1;
});
