"use strict";
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const { pathToFileURL } = require("node:url");
const { resolve } = require("node:path");
const { mkdirSync } = require("node:fs");
const assert = require("node:assert/strict");

(async () => {
  const browser = await chromium.launch(process.env.CUTOUT_BROWSER_EXECUTABLE
    ? { executablePath: process.env.CUTOUT_BROWSER_EXECUTABLE } : { channel: "chrome" });
  try {
    const page = await browser.newPage({ viewport: { width: 1214, height: 1040 }, reducedMotion: "reduce" });
    page.setDefaultTimeout(6000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto(pathToFileURL(resolve(__dirname, "../index.html")).href + "#ride/operating-states");
    const library = page.frameLocator("iframe");
    await library.locator("#story").selectOption("balance");
    assert.match(await library.locator(".phone").nth(1).textContent(), /Balancing/);

    const url = pathToFileURL(resolve(__dirname, "horizon-drive.html")).href;
    await page.goto(url + "#states/charge");
    const phones = page.locator(".phone");
    const text = () => phones.allTextContents();
    const sequence = (key) => page.selectOption("#story", key);
    const condition = (key) => page.selectOption("#condition", key);
    const layout = async () => assert.deepEqual(await page.evaluate(() => {
      const bugs = [];
      if (document.documentElement.scrollWidth > innerWidth) bugs.push("overflow");
      // SVG getBBox includes the font's full descender below upright digits.
      // Measure ink vertically so large numbers can sit above the unit label.
      const ctx = document.createElement("canvas").getContext("2d");
      for (const svg of document.querySelectorAll("main svg")) {
        const rows = [...svg.querySelectorAll("text")].map(t => {
          const box = t.getBBox(), style = getComputedStyle(t);
          ctx.font = [style.fontWeight, style.fontSize, style.fontFamily].join(" ");
          const ink = ctx.measureText(t.textContent);
          box.y = Number(t.getAttribute("y")) - ink.actualBoundingBoxAscent;
          box.height = ink.actualBoundingBoxAscent + ink.actualBoundingBoxDescent;
          return [box, t.textContent];
        });
        for (const [i, [a, label]] of rows.entries()) {
          if (a.x < 0 || a.x + a.width > 390.01 || /NaN|undefined/.test(label)) bugs.push(label);
          for (const [b, other] of rows.slice(i + 1)) {
            if (a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height)
              bugs.push([label, other]);
          }
        }
      }
      return bugs;
    }), []);
    assert.equal(await page.inputValue("#story"), "charge");
    assert.equal(await page.isDisabled("#play"), true);
    assert.deepEqual(await page.evaluate(() => document.getAnimations().length), 0);
    const compare = async (patterns) => {
      const cards = await text();
      assert.equal(cards.length, patterns.length);
      patterns.forEach((pattern, i) => assert.match(cards[i], pattern));
    };
    await compare([/68 %Charging/, /100 %Battery full/, /Charging stopped.*100%/]);
    await page.locator("#level").press("Home");
    assert.equal(await phones.first().locator(".progress").count(), 0);
    await page.locator("#level").press("End");
    assert.match((await text())[0], /100 %Battery full/);
    await page.locator("#level").fill("42");
    assert.equal(await phones.first().locator(".progress").first().getAttribute("stroke-dasharray"), "42 101");
    await sequence("interrupt");
    await compare([/42 %Charging/, /Charging stopped.*42%/, /42 %Charging/]);
    await sequence("balance");
    await compare([/Left only.*Ready/, /Both active.*Balancing/, /No contact.*Parked/]);
    await page.click("#next");
    for (const state of ["Ready", "Balancing", "Parked"]) {
      assert.match((await text())[0], new RegExp(state));
      await page.click("#next");
    }
    await page.click("#all");
    assert.equal(await phones.count(), 3);
    await sequence("connect");
    await compare([/Connecting/, /Waiting for data/, /Stopped/]);
    await sequence("recovery");
    await compare([/Data stale/, /Signal lost/, /Signal restored/]);

    const vehicles = ["wheel", "euc", "skate", "scooter", "bike", "moto"];
    for (const key of ["highlights", "balance", "charge", "interrupt", "ride", "stop", "connect", "recovery"]) {
      await sequence(key);
      const allowed = key === "balance" ? ["wheel"] : ["charge", "interrupt"].includes(key) ? vehicles.slice(0, 2) : vehicles;
      assert.deepEqual(await page.locator("#vehicle option:enabled").evaluateAll(opts => opts.map(o => o.value).sort()),
        [...allowed].sort());
      for (const type of key === "highlights" ? ["wheel"] : allowed) {
        if (await page.isVisible("#vehicle")) await page.selectOption("#vehicle", type);
        if (key !== "highlights") {
          assert.equal(await page.locator(".pads").count(), type === "wheel" ? 3 : 0);
          if (!["wheel", "euc"].includes(type)) assert.doesNotMatch((await text()).join(), /PWM|Balancing|Parked/);
        }
        if (key === "ride") {
          await compare([/Riding/, /Coasting/, /Regen.*−640/]);
          assert.doesNotMatch((await text()).join(), /Charging/);
        }
        if (key === "stop") await compare([/Coasting/, /Stopped/, /Idle draw/]);
        await layout();
        await page.click("#units");
        await layout();
        await page.click("#units");
        if (await page.isHidden("#condition")) continue;
        const live = await text();
        for (const [signal, message] of Object.entries({
          warning: "Controller warm", critical: "Controller hot", stale: "Data stale",
          lost: "Signal lost", reconnecting: "Reconnecting", recovered: "Signal restored",
        })) {
          await condition(signal);
          for (const t of await text()) {
            assert.ok(t.includes(message), t);
            if (["stale", "lost", "reconnecting"].includes(signal)) assert.doesNotMatch(t, /[0-9%]|Both active/);
          }
          await layout();
        }
        await condition("live");
        assert.deepEqual(await text(), live);
      }
    }
    await sequence("highlights");
    for (const width of [320, 390, 728, 1214]) {
      await page.setViewportSize({ width, height: 1040 });
      await layout();
    }
    for (const season of ["Spring", "Summer", "Autumn", "Winter"]) {
      await page.selectOption("#season", season);
      for (const time of ["Dawn", "Sunrise", "Morning", "Noon", "Afternoon", "Sunset", "Dusk", "Night"]) {
        await page.selectOption("#time", time);
        await layout();
      }
    }
    console.log("Library, sequences, eligible vehicles, conditions, units, widths and 32 skies passed.");
    await page.emulateMedia({ reducedMotion: "no-preference" });
    await page.waitForSelector("#play:enabled");
    await sequence("charge");
    await page.click("#play");
    await page.waitForSelector(".charge-spark");
    await page.click("#play");
    assert.equal(await page.textContent("#play"), "Play sequence");
    await page.click("#play");
    await page.waitForSelector('[data-index="1"]');
    assert.match((await text())[0], /Battery full/);
    await page.waitForSelector('[data-index="2"]');
    assert.match((await text())[0], /Charging stopped/);
    await sequence("balance");
    await condition("lost");
    assert.ok(await page.evaluate(() => document.getAnimations().every(a => a.playState === "paused")));
    await condition("recovered");
    assert.ok(await page.evaluate(() => document.getAnimations().some(a => a.animationName === "restore-color")));
    await page.click("#play");
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.waitForSelector("#play:disabled");
    assert.equal(await page.evaluate(() => document.getAnimations().length), 0);
    assert.deepEqual(errors, []);
    console.log("Playback, pause, stale freeze, recovery and switching to reduced motion passed.");

    if (process.env.HORIZON_SHEETS) {
      const out = resolve(process.env.HORIZON_SHEETS);
      mkdirSync(out, { recursive: true });
      await page.goto(url + "?sheets#states");
      await page.addStyleTag({ content: "body{max-width:1214px}" });
      for (const [name, key, type, signal] of [
        ["states", "highlights"], ["balance", "balance"], ["charging", "charge", "euc"],
        ["interrupt", "interrupt", "wheel"], ["recovery", "recovery", "wheel"],
        ["connect", "connect", "bike"], ["regen", "ride", "skate"], ["stop", "stop", "scooter"],
        ["charge-warning", "charge", "euc", "critical"],
      ]) {
        await sequence(key);
        if (type) await page.selectOption("#vehicle", type);
        if (signal) await condition(signal);
        const { width, height } = await phones.first().boundingBox();
        assert.deepEqual([width, height], [390, 814]);
        await page.locator("main").screenshot({ path: resolve(out, "drive-" + name + ".png") });
      }
      console.log("Wrote nine lossless sheets to", out);
    }
  } finally {
    await browser.close();
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
