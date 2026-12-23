// Media keys, AirPods and Control Center's Now Playing, through the Media
// Session: the system sends them to whatever is playing the sound, and
// Spotify's player plays it inside a frame of its own, so this runs in every
// frame. Presses travel up the frames to irie like any other button; what's
// playing (window.__irieMedia.set, called by irie) travels down.
(() => {
  const top = window === window.top;
  const ms = navigator.mediaSession;
  const children = () => Array.from(document.querySelectorAll("iframe"), (f) => f.contentWindow);

  const up = (msg) => {
    if (top) {
      if (window.ipc) window.ipc.postMessage(JSON.stringify(msg));
    } else {
      window.parent.postMessage({ irieUp: msg }, "*");
    }
  };
  const handlers = {
    play: () => up({ type: "control", action: "play", value: null }),
    pause: () => up({ type: "control", action: "pause", value: null }),
    stop: () => up({ type: "control", action: "pause", value: null }),
    nexttrack: () => up({ type: "control", action: "next", value: null }),
    previoustrack: () => up({ type: "control", action: "prev", value: null }),
    seekto: (d) => up({ type: "control", action: "seek", value: Math.round((d.seekTime || 0) * 1000) }),
  };
  const claim = () => {
    if (!ms) return;
    for (const [name, fn] of Object.entries(handlers)) {
      try {
        ms.setActionHandler(name, fn);
      } catch (_) {}
    }
  };
  const show = (s) => {
    if (!ms) return;
    // Again each time, in case the player replaced them.
    claim();
    if (!s.title) {
      ms.metadata = null;
      ms.playbackState = "none";
      return;
    }
    ms.metadata = new MediaMetadata({
      title: s.title,
      artist: s.artist || "",
      album: s.album || "",
      artwork: s.cover ? [{ src: s.cover, sizes: "640x640", type: "image/jpeg" }] : [],
    });
    ms.playbackState = s.playing ? "playing" : "paused";
    if (s.duration_ms > 0 && s.progress_ms != null) {
      try {
        ms.setPositionState({
          duration: s.duration_ms / 1000,
          position: Math.min(s.progress_ms, s.duration_ms) / 1000,
          playbackRate: 1,
        });
      } catch (_) {}
    }
  };
  const down = (s) => {
    show(s);
    for (const w of children()) {
      try {
        w.postMessage({ irieDown: s }, "*");
      } catch (_) {}
    }
  };

  window.addEventListener("message", (e) => {
    const d = e.data;
    if (!d || typeof d !== "object") return;
    // Presses only from our own frames, state only from the one above.
    if (d.irieUp && children().includes(e.source)) up(d.irieUp);
    if (d.irieDown && !top && e.source === window.parent) down(d.irieDown);
  });
  claim();
  if (top) window.__irieMedia = { set: down };
  setTimeout(
    () => up({ type: "diag", media_session: !!ms, frame: top ? "top" : location.host }),
    1500,
  );
})();
