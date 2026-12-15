// Exercise the public app offline. All requests, including both forms, stay in this test.
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const assert = require("node:assert/strict");
const { resolve } = require("node:path");
const { readFileSync } = require("node:fs");
const { createHash } = require("node:crypto");

async function main() {
  const gallery = resolve(__dirname, "assets/screenshots/en");
  const manifest = JSON.parse(readFileSync(resolve(gallery, "manifest.json"), "utf8"));
  for (const { file, sha256 } of manifest.assets) {
    const image = readFileSync(resolve(gallery, file));
    assert.equal(createHash("sha256").update(image).digest("hex"), sha256, file);
  }
  const browser = await chromium.launch({ executablePath: process.env.CUTOUT_BROWSER_EXECUTABLE });
  const errors = [];
  try {
    const page = await browser.newPage({ reducedMotion: "reduce" });
    page.setDefaultTimeout(5500);
    page.on("pageerror", (error) => errors.push(error.message));
    const posts = [];
    const origin = "https://cutout.test";
    await page.route("**/*", async (route) => {
      const url = new URL(route.request().url());
      assert.equal(url.origin, origin);
      if (url.pathname === "/v1/alpha-signup/config") {
        return route.fulfill({ json: { enabled: true, site_key: "fixture", action: "alpha_signup" } });
      }
      if (route.request().method() === "POST") {
        posts.push({ path: url.pathname, ...route.request().postDataJSON() });
        return route.fulfill({ status: 202, json: { status: "received", request_id: "test" } });
      }
      return route.fulfill({ path: resolve(__dirname, url.pathname.slice(1) || "index.html") });
    });
    await page.addInitScript(() => {
      window.turnstile = {
        render(target, options) {
          const sample = document.createElement("div");
          sample.style.width = options.size === "compact" ? "150px" : "300px";
          document.querySelector(target).append(sample);
          setTimeout(() => options.callback("test-token"), 0);
          return "fixture";
        },
        reset() {},
        remove() {},
      };
    });

    for (const lang of ["en", "es"]) {
      const copy = readFileSync(resolve(__dirname, "locales", lang + ".json"), "utf8");
      assert.doesNotMatch(copy, /\b(?:Horizon|Veteran|decoders?|decodificadores?)\b/i);
      assert.match(copy, /LeaperKim \(NOSFET\)/);
      assert.match(copy, /Begode \(Gotway\)/);
      for (const route of [
        "home",
        "guide",
        "roadmap",
        "about",
        "support",
        "signup",
        "privacy",
        "remove-request",
      ]) {
        await page.setViewportSize({ width: 320, height: 880 });
        await page.goto(origin + "/?page=" + route + "&lang=" + lang);
        await page.locator("main h1").waitFor();
        assert.equal(await page.locator("html").getAttribute("lang"), lang);
        assert.doesNotMatch(
          await page.locator("#app").textContent(),
          /undefined|\[object Object\]|\bdemo\b/i,
        );
        assert.equal(await page.locator('a[href*="/demo"]').count(), 0);
        assert.doesNotMatch(await page.content(), /\b(?:Horizon|Veteran)\b/i);
        await page.evaluate(() =>
          Promise.all(
            Array.from(document.images, (image) => {
              image.loading = "eager";
              return image.decode();
            }),
          ),
        );
        for (const width of [320, 390, 768, 1024, 1440]) {
          await page.setViewportSize({ width, height: 880 });
          const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
          assert.ok(overflow <= 1, [route, lang, width, overflow].join(" "));
        }
        if (route === "home") {
          const models = page.locator("#vehicles details");
          assert.equal(await models.count(), 6);
          for (const row of await models.all()) {
            await row.locator("summary").click();
            const note = row.locator("p");
            assert.ok(await note.isVisible());
            assert.ok((await note.innerText()).trim());
          }
          const coverage = await page.locator("#vehicles").innerText();
          assert.match(coverage, /LeaperKim \(NOSFET\)/);
          assert.match(coverage, /Begode \(Gotway\)/);
          const vehicles = page.locator("[data-vehicle]");
          assert.equal(await vehicles.count(), 6);
          for (const button of await vehicles.all()) {
            await button.click();
            const name = await button.getAttribute("data-vehicle");
            assert.ok(
              (await page.locator("#ride-screen img").getAttribute("src")).includes("/" + name + ".jpg"),
            );
            await page.locator("#ride-screen img").evaluate((img) => img.decode());
            const ride = page.locator("#ride-screen img");
            assert.equal(await ride.getAttribute("alt"), (await button.innerText()).trim() + " · Ride");
            assert.ok((await ride.getAttribute("src")).startsWith("/assets/screens/"));
          }
          for (const width of [1360, 390]) {
            await page.setViewportSize({ width, height: 880 });
            for (const button of await page.locator("[data-feature]").all()) {
              if ((await button.getAttribute("aria-expanded")) !== "true") await button.click();
              const image = page.locator(
                width > 760 ? ".feature-preview img" : ".feature-body:not([hidden]) img",
              );
              assert.ok(await image.isVisible());
              assert.equal(
                await image.getAttribute("src"),
                await page.locator(".feature-body:not([hidden]) img").getAttribute("src"),
              );
              await image.evaluate((img) => img.decode());
            }
          }
          await page.locator(".menu-toggle").click();
          await page.locator('nav [data-page="roadmap"]').click();
          await page.locator(".roadmap-item").first().waitFor();
          await page.goBack();
          await page.locator(".hero").waitFor();
          await page.selectOption("#language", lang === "en" ? "es" : "en");
          assert.notEqual(await page.locator("html").getAttribute("lang"), lang);
        } else if (route === "roadmap") {
          assert.equal(await page.locator("#community details").count(), 7);
          await page.locator("#community summary").nth(3).click();
          assert.match(await page.locator("#community details[open]").last().innerText(), /XP/);
        } else if (route === "support") {
          await page.fill("#faq-search", "KingSong");
          const coverage = page.locator("[data-faq]").first();
          await coverage.locator("summary").click();
          assert.equal(await coverage.locator("li:visible").count(), 7);
          assert.match(await coverage.innerText(), /Ninebot One Z/);
          assert.match(await coverage.innerText(), /ENNOID/);
          await page.fill("#faq-search", "FreedConn");
          assert.ok((await page.locator("details:visible").count()) > 0);
          await page.fill("#faq-search", "xyz-unknown");
          assert.ok(await page.locator(".no-results").isVisible());
        } else if (route === "signup" || route === "remove-request") {
          const form = route === "signup" ? "signup" : "removal";
          await page.fill("#" + form + "-email", "ride@example.test");
          if (form === "signup") await page.selectOption("#signup-pev", "euc");
          await page.click("#" + form + "-submit");
          await page.locator(".signup-received").waitFor();
          const request = posts.at(-1);
          assert.equal(
            request.path,
            form === "signup" ? "/v1/alpha-signup/requests" : "/v1/alpha-signup-removals",
          );
          assert.equal(request.email, "ride@example.test");
          if (form === "signup") assert.equal(request.locale, lang);
        }
      }
    }
    await page.goto(origin + "/assets/screenshots/en/index.html");
    assert.equal(await page.locator(".gallery img").count(), 18);
    await page.evaluate(() =>
      Promise.all(
        Array.from(document.images, (image) => {
          image.loading = "eager";
          return image.decode();
        }),
      ),
    );
    for (const view of ["form", "received", "retry"]) {
      await page.goto(origin + "/testflight.html?view=" + view + "&lang=es");
      await page.locator("#signup-app h1").waitFor();
    }
    assert.equal(posts.length, 4);
    assert.deepEqual(errors, []);
    console.log(
      "Passed both languages, eight routes, five widths, six vehicles, feature panels, navigation, FAQ and four simulated form submissions.",
    );
  } finally {
    await browser.close();
  }
}
main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
