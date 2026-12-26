# Duostra

Unified **Twitch + YouTube** live dashboard for Windows: combined chat, sending to both platforms, viewer counts, alerts, moderation, OBS control, OBS dock, OBS overlay and an always-on-top **pop-out chat** for in-game use.

## Quick start (Windows)

1. Install **Rust** from https://rustup.rs (it also asks for the Visual Studio C++ Build Tools). The right toolchain and WebAssembly target install themselves on the first build.
2. In this folder:
   ```powershell
   cargo xtask web
   cargo run -p duostra-desktop
   ```
   The desktop app opens. (No desktop app? `cargo run -p duostra-server` runs the backend alone and prints a one-time pairing link to open in a browser.)
3. On the welcome screen, open **Developer app credentials** and follow the on-screen steps (also below), then click **Connect Twitch** / **Connect YouTube**.

### Build an installer
Needs NSIS 3 (`winget install NSIS.NSIS`).
```powershell
cargo xtask dist
```
Writes `release\Duostra-Setup.exe` and `release\latest.yml`. Upload both to every GitHub release: installed copies read `latest.yml` to update themselves. The version comes from `Cargo.toml`.
## One-time developer credentials

Twitch and Google both require you to register your own app (free). Paste the values in **Settings → Accounts** (encrypted with Windows DPAPI) or put them in `.env` (see `.env.example`).

**Twitch**
1. Go to https://dev.twitch.tv/console/apps/create
2. OAuth Redirect URL: `http://localhost:4848/auth/twitch/callback`
3. Category: Application Integration. Client type: **Confidential**.
4. Copy the **Client ID**, click **New Secret**, copy the secret.

**YouTube (Google Cloud)**
1. Create a project at https://console.cloud.google.com, then enable **YouTube Data API v3**.
2. OAuth consent screen: External. Add your Google account as a **Test user**. Add the scope `.../auth/youtube.force-ssl`.
3. Credentials → Create OAuth client ID → **Web application**. Authorized redirect URI: `http://localhost:4848/auth/youtube/callback`.
4. Copy the Client ID and Client secret.

## Using it

| Where | How |
|---|---|
| **Dashboard** | Twitch, YouTube and combined stat cards, unified chat, composer, activity, recent alerts |
| **Chat filters** | ALL CHAT / TWITCH / YOUTUBE tabs (Ctrl+1/2/3), search, pause / jump to newest |
| **Sending** | Pick Twitch, Both or YouTube, then press Enter (Shift+Enter adds a new line; lines are joined because neither platform supports newlines). Each platform gets a ✓ or an error, with Retry for the ones that failed. Press `/` to focus the composer |
| **Moderation** | Click a username: user info, delete, timeout 1m/10m/1h, ban (asks for confirmation), show on overlay |
| **Pop-out chat** | Click **Pop-out chat** at the top right, or press **Ctrl+Shift+C**. Transparent window with rounded corners that stays on top of your game. Hover a message to **Mute** (10 min), **Kick** or **Ban**. Hover the header for the opacity slider, composer toggle, resize and close. Drag the header to move it. **Ctrl+Shift+X** turns click-through on and off: with it on, your mouse goes to the game underneath |
| **Alerts** | Alert feed, labelled test alerts, per-type toggles, sound, volume, duration, colours, desktop notifications |
| **OBS Controls** | In OBS, open Tools → WebSocket Server Settings and enable it. Then enter the password in Duostra and connect. You get scenes, record and stream controls (stopping the stream asks for confirmation), bitrate and dropped frames |
| **OBS dock** | In Duostra, go to OBS Controls → **Generate dock URL**. In OBS, open Docks → Custom Browser Docks and paste it within 10 minutes |
| **OBS overlay** | Copy the overlay URL. In OBS, go to Sources → + → Browser and paste it (e.g. 800×600). Customise it in Settings → OBS |
| **History** | Off by default. Turn it on in Analytics or in Settings → Privacy. It is stored locally in SQLite. You can search it, export it to CSV, set retention and delete it |
| **Desktop app** | Closing the window minimises it to the tray. Tray menu: always on top, launch on startup, pop-out. **Ctrl+Shift+F** shows or hides the main window |

## Platform limitations (no fake data)

- **No kick on any platform.** "Kick" is a short timeout (1 s on Twitch, 10 s on YouTube). It removes the user's messages and they can chat again right away.
- **The pop-out only floats over borderless or windowed games.** Exclusive-fullscreen games draw over every window, so set your game to *Borderless*.
- **YouTube:**
  - Chat is polled. The interval follows Google's `pollingIntervalMillis`, with a minimum of 8 s by default.
  - The default quota is 10,000 units a day, which covers about 4 hours of polling. Each message you send costs about 50 units.
  - Custom channel emojis come through as `:name:` text because the API gives no images.
  - There is no "first-time chatter" flag.
  - Unbans must be done in YouTube Studio.
  - The viewer count is hidden if the stream hides it.
- **Twitch:**
  - EventSub gives no first-time-chatter flag.
  - Twitch has no follower list for other channels.
- **Combined viewers** is the sum of the counts each platform reports. It does not count unique viewers.
- **Multiple RTMP Outputs plugin:** it has no API. Duostra shows whatever outputs OBS's `GetOutputList` exposes and never changes your output configuration.

## Security
- The server listens on `127.0.0.1` only. It checks the Host header (blocks DNS rebinding) and the Origin header (blocks CSRF).
- Every UI client needs an HttpOnly, SameSite=Strict session cookie. The desktop app gets one automatically. Browsers and OBS docks get one through a one-time pairing code.
- The overlay uses a separate read-only key and receives only public chat and alert fields.
- Tokens, client secrets and the OBS password stay in the backend and are encrypted in the desktop app. They are never sent to the UI and never logged.
- OAuth sign-in uses the `state` parameter. YouTube sign-in also uses PKCE. Only the minimum scopes are requested. Tokens refresh automatically, and Twitch tokens are re-validated every hour.

## Tests
```powershell
cargo test -p duostra-server -p duostra-desktop
```
Covered: message ordering, rate limiting, token refresh (single-flight), refresh failure, sending (length, drops, 429), EventSub parsing, YouTube Super Chat, deletion and quota handling, pairing, Host/Origin guards, ban and stop-stream confirmations, overlay data isolation, history and CSV.

**Testing with real accounts:**
1. Connect both accounts.
2. Go live (YouTube needs an *active* broadcast).
3. Chat from a second account and check that messages show up in the feed and in the pop-out.
4. Send with **Both** and check both chats.
5. Follow from an alt account to trigger an alert.
6. Time out the alt account.

## Project layout
```
crates/server/   lib.rs (HTTP + WS + security), hub.rs (shared state), platforms/twitch.rs, platforms/youtube.rs,
                 obs.rs, history.rs (SQLite), store.rs (settings + encrypted secrets), secretbox.rs (DPAPI), localauth.rs, main.rs (CLI)
crates/web/      the UI, Rust compiled to WebAssembly with Leptos: app.rs (shell, dock, pop-out, alerts), chat.rs, pages.rs, overlay.rs, api.rs, ui.rs, sound.rs
crates/desktop/  main.rs (window, tray, pop-out, hotkeys), updater.rs
crates/xtask/    the build steps
installer/       the setup wizard
```
To add a new platform (Kick, TikTok, …), create a module in `crates/server/src/platforms/` with the same methods as `twitch.rs` and call `hub.add_message` and `hub.add_event`.

`crates/web/static/assets/main.css` is generated. Only when you use new Tailwind classes, regenerate it (needs Node.js):
```powershell
npm install --no-save tailwindcss@4 @tailwindcss/cli@4
npx @tailwindcss/cli -i crates/web/app.css -o crates/web/static/assets/main.css --minify
```