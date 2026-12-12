// Drives Instagram's own call page from taqueria (the page is hidden; taqueria draws the call UI).
// Every control is found by its aria-label,
// case-insensitively, so "Mute Microphone" (pre-call) and "Mute microphone" (in call) both match.
(() => {
  if (window.__lumenCall) return;
  const post = (o) => {
    try {
      window.chrome.webview.postMessage(Object.assign({ type: "call" }, o));
    } catch (_) {}
  };
  const find = (label) => {
    const want = label.toLowerCase();
    for (const e of document.querySelectorAll("[aria-label]")) {
      if ((e.getAttribute("aria-label") || "").toLowerCase() === want) return e;
    }
    return null;
  };
  const click = (label) => {
    const e = find(label);
    // Labels can sit on an <svg> (no .click()); a bubbling click reaches the button's handler.
    if (e) (e.closest('[role="button"],button') || e).dispatchEvent(new MouseEvent("click", { bubbles: true }));
    return !!e;
  };

  // Ring only on the first load of a call taqueria started (the host sets this; a reload never rings).
  let start = window.__lumenStart === true;
  let state = "";
  const setState = (s) => {
    if (s !== state) {
      state = s;
      post({ state: s });
    }
  };

  // Voice activity: one analyser per side, 4 Hz, with a short hold so it doesn't flicker.
  let ctx = null;
  const level = (track) => {
    ctx = ctx || new AudioContext();
    const a = ctx.createAnalyser();
    a.fftSize = 512;
    ctx.createMediaStreamSource(new MediaStream([track])).connect(a);
    const buf = new Float32Array(a.fftSize);
    return () => {
      a.getFloatTimeDomainData(buf);
      let s = 0;
      for (const v of buf) s += v * v;
      return Math.sqrt(s / buf.length);
    };
  };
  let mine = null;
  const theirs = [];
  // Our own camera/mic streams, to tell our self view apart from the other person's video.
  const local = [];

  const md = navigator.mediaDevices;
  if (md && md.getUserMedia) {
    const gum = md.getUserMedia.bind(md);
    md.getUserMedia = async (c) => {
      // Memory budget: Instagram asks for 1280×720@30; capture and encode 640×360@24
      // instead. The renderer's camera and encoder buffers shrink about 4×.
      if (c && c.video) c = { ...c, video: { ...(typeof c.video === "object" ? c.video : {}), width: { ideal: 640 }, height: { ideal: 360 }, frameRate: { ideal: 24, max: 24 } } };
      const s = await gum(c);
      local.push(s);
      const cam = s.getVideoTracks()[0];
      if (cam) pump(cam, true);
      const t = s.getAudioTracks()[0];
      if (t) mine = level(t);
      return s;
    };
  }
  const PC = window.RTCPeerConnection;
  if (PC) {
    const Hooked = function (...a) {
      const pc = new PC(...a);
      pc.addEventListener("connectionstatechange", () => {
        const s = pc.connectionState;
        if (s === "connected") setState("connected");
        else if (s === "disconnected") setState("reconnecting");
        else if (s === "failed") setState("failed");
      });
      pc.addEventListener("track", (e) => {
        if (e.track.kind === "audio") theirs.push(level(e.track));
        else if (e.track.kind === "video") pump(e.track, false);
      });
      return pc;
    };
    Hooked.prototype = PC.prototype;
    window.RTCPeerConnection = Hooked;
  }

  // Video to taqueria as small JPEGs, read straight off the media tracks (MediaStreamTrackProcessor):
  // frames arrive at the camera's own rate even though this page is hidden and never paints, so
  // nothing depends on <video> elements. Theirs ≤480 px, your self view ≤320 px, both ≤25 fps.
  // One encode in flight per side; frames that arrive meanwhile are dropped.
  const busy = { me: false, them: false };
  // Frame-rate diagnostics, logged by taqueria every 3 s while video flows: frames the track gave us,
  // frames sent, and average JPEG encode time per side.
  const stat = { me: { got: 0, sent: 0, ms: 0 }, them: { got: 0, sent: 0, ms: 0 } };
  setInterval(() => {
    const r = (s) => ({ got: Math.round(s.got / 3), sent: Math.round(s.sent / 3), ms: s.sent ? Math.round(s.ms / s.sent) : 0, size: s.size || "" });
    if (stat.me.got || stat.them.got) post({ fps: { me: r(stat.me), them: r(stat.them) } });
    stat.me = { got: 0, sent: 0, ms: 0, size: stat.me.size };
    stat.them = { got: 0, sent: 0, ms: 0, size: stat.them.size };
  }, 3000);
  let videoOn = false;
  const pump = async (track, me) => {
    if (!window.MediaStreamTrackProcessor) return;
    // ≤25 fps cap (40 ms): webcams give 15–30, phones about 15; measured 2–6 ms per encode.
    const [max, gap] = me ? [320, 38] : [480, 38];
    const side = me ? "me" : "them";
    if (!me) {
      const set = (on) => {
        if (on !== videoOn) {
          videoOn = on;
          post({ video: on });
        }
      };
      track.addEventListener("mute", () => set(false));
      track.addEventListener("unmute", () => set(true));
      track.addEventListener("ended", () => set(false));
    }
    const reader = new MediaStreamTrackProcessor({ track }).readable.getReader();
    let last = 0;
    let canvas = null;
    for (;;) {
      const { value: f, done } = await reader.read().catch(() => ({ done: true }));
      if (done) break;
      const now = performance.now();
      stat[side].got++;
      if (busy[side] || now - last < gap) {
        f.close();
        continue;
      }
      last = now;
      if (!me && !videoOn) {
        videoOn = true;
        post({ video: true });
      }
      // Phones send landscape frames tagged "rotate 90°" (a <video> applies it; a raw frame doesn't).
      const rot = ((f.rotation || 0) % 360 + 360) % 360;
      const turned = rot === 90 || rot === 270;
      const [sw, sh] = turned ? [f.displayHeight, f.displayWidth] : [f.displayWidth, f.displayHeight];
      const k = Math.min(1, max / Math.max(sw, sh));
      const w = Math.max(2, Math.round(sw * k));
      const h = Math.max(2, Math.round(sh * k));
      stat[side].size = `${f.displayWidth}x${f.displayHeight} rot ${rot}`;
      // A document canvas and the synchronous toDataURL: the async convertToBlob's reply is held to
      // ~1/s in a hidden page (measured: 1–2 ms encodes reported as ~1000 ms), which was the 1–2 fps.
      if (!canvas) canvas = document.createElement("canvas");
      if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
      const t0 = performance.now();
      const g = canvas.getContext("2d");
      g.setTransform(1, 0, 0, 1, 0, 0);
      if (rot) {
        g.translate(w / 2, h / 2);
        g.rotate((rot * Math.PI) / 180);
        const [dw, dh] = turned ? [h, w] : [w, h];
        g.drawImage(f, -dw / 2, -dh / 2, dw, dh);
      } else g.drawImage(f, 0, 0, w, h);
      f.close();
      const url = canvas.toDataURL("image/jpeg", 0.75);
      post({ frame: url.slice(url.indexOf(",") + 1), me });
      stat[side].sent++;
      stat[side].ms += performance.now() - t0;
    }
  };

  let muted = null;
  let camera = { available: null, on: null };
  // Joining a video call turns the camera on: keep turning it off until Instagram shows it off
  // (a single click can land before its button works). Only you turn it back on.
  let cameraHeld = !window.__lumenWantCamera;
  let speaking = { me: false, them: false };
  let hold = { me: 0, them: 0 };
  setInterval(() => {
    if (start && (click("Start call") || click("Join call") || click("Join"))) {
      start = false;
      setState("connecting");
    } else if (!state && find("Start call")) {
      setState("precall");
    }
    if (find("How was the quality of your call?")) setState("ended");
    const off = find("Turn off video");
    const on = find("Turn on video");
    if (cameraHeld) click("Turn off video") || click("Turn off camera");
    if (cameraHeld && on && !off) cameraHeld = false;
    const cam = { available: !!off || (!!on && on.getAttribute("aria-disabled") !== "true" && !find("To enable video, end this call and start a video call.")), on: !!off };
    if (cam.available !== camera.available || cam.on !== camera.on) {
      camera = cam;
      post({ camera: cam });
    }
    const m = !!find("Unmute microphone");
    if (find("Mute microphone") || m) {
      if (m !== muted) {
        muted = m;
        post({ muted: m });
      }
    }
    const now = { me: !!mine && !muted && mine() > 0.02, them: theirs.some((f) => f() > 0.02) };
    for (const k of ["me", "them"]) {
      if (now[k]) hold[k] = 3;
      else if (hold[k] > 0) hold[k]--;
    }
    const next = { me: hold.me > 0, them: hold.them > 0 };
    if (next.me !== speaking.me || next.them !== speaking.them) {
      speaking = next;
      post({ speaking: next });
    }
  }, 250);

  const deafen = (on) => document.querySelectorAll("audio,video").forEach((m) => (m.muted = on));
  window.__lumenCall = {
    cmd(c) {
      if (c === "mute") click("Mute microphone");
      else if (c === "unmute") click("Unmute microphone");
      else if (c === "deafen") {
        deafen(true);
        click("Mute microphone");
      } else if (c === "undeafen") deafen(false);
      else if (c === "camera-on") {
        cameraHeld = false;
        click("Turn on video");
      }
      else if (c === "camera-off") click("Turn off video");
      else if (c === "end") {
        click("End call");
        setState("ended");
      }
    },
  };
})();
