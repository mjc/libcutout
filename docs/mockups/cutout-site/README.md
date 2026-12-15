# CutOut website mockup

## Password-protected demo library

`cutout-server` serves [the demo library](https://cutout.lol/demo) on the website host. Anyone with the shared password can browse the interactive examples. Visitors do not need a rider account. **Copy link** shares the selected example without the password. **Open** runs it in its own tab.

Supply a randomly generated password in a private file outside the repository. Use one line of 12 to 256 UTF-8 bytes without leading or trailing spaces or control characters. For systemd, add a credential to the existing service alongside its other credentials, using the actual path on the host.

```ini
[Service]
LoadCredential=demo-password:/var/lib/cutout-rides/secrets/demo-password
Environment=CUTOUT_DEMO_GITHUB_MAIN=1
```

The server reads `$CREDENTIALS_DIRECTORY/demo-password` at startup. A missing or invalid credential leaves the library disabled and its routes return 404. Use HTTPS. Sessions expire after eight hours or when the visitor signs out. To rotate access, replace the file and restart the service. Restarting clears all sessions.

### Publish an update

Push the demo changes to [main](https://github.com/mjc/libcutout/tree/main/docs/mockups). The hosted library checks GitHub at startup and every three minutes when `CUTOUT_DEMO_GITHUB_MAIN=1`. Reload the library to see the latest available version. The bottom of the sidebar shows the short commit ID. The password protects the hosted viewer. Files published in the GitHub repository are public.

For a new example, add its label and relative HTML path to a collection in [catalog.js](../catalog.js). Add any supporting files under `assets`. Paths start at `docs/mockups/` and can include a query or fragment on the HTML link. Keep the catalog as a JSON object assigned to `const demoCatalog` so the local library can read it directly from disk. Open [the local library](../index.html) to check the interaction before pushing.

The server fetches the viewer, catalog and listed files from one commit. It keeps the current version in memory if a file is missing, the catalog is invalid or GitHub is unavailable. The preceding revision remains available to open tabs. After a restart the server uses the bundled demos until the first successful refresh. The authenticated response header `X-Cutout-Demo-Revision` contains the full commit ID or `bundled`. Check service logs for refresh failures.

Changes to the sign-in page, password handling or server code still require a deployment. The signup demo uses sample data and sends no requests to the signup API.

## Public website preview

Run the preview from the repository root.

```sh
devenv shell -- python3 -m http.server 4186 --bind 127.0.0.1 --directory docs/mockups/cutout-site
```

Open <http://127.0.0.1:4186/?page=home&lang=en>. Routes are `home`, `guide`, `support`, `about`, `signup`, `privacy`, and `remove-request`; languages are `en` and `es`.

Edit copy in `locales/en.json` and `locales/es.json`, layout in `site.js`, and styling in `site.css`. Keep locale keys and array shapes aligned. The preview uses local assets and no package installation. The icon comes from the checked-in iOS app asset catalog.

This interactive site is served by cutout-server and uses the Horizon visual system. The homepage and guide describe Ride, Map, Tune, and More, with six PEV types, Demo mode, battery pack cell maps, charging spots, offline edits, and saved ride history. Five local phone mockups in `assets/screenshots/en/` use synthetic or illustrative data. Their source is in `assets/screenshots/en/mockup-source/`; regenerate them with `node mockup-source/render.cjs` after setting `CUTOUT_BROWSER_EXECUTABLE` to Chrome or Chromium and, when needed, `PLAYWRIGHT_MODULE` to the installed Playwright module. When deploying changes, update the stylesheet and module version in `index.html`; locale and screenshot requests inherit the module version so cached assets stay aligned.

The production signup page is available at `/?page=signup&lang=en` (or `lang=es`) and is linked from the homepage alpha calls to action. `?page=privacy` shows the signup privacy notice and links to a generic, operator-reviewed removal request at `?page=remove-request`. The signup form calls `/v1/alpha-signup/requests`; the removal form calls `/v1/alpha-signup-removals`. Both are same-origin endpoints. The public page contains no Lific destination or credential.

For local browser review without sending a real challenge or signup, run the isolated fixture:

```sh
devenv shell -- python3 docs/mockups/cutout-site/alpha-signup-preview.py
```

Open <http://127.0.0.1:4187/?page=signup&lang=en>. It injects a clearly labeled local Turnstile mock using Cloudflare’s published test sitekey and returns a mocked API response for signup and removal requests. The “Local response” selector at the bottom-right switches among `202`, `422`, `429`, and `503` without restarting the server; the environment variable `ALPHA_SIGNUP_PREVIEW_STATUS` still sets its initial value. This script is not routed by cutout-server, does not call Cloudflare Siteverify, and neither saves nor logs submitted fields.

PEV compatibility depends on the vehicle model and firmware. The public FAQ describes confirmed devices, candidate hardware, and how riders can contribute data captures.

## Alpha signup mockups

Open `testflight.html?view=form&lang=en` on the local preview server. Other states: `received`, `retry`, and `lific`; both `en` and `es` are available. Submit reserved example.com addresses to exercise the form. This prototype sends no submissions, stores no browser data and sends no email. Its files are not routed by cutout-server.

This standalone prototype sends no submissions, stores no browser data, and sends no email.
