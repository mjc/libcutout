// Capture the actual interactive screens with their sample data.
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const { pathToFileURL } = require("node:url");
const { resolve } = require("node:path");
const { mkdirSync, writeFileSync } = require("node:fs");
const { createHash } = require("node:crypto");
const assert = require("node:assert/strict");

const source = process.env.HORIZON_SOURCE || resolve(__dirname, "../ride-cockpit");
const output = resolve(__dirname, "assets/horizon");
const gallery = resolve(__dirname, "assets/screenshots/en");
const vehicles = ["euc", "onewheel", "eskate", "scooter", "ebike", "emoto"];
const screens = {
  map: "map",
  charging: "charging",
  tune: "tune",
  pack: "pack",
  lighting: "lightEffects",
  camera: "camera",
  detail: "detail",
  music: "music",
  community: "community",
  groups: "myClubs",
  progress: "areas",
  reputation: "reputation",
};
// Keep existing public image URLs current when a new gallery is published.
const aliases = {
  euc: "euc-main.png",
  detail: "ride-music-history.png",
  map: "ride-tracking.png",
  charging: "charging-map.png",
  tune: "tune.png",
  lighting: "rgb.jpg",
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
    const assets = [];
    const capture = async (phone, name) => {
      const file = name + ".jpg";
      const buffer = await phone.screenshot({
        path: resolve(output, file),
        quality: 92,
        animations: "disabled",
      });
      const sourceFile = vehicles.includes(name)
        ? "horizon-drive.html#vehicles"
        : "horizon-app.html#app/" + name;
      const record = (path, bytes) =>
        assets.push({
          scene: name,
          file: path,
          sourceFile,
          method: "rendered-html-mockup",
          sha256: createHash("sha256").update(bytes).digest("hex"),
        });
      record("../../horizon/" + file, buffer);
      const alias = aliases[name];
      if (alias) {
        const bytes = alias.endsWith(".png")
          ? await phone.screenshot({ type: "png", animations: "disabled" })
          : buffer;
        writeFileSync(resolve(gallery, alias), bytes);
        record(alias, bytes);
      }
    };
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
      if (name === "progress") await phone.locator('[data-to="fog-ride"]').click();
      await capture(phone, name);
    }
    const manifest = { schemaVersion: 2, gallery: "Horizon", deviceScaleFactor: 2, assets };
    writeFileSync(resolve(gallery, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
  } finally {
    await browser.close();
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
