// Sapaku calls: voice and video calls straight between two devices on the LAN (WebRTC).
// Shared by the app (Mac, Windows, Android) and Sapaku Web (phones in a browser).
//
// Signaling (ring, answer, hang up, the WebRTC offer/answer) travels as small JSON
// messages over Sapaku's existing encrypted connection. Sound and video go directly
// between the two devices over Wi-Fi/LAN; there is no server on the internet and no
// STUN/TURN, only the devices' own LAN addresses.
//
// Messages (all carry `call`, a random id chosen by the caller):
//   ring {video}  caller -> callee     accept   callee -> caller (callee has the media ready)
//   offer {sdp}   caller -> callee     answer {sdp}  callee -> caller
//   reject        callee -> caller     busy     callee -> caller (already in a call)
//   end           either side, any time
(function () {
  'use strict';

  const RING_FOR = 40000; // ms before an unanswered call gives up
  const LOST_FOR = 10000; // ms of "disconnected" before a live call is dropped
  const ICE_WAIT = 2500; // ms to collect LAN candidates (no STUN, so it is fast)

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
  };

  const CSS = `
.sk-call{position:fixed;inset:0;z-index:9000;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:10px;background:radial-gradient(120% 90% at 50% 0%,#134E4A 0%,#0B1215 60%,#07090B 100%);color:#F1F5F9;font-family:inherit;padding:calc(env(safe-area-inset-top,0px) + 24px) 20px calc(env(safe-area-inset-bottom,0px) + 28px);animation:skIn .3s cubic-bezier(.2,.8,.2,1) both;-webkit-user-select:none;user-select:none}
@keyframes skIn{from{opacity:0;transform:scale(1.03)}to{opacity:1;transform:none}}
.sk-call .sk-rv{position:absolute;inset:0;width:100%;height:100%;object-fit:cover;background:#000;display:none}
.sk-call.has-rv .sk-rv{display:block}
.sk-call .sk-lv{position:absolute;right:16px;top:calc(env(safe-area-inset-top,0px) + 16px);width:min(26vw,200px);aspect-ratio:3/4;object-fit:cover;border-radius:16px;background:#111;box-shadow:0 8px 30px rgba(0,0,0,.5);transform:scaleX(-1);display:none;z-index:2}
.sk-call.has-lv .sk-lv{display:block}
.sk-call .sk-lv.back{transform:none}
.sk-call .sk-who{position:relative;z-index:1;display:flex;flex-direction:column;align-items:center;gap:14px;text-align:center;transition:opacity .3s}
.sk-call.has-rv .sk-who{position:absolute;top:calc(env(safe-area-inset-top,0px) + 20px);left:20px;flex-direction:row;gap:12px;text-align:left;padding:8px 14px 8px 8px;border-radius:18px;background:rgba(0,0,0,.35);-webkit-backdrop-filter:blur(12px);backdrop-filter:blur(12px)}
.sk-call .sk-av{width:112px;height:112px;border-radius:36px;display:flex;align-items:center;justify-content:center;font-size:38px;font-weight:800;color:#fff;overflow:hidden;position:relative}
.sk-call .sk-av .av{width:100%!important;height:100%!important;border-radius:inherit!important;font-size:inherit!important}
.sk-call .sk-av .av .dot{display:none}
.sk-call.has-rv .sk-av{width:40px;height:40px;border-radius:13px;font-size:15px}
.sk-call.ringing .sk-av::after{content:'';position:absolute;inset:-8px;border-radius:44px;border:3px solid rgba(45,212,191,.6);animation:skPulse 1.6s ease-out infinite}
@keyframes skPulse{from{transform:scale(.9);opacity:1}to{transform:scale(1.35);opacity:0}}
.sk-call .sk-nm{font-size:26px;font-weight:800;letter-spacing:-.01em}
.sk-call.has-rv .sk-nm{font-size:15px}
.sk-call .sk-st{font-size:15px;color:#A7B4C4;font-variant-numeric:tabular-nums}
.sk-call.has-rv .sk-st{font-size:12.5px}
.sk-call .sk-acts{position:absolute;left:0;right:0;bottom:calc(env(safe-area-inset-bottom,0px) + 34px);z-index:3;display:flex;justify-content:center;gap:22px}
.sk-call .sk-b{display:flex;flex-direction:column;align-items:center;gap:8px;font-size:12.5px;font-weight:600;color:#CBD5E1;background:none;border:0;cursor:pointer;font-family:inherit}
.sk-call .sk-b i{width:62px;height:62px;border-radius:50%;display:flex;align-items:center;justify-content:center;background:rgba(255,255,255,.14);-webkit-backdrop-filter:blur(10px);backdrop-filter:blur(10px);transition:transform .15s,background-color .2s}
.sk-call .sk-b:active i{transform:scale(.9)}
.sk-call .sk-b.on i{background:#F1F5F9;color:#0F172A}
.sk-call .sk-b.red i{background:#E11D48;color:#fff}
.sk-call .sk-b.green i{background:#10B981;color:#fff;animation:skNudge 1.4s ease-in-out infinite}
@keyframes skNudge{0%,100%{transform:none}10%{transform:rotate(-12deg)}20%{transform:rotate(12deg)}30%{transform:none}}
.sk-call .sk-b svg{width:27px;height:27px;fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}
.sk-call .sk-min{position:absolute;left:16px;top:calc(env(safe-area-inset-top,0px) + 16px);z-index:3;width:40px;height:40px;border-radius:13px;border:0;background:rgba(255,255,255,.12);color:#F1F5F9;display:flex;align-items:center;justify-content:center;cursor:pointer}
.sk-call.has-rv .sk-min{left:auto;right:calc(min(26vw,200px) + 28px)}
.sk-call .sk-min svg{width:20px;height:20px;fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}
.sk-call.mini{inset:auto;right:16px;bottom:calc(env(safe-area-inset-bottom,0px) + 16px);width:auto;height:auto;flex-direction:row;padding:8px 8px 8px 10px;border-radius:20px;gap:10px;box-shadow:0 12px 40px rgba(0,0,0,.4);animation:none;cursor:pointer}
.sk-call.mini .sk-rv,.sk-call.mini .sk-lv,.sk-call.mini .sk-min{display:none!important}
.sk-call.mini .sk-who{position:static;flex-direction:row;gap:10px;text-align:left;padding:0;background:none;backdrop-filter:none;-webkit-backdrop-filter:none}
.sk-call.mini .sk-av{width:36px;height:36px;border-radius:12px;font-size:14px}
.sk-call.mini .sk-av::after{display:none}
.sk-call.mini .sk-nm{font-size:14px}.sk-call.mini .sk-st{font-size:12px}
.sk-call.mini .sk-acts{position:static;gap:8px}
.sk-call.mini .sk-b span,.sk-call.mini .sk-b:not(.red){display:none}
.sk-call.mini .sk-b i{width:40px;height:40px}
.sk-call.mini .sk-b svg{width:20px;height:20px}
.sk-sheet{position:fixed;inset:0;z-index:9100;display:flex;align-items:flex-end;justify-content:center;background:rgba(2,6,23,.55);animation:skIn .2s both;padding:16px 12px calc(env(safe-area-inset-bottom,0px) + 12px)}
.sk-sheet .sk-box{width:100%;max-width:440px;border-radius:24px;background:#13161A;color:#F1F5F9;padding:22px 20px 16px;box-shadow:0 20px 60px rgba(0,0,0,.5);font-family:inherit}
.sk-sheet h3{margin:0 0 8px;font-size:19px;font-weight:800}
.sk-sheet p{margin:0 0 10px;font-size:14.5px;line-height:1.5;color:#AEB8C6}.sk-sheet p b{color:#F1F5F9}
.sk-sheet .sk-steps{margin:4px 0 14px;padding:12px 14px;border-radius:14px;background:#1B1F25;font-size:13.5px;line-height:1.55;color:#CBD5E1}
.sk-sheet .sk-opts{display:flex;flex-direction:column;gap:8px;margin-top:6px}
.sk-sheet .sk-opts button{height:50px;border-radius:15px;border:0;font:700 15.5px inherit;font-family:inherit;cursor:pointer;background:#1F242B;color:#F1F5F9}
.sk-sheet .sk-opts button.pri{background:#2DD4BF;color:#042F2E}
.sk-sheet .sk-opts button.ghost{background:transparent;color:#8E9AAB;height:42px}
@media (max-width:520px){.sk-call .sk-acts{gap:14px}.sk-call .sk-b i{width:58px;height:58px}}
.sk-callbtn svg{fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}
`;

  function SapakuCall(opt) {
    // opt.send(peer, obj) -> Promise   opt.name(id) -> string   opt.avatar(id) -> html
    // opt.online(id) -> bool   opt.toast(title, body, kind)   opt.notify(title, body)
    const style = document.createElement('style');
    style.textContent = CSS;
    document.head.appendChild(style);

    let cur = null; // the one call in progress
    const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
    const newId = () => (crypto.randomUUID ? crypto.randomUUID() : Date.now().toString(36) + Math.random().toString(36).slice(2));
    const mmss = (ms) => { const s = Math.floor(ms / 1000); const h = Math.floor(s / 3600); const m = Math.floor(s / 60) % 60; const p = (n) => String(n).padStart(2, '0'); return (h ? h + ':' + p(m) : m) + ':' + p(s % 60); };
    const kindName = (c) => (c.video ? 'video call' : 'telpon');
    const canCapture = () => !!(navigator.mediaDevices && navigator.mediaDevices.getUserMedia && window.RTCPeerConnection);

    function send(c, obj) {
      return Promise.resolve().then(() => opt.send(c.peer, { ...obj, call: c.id }));
    }

    // ---------- media ----------
    async function getMedia(video) {
      const audio = { echoCancellation: true, noiseSuppression: true, autoGainControl: true };
      const v = video ? { facingMode: 'user', width: { ideal: 1280 }, height: { ideal: 720 }, frameRate: { ideal: 30 } } : false;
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

    // ---------- screen ----------
    function draw() {
      const c = cur;
      if (!c) return;
      let el = document.getElementById('skCall');
      if (!el) {
        el = document.createElement('div');
        el.id = 'skCall';
        el.className = 'sk-call';
        el.setAttribute('role', 'dialog');
        el.setAttribute('aria-modal', 'true');
        el.innerHTML = `<video class="sk-rv" playsinline autoplay></video><video class="sk-lv" playsinline autoplay muted></video><audio class="sk-ra" autoplay></audio>
<button class="sk-min" aria-label="Perkecil" title="Perkecil">${IC.small}</button>
<div class="sk-who"><div class="sk-av"></div><div><div class="sk-nm"></div><div class="sk-st" aria-live="polite"></div></div></div>
<div class="sk-acts"></div>`;
        document.body.appendChild(el);
        el.querySelector('.sk-min').onclick = (e) => { e.stopPropagation(); c.mini = true; draw(); };
        el.onclick = (e) => { if (cur && cur.mini && !e.target.closest('.sk-b')) { cur.mini = false; draw(); } };
        el.querySelector('.sk-acts').onclick = onButton;
      }
      el.classList.toggle('ringing', c.state === 'ringing' || c.state === 'calling');
      el.classList.toggle('mini', !!c.mini);
      el.classList.toggle('has-rv', !!c.remoteVideo);
      el.classList.toggle('has-lv', !!(c.local && c.local.getVideoTracks().some((t) => t.enabled && t.readyState === 'live')));
      el.querySelector('.sk-min').hidden = c.state === 'ringing';
      el.querySelector('.sk-av').innerHTML = opt.avatar(c.peer);
      el.querySelector('.sk-nm').textContent = opt.name(c.peer);
      el.querySelector('.sk-st').textContent = statusText(c);
      const b = (act, icon, label, cls = '') => `<button class="sk-b ${cls}" data-act="${act}"><i>${icon}</i><span>${esc(label)}</span></button>`;
      let h = '';
      if (c.state === 'ringing') {
        h = b('reject', IC.hang, 'Tolak', 'red') + b('accept', c.video ? IC.video : IC.phone, 'Angkat', 'green');
      } else if (c.state === 'moving') {
        h = '';
      } else if (c.state === 'ended') {
        h = '';
      } else {
        h = !c.local && needSecure() ? b('usemic', IC.mic, 'Pakai mic') : c.local ? b('mute', c.muted ? IC.micOff : IC.mic, c.muted ? 'Suara mati' : 'Bisukan', c.muted ? 'on' : '') : '';
        if (c.video && c.local && c.local.getVideoTracks().length) {
          h += b('cam', c.camOff ? IC.videoOff : IC.video, c.camOff ? 'Kamera mati' : 'Kamera', c.camOff ? 'on' : '');
          if (c.cams > 1) h += b('flip', IC.flip, 'Balik');
        }
        h += b('end', IC.hang, c.state === 'calling' ? 'Batal' : 'Tutup', 'red');
      }
      const acts = el.querySelector('.sk-acts');
      if (acts.dataset.h !== h) { acts.innerHTML = h; acts.dataset.h = h; }
      el.title = c.mini ? 'Buka panggilan' : '';
    }
    function statusText(c) {
      switch (c.state) {
        case 'calling': return c.rung ? 'Berdering…' : 'Memanggil…';
        case 'ringing': return c.video ? 'Video call masuk…' : 'Telpon masuk…';
        case 'connecting': return 'Menyambungkan…';
        case 'live': return mmss(Date.now() - c.started) + (c.listenOnly ? ' · hanya mendengar' : '');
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
    function onButton(e) {
      const btn = e.target.closest('[data-act]');
      if (!btn || !cur) return;
      e.stopPropagation();
      const c = cur;
      switch (btn.dataset.act) {
        case 'accept': accept(c); break;
        case 'reject': send(c, { t: 'reject' }).catch(() => {}); finish(c, 'Panggilan ditolak', true); break;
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
        case 'usemic':
          choose('Pakai mic', secureText(`Panggilan ini akan disambung ulang, dan ${esc(opt.name(c.peer))} perlu mengangkat lagi.`), [
            { v: 'secure', label: 'Pindah ke mode aman', cls: 'pri' },
            { v: 'cancel', label: 'Tetap mendengar saja', cls: 'ghost' },
          ]).then((v) => {
            if (v !== 'secure' || cur !== c) return;
            send(c, { t: 'end' }).catch(() => {});
            goSecure({ call: c.peer, v: c.video ? '1' : '0' });
          });
          break;
      }
    }

    // ---------- connection ----------
    function makePc(c) {
      const pc = new RTCPeerConnection({ iceServers: [], bundlePolicy: 'max-bundle' });
      c.pc = pc;
      const remote = new MediaStream();
      pc.ontrack = (e) => {
        remote.addTrack(e.track);
        const el = document.getElementById('skCall');
        if (!el) return;
        const a = el.querySelector('.sk-ra'), v = el.querySelector('.sk-rv');
        if (e.track.kind === 'video') {
          v.srcObject = remote;
          v.play().catch(() => {});
          const show = () => { if (cur === c) { c.remoteVideo = !e.track.muted && e.track.readyState === 'live'; draw(); } };
          e.track.onunmute = show; e.track.onmute = show; e.track.onended = show;
          show();
        }
        // The <audio> plays the sound even when video is hidden or minimised.
        a.srcObject = remote;
        a.play().catch(() => {});
      };
      pc.onconnectionstatechange = () => {
        if (cur !== c) return;
        const s = pc.connectionState;
        if (s === 'connected') { clearTimeout(c.lostTimer); setState(c, 'live'); }
        else if (s === 'disconnected') {
          if (c.state === 'live') setState(c, 'lost');
          clearTimeout(c.lostTimer);
          c.lostTimer = setTimeout(() => { if (cur === c && pc.connectionState !== 'connected') { send(c, { t: 'end' }).catch(() => {}); finish(c, 'Sambungan terputus'); } }, LOST_FOR);
        } else if (s === 'failed') { send(c, { t: 'end' }).catch(() => {}); finish(c, 'Sambungan gagal. Pastikan kedua perangkat di Wi-Fi/LAN yang sama.'); }
      };
      if (c.local) for (const t of c.local.getTracks()) pc.addTrack(t, c.local);
      // Receive sound (and video for a video call) even when we have nothing to send.
      if (!c.local || !c.local.getAudioTracks().length) pc.addTransceiver('audio', { direction: 'recvonly' });
      if (c.video && (!c.local || !c.local.getVideoTracks().length)) pc.addTransceiver('video', { direction: 'recvonly' });
      return pc;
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
    async function sendOffer(c) {
      const pc = makePc(c);
      await pc.setLocalDescription(await pc.createOffer());
      await gathered(pc);
      if (cur !== c) return;
      await send(c, { t: 'offer', sdp: pc.localDescription.sdp });
    }
    async function onOffer(c, sdp) {
      const pc = makePc(c);
      await pc.setRemoteDescription({ type: 'offer', sdp });
      await pc.setLocalDescription(await pc.createAnswer());
      await gathered(pc);
      if (cur !== c) return;
      await send(c, { t: 'answer', sdp: pc.localDescription.sdp });
    }
    function showLocal(c) {
      const el = document.getElementById('skCall');
      if (!el || !c.local) return;
      const lv = el.querySelector('.sk-lv');
      if (c.local.getVideoTracks().length) { lv.srcObject = c.local; lv.play().catch(() => {}); }
      draw();
    }
    async function countCams(c) {
      try { c.cams = (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.kind === 'videoinput').length; } catch (_) { c.cams = 0; }
      draw();
    }
    async function flipCamera(c) {
      if (!c.local || !c.pc) return;
      c.facing = c.facing === 'environment' ? 'user' : 'environment';
      try {
        const s = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { exact: c.facing } } });
        const nt = s.getVideoTracks()[0];
        const old = c.local.getVideoTracks()[0];
        const sender = c.pc.getSenders().find((x) => x.track && x.track.kind === 'video');
        if (sender) await sender.replaceTrack(nt);
        if (old) { c.local.removeTrack(old); old.stop(); }
        nt.enabled = !c.camOff;
        c.local.addTrack(nt);
        const lv = document.querySelector('#skCall .sk-lv');
        if (lv) lv.classList.toggle('back', c.facing === 'environment');
        showLocal(c);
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
    async function start(peer, video, listenOnly) {
      if (!listenOnly && needSecure() && !cur) {
        if (!opt.online(peer)) { opt.toast('Tidak bisa menelpon', `${opt.name(peer)} sedang offline.`, 'warn'); return; }
        const v = await choose(video ? 'Video call' : 'Telpon', secureText(), [
          { v: 'secure', label: 'Pindah ke mode aman', cls: 'pri' },
          { v: 'listen', label: 'Telpon, hanya mendengar' },
          { v: 'cancel', label: 'Batal', cls: 'ghost' },
        ]);
        if (v === 'secure') { await goSecure({ call: peer, v: video ? '1' : '0' }); return; }
        if (v !== 'listen') return;
        listenOnly = true;
      }
      if (cur) { opt.toast('Sedang dalam panggilan', 'Tutup panggilan yang sekarang dulu.', 'warn'); return; }
      if (!opt.online(peer)) { opt.toast('Tidak bisa menelpon', `${opt.name(peer)} sedang offline.`, 'warn'); return; }
      if (!listenOnly && !canCapture()) { opt.toast('Belum bisa menelpon dari sini', 'Perangkat ini tidak mengizinkan mikrofon untuk Sapaku.', 'warn'); return; }
      const c = { id: newId(), peer, video: !!video, dir: 'out', state: 'calling', listenOnly: !!listenOnly };
      cur = c;
      draw();
      if (!listenOnly) {
        try {
          c.local = await getMedia(c.video);
        } catch (e) {
          if (cur === c) { cur = null; removeScreen(); }
          opt.toast('Tidak bisa menelpon', mediaError(e), 'bad');
          return;
        }
      }
      if (cur !== c) { stopMedia(c.local); return; }
      if (c.local && c.local.noCamera) opt.toast('Kamera tidak bisa dipakai', 'Panggilan tetap jalan dengan suara saja.', 'warn');
      showLocal(c);
      countCams(c);
      try {
        await send(c, { t: 'ring', video: c.video });
      } catch (e) {
        finish(c, 'Tidak bisa menghubungi ' + opt.name(peer));
        return;
      }
      tone('out');
      c.ringTimer = setTimeout(() => { if (cur === c && c.state === 'calling') { send(c, { t: 'end' }).catch(() => {}); finish(c, 'Tidak dijawab'); } }, RING_FOR);
    }

    async function accept(c, listen) {
      if (!listen && !c.local && needSecure()) {
        const v = await choose(c.video ? 'Video call masuk' : 'Telpon masuk', secureText(`Panggilan dari ${esc(opt.name(c.peer))} tetap menunggu selagi pindah.`), [
          { v: 'secure', label: 'Pindah ke mode aman dan angkat', cls: 'pri' },
          { v: 'listen', label: 'Angkat, hanya mendengar' },
          { v: 'cancel', label: 'Kembali', cls: 'ghost' },
        ]);
        if (cur !== c || c.state !== 'ringing') return;
        if (v === 'secure') {
          // Ask the caller to keep ringing while this page moves; the new page answers.
          send(c, { t: 'hold' }).catch(() => {});
          stopTone();
          clearTimeout(c.ringTimer);
          setState(c, 'moving');
          if (!(await goSecure({ answer: c.peer, id: c.id, v: c.video ? '1' : '0' })) && cur === c) setState(c, 'ringing');
          return;
        }
        if (v !== 'listen') return;
      }
      stopTone();
      clearTimeout(c.ringTimer);
      setState(c, 'connecting');
      // No offer means the caller already gave up.
      c.ringTimer = setTimeout(() => { if (cur === c && c.state === 'connecting' && !c.pc) finish(c, 'Panggilan sudah berakhir'); }, 15000);
      if (c.local) {
        // Already have the microphone (both called each other at once).
      } else if (listen) {
        // Chosen: listen only.
      } else if (canCapture()) {
        try {
          c.local = await getMedia(c.video);
          if (c.local.noCamera && c.video) opt.toast('Kamera tidak bisa dipakai', 'Kamu tetap bisa bicara dan melihat lawan bicara.', 'warn');
        } catch (e) {
          opt.toast('Mikrofon tidak bisa dipakai', mediaError(e) + ' Kamu hanya bisa mendengar.', 'warn');
        }
      } else {
        opt.toast('Hanya bisa mendengar', 'Perangkat ini tidak mengizinkan mikrofon untuk Sapaku.', 'warn');
      }
      if (cur !== c) { stopMedia(c.local); return; }
      c.listenOnly = !c.local;
      showLocal(c);
      countCams(c);
      try {
        await send(c, { t: 'accept' });
      } catch (_) {
        finish(c, 'Tidak bisa menghubungi ' + opt.name(c.peer));
      }
    }

    function hangUp() {
      const c = cur;
      if (!c) return;
      send(c, { t: 'end' }).catch(() => {});
      finish(c, c.state === 'calling' ? 'Panggilan dibatalkan' : null);
    }

    function finish(c, text, quiet) {
      if (cur !== c) return;
      stopTone();
      clearTimeout(c.ringTimer);
      clearTimeout(c.lostTimer);
      clearInterval(c.tick);
      if (c.pc) try { c.pc.close(); } catch (_) {}
      stopMedia(c.local);
      const dur = c.started ? mmss(Date.now() - c.started) : '';
      c.endText = text || (dur ? 'Selesai · ' + dur : 'Panggilan berakhir');
      c.state = 'ended';
      draw();
      const el = document.getElementById('skCall');
      if (el) {
        el.querySelectorAll('video,audio').forEach((m) => { m.srcObject = null; });
        el.classList.remove('has-rv', 'has-lv');
      }
      if (c.mini || quiet) { cur = null; removeScreen(); if (!quiet) opt.toast(opt.name(c.peer), c.endText, 'info'); return; }
      setTimeout(() => { if (cur === c) { cur = null; removeScreen(); } }, 1600);
    }
    function removeScreen() { const el = document.getElementById('skCall'); if (el) el.remove(); }

    async function onSignal(from, data) {
      let m;
      try { m = typeof data === 'string' ? JSON.parse(data) : data; } catch (_) { return; }
      if (!m || typeof m.t !== 'string' || typeof m.call !== 'string') return;
      const c = cur;
      if (m.t === 'ring') {
        if (c && c.id === m.call) return;
        if (c && c.state !== 'ended') {
          // Both called each other at the same moment: keep the call with the smaller id.
          if (c.peer === from && c.dir === 'out' && c.state === 'calling') {
            if (m.call > c.id) return; // ours wins; they drop theirs when our ring arrives
            send(c, { t: 'end' }).catch(() => {});
            clearTimeout(c.ringTimer);
            stopTone();
            const n = { id: m.call, peer: from, video: !!m.video || c.video, dir: 'in', state: 'ringing', local: c.local };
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
        const n = { id: m.call, peer: from, video: !!m.video, dir: 'in', state: 'ringing' };
        cur = n;
        draw();
        tone('in');
        opt.send(from, { t: 'ringing', call: m.call }).catch(() => {});
        opt.notify && opt.notify(opt.name(from), m.video ? 'Video call masuk…' : 'Telpon masuk…');
        n.ringTimer = setTimeout(() => {
          if (cur === n && n.state === 'ringing') {
            finish(n, 'Tidak terjawab', true);
            opt.toast('Panggilan tak terjawab', `${opt.name(from)} menelpon kamu.`, 'warn');
          }
        }, RING_FOR + 2000);
        return;
      }
      if (!c || c.id !== m.call || c.peer !== from) return;
      try {
        switch (m.t) {
          case 'accept':
            if (c.dir !== 'out' || c.state !== 'calling') return;
            stopTone();
            clearTimeout(c.ringTimer);
            setState(c, 'connecting');
            await sendOffer(c);
            break;
          case 'offer':
            if (c.dir !== 'in' || c.pc || typeof m.sdp !== 'string') return;
            await onOffer(c, m.sdp);
            break;
          case 'answer':
            if (c.dir !== 'out' || !c.pc || typeof m.sdp !== 'string') return;
            await c.pc.setRemoteDescription({ type: 'answer', sdp: m.sdp });
            break;
          case 'reject':
            finish(c, `${opt.name(from)} menolak panggilan`);
            break;
          case 'busy':
            finish(c, `${opt.name(from)} sedang dalam panggilan lain`);
            break;
          case 'end':
            if (c.state === 'ringing') {
              finish(c, '', true);
              opt.toast('Panggilan tak terjawab', `${opt.name(from)} menelpon kamu.`, 'warn');
              opt.notify && opt.notify('Panggilan tak terjawab', `${opt.name(from)} menelpon kamu.`);
            } else finish(c, null);
            break;
          case 'hold':
            if (c.dir === 'out' && c.state === 'calling') {
              clearTimeout(c.ringTimer);
              c.ringTimer = setTimeout(() => { if (cur === c && c.state === 'calling') { send(c, { t: 'end' }).catch(() => {}); finish(c, 'Tidak dijawab'); } }, 90000);
            }
            break;
          case 'ringing':
            if (c.dir === 'out' && c.state === 'calling') { c.rung = true; draw(); }
            break;
        }
      } catch (e) {
        send(c, { t: 'end' }).catch(() => {});
        finish(c, 'Panggilan gagal: ' + (e && e.message ? e.message : e));
      }
    }

    // Tell the other side when this page goes away mid-call.
    window.addEventListener('pagehide', () => { if (!leaving && cur && cur.state !== 'ended') send(cur, { t: 'end' }).catch(() => {}); });

    // On the secure page after a move: place the call, or answer the one that was ringing.
    async function resume(params) {
      const p = new URLSearchParams(params);
      const video = p.get('v') === '1';
      if (p.get('call')) return start(p.get('call'), video);
      const peer = p.get('answer'), id = p.get('id');
      if (!peer || !id || cur) return;
      const c = { id, peer, video, dir: 'in', state: 'ringing' };
      cur = c;
      draw();
      accept(c);
    }

    // A contact went offline: stop ringing for them.
    function peerChanged(p) {
      if (cur && cur.peer === p.id && !p.online && (cur.state === 'calling' || cur.state === 'ringing')) {
        finish(cur, `${opt.name(p.id)} offline`, cur.state === 'ringing');
      }
    }

    return {
      start,
      onSignal,
      resume,
      peerChanged,
      hangUp,
      active: () => !!cur,
      icons: IC,
      // Buttons for a chat header: telpon and video call.
      buttons: (cls) => `<button class="${cls} sk-callbtn" data-call="voice" aria-label="Telpon" title="Telpon">${IC.phone}</button><button class="${cls} sk-callbtn" data-call="video" aria-label="Video call" title="Video call">${IC.video}</button>`,
    };
  }

  window.SapakuCall = SapakuCall;
})();
