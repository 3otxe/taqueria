// Phase-0 calls probe (only injected when LUMEN_CALL_PROBE=1). Logs what Instagram's call page and
// inbox do around calls: media requests, peer connections, call-ish buttons/dialogs, <video> sizes,
// and call-ish words on the chat socket. Never logs message text or names: only labels and tokens.
(() => {
  if (window.__lumenProbe) return;
  window.__lumenProbe = 1;
  const post = (text) => {
    try {
      window.chrome.webview.postMessage({ type: "probe", text: String(text).slice(0, 400) });
    } catch (_) {}
  };
  post(`page ${location.host}${location.pathname}`);

  const md = navigator.mediaDevices;
  if (md && md.getUserMedia) {
    const gum = md.getUserMedia.bind(md);
    md.getUserMedia = async (c) => {
      post(`getUserMedia ${JSON.stringify(c)}`);
      try {
        const s = await gum(c);
        post(`getUserMedia ok: ${s.getTracks().map((t) => t.kind).join(",")}`);
        return s;
      } catch (e) {
        post(`getUserMedia failed: ${e.name}`);
        throw e;
      }
    };
  }

  const PC = window.RTCPeerConnection;
  if (PC) {
    const Hooked = function (...a) {
      const pc = new PC(...a);
      post("RTCPeerConnection created");
      pc.addEventListener("connectionstatechange", () => post(`pc ${pc.connectionState}`));
      pc.addEventListener("track", (e) => post(`pc remote track ${e.track.kind}`));
      return pc;
    };
    Hooked.prototype = PC.prototype;
    window.RTCPeerConnection = Hooked;
  }

  // Instagram opens calls in a new tab: log the URL and load it here instead, so this script keeps watching.
  const open = window.open;
  window.open = function (url, ...rest) {
    post(`window.open ${url}`);
    if (/call/i.test(String(url))) {
      location.href = url;
      return window;
    }
    return open.call(window, url, ...rest);
  };

  const seen = new Set();
  const once = (k, text) => {
    if (!seen.has(k)) {
      seen.add(k);
      post(text);
    }
  };
  const CALLISH = /call|mute|unmute|camera|video|end|hang|answer|accept|decline|microphone|mic|screen|join|ring|speaker/i;
  const scan = () => {
    document.querySelectorAll("[aria-label]").forEach((el) => {
      const l = el.getAttribute("aria-label") || "";
      if (CALLISH.test(l)) once(`l:${el.tagName}:${l}`, `label <${el.tagName.toLowerCase()}> "${l}"`);
    });
    document.querySelectorAll('[role="dialog"],[role="alertdialog"]').forEach((d) => {
      const head = [...d.querySelectorAll("[aria-label]")].map((b) => b.getAttribute("aria-label")).filter((l) => CALLISH.test(l)).join(" | ");
      if (head) once(`d:${head}`, `dialog with buttons: ${head}`);
    });
    const v = [...document.querySelectorAll("video")];
    once(`v:${v.length}:${v.map((x) => x.videoWidth).join()}`, `videos: ${v.length} ${v.map((x) => `${x.videoWidth}x${x.videoHeight}`).join(" ")}`);
  };
  let t = 0;
  new MutationObserver(() => {
    clearTimeout(t);
    t = setTimeout(scan, 250);
  }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["aria-label"] });
  setInterval(scan, 3000);

  // Chat socket: only call-ish identifiers (topic and field names), never payload text.
  const WS = window.WebSocket;
  const words = (s) => [...new Set(s.match(/[A-Za-z_/]*(?:rtc|call|ring|zenon|voip)[A-Za-z_]*/gi) || [])].slice(0, 12);
  const Hooked = function (url, protocols) {
    const ws = protocols === undefined ? new WS(url) : new WS(url, protocols);
    if (String(url).includes("edge-chat")) {
      ws.addEventListener("message", async (e) => {
        let buf = e.data;
        if (buf instanceof Blob) buf = await buf.arrayBuffer();
        if (!(buf instanceof ArrayBuffer)) return;
        const s = new TextDecoder("latin1").decode(buf);
        const w = words(s);
        if (w.length) post(`socket ${buf.byteLength}B: ${w.join(" ")}`);
      });
    }
    return ws;
  };
  Hooked.prototype = WS.prototype;
  Object.assign(Hooked, { CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 });
  window.WebSocket = Hooked;
})();
