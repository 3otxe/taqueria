// Injected into the hidden realtime page (instagram.com/direct/inbox/). Instagram's own code opens
// its own chat socket (wss://edge-chat.instagram.com/chat); this only notices traffic on it and tells
// Lumen "something happened", throttled. It never reads, sends or changes what goes over the socket.
(() => {
  if (window.__lumenRt) return;
  window.__lumenRt = true;
  const post = (m) => {
    try {
      window.chrome.webview.postMessage(m);
    } catch {}
  };
  const GAP = 800;
  let last = 0;
  let timer = null;
  const ping = () => {
    const now = Date.now();
    if (now - last >= GAP) {
      last = now;
      post({ type: "rt" });
    } else if (!timer) {
      timer = setTimeout(() => {
        timer = null;
        last = Date.now();
        post({ type: "rt" });
      }, GAP - (now - last));
    }
  };
  const Native = window.WebSocket;
  function Hooked(url, protocols) {
    const ws = protocols === undefined ? new Native(url) : new Native(url, protocols);
    if (String(url).includes("edge-chat")) {
      post({ type: "rt-open" });
      ws.addEventListener("message", (e) => {
        const d = e.data;
        const n = d ? (d.byteLength ?? d.size ?? d.length ?? 0) : 0;
        // Keepalives and acks are a few bytes; anything bigger may be a message, reaction or seen.
        if (n > 8) ping();
      });
      ws.addEventListener("close", () => post({ type: "rt-closed" }));
    }
    return ws;
  }
  Hooked.prototype = Native.prototype;
  Object.assign(Hooked, { CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 });
  window.WebSocket = Hooked;
})();
