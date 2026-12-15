// Capture the actual interactive screens with their sample data.
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const { pathToFileURL } = require("node:url");
const { resolve } = require("node:path");
const { mkdirSync } = require("node:fs");
const assert = require("node:assert/strict");

const source = process.env.HORIZON_SOURCE || resolve(__dirname, "../ride-cockpit");
const output = resolve(__dirname, "assets/horizon");
const vehicles = ["euc", "onewheel", "eskate", "scooter", "ebike", "emoto"];
const screens = {
  map: "map",
  charging: "charging",
  tune: "tune",
  pack: "pack",
  lighting: "lightEffects",
  camera: "camera",
  detail: "detail",
  community: "community",
};

async function main() {
  mkdirSync(output, { recursive: true });
  const browser = await chromium.launch({ executablePath: process.env.CUTOUT_BROWSER_EXECUTABLE });
  try {
    const page = await browser.newPage({
      viewport: { width: 1260, height: 1080 },
      deviceScaleFactor: 2,
      reducedMotion: "reduce",
    });
    page.setDefaultTimeout(5000);
    const capture = (phone, name) => phone.screenshot({
      path: resolve(output, name + ".jpg"), quality: 92, animations: "disabled",
    });
    const drive = pathToFileURL(resolve(source, "horizon-drive.html"));
    await page.goto(drive.href + "#vehicles");
    await page.selectOption("#time", "Sunset");
    const phones = page.locator(".phone");
    assert.equal(await phones.count(), vehicles.length);
    for (const [i, label] of ["EUC", "Onewheel", "Skateboard", "Scooter", "E-bike", "E-moto"].entries()) {
      const phone = phones.nth(i);
      assert.ok((await phone.textContent()).includes(label));
      await capture(phone, vehicles[i]);
    }
    const app = pathToFileURL(resolve(source, "horizon-app.html"));
    for (const [name, id] of Object.entries(screens)) {
      await page.goto(app.href + "#app/" + name);
      const phone = phones.filter({ has: page.locator('[data-screen="' + id + '"]') }).first();
      await capture(phone, name);
    }
  } finally {
    await browser.close();
  }
}

main().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
