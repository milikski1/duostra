// Desktop shell: runs the shared backend in-process, encrypts secrets with Windows DPAPI (safeStorage),
// tray, always-on-top, launch-on-startup, remembered window bounds, global show/hide hotkey.
import { app, BrowserWindow, Tray, Menu, safeStorage, shell, globalShortcut, nativeImage, session } from 'electron';
import path from 'node:path';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import { startServer } from '../server/index.js';

const DIR = path.dirname(fileURLToPath(import.meta.url));
if (!app.requestSingleInstanceLock()) app.quit();

// Renamed from StreamFusion: keep using the old data folder if it exists, so connected accounts survive.
const legacy = path.join(app.getPath('appData'), 'StreamFusion');
// (Electron creates the new folder itself, so test for our secrets file, not the folder.)
if (fs.existsSync(path.join(legacy, 'secrets.bin')) && !fs.existsSync(path.join(app.getPath('userData'), 'secrets.bin'))) app.setPath('userData', legacy);
const dataDir = app.getPath('userData');
const prefsFile = path.join(dataDir, 'window.json');
const prefs = Object.assign({ width: 1440, height: 900, alwaysOnTop: false, minimizeToTray: true }, readJson(prefsFile));
const savePrefs = () => fs.writeFileSync(prefsFile, JSON.stringify(prefs));
let win, tray, server, popout = null, clickThrough = false, quitting = false;

app.on('second-instance', () => show());

app.whenReady().then(async () => {
  const secretBox = safeStorage.isEncryptionAvailable() ? { encrypt: s => safeStorage.encryptString(s), decrypt: b => safeStorage.decryptString(b) } : null;
  try { server = await startServer({ dataDir, secretBox }); }
  catch (e) {
    const { dialog } = await import('electron');
    dialog.showErrorBox('Duostra', e.code === 'EADDRINUSE' ? 'Port 4848 is already in use. Is Duostra already running (e.g. via npm start)?' : String(e.stack || e));
    return app.quit();
  }
  // The desktop window is a trusted client: give it a session cookie directly (no pairing needed).
  await session.defaultSession.cookies.set({ url: server.url, name: 'sf_session', value: server.auth.createSession('desktop'), httpOnly: true, sameSite: 'strict', expirationDate: Date.now() / 1000 + 31536000 });

  const icon = nativeImage.createFromPath(path.join(DIR, 'icon.png'));
  win = new BrowserWindow({
    x: prefs.x, y: prefs.y, width: prefs.width, height: prefs.height, minWidth: 380, minHeight: 420,
    backgroundColor: '#0b0b0f', title: 'Duostra', icon, alwaysOnTop: prefs.alwaysOnTop, autoHideMenuBar: true, show: false,
    webPreferences: { contextIsolation: true, sandbox: true, nodeIntegration: false, backgroundThrottling: false }
  });
  if (prefs.maximized) win.maximize();
  win.loadURL(server.url);
  win.once('ready-to-show', () => win.show());

  // OAuth sign-in opens in a child window sharing the session; external links open in the default browser.
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (url === server.url + '/#/popout') {
      if (popout && !popout.isDestroyed()) { popout.show(); return { action: 'deny' }; }
      const b = prefs.popout || { width: 380, height: 600 };
      return { action: 'allow', overrideBrowserWindowOptions: { ...b, minWidth: 260, minHeight: 300, frame: false, transparent: true, backgroundColor: '#00000000', hasShadow: false, alwaysOnTop: true, skipTaskbar: true, resizable: true, title: 'Duostra Chat', webPreferences: { sandbox: true, backgroundThrottling: false } } };
    }
    if (url.startsWith(server.url + '/auth/')) return { action: 'allow', overrideBrowserWindowOptions: { width: 520, height: 760, parent: win, autoHideMenuBar: true, backgroundColor: '#0b0b0f', webPreferences: { sandbox: true } } };
    if (/^https:\/\//.test(url)) shell.openExternal(url);
    return { action: 'deny' };
  });
  win.webContents.on('did-create-window', (child, { url }) => {
    if (!url.endsWith('#/popout')) return;
    popout = child;
    child.setAlwaysOnTop(true, 'screen-saver'); // stays above borderless/windowed games
    child.setVisibleOnAllWorkspaces(true);
    // Games often grab top-most when they gain focus; re-assert it without stealing focus from the game.
    const pin = setInterval(() => { if (!child.isDestroyed() && child.isVisible()) { child.setAlwaysOnTop(true, 'screen-saver'); child.moveTop(); } }, 1500);
    child.on('closed', () => clearInterval(pin));
    const keep = () => { prefs.popout = child.getBounds(); savePrefs(); };
    child.on('moved', keep); child.on('resized', keep);
    child.on('closed', () => { popout = null; clickThrough = false; });
  });
  win.webContents.on('will-navigate', (e, url) => { if (!url.startsWith(server.url)) { e.preventDefault(); if (/^https:\/\//.test(url)) shell.openExternal(url); } });
  win.webContents.session.on('will-download', (_e, item) => item.setSaveDialogOptions({ defaultPath: item.getFilename() }));

  const remember = () => { if (!win.isMaximized() && !win.isMinimized()) Object.assign(prefs, win.getBounds()); prefs.maximized = win.isMaximized(); savePrefs(); };
  win.on('resize', remember); win.on('move', remember);
  win.on('close', e => { if (!quitting && prefs.minimizeToTray) { e.preventDefault(); win.hide(); } });

  tray = new Tray(icon.isEmpty() ? nativeImage.createEmpty() : icon.resize({ width: 16, height: 16 }));
  tray.setToolTip('Duostra');
  tray.on('click', () => show());
  buildTray();

  globalShortcut.register('CommandOrControl+Shift+F', () => win.isVisible() && win.isFocused() ? win.hide() : show());
  globalShortcut.register('CommandOrControl+Shift+C', togglePopout);
  // Click-through: mouse passes to the game underneath; press again to interact (mod buttons, composer).
  globalShortcut.register('CommandOrControl+Shift+X', () => {
    if (!popout) return;
    clickThrough = !clickThrough;
    popout.setIgnoreMouseEvents(clickThrough, { forward: true });
    popout.setFocusable(!clickThrough); // never steal focus (which can minimize a fullscreen game) while in click-through
    popout.setOpacity(clickThrough ? 0.85 : 1);
  });
});

function togglePopout() {
  if (popout) return popout.isVisible() ? popout.hide() : (popout.showInactive(), popout.setAlwaysOnTop(true, 'screen-saver'));
  win.webContents.executeJavaScript(`window.open('/#/popout','sf-popout')`);
}

function show() { if (!win) return; if (win.isMinimized()) win.restore(); win.show(); win.focus(); }

function buildTray() {
  const login = app.getLoginItemSettings().openAtLogin;
  tray.setContextMenu(Menu.buildFromTemplate([
    { label: 'Show Duostra', click: show },
    { label: 'Pop-out chat (Ctrl+Shift+C)', click: togglePopout },
    { label: 'Pop-out click-through: Ctrl+Shift+X', enabled: false },
    { label: 'Open OBS overlay URL in browser', click: () => shell.openExternal(`${server.url}/overlay.html?key=${server.auth.overlayKey}`) },
    { type: 'separator' },
    { label: 'Always on top', type: 'checkbox', checked: prefs.alwaysOnTop, click: i => { prefs.alwaysOnTop = i.checked; win.setAlwaysOnTop(i.checked); savePrefs(); } },
    { label: 'Minimize to tray on close', type: 'checkbox', checked: prefs.minimizeToTray, click: i => { prefs.minimizeToTray = i.checked; savePrefs(); } },
    { label: 'Launch on Windows startup', type: 'checkbox', checked: login, click: i => { app.setLoginItemSettings({ openAtLogin: i.checked }); buildTray(); } },
    { type: 'separator' },
    { label: 'Quit Duostra', click: () => { quitting = true; app.quit(); } }
  ]));
}

app.on('before-quit', async () => { quitting = true; globalShortcut.unregisterAll(); await server?.close().catch(() => {}); });
app.on('window-all-closed', () => { if (quitting) app.quit(); });

function readJson(f) { try { return JSON.parse(fs.readFileSync(f, 'utf8')); } catch { return {}; } }
