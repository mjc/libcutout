"use strict";
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const { pathToFileURL } = require("node:url");
const { resolve } = require("node:path");
const assert = require("node:assert/strict");

(async () => {
  const browser = await chromium.launch(process.env.CUTOUT_BROWSER_EXECUTABLE
    ? { executablePath: process.env.CUTOUT_BROWSER_EXECUTABLE } : { channel: "chrome" });
  try {
    const page = await browser.newPage({ viewport: { width: 1100, height: 980 }, reducedMotion: "reduce" });
    page.setDefaultTimeout(5000);
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    page.on("console", msg => { if (msg.type() === "error") errors.push(msg.text()); });
    const library = pathToFileURL(resolve(__dirname, "../index.html")).href;
    const watch = pathToFileURL(resolve(__dirname, "index.html")).href;
    await page.goto(library + "#watch/horizon");
    assert.equal(await page.locator("select").inputValue(), "horizon");
    const frame = page.frameLocator("iframe");
    await frame.locator("#gallery .watch").nth(1).click();
    assert.equal(await frame.locator(".watch").count(), 1);
    await frame.locator(".watch").click();
    assert.equal(await frame.locator(".watch").count(), 6);

    const watches = page.locator("#gallery .watch");
    const readings = () => watches.evaluateAll(items =>
      items.map(item => [...item.querySelectorAll("text")].map(t => t.textContent).join(" ")));
    const layout = async () => assert.deepEqual(await page.evaluate(() => {
      const bugs = [], ids = new Set();
      if (document.documentElement.scrollWidth > innerWidth) bugs.push("horizontal overflow");
      for (const { id } of document.querySelectorAll("[id]")) {
        if (ids.has(id)) bugs.push("duplicate #" + id);
        ids.add(id);
      }
      for (const svg of document.querySelectorAll(".watch > svg")) {
        const box = svg.getBoundingClientRect();
        for (const [, id] of svg.outerHTML.matchAll(/(?:url\(#|href="#)([\w.-]+)/g)) {
          if (!svg.contains(document.getElementById(id))) bugs.push("unresolved #" + id);
        }
        for (const t of svg.querySelectorAll("text")) {
          const r = t.getBoundingClientRect();
          if (r.width && (r.left < box.left - 1 || r.right > box.right + 1 ||
              r.top < box.top - 1 || r.bottom > box.bottom + 1)) bugs.push(t.textContent);
        }
        if (/NaN|undefined/.test(svg.outerHTML)) bugs.push("invalid SVG value");
      }
      return bugs;
    }), []);
    const group = async name => {
      await page.locator("nav").getByRole("button", { name, exact: true }).click();
      assert.equal(await watches.count(), 6, name);
      await layout();
    };
    await page.goto(watch);
    assert.equal(await page.locator("nav [aria-pressed=true]").textContent(), "Horizon");
    await page.goto(watch + "#horizon");
    await watches.first().click();
    await page.keyboard.press("ArrowRight");
    assert.equal(await watches.count(), 1);
    assert.match(await page.locator("figcaption").textContent(), /Balance/i);
    await page.keyboard.press("Escape");
    assert.equal(await watches.count(), 6);
    assert.ok(await watches.nth(1).evaluate(el => document.activeElement === el));
    const pads = watches.nth(1).locator('path[stroke*="url("]');
    const glow = () => pads.evaluateAll(paths => paths.map(p => p.getAttribute('stroke-dasharray')));
    const original = await glow();
    assert.equal(original.length, 4);
    await page.selectOption("#contact", "none");
    assert.deepEqual(await glow(), original, "contact does not change the analog signal");
    await page.selectOption("#contact", "both");
    await page.locator("#left").press("ArrowLeft");
    const changed = await glow();
    assert.notEqual(changed[0], original[0]);
    assert.deepEqual(changed.slice(2), original.slice(2), "right ridge stays independent");
    for (const id of ["left", "right", "charge"]) {
      const control = page.locator("#" + id), target = watches.nth(id === "charge" ? 2 : 1);
      await control.press("Home");
      const low = await target.innerHTML();
      await control.press("End");
      assert.notEqual(await target.innerHTML(), low, id);
      assert.equal(await watches.count(), 6);
    }
    assert.match((await readings())[2], /100\s*%/);
    const road = watches.nth(2).locator('path[pathLength="100"][stroke-dasharray]');
    assert.equal(await road.count(), 4, "three lit road layers and a full arc");
    assert.equal(await watches.nth(2).locator(".rider").count(), 0, "full charge stops motion");
    await page.selectOption("#signal", "stale");
    assert.equal(await road.count(), 0, "no residual charge level in the scenery");
    assert.equal(await pads.count(), 0);
    await page.selectOption("#signal", "live");
    await page.locator("#charge").fill("68");
    assert.equal(await road.first().getAttribute("stroke-dasharray"), "68 101");
    for (const sky of ["Alpine", "Dusk", "Sunset", "Dawn", "Night", "Amber", "Auto"]) {
      await page.selectOption("#sky", sky);
      await layout();
    }
    await page.click("#dim");
    assert.doesNotMatch((await readings()).join(" "), /%|mph|km\/h|margin|Pack voltage/);
    assert.equal(await page.locator(".night").count(), 6);
    await page.click("#dim");
    await page.click("#units");
    assert.match((await readings())[0], /km\/h/);
    await page.click("#units");
    assert.match((await readings())[0], /mph/);
    await page.setViewportSize({ width: 320, height: 740 });
    for (const name of ["Ride", "Connect", "Alerts", "Signal", "Settings", "Horizon", "Faces"]) {
      await group(name);
      if (!["Horizon", "Faces"].includes(name)) continue;
      await page.selectOption("#signal", "live");
      const fresh = (await readings()).join(" ");
      assert.match(fresh, /\d\s*%/);
      for (const state of ["warning", "critical", "stale", "lost", "recovered", "live"]) {
        await page.selectOption("#signal", state);
        const values = (await readings()).join(" ");
        if (name==="Faces" && state==="stale") assert.match(values, /Last/)
        else if (["stale", "lost"].includes(state)) assert.doesNotMatch(values, /\d\s*(%|mph|km\/h|k?W\b)/);
        if (state === "recovered") assert.match(values, /\d\s*%/);
        if (state === "live") assert.equal(values, fresh);
        await layout();
      }
    }
    await page.goto(watch + "?direct#faces");
    assert.equal(await page.locator("nav [aria-pressed=true]").textContent(), "Faces");
    await group("Horizon");
    const running = () => document.getAnimations().some(a => a.playState === "running");
    assert.equal(await page.evaluate(running), false);
    await page.emulateMedia({ reducedMotion: "no-preference" });
    await page.waitForFunction(running);
    assert.equal(await watches.nth(3).evaluate(w => w.getAnimations({subtree:true}).length), 0);
    await page.selectOption("#signal", "lost");
    assert.equal(await page.evaluate(running), false);
    await page.selectOption("#signal", "recovered");
    assert.ok(await page.evaluate(() => document.getAnimations().some(a => a.animationName === "return-color")));
    await page.click("#motion");
    assert.equal(await page.evaluate(running), false);
    await page.click("#motion");
    await page.waitForFunction(running);
    await page.goto(watch + "?detail#horizon/charge");
    assert.equal(await watches.count(), 1);
    assert.match((await readings())[0], /Charging/);
    await page.goto(watch + "?detail#ride/duty-headroom");
    await page.waitForSelector('section[aria-label="Ride"]');
    assert.match((await readings())[0], /Duty margin/);
    assert.deepEqual(errors, []);
    console.log("Watch gallery, focus, telemetry, motion and SVG checks passed.");
  } finally {
    await browser.close();
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
