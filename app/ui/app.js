// Sapaku UI: plain JS talking to the Rust core through Tauri commands and events.
const APP_NAME = 'Sapaku';
const T = window.__TAURI__;
const invoke = T.core.invoke;
const $ = (s) => document.querySelector(s);
const PUBLIC = 'public';
// Phones get a one-column layout: list, then chat full screen, with tabs at the bottom.
const MOBILE = /Android|iPhone|iPad/i.test(navigator.userAgent);
if (MOBILE) document.body.classList.add('mobile');
const ICON = {
  check: '<svg viewBox="0 0 24 24"><path d="m5 12 5 5 9-10"/></svg>',
  x: '<svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6 6 18"/></svg>',
  lock: '<svg viewBox="0 0 24 24"><rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/></svg>',
  mega: '<svg viewBox="0 0 24 24" style="stroke:#fff;stroke-width:2.2"><path d="M4 10v4M8 8v8l9 4V4L8 8"/></svg>',
  sun: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>',
  moon: '<svg viewBox="0 0 24 24"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z"/></svg>',
  down: '<svg viewBox="0 0 24 24"><path d="M12 4v11M7 10l5 5 5-5M5 20h14"/></svg>',
  folder: '<svg viewBox="0 0 24 24"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>',
  warn: '<svg viewBox="0 0 24 24"><path d="M12 9v4M12 17h.01M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z"/></svg>',
  back: '<svg viewBox="0 0 24 24"><path d="M15 5l-7 7 7 7"/></svg>',
  share: '<svg viewBox="0 0 24 24"><circle cx="18" cy="5" r="2.5"/><circle cx="6" cy="12" r="2.5"/><circle cx="18" cy="19" r="2.5"/><path d="m8.2 10.8 7.6-4.4M8.2 13.2l7.6 4.4"/></svg>',
  cam: '<svg viewBox="0 0 24 24"><path d="M4 8h3l2-3h6l2 3h3v11H4z"/><circle cx="12" cy="13" r="3.5"/></svg>',
  more: '<svg viewBox="0 0 24 24"><circle cx="12" cy="5" r="1.4"/><circle cx="12" cy="12" r="1.4"/><circle cx="12" cy="19" r="1.4"/></svg>',
  star: '<svg viewBox="0 0 24 24"><path d="m12 3.5 2.6 5.3 5.9.9-4.3 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8-4.3-4.1 5.9-.9z"/></svg>',
  mute: '<svg viewBox="0 0 24 24"><path d="M9 5.5A6 6 0 0 1 18 10v3l2 3H8M6 10v3l-2 3h4M10 20a2 2 0 0 0 4 0M3 3l18 18"/></svg>',
  pen: '<svg viewBox="0 0 24 24"><path d="M4 20h4L19 9l-4-4L4 16zM13.5 6.5l4 4"/></svg>',
  reply: '<svg viewBox="0 0 24 24"><path d="M10 8 5 12l5 4M5 12h9a5 5 0 0 1 5 5v1"/></svg>',
  copy: '<svg viewBox="0 0 24 24"><rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a1 1 0 0 1 1-1h9"/></svg>',
  trash: '<svg viewBox="0 0 24 24"><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/></svg>',
  group: '<svg viewBox="0 0 24 24"><circle cx="9" cy="8" r="3.2"/><path d="M3 19a6 6 0 0 1 12 0M16 4.6a3.2 3.2 0 0 1 0 6.3M18 13.5a6 6 0 0 1 3 5.5"/></svg>',
  plus: '<svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>',
  file: '<svg viewBox="0 0 24 24"><path d="m21 11-8.5 8.5a5.5 5.5 0 0 1-7.8-7.8l8.5-8.5a3.7 3.7 0 0 1 5.2 5.2l-8.5 8.5a1.8 1.8 0 0 1-2.6-2.6L15 6.5"/></svg>',
};
const STATUS_ID = { online: 'Online', busy: 'Sibuk', away: 'Pergi' };
const PALETTE = ['#8B5CF6', '#3B82F6', '#EC4899', '#0EA5E9', '#F97316', '#10B981', '#6366F1', '#E11D48', '#14B8A6', '#A855F7'];
const EXT = { ZIP: ['#E0E7FF', '#4338CA'], RAR: ['#E0E7FF', '#4338CA'], PDF: ['#FEE2E2', '#B91C1C'], PPTX: ['#FFEDD5', '#C2410C'], PPT: ['#FFEDD5', '#C2410C'], XLSX: ['#DCFCE7', '#15803D'], XLS: ['#DCFCE7', '#15803D'], CSV: ['#DCFCE7', '#15803D'], DOCX: ['#DBEAFE', '#1D4ED8'], DOC: ['#DBEAFE', '#1D4ED8'], PNG: ['#E0F2FE', '#0369A1'], JPG: ['#E0F2FE', '#0369A1'], JPEG: ['#E0F2FE', '#0369A1'], MP4: ['#F3E8FF', '#7E22CE'], MOV: ['#F3E8FF', '#7E22CE'] };

const S = {
  me: null,
  peers: new Map(),
  active: PUBLIC,
  view: 'chat',
  msgs: new Map(), // key -> [ChatMessage]
  loaded: new Set(),
  transfers: new Map(),
  unread: new Map(),
  typing: new Map(), // key -> Map(peerId -> timeout)
  rendered: new Set(), // ids already drawn in the timeline (only new ones animate)
  search: '',
  replyTo: null, // { key, id } while answering a message
  found: [], // message search results for the contact list
  theme: localStorage.getItem('theme') || 'system',
  upd: { state: 'none' },
  downloadDir: '',
  prefs: new Map(), // key -> { nick, star, mute } (only on this device)
  sound: localStorage.getItem('sound') !== '0',
  groups: new Map(), // id -> Group (members, name, admin, left)
};
const ANDROID = /Android/i.test(navigator.userAgent);

// ---------- helpers ----------
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const hash = (s) => [...String(s)].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7);
const colorOf = (id) => PALETTE[hash(id) % PALETTE.length];
const initials = (name) => (name || '?').trim().split(/\s+/).slice(0, 2).map((w) => w[0]).join('').toUpperCase() || '?';
const hhmm = (ts) => new Date(ts).toLocaleTimeString('id-ID', { hour: '2-digit', minute: '2-digit' });
const dayLabel = (ts) => {
  const d = new Date(ts), t = new Date();
  const k = (x) => x.toDateString();
  const y = new Date(t); y.setDate(t.getDate() - 1);
  if (k(d) === k(t)) return 'Hari ini';
  if (k(d) === k(y)) return 'Kemarin';
  return d.toLocaleDateString('id-ID', { day: 'numeric', month: 'long', year: d.getFullYear() === t.getFullYear() ? undefined : 'numeric' });
};
const size = (b) => b < 1024 ? b + ' B' : b < 1048576 ? (b / 1024).toFixed(0) + ' KB' : b < 1073741824 ? (b / 1048576).toFixed(1).replace('.', ',') + ' MB' : (b / 1073741824).toFixed(2).replace('.', ',') + ' GB';
const extOf = (name) => { const e = (name.split('.').pop() || '').toUpperCase(); return e && e !== name.toUpperCase() ? e.slice(0, 4) : 'FILE'; };
const peerName = (id) => S.prefs.get(id)?.nick || S.peers.get(id)?.name || 'Tidak dikenal';
const prefOf = (key) => S.prefs.get(key) || { key, nick: null, star: false, mute: false };
// Linked devices: devices with the same account are one person (my own ones are hidden).
const accOf = (id) => S.peers.get(id)?.account || null;
const isOwn = (id) => !!S.me && !!accOf(id) && accOf(id) === S.me.account;
const devicesOf = (id) => { const a = accOf(id); return !a || isOwn(id) ? [id] : [...S.peers.values()].filter((p) => p.account === a).map((p) => p.id); };
const canon = (id) => { const d = devicesOf(id); return d.length > 1 ? d.slice().sort()[0] : id; };
const keyOf = (m) => (m.room === 'public' ? PUBLIC : m.room === 'group' ? 'g:' + m.group : canon(m.peer));
// Group chats use the key "g:<id>"; everything else stays a person's id or PUBLIC.
const isGroup = (key) => typeof key === 'string' && key.startsWith('g:');
const gid = (key) => key.slice(2);
const groupOf = (key) => (isGroup(key) ? S.groups.get(gid(key)) : null);
const groupAv = (sm) => `<span class="av grp${sm ? ' sm' : ''}">${ICON.group}</span>`;
const chatName = (key) => (key === PUBLIC ? 'Ruang Umum' : isGroup(key) ? groupOf(key)?.name || 'Grup' : peerName(key));
// Rooms where several people talk: show who wrote each message.
const isRoom = (key) => key === PUBLIC || isGroup(key);
const photoOf = (id) => (S.me && id === S.me.id ? S.me.photo : S.peers.get(id)?.photo) || '';
const avatar = (id, name, st, sm) => {
  const ph = photoOf(id);
  return `<span class="av${sm ? ' sm' : ''}${ph ? ' ph' : ''}" style="background:${colorOf(id)}${ph ? ` center/cover no-repeat url(${ph})` : ''}">${ph ? '' : esc(initials(name))}${st ? `<span class="dot ${st}"></span>` : ''}</span>`;
};
const anyOnline = (id) => devicesOf(id).some((d) => S.peers.get(d)?.online);
const peerSt = (p) => (anyOnline(p.id) ? p.status : 'offline');
const err = (e) => toast('Gagal', String(e), 'bad');

// ---------- calls (telpon & video call, see call.js) ----------
const calls = window.SapakuCall({
  send: (peer, obj) => invoke('send_signal', { peer, data: JSON.stringify(obj) }),
  name: (id) => peerName(id),
  avatar: (id) => avatar(id, peerName(id)),
  online: (id) => anyOnline(id),
  self: () => S.me?.id || '',
  // Android: the web view cannot capture the screen, the app does it (SapakuPlugin.kt).
  nativeShare: ANDROID ? { start: () => invoke('mobile', { cmd: 'startScreenShare' }), stop: () => invoke('mobile', { cmd: 'stopScreenShare' }) } : null,
  groupMembers: (gid) => S.groups.get(gid)?.members || [],
  groupName: (gid) => S.groups.get(gid)?.name || 'Grup',
  // A group call started or ended: show or hide "Gabung panggilan" in that group's header.
  ongoingChanged: (gid) => { if (S.active === 'g:' + gid) renderHead(); },
  toast: (title, body, kind) => toast(title, body, kind === 'info' ? 'ok' : kind),
  notify: (title, body) => { if (!ANDROID) { chime(); notify(title, body); } },
});

// ---------- theme ----------
const mq = matchMedia('(prefers-color-scheme: dark)');
function applyTheme() {
  const dark = S.theme === 'dark' || (S.theme === 'system' && mq.matches);
  document.documentElement.classList.toggle('dark', dark);
  $('#themeBtn').innerHTML = dark ? ICON.sun : ICON.moon;
  $('#themeBtn').title = dark ? 'Mode terang' : 'Mode gelap';
  if (MOBILE) invoke('set_bar_theme', { dark }).catch(() => {});
}
mq.addEventListener('change', applyTheme);
$('#themeBtn').onclick = () => {
  const dark = document.documentElement.classList.contains('dark');
  S.theme = dark ? 'light' : 'dark';
  localStorage.setItem('theme', S.theme);
  applyTheme();
  if (S.view === 'settings') renderSettings();
};

// ---------- toasts & notifications ----------
function toast(title, body, kind = 'ok') {
  const bg = kind === 'bad' ? '#DC2626' : kind === 'warn' ? '#D97706' : kind === 'info' ? 'var(--btn)' : '#16A34A';
  const ic = kind === 'bad' ? ICON.x : kind === 'warn' ? ICON.warn : kind === 'info' ? ICON.down : ICON.check;
  const el = document.createElement('div');
  el.className = 'toast';
  el.setAttribute('role', 'status');
  el.innerHTML = `<div class="ti" style="background:${bg}">${ic}</div><div class="meta"><span class="ct">${esc(title)}</span><span class="cs">${esc(body)}</span></div>`;
  $('#toasts').prepend(el);
  setTimeout(() => { el.classList.add('out'); setTimeout(() => el.remove(), 300); }, 4200);
}
let notifyOk = null;
async function notifyPermission() {
  try {
    if (notifyOk === null) {
      notifyOk = await T.notification.isPermissionGranted();
      if (!notifyOk) notifyOk = (await T.notification.requestPermission()) === 'granted';
    }
  } catch (_) { notifyOk = false; }
  return notifyOk;
}
// Desktop: system notification without its own sound (Sapaku plays its chime instead).
// Android posts notifications from the native side, so the page never does.
async function notify(title, body) {
  if (ANDROID || (!document.hidden && document.hasFocus())) return;
  try { if (await notifyPermission()) T.notification.sendNotification({ title, body }); } catch (_) { /* optional */ }
}

// Bunyi pesan Sapaku: dua nada naik yang lembut (A5 lalu E6), sekitar 0,4 detik.
// Android memakai rekaman bunyi yang sama untuk notifikasinya (res/raw/sapaku_pesan.wav).
let actx = null;
function audioCtx() {
  try {
    if (!actx) { const C = window.AudioContext || window.webkitAudioContext; if (!C) return null; actx = new C(); }
    if (actx.state === 'suspended') actx.resume().catch(() => {});
  } catch (_) { return null; }
  return actx;
}
// Browsers only let sound start after the person has touched the page once.
['pointerdown', 'keydown'].forEach((t) => window.addEventListener(t, () => audioCtx(), { capture: true, once: true }));
let lastChime = 0;
function chime(force) {
  if (!force && !S.sound) return;
  const c = audioCtx();
  if (!c || Date.now() - lastChime < 900) return; // a burst of messages rings once
  lastChime = Date.now();
  const t0 = c.currentTime + 0.02;
  const out = c.createGain();
  out.gain.value = 0.2;
  out.connect(c.destination);
  for (const [f, d] of [[880, 0], [1318.51, 0.11]]) {
    for (const [h, a] of [[1, 1], [2.01, 0.18], [3, 0.06]]) {
      const o = c.createOscillator(), g = c.createGain(), s = t0 + d;
      o.type = 'sine'; o.frequency.value = f * h;
      g.gain.setValueAtTime(0, s);
      g.gain.linearRampToValueAtTime(a, s + 0.008);
      g.gain.setTargetAtTime(0, s + 0.008, 0.06);
      o.connect(g); g.connect(out);
      o.start(s); o.stop(s + 0.45);
    }
  }
}
// Something new arrived in a chat that is not on screen.
function alertNew(key, title, body) {
  if (prefOf(key).mute) return;
  if (ANDROID) { if (!document.hidden) chime(); return; }
  chime();
  notify(title, body);
}

// ---------- contacts ----------
function lastOf(key) {
  const l = S.msgs.get(key) || [];
  const m = l[l.length - 1];
  const t = [...S.transfers.values()].filter((x) => key !== PUBLIC && x.peer === key).sort((a, b) => a.ts - b.ts).pop();
  if (t && (!m || t.ts > m.ts)) return { text: (t.direction === 'out' ? 'Anda: ' : '') + 'File · ' + t.name, ts: t.ts };
  if (!m) return { text: key === PUBLIC ? 'Pesan untuk semua orang di LAN' : isGroup(key) ? (groupOf(key)?.left ? 'Anda sudah keluar' : `${groupOf(key)?.members.length || 0} anggota`) : '', ts: 0 };
  const who = m.mine ? 'Anda: ' : isRoom(key) ? peerName(m.peer).split(' ')[0] + ': ' : '';
  return { text: who + (m.deleted ? 'Pesan dihapus' : m.text.replace(/\s+/g, ' ')), ts: m.ts };
}
function typingNames(key) {
  const t = S.typing.get(key);
  return t ? [...t.keys()].map(peerName) : [];
}
function renderContacts() {
  const q = S.search.trim().toLowerCase();
  const peers = [...S.peers.values()].filter((p) => !isOwn(p.id) && canon(p.id) === p.id).filter((p) => !q || peerName(p.id).toLowerCase().includes(q) || p.name.toLowerCase().includes(q));
  const byName = (a, b) => peerName(a.id).localeCompare(peerName(b.id));
  const starred = peers.filter((p) => prefOf(p.id).star).sort((a, b) => (anyOnline(b.id) - anyOnline(a.id)) || lastOf(b.id).ts - lastOf(a.id).ts || byName(a, b));
  const rest = peers.filter((p) => !prefOf(p.id).star);
  const online = rest.filter((p) => anyOnline(p.id)).sort((a, b) => lastOf(b.id).ts - lastOf(a.id).ts || byName(a, b));
  const offline = rest.filter((p) => !anyOnline(p.id)).sort(byName);
  const item = (key, avHtml, name, cls = '') => {
    const l = lastOf(key);
    const ty = typingNames(key);
    const u = S.unread.get(key) || 0;
    const pr = prefOf(key);
    const pv = ty.length ? `<span class="pv ty">${key === PUBLIC ? esc(ty[0].split(' ')[0]) + ' ' : ''}sedang mengetik…</span>` : `<span class="pv">${esc(l.text)}</span>`;
    const marks = (pr.star ? `<span class="mk star" role="img" aria-label="Berbintang">${ICON.star}</span>` : '') + (pr.mute ? `<span class="mk" role="img" aria-label="Dibisukan">${ICON.mute}</span>` : '');
    return `<button class="ci${S.active === key && S.view === 'chat' ? ' on' : ''}${cls}" data-key="${esc(key)}">${avHtml}<span class="meta"><span class="r1"><span class="nm">${esc(name)}</span>${marks}<span class="tm">${l.ts ? hhmm(l.ts) : ''}</span></span><span class="r1">${pv}${u ? `<span class="badge${key === PUBLIC ? ' amber' : ''}${pr.mute ? ' muted' : ''}">${u}</span>` : ''}</span></span></button>`;
  };
  const row = (p, cls = '') => item(p.id, avatar(p.id, peerName(p.id), peerSt(p)), peerName(p.id), cls || (anyOnline(p.id) ? '' : ' off'));
  let h = item(PUBLIC, `<span class="av public">${ICON.mega}</span>`, 'Ruang Umum');
  const groups = [...S.groups.values()].filter((g) => !q || g.name.toLowerCase().includes(q))
    .sort((a, b) => (a.left - b.left) || lastOf('g:' + b.id).ts - lastOf('g:' + a.id).ts || a.name.localeCompare(b.name));
  if (groups.length) {
    h += `<div class="sec-label">GRUP · ${groups.length}</div>`;
    h += groups.map((g) => item('g:' + g.id, groupAv(), g.name, g.left ? ' off' : '')).join('');
  }
  if (starred.length) {
    h += `<div class="sec-label">BERBINTANG · ${starred.length}</div>`;
    h += starred.map((p) => row(p)).join('');
  }
  h += `<div class="sec-label">ONLINE · ${online.length}</div>`;
  h += online.map((p) => row(p)).join('');
  if (!S.peers.size) h += `<div class="empty-list">Belum ada orang lain terlihat. Pastikan perangkat lain membuka ${APP_NAME} di jaringan Wi-Fi/LAN yang sama, atau <a href="#" data-goto="settings">tambahkan lewat IP</a>. Kontak yang pernah tersambung akan disambung ulang otomatis.</div>`;
  if (offline.length) {
    h += `<div class="sec-label">OFFLINE · ${offline.length}</div>`;
    h += offline.map((p) => row(p, ' off')).join('');
  }
  if (q.length >= 2 && S.found.length) {
    h += `<div class="sec-label">PESAN · ${S.found.length}</div>`;
    h += S.found.map((m) => {
      const key = keyOf(m);
      const name = chatName(key);
      const who = m.mine ? 'Anda: ' : isRoom(key) ? peerName(m.peer).split(' ')[0] + ': ' : '';
      return `<button class="ci found" data-key="${esc(key)}" data-mid="${m.id}">${key === PUBLIC ? `<span class="av public">${ICON.mega}</span>` : isGroup(key) ? groupAv() : avatar(key, name)}<span class="meta"><span class="r1"><span class="nm">${esc(name)}</span><span class="tm">${dayShort(m.ts)}</span></span><span class="r1"><span class="pv">${esc(who)}${hiText(m.text, q)}</span></span></span></button>`;
    }).join('');
  } else if (q.length >= 2 && !peers.length && !groups.length) h += `<div class="empty-list">Tidak ada orang atau pesan yang cocok dengan "${esc(S.search.trim())}".</div>`;
  $('#contacts').innerHTML = h;
  updateBadge();
  const n = [...S.peers.values()].filter((p) => p.online).length + 1;
  $('#lanCount').innerHTML = `<span class="sdot online"></span>${n} di LAN`;
}
// Unread count on the Dock / taskbar icon (muted chats not counted). Ignored where unsupported.
let badgeShown = -1;
function updateBadge() {
  if (MOBILE) return;
  let n = 0;
  S.unread.forEach((c, k) => { if (!prefOf(k).mute) n += c; });
  if (n === badgeShown) return;
  badgeShown = n;
  try { T.window.getCurrentWindow().setBadgeCount(n || undefined).catch(() => {}); } catch (_) { /* not supported */ }
}
$('#contacts').onclick = (e) => {
  const g = e.target.closest('[data-goto]');
  if (g) { e.preventDefault(); setView(g.dataset.goto); return; }
  const b = e.target.closest('.ci');
  if (b) openChat(b.dataset.key).then(() => { if (b.dataset.mid) jumpTo(b.dataset.mid); });
};
let searchTimer = null;
$('#q').oninput = (e) => {
  S.search = e.target.value;
  renderContacts();
  clearTimeout(searchTimer);
  const q = S.search.trim();
  if (q.length < 2) { S.found = []; return; }
  searchTimer = setTimeout(async () => {
    try { S.found = await invoke('search_messages', { q }); } catch { S.found = []; }
    if (S.search.trim() === q) renderContacts();
  }, 250);
};
// A few characters around the match, the match itself marked.
function hiText(text, q) {
  const t = text.replace(/\s+/g, ' ');
  const i = t.toLowerCase().indexOf(q);
  if (i < 0) return esc(t);
  const from = Math.max(0, i - 24);
  return (from ? '…' : '') + esc(t.slice(from, i)) + '<mark>' + esc(t.slice(i, i + q.length)) + '</mark>' + esc(t.slice(i + q.length, i + q.length + 80));
}
function dayShort(ts) {
  const d = new Date(ts), now = new Date();
  return d.toDateString() === now.toDateString() ? hhmm(ts) : d.toLocaleDateString('id-ID', { day: 'numeric', month: 'short' });
}
// Scroll to a message in the open chat and make it light up for a moment.
function jumpTo(id) {
  const el = document.querySelector(`#timeline [data-mid="${id}"]`);
  if (!el) { toast('Pesan lama', 'Pesan itu tidak ada di riwayat yang dimuat.', 'info'); return; }
  el.scrollIntoView({ block: 'center', behavior: 'smooth' });
  el.classList.remove('flash'); void el.offsetWidth; el.classList.add('flash');
}

// ---------- chat ----------
// ---------- phone navigation ----------
// One extra history entry while a chat or another tab is open, so Android's back button
// returns to the conversation list instead of closing the app.
let mPushed = false;
function mDeeper() {
  if (MOBILE && !mPushed) { history.pushState({ sapaku: 1 }, ''); mPushed = true; }
}
function mHome() {
  if (!MOBILE) return;
  if (mPushed) { history.back(); return; } // popstate below finishes the job
  document.body.classList.remove('m-open');
  setView('chat');
}
window.addEventListener('popstate', () => {
  if (!MOBILE) return;
  mPushed = false;
  document.body.classList.remove('m-open');
  stopTyping();
  setView('chat');
});
const chatVisible = (key) => key === S.active && S.view === 'chat' && (!MOBILE || document.body.classList.contains('m-open')) && !document.hidden && document.hasFocus();

async function openChat(key, show = true) {
  if (S.active !== key) setReply(null);
  S.active = key;
  if (show) { S.unread.delete(key); if (ANDROID) invoke('mobile', { cmd: 'clearNotif', args: { key } }).catch(() => {}); }
  setView('chat');
  if (MOBILE && show) { document.body.classList.add('m-open'); mDeeper(); }
  if (!S.loaded.has(key)) {
    try {
      const h = await loadHistory(key);
      mergeHistory(key, h);
    } catch (e) { err(e); }
  }
  S.rendered = new Set();
  renderHead();
  renderTimeline(true);
  renderContacts();
  applyComposer();
  if (!MOBILE && !$('#msg').disabled) $('#msg').focus();
  markRead();
}
function mergeHistory(key, h) {
  const existing = S.msgs.get(key) || [];
  const ids = new Set(h.map((m) => m.id));
  S.msgs.set(key, [...h, ...existing.filter((m) => !ids.has(m.id))]);
  S.loaded.add(key);
}
const loadHistory = (key) => (isGroup(key) ? invoke('group_history', { id: gid(key), limit: 300 }) : invoke('history', { peer: key === PUBLIC ? null : key, limit: 300 }));
// Placeholder, file button and hint for the open chat. A group I left can be read, not written to.
function applyComposer() {
  const key = S.active, g = groupOf(key), box = $('#msg');
  box.disabled = !!(g && g.left);
  box.placeholder = key === PUBLIC ? 'Kirim ke semua orang yang online…' : g ? (g.left ? 'Anda sudah tidak ada di grup ini' : `Tulis pesan untuk grup ${g.name}…`) : `Tulis pesan untuk ${peerName(key).split(' ')[0]}…`;
  $('#attachBtn').hidden = isRoom(key);
  $('#sendBtn').disabled = box.disabled;
  $('#composerHint').textContent = key === PUBLIC ? 'Enter untuk kirim · pesan diterima semua orang yang sedang online'
    : g ? (g.left ? 'Riwayat grup tetap tersimpan di perangkat ini' : 'Enter untuk kirim · anggota yang offline menerimanya saat online lagi')
    : 'Enter untuk kirim · Shift+Enter baris baru · seret file ke sini';
}
// Tell the other person their messages were read, while the chat is really on screen.
function markRead() {
  const key = S.active;
  if (!key || isRoom(key) || !chatVisible(key)) return;
  if (!(S.msgs.get(key) || []).some((m) => !m.mine && !m.read && !m.deleted)) return;
  invoke('mark_read', { peer: key }).then((n) => {
    if (n) (S.msgs.get(key) || []).forEach((m) => { if (!m.mine) m.read = true; });
  }).catch(() => {});
}
window.addEventListener('focus', markRead);
document.addEventListener('visibilitychange', markRead);
function renderHead() {
  const key = S.active;
  if (key === PUBLIC) {
    const n = [...S.peers.values()].filter((p) => p.online).length;
    $('#chatHead').innerHTML = `${backBtn()}<span class="av public">${ICON.mega}</span><div class="meta"><h2>Ruang Umum${prefOf(PUBLIC).mute ? ` <span class="mk" role="img" aria-label="Dibisukan">${ICON.mute}</span>` : ''}</h2><div class="sub">Diterima ${n} orang yang sedang online</div></div>${moreBtn()}`;
    bindBack();
    bindMore(key);
    return;
  }
  if (isGroup(key)) {
    const g = groupOf(key) || { name: 'Grup', members: [], left: true };
    const me = S.me?.id;
    const on = g.members.filter((m) => m !== me && S.peers.get(m)?.online).length;
    const names = g.members.filter((m) => m !== me).map((m) => peerName(m).split(' ')[0]);
    const sub = g.left ? 'Anda sudah tidak ada di grup ini' : `${g.members.length} anggota · ${on} online · Anda${names.length ? ', ' + names.slice(0, 4).join(', ') + (names.length > 4 ? ', …' : '') : ''}`;
    $('#chatHead').innerHTML = `${backBtn()}${groupAv()}<button class="meta gmeta" id="groupInfoBtn" title="Info grup"><h2>${esc(g.name)}${prefOf(key).mute ? ` <span class="mk" role="img" aria-label="Dibisukan">${ICON.mute}</span>` : ''}</h2><div class="sub">${esc(sub)}</div></button>${g.left ? '' : calls.buttons('ib', gid(key))}${moreBtn()}`;
    $('#groupInfoBtn').onclick = () => openGroupInfo(gid(key));
    bindCalls(key);
    bindBack();
    bindMore(key);
    return;
  }
  const p = S.peers.get(key) || { id: key, name: 'Tidak dikenal', online: false, status: 'online' };
  const st = p.online ? STATUS_ID[p.status] : 'Offline';
  const pr = prefOf(key);
  const marks = (pr.star ? ` <span class="mk star" role="img" aria-label="Berbintang">${ICON.star}</span>` : '') + (pr.mute ? ` <span class="mk" role="img" aria-label="Dibisukan">${ICON.mute}</span>` : '');
  const real = pr.nick ? `<span title="Nama yang dia pakai">${esc(p.name)}</span> · ` : '';
  $('#chatHead').innerHTML = `${backBtn()}${avatar(p.id, peerName(key), peerSt(p))}<div class="meta"><h2>${esc(peerName(key))}${marks}</h2><div class="sub"><span>${real}${st}${p.ip ? ' · ' + esc(p.ip) : ''}</span><span class="enc" title="Sidik jari kunci: ${esc(p.fingerprint || '-')}">${ICON.lock}Terenkripsi</span></div></div>${calls.buttons('ib')}<button class="ib" id="headAttach" aria-label="Kirim file" title="Kirim file">${ICON.file}</button>${moreBtn()}`;
  $('#headAttach').onclick = pickFiles;
  bindMore(key);
  bindCalls(key);
  bindBack();
}
// Telpon / video call buttons in the header (one to one or group), and "Gabung panggilan".
function bindCalls(key) {
  $('#chatHead').querySelectorAll('[data-call]').forEach((b) => { b.onclick = () => (isGroup(key) ? calls.startGroup(gid(key), b.dataset.call === 'video') : calls.start(key, b.dataset.call === 'video')); });
  $('#chatHead').querySelectorAll('[data-join]').forEach((b) => { b.onclick = () => calls.joinOngoing(b.dataset.join); });
}
// ---------- chat menu: nickname, star, mute (only on this device) ----------
const moreBtn = () => `<button class="ib" id="headMore" aria-label="Pilihan chat" title="Pilihan chat" aria-haspopup="menu">${ICON.more}</button>`;
function bindMore(key) {
  const b = $('#headMore');
  if (b) b.onclick = (e) => { e.stopPropagation(); toggleChatMenu(key, b); };
}
function closeChatMenu() { const m = $('#chatMenu'); if (m) m.remove(); }
function toggleChatMenu(key, anchor) {
  if ($('#chatMenu')) { closeChatMenu(); return; }
  const pr = prefOf(key);
  const items = [];
  if (isGroup(key)) items.push(['info', ICON.group, 'Info grup']);
  if (key !== PUBLIC && !isGroup(key)) {
    items.push(['nick', ICON.pen, pr.nick ? 'Ubah nama panggilan' : 'Beri nama panggilan']);
    items.push(['star', ICON.star, pr.star ? 'Hapus bintang' : 'Tandai berbintang']);
  }
  items.push(['mute', ICON.mute, pr.mute ? 'Bunyikan lagi' : 'Bisukan chat']);
  items.push(['xport', ICON.down, 'Ekspor chat ini']);
  items.push(['xtxt', ICON.down, 'Simpan sebagai teks (.txt)']);
  if (key !== PUBLIC && !isGroup(key)) {
    items.push(['clear', ICON.trash, 'Kosongkan chat ini']);
    if (!isOwn(key) && !anyOnline(key)) items.push(['forget', ICON.trash, 'Hapus kontak']);
  }
  const m = document.createElement('div');
  m.id = 'chatMenu';
  m.className = 'menu cmenu';
  m.setAttribute('role', 'menu');
  m.innerHTML = items.map(([a, ic, t]) => `<button role="menuitem" data-a="${a}">${ic}<span>${t}</span></button>`).join('') + `<div class="menu-note">${isGroup(key) ? 'Bisukan hanya berlaku di perangkat ini' : 'Hanya terlihat di perangkat ini'}</div>`;
  document.body.appendChild(m);
  const r = anchor.getBoundingClientRect();
  m.style.top = r.bottom + 6 + 'px';
  m.style.right = Math.max(8, innerWidth - r.right) + 'px';
  m.onclick = async (e) => {
    const it = e.target.closest('[data-a]');
    if (!it) return;
    closeChatMenu();
    if (it.dataset.a === 'nick') return showNickDialog(key);
    if (it.dataset.a === 'info') return openGroupInfo(gid(key));
    if (it.dataset.a === 'xport') return exportChats(scopeOf(key), false);
    if (it.dataset.a === 'xtxt') return exportChats(scopeOf(key), true);
    if (it.dataset.a === 'clear') return clearChatUi(key);
    if (it.dataset.a === 'forget') return forgetContactUi(key);
    if (it.dataset.a === 'star') await savePref(key, { star: !pr.star });
    if (it.dataset.a === 'mute') {
      await savePref(key, { mute: !pr.mute });
      toast(pr.mute ? 'Chat dibunyikan lagi' : 'Chat dibisukan', pr.mute ? 'Pesan baru akan berbunyi dan muncul di notifikasi.' : 'Pesan baru tetap masuk, tanpa bunyi dan notifikasi.', 'info');
    }
  };
  m.querySelector('button').focus();
}
// Local cleanup only: nothing is sent to the other person.
async function clearChatUi(key) {
  if (!confirm(`Kosongkan semua pesan dengan ${peerName(key)} dari perangkat ini? Dia tidak ikut terhapus dan tidak diberi tahu.`)) return;
  try {
    await invoke('clear_chat', { peer: key });
    for (const d of devicesOf(key)) S.msgs.delete(d);
    S.msgs.set(key, []); S.loaded.add(key);
    renderContacts();
    if (S.active === key) renderTimeline();
    toast('Chat dikosongkan', 'Hanya di perangkat ini', 'info');
  } catch (e) { err(e); }
}
function dropContacts(ids) {
  const gone = new Set(ids);
  const wasActive = gone.has(S.active);
  for (const i of gone) { S.peers.delete(i); S.msgs.delete(i); S.loaded.delete(i); S.prefs.delete(i); S.unread.delete(i); }
  renderContacts();
  if (wasActive) { if (MOBILE) mHome(); openChat(PUBLIC, !MOBILE); }
}
async function forgetContactUi(key) {
  if (!confirm(`Hapus kontak ${peerName(key)} beserta chatnya dari perangkat ini? Kalau dia online lagi, dia muncul sebagai kontak baru tanpa riwayat.`)) return;
  try {
    const ids = devicesOf(key);
    await invoke('forget_contact', { peer: key });
    dropContacts(ids);
    toast('Kontak dihapus', 'Hanya di perangkat ini', 'info');
  } catch (e) { err(e); }
}
async function forgetOfflineUi() {
  const away = [...S.peers.values()].filter((p) => !p.online && !isOwn(p.id));
  if (!away.length) { toast('Tidak ada yang dihapus', 'Semua kontak sedang online.', 'info'); return; }
  if (!confirm(`Hapus ${away.length} kontak yang sedang offline beserta chatnya dari perangkat ini? Yang online lagi nanti muncul sebagai kontak baru tanpa riwayat. Sebaiknya ekspor chat dulu kalau perlu.`)) return;
  try {
    const ids = away.map((p) => p.id);
    const n = await invoke('forget_offline_contacts');
    dropContacts(ids);
    toast('Kontak dihapus', `${n} kontak offline dihapus dari perangkat ini`, 'info');
  } catch (e) { err(e); }
}
document.addEventListener('click', (e) => { if (!e.target.closest('#chatMenu')) closeChatMenu(); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') closeChatMenu(); });
async function savePref(key, change) {
  const cur = prefOf(key);
  const next = { ...cur, ...change };
  try {
    const saved = await invoke('set_contact_pref', { key, nick: next.nick || null, star: !!next.star, mute: !!next.mute });
    S.prefs.set(key, saved);
    renderContacts();
    if (S.active === key) { renderHead(); renderTimeline(); }
  } catch (e) { err(e); }
}
function showNickDialog(key) {
  const box = $('#nickModal'), inp = $('#nickName');
  const real = S.peers.get(key)?.name || '';
  $('#nickReal').textContent = real ? `Nama yang dia pakai: ${real}. Nama panggilan hanya terlihat di perangkat ini.` : 'Nama panggilan hanya terlihat di perangkat ini.';
  inp.value = prefOf(key).nick || '';
  inp.placeholder = real || 'Nama panggilan';
  $('#nickClear').hidden = !prefOf(key).nick;
  const close = () => { box.hidden = true; };
  const save = async (nick) => { await savePref(key, { nick }); close(); };
  $('#nickSave').onclick = () => save(inp.value.trim() || null);
  $('#nickClear').onclick = () => save(null);
  $('#nickCancel').onclick = close;
  inp.onkeydown = (e) => { if (e.key === 'Enter') $('#nickSave').click(); if (e.key === 'Escape') close(); };
  box.onclick = (e) => { if (e.target === box) close(); };
  box.hidden = false;
  setTimeout(() => { inp.focus(); inp.select(); }, 50);
}

// ---------- cadangan chat: ekspor dan impor ----------
const scopeOf = (key) => (key === PUBLIC ? 'public' : isGroup(key) ? 'group:' + gid(key) : 'direct:' + key);
// txt: teks yang enak dibaca (tidak bisa diimpor); selain itu file .sapaku untuk cadangan.
async function exportChats(scope, txt) {
  try {
    const tzMin = -new Date().getTimezoneOffset();
    let path = null;
    if (!MOBILE) {
      const name = await invoke('export_name', { scope, txt });
      path = await T.dialog.save({ defaultPath: name, filters: [{ name: txt ? 'Teks' : 'Cadangan chat Sapaku', extensions: [txt ? 'txt' : 'sapaku'] }] });
      if (!path) return;
    }
    const out = await invoke('export_chats', { scope, txt, tzMin, path });
    toast('Chat diekspor', MOBILE ? `Tersimpan di folder unduhan: ${out.split('/').pop()}` : out);
    if (MOBILE) invoke('open_file', { path: out, share: true }).catch(() => {});
  } catch (e) { err(e); }
}
function pickBackupFile() {
  if (!MOBILE) return T.dialog.open({ multiple: false, directory: false, filters: [{ name: 'Cadangan chat Sapaku', extensions: ['sapaku', 'json'] }] });
  return new Promise((resolve, reject) => {
    const inp = document.createElement('input');
    inp.type = 'file';
    inp.onchange = async () => {
      const f = inp.files && inp.files[0];
      if (!f) return resolve(null);
      try { resolve((await stageFiles([f]))[0]); } catch (e) { reject(e); }
    };
    inp.click();
  });
}
async function importChats() {
  try {
    const path = await pickBackupFile();
    if (!path) return;
    let allowOther = false;
    for (;;) {
      try {
        const r = await invoke('import_chats', { path, allowOther });
        const parts = [`${r.newMessages} pesan baru`, `${r.existingMessages} sudah ada`];
        if (r.removedMessages) parts.push(`${r.removedMessages} ditandai dihapus`);
        if (r.newContacts) parts.push(`${r.newContacts} kontak baru`);
        if (r.skipped) parts.push(`${r.skipped} dilewati`);
        toast('Impor selesai', parts.join(' · '));
        await reloadChats();
        return;
      } catch (e) {
        const m = String(e).match(/akun-lain:(.*)/);
        if (!m || allowOther) throw e;
        if (!confirm(`Cadangan ini dibuat oleh akun "${m[1]}", bukan akun ini. Impor tetap dilanjutkan? Pesan lama tetap aman dan tidak ditimpa.`)) return;
        allowOther = true;
      }
    }
  } catch (e) { err(e); }
}
async function reloadChats() {
  S.msgs.clear();
  S.loaded.clear();
  try {
    (await invoke('list_groups')).forEach((g) => S.groups.set(g.id, g));
    await Promise.all([...S.groups.keys()].map((id) => loadHistory('g:' + id).then((h) => mergeHistory('g:' + id, h)).catch(() => {})));
  } catch (_) { /* older core */ }
  await refreshPeers();
  await openChat(S.active || PUBLIC, false);
  setView('settings');
}

// ---------- groups ----------
// One dialog for "new group" and "group info". Members are people this device has met.
let openGroupId = null;
const byPeerName = (a, b) => peerName(a).localeCompare(peerName(b));
const pickRow = (id) => { const p = S.peers.get(id); return `<label class="pick">${avatar(id, peerName(id), p ? peerSt(p) : 'offline', true)}<span class="nm">${esc(peerName(id))}</span><input type="checkbox" value="${esc(id)}"></label>`; };
function showGroupModal(html) {
  const box = $('#groupModal');
  $('#groupBody').innerHTML = html;
  box.hidden = false;
  box.onclick = (e) => { if (e.target === box) closeGroupModal(); };
}
function closeGroupModal() { $('#groupModal').hidden = true; openGroupId = null; }
document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !$('#groupModal').hidden) closeGroupModal(); });
function openNewGroup() {
  closeChatMenu();
  const people = [...S.peers.keys()].filter((i) => !isOwn(i) && canon(i) === i).sort(byPeerName);
  showGroupModal(`<div class="updtag">Grup baru</div>
    <h3>Buat grup</h3>
    <div class="field"><label for="gName">Nama grup</label><input id="gName" maxlength="60" autocomplete="off" placeholder="Misalnya Tim Keuangan"></div>
    <div class="gsec">PILIH ANGGOTA</div>
    <div class="gpick" id="gPick">${people.length ? people.map(pickRow).join('') : '<div class="gnote">Belum ada orang lain yang pernah tersambung.</div>'}</div>
    <div class="gnote">Pesan dikirim langsung ke tiap anggota. Anggota yang offline menerimanya saat online lagi.</div>
    <div class="updacts"><button class="pb sec" id="gCancel" type="button">Batal</button><button class="pb pri" id="gCreate" type="button" disabled>Buat grup</button></div>`);
  const upd = () => { $('#gCreate').disabled = !$('#gName').value.trim() || !$('#gPick').querySelector('input:checked'); };
  $('#gName').oninput = upd;
  $('#gPick').onchange = upd;
  $('#gName').onkeydown = (e) => { if (e.key === 'Enter' && !$('#gCreate').disabled) $('#gCreate').click(); };
  $('#gCancel').onclick = closeGroupModal;
  $('#gCreate').onclick = async () => {
    const members = [...$('#gPick').querySelectorAll('input:checked')].map((i) => i.value);
    $('#gCreate').disabled = true;
    try {
      const g = await invoke('create_group', { name: $('#gName').value, members });
      S.groups.set(g.id, g);
      if (!S.msgs.has('g:' + g.id)) S.msgs.set('g:' + g.id, []);
      S.loaded.add('g:' + g.id);
      closeGroupModal();
      await openChat('g:' + g.id);
    } catch (x) { err(x); upd(); }
  };
  setTimeout(() => $('#gName').focus(), 50);
}
function openGroupInfo(id) {
  closeChatMenu();
  const g = S.groups.get(id);
  if (!g) return;
  openGroupId = id;
  const me = S.me?.id;
  const admin = g.admin === me;
  const members = [...g.members].sort((a, b) => (b === me) - (a === me) || byPeerName(a, b));
  const memberRow = (m) => { const p = S.peers.get(m); return `<div class="pick">${avatar(m, m === me ? S.me.name : peerName(m), m === me ? S.me.status : p ? peerSt(p) : 'offline', true)}<span class="nm">${esc(m === me ? 'Anda' : peerName(m))}</span>${m === g.admin ? '<span class="tag">Pembuat</span>' : ''}${admin && m !== me && !g.left ? `<button class="pb sec sm" data-kick="${esc(m)}" type="button">Keluarkan</button>` : ''}</div>`; };
  const others = [...S.peers.keys()].filter((p) => !g.members.includes(p)).sort(byPeerName);
  showGroupModal(`<div class="updtag">Info grup</div>
    ${g.left ? `<h3>${esc(g.name)}</h3><div class="gnote">Anda sudah tidak ada di grup ini. Riwayat chatnya tetap tersimpan di perangkat ini.</div>`
      : `<div class="field"><label for="gRename">Nama grup</label><div class="grow"><input id="gRename" maxlength="60" autocomplete="off" value="${esc(g.name)}"><button class="pb sec" id="gRenameBtn" type="button">Simpan</button></div></div>`}
    <div class="gsec">ANGGOTA · ${g.members.length}</div>
    <div class="gpick">${members.map(memberRow).join('')}</div>
    ${!g.left && others.length ? `<div class="gsec">TAMBAH ANGGOTA</div><div class="gpick" id="gAdd">${others.map(pickRow).join('')}</div>` : ''}
    ${!admin && !g.left ? '<div class="gnote">Hanya pembuat grup yang bisa mengeluarkan orang.</div>' : ''}
    <div class="updacts">${g.left ? '' : '<button class="pb danger" id="gLeave" type="button">Keluar dari grup</button>'}${!g.left && others.length ? '<button class="pb pri" id="gAddBtn" type="button" disabled>Tambahkan</button>' : ''}<button class="pb sec" id="gClose" type="button">Tutup</button></div>`);
  const run = async (f) => {
    try {
      const ng = await f();
      if (ng) S.groups.set(ng.id, ng);
      renderContacts();
      if (S.active === 'g:' + id) { renderHead(); applyComposer(); }
      if (ng && !ng.left) openGroupInfo(id); else closeGroupModal();
    } catch (x) { err(x); }
  };
  $('#gClose').onclick = closeGroupModal;
  if ($('#gRenameBtn')) {
    const rename = () => { const name = $('#gRename').value.trim(); if (name && name !== g.name) run(() => invoke('update_group', { id, name, members: null })); };
    $('#gRenameBtn').onclick = rename;
    $('#gRename').onkeydown = (e) => { if (e.key === 'Enter') rename(); };
  }
  if ($('#gAdd')) {
    $('#gAdd').onchange = () => { $('#gAddBtn').disabled = !$('#gAdd').querySelector('input:checked'); };
    $('#gAddBtn').onclick = () => {
      const add = [...$('#gAdd').querySelectorAll('input:checked')].map((i) => i.value);
      run(() => invoke('update_group', { id, name: null, members: [...g.members.filter((m) => m !== me), ...add] }));
    };
  }
  $('#groupBody').querySelectorAll('[data-kick]').forEach((b) => (b.onclick = () => {
    const who = b.dataset.kick;
    if (!confirm(`Keluarkan ${peerName(who)} dari grup ${g.name}?`)) return;
    run(() => invoke('update_group', { id, name: null, members: g.members.filter((m) => m !== me && m !== who) }));
  }));
  if ($('#gLeave')) $('#gLeave').onclick = () => { if (confirm(`Keluar dari grup ${g.name}? Anda tidak akan menerima pesannya lagi.`)) run(() => invoke('leave_group', { id })); };
}
$('#newGroupBtn').onclick = openNewGroup;

const backBtn = () => (MOBILE ? `<button class="ib back" id="backBtn" aria-label="Kembali" title="Kembali">${ICON.back}</button>` : '');
function bindBack() { const b = $('#backBtn'); if (b) b.onclick = mHome; }
function fileCard(t) {
  const [bg, fg] = EXT[extOf(t.name)] || ['#E2E8F0', '#334155'];
  const pct = t.size ? Math.min(100, (t.done_bytes ?? t.doneBytes) / t.size * 100) : 100;
  const done = t.doneBytes ?? 0;
  let info, right = '', below = '';
  const who = peerName(t.peer).split(' ')[0];
  switch (t.state) {
    case 'offered': info = `${esc(who)} ingin mengirim file · ${size(t.size)}`; below = `<div class="btns"><button class="pb sec" data-act="reject" data-id="${t.id}">Tolak</button>${MOBILE ? '' : `<button class="pb sec" data-act="saveas" data-id="${t.id}">Simpan sebagai…</button>`}<button class="pb pri" data-act="accept" data-id="${t.id}">Terima</button></div>`; break;
    case 'waiting': info = `${size(t.size)} · menunggu ${esc(who)} menerima`; below = `<div class="btns"><button class="pb danger" data-act="cancel" data-id="${t.id}">Batalkan</button></div>`; break;
    case 'active': info = `${size(done)} dari ${size(t.size)}${t.speed ? ' · ' + t.speed : ''}`; right = `<span class="pct">${Math.floor(pct)}%</span><button class="ib" data-act="cancel" data-id="${t.id}" aria-label="Batalkan" title="Batalkan">${ICON.x}</button>`; below = `<div class="bar"><i style="width:${pct}%"></i></div>`; break;
    case 'done': info = `${size(t.size)} · ${t.direction === 'out' ? 'terkirim, hash cocok' : 'tersimpan'}`; right = `<span class="ok" role="img" aria-label="Selesai">${ICON.check}</span>`; if (t.direction === 'in' && t.path) below = MOBILE
      ? `<div class="btns"><button class="pb sec" data-act="open" data-id="${t.id}">Buka</button><button class="pb sec" data-act="share" data-id="${t.id}">${ICON.share}Bagikan</button></div>`
      : `<div class="btns"><button class="pb sec" data-act="open" data-id="${t.id}">Buka</button><button class="pb sec" data-act="reveal" data-id="${t.id}">Tampilkan di folder</button></div>`; break;
    case 'rejected': info = `<span class="bad">Ditolak</span>`; break;
    case 'cancelled': info = `<span class="bad">Dibatalkan</span>`; break;
    default: info = `<span class="bad">Gagal${t.error ? ': ' + esc(t.error) : ''}</span>`;
  }
  return `<div class="fc${t.state === 'offered' ? ' offer' : ''}"><div class="r1" style="gap:12px"><div class="fi" style="background:${bg};color:${fg}">${esc(extOf(t.name))}</div><div class="meta"><span class="nm" title="${esc(t.name)}">${esc(t.name)}</span><span class="cs">${info}</span></div>${right}</div>${below}</div>`;
}
function itemsFor(key) {
  const msgs = (S.msgs.get(key) || []).map((m) => ({ ts: m.ts, id: m.id, m }));
  const ts = key === PUBLIC ? [] : [...S.transfers.values()].filter((t) => t.peer === key).map((t) => ({ ts: t.ts, id: t.id, t }));
  return [...msgs, ...ts].sort((a, b) => a.ts - b.ts);
}
function itemHtml(it, animate) {
  if (it.t) return `<div class="mrow${it.t.direction === 'out' ? ' mine' : ''}${animate ? ' anim' : ''}" data-tid="${it.t.id}">${fileCard(it.t)}</div>`;
  const m = it.m;
  const pub = isRoom(S.active) && !m.mine;
  const meta = msgMeta(m);
  const body = m.deleted ? `<span class="gone">${m.mine ? 'Anda menghapus pesan ini' : 'Pesan ini dihapus'}</span>` : esc(m.text);
  const act = m.deleted ? '' : `<button class="mact" data-mact="${m.id}" aria-label="Pilihan pesan" title="Pilihan pesan">${ICON.more}</button>`;
  return `<div class="mrow${m.mine ? ' mine' : ''}${animate ? ' anim' : ''}" data-mid="${m.id}">${pub ? avatar(m.peer, peerName(m.peer), null, true) : ''}<div class="bub">${pub ? `<div class="who" style="color:${colorOf(m.peer)}">${esc(peerName(m.peer))}</div>` : ''}${m.replyTo && !m.deleted ? quoteHtml(m.replyTo) : ''}${body}<span class="tm">${meta}</span></div>${act}</div>`;
}
// The message a reply answers, looked up in this chat (or fetched once).
const quoteCache = new Map();
function findMsg(id) {
  for (const l of S.msgs.values()) { const m = l.find((x) => x.id === id); if (m) return m; }
  return quoteCache.get(id);
}
function quoteHtml(id) {
  const q = findMsg(id);
  if (q === undefined) {
    quoteCache.set(id, null);
    invoke('get_message', { id }).then((m) => { quoteCache.set(id, m); if (m && S.view === 'chat') renderTimeline(); }).catch(() => {});
  }
  const who = !q ? '' : q.mine ? 'Anda' : peerName(q.peer);
  const text = !q ? 'Pesan tidak tersedia' : q.deleted ? 'Pesan dihapus' : q.text.replace(/\s+/g, ' ').slice(0, 160);
  return `<div class="quote" data-jump="${id}"${q ? ` style="--qc:${q.mine ? 'var(--acc)' : colorOf(q.peer)}"` : ''}>${who ? `<b>${esc(who)}</b>` : ''}<span>${esc(text)}</span></div>`;
}
// "Menunggu" = the other person is away; the message goes out once they are back online.
const msgMeta = (m) => hhmm(m.ts) + (m.mine && !m.deleted ? (m.read && m.room === 'direct' ? ' · Dibaca' : m.delivered ? ' · Terkirim' : m.room !== 'public' && Date.now() - m.ts > 8000 ? ' · Menunggu' : ' · Mengirim…') : '');
function renderTimeline(jump) {
  if (S.view !== 'chat') return;
  const tl = $('#timeline');
  const nearBottom = tl.scrollHeight - tl.scrollTop - tl.clientHeight < 120;
  const items = itemsFor(S.active);
  let h = '', lastDay = '';
  for (const it of items) {
    const d = dayLabel(it.ts);
    if (d !== lastDay) { h += `<div class="day">${d}</div>`; lastDay = d; }
    h += itemHtml(it, !jump && !S.rendered.has(it.id));
  }
  items.forEach((it) => S.rendered.add(it.id));
  const ty = typingNames(S.active);
  if (ty.length) h += `<div class="typing" role="status" aria-label="Sedang mengetik"><span></span><span></span><span></span></div>${S.active === PUBLIC ? `<div class="typing-who">${esc(ty.join(', '))} sedang mengetik</div>` : ''}`;
  if (!items.length && !ty.length) {
    const g = groupOf(S.active);
    h = g ? `<div class="empty"><span class="av grp" style="width:64px;height:64px;border-radius:20px">${ICON.group}</span><h3>${esc(g.name)}</h3><div>${g.left ? 'Belum ada pesan di grup ini.' : 'Pesan grup dikirim langsung ke tiap anggota lewat LAN dan terenkripsi. Anggota yang offline menerimanya saat online lagi.'}</div></div>`
      : S.active === PUBLIC
      ? `<div class="empty"><span class="av public" style="width:64px;height:64px;border-radius:20px">${ICON.mega}</span><h3>Ruang Umum</h3><div>Pesan di sini diterima semua orang yang sedang online di jaringan ini.</div></div>`
      : `<div class="empty">${avatar(S.active, peerName(S.active))}<h3>${esc(peerName(S.active))}</h3><div>Mulai percakapan. Pesan dan file dikirim langsung lewat LAN dan terenkripsi.</div></div>`;
  }
  tl.innerHTML = h;
  if (jump || nearBottom) tl.scrollTo({ top: tl.scrollHeight, behavior: jump ? 'auto' : 'smooth' });
}
function patchTransfer(t) {
  // Update one card in place (progress ticks) instead of redrawing the whole chat.
  const el = document.querySelector(`[data-tid="${t.id}"]`);
  if (el && S.view === 'chat') el.innerHTML = fileCard(t);
  else if (S.view === 'chat' && t.peer === S.active) renderTimeline();
  if (S.view === 'transfers') renderTransfers();
}
$('#timeline').onclick = (e) => {
  const q = e.target.closest('[data-jump]');
  if (q) return jumpTo(q.dataset.jump);
  const a = e.target.closest('[data-mact]');
  if (a) { e.stopPropagation(); return openMsgMenu(a.dataset.mact, a); }
  transferAction(e);
};
// Right click on a computer, long press on a phone.
$('#timeline').addEventListener('contextmenu', (e) => {
  const row = e.target.closest('.mrow[data-mid]');
  if (!row || window.getSelection().toString()) return;
  const m = findMsg(row.dataset.mid);
  if (!m || m.deleted) return;
  e.preventDefault();
  openMsgMenu(m.id, null, e.clientX, e.clientY);
});
function closeMsgMenu() { const m = $('#msgMenu'); if (m) m.remove(); }
function openMsgMenu(id, anchor, x, y) {
  closeMsgMenu(); closeChatMenu();
  const m = findMsg(id);
  if (!m) return;
  const items = [['reply', ICON.reply, 'Balas'], ['copy', ICON.copy, 'Salin teks'], ['me', ICON.trash, 'Hapus untuk saya']];
  if (m.mine) items.push(['all', ICON.trash, m.room !== 'direct' ? 'Hapus untuk semua yang online' : 'Hapus untuk semua']);
  const el = document.createElement('div');
  el.id = 'msgMenu';
  el.className = 'menu cmenu';
  el.setAttribute('role', 'menu');
  el.innerHTML = items.map(([a, ic, t]) => `<button role="menuitem" data-a="${a}"${a === 'all' || a === 'me' ? ' class="dg"' : ''}>${ic}<span>${t}</span></button>`).join('');
  document.body.appendChild(el);
  const r = anchor ? anchor.getBoundingClientRect() : { left: x, right: x, top: y, bottom: y };
  const w = el.offsetWidth, h = el.offsetHeight;
  el.style.left = Math.max(8, Math.min(innerWidth - w - 8, m.mine ? r.right - w : r.left)) + 'px';
  el.style.top = (r.bottom + 6 + h > innerHeight ? Math.max(8, r.top - h - 6) : r.bottom + 6) + 'px';
  el.onclick = async (e) => {
    const it = e.target.closest('[data-a]');
    if (!it) return;
    closeMsgMenu();
    const key = keyOf(m);
    try {
      if (it.dataset.a === 'reply') setReply({ key, id: m.id });
      if (it.dataset.a === 'copy') { await navigator.clipboard.writeText(m.text); toast('Disalin', 'Teks pesan ada di papan klip', 'info'); }
      if (it.dataset.a === 'me') {
        if (!confirm('Hapus pesan ini dari perangkat ini? Orang lain tetap melihatnya.')) return;
        await invoke('delete_message', { id: m.id, all: false });
        S.msgs.set(key, (S.msgs.get(key) || []).filter((x) => x.id !== m.id));
        renderTimeline(); renderContacts();
      }
      if (it.dataset.a === 'all') {
        const note = m.room !== 'direct' ? 'Pesan hilang di perangkat semua orang yang sedang online.' : 'Pesan hilang juga di perangkat penerima. Kalau dia sedang offline, pesan hilang saat dia online lagi.';
        if (!confirm('Hapus pesan ini untuk semua? ' + note)) return;
        await invoke('delete_message', { id: m.id, all: true });
        markDeleted(m.id);
      }
    } catch (x) { err(x); }
  };
  el.querySelector('button').focus();
}
document.addEventListener('click', (e) => { if (!e.target.closest('#msgMenu')) closeMsgMenu(); });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape') { closeMsgMenu(); if (S.replyTo) setReply(null); } });
function markDeleted(id) {
  const m = findMsg(id);
  if (m) { m.deleted = true; m.text = ''; }
  if (S.replyTo && S.replyTo.id === id) setReply(null);
  if (S.view === 'chat') renderTimeline();
  renderContacts();
}
function setReply(r) {
  S.replyTo = r;
  const bar = $('#replyBar');
  if (!r) { bar.hidden = true; bar.innerHTML = ''; return; }
  const m = findMsg(r.id);
  if (!m) { S.replyTo = null; bar.hidden = true; return; }
  bar.innerHTML = `<div class="quote" style="--qc:${m.mine ? 'var(--acc)' : colorOf(m.peer)}"><b>Membalas ${esc(m.mine ? 'diri sendiri' : peerName(m.peer))}</b><span>${esc(m.text.replace(/\s+/g, ' ').slice(0, 160))}</span></div><button class="ib" id="replyX" aria-label="Batal membalas" title="Batal membalas"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18"/></svg></button>`;
  bar.hidden = false;
  $('#replyX').onclick = () => setReply(null);
  $('#msg').focus();
}

async function transferAction(e) {
  const b = e.target.closest('[data-act]');
  if (!b) return;
  const id = b.dataset.id, t = S.transfers.get(id);
  try {
    switch (b.dataset.act) {
      case 'accept': await invoke('accept_file', { id, saveAs: null }); break;
      case 'saveas': {
        const p = await T.dialog.save({ defaultPath: t?.name });
        if (p) await invoke('accept_file', { id, saveAs: p });
        break;
      }
      case 'reject': await invoke('reject_file', { id }); break;
      case 'cancel': await invoke('cancel_transfer', { id }); break;
      case 'open': if (MOBILE) await invoke('open_file', { path: t.path, share: false }); else await T.opener.openPath(t.path); break;
      case 'share': await invoke('open_file', { path: t.path, share: true }); break;
      case 'reveal': await T.opener.revealItemInDir(t.path); break;
    }
  } catch (x) { err(x); }
}

async function send() {
  const box = $('#msg');
  const text = box.value;
  if (!text.trim() || box.disabled) return;
  box.value = '';
  autosize();
  stopTyping();
  const replyTo = S.replyTo && S.replyTo.key === S.active ? S.replyTo.id : null;
  try {
    const m = S.active === PUBLIC ? await invoke('send_public', { text, replyTo })
      : isGroup(S.active) ? await invoke('send_group', { id: gid(S.active), text, replyTo })
      : await invoke('send_direct', { peer: S.active, text, replyTo });
    setReply(null);
    addMessage(m);
  } catch (e) {
    box.value = text;
    autosize();
    err(e);
  }
}
function addMessage(m) {
  const key = keyOf(m);
  const l = S.msgs.get(key) || [];
  if (l.some((x) => x.id === m.id)) return;
  l.push(m);
  S.msgs.set(key, l);
  if (key === S.active && S.view === 'chat') renderTimeline();
  renderContacts();
}
function autosize() {
  const b = $('#msg');
  b.style.height = 'auto';
  b.style.height = Math.min(160, b.scrollHeight) + 'px';
  $('#sendBtn').className = 'pb send ' + (b.value.trim() ? 'pri' : 'sec');
}
let typingSent = false, typingTimer = null;
function stopTyping() {
  clearTimeout(typingTimer);
  if (typingSent) { typingSent = false; if (isGroup(S.active)) return; invoke('send_typing', { peer: S.active === PUBLIC ? null : S.active, typing: false }).catch(() => {}); }
}
$('#msg').addEventListener('input', () => {
  autosize();
  if (!typingSent && $('#msg').value.trim() && !isGroup(S.active)) {
    typingSent = true;
    invoke('send_typing', { peer: S.active === PUBLIC ? null : S.active, typing: true }).catch(() => {});
  }
  clearTimeout(typingTimer);
  typingTimer = setTimeout(stopTyping, 3000);
});
$('#msg').addEventListener('keydown', (e) => {
  // On a phone Enter makes a new line (like other chat apps); the send button sends.
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && !MOBILE) { e.preventDefault(); send(); }
});
$('#sendBtn').onclick = send;

async function offer(paths) {
  if (isRoom(S.active) || !paths?.length) return;
  try {
    const list = await invoke('offer_files', { peer: S.active, paths });
    list.forEach((t) => S.transfers.set(t.id, t));
    renderTimeline();
    renderContacts();
  } catch (e) { err(e); }
}
// A phone's file picker hands over file contents, not paths: copy them into the app's
// staging folder in chunks, then offer the copies.
const CHUNK = 1536 * 1024;
const b64 = (buf) => {
  const u = new Uint8Array(buf);
  let s = '';
  for (let i = 0; i < u.length; i += 32768) s += String.fromCharCode.apply(null, u.subarray(i, i + 32768));
  return btoa(s);
};
async function stageFiles(files) {
  const paths = [];
  const total = files.reduce((a, f) => a + f.size, 0);
  if (total > 20 * 1048576) toast('Menyiapkan file…', `${files.length} file · ${size(total)}`, 'info');
  for (const f of files) {
    const path = await invoke('stage_begin', { name: f.name || 'file' });
    for (let off = 0; off < f.size; off += CHUNK) {
      const buf = await f.slice(off, off + CHUNK).arrayBuffer();
      await invoke('stage_append', { path, data: b64(buf) });
    }
    paths.push(path);
  }
  return paths;
}
function pickFilesMobile() {
  const inp = document.createElement('input');
  inp.type = 'file';
  inp.multiple = true;
  inp.onchange = async () => {
    const files = [...(inp.files || [])];
    if (!files.length) return;
    try { offer(await stageFiles(files)); } catch (e) { err(e); }
  };
  inp.click();
}
async function pickFiles() {
  if (MOBILE) { pickFilesMobile(); return; }
  try {
    const p = await T.dialog.open({ multiple: true, directory: false });
    if (p) offer(Array.isArray(p) ? p : [p]);
  } catch (e) { err(e); }
}
$('#attachBtn').onclick = pickFiles;

// Native drag & drop gives real file paths.
if (!MOBILE) T.webview.getCurrentWebview().onDragDropEvent((ev) => {
  const t = ev.payload.type;
  const can = S.view === 'chat' && !isRoom(S.active);
  if (t === 'enter' || t === 'over') {
    if (can) { $('#drop').hidden = false; $('#dropSub').textContent = `ke ${peerName(S.active)} lewat LAN, terenkripsi`; }
  } else if (t === 'drop') {
    $('#drop').hidden = true;
    if (can) offer(ev.payload.paths);
    else if (isRoom(S.active)) toast('Pilih satu orang', `File dikirim ke satu orang, bukan ke ${isGroup(S.active) ? 'grup' : 'Ruang Umum'}`, 'warn');
  } else {
    $('#drop').hidden = true;
  }
});

// ---------- views ----------
function setView(v) {
  S.view = v;
  if (MOBILE && v !== 'chat') mDeeper();
  document.querySelectorAll('.nav').forEach((b) => b.classList.toggle('on', b.dataset.view === v));
  $('#chatView').hidden = v !== 'chat';
  $('#transfersView').hidden = v !== 'transfers';
  $('#settingsView').hidden = v !== 'settings';
  $('#phoneView').hidden = v !== 'phone';
  $('#discoverView').hidden = v !== 'discover';
  clearInterval(S.phoneTimer);
  if (v === 'phone') { renderPhone(); S.phoneTimer = setInterval(() => renderPhone(true), 2000); }
  if (v === 'transfers') renderTransfers();
  if (v === 'settings') renderSettings();
  if (v === 'discover') renderDiscover();
  renderContacts();
}
document.querySelectorAll('.nav').forEach((b) => (b.onclick = () => {
  if (MOBILE) { if (b.dataset.view === 'chat') mHome(); else setView(b.dataset.view); return; }
  b.dataset.view === 'chat' ? openChat(S.active) : setView(b.dataset.view);
}));

// ---------- Aplikasi lain (Discover) ----------
// Daftar diambil dari server (discover.json) HANYA saat menu ini dibuka. Tidak ada yang
// dibuka otomatis: tautan dibuka di browser hanya saat pengguna menekan "Buka".
const DISCOVER_LEAD = 'Aplikasi lain dari pembuat Sapaku. Tautan dibuka di browser saat kamu menekan Buka.';
const DISCOVER_URL = 'https://sapaku.temuhati.site/discover.json';
let discoverSeq = 0;
async function renderDiscover() {
  const box = $('#discoverView');
  const seq = ++discoverSeq;
  box.innerHTML = `<h2 data-drag>Aplikasi lain</h2><p class="lead">${DISCOVER_LEAD}</p><div class="dstate"><svg class="spin" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-9-9"/></svg>Memuat daftar…</div>`;
  let d;
  try {
    const r = await fetch(DISCOVER_URL + '?t=' + Date.now(), { cache: 'no-store' });
    if (!r.ok) throw new Error('HTTP ' + r.status);
    d = await r.json();
  } catch (e) { d = { error: String(e) }; }
  if (seq !== discoverSeq || S.view !== 'discover') return;
  const apps = (d && Array.isArray(d.apps) ? d.apps : []).filter((a) => a && a.name && /^https:\/\//i.test(a.url || ''));
  const title = (d && d.title) || 'Aplikasi lain';
  let body;
  if (d && d.error && !apps.length) body = `<div class="dstate">Tidak bisa memuat daftar. Periksa koneksi internet lalu coba lagi.<button class="pb sec" id="dRetry">Coba lagi</button></div>`;
  else if (!apps.length) body = `<div class="dstate">Belum ada aplikasi untuk ditampilkan.</div>`;
  else body = `<div class="dgrid">${apps.map((a, i) => {
    let host = ''; try { host = new URL(a.url).host; } catch (_) { /* dilewati */ }
    let src = ''; try { src = a.logo ? new URL(a.logo, DISCOVER_URL).href : ''; } catch (_) { /* tanpa logo */ }
    const letter = `<span class="dlogo">${esc((a.name.trim()[0] || '?').toUpperCase())}</span>`;
    const logo = /^https:\/\//.test(src) ? `<img class="dlogo" src="${esc(src)}" alt="" data-dl="${esc((a.name.trim()[0] || '?').toUpperCase())}">` : letter;
    return `<div class="dcard" style="animation-delay:${i * 0.05}s">${logo}<div class="dmeta"><span class="dname">${esc(a.name)}</span>${a.description ? `<span class="ddesc">${esc(a.description)}</span>` : ''}<span class="dhost">${esc(host)}</span></div><button class="pb pri" data-durl="${i}">Buka</button></div>`;
  }).join('')}</div><p class="dfoot">Daftar ini diambil dari sapaku.temuhati.site saat menu dibuka.</p>`;
  box.innerHTML = `<h2 data-drag>${esc(title)}</h2><p class="lead">${DISCOVER_LEAD}</p>${body}`;
  const r = $('#dRetry'); if (r) r.onclick = renderDiscover;
  // logo gagal dimuat: ganti dengan huruf pertama nama
  box.querySelectorAll('img.dlogo').forEach((im) => (im.onerror = () => { const s = document.createElement('span'); s.className = 'dlogo'; s.textContent = im.dataset.dl; im.replaceWith(s); }));
  box.querySelectorAll('[data-durl]').forEach((b) => (b.onclick = () => {
    const url = apps[+b.dataset.durl].url;
    T.opener.openUrl(url).catch(err);
  }));
}

function renderTransfers() {
  const list = [...S.transfers.values()].sort((a, b) => b.ts - a.ts);
  const row = (t) => {
    const dir = t.direction === 'out' ? 'Ke ' : 'Dari ';
    return `<div class="xrow" data-tid="${t.id}" style="animation-delay:0s"><div class="meta"><span class="cs">${dir}${esc(peerName(t.peer))} · ${hhmm(t.ts)}</span>${fileCard(t).replace('class="fc', 'style="width:100%;max-width:none;box-shadow:none" class="fc')}</div></div>`;
  };
  $('#transfersView').innerHTML = `<h2 data-drag>Transfer file</h2><p class="lead">File disimpan ke <span class="mono selectable">${esc(S.downloadDir)}</span>${MOBILE ? '' : ' · <a href="#" id="openDl">Buka folder</a>'}</p>${list.length ? list.map(row).join('') : `<div class="empty" style="margin-top:80px"><h3>Belum ada transfer</h3><div>${MOBILE ? 'Buka chat dengan seseorang lalu ketuk tombol + untuk mengirim file.' : 'Seret file ke jendela chat untuk mengirim.'}</div></div>`}`;
  if (!MOBILE) $('#openDl').onclick = (e) => { e.preventDefault(); T.opener.openPath(S.downloadDir).catch(err); };
}
$('#transfersView').onclick = transferAction;

function renderSettings() {
  const me = S.me;
  $('#settingsView').innerHTML = `<h2 data-drag>Pengaturan</h2><p class="lead">Profil ini terlihat oleh semua orang di jaringan yang sama.</p>
  <div class="form">
    <div class="row prof" style="gap:14px;align-items:flex-end"><button class="avbtn" id="fPhoto" type="button" title="${me.photo ? 'Ganti foto' : 'Tambah foto'}" aria-label="${me.photo ? 'Ganti foto' : 'Tambah foto'}">${avatar(me.id, me.name)}<span class="avcam">${ICON.cam}</span></button>
      <div class="field grow"><label for="fName">Nama tampilan</label><input id="fName" maxlength="48" value="${esc(me.name)}"></div>
      <div class="field" style="width:150px"><label for="fStatus">Status</label><select id="fStatus">${Object.entries(STATUS_ID).map(([k, v]) => `<option value="${k}"${k === me.status ? ' selected' : ''}>${v}</option>`).join('')}</select></div>
      <button class="pb pri" id="fSave">Simpan</button></div>
    <div class="cs" style="margin-top:-6px">Ketuk foto untuk ${me.photo ? 'mengganti' : 'menambah'} foto profil.${me.photo ? ' <button class="linkbtn" id="fPhotoDel" type="button">Hapus foto</button>' : ''}</div>
    <div class="field"><span class="flabel">Folder unduhan</span><div class="row"><input id="fDir" readonly value="${esc(S.downloadDir)}" style="flex:1">${MOBILE ? '' : '<button class="pb sec" id="fDirBtn">Ubah…</button>'}</div></div>
    <div class="field"><label for="fTheme">Tema</label><select id="fTheme"><option value="system">Ikuti sistem</option><option value="light">Terang</option><option value="dark">Gelap</option></select></div>
    <div class="field"><label for="fIp">Tambah perangkat lewat IP</label><div class="row"><input id="fIp" placeholder="contoh 192.168.1.24" style="flex:1"><button class="pb sec" id="fIpBtn">Hubungkan</button></div><span class="cs" style="display:block;margin-top:6px">Untuk jaringan yang memblokir penemuan otomatis atau beda subnet.</span></div>
    <div class="box"><div class="meta"><span class="ct">Alamat IP ${MOBILE ? 'HP' : 'komputer'} ini</span><span class="mono selectable" id="myIps">…</span><span class="cs">Bagikan alamat ini jika orang lain tidak bisa menemukan Anda otomatis.</span></div></div>
    <div class="box">${ICON.lock}<div class="meta"><span class="ct">Sidik jari kunci Anda</span><span class="mono selectable">${esc(me.fingerprint)}</span></div><span class="cs">Port ${me.tcpPort}</span></div>
    <div class="box"><div class="meta"><span class="ct">Bunyi pesan masuk</span><span class="cs">Bunyi singkat khas ${APP_NAME} saat pesan baru masuk. Chat yang dibisukan tetap diam.</span></div><button class="pb sec" id="fSoundTest" type="button">Coba</button><label class="swl" title="Bunyi pesan"><input type="checkbox" id="fSound" aria-label="Bunyi pesan masuk"${S.sound ? ' checked' : ''}><span class="tg"></span></label></div>
    <div class="box"><div class="meta"><span class="ct">Bersihkan kontak</span><span class="cs">Hapus semua kontak yang sedang offline beserta chatnya, misalnya kontak lama yang ganti nama atau ID. Hanya di perangkat ini; tidak ada yang diberi tahu. Satu kontak bisa dihapus dari menu ⋯ di chatnya.</span></div><button class="pb sec" id="fForget" type="button">Hapus yang offline</button></div>
    ${MOBILE ? `<div class="box"><div class="meta"><span class="ct">Satu akun dengan komputer</span><span class="cs">Pindai QR dari komputer supaya chat HP dan komputer tersinkron.</span></div><button class="pb pri" id="fGoLink" type="button">Tautkan</button></div>` : ''}
    <div class="box"><div class="meta"><span class="ct">Cadangan chat</span><span class="cs">Simpan riwayat chat ke satu file .sapaku, atau gabungkan file itu ke perangkat ini. Pesan yang sudah ada tidak ditimpa. File dan foto tidak ikut.</span></div><button class="pb sec" id="fExport" type="button">Ekspor semua</button><button class="pb sec" id="fImport" type="button">Impor…</button></div>
    ${ANDROID ? `<div class="box"><div class="meta"><span class="ct">Latar belakang</span><span class="cs" id="bgState">…</span></div><button class="pb sec" id="fBg" type="button">Ubah</button></div>` : ''}
    <div class="box"><div class="meta"><span class="ct">${APP_NAME} <span id="appVer"></span></span><span class="cs" id="updState">${MOBILE ? 'Versi baru dari sapaku.temuhati.site, dipasang lewat APK' : 'Update otomatis dari sapaku.temuhati.site'}</span></div><button class="pb sec" id="fUpd">Periksa update</button></div>
  </div>`;
  const savePhoto = async (jpeg) => {
    try { S.me = await invoke('set_photo', { jpeg }); renderMe(); renderContacts(); renderSettings(); toast('Tersimpan', jpeg ? 'Foto profil diperbarui' : 'Foto profil dihapus'); } catch (e) { err(e); }
  };
  $('#fPhoto').onclick = () => choosePhoto((pic) => savePhoto(pic.jpeg));
  if ($('#fPhotoDel')) $('#fPhotoDel').onclick = () => savePhoto(null);
  $('#fTheme').value = S.theme;
  $('#fTheme').onchange = (e) => { S.theme = e.target.value; localStorage.setItem('theme', S.theme); applyTheme(); };
  $('#fSave').onclick = async () => {
    try { S.me = await invoke('set_profile', { name: $('#fName').value, status: $('#fStatus').value }); renderMe(); toast('Tersimpan', 'Profil diperbarui'); renderSettings(); } catch (e) { err(e); }
  };
  if (!MOBILE) $('#fDirBtn').onclick = async () => {
    const d = await T.dialog.open({ directory: true });
    if (d) { try { await invoke('set_download_dir', { dir: d }); S.downloadDir = d; renderSettings(); } catch (e) { err(e); } }
  };
  $('#fIpBtn').onclick = async () => {
    const b = $('#fIpBtn'); b.disabled = true;
    try { const id = await invoke('connect_ip', { addr: $('#fIp').value }); await refreshPeers(); toast('Terhubung', peerName(id)); openChat(id); } catch (e) { err(e); } finally { b.disabled = false; }
  };
  if ($('#fGoLink')) $('#fGoLink').onclick = () => setView('phone');
  $('#fExport').onclick = () => exportChats('all', false);
  $('#fImport').onclick = importChats;
  $('#fForget').onclick = forgetOfflineUi;
  $('#fUpd').onclick = () => checkUpdate(true);
  if (S.updNote) $('#updState').textContent = S.updNote;
  $('#fSoundTest').onclick = () => chime(true);
  $('#fSound').onchange = (e) => {
    S.sound = e.target.checked;
    localStorage.setItem('sound', S.sound ? '1' : '0');
    if (ANDROID) invoke('mobile', { cmd: 'setSound', args: { on: S.sound } }).catch(() => {});
    if (S.sound) chime(true);
  };
  if (ANDROID) {
    $('#fBg').onclick = () => showBgChooser();
    invoke('mobile', { cmd: 'getBgMode' }).then((r) => {
      const el = $('#bgState');
      if (el && r) el.textContent = r.mode === 'always' ? 'Jalan terus: pesan dan panggilan tetap masuk saat aplikasi ditutup' : r.mode === 'open' ? 'Hanya saat aplikasi dibuka: hemat baterai' : 'Belum dipilih';
    }).catch(() => {});
  }
  invoke('local_ips').then((ips) => { const el = $('#myIps'); if (el) el.textContent = ips.join(', ') || 'Tidak terhubung ke jaringan'; });
  T.app.getVersion().then((v) => { const el = $('#appVer'); if (el) el.textContent = 'versi ' + v; });
}

// ---------- satu akun: perangkat tertaut, kode angka, pemindai QR ----------
// Shown inside "Sambungkan HP" so everything about linking phones lives in one menu.
function linkHtml(own, nearby) {
  return `<div class="sec-label" style="padding-left:0">SATU AKUN DI BANYAK PERANGKAT</div>
    <div class="cs">${own.length ? `Tertaut: ${own.map((i) => `<b>${esc(S.peers.get(i)?.name || 'Perangkat lain')}</b> ${S.peers.get(i)?.online ? '(terhubung)' : '(tidak terlihat sekarang)'}`).join(', ')}.` : 'Belum ada perangkat lain yang tertaut.'} Chat tersinkron saat perangkat ada di Wi-Fi/LAN yang sama, dan orang lain melihat semuanya sebagai satu kontak.</div>
    ${MOBILE ? `<div class="row" style="gap:8px;margin-top:10px"><button class="pb pri" id="lkScan" type="button">Pindai QR dari komputer</button></div>` : ''}
    <div class="row" style="gap:8px;flex-wrap:wrap;margin-top:10px;align-items:center">${MOBILE ? '' : `<button class="pb sec" id="lkShow" type="button">Tampilkan kode angka</button><span class="mono selectable" id="lkCode" style="font-size:20px;letter-spacing:3px">${esc(S.lkShown || '')}</span>`}</div>
    <div class="row" style="gap:8px;flex-wrap:wrap;margin-top:10px"><select id="lkHost" style="min-width:150px">${nearby.length ? nearby.map((p) => `<option value="${esc(p.id)}">${esc(p.name)}</option>`).join('') : '<option value="">Tidak ada perangkat terlihat</option>'}</select><input id="lkIn" inputmode="numeric" maxlength="6" placeholder="Kode 6 angka" style="width:130px"><button class="pb ${MOBILE ? 'sec' : 'pri'}" id="lkJoin" type="button"${nearby.length ? '' : ' disabled'}>Gabung ke akun itu</button></div>
    <div class="cs" style="margin-top:6px">Tanpa QR: di perangkat A tekan "Tampilkan kode angka"; di perangkat B pilih A, ketik kodenya, lalu Gabung. Kode berlaku 5 menit dan salah 3 kali akan hangus. B memakai akun A; chat yang sudah ada di B tetap ada dan digabung.</div>
    ${own.length ? '<div class="row" style="margin-top:8px"><button class="pb sec" id="lkLeave" type="button">Lepas perangkat ini dari akun</button></div>' : ''}`;
}
function bindLink(rerender) {
  const root = $('#phoneView');
  const done = async (p) => { S.me = p; toast('Tertaut', 'Perangkat ini sekarang satu akun dengan perangkat itu. Chat sedang disinkronkan.', 'info'); reloadAll(0); };
  if ($('#lkShow')) $('#lkShow').onclick = async () => { try { const c = await invoke('link_start'); S.lkShown = c.slice(0, 3) + ' ' + c.slice(3); $('#lkCode').textContent = S.lkShown; } catch (e) { err(e); } };
  if ($('#lkJoin')) $('#lkJoin').onclick = async () => {
    const b = $('#lkJoin'); b.disabled = true;
    try { await done(await invoke('link_device', { host: $('#lkHost').value, code: $('#lkIn').value })); } catch (e) { err(e); b.disabled = false; }
  };
  if ($('#lkLeave')) $('#lkLeave').onclick = async () => {
    if (!confirm('Lepas perangkat ini dari akun? Chat yang sudah tersinkron tetap ada di sini, tetapi perangkat ini tidak lagi dianggap satu akun.')) return;
    try { S.me = await invoke('unlink'); toast('Terlepas', 'Perangkat ini kembali menjadi akun sendiri.', 'info'); reloadAll(0); } catch (e) { err(e); }
  };
  if ($('#lkScan')) $('#lkScan').onclick = () => scanLinkQr(done);
  void root; void rerender;
}
// QR from the computer: http://<ip>:<webport>/?k=..&a=1&h=<computer id>&t=<chat port>&c=<6 digit code>
function parseLinkQr(text) {
  try {
    const u = new URL(String(text).trim());
    const q = u.searchParams;
    if (q.get('a') !== '1' || !q.get('h') || !q.get('t') || !/^\d{6}$/.test(q.get('c') || '')) return null;
    return { host: q.get('h'), addr: `${u.hostname}:${q.get('t')}`, code: q.get('c') };
  } catch { return null; }
}
async function scanLinkQr(done) {
  const box = document.createElement('div');
  box.className = 'modal-back';
  box.style.cssText = 'position:fixed;inset:0;z-index:50;background:#000;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:12px;color:#fff';
  box.innerHTML = '<video playsinline muted style="width:100%;max-height:70vh;object-fit:cover"></video><div id="scanMsg" style="padding:0 20px;text-align:center">Arahkan kamera ke kode QR di komputer (menu Sambungkan HP).</div><button class="pb sec" id="scanX" type="button">Batal</button>';
  document.body.appendChild(box);
  const video = box.querySelector('video');
  let stream = null, stop = false;
  const close = () => { stop = true; if (stream) stream.getTracks().forEach((t) => t.stop()); box.remove(); };
  box.querySelector('#scanX').onclick = close;
  const say = (t) => { const m = box.querySelector('#scanMsg'); if (m) m.textContent = t; };
  try {
    stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: 'environment' }, audio: false });
  } catch (e) { say('Kamera tidak bisa dibuka: izinkan akses kamera untuk Sapaku, atau pakai kode angka.'); return; }
  video.srcObject = stream;
  await video.play().catch(() => {});
  const canvas = document.createElement('canvas');
  const det = 'BarcodeDetector' in window ? new BarcodeDetector({ formats: ['qr_code'] }) : null;
  while (!stop) {
    await new Promise((r) => setTimeout(r, 200));
    if (stop || !video.videoWidth) continue;
    let text = null;
    try {
      if (det) { const r = await det.detect(video); text = r[0]?.rawValue || null; }
      else if (window.jsQR) {
        canvas.width = video.videoWidth; canvas.height = video.videoHeight;
        const c = canvas.getContext('2d', { willReadFrequently: true });
        c.drawImage(video, 0, 0);
        const img = c.getImageData(0, 0, canvas.width, canvas.height);
        text = window.jsQR(img.data, img.width, img.height)?.data || null;
      }
    } catch (_) { /* next frame */ }
    if (!text) continue;
    const info = parseLinkQr(text);
    if (!info) { say('Ini bukan kode QR Sapaku untuk satu akun. Pakai kode dari menu Sambungkan HP di komputer.'); continue; }
    say('Menyambung ke komputer…');
    try {
      stop = true;
      await invoke('connect_ip', { addr: info.addr });
      const p = await invoke('link_device', { host: info.host, code: info.code });
      close();
      await done(p);
    } catch (e) { close(); err(e); }
    return;
  }
}

// Android app: no phone server here, so this menu links this phone to a computer.
async function renderPhoneMobile() {
  let own = [];
  try { own = await invoke('own_devices'); } catch (_) { /* older core */ }
  const nearby = [...S.peers.values()].filter((p) => p.online && !isOwn(p.id));
  const sig = own.join() + nearby.map((p) => p.id + p.name).join() + (S.me?.account || '');
  if (arguments[0] && sig === S.phoneSig) return;
  S.phoneSig = sig;
  const keep = { code: $('#lkIn')?.value || '', host: $('#lkHost')?.value || '' };
  $('#phoneView').innerHTML = `<h2 data-drag>Sambungkan HP</h2><p class="lead">Jadikan HP ini satu akun dengan komputer Anda. Di komputer buka menu <b>Sambungkan HP</b>, lalu pindai kode QR-nya dari sini.</p><div class="form">${linkHtml(own, nearby)}</div>`;
  if (keep.code && $('#lkIn')) $('#lkIn').value = keep.code;
  if (keep.host && $('#lkHost')) $('#lkHost').value = keep.host;
  bindLink();
}

// ---------- sambungkan HP (Sapaku Web) ----------
async function renderPhone(poll) {
  if (MOBILE) return renderPhoneMobile(poll);
  let st;
  try { st = await invoke('web_status'); } catch (e) {
    $('#phoneView').innerHTML = `<h2 data-drag>Sambungkan HP</h2><p class="lead">${esc(e)}</p>`;
    return;
  }
  // Polling: redraw only when something changed, so nothing flickers.
  if (S.rejoin && (Date.now() > S.rejoin.until || !st.guests.some((g) => g.id === S.rejoin.id) || !st.enabled)) S.rejoin = null;
  // One account: a phone that scans this QR becomes the same account as this computer.
  const acct = S.phoneAcct !== false;
  let own = [];
  try { own = await invoke('own_devices'); } catch (_) { /* older core */ }
  const nearby = [...S.peers.values()].filter((p) => p.online && !isOwn(p.id));
  if (acct && st.enabled && (!S.linkCode || Date.now() - S.linkAt > 4 * 60 * 1000)) { try { S.linkCode = await invoke('link_start'); S.linkAt = Date.now(); } catch (_) { S.linkCode = ''; } }
  const sig = JSON.stringify(st) + (S.phoneUrl || '') + JSON.stringify(S.rejoin) + acct + (S.linkCode || '') + own.join() + nearby.map((p) => p.id + p.name).join() + (S.lkShown || '');
  if (poll && sig === S.phoneSig) return;
  S.phoneSig = sig;
  if (!st.urls.includes(S.phoneUrl)) S.phoneUrl = st.urls[0] || '';
  const url = S.phoneUrl;
  let qr = st.qrSvg;
  const rj = S.rejoin && url ? url.replace(/\/\?k=.*/, '') + '/?r=' + S.rejoin.code : '';
  const acctUrl = acct && S.linkCode && url ? `${url}&a=1&h=${S.me.id}&t=${S.me.tcpPort}&c=${S.linkCode}` : '';
  if (rj) { try { qr = await invoke('qr_svg', { text: rj }); } catch { qr = null; } }
  else if (acctUrl) { try { qr = await invoke('qr_svg', { text: acctUrl }); } catch { qr = null; } }
  else if (url && url !== st.urls[0]) { try { qr = await invoke('qr_svg', { text: url }); } catch { qr = null; } }
  const keep = { code: $('#lkIn')?.value || '', host: $('#lkHost')?.value || '' };
  const shown = url.replace(/\?k=.*/, '');
  const guests = st.guests.map((g) => `<div class="pg">${avatar(g.id, g.name, g.connected ? 'online' : g.running ? 'away' : null, true)}<div class="meta"><span class="ct">${esc(g.name)}</span><span class="cs">${g.connected ? 'Sedang membuka Sapaku' : g.running ? 'Halaman ditutup, masih tersambung' : 'Offline'}</span></div>${g.connected ? '' : `<button class="pb sec" data-rj="${g.id}" data-name="${esc(g.name)}">Masuk lagi</button>`}<button class="pb danger" data-rm="${g.id}" data-name="${esc(g.name)}">Putuskan</button></div>`).join('');
  const steps = ['HP tersambung ke Wi-Fi yang sama dengan komputer ini', 'Android: Pindai QR di menu Sambungkan HP aplikasi Sapaku. iPhone/lainnya: buka Kamera, arahkan ke kode QR, ketuk tautannya', 'iPhone/lainnya: isi nama, lalu Masuk (Android langsung tertaut)'].map((t, i) => `<div class="ps"><span class="pn">${i + 1}</span>${t}</div>`).join('');
  $('#phoneView').innerHTML = `<div class="phone-wrap">
    <div class="phone-left">
      <div class="eyebrow">SAMBUNGKAN HP</div>
      <h2 data-drag>Sambungkan HP Anda</h2>
      <p class="lead">Satu kode QR untuk semua HP. <b>Android</b>: buka aplikasi Sapaku, menu Sambungkan HP, lalu Pindai QR. <b>iPhone atau HP tanpa aplikasi</b>: arahkan Kamera ke kode ini, Sapaku terbuka di browser dan chat lewat komputer ini. Dengan sakelar "satu akun" menyala, HP apa pun yang memindai jadi satu akun dengan komputer ini.</p>
      <div class="psteps">${steps}</div>
      <label class="toggle"><input type="checkbox" id="phoneAcct"${acct ? ' checked' : ''}><span class="tg"></span><span><b>Jadikan satu akun dengan komputer ini</b><span class="cs" style="display:block">HP yang memindai QR ikut memakai akun komputer ini: chat tersinkron dan orang lain melihat Anda sebagai satu kontak. Hati-hati: siapa pun yang memindai kode ini bisa membaca semua chat Anda. Kode sekali pakai. Matikan untuk HP tamu yang hanya menumpang chat.</span></span></label>
      <label class="toggle"><input type="checkbox" id="webOn"${st.enabled ? ' checked' : ''}><span class="tg"></span><span><b>Sapaku Web aktif</b><span class="cs" style="display:block">Matikan kalau tidak mau ada HP yang tersambung lewat komputer ini.</span></span></label>
      <div class="sec-label" style="padding-left:0">TERSAMBUNG LEWAT KOMPUTER INI</div>
      ${guests || '<div class="cs">Belum ada HP yang tersambung.</div>'}
      ${linkHtml(own, nearby)}
      ${st.enabled && st.localUrl ? `<div class="cs" style="margin-top:10px">HP yang sudah masuk otomatis pindah ke alamat tetap <span class="mono selectable">${esc(st.localUrl.replace(/\/$/, ''))}</span>, jadi tetap tersambung walau alamat IP komputer ini berubah. Kalau HP tetap tidak bisa membuka Sapaku, ketuk Masuk lagi.</div>` : ''}
    </div>
    <div class="phone-right">
      ${st.enabled && url ? `<div class="qr">${qr || ''}<span class="scan"></span></div>
      ${rj ? `<div class="cs"><b>Masuk lagi untuk ${esc(S.rejoin.name)}</b><br>Pindai dengan HP itu. Nama, chat, dan file-nya tetap. Berlaku 15 menit, sekali pakai.</div>
      <div class="url mono selectable">Kode: ${esc(S.rejoin.code)}</div>
      <button class="pb sec" id="rjDone">Kembali ke kode HP baru</button>` : `<div class="cs">${acctUrl ? 'Satu akun: kode berganti setelah dipakai satu HP atau setelah 5 menit' : 'Kode berganti setelah dipakai satu HP'}</div>
      <div class="url mono selectable">${esc(shown)}</div>`}
      ${st.urls.length > 1 ? `<select id="webUrl" aria-label="Alamat jaringan">${st.urls.map((u) => `<option value="${esc(u)}"${u === url ? ' selected' : ''}>${esc(u.replace(/^http:\/\//, '').replace(/[:/?].*/, ''))}</option>`).join('')}</select>` : ''}
      ${rj ? '' : '<button class="pb sec" id="webCode">Buat kode baru</button>'}` : `<div class="qr off">${st.enabled ? 'Komputer ini belum tersambung ke jaringan' : 'Sapaku Web sedang mati'}</div>`}
    </div>
  </div>`;
  if (keep.code && $('#lkIn')) $('#lkIn').value = keep.code;
  if (keep.host && $('#lkHost')) $('#lkHost').value = keep.host;
  bindLink();
  $('#phoneAcct').onchange = (e) => { S.phoneAcct = e.target.checked; renderPhone(); };
  const on = $('#webOn');
  on.onchange = async () => { try { await invoke('web_set_enabled', { enabled: on.checked }); renderPhone(); } catch (e) { err(e); } };
  if ($('#webCode')) $('#webCode').onclick = async () => { await invoke('web_new_code'); renderPhone(); toast('Kode baru', 'Kode QR lama tidak bisa dipakai lagi'); };
  if ($('#webUrl')) $('#webUrl').onchange = (e) => { S.phoneUrl = e.target.value; renderPhone(); };
  if ($('#rjDone')) $('#rjDone').onclick = () => { S.rejoin = null; renderPhone(); };
  $('#phoneView').querySelectorAll('[data-rj]').forEach((b) => (b.onclick = async () => {
    try {
      const code = await invoke('web_rejoin_code', { id: b.dataset.rj });
      S.rejoin = { id: b.dataset.rj, name: b.dataset.name, code, until: Date.now() + 15 * 60 * 1000 };
      renderPhone();
    } catch (e) { err(e); }
  }));
  $('#phoneView').querySelectorAll('[data-rm]').forEach((b) => (b.onclick = async () => {
    if (!confirm(`Putuskan ${b.dataset.name}? HP itu harus memindai kode QR lagi untuk masuk, dan riwayat chat-nya di komputer ini dihapus.`)) return;
    try { await invoke('web_remove_guest', { id: b.dataset.rm }); renderPhone(); } catch (e) { err(e); }
  }));
}

// ---------- me ----------
function renderMe() {
  $('#meBtn').innerHTML = avatar(S.me.id, S.me.name, S.me.status);
  $('#meBtn').title = `${S.me.name} · ${STATUS_ID[S.me.status]}`;
}
$('#meBtn').onclick = (e) => { e.stopPropagation(); $('#statusMenu').hidden = !$('#statusMenu').hidden; };
document.addEventListener('click', () => ($('#statusMenu').hidden = true));
$('#statusMenu').onclick = async (e) => {
  const b = e.target.closest('[data-status]');
  if (!b) return;
  try { S.me = await invoke('set_profile', { name: S.me.name, status: b.dataset.status }); renderMe(); } catch (x) { err(x); }
};

// ---------- profile photo ----------
// Any picture becomes a small square JPEG (fits one network frame), cropped to the middle.
// Data URLs, not blob: URLs, because the app's content policy only allows data: images.
const readDataUrl = (blob) => new Promise((ok, bad) => { const r = new FileReader(); r.onload = () => ok(r.result); r.onerror = () => bad(r.error); r.readAsDataURL(blob); });
async function shrinkPhoto(file) {
  const url = await readDataUrl(file);
  const img = await new Promise((ok, bad) => { const i = new Image(); i.onload = () => ok(i); i.onerror = () => bad(new Error('File ini bukan gambar yang bisa dibuka')); i.src = url; });
  const side = Math.min(img.naturalWidth, img.naturalHeight);
  for (const [px, q] of [[320, 0.85], [256, 0.8], [192, 0.75], [160, 0.65]]) {
      const c = document.createElement('canvas');
      c.width = c.height = px;
      c.getContext('2d').drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, 0, 0, px, px);
      const blob = await new Promise((ok) => c.toBlob(ok, 'image/jpeg', q));
      if (blob && blob.size <= 46 * 1024) return { jpeg: [...new Uint8Array(await blob.arrayBuffer())], url: await readDataUrl(blob) };
    }
    throw new Error('Foto terlalu besar');
}
// Opens the picker; done({ jpeg, url }) with the shrunk picture.
function choosePhoto(done) {
  const inp = document.createElement('input');
  inp.type = 'file';
  inp.accept = 'image/*';
  inp.onchange = async () => {
    const f = inp.files && inp.files[0];
    if (!f) return;
    try { done(await shrinkPhoto(f)); } catch (e) { err(e.message || e); }
  };
  inp.click();
}

// ---------- first run: ask for a name (and offer a photo) ----------
function showWelcome() {
  const box = $('#welcome');
  const W = { photo: null }; // { jpeg, url } picked here, saved together with the name
  const name = $('#wName'), go = $('#wGo'), av = $('#wAv'), hint = $('#wPhotoHint');
  const draw = () => {
    av.style.background = W.photo ? `${colorOf(S.me.id)} center/cover no-repeat url(${W.photo.url})` : colorOf(S.me.id);
    av.textContent = W.photo ? '' : initials(name.value.trim() || '?');
    hint.textContent = W.photo ? 'Foto siap. Ketuk lagi untuk mengganti.' : 'Tambah foto supaya rekan mudah mengenali Anda. Boleh dilewati.';
    go.disabled = !name.value.trim();
  };
  name.value = '';
  name.oninput = draw;
  name.onkeydown = (e) => { if (e.key === 'Enter' && !go.disabled) go.click(); };
  $('#wPhoto').onclick = () => choosePhoto((pic) => { W.photo = pic; draw(); });
  go.onclick = async () => {
    go.disabled = true;
    try {
      S.me = await invoke('set_profile', { name: name.value, status: S.me.status });
      if (W.photo) {
        try { S.me = await invoke('set_photo', { jpeg: W.photo.jpeg }); } catch (e) { err(e); }
      }
      renderMe();
      renderContacts();
      box.hidden = true;
      toast(`Halo, ${S.me.name}`, 'Rekan di jaringan yang sama sekarang bisa melihat Anda.');
    } catch (e) { err(e); go.disabled = false; }
  };
  box.hidden = false;
  draw();
  setTimeout(() => name.focus(), 50);
}

// ---------- updates ----------
function renderUpdate() {
  const u = S.upd, el = $('#updateCard');
  if (!['avail', 'down', 'ready'].includes(u.state)) { el.innerHTML = ''; return; }
  const sub = u.state === 'down' ? `Mengunduh… ${Math.floor(u.pct)}%` : u.state === 'ready' ? 'Siap dipasang, chat tidak hilang' : (u.notes || 'Versi baru tersedia');
  el.innerHTML = `<div class="card"><div class="r1" style="gap:10px"><div class="card-ico${u.state === 'down' ? ' float' : ''}">${ICON.down}</div><div class="meta"><span class="ct">${APP_NAME} ${esc(u.version)} tersedia</span><span class="cs">${esc(sub)}</span></div></div>${u.state === 'down' ? `<div class="bar"><i style="width:${u.pct}%"></i></div>` : `<button class="pb pri" id="updBtn">${u.state === 'ready' ? 'Mulai ulang & pasang' : 'Update sekarang'}</button>`}</div>`;
  const b = $('#updBtn');
  if (b) b.onclick = u.mobile ? openApkPage : u.state === 'ready' ? relaunch : downloadUpdate;
}
// "0.1.10" > "0.1.9"
function newerVersion(a, b) {
  const pa = String(a).split(/[.-]/).map((x) => parseInt(x, 10) || 0), pb = String(b).split(/[.-]/).map((x) => parseInt(x, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) { if ((pa[i] || 0) !== (pb[i] || 0)) return (pa[i] || 0) > (pb[i] || 0); }
  return false;
}
// Android: tidak ada update otomatis di dalam aplikasi. Versi terbaru dibaca dari server,
// lalu APK diunduh lewat browser dan dipasang menimpa versi ini (chat tetap ada).
async function checkMobileUpdate(manual) {
  lastCheck = Date.now();
  try {
    const [latest, current] = await Promise.all([invoke('mobile_latest_version'), T.app.getVersion()]);
    if (latest && newerVersion(latest, current)) {
      S.upd = { state: 'avail', version: latest, current, notes: 'Unduh APK lalu pasang, chat tetap aman', mobile: true };
      renderUpdate();
      if (manual || shownFor !== latest) showUpdateModal();
    } else {
      setUpdNote(`Sudah versi terbaru (${current}), diperiksa ${hhmm(Date.now())}`);
      if (manual) toast('Sudah versi terbaru', `${APP_NAME} ${current} tidak perlu diperbarui`);
    }
  } catch (e) {
    setUpdNote(`Tidak bisa memeriksa update ${hhmm(Date.now())}, dicoba lagi nanti`);
    if (manual) toast('Tidak bisa memeriksa update', 'Periksa koneksi internet, lalu coba lagi.', 'warn');
  }
}
// Shown under the version in Settings, so a quiet check is still visible.
function setUpdNote(t) {
  S.updNote = t;
  const el = $('#updState');
  if (el && S.upd.state !== 'avail') el.textContent = t;
}
async function openApkPage() {
  try { await invoke('mobile_open_update', { version: S.upd.version }); hideUpdateModal(); } catch (e) { err(e); }
}
let lastCheck = 0, shownFor = '';
async function checkUpdate(manual) {
  if (MOBILE) return checkMobileUpdate(manual);
  if (!T.updater) return;
  lastCheck = Date.now();
  try {
    const up = await T.updater.check();
    if (up) {
      if (S.upd.state === 'down' || S.upd.state === 'ready') return;
      S.upd = { state: 'avail', version: up.version, current: up.currentVersion, notes: (up.body || '').trim(), obj: up };
      renderUpdate();
      // muncul langsung di depan, sekali per versi per sesi (atau setiap kali diperiksa manual)
      if (manual || shownFor !== up.version) showUpdateModal();
    } else {
      setUpdNote(`Sudah versi terbaru, diperiksa ${hhmm(Date.now())}`);
      if (manual) toast('Sudah versi terbaru', `${APP_NAME} tidak perlu diperbarui`);
    }
  } catch (e) {
    if (!manual) return;
    const msg = String(e).toLowerCase();
    if (msg.includes('pubkey') || msg.includes('public key') || msg.includes('signature') || msg.includes('base64')) {
      toast('Update otomatis belum aktif', 'Versi ini belum punya kunci update. Pasang versi berikutnya secara manual sekali, setelah itu update cukup sekali klik.', 'info');
    } else if (msg.includes('404') || msg.includes('valid release json') || msg.includes('not found')) {
      toast('Belum ada versi baru', `Server update belum berisi rilis. Anda sudah memakai versi terbaru ${APP_NAME}.`, 'info');
    } else if (msg.includes('network') || msg.includes('dns') || msg.includes('connect') || msg.includes('timed out') || msg.includes('error sending request')) {
      toast('Tidak bisa menghubungi server update', 'Periksa koneksi internet, lalu coba lagi.', 'warn');
    } else {
      toast('Tidak bisa memeriksa update', String(e), 'warn');
    }
  }
}
function showUpdateModal() {
  const u = S.upd;
  shownFor = u.version;
  $('#updTitle').textContent = `${APP_NAME} ${u.version} sudah siap`;
  $('#updVer').textContent = u.current ? `Anda memakai versi ${u.current}. Chat dan file Anda tetap aman.` : 'Chat dan file Anda tetap aman.';
  $('#updNotes').textContent = u.mobile ? 'Ketuk Unduh, buka file APK yang terunduh, lalu pilih Perbarui. Kalau diminta, izinkan browser memasang aplikasi.' : u.notes && !/^lihat catatan rilis/i.test(u.notes) ? u.notes : '';
  $('#updBar').hidden = true;
  $('#updNow').disabled = false; $('#updLater').disabled = false;
  $('#updNow').textContent = u.mobile ? 'Unduh' : 'Update sekarang';
  $('#updModal').hidden = false;
  $('#updNow').focus();
}
function hideUpdateModal() { $('#updModal').hidden = true; }
$('#updLater').onclick = hideUpdateModal;
$('#updModal').onclick = (e) => { if (e.target.id === 'updModal' && S.upd.state === 'avail') hideUpdateModal(); };
document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !$('#updModal').hidden && S.upd.state === 'avail') hideUpdateModal(); });
$('#updNow').onclick = async () => {
  if (S.upd.mobile) { openApkPage(); return; }
  $('#updNow').disabled = true; $('#updLater').disabled = true;
  $('#updNow').textContent = 'Mengunduh…';
  $('#updBar').hidden = false;
  await downloadUpdate();
  if (S.upd.state === 'ready') relaunch();
  else { hideUpdateModal(); }
};
async function downloadUpdate() {
  const u = S.upd;
  let total = 0, got = 0;
  S.upd = { ...u, state: 'down', pct: 0 }; renderUpdate();
  try {
    await u.obj.download((ev) => {
      if (ev.event === 'Started') total = ev.data.contentLength || 0;
      if (ev.event === 'Progress') { got += ev.data.chunkLength; S.upd.pct = total ? got / total * 100 : 50; renderUpdate(); const bi = $('#updBar i'); if (bi) bi.style.width = S.upd.pct + '%'; const nb = $('#updNow'); if (nb && nb.disabled) nb.textContent = `Mengunduh… ${Math.floor(S.upd.pct)}%`; }
    });
    S.upd.state = 'ready'; renderUpdate();
  } catch (e) { S.upd.state = 'avail'; renderUpdate(); err(e); }
}
async function relaunch() {
  $('#restartTitle').textContent = `Memasang ${APP_NAME} ${S.upd.version}…`;
  $('#restart').hidden = false;
  try { await S.upd.obj.install(); await T.process.relaunch(); } catch (e) { $('#restart').hidden = true; hideUpdateModal(); S.upd.state = 'avail'; renderUpdate(); err(e); }
}

// ---------- Android: background choice and notification taps ----------
function showBgChooser(first) {
  const box = $('#bgModal');
  $('#bgTag').textContent = first ? 'Notifikasi pesan' : 'Latar belakang';
  const pick = async (mode) => {
    box.querySelectorAll('button').forEach((b) => { b.disabled = true; });
    try {
      await notifyPermission();
      await invoke('mobile', { cmd: 'setBgMode', args: { mode } });
      box.hidden = true;
      toast(mode === 'always' ? 'Sapaku jalan terus' : 'Hanya saat dibuka', mode === 'always' ? 'Kalau HP menawarkan izin baterai, pilih Izinkan supaya Sapaku tidak dihentikan.' : 'Pesan baru masuk saat Sapaku dibuka. Bisa diubah di Pengaturan.', 'info');
      if (S.view === 'settings') renderSettings();
    } catch (e) { err(e); }
    box.querySelectorAll('button').forEach((b) => { b.disabled = false; });
  };
  $('#bgAlways').onclick = () => pick('always');
  $('#bgOpen').onclick = () => pick('open');
  $('#bgLater').hidden = !!first;
  $('#bgLater').onclick = () => { box.hidden = true; };
  box.hidden = false;
}
async function androidResume() {
  if (!ANDROID || document.hidden) return;
  try {
    const r = await invoke('mobile', { cmd: 'takeOpenChat' });
    if (r && r.key && (r.key === PUBLIC || S.peers.has(r.key) || !!groupOf(r.key))) await openChat(r.key);
    else if (chatVisible(S.active)) invoke('mobile', { cmd: 'clearNotif', args: { key: S.active } }).catch(() => {});
  } catch (_) { /* older shell */ }
}
if (ANDROID) document.addEventListener('visibilitychange', androidResume);

// ---------- core events ----------
async function refreshPeers() {
  const list = await invoke('list_peers');
  list.forEach((p) => S.peers.set(p.id, p));
  renderContacts();
}
// My account changed or chats arrived from another of my devices: reload what is on screen.
let reloadTimer = null;
function reloadAll(fresh) {
  clearTimeout(reloadTimer);
  reloadTimer = setTimeout(async () => {
    try {
      S.me = await invoke('get_profile');
      renderMe();
      const open = S.active;
      S.msgs.clear(); S.loaded.clear();
      (await invoke('list_groups')).forEach((g) => S.groups.set(g.id, g));
      await refreshPeers();
      await Promise.all([...S.groups.keys()].map((id) => loadHistory('g:' + id).then((h) => mergeHistory('g:' + id, h)).catch(() => {})));
      if (S.view === 'chat') await openChat(S.peers.has(open) ? canon(open) : open, false);
      if (S.view === 'settings') renderSettings();
      if (fresh) toast('Chat tersinkron', `${fresh} pesan baru dari perangkat Anda yang lain`, 'info');
    } catch (_) { /* try again on the next event */ }
  }, 400);
}
const speedTrack = new Map();
function onEvent(ev) {
  switch (ev.type) {
    case 'peer': {
      const prev = S.peers.get(ev.id);
      S.peers.set(ev.id, ev);
      calls.peerChanged(ev);
      if (prev && prev.online !== ev.online && !ev.online) S.typing.forEach((m) => m.delete(ev.id));
      renderContacts();
      if (S.active === ev.id || S.active === PUBLIC || (groupOf(S.active)?.members || []).includes(ev.id)) renderHead();
      break;
    }
    case 'message': {
      const key = keyOf(ev);
      const t = S.typing.get(key); if (t) { clearTimeout(t.get(ev.peer)); t.delete(ev.peer); }
      const visible = chatVisible(key);
      if (!visible) S.unread.set(key, (S.unread.get(key) || 0) + 1);
      addMessage(ev);
      if (visible) markRead();
      if (!visible) alertNew(key, key === PUBLIC ? `${peerName(ev.peer)} · Ruang Umum` : isGroup(key) ? `${peerName(ev.peer)} · ${chatName(key)}` : peerName(ev.peer), ev.text);
      break;
    }
    case 'group': {
      const k = 'g:' + ev.id;
      const before = S.groups.get(ev.id);
      S.groups.set(ev.id, ev);
      if (!S.loaded.has(k)) loadHistory(k).then((h) => { mergeHistory(k, h); renderContacts(); if (S.active === k) renderTimeline(); }).catch(() => {});
      const me = S.me?.id;
      if (!before && !ev.left && ev.admin !== me) toast(ev.name, `${peerName(ev.admin)} menambahkan Anda ke grup`, 'info');
      if (before && !before.left && ev.left && !ev.members.includes(me)) toast(ev.name, 'Anda sudah tidak ada di grup ini', 'warn');
      renderContacts();
      if (S.active === k) { renderHead(); applyComposer(); }
      if (openGroupId === ev.id && !$('#groupModal').hidden) openGroupInfo(ev.id);
      break;
    }
    case 'read': {
      for (const id of ev.msgIds) {
        const m = findMsg(id);
        if (!m) continue;
        m.read = true; m.delivered = true;
        const el = document.querySelector(`[data-mid="${id}"] .tm`);
        if (el) el.textContent = msgMeta(m);
      }
      break;
    }
    case 'deleted': markDeleted(ev.msgId); break;
    case 'account': case 'synced': reloadAll(ev.type === 'synced' ? ev.newMessages : 0); break;
    case 'delivered': {
      let dm = null;
      for (const l of S.msgs.values()) { const m = l.find((x) => x.id === ev.msgId); if (m) { m.delivered = true; dm = m; } }
      const el = document.querySelector(`[data-mid="${ev.msgId}"] .tm`);
      if (el && dm) el.textContent = msgMeta(dm);
      break;
    }
    case 'typing': {
      const key = ev.room === 'public' ? PUBLIC : ev.peer;
      const map = S.typing.get(key) || new Map();
      clearTimeout(map.get(ev.peer));
      if (ev.typing) map.set(ev.peer, setTimeout(() => { map.delete(ev.peer); renderContacts(); if (S.active === key) renderTimeline(); }, 6000));
      else map.delete(ev.peer);
      S.typing.set(key, map);
      renderContacts();
      if (S.active === key) renderTimeline();
      break;
    }
    case 'transfer': {
      const prev = S.transfers.get(ev.id);
      // speed estimate for the progress line
      if (ev.state === 'active') {
        const now = performance.now(), s = speedTrack.get(ev.id);
        if (s && now - s.t > 400) { const bps = (ev.doneBytes - s.b) / ((now - s.t) / 1000); ev.speed = size(Math.max(0, bps)) + '/dtk'; speedTrack.set(ev.id, { t: now, b: ev.doneBytes, speed: ev.speed }); }
        else if (!s) speedTrack.set(ev.id, { t: now, b: ev.doneBytes });
        else ev.speed = s.speed;
      }
      S.transfers.set(ev.id, ev);
      $('#xferDot').hidden = ![...S.transfers.values()].some((t) => t.state === 'active' || t.state === 'offered');
      if (!prev) {
        if (ev.state === 'offered') {
          if (!chatVisible(ev.peer)) S.unread.set(ev.peer, (S.unread.get(ev.peer) || 0) + 1);
          toast(`${peerName(ev.peer)} mengirim file`, `${ev.name} · ${size(ev.size)}`, 'info');
          if (!chatVisible(ev.peer)) alertNew(ev.peer, `${peerName(ev.peer)} ingin mengirim file`, `${ev.name} · ${size(ev.size)}`);
        }
        renderContacts();
        if (S.view === 'chat' && S.active === ev.peer) renderTimeline();
        if (S.view === 'transfers') renderTransfers();
        break;
      }
      if (prev.state !== ev.state) {
        if (ev.state === 'done') toast(ev.direction === 'out' ? 'File terkirim' : 'File tersimpan', `${ev.name} · hash cocok`);
        if (ev.state === 'rejected' && ev.direction === 'out') toast('File ditolak', `${peerName(ev.peer)} menolak ${ev.name}`, 'warn');
        if (ev.state === 'failed') toast('Transfer gagal', `${ev.name}: ${ev.error || ''}`, 'bad');
      }
      patchTransfer(ev);
      break;
    }
    case 'signal':
      calls.onSignal(ev.peer, ev.data);
      break;
    case 'keyChanged':
      toast('Kunci kontak berubah', `${ev.name} tersambung dengan kunci berbeda dari sebelumnya. Pastikan ini orang yang sama.`, 'warn');
      break;
  }
}

// ---------- window dragging ----------
// The whole top area (rail, list title, chat header, thin top strip) moves the window,
// not just a few pixels. Buttons and text inside keep working.
const appWin = MOBILE ? null : T.window.getCurrentWindow();
document.addEventListener('mousedown', (e) => {
  if (MOBILE || e.button !== 0 || !e.target.closest('[data-drag]')) return;
  if (e.target.closest('button, a, input, textarea, select, .bub, .fc, .selectable, .enc, [role=menu]')) return;
  e.preventDefault();
  if (e.detail === 2) appWin.toggleMaximize();
  else appWin.startDragging();
});

// ---------- start ----------
(async function init() {
  if (navigator.userAgent.includes('Mac')) document.body.classList.add('mac');
  applyTheme();
  try {
    S.me = await invoke('get_profile');
    S.downloadDir = await invoke('download_dir');
    try { (await invoke('contact_prefs')).forEach((p) => S.prefs.set(p.key, p)); } catch (_) { /* first run */ }
    renderMe();
    await T.event.listen('core', (e) => onEvent(e.payload));
    try {
      (await invoke('list_groups')).forEach((g) => S.groups.set(g.id, g));
      await Promise.all([...S.groups.keys()].map((id) => loadHistory('g:' + id).then((h) => mergeHistory('g:' + id, h)).catch(() => {})));
    } catch (_) { /* older core */ }
    await refreshPeers();
    (await invoke('list_transfers')).forEach((t) => S.transfers.set(t.id, t));
    await openChat(PUBLIC, !MOBILE);
    if (S.me.needsName) showWelcome();
    if (ANDROID) {
      const r = await invoke('mobile', { cmd: 'getBgMode' }).catch(() => null);
      if (r && r.sound === false && S.sound) invoke('mobile', { cmd: 'setSound', args: { on: true } }).catch(() => {});
      if (r && !S.sound) invoke('mobile', { cmd: 'setSound', args: { on: false } }).catch(() => {});
      if (r && !r.mode) {
        // after the name screen, so the two never stack
        const ask = () => ($('#welcome').hidden ? showBgChooser(true) : setTimeout(ask, 800));
        ask();
      }
      androidResume();
    }
  } catch (e) { err(e); }
  // periksa update saat aplikasi dibuka, tiap 3 jam, dan saat jendela kembali aktif (paling sering tiap 30 menit)
  setTimeout(() => checkUpdate(false), 1500);
  setInterval(() => checkUpdate(false), 3 * 3600 * 1000);
  window.addEventListener('focus', () => { if (Date.now() - lastCheck > 30 * 60 * 1000) checkUpdate(false); });
  // di HP aplikasi jarang "focus"; periksa juga saat dibuka lagi dari latar belakang
  if (MOBILE) document.addEventListener('visibilitychange', () => { if (!document.hidden && Date.now() - lastCheck > 30 * 60 * 1000) checkUpdate(false); });
})();
