"use strict";
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const { pathToFileURL } = require("node:url");
const { resolve } = require("node:path");
const assert = require("node:assert/strict");

(async () => {
  const browser = await chromium.launch(process.env.CUTOUT_BROWSER_EXECUTABLE
    ? { executablePath: process.env.CUTOUT_BROWSER_EXECUTABLE } : { channel: "chrome" });
  try {
    const page = await browser.newPage({ viewport: { width: 1250, height: 1140 }, reducedMotion: "reduce" });
    page.setDefaultTimeout(5000);
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    const library = pathToFileURL(resolve(__dirname, "../index.html")).href;
    await page.goto(library + "#app/battery-estimator");
    const frame = page.frameLocator("iframe");
    const slots = frame.locator(".slot");
    const phone = i => slots.nth(i).locator(".phone");
    const toggle = i => phone(i).getByRole("switch");
    const feed = (i, value) => slots.nth(i).getByLabel("Preview readings").selectOption(value);
    const vehicle = value => slots.first().getByLabel("Preview vehicle").selectOption(value);
    const click = (i, action) => phone(i).locator('[data-to="bat-' + action + '"]').click();
    const manual = phone(2);
    const chemistry = value => manual.locator("[data-chemistry]").selectOption(value);
    const wh = manual.locator("[data-bat=wh]");
    assert.equal(await toggle(0).isChecked(), false);
    assert.equal(await toggle(1).isChecked(), true);
    assert.match(await phone(0).innerText(), /Chemistry\s+Li-ion/);
    assert.equal(await phone(0).locator("[data-chemistry]").count(), 0, "factory chemistry is resolved read-only");
    assert.equal(await phone(0).locator(".estimatePlot").count(), 0);
    await toggle(0).check();
    await phone(0).locator("summary").click();
    for (const label of ["Measured voltage", "Sag-corrected voltage", "Reported charge", "Counted charge", "Estimated OCV"])
      assert.ok((await phone(0).innerText()).includes(label));
    assert.match(await phone(0).innerText(), /77%/);
    assert.match(await phone(0).innerText(), /Baseline voltage estimate · no wire SoC/);
    await feed(0, "stale");
    assert.match(await phone(0).innerText(), /Paused/);
    assert.doesNotMatch(await phone(0).innerText(), /72%|Learning/);
    await feed(0, "unsupported");
    assert.equal(await toggle(0).count(), 0);
    await feed(0, "live");
    for (const device of ["3", "4", "5"]) {
      await vehicle(device);
      assert.equal(await toggle(0).count(), 0);
      assert.equal(await phone(0).locator("[data-bat=wh]").count(), 1);
    }
    await vehicle("2");
    assert.equal(await toggle(0).isChecked(), false);
    await vehicle("0");
    assert.equal(await toggle(0).isChecked(), true);
    await toggle(0).uncheck();
    await feed(0, "error");
    await toggle(0).click();
    assert.equal(await toggle(0).isChecked(), false);
    assert.match(await phone(0).innerText(), /Couldn’t save/);
    await toggle(0).check();
    await feed(1, "moving");
    assert.match(await phone(1).innerText(), /Stop to edit/);
    await feed(1, "live");
    assert.equal(await manual.locator("[data-chemistry]").inputValue(), "");
    await chemistry("LiPo");
    assert.match(await manual.innerText(), /Enter capacity/);
    await wh.fill("0");
    await click(2, "save");
    assert.match(await manual.innerText(), /positive battery/);
    await wh.fill("850");
    await feed(2, "error");
    await click(2, "save");
    assert.equal(await wh.inputValue(), "850");
    await click(2, "save");
    assert.match(await manual.innerText(), /850 Wh/);
    for (const choice of ["LiPo", "Li-ion", "LiFePO4", "Lead-acid", ""]) {
      await chemistry(choice);
      const values = await manual.innerText();
      assert.equal(values.includes("Learning"), ["Li-ion", "LiPo"].includes(choice), choice);
      assert.equal(values.includes("Collecting data"), ["Li-ion", "LiPo", "LiFePO4"].includes(choice), choice);
      assert.doesNotMatch(values, /72%|799 Wh/);
    }
    await chemistry("LiPo");
    await feed(2, "noPrior");
    assert.match(await manual.innerText(), /Needs pack profile/);
    await page.reload();
    assert.equal(await toggle(0).isChecked(), true);
    assert.equal(await manual.locator("[data-chemistry]").inputValue(), "LiPo");
    assert.match(await manual.innerText(), /850 Wh/);
    await click(1, "replace");
    await phone(1).locator("[data-bat=wh]").fill("500");
    await click(1, "save");
    assert.doesNotMatch(await phone(1).innerText(), /72%|1110 Wh|20S|Learning/);
    await phone(1).locator("[data-chemistry]").selectOption("Li-ion");
    assert.match(await phone(1).innerText(), /Needs cell count/);
    await page.reload();
    assert.match(await phone(1).innerText(), /Needs cell count/);
    await click(0, "lang");
    assert.match(await phone(0).innerText(), /Estimador/);
    for (const width of [320, 390, 728, 1250]) {
      await page.setViewportSize({ width, height: 1060 });
      assert.deepEqual(await frame.locator(".phone:visible .scroll").evaluateAll(els =>
        els.filter(el => el.scrollWidth > el.clientWidth + 1).map(el => el.dataset.screen)), []);
    }
    await page.goto(library + "#app/tune");
    await phone(0).locator('[data-to="batterySetup"]').click();
    assert.equal(await toggle(0).isChecked(), false);
    await click(0, "ah");
    await phone(0).locator("[data-bat=ah]").fill("12.5");
    await phone(0).locator("[data-bat=volts]").fill("72");
    await click(0, "save");
    assert.match(await phone(0).innerText(), /900 Wh/);
    await page.goto(library + "#app/battery-capacity");
    await toggle(2).check();
    assert.match(await manual.innerText(), /Paused until you confirm/);
    assert.deepEqual(errors, []);
    console.log("Battery navigation, eligibility, chemistry, capacity, persistence and pack changes passed.");
  } finally {
    await browser.close();
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
