// OBS WebSocket v5 (built into OBS 28+). Credentials live server-side only.
import { OBSWebSocket } from 'obs-websocket-js';
import { backoff } from './util.js';

export class Obs {
  constructor({ hub, store }) {
    Object.assign(this, { hub, store });
    this.obs = new OBSWebSocket();
    this.state = { connected: false, streaming: false, recording: false, scene: null, scenes: [], outputs: [], stats: null, bitrateKbps: 0, error: null };
    this.attempt = 0;
    this.obs.on('ConnectionClosed', e => this.#closed(e));
    this.obs.on('CurrentProgramSceneChanged', e => this.#set({ scene: e.sceneName }));
    this.obs.on('SceneListChanged', e => this.#set({ scenes: e.scenes.map(s => s.sceneName).reverse() }));
    this.obs.on('StreamStateChanged', e => this.#set({ streaming: e.outputActive }));
    this.obs.on('RecordStateChanged', e => this.#set({ recording: e.outputActive }));
  }

  #set(p) { Object.assign(this.state, p); this.hub.broadcast('obs', this.state); }
  #log(l, m) { this.hub.log(l, 'obs', m); }

  async connect() {
    clearTimeout(this.retry);
    this.wanted = true;
    const { url } = this.store.settings.obs;
    try {
      await this.obs.connect(url, this.store.getSecret('obsPassword') || undefined);
      this.attempt = 0;
      const [st, rec, scene, list] = await Promise.all([
        this.obs.call('GetStreamStatus'), this.obs.call('GetRecordStatus'), this.obs.call('GetCurrentProgramScene'), this.obs.call('GetSceneList')
      ]);
      this.#set({ connected: true, error: null, streaming: st.outputActive, recording: rec.outputActive, scene: scene.currentProgramSceneName ?? scene.sceneName, scenes: list.scenes.map(s => s.sceneName).reverse() });
      this.#log('info', `Connected to ${url}`);
      clearInterval(this.statTimer);
      this.statTimer = setInterval(() => this.#pollStats(), 2000);
    } catch (e) {
      this.#set({ connected: false, error: e.message || 'Connection failed' });
      this.#log('warn', `Connect failed: ${e.message}`);
      if (/auth/i.test(e.message)) this.wanted = false; // wrong password: don't hammer
      else this.#scheduleRetry();
    }
  }

  async disconnect() { this.wanted = false; clearTimeout(this.retry); clearInterval(this.statTimer); await this.obs.disconnect().catch(() => {}); this.#set({ connected: false }); }

  #closed() {
    clearInterval(this.statTimer);
    if (this.state.connected) this.#log('warn', 'Connection closed');
    this.#set({ connected: false });
    this.#scheduleRetry();
  }
  #scheduleRetry() { if (this.wanted) { clearTimeout(this.retry); this.retry = setTimeout(() => this.connect(), backoff(this.attempt++, 30000)); } }

  async #pollStats() {
    try {
      const [st, stats, outs] = await Promise.all([this.obs.call('GetStreamStatus'), this.obs.call('GetStats'), this.obs.call('GetOutputList').catch(() => ({ outputs: [] }))]);
      const now = Date.now();
      let kbps = 0;
      if (this.prev && st.outputActive && st.outputBytes >= this.prev.bytes) kbps = Math.round(((st.outputBytes - this.prev.bytes) * 8) / (now - this.prev.t));
      this.prev = { bytes: st.outputBytes, t: now };
      this.#set({
        streaming: st.outputActive, bitrateKbps: kbps,
        stats: { droppedFrames: st.outputSkippedFrames, totalFrames: st.outputTotalFrames, durationMs: st.outputDuration, reconnecting: st.outputReconnecting, fps: Math.round(stats.activeFps), cpu: Math.round(stats.cpuUsage * 10) / 10, renderSkipped: stats.renderSkippedFrames, renderTotal: stats.renderTotalFrames },
        // Includes outputs created by plugins such as Multiple RTMP Outputs, when OBS exposes them.
        outputs: (outs.outputs || []).map(o => ({ name: o.outputName, kind: o.outputKind, active: o.outputActive }))
      });
    } catch { /* closed handler deals with it */ }
  }

  /** Create (or refresh) one Duostra overlay as an OBS browser source. Full-screen overlays get their own scene. */
  async addOverlay({ name, w, h, x = 0, y = 0, scene }, url) {
    if (!this.state.connected) throw new Error('OBS not connected');
    const inputName = `Duostra ${name}`;
    const { sceneItems, inputs, sceneName } = await this.#overlayTarget(scene ? inputName + ' scene' : null);
    const inputSettings = { url, width: w, height: h, reroute_audio: true };
    if (inputs.some(i => i.inputName === inputName)) {
      await this.obs.call('SetInputSettings', { inputName, inputSettings });
      if (sceneItems.some(i => i.sourceName === inputName)) return { scene: sceneName, updated: true }; // keep the user's placement
      const { sceneItemId } = await this.obs.call('CreateSceneItem', { sceneName, sourceName: inputName });
      await this.#place(sceneName, sceneItemId, w, h, x, y);
      return { scene: sceneName, updated: false };
    }
    const { sceneItemId } = await this.obs.call('CreateInput', { sceneName, inputName, inputKind: 'browser_source', inputSettings });
    await this.#place(sceneName, sceneItemId, w, h, x, y);
    return { scene: sceneName, updated: false };
  }
  async #overlayTarget(ownScene) {
    const sceneName = ownScene || (await this.obs.call('GetCurrentProgramScene')).currentProgramSceneName;
    const { scenes } = await this.obs.call('GetSceneList');
    if (ownScene && !scenes.some(s => s.sceneName === ownScene)) await this.obs.call('CreateScene', { sceneName });
    const [{ sceneItems }, { inputs }] = await Promise.all([this.obs.call('GetSceneItemList', { sceneName }), this.obs.call('GetInputList')]);
    return { sceneItems, inputs, sceneName };
  }
  // x/y are 0..1 of the free canvas space. Sizes are for 1080p, so scale with the canvas.
  async #place(sceneName, sceneItemId, w, h, x, y) {
    const { baseWidth, baseHeight } = await this.obs.call('GetVideoSettings');
    const k = Math.min(baseWidth / 1920, baseHeight / 1080);
    await this.obs.call('SetSceneItemTransform', { sceneName, sceneItemId, sceneItemTransform: { scaleX: k, scaleY: k, positionX: (baseWidth - w * k) * x, positionY: (baseHeight - h * k) * y } });
  }

  async call(action, arg) {
    if (!this.state.connected) throw new Error('OBS not connected');
    switch (action) {
      case 'scene': if (!this.state.scenes.includes(arg)) throw new Error('Unknown scene'); return this.obs.call('SetCurrentProgramScene', { sceneName: arg });
      case 'startRecord': return this.obs.call('StartRecord');
      case 'stopRecord': return this.obs.call('StopRecord');
      case 'startStream': return this.obs.call('StartStream');
      case 'stopStream': return this.obs.call('StopStream');
      default: throw new Error('Unknown OBS action');
    }
  }
}
