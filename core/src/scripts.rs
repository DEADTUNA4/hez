//! JavaScript injected into webviews: kills right-click menus, blocks requests
//! to hostnames the C++ engine flagged, controls per-app volume/mute, handles
//! background pause/resume, reports live media playback, and forwards shell
//! shortcuts (`Ctrl+K`, `Ctrl+,`, `Ctrl+1..9`).

const GUARD_TEMPLATE: &str = r#"(function () {
  if (window.__hezGuard) return;
  window.__hezGuard = true;

  var HOSTS = __HOSTS__;
  var set = Object.create(null);
  function fill(list) {
    for (var k in set) delete set[k];
    for (var i = 0; i < list.length; i++) set[list[i]] = 1;
  }
  fill(HOSTS);

  var blockEnabled = __BLOCK_ENABLED__;
  window.__hezGuardUpdate = fill;
  window.__hezSetBlockEnabled = function (on) { blockEnabled = !!on; };

  function post(obj) {
    try { window.ipc.postMessage(JSON.stringify(obj)); } catch (e) {}
  }

  function report(host) {
    post({ type: "blocked", host: host });
  }

  function hostOf(u) {
    try { return new URL(u, location.href).hostname.toLowerCase(); } catch (e) { return ""; }
  }

  function blocked(u) {
    if (!blockEnabled || !u) return false;
    var h = hostOf(String(u));
    if (!h) return false;
    var p = h;
    while (true) {
      if (set[p]) { report(h); return true; }
      var dot = p.indexOf(".");
      if (dot < 0) return false;
      p = p.slice(dot + 1);
    }
  }

  /* ---- no right-click anywhere in the app ---- */
  window.addEventListener("contextmenu", function (e) {
    e.preventDefault();
    e.stopPropagation();
  }, true);

  /* ---- shell shortcuts from inside an app ---- */
  window.addEventListener("keydown", function (e) {
    if ((e.ctrlKey || e.metaKey) && (e.key === "k" || e.key === "K")) {
      e.preventDefault();
      post({ type: "palette" });
    } else if ((e.ctrlKey || e.metaKey) && e.key === ",") {
      e.preventDefault();
      post({ type: "settings" });
    } else if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key >= "1" && e.key <= "9") {
      e.preventDefault();
      post({ type: "switchIndex", index: parseInt(e.key, 10) - 1 });
    }
  }, true);

  /* ---- per-app audio volume, mute & pause/resume ---- */
  var appVolume = __VOLUME__;
  var appMuted = __MUTED__;
  var appPaused = false;
  var audioCtxs = [];
  var mediaEls = new Set();
  var pausedByHost = new Set();

  var volDesc = null;
  var mutedDesc = null;
  try {
    volDesc = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "volume");
    mutedDesc = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "muted");
  } catch (e) {}

  function applyMedia(el) {
    if (!el) return;
    mediaEls.add(el);
    try {
      var siteVol = typeof el.__hezSiteVol === "number" ? el.__hezSiteVol : (volDesc ? volDesc.get.call(el) : el.volume);
      if (typeof siteVol !== "number" || isNaN(siteVol)) siteVol = 1;
      el.__hezSiteVol = siteVol;
      var target = Math.max(0, Math.min(1, siteVol * appVolume));
      if (volDesc && volDesc.set) volDesc.set.call(el, target);
      if (mutedDesc && mutedDesc.set) {
        if (appMuted) {
          if (typeof el.__hezSiteMuted !== "boolean") el.__hezSiteMuted = mutedDesc.get.call(el);
          mutedDesc.set.call(el, true);
        } else if (typeof el.__hezSiteMuted === "boolean") {
          mutedDesc.set.call(el, el.__hezSiteMuted);
          delete el.__hezSiteMuted;
        }
      }
    } catch (e) {}
  }

  function applyAllAudio() {
    document.querySelectorAll("video, audio").forEach(applyMedia);
    mediaEls.forEach(function (el) {
      if (!el.isConnected && el.paused) mediaEls.delete(el);
      else applyMedia(el);
    });
    for (var i = 0; i < audioCtxs.length; i++) {
      var entry = audioCtxs[i];
      if (entry && entry.gain) {
        try {
          entry.gain.gain.value = appMuted ? 0 : appVolume;
        } catch (e) {}
      }
    }
  }

  if (volDesc && volDesc.set) {
    try {
      Object.defineProperty(HTMLMediaElement.prototype, "volume", {
        configurable: true,
        enumerable: volDesc.enumerable,
        get: function () {
          return typeof this.__hezSiteVol === "number" ? this.__hezSiteVol : volDesc.get.call(this);
        },
        set: function (val) {
          var n = Number(val);
          if (isNaN(n)) return;
          n = Math.max(0, Math.min(1, n));
          this.__hezSiteVol = n;
          volDesc.set.call(this, Math.max(0, Math.min(1, n * appVolume)));
        }
      });
    } catch (e) {}
  }

  if (mutedDesc && mutedDesc.set) {
    try {
      Object.defineProperty(HTMLMediaElement.prototype, "muted", {
        configurable: true,
        enumerable: mutedDesc.enumerable,
        get: function () {
          return mutedDesc.get.call(this);
        },
        set: function (val) {
          if (appMuted) {
            this.__hezSiteMuted = !!val;
            mutedDesc.set.call(this, true);
          } else {
            mutedDesc.set.call(this, !!val);
          }
        }
      });
    } catch (e) {}
  }

  var nativePlay = HTMLMediaElement.prototype.play;
  if (nativePlay) {
    HTMLMediaElement.prototype.play = function () {
      applyMedia(this);
      if (appPaused) {
        // Still allow user-triggered resume once host clears appPaused.
        pausedByHost.add(this);
      }
      return nativePlay.apply(this, arguments);
    };
  }

  document.addEventListener("play", function (e) {
    if (e.target && (e.target.tagName === "VIDEO" || e.target.tagName === "AUDIO")) {
      applyMedia(e.target);
      checkMediaState();
    }
  }, true);
  document.addEventListener("pause", function () { checkMediaState(); }, true);
  document.addEventListener("ended", function () { checkMediaState(); }, true);

  // Wrap AudioContext destination with a master GainNode when possible.
  var NativeAC = window.AudioContext || window.webkitAudioContext;
  if (NativeAC && AudioNode && AudioNode.prototype.connect) {
    var nativeConnect = AudioNode.prototype.connect;
    AudioNode.prototype.connect = function (dest) {
      try {
        if (dest && dest.context && dest === dest.context.destination) {
          var ctx = dest.context;
          if (!ctx.__hezGain) {
            var g = ctx.createGain();
            g.gain.value = appMuted ? 0 : appVolume;
            nativeConnect.call(g, dest);
            ctx.__hezGain = g;
            audioCtxs.push({ ctx: ctx, gain: g });
          }
          var args = Array.prototype.slice.call(arguments);
          args[0] = ctx.__hezGain;
          return nativeConnect.apply(this, args);
        }
      } catch (e) {}
      return nativeConnect.apply(this, arguments);
    };
  }

  window.__hezSetAudio = function (vol, muted) {
    if (typeof vol === "number" && !isNaN(vol)) {
      appVolume = Math.max(0, Math.min(1, vol));
    }
    if (typeof muted === "boolean") appMuted = muted;
    applyAllAudio();
  };

  window.__hezSetPaused = function (paused) {
    appPaused = !!paused;
    if (appPaused) {
      pausedByHost.clear();
      document.querySelectorAll("video, audio").forEach(function (el) {
        try {
          if (!el.paused && !el.ended) {
            pausedByHost.add(el);
            el.pause();
          }
        } catch (e) {}
      });
      for (var i = 0; i < audioCtxs.length; i++) {
        try {
          if (audioCtxs[i].ctx.state === "running") audioCtxs[i].ctx.suspend();
        } catch (e) {}
      }
    } else {
      for (var j = 0; j < audioCtxs.length; j++) {
        try {
          if (audioCtxs[j].ctx.state === "suspended") audioCtxs[j].ctx.resume();
        } catch (e) {}
      }
      pausedByHost.forEach(function (el) {
        try {
          if (el.isConnected) {
            var p = el.play();
            if (p && p.catch) p.catch(function () {});
          }
        } catch (e) {}
      });
      pausedByHost.clear();
    }
    checkMediaState();
  };

  var lastPlaying = null;
  function isAnyPlaying() {
    var list = document.querySelectorAll("video, audio");
    for (var i = 0; i < list.length; i++) {
      var el = list[i];
      if (!el.paused && !el.ended && el.readyState >= 2) return true;
    }
    return false;
  }
  function checkMediaState() {
    var p = isAnyPlaying();
    if (p !== lastPlaying) {
      lastPlaying = p;
      post({ type: "media", playing: p });
    }
  }
  setInterval(checkMediaState, 1500);

  /* ---- network APIs ---- */
  var nativeFetch = window.fetch;
  if (nativeFetch) {
    window.fetch = function (input, init) {
      var url = typeof input === "string" ? input : (input && input.url);
      if (blocked(url)) return Promise.reject(new TypeError("Blocked by Hezflix"));
      return nativeFetch.apply(this, arguments);
    };
  }

  var nativeOpen = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function (method, url) {
    if (blocked(url)) {
      this.__hezBlocked = true;
      return;
    }
    return nativeOpen.apply(this, arguments);
  };

  if (navigator.sendBeacon) {
    var nativeBeacon = navigator.sendBeacon.bind(navigator);
    navigator.sendBeacon = function (url, data) {
      if (blocked(url)) return true;
      return nativeBeacon(url, data);
    };
  }

  /* ---- element sources ---- */
  function patchSrc(proto) {
    try {
      var desc = Object.getOwnPropertyDescriptor(proto, "src");
      if (!desc || !desc.set) return;
      Object.defineProperty(proto, "src", {
        configurable: true,
        enumerable: desc.enumerable,
        get: function () { return desc.get.call(this); },
        set: function (value) {
          if (blocked(value)) { this.setAttribute("data-hez-blocked", "1"); return; }
          desc.set.call(this, value);
        }
      });
    } catch (e) {}
  }
  [HTMLImageElement, HTMLScriptElement, HTMLIFrameElement].forEach(patchSrc);

  /* ---- anything added to the DOM with a blocked source or media ---- */
  var observer = new MutationObserver(function (records) {
    for (var r = 0; r < records.length; r++) {
      var nodes = records[r].addedNodes;
      for (var n = 0; n < nodes.length; n++) {
        var el = nodes[n];
        if (!el || el.nodeType !== 1) continue;
        if (el.tagName === "VIDEO" || el.tagName === "AUDIO") applyMedia(el);
        else if (el.querySelectorAll) {
          var sub = el.querySelectorAll("video, audio");
          for (var s = 0; s < sub.length; s++) applyMedia(sub[s]);
        }
        var src = el.currentSrc || el.src || (el.getAttribute && el.getAttribute("src"));
        if (src && blocked(src)) el.remove();
      }
    }
  });
  try {
    observer.observe(document.documentElement || document, { childList: true, subtree: true });
  } catch (e) {}

  window.__hezGuardReady = true;
})();"#;

/// Script for app webviews (right-click off, hostname blocking, per-app volume/pause, shortcuts).
pub fn guard_script(hosts_json: &str, volume: f64, muted: bool, block_enabled: bool) -> String {
    GUARD_TEMPLATE
        .replace("__HOSTS__", hosts_json)
        .replace("__VOLUME__", &format!("{:.4}", volume.clamp(0.0, 1.0)))
        .replace("__MUTED__", if muted { "true" } else { "false" })
        .replace("__BLOCK_ENABLED__", if block_enabled { "true" } else { "false" })
}

/// Smaller guard for the shell UI itself: no context menu, no accidental drag on chrome.
pub fn shell_guard() -> String {
    r#"(function () {
  window.addEventListener("contextmenu", function (e) {
    e.preventDefault();
    e.stopPropagation();
  }, true);
  document.addEventListener("dragstart", function (e) {
    if (e.target && e.target.closest && !e.target.closest("input, textarea")) e.preventDefault();
  }, true);
})();"#
        .to_string()
}
