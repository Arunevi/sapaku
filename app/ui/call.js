// Sapaku calls: voice and video calls on the LAN (WebRTC), one to one or in a group
// (up to 16 people), with screen sharing. Shared by the app (Mac, Windows, Android) and
// Sapaku Web (phones in a browser).
//
// Signaling (ring, join, leave, the WebRTC offer/answer) travels as small JSON messages
// over Sapaku's existing encrypted connection (`Wire::Signal`). Sound and video go directly
// between devices over Wi-Fi/LAN: no server on the internet, no STUN/TURN, only the
// devices' own LAN addresses. A group call is a mesh: every person connects to every other
// person, so video quality is lowered automatically as more people join.
//
// Messages (all carry `call`, a random id chosen by whoever starts the call; `ver` = 2):
//   ring {video, g?, gn?, mem?}   caller -> callee(s). `g` = group id, `gn` = group name,
//                                  `mem` = group members, only for a group call.
//   accept / reject / busy / hold  one to one only (the original handshake, still understood
//                                  by older versions). The caller then sends the first offer.
//   joined                         group: "I am in the call". Sent to all members. Whoever is
//                                  already in the call answers with its own `joined` once, and
//                                  of each pair the one with the smaller id sends the offer.
//   offer {sdp} / answer {sdp}     WebRTC, any time (renegotiation adds/removes screen sharing)
//   share {on, sid}                a screen share started/stopped (`sid` = its stream id)
//   hb                             group: heartbeat, so others can still "join the call"
//   full                           group: this call already has 16 people
//   end                            leave (one to one: hang up; group: only the sender leaves)
(function () {
  'use strict';

  const RING_FOR = 40000; // ms before an unanswered call gives up
  const LOST_FOR = 10000; // ms of "disconnected" before a connection is dropped
  const ICE_WAIT = 2500; // ms to collect LAN candidates (no STUN, so it is fast)
  const MAX_PEOPLE = 16; // most people in one call (including yourself)
  const HB_EVERY = 20000; // ms between group heartbeats
  const HB_FRESH = 55000; // an ongoing group call is "alive" if heard from within this
  const VER = 2;

  const IC = {
    phone: '<svg viewBox="0 0 24 24"><path d="M5 4h4l2 5-2.5 1.5a11 11 0 0 0 5 5L15 13l5 2v4a2 2 0 0 1-2 2A16 16 0 0 1 3 6a2 2 0 0 1 2-2"/></svg>',
    video: '<svg viewBox="0 0 24 24"><rect x="3" y="6" width="13" height="12" rx="2"/><path d="m16 10 5-3v10l-5-3"/></svg>',
    videoOff: '<svg viewBox="0 0 24 24"><path d="M3 3l18 18M16 16v0a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h1M10 6h4a2 2 0 0 1 2 2v2l5-3v10"/></svg>',
    mic: '<svg viewBox="0 0 24 24"><rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/></svg>',
    micOff: '<svg viewBox="0 0 24 24"><path d="M3 3l18 18M9 9v2a3 3 0 0 0 5 2.2M15 10V6a3 3 0 0 0-5.7-1.3M5 11a7 7 0 0 0 11.5 5.4M19 11a7 7 0 0 1-.6 2.8M12 18v3"/></svg>',
    hang: '<svg viewBox="0 0 24 24"><path d="M3 14c5-5 13-5 18 0l-2 3-4-1.5V12a10 10 0 0 0-6 0v3.5L5 17z"/></svg>',
    flip: '<svg viewBox="0 0 24 24"><path d="M4 8h3l2-3h6l2 3h3v11H4z"/><path d="M9 13a3 3 0 0 1 5-2.2M15 13a3 3 0 0 1-5 2.2M14 9v2h-2M10 17v-2h2"/></svg>',
    small: '<svg viewBox="0 0 24 24"><path d="M4 14h6v6M20 10h-6V4M14 10l7-7M3 21l7-7"/></svg>',
    big: '<svg viewBox="0 0 24 24"><path d="M15 3h6v6M9 21H3v-6M21 3l-7 7M3 21l7-7"/></svg>',
    screen: '<svg viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4M12 12V8M9.5 10.5 12 8l2.5 2.5"/></svg>',
    group: '<svg viewBox="0 0 24 24"><circle cx="9" cy="8" r="3.2"/><path d="M3 19a6 6 0 0 1 12 0M16 4.6a3.2 3.2 0 0 1 0 6.3M18 13.5a6 6 0 0 1 3 5.5"/></svg>',
  };

  const CSS = `
.sk-call{position:fixed;inset:0;z-index:9000;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:10px;background:radial-gradient(120% 90% at 50% 0%,#134E4A 0%,#0B1215 60%,#07090B 100%);color:#F1F5F9;font-family:inherit;padding:calc(env(safe-area-inset-top,0px) + 24px) 20px calc(env(safe-area-inset-bottom,0px) + 28px);animation:skIn .3s cubic-bezier(.2,.8,.2,1) both;-webkit-user-select:none;user-select:none}
@keyframes skIn{from{opacity:0;transform:scale(1.03)}to{opacity:1;transform:none}}
.sk-call .sk-stage{position:absolute;inset:0;display:none;gap:6px;padding:calc(env(safe-area-inset-top,0px) + 66px) 8px calc(env(safe-area-inset-bottom,0px) + 128px);grid-auto-rows:minmax(0,1fr);z-index:1}
.sk-call.has-stage .sk-stage{display:grid}
.sk-call .sk-stage.one{display:block;padding:0}
.sk-call .sk-tile{position:relative;min-width:0;min-height:0;overflow:hidden;border-radius:18px;background:#10171B;display:flex;align-items:center;justify-content:center;box-shadow:inset 0 0 0 2px rgba(255,255,255,.04);transition:box-shadow .15s}
.sk-call .sk-tile.speak{box-shadow:inset 0 0 0 3px #2DD4BF}
.sk-call .sk-tile video{position:absolute;inset:0;width:100%;height:100%;object-fit:cover;background:#000;display:none}
.sk-call .sk-tile.has-v video{display:block}
.sk-call .sk-tile.scr video,.sk-call .sk-tile.big video{object-fit:contain}
.sk-call .sk-tile.me.mirror video{transform:scaleX(-1)}
.sk-call .sk-tile.has-v .sk-ph{display:none}
.sk-call .sk-ph{display:flex;align-items:center;justify-content:center;width:100%;height:100%}
.sk-call .sk-ph .sk-av{width:min(96px,40%);height:auto;aspect-ratio:1;border-radius:30%;font-size:24px}
.sk-call .sk-stage.one .sk-ph .sk-av{width:112px;height:112px;border-radius:36px;font-size:38px}
.sk-call .sk-stage[data-n="9"] .sk-ph .sk-av,.sk-call .sk-stage[data-n="10"] .sk-ph .sk-av,.sk-call .sk-stage[data-n="11"] .sk-ph .sk-av,.sk-call .sk-stage[data-n="12"] .sk-ph .sk-av,.sk-call .sk-stage[data-n="13"] .sk-ph .sk-av,.sk-call .sk-stage[data-n="14"] .sk-ph .sk-av,.sk-call .sk-stage[data-n="15"] .sk-ph .sk-av,.sk-call .sk-stage[data-n="16"] .sk-ph .sk-av{width:min(48px,50%);font-size:14px}
.sk-call .sk-tn{position:absolute;left:8px;bottom:8px;max-width:calc(100% - 16px);padding:3px 9px;border-radius:10px;background:rgba(0,0,0,.5);font-size:12px;font-weight:600;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;z-index:2}
.sk-call .sk-stage.one .sk-tile:not(.me){position:absolute;inset:0;border-radius:0;background:transparent}
.sk-call .sk-stage.one .sk-tile:not(.me) .sk-tn{display:none}
.sk-call .sk-stage.one .sk-tile.me{position:absolute;right:16px;top:calc(env(safe-area-inset-top,0px) + 16px);width:min(26vw,200px);aspect-ratio:3/4;border-radius:16px;box-shadow:0 8px 30px rgba(0,0,0,.5);z-index:2}
.sk-call .sk-stage.one .sk-tile.me:not(.has-v){display:none}
.sk-call .sk-stage.one .sk-tile.me .sk-tn{display:none}
.sk-call .sk-stage.focus{grid-template-rows:minmax(0,1fr) 92px;grid-auto-rows:92px;padding-bottom:calc(env(safe-area-inset-bottom,0px) + 128px);overflow-x:auto}
.sk-call .sk-stage.focus .sk-tile.big{grid-column:1/-1;grid-row:1}
.sk-call .sk-stage.focus .sk-tile:not(.big){grid-row:2}
.sk-call .sk-stage.focus .sk-tile:not(.big) .sk-ph .sk-av{width:40px;font-size:13px}
.sk-call .sk-who{position:relative;z-index:1;display:flex;flex-direction:column;align-items:center;gap:14px;text-align:center;transition:opacity .3s}
.sk-call.has-stage .sk-who{position:absolute;top:calc(env(safe-area-inset-top,0px) + 16px);left:16px;z-index:3;flex-direction:row;gap:12px;text-align:left;padding:8px 14px 8px 8px;border-radius:18px;background:rgba(0,0,0,.4);-webkit-backdrop-filter:blur(12px);backdrop-filter:blur(12px);max-width:calc(100% - 140px)}
.sk-call .sk-av{width:112px;height:112px;border-radius:36px;display:flex;align-items:center;justify-content:center;font-size:38px;font-weight:800;color:#fff;overflow:hidden;position:relative}
.sk-call .sk-av .av{width:100%!important;height:100%!important;border-radius:inherit!important;font-size:inherit!important}
.sk-call .sk-av .av .dot{display:none}
.sk-call .sk-av .av svg{width:50%;height:50%;fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}
.sk-call .sk-av.grp{background:linear-gradient(135deg,#0D9488,#115E59)}
.sk-call.has-stage .sk-who .sk-av{width:40px;height:40px;border-radius:13px;font-size:15px}
.sk-call.ringing .sk-who .sk-av::after{content:'';position:absolute;inset:-8px;border-radius:44px;border:3px solid rgba(45,212,191,.6);animation:skPulse 1.6s ease-out infinite}
@keyframes skPulse{from{transform:scale(.9);opacity:1}to{transform:scale(1.35);opacity:0}}
.sk-call .sk-nm{font-size:26px;font-weight:800;letter-spacing:-.01em;max-width:80vw;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.sk-call.has-stage .sk-nm{font-size:15px}
.sk-call .sk-st{font-size:15px;color:#A7B4C4;font-variant-numeric:tabular-nums}
.sk-call.has-stage .sk-st{font-size:12.5px}
.sk-call .sk-banner{position:absolute;left:50%;transform:translateX(-50%);top:calc(env(safe-area-inset-top,0px) + 70px);z-index:4;padding:6px 14px;border-radius:14px;background:#E11D48;color:#fff;font-size:13px;font-weight:700;cursor:pointer;display:none}
.sk-call.sharing .sk-banner{display:block}
.sk-call .sk-acts{position:absolute;left:0;right:0;bottom:calc(env(safe-area-inset-bottom,0px) + 34px);z-index:3;display:flex;justify-content:center;gap:22px;flex-wrap:wrap}
.sk-call .sk-b{display:flex;flex-direction:column;align-items:center;gap:8px;font-size:12.5px;font-weight:600;color:#CBD5E1;background:none;border:0;cursor:pointer;font-family:inherit}
.sk-call .sk-b i{width:62px;height:62px;border-radius:50%;display:flex;align-items:center;justify-content:center;background:rgba(255,255,255,.14);-webkit-backdrop-filter:blur(10px);backdrop-filter:blur(10px);transition:transform .15s,background-color .2s}
.sk-call .sk-b:active i{transform:scale(.9)}
.sk-call .sk-b.on i{background:#F1F5F9;color:#0F172A}
.sk-call .sk-b.red i{background:#E11D48;color:#fff}
.sk-call .sk-b.green i{background:#10B981;color:#fff;animation:skNudge 1.4s ease-in-out infinite}
@keyframes skNudge{0%,100%{transform:none}10%{transform:rotate(-12deg)}20%{transform:rotate(12deg)}30%{transform:none}}
.sk-call .sk-b svg{width:27px;height:27px;fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}
.sk-call .sk-min{position:absolute;right:16px;top:calc(env(safe-area-inset-top,0px) + 16px);z-index:4;width:40px;height:40px;border-radius:13px;border:0;background:rgba(255,255,255,.12);color:#F1F5F9;display:flex;align-items:center;justify-content:center;cursor:pointer}
.sk-call .sk-stage.one ~ .sk-min{right:calc(min(26vw,200px) + 28px)}
.sk-call .sk-min svg{width:20px;height:20px;fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}
.sk-call.mini{inset:auto;right:16px;bottom:calc(env(safe-area-inset-bottom,0px) + 16px);width:auto;height:auto;flex-direction:row;padding:8px 8px 8px 10px;border-radius:20px;gap:10px;box-shadow:0 12px 40px rgba(0,0,0,.4);animation:none;cursor:pointer}
.sk-call.mini .sk-stage,.sk-call.mini .sk-min,.sk-call.mini .sk-banner{display:none!important}
.sk-call.mini .sk-who{position:static!important;flex-direction:row;gap:10px;text-align:left;padding:0;background:none;backdrop-filter:none;-webkit-backdrop-filter:none;max-width:none}
.sk-call.mini .sk-av{width:36px!important;height:36px!important;border-radius:12px!important;font-size:14px!important}
.sk-call.mini .sk-av::after{display:none}
.sk-call.mini .sk-nm{font-size:14px;max-width:160px}.sk-call.mini .sk-st{font-size:12px}
.sk-call.mini .sk-acts{position:static;gap:8px;flex-wrap:nowrap}
.sk-call.mini .sk-b span,.sk-call.mini .sk-b:not(.red){display:none}
.sk-call.mini .sk-b i{width:40px;height:40px}
.sk-call.mini .sk-b svg{width:20px;height:20px}
.sk-call .sk-audio{display:none}
.sk-sheet{position:fixed;inset:0;z-index:9100;display:flex;align-items:flex-end;justify-content:center;background:rgba(2,6,23,.55);animation:skIn .2s both;padding:16px 12px calc(env(safe-area-inset-bottom,0px) + 12px)}
.sk-sheet .sk-box{width:100%;max-width:440px;border-radius:24px;background:#13161A;color:#F1F5F9;padding:22px 20px 16px;box-shadow:0 20px 60px rgba(0,0,0,.5);font-family:inherit}
.sk-sheet h3{margin:0 0 8px;font-size:19px;font-weight:800}
.sk-sheet p{margin:0 0 10px;font-size:14.5px;line-height:1.5;color:#AEB8C6}.sk-sheet p b{color:#F1F5F9}
.sk-sheet .sk-steps{margin:4px 0 14px;padding:12px 14px;border-radius:14px;background:#1B1F25;font-size:13.5px;line-height:1.55;color:#CBD5E1}
.sk-sheet .sk-opts{display:flex;flex-direction:column;gap:8px;margin-top:6px}
.sk-sheet .sk-opts button{height:50px;border-radius:15px;border:0;font:700 15.5px inherit;font-family:inherit;cursor:pointer;background:#1F242B;color:#F1F5F9}
.sk-sheet .sk-opts button.pri{background:#2DD4BF;color:#042F2E}
.sk-sheet .sk-opts button.ghost{background:transparent;color:#8E9AAB;height:42px}
@media (max-width:520px){.sk-call .sk-acts{gap:12px}.sk-call .sk-b i{width:54px;height:54px}.sk-call .sk-b{font-size:11.5px}}
.sk-callbtn svg{fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}
.sk-joinbtn{height:34px;padding:0 12px;border-radius:12px;border:0;background:#10B981;color:#fff;font:700 13px inherit;font-family:inherit;cursor:pointer;white-space:nowrap}
`;

  function SapakuCall(opt) {
    // opt.send(peer, obj) -> Promise   opt.name(id) -> string   opt.avatar(id) -> html
    // opt.online(id) -> bool   opt.toast(title, body, kind)   opt.notify(title, body)
    // opt.self() -> my id   opt.groupMembers(gid) -> [ids]   opt.groupName(gid) -> string
    // opt.ongoingChanged(gid) (optional): a group call started or ended, refresh the chat header
    const style = document.createElement('style');
    style.textContent = CSS;
    document.head.appendChild(style);

    let cur = null; // the one call in progress
    const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
    const newId = () => (crypto.randomUUID ? crypto.randomUUID() : Date.now().toString(36) + Math.random().toString(36).slice(2));
    const mmss = (ms) => { const s = Math.floor(ms / 1000); const h = Math.floor(s / 3600); const m = Math.floor(s / 60) % 60; const p = (n) => String(n).padStart(2, '0'); return (h ? h + ':' + p(m) : m) + ':' + p(s % 60); };
    const canCapture = () => !!(navigator.mediaDevices && navigator.mediaDevices.getUserMedia && window.RTCPeerConnection);
    // Computers share their screen with getDisplayMedia. The Android WebView has none, so the
    // Android app (opt.nativeShare) captures the screen natively and sends small JPEG pictures that
    // are drawn on a canvas here. Phone browsers (Sapaku Web) cannot share: they only watch.
    const hasDisplay = () => !!(navigator.mediaDevices && navigator.mediaDevices.getDisplayMedia);
    const canShare = () => !!window.RTCPeerConnection && (hasDisplay() || !!opt.nativeShare);
    const me = () => (opt.self ? opt.self() : '');
    const title = (c) => (c.group ? c.gname || opt.groupName?.(c.group) || 'Grup' : opt.name(c.peer));

    // What every group message says about the call, so a device that missed the ring can still join.
    const meta = (c) => (c.group ? { g: c.group, gn: c.gname, mem: [me(), ...c.members], video: c.video } : {});
    function sendTo(c, id, obj) {
      return Promise.resolve().then(() => opt.send(id, { ...obj, call: c.id, ver: VER }));
    }
    // To everyone who might be in or hearing about this call (people who are offline are skipped).
    function bcast(c, obj, ids) {
      return Promise.allSettled((ids || c.members).filter((id) => id !== me() && opt.online(id)).map((id) => sendTo(c, id, obj)));
    }
    const send = (c, obj) => sendTo(c, c.peer, obj); // one to one

    // ---------- media ----------
    async function getMedia(video, group) {
      const audio = { echoCancellation: true, noiseSuppression: true, autoGainControl: true };
      // Many people at once: ask for a smaller picture (the sender lowers it further as more join).
      const v = video ? (group ? { facingMode: 'user', width: { ideal: 640 }, height: { ideal: 360 }, frameRate: { ideal: 24 } } : { facingMode: 'user', width: { ideal: 1280 }, height: { ideal: 720 }, frameRate: { ideal: 30 } }) : false;
      try {
        return await navigator.mediaDevices.getUserMedia({ audio, video: v });
      } catch (e) {
        // No camera (or it was refused): keep going with sound only.
        if (video) {
          const s = await navigator.mediaDevices.getUserMedia({ audio, video: false });
          s.noCamera = true;
          return s;
        }
        throw e;
      }
    }
    function mediaError(e) {
      const n = e && e.name;
      if (n === 'NotAllowedError' || n === 'SecurityError') return 'Izin mikrofon ditolak. Izinkan mikrofon untuk Sapaku di pengaturan perangkat.';
      if (n === 'NotFoundError' || n === 'OverconstrainedError') return 'Mikrofon tidak ditemukan di perangkat ini.';
      if (n === 'NotReadableError') return 'Mikrofon sedang dipakai aplikasi lain.';
      return 'Mikrofon tidak bisa dipakai: ' + (e && e.message ? e.message : e);
    }
    function stopMedia(s) { if (s) s.getTracks().forEach((t) => t.stop()); }

    // ---------- ringtone ----------
    let actx = null;
    function tone(kind) {
      stopTone();
      try {
        actx = actx || new (window.AudioContext || window.webkitAudioContext)();
        if (actx.state === 'suspended') actx.resume().catch(() => {});
      } catch (_) { return; }
      const beep = (f1, f2, len) => {
        const t = actx.currentTime, g = actx.createGain();
        g.gain.setValueAtTime(0, t);
        g.gain.linearRampToValueAtTime(kind === 'in' ? 0.18 : 0.08, t + 0.03);
        g.gain.setValueAtTime(kind === 'in' ? 0.18 : 0.08, t + len - 0.05);
        g.gain.linearRampToValueAtTime(0, t + len);
        g.connect(actx.destination);
        for (const f of [f1, f2]) { const o = actx.createOscillator(); o.frequency.value = f; o.connect(g); o.start(t); o.stop(t + len); }
      };
      const play = () => {
        if (kind === 'in') { beep(880, 1320, 0.35); setTimeout(() => beep(880, 1320, 0.35), 450); if (navigator.vibrate) navigator.vibrate([400, 200, 400]); }
        else beep(425, 480, 1.0);
      };
      play();
      tone.timer = setInterval(play, kind === 'in' ? 2200 : 4000);
    }
    function stopTone() { clearInterval(tone.timer); tone.timer = null; if (navigator.vibrate) try { navigator.vibrate(0); } catch (_) {} }


    // ---------- group calls that are going on (so someone can still join) ----------
    const ong = new Map(); // group id -> {id, video, gname, members, parts:Set, last}
    const ongByCall = (id) => { for (const o of ong.values()) if (o.id === id) return o; return null; };
    function ongNote(m, from) {
      if (!m.g || typeof m.call !== 'string') return;
      let o = ong.get(m.g);
      if (!o || o.id !== m.call) { o = { id: m.call, group: m.g, video: !!m.video, gname: m.gn || '', members: Array.isArray(m.mem) ? m.mem.filter((x) => typeof x === 'string') : [], parts: new Set() }; ong.set(m.g, o); }
      if (from && m.t !== 'end') o.parts.add(from);
      o.last = Date.now();
      if (opt.ongoingChanged) opt.ongoingChanged(m.g);
    }
    function ongLeave(call, from) {
      const o = ongByCall(call);
      if (!o) return;
      o.parts.delete(from);
      if (!o.parts.size) { ong.delete(o.group); }
      if (opt.ongoingChanged) opt.ongoingChanged(o.group);
    }
    // The call a group chat can still be joined to, or null.
    function ongoing(gid) {
      const o = ong.get(gid);
      if (!o || (cur && cur.group === gid && cur.state !== 'ended')) return null;
      if (Date.now() - o.last > HB_FRESH) return null;
      return o;
    }
    setInterval(() => {
      for (const [g, o] of ong) if (Date.now() - o.last > HB_FRESH) { ong.delete(g); if (opt.ongoingChanged) opt.ongoingChanged(g); }
    }, 10000);

    // ---------- screen ----------
    const avHtml = (c) => (c.group ? `<span class="av" style="display:flex;align-items:center;justify-content:center;background:linear-gradient(135deg,#0D9488,#115E59);color:#fff">${IC.group}</span>` : opt.avatar(c.peer));
    function ensureEl() {
      let el = document.getElementById('skCall');
      if (el) return el;
      el = document.createElement('div');
      el.id = 'skCall';
      el.className = 'sk-call';
      el.setAttribute('role', 'dialog');
      el.setAttribute('aria-modal', 'true');
      el.innerHTML = `<div class="sk-stage"></div><div class="sk-audio"></div>
<button class="sk-min" aria-label="Perkecil" title="Perkecil">${IC.small}</button>
<div class="sk-banner" role="button">Kamu berbagi layar · Berhenti</div>
<div class="sk-who"><div class="sk-av"></div><div><div class="sk-nm"></div><div class="sk-st" aria-live="polite"></div></div></div>
<div class="sk-acts"></div>`;
      document.body.appendChild(el);
      el.querySelector('.sk-min').onclick = (e) => { e.stopPropagation(); if (cur) { cur.mini = true; draw(); } };
      el.onclick = (e) => { if (cur && cur.mini && !e.target.closest('.sk-b')) { cur.mini = false; draw(); } };
      el.querySelector('.sk-banner').onclick = (e) => { e.stopPropagation(); if (cur) stopShare(cur); };
      el.querySelector('.sk-acts').onclick = onButton;
      return el;
    }
    function draw() {
      const c = cur;
      if (!c) return;
      const el = ensureEl();
      const hasStage = syncStage(c, el);
      el.classList.toggle('ringing', c.state === 'ringing' || c.state === 'calling');
      el.classList.toggle('mini', !!c.mini);
      el.classList.toggle('has-stage', hasStage && !c.mini);
      el.classList.toggle('sharing', !!c.screen);
      el.querySelector('.sk-min').hidden = c.state === 'ringing';
      const av = el.querySelector('.sk-av');
      const ah = avHtml(c);
      if (av.dataset.h !== ah) { av.innerHTML = ah; av.dataset.h = ah; }
      el.querySelector('.sk-nm').textContent = title(c);
      el.querySelector('.sk-st').textContent = statusText(c);
      const b = (act, icon, label, cls = '') => `<button class="sk-b ${cls}" data-act="${act}"><i>${icon}</i><span>${esc(label)}</span></button>`;
      let h = '';
      if (c.state === 'ringing') {
        h = b('reject', IC.hang, 'Tolak', 'red') + b('accept', c.video ? IC.video : IC.phone, 'Angkat', 'green');
      } else if (c.state === 'moving' || c.state === 'ended') {
        h = '';
      } else {
        h = !c.local && needSecure() ? b('usemic', IC.mic, 'Pakai mic') : c.local ? b('mute', c.muted ? IC.micOff : IC.mic, c.muted ? 'Suara mati' : 'Bisukan', c.muted ? 'on' : '') : '';
        if (c.video && c.local && c.local.getVideoTracks().length) {
          h += b('cam', c.camOff ? IC.videoOff : IC.video, c.camOff ? 'Kamera mati' : 'Kamera', c.camOff ? 'on' : '');
          if (c.cams > 1) h += b('flip', IC.flip, 'Balik');
        }
        if (canShare() && c.state !== 'calling') h += b('share', IC.screen, c.screen ? 'Berhenti bagikan' : 'Bagikan layar', c.screen ? 'on' : '');
        h += b('end', IC.hang, c.state === 'calling' ? 'Batal' : c.group ? 'Keluar' : 'Tutup', 'red');
      }
      const acts = el.querySelector('.sk-acts');
      if (acts.dataset.h !== h) { acts.innerHTML = h; acts.dataset.h = h; }
      el.title = c.mini ? 'Buka panggilan' : '';
    }

    // The people on screen. One other person: full screen with my picture small on top.
    // Several: a grid. Someone sharing their screen: that fills the screen, people in a row below.
    function syncStage(c, el) {
      const stage = el.querySelector('.sk-stage'), audio = el.querySelector('.sk-audio');
      c.tiles = c.tiles || new Map();
      const list = [];
      const screens = [];
      for (const P of c.parts.values()) {
        list.push({ key: 'p:' + P.id, id: P.id, stream: P.stream, name: opt.name(P.id) });
        if (P.screen) screens.push({ key: 's:' + P.id, id: P.id, stream: P.screen, name: opt.name(P.id) + ' · layar', scr: true });
      }
      const show = c.parts.size > 0 && c.state !== 'ended' && c.state !== 'ringing';
      if (show) list.push({ key: 'me', me: true, stream: c.local, name: 'Kamu' });
      const all = show ? [...list, ...screens] : [];
      const big = screens.length ? screens[screens.length - 1].key : null;
      const one = c.parts.size === 1 && !screens.length;
      const n = all.length;
      stage.classList.toggle('one', one);
      stage.classList.toggle('focus', !!big);
      stage.dataset.n = String(n);
      if (big) {
        const m = Math.max(1, n - 1);
        stage.style.gridTemplateColumns = `repeat(${m},${m <= 5 ? 'minmax(0,1fr)' : '112px'})`;
      } else if (!one) {
        const portrait = el.clientWidth < el.clientHeight;
        const cols = portrait ? (n <= 2 ? 1 : n <= 6 ? 2 : n <= 12 ? 3 : 4) : n <= 1 ? 1 : n <= 4 ? 2 : n <= 9 ? 3 : 4;
        stage.style.gridTemplateColumns = `repeat(${cols},minmax(0,1fr))`;
      } else stage.style.gridTemplateColumns = '';
      const keep = new Set();
      all.forEach((t, i) => {
        keep.add(t.key);
        let tl = c.tiles.get(t.key);
        if (!tl) {
          const d = document.createElement('div');
          d.className = 'sk-tile';
          d.innerHTML = '<video muted playsinline autoplay></video><div class="sk-ph"><div class="sk-av"></div></div><div class="sk-tn"></div>';
          stage.appendChild(d);
          tl = { el: d, v: d.querySelector('video'), av: d.querySelector('.sk-av'), tn: d.querySelector('.sk-tn') };
          c.tiles.set(t.key, tl);
        }
        const d = tl.el;
        d.style.order = String(i);
        d.dataset.k = t.key;
        d.classList.toggle('me', !!t.me);
        d.classList.toggle('scr', !!t.scr);
        d.classList.toggle('big', t.key === big);
        d.classList.toggle('mirror', !!t.me && c.facing !== 'environment');
        const stream = t.stream || null;
        let live = false;
        if (stream) live = stream.getVideoTracks().some((x) => x.readyState === 'live' && !x.muted && (!t.me || x.enabled));
        d.classList.toggle('has-v', live);
        if (tl.v.srcObject !== stream) { tl.v.srcObject = stream; if (stream) tl.v.play().catch(() => {}); }
        const ah = t.me ? (opt.avatar(me()) || '') : t.scr ? '' : opt.avatar(t.id);
        if (tl.av.dataset.h !== ah) { tl.av.innerHTML = ah; tl.av.dataset.h = ah; }
        if (tl.tn.textContent !== t.name) tl.tn.textContent = t.name;
      });
      for (const [k, tl] of c.tiles) if (!keep.has(k)) { tl.v.srcObject = null; tl.el.remove(); c.tiles.delete(k); }
      // Sound: one <audio> per person, kept apart from the pictures so it plays when minimised.
      c.auds = c.auds || new Map();
      for (const P of c.parts.values()) {
        let a = c.auds.get(P.id);
        if (!a) { a = document.createElement('audio'); a.autoplay = true; audio.appendChild(a); c.auds.set(P.id, a); }
        if (a.srcObject !== P.stream) { a.srcObject = P.stream; if (P.stream) a.play().catch(() => {}); }
      }
      for (const [id, a] of c.auds) if (!c.parts.has(id)) { a.srcObject = null; a.remove(); c.auds.delete(id); }
      return show && n > 0;
    }
    function statusText(c) {
      switch (c.state) {
        case 'calling': return c.group ? 'Memanggil anggota grup…' : c.rung ? 'Berdering…' : 'Memanggil…';
        case 'ringing': return c.group ? `${opt.name(c.caller)} · ${c.video ? 'video call' : 'telpon'} grup` : c.video ? 'Video call masuk…' : 'Telpon masuk…';
        case 'connecting': return 'Menyambungkan…';
        case 'live': return (c.group ? `${c.parts.size + 1} orang · ` : '') + mmss(Date.now() - c.started) + (c.listenOnly ? ' · hanya mendengar' : '');
        case 'lost': return 'Sambungan terganggu…';
        case 'ended': return c.endText || 'Panggilan berakhir';
        case 'moving': return 'Pindah ke mode aman…';
      }
      return '';
    }
    function setState(c, state) {
      if (c !== cur) return;
      c.state = state;
      if (state === 'live' && !c.started) {
        c.started = Date.now();
        c.tick = setInterval(() => { if (cur === c) { const s = document.querySelector('#skCall .sk-st'); if (s) s.textContent = statusText(c); } }, 1000);
      }
      draw();
    }
    // Live if anyone is connected; troubled if everyone we had dropped out.
    function recompute(c) {
      if (cur !== c || c.state === 'ended' || c.state === 'ringing' || c.state === 'moving') return;
      const any = [...c.parts.values()].some((p) => p.state === 'connected');
      if (any) { if (c.state !== 'live') setState(c, 'live'); else draw(); }
      else if (c.state === 'live' && c.parts.size) setState(c, 'lost');
      else draw();
    }
    function onButton(e) {
      const btn = e.target.closest('[data-act]');
      if (!btn || !cur) return;
      e.stopPropagation();
      const c = cur;
      switch (btn.dataset.act) {
        case 'accept': accept(c); break;
        case 'reject':
          sendTo(c, c.caller, { t: 'reject' }).catch(() => {});
          finish(c, 'Panggilan ditolak', true);
          break;
        case 'end': hangUp(); break;
        case 'mute':
          c.muted = !c.muted;
          if (c.local) c.local.getAudioTracks().forEach((t) => (t.enabled = !c.muted));
          draw();
          break;
        case 'cam':
          c.camOff = !c.camOff;
          if (c.local) c.local.getVideoTracks().forEach((t) => (t.enabled = !c.camOff));
          draw();
          break;
        case 'flip': flipCamera(c); break;
        case 'share': c.screen ? stopShare(c) : startShare(c); break;
        case 'usemic':
          choose('Pakai mic', secureText(c.group ? 'Kamu keluar dulu dari panggilan dan bisa bergabung lagi setelah pindah.' : `Panggilan ini akan disambung ulang, dan ${esc(opt.name(c.peer))} perlu mengangkat lagi.`), [
            { v: 'secure', label: 'Pindah ke mode aman', cls: 'pri' },
            { v: 'cancel', label: 'Tetap mendengar saja', cls: 'ghost' },
          ]).then((v) => {
            if (v !== 'secure' || cur !== c) return;
            const params = c.group ? { answer: c.caller, id: c.id, v: c.video ? '1' : '0', g: c.group, gn: c.gname || '', mem: [me(), ...c.members].join(',') } : { call: c.peer, v: c.video ? '1' : '0' };
            endAll(c);
            goSecure(params);
          });
          break;
      }
    }

    // ---------- connections (one per other person: a mesh) ----------
    function makeP(c, id, offerer) {
      if (c.parts.has(id)) return c.parts.get(id);
      const pc = new RTCPeerConnection({ iceServers: [], bundlePolicy: 'max-bundle' });
      const P = { id, pc, polite: me() > id, go: false, making: false, again: false, stream: null, screen: null, screenSid: null, screenSender: null, state: 'connecting' };
      c.parts.set(id, P);
      c.everJoined = true;
      pc.ontrack = (e) => {
        if (cur !== c || c.parts.get(id) !== P) return;
        let st = e.streams && e.streams[0];
        const isScreen = (st && P.screenSid && st.id === P.screenSid) || (e.track.kind === 'video' && st && !st.getAudioTracks().length && P.stream && P.stream.id !== st.id);
        if (isScreen) {
          P.screen = st;
        } else {
          if (!st) { P.stream = P.stream || new MediaStream(); P.stream.addTrack(e.track); st = P.stream; } else P.stream = st;
          if (e.track.kind === 'audio') watchSound(c, P, e.track);
        }
        if (e.track.kind === 'video') {
          const redraw = () => { if (cur === c) draw(); };
          e.track.onunmute = redraw; e.track.onmute = redraw; e.track.onended = redraw;
        }
        draw();
      };
      pc.onconnectionstatechange = () => {
        if (cur !== c || c.parts.get(id) !== P) return;
        const s = pc.connectionState;
        if (s === 'connected') { clearTimeout(P.lostTimer); P.state = 'connected'; stopTone(); recompute(c); applyQuality(c); }
        else if (s === 'disconnected') {
          if (P.state === 'connected') P.state = 'lost';
          recompute(c);
          clearTimeout(P.lostTimer);
          P.lostTimer = setTimeout(() => { if (cur === c && c.parts.get(id) === P && pc.connectionState !== 'connected') lose(c, P, 'Sambungan terputus'); }, LOST_FOR);
        } else if (s === 'failed') lose(c, P, 'Sambungan gagal. Pastikan kedua perangkat di Wi-Fi/LAN yang sama.');
      };
      // Adding or removing something later (a screen share) re-negotiates; the first offer is explicit.
      pc.onnegotiationneeded = () => { if (P.go) negotiate(c, P); };
      if (c.local) for (const t of c.local.getTracks()) pc.addTrack(t, c.local);
      // Receive sound (and video for a video call) even when we have nothing to send.
      if (!c.local || !c.local.getAudioTracks().length) pc.addTransceiver('audio', { direction: 'recvonly' });
      if (c.video && (!c.local || !c.local.getVideoTracks().length)) pc.addTransceiver('video', { direction: 'recvonly' });
      if (c.screen) {
        sendTo(c, id, { t: 'share', on: true, sid: c.screen.id }).catch(() => {});
        P.screenSender = pc.addTrack(c.screen.getVideoTracks()[0], c.screen);
      }
      if (offerer) P.go = true;
      return P;
    }
    function gathered(pc) {
      if (pc.iceGatheringState === 'complete') return Promise.resolve();
      return new Promise((res) => {
        const done = () => { pc.removeEventListener('icegatheringstatechange', check); clearTimeout(t); res(); };
        const check = () => { if (pc.iceGatheringState === 'complete') done(); };
        const t = setTimeout(done, ICE_WAIT);
        pc.addEventListener('icegatheringstatechange', check);
      });
    }
    // "Perfect negotiation": either side may offer at any time; if both do at once, the polite one
    // (the larger id) steps back. All candidates are inside the SDP (no trickle).
    async function negotiate(c, P) {
      if (P.making) { P.again = true; return; }
      const pc = P.pc;
      P.making = true;
      try {
        const o = await pc.createOffer();
        if (pc.signalingState !== 'stable') return;
        await pc.setLocalDescription(o);
        await gathered(pc);
        if (cur !== c || pc.signalingState !== 'have-local-offer') return;
        await sendTo(c, P.id, { t: 'offer', sdp: pc.localDescription.sdp });
      } catch (e) {
        if (cur === c && pc.signalingState !== 'closed') lose(c, P, 'Panggilan gagal: ' + (e && e.message ? e.message : e));
      } finally {
        P.making = false;
        if (P.again) { P.again = false; if (cur === c && c.parts.get(P.id) === P) negotiate(c, P); }
      }
    }
    async function onOffer(c, P, sdp) {
      const pc = P.pc;
      const clash = P.making || pc.signalingState !== 'stable';
      if (clash && !P.polite) return;
      if (clash) await pc.setLocalDescription({ type: 'rollback' }).catch(() => {});
      await pc.setRemoteDescription({ type: 'offer', sdp });
      await pc.setLocalDescription(await pc.createAnswer());
      await gathered(pc);
      if (cur !== c || c.parts.get(P.id) !== P) return;
      await sendTo(c, P.id, { t: 'answer', sdp: pc.localDescription.sdp });
      P.go = true;
    }
    function lose(c, P, text) {
      if (cur !== c || c.parts.get(P.id) !== P) return;
      if (!c.group) { send(c, { t: 'end' }).catch(() => {}); finish(c, text); return; }
      sendTo(c, P.id, { t: 'end' }).catch(() => {});
      dropP(c, P.id);
      opt.toast(opt.name(P.id), text, 'warn');
    }
    // Someone left (or their connection broke). If nobody is left, the call is over.
    function dropP(c, id) {
      const P = c.parts.get(id);
      if (!P) return;
      clearTimeout(P.lostTimer);
      try { P.pc.close(); } catch (_) {}
      c.parts.delete(id);
      c.sentJoin.delete(id);
      if (c.group && c.joined && !c.parts.size && c.everJoined && c.state !== 'ended') { finish(c, 'Semua peserta lain sudah keluar'); return; }
      applyQuality(c);
      recompute(c);
    }

    // Fewer pixels and bits per video as the number of people grows (each person sends to everyone).
    function applyQuality(c) {
      const n = c.parts.size + 1;
      const cam = n <= 2 ? { br: 1600000, sc: 1, fps: 30 } : n <= 4 ? { br: 800000, sc: 1, fps: 24 } : n <= 8 ? { br: 350000, sc: 1.5, fps: 20 } : { br: 140000, sc: 2.5, fps: 15 };
      const scr = n <= 4 ? 1500000 : n <= 8 ? 900000 : 500000;
      for (const P of c.parts.values()) {
        let senders = [];
        try { senders = P.pc.getSenders(); } catch (_) { continue; }
        for (const s of senders) {
          if (!s.track || s.track.kind !== 'video') continue;
          const isScr = !!c.screen && c.screen.getVideoTracks().includes(s.track);
          try {
            const p = s.getParameters();
            if (!p.encodings || !p.encodings.length) p.encodings = [{}];
            p.encodings[0].maxBitrate = isScr ? scr : cam.br;
            p.encodings[0].maxFramerate = isScr ? 15 : cam.fps;
            if (!isScr) p.encodings[0].scaleResolutionDownBy = cam.sc;
            s.setParameters(p).catch(() => {});
          } catch (_) {}
        }
      }
    }

    // Who is talking: a green ring around their picture.
    function watchSound(c, P, track) {
      try {
        actx = actx || new (window.AudioContext || window.webkitAudioContext)();
        const an = actx.createAnalyser();
        an.fftSize = 256;
        actx.createMediaStreamSource(new MediaStream([track])).connect(an);
        P.an = an; P.buf = new Uint8Array(an.fftSize);
        if (!c.speakTimer) c.speakTimer = setInterval(() => speak(c), 300);
      } catch (_) {}
    }
    function speak(c) {
      if (cur !== c || !c.tiles) return;
      const level = (an, buf) => { an.getByteTimeDomainData(buf); let s = 0; for (let i = 0; i < buf.length; i++) { const x = (buf[i] - 128) / 128; s += x * x; } return Math.sqrt(s / buf.length); };
      let loud = null, best = 0.03;
      for (const P of c.parts.values()) {
        if (!P.an) continue;
        const l = level(P.an, P.buf);
        if (l > best) { best = l; loud = P.id; }
      }
      for (const [k, tl] of c.tiles) tl.el.classList.toggle('speak', c.parts.size > 1 && k === 'p:' + loud);
    }

    // ---------- screen sharing ----------
    // Android: pictures from the app, drawn on a canvas that becomes a video track.
    async function nativeScreen() {
      await opt.nativeShare.start(); // asks the system for permission; rejects if refused
      const cv = document.createElement('canvas');
      cv.width = 640; cv.height = 360;
      const g = cv.getContext('2d');
      const stream = cv.captureStream(10);
      let busy = false, first = false, ready;
      const firstFrame = new Promise((res) => { ready = res; });
      window.__skFrame = (b64) => {
        if (busy) return;
        busy = true;
        try {
          const bin = atob(b64), u = new Uint8Array(bin.length);
          for (let i = 0; i < bin.length; i++) u[i] = bin.charCodeAt(i);
          createImageBitmap(new Blob([u], { type: 'image/jpeg' })).then((bm) => {
            if (cv.width !== bm.width || cv.height !== bm.height) { cv.width = bm.width; cv.height = bm.height; }
            g.drawImage(bm, 0, 0);
            if (bm.close) bm.close();
            if (!first) { first = true; ready(); }
          }).catch(() => {}).finally(() => { busy = false; });
        } catch (_) { busy = false; }
      };
      window.__skEnded = () => { if (cur && cur.screen === stream) stopShare(cur); };
      stream.native = true;
      await Promise.race([firstFrame, new Promise((_, rej) => setTimeout(() => rej(new Error('Layar tidak terekam')), 6000))]).catch((e) => { opt.nativeShare.stop(); throw e; });
      return stream;
    }
    function dropNative(s) {
      if (s && s.native && opt.nativeShare) { window.__skFrame = null; window.__skEnded = null; Promise.resolve(opt.nativeShare.stop()).catch(() => {}); }
    }

    async function startShare(c) {
      if (c.screen || !canShare()) return;
      let s;
      try {
        s = hasDisplay() ? await navigator.mediaDevices.getDisplayMedia({ video: { frameRate: { ideal: 15, max: 30 } }, audio: false }) : await nativeScreen();
      } catch (e) {
        if (!hasDisplay()) opt.toast('Layar tidak dibagikan', (e && e.message) || String(e), 'warn');
        else if (!e || (e.name !== 'NotAllowedError' && e.name !== 'AbortError')) opt.toast('Tidak bisa membagikan layar', (e && e.message) || String(e), 'warn');
        else if (e.name === 'NotAllowedError') opt.toast('Layar tidak dibagikan', 'Izin berbagi layar ditolak atau dibatalkan. Di Mac, izinkan Sapaku di Pengaturan Sistem > Privasi > Perekaman Layar.', 'warn');
        return;
      }
      const t = s.getVideoTracks()[0];
      if (cur !== c || !t) { s.getTracks().forEach((x) => x.stop()); dropNative(s); return; }
      try { t.contentHint = 'detail'; } catch (_) {}
      t.onended = () => { if (cur === c && c.screen === s) stopShare(c); };
      c.screen = s;
      for (const P of c.parts.values()) {
        sendTo(c, P.id, { t: 'share', on: true, sid: s.id }).catch(() => {});
        try { P.screenSender = P.pc.addTrack(t, s); } catch (_) {}
      }
      applyQuality(c);
      draw();
    }
    function stopShare(c) {
      const s = c.screen;
      if (!s) return;
      c.screen = null;
      for (const P of c.parts.values()) {
        if (P.screenSender) { try { P.pc.removeTrack(P.screenSender); } catch (_) {} P.screenSender = null; }
        sendTo(c, P.id, { t: 'share', on: false }).catch(() => {});
      }
      s.getTracks().forEach((x) => { x.onended = null; x.stop(); });
      dropNative(s);
      draw();
    }

    async function countCams(c) {
      try { c.cams = (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.kind === 'videoinput').length; } catch (_) { c.cams = 0; }
      draw();
    }
    async function flipCamera(c) {
      if (!c.local) return;
      c.facing = c.facing === 'environment' ? 'user' : 'environment';
      try {
        const s = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { exact: c.facing } } });
        const nt = s.getVideoTracks()[0];
        const old = c.local.getVideoTracks()[0];
        for (const P of c.parts.values()) {
          const sender = P.pc.getSenders().find((x) => x.track && old && x.track === old);
          if (sender) await sender.replaceTrack(nt);
        }
        if (old) { c.local.removeTrack(old); old.stop(); }
        nt.enabled = !c.camOff;
        c.local.addTrack(nt);
        draw();
      } catch (_) { c.facing = c.facing === 'environment' ? 'user' : 'environment'; }
    }

    // ---------- secure mode (phone browsers) ----------
    // Browsers only give the microphone and camera to HTTPS pages. Sapaku Web runs on plain
    // HTTP, so a phone can listen without changing anything, or move to the HTTPS page
    // (opt.secure) after a one-time browser warning.
    function choose(title, html, buttons) {
      return new Promise((res) => {
        const el = document.createElement('div');
        el.className = 'sk-sheet';
        el.innerHTML = `<div class="sk-box" role="dialog" aria-modal="true"><h3>${esc(title)}</h3>${html}<div class="sk-opts">${buttons.map((b) => `<button class="${b.cls || ''}" data-v="${b.v}">${esc(b.label)}</button>`).join('')}</div></div>`;
        const done = (v) => { el.remove(); res(v); };
        el.onclick = (e) => { const b = e.target.closest('[data-v]'); if (b) done(b.dataset.v); else if (e.target === el) done('cancel'); };
        document.body.appendChild(el);
        choose.close = () => { if (el.isConnected) done('cancel'); };
      });
    }
    function secureText(extra) {
      return `<p>Untuk <b>bicara atau menyalakan kamera</b>, Sapaku perlu pindah ke <b>mode aman (HTTPS)</b>.${extra ? ' ' + extra : ''}</p>
<div class="sk-steps">Browser akan menampilkan peringatan <b>"Koneksi ini tidak privat"</b>. Itu wajar, karena sertifikatnya dibuat oleh komputer ${esc(opt.hostName ? opt.hostName() : 'yang kamu sambungkan')} sendiri, bukan dari internet.<br>Ketuk <b>Tampilkan Detail</b>, lalu <b>kunjungi situs web ini</b>. Cukup sekali.</div>
<p>Kalau cuma mau mendengar, tidak perlu pindah.</p>`;
    }
    const needSecure = () => !canCapture() && !!opt.secure;
    let leaving = false; // moving to the secure page: don't hang up on the way out
    async function goSecure(params) {
      leaving = true;
      const ok = await opt.secure(new URLSearchParams(params).toString());
      if (!ok) leaving = false;
      return ok;
    }

    // ---------- flow ----------
    const blank = (o) => ({ parts: new Map(), sentJoin: new Set(), declined: new Set(), members: [], joined: false, ...o });

    // The first thing a phone browser may need: the secure (HTTPS) page. Resolves to a choice.
    async function askSecure(video, titleText, listenLabel) {
      return choose(titleText, secureText(), [
        { v: 'secure', label: 'Pindah ke mode aman', cls: 'pri' },
        { v: 'listen', label: listenLabel },
        { v: 'cancel', label: 'Batal', cls: 'ghost' },
      ]);
    }
    async function takeMic(c) {
      try {
        c.local = await getMedia(c.video, !!c.group);
        if (c.local.noCamera) opt.toast('Kamera tidak bisa dipakai', 'Panggilan tetap jalan dengan suara saja.', 'warn');
        return true;
      } catch (e) {
        if (cur === c) { cur = null; removeScreen(); }
        opt.toast('Tidak bisa menelpon', mediaError(e), 'bad');
        return false;
      }
    }

    async function start(peer, video, listenOnly) {
      if (!listenOnly && needSecure() && !cur) {
        if (!opt.online(peer)) { opt.toast('Tidak bisa menelpon', `${opt.name(peer)} sedang offline.`, 'warn'); return; }
        const v = await askSecure(video, video ? 'Video call' : 'Telpon', 'Telpon, hanya mendengar');
        if (v === 'secure') { await goSecure({ call: peer, v: video ? '1' : '0' }); return; }
        if (v !== 'listen') return;
        listenOnly = true;
      }
      if (cur) { opt.toast('Sedang dalam panggilan', 'Tutup panggilan yang sekarang dulu.', 'warn'); return; }
      if (!opt.online(peer)) { opt.toast('Tidak bisa menelpon', `${opt.name(peer)} sedang offline.`, 'warn'); return; }
      if (!listenOnly && !canCapture()) { opt.toast('Belum bisa menelpon dari sini', 'Perangkat ini tidak mengizinkan mikrofon untuk Sapaku.', 'warn'); return; }
      const c = blank({ id: newId(), peer, caller: peer, members: [peer], video: !!video, dir: 'out', state: 'calling', listenOnly: !!listenOnly, joined: true });
      cur = c;
      draw();
      if (!listenOnly && !(await takeMic(c))) return;
      if (cur !== c) { stopMedia(c.local); return; }
      countCams(c);
      try {
        await send(c, { t: 'ring', video: c.video });
      } catch (e) {
        finish(c, 'Tidak bisa menghubungi ' + opt.name(peer));
        return;
      }
      draw();
      tone('out');
      c.ringTimer = setTimeout(() => { if (cur === c && c.state === 'calling') { send(c, { t: 'end' }).catch(() => {}); finish(c, 'Tidak dijawab'); } }, RING_FOR);
    }

    // Start (or, if one is already going on, join) a call with everyone in a group.
    async function startGroup(gid, video, listenOnly) {
      if (ongoing(gid)) return joinOngoing(gid);
      const members = (opt.groupMembers(gid) || []).filter((id) => id !== me());
      if (!members.some((id) => opt.online(id))) { opt.toast('Tidak bisa menelpon', 'Belum ada anggota grup yang online.', 'warn'); return; }
      if (!listenOnly && needSecure() && !cur) {
        const v = await askSecure(video, video ? 'Video call grup' : 'Telpon grup', 'Telpon, hanya mendengar');
        if (v === 'secure') { await goSecure({ gcall: gid, v: video ? '1' : '0' }); return; }
        if (v !== 'listen') return;
        listenOnly = true;
      }
      if (cur) { opt.toast('Sedang dalam panggilan', 'Tutup panggilan yang sekarang dulu.', 'warn'); return; }
      if (!listenOnly && !canCapture()) { opt.toast('Belum bisa menelpon dari sini', 'Perangkat ini tidak mengizinkan mikrofon untuk Sapaku.', 'warn'); return; }
      const c = blank({ id: newId(), group: gid, gname: opt.groupName(gid), caller: me(), peer: me(), members, video: !!video, dir: 'out', state: 'calling', listenOnly: !!listenOnly, joined: true });
      cur = c;
      draw();
      if (!listenOnly && !(await takeMic(c))) return;
      if (cur !== c) { stopMedia(c.local); return; }
      countCams(c);
      const rung = members.filter((id) => opt.online(id));
      c.rung = rung;
      await bcast(c, { t: 'ring', video: c.video, ...meta(c) }, rung);
      if (cur !== c) return;
      startBeat(c);
      draw();
      tone('out');
      c.ringTimer = setTimeout(() => {
        if (cur === c && c.state === 'calling' && !c.parts.size) { bcast(c, { t: 'end' }, rung).catch(() => {}); finish(c, 'Tidak ada yang bergabung'); }
      }, RING_FOR);
    }

    function joinOngoing(gid) {
      const o = ongoing(gid);
      if (!o) return;
      if (cur) { opt.toast('Sedang dalam panggilan', 'Tutup panggilan yang sekarang dulu.', 'warn'); return; }
      if (o.parts.size >= MAX_PEOPLE) { opt.toast('Panggilan penuh', `Maksimal ${MAX_PEOPLE} orang.`, 'warn'); return; }
      const caller = [...o.parts][0] || '';
      const c = blank({ id: o.id, group: gid, gname: o.gname || opt.groupName(gid), caller, peer: caller, members: o.members.filter((id) => id !== me()), video: o.video, dir: 'in', state: 'ringing' });
      cur = c;
      draw();
      accept(c);
    }

    // Tell everybody in the group "I am in", and keep telling them every so often.
    function announce(c) {
      for (const id of c.members) c.sentJoin.add(id);
      bcast(c, { t: 'joined', ...meta(c) }).catch(() => {});
    }
    function startBeat(c) {
      clearInterval(c.beat);
      c.beat = setInterval(() => { if (cur === c && c.joined) bcast(c, { t: 'hb', ...meta(c) }).catch(() => {}); }, HB_EVERY);
    }

    async function accept(c, listen) {
      if (!listen && !c.local && needSecure()) {
        const v = await choose(c.video ? 'Video call masuk' : 'Telpon masuk', secureText(c.group ? 'Kamu akan bergabung lagi setelah pindah.' : `Panggilan dari ${esc(opt.name(c.peer))} tetap menunggu selagi pindah.`), [
          { v: 'secure', label: 'Pindah ke mode aman dan angkat', cls: 'pri' },
          { v: 'listen', label: 'Angkat, hanya mendengar' },
          { v: 'cancel', label: 'Kembali', cls: 'ghost' },
        ]);
        if (cur !== c || c.state !== 'ringing') return;
        if (v === 'secure') {
          // One to one: ask the caller to keep ringing while this page moves; the new page answers.
          if (!c.group) send(c, { t: 'hold' }).catch(() => {});
          stopTone();
          clearTimeout(c.ringTimer);
          setState(c, 'moving');
          const params = { answer: c.caller, id: c.id, v: c.video ? '1' : '0' };
          if (c.group) Object.assign(params, { g: c.group, gn: c.gname || '', mem: [me(), ...c.members].join(',') });
          if (!(await goSecure(params)) && cur === c) setState(c, 'ringing');
          return;
        }
        if (v !== 'listen') return;
      }
      stopTone();
      clearTimeout(c.ringTimer);
      setState(c, 'connecting');
      // No offer means the caller already gave up.
      c.ringTimer = setTimeout(() => { if (cur === c && c.state === 'connecting' && !c.parts.size) finish(c, 'Panggilan sudah berakhir'); }, c.group ? 20000 : 15000);
      if (c.local) {
        // Already have the microphone (both called each other at once).
      } else if (listen) {
        // Chosen: listen only.
      } else if (canCapture()) {
        try {
          c.local = await getMedia(c.video, !!c.group);
          if (c.local.noCamera && c.video) opt.toast('Kamera tidak bisa dipakai', 'Kamu tetap bisa bicara dan melihat yang lain.', 'warn');
        } catch (e) {
          opt.toast('Mikrofon tidak bisa dipakai', mediaError(e) + ' Kamu hanya bisa mendengar.', 'warn');
        }
      } else {
        opt.toast('Hanya bisa mendengar', 'Perangkat ini tidak mengizinkan mikrofon untuk Sapaku.', 'warn');
      }
      if (cur !== c) { stopMedia(c.local); return; }
      c.listenOnly = !c.local;
      c.joined = true;
      countCams(c);
      draw();
      if (c.group) { startBeat(c); announce(c); return; }
      try {
        await send(c, { t: 'accept' });
      } catch (_) {
        finish(c, 'Tidak bisa menghubungi ' + opt.name(c.peer));
      }
    }

    // Tell everyone this call may still ring for that I am gone.
    function endAll(c) {
      if (c.group) bcast(c, { t: 'end' }).catch(() => {});
      else send(c, { t: 'end' }).catch(() => {});
    }
    function hangUp() {
      const c = cur;
      if (!c) return;
      endAll(c);
      finish(c, c.state === 'calling' ? 'Panggilan dibatalkan' : null);
    }

    function finish(c, text, quiet) {
      if (cur !== c) return;
      stopTone();
      clearTimeout(c.ringTimer);
      clearInterval(c.tick);
      clearInterval(c.beat);
      clearInterval(c.speakTimer);
      for (const P of c.parts.values()) { clearTimeout(P.lostTimer); try { P.pc.close(); } catch (_) {} }
      const had = c.parts.size;
      c.parts.clear();
      if (c.screen) { const sc = c.screen; c.screen = null; sc.getTracks().forEach((x) => { x.onended = null; x.stop(); }); dropNative(sc); }
      stopMedia(c.local);
      if (c.group) ongLeave(c.id, me());
      const dur = c.started ? mmss(Date.now() - c.started) : '';
      c.endText = text || (dur ? 'Selesai · ' + dur : 'Panggilan berakhir');
      c.state = 'ended';
      draw();
      const el = document.getElementById('skCall');
      if (el) {
        el.querySelectorAll('video,audio').forEach((m) => { m.srcObject = null; });
        el.classList.remove('has-stage', 'sharing');
      }
      void had;
      if (c.mini || quiet) { cur = null; removeScreen(); if (!quiet) opt.toast(title(c), c.endText, 'info'); return; }
      setTimeout(() => { if (cur === c) { cur = null; removeScreen(); } }, 1600);
    }
    function removeScreen() { const el = document.getElementById('skCall'); if (el) el.remove(); }

    function parse(data) {
      let m;
      try { m = typeof data === 'string' ? JSON.parse(data) : data; } catch (_) { return null; }
      if (!m || typeof m.t !== 'string' || typeof m.call !== 'string') return null;
      return m;
    }
    const missed = (from) => {
      opt.toast('Panggilan tak terjawab', `${opt.name(from)} menelpon kamu.`, 'warn');
      opt.notify && opt.notify('Panggilan tak terjawab', `${opt.name(from)} menelpon kamu.`);
    };

    async function onSignal(from, data) {
      const m = parse(data);
      if (!m) return;
      if (m.g && (m.t === 'ring' || m.t === 'joined' || m.t === 'hb')) ongNote(m, from);
      if (m.t === 'end') ongLeave(m.call, from);
      if (m.t === 'ring') return onRing(from, m);
      const c = cur;
      if (!c || c.id !== m.call) return;
      if (c.group ? !c.members.includes(from) : c.peer !== from) return;
      try {
        switch (m.t) {
          case 'accept': {
            // One to one: the callee answered, so the caller sends the first offer. (A group member
            // on an older version also answers this way.)
            if (c.dir !== 'out' || (c.state !== 'calling' && !c.group)) return;
            if (c.parts.has(from)) return;
            stopTone();
            clearTimeout(c.ringTimer);
            if (c.state === 'calling') setState(c, 'connecting');
            makeP(c, from, true);
            applyQuality(c);
            draw();
            break;
          }
          case 'joined': {
            if (!c.group || !c.joined || c.parts.has(from)) return;
            if (c.parts.size + 1 >= MAX_PEOPLE) { sendTo(c, from, { t: 'full' }).catch(() => {}); return; }
            stopTone();
            clearTimeout(c.ringTimer);
            if (!c.sentJoin.has(from)) { c.sentJoin.add(from); sendTo(c, from, { t: 'joined', ...meta(c) }).catch(() => {}); }
            if (c.state === 'calling') setState(c, 'connecting');
            if (me() < from) { makeP(c, from, true); applyQuality(c); }
            draw();
            break;
          }
          case 'offer': {
            if (!c.joined || typeof m.sdp !== 'string') return;
            let P = c.parts.get(from);
            if (!P) {
              if (c.group && c.parts.size + 1 >= MAX_PEOPLE) { sendTo(c, from, { t: 'full' }).catch(() => {}); return; }
              if (!c.group && c.dir !== 'in') return;
              P = makeP(c, from, false);
              stopTone();
              clearTimeout(c.ringTimer);
              if (c.state === 'calling') setState(c, 'connecting');
            }
            await onOffer(c, P, m.sdp);
            break;
          }
          case 'answer': {
            const P = c.parts.get(from);
            if (!P || typeof m.sdp !== 'string' || P.pc.signalingState !== 'have-local-offer') return;
            await P.pc.setRemoteDescription({ type: 'answer', sdp: m.sdp });
            P.go = true;
            break;
          }
          case 'share': {
            const P = c.parts.get(from);
            if (!P) return;
            if (m.on && typeof m.sid === 'string') P.screenSid = m.sid;
            else { P.screenSid = null; P.screen = null; }
            draw();
            break;
          }
          case 'reject':
          case 'busy': {
            const why = m.t === 'reject' ? `${opt.name(from)} menolak panggilan` : `${opt.name(from)} sedang dalam panggilan lain`;
            if (!c.group) { finish(c, why); break; }
            c.declined.add(from);
            if (c.state === 'calling' && !c.parts.size && c.rung && c.rung.every((id) => c.declined.has(id))) { clearTimeout(c.ringTimer); finish(c, 'Tidak ada yang bisa bergabung'); }
            break;
          }
          case 'full':
            opt.toast('Panggilan penuh', `${opt.name(from)} tidak bisa menerima lagi (maksimal ${MAX_PEOPLE} orang).`, 'warn');
            break;
          case 'end': {
            if (!c.group) {
              if (c.state === 'ringing') { finish(c, '', true); missed(from); } else finish(c, null);
              break;
            }
            c.declined.delete(from);
            if (c.state === 'ringing') {
              // The caller hung up but others are still in: keep ringing for them.
              const o = ongByCall(c.id);
              if (from === c.caller && !(o && [...o.parts].some((x) => x !== from && x !== me()))) { finish(c, '', true); missed(from); }
              break;
            }
            dropP(c, from);
            break;
          }
          case 'hold':
            if (!c.group && c.dir === 'out' && c.state === 'calling') {
              clearTimeout(c.ringTimer);
              c.ringTimer = setTimeout(() => { if (cur === c && c.state === 'calling') { send(c, { t: 'end' }).catch(() => {}); finish(c, 'Tidak dijawab'); } }, 90000);
            }
            break;
          case 'ringing':
            if (!c.group && c.dir === 'out' && c.state === 'calling') { c.rung = true; draw(); }
            break;
        }
      } catch (e) {
        const P = c.parts.get(from);
        if (c.group && P) lose(c, P, 'Panggilan gagal: ' + (e && e.message ? e.message : e));
        else { endAll(c); finish(c, 'Panggilan gagal: ' + (e && e.message ? e.message : e)); }
      }
    }

    function onRing(from, m) {
      const c = cur;
      const group = typeof m.g === 'string' && m.g ? m.g : null;
      if (c && c.id === m.call) return;
      if (c && c.state !== 'ended') {
        // Both called each other at the same moment (one to one): keep the call with the smaller id.
        if (!group && !c.group && c.peer === from && c.dir === 'out' && c.state === 'calling') {
          if (m.call > c.id) return; // ours wins; they drop theirs when our ring arrives
          send(c, { t: 'end' }).catch(() => {});
          clearTimeout(c.ringTimer);
          stopTone();
          const n = blank({ id: m.call, peer: from, caller: from, members: [from], video: !!m.video || c.video, dir: 'in', state: 'ringing', local: c.local });
          cur = n;
          draw();
          accept(n);
          return;
        }
        opt.send(from, { t: 'busy', call: m.call }).catch(() => {});
        opt.notify && opt.notify('Panggilan tak terjawab', `${opt.name(from)} menelpon saat kamu sedang dalam panggilan.`);
        return;
      }
      if (c) { cur = null; removeScreen(); }
      const members = group ? (Array.isArray(m.mem) ? m.mem.filter((x) => typeof x === 'string' && x !== me()) : [from]) : [from];
      if (group && !members.includes(from)) members.push(from);
      const n = blank({ id: m.call, peer: from, caller: from, group, gname: group ? m.gn || opt.groupName?.(group) || '' : '', members, video: !!m.video, dir: 'in', state: 'ringing' });
      cur = n;
      draw();
      tone('in');
      opt.send(from, { t: 'ringing', call: m.call }).catch(() => {});
      const what = group ? `${title(n)} · ${m.video ? 'video call' : 'telpon'} grup` : m.video ? 'Video call masuk…' : 'Telpon masuk…';
      opt.notify && opt.notify(opt.name(from), what);
      n.ringTimer = setTimeout(() => {
        if (cur === n && n.state === 'ringing') {
          finish(n, 'Tidak terjawab', true);
          opt.toast('Panggilan tak terjawab', `${group ? title(n) : opt.name(from)} menelpon kamu.`, 'warn');
        }
      }, RING_FOR + 2000);
    }

    // Tell the others when this page goes away mid-call.
    window.addEventListener('pagehide', () => { if (!leaving && cur && cur.state !== 'ended') endAll(cur); });

    // On the secure page after a move: place the call, or answer the one that was ringing.
    async function resume(params) {
      const p = new URLSearchParams(params);
      const video = p.get('v') === '1';
      if (p.get('call')) return start(p.get('call'), video);
      if (p.get('gcall')) return startGroup(p.get('gcall'), video);
      const peer = p.get('answer'), id = p.get('id');
      if (!peer || !id || cur) return;
      const g = p.get('g');
      const members = g ? (p.get('mem') || '').split(',').filter((x) => x && x !== me()) : [peer];
      const c = blank({ id, peer, caller: peer, group: g || null, gname: p.get('gn') || '', members, video, dir: 'in', state: 'ringing' });
      cur = c;
      draw();
      accept(c);
    }

    // A contact went offline: stop ringing for them.
    function peerChanged(p) {
      if (!cur || p.online) return;
      if (!cur.group && cur.peer === p.id && (cur.state === 'calling' || cur.state === 'ringing')) {
        finish(cur, `${opt.name(p.id)} offline`, cur.state === 'ringing');
      }
    }

    return {
      start,
      startGroup,
      joinOngoing,
      ongoing,
      onSignal,
      resume,
      peerChanged,
      hangUp,
      active: () => !!cur,
      icons: IC,
      // Buttons for a chat header: telpon and video call. For a group (`gid`) with a call going
      // on, a "Gabung" button instead.
      buttons: (cls, gid) => {
        if (gid && ongoing(gid)) return `<button class="sk-joinbtn" data-join="${esc(gid)}" title="Gabung panggilan grup">Gabung panggilan</button>`;
        return `<button class="${cls} sk-callbtn" data-call="voice" aria-label="Telpon" title="Telpon">${IC.phone}</button><button class="${cls} sk-callbtn" data-call="video" aria-label="Video call" title="Video call">${IC.video}</button>`;
      },
    };
  }

  window.SapakuCall = SapakuCall;
})();
