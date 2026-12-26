//! OBS WebSocket v5 (built into OBS 28+). Credentials live server-side only.
use crate::{
    hub::Hub,
    util::{assign, backoff, now, text},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot},
    task::AbortHandle,
};
use tokio_tungstenite::tungstenite::Message;

type Reply = oneshot::Sender<Result<Value, String>>;
type Pending = Arc<Mutex<HashMap<String, Reply>>>;

struct Link {
    tx: mpsc::UnboundedSender<Message>,
    pending: Pending,
}

pub struct Obs {
    hub: Arc<Hub>,
    state: Mutex<Value>,
    link: Mutex<Option<Link>>,
    task: Mutex<Option<AbortHandle>>,
}

impl Obs {
    pub fn new(hub: Arc<Hub>) -> Arc<Obs> {
        let state = json!({ "connected": false, "streaming": false, "recording": false, "scene": null, "scenes": [], "outputs": [], "stats": null, "bitrateKbps": 0, "error": null });
        Arc::new(Obs { hub, state: Mutex::new(state), link: Default::default(), task: Default::default() })
    }
    pub fn state(&self) -> Value {
        self.state.lock().unwrap().clone()
    }
    fn set(&self, patch: Value) {
        let mut s = self.state.lock().unwrap();
        assign(&mut s, patch);
        self.hub.broadcast("obs", &s);
    }
    fn log(&self, level: &str, m: impl AsRef<str>) {
        self.hub.log(level, "obs", m);
    }
    fn connected(&self) -> bool {
        self.state.lock().unwrap()["connected"] == true
    }

    /// Connects and keeps reconnecting in the background. Returns after the first attempt.
    pub async fn connect(self: &Arc<Self>) {
        self.stop();
        let (first, done) = oneshot::channel();
        let me = self.clone();
        let task = tokio::spawn(async move { me.run(first).await });
        *self.task.lock().unwrap() = Some(task.abort_handle());
        let _ = done.await;
    }
    fn stop(&self) {
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
        *self.link.lock().unwrap() = None;
    }
    pub fn disconnect(&self) {
        self.stop();
        self.set(json!({ "connected": false }));
    }

    async fn run(self: Arc<Self>, first: oneshot::Sender<()>) {
        let (mut first, mut attempt) = (Some(first), 0);
        loop {
            let url = text(&self.hub.store.setting("/obs/url")).to_string();
            let end = self.session(&url, &mut first, &mut attempt).await;
            *self.link.lock().unwrap() = None;
            match end {
                Ok(()) => {
                    self.log("warn", "Connection closed");
                    self.set(json!({ "connected": false }));
                }
                Err(e) => {
                    self.log("warn", format!("Connect failed: {e}"));
                    let auth = e.to_lowercase().contains("auth");
                    self.set(json!({ "connected": false, "error": e }));
                    if auth {
                        return; // wrong password: don't hammer
                    }
                }
            }
            first.take().map(|f| f.send(()));
            tokio::time::sleep(Duration::from_millis(backoff(attempt, 30_000))).await;
            attempt += 1;
        }
    }

    /// Err = never got connected; Ok = was connected and the socket closed.
    async fn session(self: &Arc<Self>, url: &str, first: &mut Option<oneshot::Sender<()>>, attempt: &mut u32) -> Result<(), String> {
        let (ws, _) = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(url)).await.map_err(|_| "Connection timed out".to_string())?.map_err(|e| e.to_string())?;
        let (mut sink, mut stream) = ws.split();
        let mut handshake = async || -> Result<Value, String> {
            loop {
                match stream.next().await {
                    Some(Ok(Message::Text(t))) => return serde_json::from_str(&t).map_err(|e| e.to_string()),
                    Some(Ok(Message::Close(Some(c)))) => return Err(if c.reason.is_empty() { format!("Closed by OBS ({})", c.code) } else { c.reason.to_string() }),
                    Some(Ok(Message::Close(None))) | None => return Err("Connection closed".into()),
                    Some(Err(e)) => return Err(e.to_string()),
                    _ => {}
                }
            }
        };
        let hello = handshake().await?;
        let mut identify = json!({ "rpcVersion": 1 });
        let auth = &hello["d"]["authentication"];
        if auth.is_object() {
            let hash = |a: &str, b: &str| STANDARD.encode(Sha256::digest(format!("{a}{b}")));
            let secret = hash(text(&self.hub.store.secret("obsPassword")), text(&auth["salt"]));
            identify["authentication"] = hash(&secret, text(&auth["challenge"])).into();
        }
        sink.send(Message::text(json!({ "op": 1, "d": identify }).to_string())).await.map_err(|e| e.to_string())?;
        if handshake().await?["op"] != 2 {
            return Err("Unexpected reply from OBS".into());
        }

        let (tx, mut rx) = mpsc::unbounded_channel();
        let pending = Pending::default();
        *self.link.lock().unwrap() = Some(Link { tx, pending: pending.clone() });
        let mut jobs = tokio::task::JoinSet::new(); // aborted when the session ends
        jobs.spawn(async move {
            while let Some(m) = rx.recv().await {
                if sink.send(m).await.is_err() {
                    break;
                }
            }
        });
        let (ready_tx, mut ready) = oneshot::channel();
        let me = self.clone();
        jobs.spawn(async move {
            let _ = ready_tx.send(me.load().await);
            let mut prev = None;
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let _ = me.poll_stats(&mut prev).await; // a closed socket ends the session, nothing to do here
            }
        });
        let mut up = false;
        loop {
            tokio::select! {
                r = &mut ready, if !up => {
                    r.map_err(|e| e.to_string())??;
                    up = true;
                    *attempt = 0;
                    self.log("info", format!("Connected to {url}"));
                    first.take().map(|f| f.send(()));
                }
                m = stream.next() => match m {
                    Some(Ok(Message::Text(t))) => self.on_message(&serde_json::from_str(&t).unwrap_or_default(), &pending),
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return if up { Ok(()) } else { Err("Connection closed".into()) },
                    _ => {}
                }
            }
        }
    }

    fn on_message(&self, m: &Value, pending: &Pending) {
        let d = &m["d"];
        if m["op"] == 7 {
            if let Some(tx) = pending.lock().unwrap().remove(text(&d["requestId"])) {
                let s = &d["requestStatus"];
                let _ = tx.send(if s["result"] == true { Ok(d["responseData"].clone()) } else { Err(s["comment"].as_str().map_or_else(|| format!("OBS error {}", s["code"]), str::to_string)) });
            }
        } else if m["op"] == 5 {
            let e = &d["eventData"];
            match text(&d["eventType"]) {
                "CurrentProgramSceneChanged" => self.set(json!({ "scene": e["sceneName"] })),
                "SceneListChanged" => self.set(json!({ "scenes": scene_names(e) })),
                "StreamStateChanged" => self.set(json!({ "streaming": e["outputActive"] })),
                "RecordStateChanged" => self.set(json!({ "recording": e["outputActive"] })),
                _ => {}
            }
        }
    }

    async fn request(&self, kind: &str, data: Value) -> Result<Value, String> {
        let id = crate::util::rand(12);
        let (tx, rx) = oneshot::channel();
        {
            let link = self.link.lock().unwrap();
            let l = link.as_ref().ok_or("OBS not connected")?;
            l.pending.lock().unwrap().insert(id.clone(), tx);
            let msg = json!({ "op": 6, "d": { "requestType": kind, "requestId": id, "requestData": data } });
            l.tx.send(Message::text(msg.to_string())).map_err(|_| "OBS not connected")?;
        }
        match tokio::time::timeout(Duration::from_secs(10), rx).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err("OBS not connected".into()),
            Err(_) => Err("OBS did not answer".into()),
        }
    }
    async fn get(&self, kind: &str) -> Result<Value, String> {
        self.request(kind, json!({})).await
    }

    async fn load(&self) -> Result<(), String> {
        let (st, rec, scene, list) = tokio::try_join!(self.get("GetStreamStatus"), self.get("GetRecordStatus"), self.get("GetCurrentProgramScene"), self.get("GetSceneList"))?;
        let current = if scene["currentProgramSceneName"].is_null() { &scene["sceneName"] } else { &scene["currentProgramSceneName"] };
        self.set(json!({ "connected": true, "error": null, "streaming": st["outputActive"], "recording": rec["outputActive"], "scene": current, "scenes": scene_names(&list) }));
        Ok(())
    }

    async fn poll_stats(&self, prev: &mut Option<(u64, i64)>) -> Result<(), String> {
        let (st, stats, outs) = tokio::join!(self.get("GetStreamStatus"), self.get("GetStats"), self.get("GetOutputList"));
        let (st, stats, outs) = (st?, stats?, outs.unwrap_or_default());
        let (bytes, t) = (st["outputBytes"].as_u64().unwrap_or(0), now());
        let kbps = match *prev {
            Some((b, pt)) if st["outputActive"] == true && bytes >= b && t > pt => (bytes - b) as f64 * 8.0 / (t - pt) as f64,
            _ => 0.0,
        };
        *prev = Some((bytes, t));
        let f = |v: &Value| v.as_f64().unwrap_or(0.0);
        self.set(json!({
            "streaming": st["outputActive"], "bitrateKbps": kbps.round() as u64,
            "stats": { "droppedFrames": st["outputSkippedFrames"], "totalFrames": st["outputTotalFrames"], "durationMs": st["outputDuration"], "reconnecting": st["outputReconnecting"], "fps": f(&stats["activeFps"]).round() as u64, "cpu": (f(&stats["cpuUsage"]) * 10.0).round() / 10.0, "renderSkipped": stats["renderSkippedFrames"], "renderTotal": stats["renderTotalFrames"] },
            // Includes outputs created by plugins such as Multiple RTMP Outputs, when OBS exposes them.
            "outputs": outs["outputs"].as_array().into_iter().flatten().map(|o| json!({ "name": o["outputName"], "kind": o["outputKind"], "active": o["outputActive"] })).collect::<Vec<_>>()
        }));
        Ok(())
    }

    /// Create (or refresh) one Duostra overlay as an OBS browser source. Full-screen overlays get their own scene.
    pub async fn add_overlay(&self, o: &Value, url: &str) -> Result<Value, String> {
        if !self.connected() {
            return Err("OBS not connected".into());
        }
        let input = format!("Duostra {}", text(&o["name"]));
        let own_scene = o["scene"] == true;
        let scene = if own_scene { format!("{input} scene") } else { text(&self.get("GetCurrentProgramScene").await?["currentProgramSceneName"]).to_string() };
        let has = |list: &Value, key: &str, name: &str| list.as_array().is_some_and(|l| l.iter().any(|x| x[key] == name));
        if own_scene && !has(&self.get("GetSceneList").await?["scenes"], "sceneName", &scene) {
            self.request("CreateScene", json!({ "sceneName": scene })).await?;
        }
        let items = self.request("GetSceneItemList", json!({ "sceneName": scene })).await?;
        let inputs = self.get("GetInputList").await?;
        let settings = json!({ "url": url, "width": o["w"], "height": o["h"], "reroute_audio": true });
        let item = if has(&inputs["inputs"], "inputName", &input) {
            self.request("SetInputSettings", json!({ "inputName": input, "inputSettings": settings })).await?;
            if has(&items["sceneItems"], "sourceName", &input) {
                return Ok(json!({ "scene": scene, "updated": true })); // keep the user's placement
            }
            self.request("CreateSceneItem", json!({ "sceneName": scene, "sourceName": input })).await?
        } else {
            self.request("CreateInput", json!({ "sceneName": scene, "inputName": input, "inputKind": "browser_source", "inputSettings": settings })).await?
        };
        self.place(&scene, &item["sceneItemId"], o).await?;
        Ok(json!({ "scene": scene, "updated": false }))
    }

    // x/y are 0..1 of the free canvas space. Sizes are for 1080p, so scale with the canvas.
    async fn place(&self, scene: &str, item: &Value, o: &Value) -> Result<(), String> {
        let v = self.get("GetVideoSettings").await?;
        let f = |v: &Value| v.as_f64().unwrap_or(0.0);
        let (bw, bh) = (f(&v["baseWidth"]), f(&v["baseHeight"]));
        let k = (bw / 1920.0).min(bh / 1080.0);
        let transform = json!({ "scaleX": k, "scaleY": k, "positionX": (bw - f(&o["w"]) * k) * f(&o["x"]), "positionY": (bh - f(&o["h"]) * k) * f(&o["y"]) });
        self.request("SetSceneItemTransform", json!({ "sceneName": scene, "sceneItemId": item, "sceneItemTransform": transform })).await?;
        Ok(())
    }

    pub async fn call(&self, action: &str, scene: &str) -> Result<(), String> {
        if !self.connected() {
            return Err("OBS not connected".into());
        }
        let request = match action {
            "scene" => {
                if !self.state()["scenes"].as_array().is_some_and(|l| l.iter().any(|s| s == scene)) {
                    return Err("Unknown scene".into());
                }
                return self.request("SetCurrentProgramScene", json!({ "sceneName": scene })).await.map(drop);
            }
            "startRecord" => "StartRecord",
            "stopRecord" => "StopRecord",
            "startStream" => "StartStream",
            "stopStream" => "StopStream",
            _ => return Err("Unknown OBS action".into()),
        };
        self.get(request).await.map(drop)
    }
}

fn scene_names(v: &Value) -> Vec<Value> {
    v["scenes"].as_array().into_iter().flatten().rev().map(|s| s["sceneName"].clone()).collect()
}
