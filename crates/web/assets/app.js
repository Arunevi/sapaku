// Sapaku Web: the phone UI. Talks to the Sapaku desktop app over a WebSocket.
'use strict';
const $ = (s) => document.querySelector(s);
const PUBLIC = 'public';
const PALETTE = ['#8B5CF6', '#3B82F6', '#EC4899', '#0EA5E9', '#F97316', '#10B981', '#6366F1', '#E11D48', '#14B8A6', '#A855F7'];
const STATUS_ID = { online: 'Online', busy: 'Sibuk', away: 'Pergi', offline: 'Offline' };
const ICON = {
  check: '<svg viewBox="0 0 24 24"><path d="m5 12 5 5 9-10"/></svg>',
  checks: '<svg viewBox="0 0 24 24"><path d="m2 12 5 5 9-10M12 16l1 1 9-10"/></svg>',
  clock: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="8"/><path d="M12 8v4l3 2"/></svg>',
  mega: '<svg viewBox="0 0 24 24" style="stroke:#fff;stroke-width:2.2"><path d="M4 10v4M8 8v8l9 4V4L8 8"/></svg>',
  sun: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>',
  moon: '<svg viewBox="0 0 24 24"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>',
  group: '<svg viewBox="0 0 24 24" style="stroke:#fff;stroke-width:2.2"><circle cx="9" cy="8" r="3.2"/><path d="M3 20a6 6 0 0 1 12 0M16 4.5a3.2 3.2 0 0 1 0 6.3M18 14a6 6 0 0 1 3 6"/></svg>',
  img: '<svg viewBox="0 0 24 24"><rect x="3" y="3" width="18" height="18" rx="3"/><circle cx="9" cy="9" r="2"/><path d="m21 15-5-5L5 21"/></svg>',
};

const S = {
  replyTo: null, // { key, id } while answering a message
  found: [], // message search results
  me: null, host: '',
  peers: new Map(),
  groups: new Map(), // id -> Group
  msgs: new Map(), // key -> [ChatMessage]
  transfers: new Map(),
  uploads: new Map(), // local id -> {peer, name, size, sent, ts}
  typing: new Map(), // key -> Map(peerId -> timer)
  lastRead: JSON.parse(localStorage.getItem('lastRead') || '{}'),
  seenFiles: Number(localStorage.getItem('seenFiles') || 0),
  rendered: new Set(),
  active: null,
  tab: 'Chats',
  q: '',
  theme: localStorage.getItem('theme') || 'auto',
};

// ---------- helpers ----------
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const hash = (s) => [...String(s)].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7);
const colorOf = (id) => PALETTE[hash(id) % PALETTE.length];
const initials = (n) => (n || '?').trim().split(/\s+/).slice(0, 2).map((w) => w[0]).join('').toUpperCase() || '?';
const hhmm = (ts) => new Date(ts).toLocaleTimeString('id-ID', { hour: '2-digit', minute: '2-digit' });
const dayLabel = (ts) => {
  const d = new Date(ts), t = new Date(), y = new Date(); y.setDate(t.getDate() - 1);
  if (d.toDateString() === t.toDateString()) return 'Hari ini';
  if (d.toDateString() === y.toDateString()) return 'Kemarin';
  return d.toLocaleDateString('id-ID', { day: 'numeric', month: 'long', year: d.getFullYear() === t.getFullYear() ? undefined : 'numeric' });
};
const listTime = (ts) => {
  if (!ts) return '';
  const d = new Date(ts), t = new Date();
  if (d.toDateString() === t.toDateString()) return hhmm(ts);
  return dayLabel(ts) === 'Kemarin' ? 'Kemarin' : d.toLocaleDateString('id-ID', { day: 'numeric', month: 'short' });
};
const fmtSize = (b) => b < 1024 ? b + ' B' : b < 1048576 ? (b / 1024).toFixed(0) + ' KB' : b < 1073741824 ? (b / 1048576).toFixed(1).replace('.', ',') + ' MB' : (b / 1073741824).toFixed(2).replace('.', ',') + ' GB';
const extOf = (n) => { const e = (n.split('.').pop() || '').toUpperCase(); return e && e !== n.toUpperCase() ? e.slice(0, 4) : 'FILE'; };
const isImg = (n) => /\.(jpe?g|png|gif|webp|heic)$/i.test(n);
// Linked devices: devices with the same account are one person (my own ones are hidden).
const accOf = (id) => S.peers.get(id)?.account || null;
const isOwn = (id) => !!S.me && !!accOf(id) && accOf(id) === S.me.account;
const devicesOf = (id) => { const a = accOf(id); return !a || isOwn(id) ? [id] : [...S.peers.values()].filter((p) => p.account === a).map((p) => p.id); };
const canon = (id) => { const d = devicesOf(id); return d.length > 1 ? d.slice().sort()[0] : id; };
const anyOnline = (id) => devicesOf(id).some((d) => S.peers.get(d)?.online);
const keyOf = (m) => (m.room === 'group' ? 'g:' + m.group : m.room === 'public' ? PUBLIC : canon(m.peer));
const isGroup = (k) => typeof k === 'string' && k.startsWith('g:');
const gid = (k) => k.slice(2);
const groupOf = (k) => S.groups.get(gid(k));
const groupAv = (sm) => `<span class="av${sm ? ' sm' : ''} grp">${ICON.group}</span>`;
const chatName = (k) => (k === PUBLIC ? 'Ruang Umum' : isGroup(k) ? groupOf(k)?.name || 'Grup' : peerName(k));
const peerName = (id) => (S.me && id === S.me.id ? 'Kamu' : S.peers.get(id)?.name || 'Tidak dikenal');
const peerSt = (p) => (p && anyOnline(p.id) ? p.status : 'offline');
const photoOf = (id) => (S.me && id === S.me.id ? S.me.photo : S.peers.get(id)?.photo) || '';
const avatar = (id, name, st, sm) => {
  const ph = photoOf(id);
  const bg = ph ? `${colorOf(id)} center/cover no-repeat url(${ph})` : `linear-gradient(135deg,${colorOf(id)},${colorOf(id)}cc)`;
  return `<span class="av${sm ? ' sm' : ''}" style="background:${bg}">${ph ? '' : esc(initials(name))}${st ? `<span class="dot ${st}"></span>` : ''}</span>`;
};
const linkify = (s) => esc(s).replace(/(https?:\/\/[^\s<]+)/g, '<a href="$1" target="_blank" rel="noopener">$1</a>');
const standalone = () => navigator.standalone || matchMedia('(display-mode: standalone)').matches;

// ---------- theme ----------
const mq = matchMedia('(prefers-color-scheme: dark)');
function applyTheme() {
  const dark = S.theme === 'dark' || (S.theme === 'auto' && mq.matches);
  document.documentElement.classList.toggle('dark', dark);
  $('#themeBtn').innerHTML = dark ? ICON.sun : ICON.moon;
  document.querySelectorAll('meta[name=theme-color]').forEach((m) => m.setAttribute('content', dark ? '#0C0E11' : '#F4F5F7'));
}
mq.addEventListener('change', applyTheme);
function setTheme(t) { S.theme = t; localStorage.setItem('theme', t); applyTheme(); if (S.tab === 'Me') renderMe(); }
$('#themeBtn').onclick = () => setTheme(document.documentElement.classList.contains('dark') ? 'light' : 'dark');

// ---------- toasts ----------
function toast(t1, t2, opts = {}) {
  const el = document.createElement(opts.onClick ? 'button' : 'div');
  el.className = 'toast' + (opts.bad ? ' bad' : '');
  el.innerHTML = `${opts.av || ''}<div style="flex:1;min-width:0"><div class="t1">${esc(t1)}</div><div class="t2">${esc(t2)}</div></div>`;
  if (opts.onClick) el.onclick = () => { opts.onClick(); el.remove(); };
  $('#toasts').prepend(el);
  while ($('#toasts').children.length > 3) $('#toasts').lastChild.remove();
  setTimeout(() => { el.classList.add('out'); setTimeout(() => el.remove(), 320); }, opts.ms || 3200);
}
const fail = (e) => toast('Gagal', String(e && e.message ? e.message : e), { bad: true });

// ---------- calls (telpon & video call, shared with the app: /call.js) ----------
const calls = window.SapakuCall({
  send: (peer, obj) => call('signal', { peer, text: JSON.stringify(obj) }),
  name: (id) => S.peers.get(id)?.name || 'Tidak dikenal',
  avatar: (id) => avatar(id, peerName(id)),
  online: (id) => !!S.peers.get(id)?.online,
  self: () => S.me?.id || '',
  groupMembers: (gid) => S.groups.get(gid)?.members || [],
  groupName: (gid) => S.groups.get(gid)?.name || 'Grup',
  ongoingChanged: (gid) => { if (S.active === 'g:' + gid) renderHead(); },
  toast: (t1, t2, kind) => toast(t1, t2, { bad: kind === 'bad', ms: 5000 }),
  hostName: () => S.host,
  // Microphone and camera need HTTPS: open the computer's HTTPS page, still signed in.
  secure: async (params) => {
    try {
      const r = await fetch('/api/secure', { method: 'POST', cache: 'no-store' });
      const j = await r.json().catch(() => ({}));
      if (!r.ok) throw new Error(j.error || 'Komputer tidak menjawab');
      location.href = j.url + '#' + params;
      return true;
    } catch (e) {
      toast('Mode aman belum bisa dipakai', String(e && e.message ? e.message : e), { bad: true, ms: 6000 });
      return false;
    }
  },
});
let resumed = false;

// ---------- screens ----------
function show(id) {
  for (const s of ['join', 'main', 'chat']) $('#' + s).hidden = s !== id && !(id === 'chat' && s === 'main');
}
function anim(el, cls, ms) { el.classList.add(cls); setTimeout(() => el.classList.remove(cls), ms); }

// ---------- connection ----------
let ws = null, wsReady = false, rid = 0, retry = 0, retryTimer = null;
const pending = new Map();
function call(op, args = {}, timeout = 15000) {
  return new Promise((res, rej) => {
    if (!ws || !wsReady) return rej(new Error('Belum tersambung ke komputer'));
    const re = ++rid;
    pending.set(re, { res, rej });
    ws.send(JSON.stringify({ re, op, ...args }));
    setTimeout(() => { if (pending.delete(re)) rej(new Error('Komputer tidak menjawab')); }, timeout);
  });
}
function connBanner(text) {
  $('#conn').hidden = !text;
  if (text) $('#connText').textContent = text;
}
function connect() {
  clearTimeout(retryTimer);
  if (ws && ws.readyState <= 1) return;
  const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
  ws = new WebSocket(`${proto}//${location.host}/ws`);
  ws.onopen = () => { wsReady = true; retry = 0; connBanner(''); };
  ws.onmessage = (e) => {
    let m; try { m = JSON.parse(e.data); } catch { return; }
    if (m.re) { const p = pending.get(m.re); if (p) { pending.delete(m.re); m.ok ? p.res(m.data) : p.rej(new Error(m.error)); } return; }
    if (m.ev === 'init') onInit(m);
    else if (m.ev === 'core') onCore(m.data);
    else if (m.ev === 'removed') { ws.onclose = null; ws.close(); toast('Terputus', 'Perangkat ini dikeluarkan dari komputer', { bad: true, ms: 6000 }); setTimeout(() => location.reload(), 1500); }
  };
  ws.onclose = () => {
    wsReady = false;
    for (const p of pending.values()) p.rej(new Error('Sambungan terputus'));
    pending.clear();
    if (document.hidden) return; // reconnect when the page is shown again
    connBanner('Menyambung ulang ke komputer…');
    retry = Math.min(retry + 1, 6);
    retryTimer = setTimeout(async () => {
      // Still signed in? (The computer may have removed this phone.)
      try { const r = await fetch('/api/me', { cache: 'no-store' }); if (r.status === 401) return location.reload(); } catch {}
      connect();
    }, [0, 500, 1000, 2000, 4000, 8000, 10000][retry]);
  };
}
document.addEventListener('visibilitychange', () => {
  if (!document.hidden && S.me && (!ws || ws.readyState > 1)) { connBanner('Menyambung…'); connect(); }
  if (!document.hidden && S.active) markRead(S.active);
});

async function onInit(m) {
  S.me = m.me; S.host = m.host;
  S.peers = new Map(m.peers.map((p) => [p.id, p]));
  S.transfers = new Map(m.transfers.map((t) => [t.id, t]));
  S.groups = new Map((m.groups || []).map((g) => [g.id, g]));
  const keys = [PUBLIC, ...S.peers.keys(), ...[...S.groups.keys()].map((id) => 'g:' + id)];
  await Promise.all(keys.map(async (k) => {
    try { S.msgs.set(k, await loadHistory(k)); } catch {}
  }));
  renderAll();
  // Arrived from the plain page to call or answer with the microphone.
  if (!resumed && location.hash.length > 1) {
    resumed = true;
    const params = location.hash.slice(1);
    history.replaceState(null, '', location.pathname);
    calls.resume(params);
  }
}

function loadHistory(k) {
  return isGroup(k) ? call('groupHistory', { id: gid(k), limit: 200 }) : call('history', { peer: k === PUBLIC ? null : k, limit: 200 });
}

// My account changed or chats arrived from another of my devices: load them again.
let reloadTimer = null;
function reloadAll(fresh) {
  clearTimeout(reloadTimer);
  reloadTimer = setTimeout(async () => {
    try {
      S.me = await call('profile', { name: S.me.name });
      const keys = [PUBLIC, ...[...S.peers.keys()].filter((i) => !isOwn(i) && canon(i) === i), ...[...S.groups.keys()].map((id) => 'g:' + id)];
      S.msgs = new Map();
      await Promise.all(keys.map(async (k) => { try { S.msgs.set(k, await loadHistory(k)); } catch {} }));
      renderAll();
      if (fresh) toast('Chat tersinkron', `${fresh} pesan baru dari perangkat kamu yang lain`);
    } catch {}
  }, 400);
}
function onCore(ev) {
  switch (ev.type) {
    case 'group': {
      const k = 'g:' + ev.id;
      const before = S.groups.get(ev.id);
      S.groups.set(ev.id, ev);
      if (!S.msgs.has(k)) { S.msgs.set(k, []); loadHistory(k).then((h) => { S.msgs.set(k, h); renderList(); if (S.active === k) renderTimeline(); }).catch(() => {}); }
      if (!before && !ev.left && ev.admin !== S.me?.id) toast(ev.name, `${peerName(ev.admin)} menambahkanmu ke grup`, { av: groupAv(true), onClick: () => openChat(k) });
      if (before && !before.left && ev.left && ev.admin !== S.me?.id && !ev.members.includes(S.me?.id)) toast(ev.name, 'Kamu sudah tidak ada di grup ini', { av: groupAv(true) });
      renderList();
      if (S.active === k) renderHead();
      if (!$('#groupSheet').hidden && openGroupId === ev.id) openGroupInfo(ev.id);
      break;
    }
    case 'signal': calls.onSignal(ev.peer, ev.data); break;
    case 'account': case 'synced': reloadAll(ev.type === 'synced' ? ev.newMessages : 0); break;
    case 'peer': {
      const before = S.peers.get(ev.id);
      S.peers.set(ev.id, ev);
      calls.peerChanged(ev);
      if (!before && !S.msgs.has(ev.id)) call('history', { peer: ev.id, limit: 200 }).then((h) => { S.msgs.set(ev.id, h); renderList(); }).catch(() => {});
      renderList();
      if (S.active === ev.id) renderHead();
      break;
    }
    case 'message': {
      const k = keyOf(ev);
      const arr = S.msgs.get(k) || [];
      if (!arr.some((x) => x.id === ev.id)) arr.push(ev);
      S.msgs.set(k, arr);
      stopTyping(k, ev.peer);
      if (!ev.mine) {
        const here = S.active === k && !document.hidden;
        if (here) markRead(k);
        else {
          const who = k === PUBLIC || isGroup(k) ? `${peerName(ev.peer)} · ${chatName(k)}` : peerName(ev.peer);
          const av = k === PUBLIC ? `<span class="av sm public">${ICON.mega}</span>` : isGroup(k) ? groupAv(true) : avatar(ev.peer, peerName(ev.peer), null, true);
          toast(who, ev.text, { av, onClick: () => openChat(k) });
        }
      }
      renderList();
      if (S.active === k) renderTimeline();
      break;
    }
    case 'read': {
      for (const arr of S.msgs.values()) for (const m of arr) if (ev.msgIds.includes(m.id)) { m.read = true; m.delivered = true; }
      if (S.active) renderTimeline();
      break;
    }
    case 'deleted': {
      const m = findMsg(ev.msgId);
      if (m) { m.deleted = true; m.text = ''; }
      if (S.replyTo && S.replyTo.id === ev.msgId) setReply(null);
      renderList();
      if (S.active) renderTimeline();
      break;
    }
    case 'delivered': {
      for (const arr of S.msgs.values()) { const m = arr.find((x) => x.id === ev.msgId); if (m) m.delivered = true; }
      if (S.active) renderTimeline();
      break;
    }
    case 'typing': {
      const k = ev.room === 'public' ? PUBLIC : ev.peer;
      if (ev.typing) {
        const map = S.typing.get(k) || new Map();
        clearTimeout(map.get(ev.peer));
        map.set(ev.peer, setTimeout(() => stopTyping(k, ev.peer), 6000));
        S.typing.set(k, map);
        renderList();
        if (S.active === k) renderTimeline();
      } else stopTyping(k, ev.peer);
      break;
    }
    case 'transfer': {
      const before = S.transfers.get(ev.id);
      S.transfers.set(ev.id, ev);
      if (ev.direction === 'in' && ev.state === 'offered' && !before && S.active !== ev.peer) {
        toast(peerName(ev.peer), `Mengirim file ${ev.name}`, { av: avatar(ev.peer, peerName(ev.peer), null, true), onClick: () => openChat(ev.peer) });
      }
      if (before && before.state !== ev.state && ev.state === 'failed') toast('Transfer gagal', ev.error || ev.name, { bad: true });
      updateTransfer(ev);
      break;
    }
  }
}

function stopTyping(k, peer) {
  const map = S.typing.get(k);
  if (!map || !map.has(peer)) return;
  clearTimeout(map.get(peer)); map.delete(peer);
  renderList();
  if (S.active === k) renderTimeline();
}

// ---------- read state ----------
function markRead(k) {
  const arr = S.msgs.get(k) || [];
  const last = arr.length ? arr[arr.length - 1].ts : Date.now();
  if ((S.lastRead[k] || 0) < last) { S.lastRead[k] = last; localStorage.setItem('lastRead', JSON.stringify(S.lastRead)); }
  renderDots();
  // The sender sees "dibaca" once the chat is really on screen.
  if (k !== PUBLIC && !isGroup(k) && !document.hidden && wsReady && arr.some((m) => !m.mine && !m.read && !m.deleted)) {
    call('read', { peer: k }).then((n) => { if (n) arr.forEach((m) => { if (!m.mine) m.read = true; }); }).catch(() => {});
  }
}
document.addEventListener('visibilitychange', () => { if (S.active && !document.hidden) markRead(S.active); });
const unread = (k) => (S.msgs.get(k) || []).filter((m) => !m.mine && m.ts > (S.lastRead[k] || 0)).length;

// ---------- list ----------
const live = (c) => (c.public ? true : c.g ? !c.g.left : !!(c.p && anyOnline(c.p.id)));
function chats() {
  const out = [{ key: PUBLIC, name: 'Ruang Umum', sub: 'Semua orang di jaringan', public: true }];
  for (const p of S.peers.values()) if (!isOwn(p.id) && canon(p.id) === p.id) out.push({ key: p.id, name: p.name, p });
  for (const g of S.groups.values()) out.push({ key: 'g:' + g.id, name: g.name, g, sub: g.left ? 'Kamu sudah keluar' : `${g.members.length} anggota` });
  for (const c of out) {
    const arr = S.msgs.get(c.key) || [];
    const lastM = arr[arr.length - 1];
    const lastT = [...S.transfers.values()].filter((t) => !c.public && !c.g && t.peer === c.key).sort((a, b) => a.ts - b.ts).pop();
    c.last = lastM && (!lastT || lastM.ts >= lastT.ts) ? { ts: lastM.ts, text: (lastM.mine ? 'Kamu: ' : c.public || c.g ? peerName(lastM.peer).split(' ')[0] + ': ' : '') + (lastM.deleted ? 'Pesan dihapus' : lastM.text) } : lastT ? { ts: lastT.ts, text: (lastT.direction === 'out' ? 'Kamu mengirim ' : 'File: ') + lastT.name } : null;
    c.unread = unread(c.key);
  }
  const rest = out.slice(1).sort((a, b) => (live(b) - live(a)) || ((b.last?.ts || 0) - (a.last?.ts || 0)) || a.name.localeCompare(b.name));
  return [out[0], ...rest];
}
function renderList() {
  if (!S.me) return;
  const online = [...S.peers.values()].filter((p) => p.online).length;
  $('#lanLine').innerHTML = `<span class="sdot online live"></span>Lewat ${esc(S.host)} · ${online} online`;
  const q = S.q.trim().toLowerCase();
  const list = chats().filter((c) => !q || c.name.toLowerCase().includes(q));
  const row = (c, i) => {
    const ty = S.typing.get(c.key);
    const typing = ty && ty.size ? (c.public ? `${peerName([...ty.keys()][0])} mengetik…` : 'mengetik…') : '';
    const av = c.public ? `<span class="av public">${ICON.mega}</span>` : c.g ? groupAv() : avatar(c.key, c.name, peerSt(c.p));
    const pv = typing ? `<div class="pv ty">${esc(typing)}</div>` : `<div class="pv">${esc(c.last ? c.last.text : c.public || c.g ? c.sub : STATUS_ID[peerSt(c.p)])}</div>`;
    return `<button class="ci up${!c.public && !live(c) ? ' off' : ''}" style="animation-delay:${Math.min(i, 10) * 0.04}s" data-key="${esc(c.key)}">${av}<div class="meta"><div class="r1"><span class="nm">${esc(c.name)}</span><span class="tm">${listTime(c.last?.ts)}</span></div><div class="r1">${pv}${c.unread ? `<span class="badge${c.public ? ' amber' : ''}">${c.unread}</span>` : ''}</div></div></button>`;
  };
  const first = !$('#chatList').dataset.drawn;
  let found = '';
  if (q.length >= 2 && S.found.length) {
    found = `<div class="sec">PESAN · ${S.found.length}</div>` + S.found.map((m) => {
      const k = keyOf(m);
      const name = chatName(k);
      const av = k === PUBLIC ? `<span class="av public">${ICON.mega}</span>` : isGroup(k) ? groupAv() : avatar(k, name);
      const who = m.mine ? 'Kamu: ' : k === PUBLIC || isGroup(k) ? peerName(m.peer).split(' ')[0] + ': ' : '';
      return `<button class="ci found" data-key="${esc(k)}" data-mid="${m.id}">${av}<div class="meta"><div class="r1"><span class="nm">${esc(name)}</span><span class="tm">${listTime(m.ts)}</span></div><div class="r1"><div class="pv">${esc(who)}${hiText(m.text, q)}</div></div></div></button>`;
    }).join('');
  }
  $('#chatList').innerHTML = list.map(row).join('') + found + (q.length >= 2 && !list.length && !found ? `<div class="empty">Tidak ada orang atau pesan yang cocok.</div>` : '') + (S.peers.size ? '' : `<div class="empty">Belum ada orang lain yang online. Orang yang membuka Sapaku di jaringan ini akan muncul di sini.</div>`);
  if (!first) $('#chatList').querySelectorAll('.up').forEach((el) => el.classList.remove('up'));
  $('#chatList').dataset.drawn = '1';
  renderDots();
}
$('#chatList').onclick = (e) => {
  const b = e.target.closest('[data-key]');
  if (!b) return;
  openChat(b.dataset.key);
  if (b.dataset.mid) setTimeout(() => jumpTo(b.dataset.mid), 420);
};
let searchTimer = null;
$('#q').oninput = (e) => {
  S.q = e.target.value;
  renderList();
  clearTimeout(searchTimer);
  const q = S.q.trim();
  if (q.length < 2) { S.found = []; return; }
  searchTimer = setTimeout(async () => {
    try { S.found = await call('search', { text: q }); } catch { S.found = []; }
    if (S.q.trim() === q) renderList();
  }, 250);
};
function hiText(text, q) {
  const t = text.replace(/\s+/g, ' ');
  const i = t.toLowerCase().indexOf(q);
  if (i < 0) return esc(t);
  const from = Math.max(0, i - 20);
  return (from ? '…' : '') + esc(t.slice(from, i)) + '<mark>' + esc(t.slice(i, i + q.length)) + '</mark>' + esc(t.slice(i + q.length, i + q.length + 60));
}
function findMsg(id) {
  for (const arr of S.msgs.values()) { const m = arr.find((x) => x.id === id); if (m) return m; }
  return quoteCache.get(id);
}
function jumpTo(id) {
  const el = document.getElementById('m-' + id);
  if (!el) { toast('Pesan lama', 'Pesan itu tidak ada di riwayat yang dimuat'); return; }
  el.scrollIntoView({ block: 'center', behavior: 'smooth' });
  el.classList.remove('flash'); void el.offsetWidth; el.classList.add('flash');
}
const quoteCache = new Map();
function quoteHtml(id) {
  const q = findMsg(id);
  if (q === undefined) {
    quoteCache.set(id, null);
    call('message', { id }).then((m) => { quoteCache.set(id, m); if (m && S.active) renderTimeline(); }).catch(() => {});
  }
  const who = !q ? '' : q.mine ? 'Kamu' : peerName(q.peer);
  const text = !q ? 'Pesan tidak tersedia' : q.deleted ? 'Pesan dihapus' : q.text.replace(/\s+/g, ' ').slice(0, 140);
  return `<div class="quote" data-jump="${id}"${q && !q.mine ? ` style="--qc:${colorOf(q.peer)}"` : ''}>${who ? `<b>${esc(who)}</b>` : ''}<span>${esc(text)}</span></div>`;
}

function renderDots() {
  const any = chats().some((c) => c.unread);
  $('#chatDot').hidden = !any || S.tab === 'Chats';
  const pendingIn = [...S.transfers.values()].filter((t) => t.direction === 'in' && t.state === 'offered').length;
  $('#fileDot').hidden = !pendingIn || S.tab === 'Files';
  const total = chats().reduce((a, c) => a + c.unread, 0);
  document.title = total ? `(${total}) Sapaku` : 'Sapaku';
}

// ---------- tabs ----------
document.querySelectorAll('.tab').forEach((b) => (b.onclick = () => setTab(b.dataset.tab)));
function setTab(t) {
  S.tab = t;
  document.querySelectorAll('.tab').forEach((b) => b.classList.toggle('on', b.dataset.tab === t));
  for (const x of ['Chats', 'Files', 'Discover', 'Me']) $('#tab' + x).hidden = x !== t;
  if (t === 'Files') renderFiles();
  if (t === 'Me') renderMe();
  if (t === 'Discover') renderDiscover();
  renderDots();
}

// ---------- Aplikasi lain (Discover) ----------
// Daftar diambil dari server update HANYA saat tab ini dibuka. Tidak ada yang dibuka
// otomatis: tautan terbuka di tab browser baru hanya saat pengguna mengetuk "Buka".
const DISCOVER_URL = 'https://sapaku.temuhati.site/discover.json';
let discoverSeq = 0;
async function renderDiscover() {
  const box = $('#discoverList');
  const seq = ++discoverSeq;
  box.innerHTML = '<div class="dstate"><span class="spin"></span>Memuat daftar…</div>';
  let d;
  try {
    const r = await fetch(DISCOVER_URL + '?t=' + Date.now(), { cache: 'no-store' });
    if (!r.ok) throw new Error('HTTP ' + r.status);
    d = await r.json();
  } catch (e) { d = { error: String(e) }; }
  if (seq !== discoverSeq || S.tab !== 'Discover') return;
  const apps = (d && Array.isArray(d.apps) ? d.apps : []).filter((a) => a && a.name && /^https:\/\//i.test(a.url || ''));
  $('#discoverTitle').textContent = (d && d.title) || 'Aplikasi lain';
  if (d && d.error && !apps.length) {
    box.innerHTML = '<div class="empty">Tidak bisa memuat daftar. Periksa koneksi internet lalu coba lagi.<br><br><button class="btn ghost" id="dRetry" style="height:44px;font-size:15px">Coba lagi</button></div>';
    $('#dRetry').onclick = renderDiscover;
    return;
  }
  if (!apps.length) { box.innerHTML = '<div class="empty">Belum ada aplikasi untuk ditampilkan.</div>'; return; }
  box.innerHTML = apps.map((a, i) => {
    let host = ''; try { host = new URL(a.url).host; } catch (_) { /* dilewati */ }
    let src = ''; try { src = a.logo ? new URL(a.logo, DISCOVER_URL).href : ''; } catch (_) { /* tanpa logo */ }
    const ch = esc((a.name.trim()[0] || '?').toUpperCase());
    const logo = /^https:\/\//.test(src) ? `<img class="dlogo" src="${esc(src)}" alt="" data-dl="${ch}">` : `<span class="dlogo">${ch}</span>`;
    return `<div class="dcard up" style="animation-delay:${i * 0.05}s">${logo}<div class="dmeta"><span class="dname">${esc(a.name)}</span>${a.description ? `<span class="ddesc">${esc(a.description)}</span>` : ''}<span class="dhost">${esc(host)}</span></div><a class="dopen" href="${esc(a.url)}" target="_blank" rel="noopener noreferrer">Buka</a></div>`;
  }).join('') + '<p class="dfoot">Daftar ini diambil dari sapaku.temuhati.site saat menu dibuka.</p>';
  box.querySelectorAll('img.dlogo').forEach((im) => (im.onerror = () => { const s = document.createElement('span'); s.className = 'dlogo'; s.textContent = im.dataset.dl; im.replaceWith(s); }));
}

// ---------- chat ----------
function openChat(k) {
  const wasOpen = !!S.active;
  if (S.active !== k) setReply(null);
  S.active = k;
  S.rendered = new Set();
  $('#msg').value = ''; autosize();
  renderHead(); renderTimeline(true);
  markRead(k); renderList();
  if (!wasOpen) {
    show('chat');
    anim($('#chat'), 'enter', 400);
    anim($('#main'), 'under', 400);
    setTimeout(() => { if (S.active) $('#main').hidden = true; }, 390);
  }
}
// Local only: nothing is sent to the other person.
function dropPeers(ids) {
  for (const i of ids) { S.peers.delete(i); S.msgs.delete(i); }
  if (S.active && ids.includes(S.active)) closeChat();
  renderList();
}
async function trashChat(k) {
  const name = peerName(k);
  try {
    if (!anyOnline(k) && !isOwn(k) && confirm(`Hapus kontak ${name} beserta chatnya dari perangkat ini? Kalau dia online lagi, dia muncul sebagai kontak baru tanpa riwayat.`)) {
      const ids = devicesOf(k);
      await call('forgetContact', { peer: k });
      dropPeers(ids);
      toast('Kontak dihapus', 'Hanya di komputer ini', 'info');
      return;
    }
    if (!confirm(`Kosongkan semua pesan dengan ${name}? Dia tidak ikut terhapus dan tidak diberi tahu.`)) return;
    await call('clearChat', { peer: k });
    for (const d of devicesOf(k)) S.msgs.delete(d);
    S.msgs.set(k, []);
    renderList(); renderTimeline(true);
    toast('Chat dikosongkan', 'Hanya di komputer ini', 'info');
  } catch (e) { fail(e); }
}
async function forgetOffline() {
  const away = [...S.peers.values()].filter((p) => !p.online && !isOwn(p.id));
  if (!away.length) { toast('Tidak ada yang dihapus', 'Semua kontak sedang online.', 'info'); return; }
  if (!confirm(`Hapus ${away.length} kontak yang sedang offline beserta chatnya? Yang online lagi nanti muncul sebagai kontak baru tanpa riwayat.`)) return;
  try {
    const n = await call('forgetOffline');
    dropPeers(away.map((p) => p.id));
    toast('Kontak dihapus', `${n} kontak offline dihapus`, 'info');
  } catch (e) { fail(e); }
}
function closeChat() {
  if (!S.active) return;
  sendTyping(false);
  S.active = null;
  $('#main').hidden = false;
  anim($('#main'), 'back', 340);
  $('#chat').classList.add('leave');
  setTimeout(() => { $('#chat').classList.remove('leave'); if (!S.active) $('#chat').hidden = true; }, 320);
  renderList();
}
$('#backBtn').onclick = closeChat;
// Swipe from the left edge to go back, like a native app.
(() => {
  let x0 = null, y0 = 0;
  $('#chat').addEventListener('touchstart', (e) => { const t = e.touches[0]; x0 = t.clientX < 28 ? t.clientX : null; y0 = t.clientY; }, { passive: true });
  $('#chat').addEventListener('touchend', (e) => { if (x0 === null) return; const t = e.changedTouches[0]; if (t.clientX - x0 > 80 && Math.abs(t.clientY - y0) < 60) closeChat(); x0 = null; }, { passive: true });
})();

function renderHead() {
  const k = S.active;
  if (!k) return;
  if (k === PUBLIC) {
    const n = [...S.peers.values()].filter((p) => p.online).length;
    $('#chatWho').innerHTML = `<span class="av sm public">${ICON.mega}</span><div style="min-width:0"><div class="t1">Ruang Umum</div><div class="t2">${n} orang online</div></div>`;
  } else if (isGroup(k)) {
    const g = groupOf(k);
    const on = g ? g.members.filter((id) => id !== S.me?.id && S.peers.get(id)?.online).length : 0;
    const sub = !g ? '' : g.left ? 'Kamu sudah keluar' : `${g.members.length} anggota · ${on} online`;
    $('#chatWho').innerHTML = `${groupAv(true)}<div style="min-width:0"><div class="t1">${esc(g?.name || 'Grup')}</div><div class="t2">${esc(sub)}</div></div>`;
  } else {
    const p = S.peers.get(k);
    const st = peerSt(p);
    $('#chatWho').innerHTML = `${avatar(k, p?.name, st, true)}<div style="min-width:0"><div class="t1">${esc(p?.name || 'Tidak dikenal')}</div><div class="t2${st === 'online' ? ' on' : ''}">${STATUS_ID[st]}</div></div>`;
  }
  $('#chatWho').classList.toggle('tap', isGroup(k));
  $('#chatWho').setAttribute('role', isGroup(k) ? 'button' : 'heading');
  const out = isGroup(k) && (!groupOf(k) || groupOf(k).left);
  msgEl.disabled = out;
  msgEl.placeholder = out ? 'Kamu sudah keluar dari grup ini' : 'Tulis pesan…';
  $('#attachBtn').hidden = k === PUBLIC || isGroup(k);
  const gl = isGroup(k) && groupOf(k)?.left;
  $('#callBtns').innerHTML = (k === PUBLIC || gl ? '' : isGroup(k) ? calls.buttons('ib', gid(k)) : calls.buttons('ib')) + `<button class="ib" id="exportBtn" aria-label="Ekspor chat ini" title="Ekspor chat ini"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4v11M7 11l5 5 5-5M5 20h14"/></svg></button>` + (k === PUBLIC || isGroup(k) ? '' : `<button class="ib" id="trashBtn" aria-label="Hapus chat atau kontak" title="Hapus chat atau kontak"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/></svg></button>`);
  if ($('#trashBtn')) $('#trashBtn').onclick = () => trashChat(k);
  $('#callBtns').querySelectorAll('[data-call]').forEach((b) => { b.onclick = () => (isGroup(k) ? calls.startGroup(gid(k), b.dataset.call === 'video') : calls.start(k, b.dataset.call === 'video')); });
  $('#callBtns').querySelectorAll('[data-join]').forEach((b) => { b.onclick = () => calls.joinOngoing(b.dataset.join); });
  $('#exportBtn').onclick = () => openExportSheet(k);
}

function items(k) {
  const msgs = (S.msgs.get(k) || []).map((m) => ({ kind: 'm', ts: m.ts, id: m.id, m }));
  if (k === PUBLIC || isGroup(k)) return msgs;
  const tr = [...S.transfers.values()].filter((t) => t.peer === k).map((t) => ({ kind: 't', ts: t.ts, id: t.id, t }));
  const up = [...S.uploads.entries()].filter(([, u]) => u.peer === k).map(([id, u]) => ({ kind: 'u', ts: u.ts, id, u }));
  return [...msgs, ...tr, ...up].sort((a, b) => a.ts - b.ts);
}

function renderTimeline(jump) {
  const k = S.active;
  if (!k) return;
  const tl = $('#timeline');
  const nearBottom = tl.scrollHeight - tl.scrollTop - tl.clientHeight < 120;
  let html = '', lastDay = '', lastFrom = null;
  for (const it of items(k)) {
    const d = dayLabel(it.ts);
    if (d !== lastDay) { html += `<div class="day">${esc(d)}</div>`; lastDay = d; lastFrom = null; }
    const isNew = !S.rendered.has(it.id) && !jump;
    S.rendered.add(it.id);
    if (it.kind === 'm') {
      const m = it.m;
      const from = (k === PUBLIC || isGroup(k)) && !m.mine && lastFrom !== m.peer ? `<div class="from" style="color:${colorOf(m.peer)}">${esc(peerName(m.peer))}</div>` : '';
      lastFrom = m.mine ? null : m.peer;
      const tick = m.mine && !m.deleted ? (k === PUBLIC ? '' : m.read && !isGroup(k) ? `<span class="rd" role="img" aria-label="Dibaca">${ICON.checks}</span>` : m.delivered ? `<span role="img" aria-label="Terkirim">${ICON.checks}</span>` : `<span role="img" aria-label="Menunggu">${ICON.clock}</span>`) : '';
      const body = m.deleted ? `<span class="gone">${m.mine ? 'Kamu menghapus pesan ini' : 'Pesan ini dihapus'}</span>` : (m.replyTo ? quoteHtml(m.replyTo) : '') + linkify(m.text);
      html += `<div class="row${m.mine ? ' mine' : ''}${isNew ? ' new' : ''}" id="m-${m.id}" data-mid="${m.id}">${from}<div class="bub${m.mine ? ' out' : ''}">${body}</div><div class="stamp">${hhmm(m.ts)}${tick}</div></div>`;
    } else {
      lastFrom = null;
      const mine = it.kind === 'u' || it.t.direction === 'out';
      html += `<div class="row${mine ? ' mine' : ''}${isNew ? ' new' : ''}" id="r-${it.id}">${it.kind === 'u' ? uploadCard(it.id, it.u) : fileCard(it.t)}</div>`;
    }
  }
  const ty = S.typing.get(k);
  if (ty && ty.size) {
    if (k === PUBLIC) html += `<div class="from" style="color:var(--tx3)">${esc([...ty.keys()].map(peerName).join(', '))}</div>`;
    html += `<div class="typing"><span></span><span></span><span></span></div>`;
  }
  if (!html) html = `<div class="empty">${k === PUBLIC ? 'Pesan di sini terkirim ke semua orang yang online.' : 'Belum ada pesan. Sapa duluan!'}</div>`;
  tl.innerHTML = html;
  if (jump || nearBottom) tl.scrollTop = tl.scrollHeight;
}

function fileCard(t) {
  const out = t.direction === 'out';
  const pct = t.size ? Math.round((t.doneBytes / t.size) * 100) : 0;
  const url = `/api/file/${t.id}`;
  let sub = fmtSize(t.size), body = '';
  switch (t.state) {
    case 'offered':
      sub += ' · ingin mengirim ke kamu';
      body = `<div class="fc-act"><button class="btn sm ghost" data-act="reject" data-id="${t.id}">Tolak</button><button class="btn sm" data-act="accept" data-id="${t.id}">Terima</button></div>`;
      break;
    case 'waiting':
      sub += ' · menunggu diterima';
      body = `<div class="fc-act"><button class="btn sm ghost" data-act="cancel" data-id="${t.id}">Batalkan</button></div>`;
      break;
    case 'active':
      sub += ` · ${pct}%`;
      body = `<div class="bar"><i style="width:${pct}%"></i></div>`;
      break;
    case 'done':
      sub += out ? ' · terkirim' : ' · diterima';
      if (!out || t.path) body = `<div class="fc-act"><a class="btn sm ghost" style="display:flex;align-items:center;justify-content:center;text-decoration:none" href="${url}?dl=1" download>Simpan</a><a class="btn sm" style="display:flex;align-items:center;justify-content:center;text-decoration:none" href="${url}" target="_blank" rel="noopener">Buka</a></div>`;
      break;
    case 'rejected': sub += ' · ditolak'; break;
    case 'cancelled': sub += ' · dibatalkan'; break;
    case 'failed': sub += ' · gagal'; break;
  }
  const img = t.state === 'done' && isImg(t.name) ? `<a href="${url}" target="_blank" rel="noopener"><img class="fc-img" src="${url}" alt="${esc(t.name)}" loading="lazy"></a>` : '';
  return `<div class="fc${out ? ' out' : ''}">${img}<div class="fc-top"><div class="fc-ico">${isImg(t.name) ? ICON.img : esc(extOf(t.name))}</div><div style="min-width:0;flex:1"><div class="fc-name">${esc(t.name)}</div><div class="fc-sub">${sub}</div></div></div>${body}</div>`;
}
function uploadCard(id, u) {
  const pct = u.size ? Math.round((u.sent / u.size) * 100) : 0;
  const done = pct >= 100;
  return `<div class="fc out"><div class="fc-top"><div class="fc-ico">${isImg(u.name) ? ICON.img : esc(extOf(u.name))}</div><div style="min-width:0;flex:1"><div class="fc-name">${esc(u.name)}</div><div class="fc-sub">${fmtSize(u.size)} · ${done ? 'menyiapkan…' : `mengunggah ke ${esc(S.host)} ${pct}%`}</div></div></div><div class="bar${done ? ' indet' : ''}"><i style="width:${pct}%"></i></div></div>`;
}
function updateTransfer(t) {
  renderList();
  if (S.tab === 'Files') renderFiles();
  if (S.active !== t.peer) return;
  const el = document.getElementById('r-' + t.id);
  // Progress ticks: patch just this card so the list doesn't jump.
  if (el && t.state === 'active') el.innerHTML = fileCard(t);
  else renderTimeline();
}
// Hold a message (or right click) for Balas, Salin, Hapus.
(() => {
  const tl = $('#timeline');
  let timer = null, x0 = 0, y0 = 0;
  const cancel = () => { clearTimeout(timer); timer = null; };
  tl.addEventListener('touchstart', (e) => {
    const row = e.target.closest('.row[data-mid]');
    if (!row || e.target.closest('a,button')) return;
    const t = e.touches[0]; x0 = t.clientX; y0 = t.clientY;
    timer = setTimeout(() => { timer = null; openMsgSheet(row.dataset.mid); }, 480);
  }, { passive: true });
  tl.addEventListener('touchmove', (e) => { const t = e.touches[0]; if (Math.hypot(t.clientX - x0, t.clientY - y0) > 10) cancel(); }, { passive: true });
  tl.addEventListener('touchend', cancel);
  tl.addEventListener('contextmenu', (e) => { const row = e.target.closest('.row[data-mid]'); if (row) { e.preventDefault(); openMsgSheet(row.dataset.mid); } });
})();
function openMsgSheet(id) {
  const m = findMsg(id);
  if (!m || m.deleted) return;
  if (navigator.vibrate) navigator.vibrate(10);
  const k = keyOf(m);
  const item = (a, t, cls = '') => `<button class="sheet-item${cls}" data-a="${a}">${t}</button>`;
  $('#msgSheetBody').innerHTML = `<div class="sheet-quote">${esc(m.text.replace(/\s+/g, ' ').slice(0, 120))}</div>`
    + item('reply', 'Balas') + item('copy', 'Salin teks') + item('me', 'Hapus untuk saya', ' danger')
    + (m.mine ? item('all', k === PUBLIC || isGroup(k) ? 'Hapus untuk semua yang online' : 'Hapus untuk semua', ' danger') : '');
  $('#scrim').hidden = false; $('#msgSheet').hidden = false;
  $('#msgSheetBody').onclick = async (e) => {
    const b = e.target.closest('[data-a]');
    if (!b) return;
    closeSheet();
    try {
      if (b.dataset.a === 'reply') setReply({ key: k, id: m.id });
      if (b.dataset.a === 'copy') { await navigator.clipboard.writeText(m.text); toast('Disalin', 'Teks pesan sudah disalin'); }
      if (b.dataset.a === 'me') {
        if (!confirm('Hapus pesan ini dari perangkat ini? Orang lain tetap melihatnya.')) return;
        await call('delete', { id: m.id, all: false });
        S.msgs.set(k, (S.msgs.get(k) || []).filter((x) => x.id !== m.id));
        renderTimeline(); renderList();
      }
      if (b.dataset.a === 'all') {
        if (!confirm(k === PUBLIC || isGroup(k) ? 'Hapus untuk semua? Pesan hilang di perangkat semua orang yang sedang online.' : 'Hapus untuk semua? Pesan hilang juga di perangkat penerima.')) return;
        await call('delete', { id: m.id, all: true });
        m.deleted = true; m.text = '';
        renderTimeline(); renderList();
      }
    } catch (er) { fail(er); }
  };
}
function setReply(r) {
  S.replyTo = r;
  const bar = $('#replyBar');
  const m = r && findMsg(r.id);
  if (!m) { S.replyTo = null; bar.hidden = true; bar.innerHTML = ''; return; }
  bar.innerHTML = `<div class="quote"${m.mine ? '' : ` style="--qc:${colorOf(m.peer)}"`}><b>Membalas ${esc(m.mine ? 'diri sendiri' : peerName(m.peer))}</b><span>${esc(m.text.replace(/\s+/g, ' ').slice(0, 140))}</span></div><button class="ib" id="replyX" aria-label="Batal membalas"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18"/></svg></button>`;
  bar.hidden = false;
  $('#replyX').onclick = () => setReply(null);
  msgEl.focus();
}
$('#timeline').onclick = async (e) => {
  const q = e.target.closest('[data-jump]');
  if (q) return jumpTo(q.dataset.jump);
  const b = e.target.closest('[data-act]');
  if (!b) return;
  b.disabled = true;
  try { await call(b.dataset.act, { id: b.dataset.id }); } catch (er) { fail(er); b.disabled = false; }
};

// ---------- composer ----------
const msgEl = $('#msg');
function autosize() { msgEl.style.height = 'auto'; msgEl.style.height = Math.min(msgEl.scrollHeight, 140) + 'px'; $('#sendBtn').disabled = !msgEl.value.trim(); }
let typingSent = 0;
function sendTyping(on) {
  const k = S.active;
  if (!k || !wsReady || isGroup(k)) return;
  if (on && Date.now() - typingSent < 3000) return;
  typingSent = on ? Date.now() : 0;
  call('typing', { peer: k === PUBLIC ? null : k, typing: on }).catch(() => {});
}
msgEl.oninput = () => { autosize(); sendTyping(!!msgEl.value.trim()); };
msgEl.onkeydown = (e) => {
  // Hardware keyboard: Enter sends, Shift+Enter makes a new line.
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && matchMedia('(hover: hover)').matches) { e.preventDefault(); send(); }
};
async function send() {
  const text = msgEl.value.trim();
  const k = S.active;
  if (!text || !k) return;
  msgEl.value = ''; autosize();
  msgEl.focus();
  sendTyping(false);
  const replyTo = S.replyTo && S.replyTo.key === k ? S.replyTo.id : null;
  try {
    const m = isGroup(k) ? await call('send', { group: gid(k), text, replyTo }) : await call('send', { peer: k === PUBLIC ? null : k, text, replyTo });
    setReply(null);
    const arr = S.msgs.get(k) || [];
    if (!arr.some((x) => x.id === m.id)) arr.push(m);
    S.msgs.set(k, arr);
    markRead(k);
    if (S.active === k) { renderTimeline(); $('#timeline').scrollTop = $('#timeline').scrollHeight; }
    renderList();
  } catch (e) { msgEl.value = text; autosize(); fail(e); }
}
$('#sendBtn').onpointerdown = (e) => e.preventDefault(); // keep the keyboard open
$('#sendBtn').onclick = send;

// ---------- files ----------
function openSheet() {
  $('#sheetTitle').textContent = `Kirim ke ${peerName(S.active)}`;
  $('#scrim').hidden = false; $('#sheet').hidden = false;
}
function closeSheet() { $('#scrim').hidden = true; $('#sheet').hidden = true; $('#msgSheet').hidden = true; $('#groupSheet').hidden = true; openGroupId = null; }

// ---------- groups ----------
let openGroupId = null;
const pickRow = (id, checked) => `<label class="pick">${avatar(id, peerName(id), peerSt(S.peers.get(id)), true)}<span class="nm">${esc(peerName(id))}</span><input type="checkbox" value="${esc(id)}"${checked ? ' checked' : ''}></label>`;
const byName = (a, b) => peerName(a).localeCompare(peerName(b));
function showGroupSheet(html) {
  $('#groupSheetBody').innerHTML = html;
  $('#scrim').hidden = false; $('#groupSheet').hidden = false;
}
function openNewGroup() {
  const people = [...S.peers.keys()].sort(byName);
  showGroupSheet(`<div class="sheet-title">Grup baru</div>
    <form class="gform" id="newGroupF">
      <div class="field"><label for="gName" class="sr">Nama grup</label><input id="gName" maxlength="60" placeholder="Nama grup" autocapitalize="sentences" enterkeyhint="done"></div>
    </form>
    <div class="gsec">PILIH ANGGOTA</div>
    <div id="gPick">${people.length ? people.map((id) => pickRow(id, false)).join('') : '<div class="gnote">Belum ada orang lain yang pernah tersambung.</div>'}</div>
    <div class="gform"><button class="btn" id="gCreate" disabled>Buat grup</button></div>`);
  const upd = () => { $('#gCreate').disabled = !$('#gName').value.trim() || !$('#gPick').querySelector('input:checked'); };
  $('#gName').oninput = upd; $('#gPick').onchange = upd;
  $('#newGroupF').onsubmit = (e) => e.preventDefault();
  $('#gCreate').onclick = async () => {
    const members = [...$('#gPick').querySelectorAll('input:checked')].map((i) => i.value);
    $('#gCreate').disabled = true;
    try {
      const g = await call('groupCreate', { name: $('#gName').value, members });
      S.groups.set(g.id, g);
      if (!S.msgs.has('g:' + g.id)) S.msgs.set('g:' + g.id, []);
      closeSheet();
      if (S.tab !== 'Chats') setTab('Chats');
      renderList();
      openChat('g:' + g.id);
    } catch (er) { fail(er); upd(); }
  };
  setTimeout(() => $('#gName').focus(), 350);
}
$('#newGroupBtn').onclick = openNewGroup;
function openGroupInfo(id) {
  const g = S.groups.get(id);
  if (!g) return;
  openGroupId = id;
  const me = S.me?.id;
  const admin = g.admin === me;
  const members = [...g.members].sort((a, b) => (a === me) - (b === me) || byName(a, b));
  const memberRow = (m) => `<div class="pick">${avatar(m, peerName(m), m === me ? 'online' : peerSt(S.peers.get(m)), true)}<span class="nm">${esc(m === me ? 'Kamu' : peerName(m))}</span>${m === g.admin ? '<span class="tag">Pembuat</span>' : ''}${admin && m !== me && !g.left ? `<button class="lnk" data-kick="${esc(m)}">Keluarkan</button>` : ''}</div>`;
  const others = [...S.peers.keys()].filter((p) => !g.members.includes(p)).sort(byName);
  showGroupSheet(`<div class="sheet-title">${esc(g.name)}</div>
    ${g.left ? '<div class="gnote">Kamu sudah tidak ada di grup ini. Riwayat chatnya tetap tersimpan di perangkat ini.</div>' : `
    <form class="gform" id="renameF"><div class="field"><label for="gRename" class="sr">Nama grup</label><input id="gRename" maxlength="60" value="${esc(g.name)}" enterkeyhint="done"><button class="btn sm" type="submit">Simpan</button></div></form>`}
    <div class="gsec">ANGGOTA · ${g.members.length}</div>
    ${members.map(memberRow).join('')}
    ${!g.left && others.length ? `<div class="gsec">TAMBAH ANGGOTA</div><div id="gAdd">${others.map((p) => pickRow(p, false)).join('')}</div><div class="gform"><button class="btn sm ghost" id="gAddBtn" disabled>Tambahkan</button></div>` : ''}
    ${g.left ? '' : `<div class="gform" style="margin-top:14px"><button class="btn sm danger" id="gLeave">Keluar dari grup</button></div>`}
    ${!admin && !g.left ? '<div class="gnote">Hanya pembuat grup yang bisa mengeluarkan orang.</div>' : ''}`);
  const run = async (f) => { try { const ng = await f(); if (ng) S.groups.set(ng.id, ng); renderList(); if (S.active === 'g:' + id) renderHead(); if (ng && !ng.left) openGroupInfo(id); else closeSheet(); } catch (er) { fail(er); } };
  if ($('#renameF')) $('#renameF').onsubmit = (e) => { e.preventDefault(); const name = $('#gRename').value.trim(); if (name && name !== g.name) run(() => call('groupUpdate', { id, name })); };
  if ($('#gAdd')) {
    $('#gAdd').onchange = () => { $('#gAddBtn').disabled = !$('#gAdd').querySelector('input:checked'); };
    $('#gAddBtn').onclick = () => { const add = [...$('#gAdd').querySelectorAll('input:checked')].map((i) => i.value); run(() => call('groupUpdate', { id, members: [...g.members.filter((m) => m !== me), ...add] })); };
  }
  $('#groupSheetBody').querySelectorAll('[data-kick]').forEach((b) => (b.onclick = () => {
    const who = b.dataset.kick;
    if (!confirm(`Keluarkan ${peerName(who)} dari grup ${g.name}?`)) return;
    run(() => call('groupUpdate', { id, members: g.members.filter((m) => m !== me && m !== who) }));
  }));
  if ($('#gLeave')) $('#gLeave').onclick = () => { if (confirm(`Keluar dari grup ${g.name}? Kamu tidak akan menerima pesannya lagi.`)) run(() => call('groupLeave', { id })); };
}
$('#chatWho').onclick = () => { if (isGroup(S.active)) openGroupInfo(gid(S.active)); };
$('#attachBtn').onclick = openSheet;
$('#scrim').onclick = closeSheet;
$('#pickMedia').onclick = () => { closeSheet(); $('#fileMedia').click(); };
$('#pickFile').onclick = () => { closeSheet(); $('#fileAny').click(); };
for (const inp of [$('#fileMedia'), $('#fileAny')]) {
  inp.onchange = () => { const files = [...inp.files]; inp.value = ''; files.forEach((f) => upload(S.active, f)); };
}
let upSeq = 0;
function upload(peer, file) {
  if (!peer || peer === PUBLIC) return;
  const id = 'u' + ++upSeq;
  const u = { peer, name: file.name || 'file', size: file.size, sent: 0, ts: Date.now() };
  S.uploads.set(id, u);
  if (S.active === peer) { renderTimeline(); $('#timeline').scrollTop = $('#timeline').scrollHeight; }
  const xhr = new XMLHttpRequest();
  xhr.open('POST', `/api/upload/${peer}?name=${encodeURIComponent(u.name)}`);
  xhr.setRequestHeader('Content-Type', 'application/octet-stream');
  let last = 0;
  xhr.upload.onprogress = (e) => {
    u.sent = e.loaded;
    if (Date.now() - last < 120) return; last = Date.now();
    const el = document.getElementById('r-' + id);
    if (el) el.innerHTML = uploadCard(id, u);
  };
  xhr.upload.onload = () => { u.sent = u.size; const el = document.getElementById('r-' + id); if (el) el.innerHTML = uploadCard(id, u); };
  xhr.onload = () => {
    S.uploads.delete(id);
    if (xhr.status >= 200 && xhr.status < 300) {
      try { const t = JSON.parse(xhr.responseText); if (!S.transfers.has(t.id)) S.transfers.set(t.id, t); } catch {}
    } else {
      let msg = 'Unggahan gagal'; try { msg = JSON.parse(xhr.responseText).error || msg; } catch {}
      toast('Gagal mengirim ' + u.name, msg, { bad: true });
    }
    if (S.active === peer) renderTimeline();
    renderList();
  };
  xhr.onerror = () => { S.uploads.delete(id); toast('Gagal mengirim ' + u.name, 'Sambungan ke komputer terputus', { bad: true }); if (S.active === peer) renderTimeline(); };
  xhr.send(file);
}

function renderFiles() {
  const list = [...S.transfers.values()].sort((a, b) => b.ts - a.ts);
  const st = { offered: 'Menunggu jawabanmu', waiting: 'Menunggu diterima', active: 'Berjalan', done: 'Selesai', failed: 'Gagal', rejected: 'Ditolak', cancelled: 'Dibatalkan' };
  $('#fileList').innerHTML = list.length ? list.map((t) => {
    const dir = t.direction === 'out' ? `ke ${peerName(t.peer)}` : `dari ${peerName(t.peer)}`;
    const pct = t.state === 'active' && t.size ? ` · ${Math.round((t.doneBytes / t.size) * 100)}%` : '';
    const act = t.state === 'done' ? `<a href="/api/file/${t.id}" target="_blank" rel="noopener">Buka</a>` : t.state === 'offered' ? `<a href="#" data-open="${t.peer}">Lihat</a>` : '';
    return `<div class="frow"><div class="fc-ico">${isImg(t.name) ? ICON.img : esc(extOf(t.name))}</div><div class="meta"><div class="fc-name">${esc(t.name)}</div><div class="fc-sub" style="color:var(--tx2)">${fmtSize(t.size)} · ${esc(dir)} · ${st[t.state] || t.state}${pct}</div></div>${act}</div>`;
  }).join('') : `<div class="empty">Belum ada file. Buka chat lalu ketuk + untuk mengirim foto atau dokumen.</div>`;
}
$('#fileList').onclick = (e) => { const a = e.target.closest('[data-open]'); if (a) { e.preventDefault(); openChat(a.dataset.open); } };

// ---------- cadangan chat ----------
const scopeOf = (k) => (k === PUBLIC ? 'public' : isGroup(k) ? 'group:' + gid(k) : 'direct:' + k);
function saveText(name, data, mime) {
  const url = URL.createObjectURL(new Blob([data], { type: mime }));
  const a = document.createElement('a');
  a.href = url; a.download = name;
  document.body.appendChild(a); a.click(); a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 30000);
}
// txt: readable text; otherwise a .sapaku backup that can be imported again.
async function exportChats(scope, txt) {
  try {
    const r = await call('exportChats', { text: scope, all: txt, tz: -new Date().getTimezoneOffset() }, 120000);
    saveText(r.name, r.data, txt ? 'text/plain' : 'application/json');
    toast('Chat diekspor', r.name);
  } catch (e) { fail(e); }
}
function openExportSheet(k) {
  const item = (a, t) => `<button class="sheet-item" data-a="${a}">${t}</button>`;
  $('#msgSheetBody').innerHTML = `<div class="sheet-quote">Ekspor chat ini</div>` + item('sapaku', 'Cadangan (.sapaku)') + item('txt', 'Teks yang bisa dibaca (.txt)');
  $('#scrim').hidden = false; $('#msgSheet').hidden = false;
  $('#msgSheetBody').onclick = (e) => {
    const b = e.target.closest('[data-a]');
    if (!b) return;
    closeSheet();
    exportChats(scopeOf(k), b.dataset.a === 'txt');
  };
}
function importChats() {
  const inp = document.createElement('input');
  inp.type = 'file';
  inp.onchange = async () => {
    const f = inp.files && inp.files[0];
    if (!f) return;
    try {
      if (f.size > 64 * 1048576) throw new Error('File terlalu besar');
      const text = await f.text();
      let allow = false;
      for (;;) {
        try {
          const r = await call('importChats', { text, all: allow }, 120000);
          const parts = [`${r.newMessages} pesan baru`, `${r.existingMessages} sudah ada`];
          if (r.removedMessages) parts.push(`${r.removedMessages} ditandai dihapus`);
          if (r.newContacts) parts.push(`${r.newContacts} kontak baru`);
          if (r.skipped) parts.push(`${r.skipped} dilewati`);
          toast('Impor selesai', parts.join(' · '));
          setTimeout(() => location.reload(), 1500);
          return;
        } catch (e) {
          const m = String(e && e.message ? e.message : e).match(/akun-lain:(.*)/);
          if (!m || allow) throw e;
          if (!confirm(`Cadangan ini dibuat oleh akun "${m[1]}", bukan akun ini. Impor tetap dilanjutkan? Pesan lama tetap aman dan tidak ditimpa.`)) return;
          allow = true;
        }
      }
    } catch (e) { fail(e); }
  };
  inp.click();
}

// ---------- me ----------
function renderMe() {
  if (!S.me) return;
  const seg = (v, l) => `<button data-theme="${v}" class="${S.theme === v ? 'on' : ''}">${l}</button>`;
  $('#meView').innerHTML = `
    <div class="card up"><div style="display:flex;gap:14px;align-items:center">${avatar(S.me.id, S.me.name, 'online')}<div><div style="font-size:18px;font-weight:800">${esc(S.me.name)}</div><div class="kv">Lewat komputer <b>${esc(S.host)}</b></div></div></div></div>
    <div class="card up d1"><h3>NAMA</h3><form class="field" id="nameF"><label for="meName" class="sr">Nama</label><input id="meName" maxlength="48" value="${esc(S.me.name)}" autocapitalize="words" enterkeyhint="done"><button class="btn sm" type="submit">Simpan</button></form></div>
    <div class="card up d2"><h3>TAMPILAN</h3><div class="seg">${seg('auto', 'Otomatis')}${seg('light', 'Terang')}${seg('dark', 'Gelap')}</div></div>
    <div class="card up d3" id="linkCard"><h3>SATU AKUN</h3><div class="kv">Tautkan perangkat ini dengan perangkat Kamu yang lain supaya chat tersinkron dan orang lain melihat Kamu sebagai satu kontak. Jalan saat semuanya berada di jaringan yang sama.</div><div id="linkBody" class="kv" style="margin-top:10px">…</div></div>
    <div class="card up d3"><h3>CADANGAN CHAT</h3><div class="kv">Simpan riwayat chat ke satu file .sapaku, atau gabungkan file itu ke Sapaku ini. Pesan yang sudah ada tidak ditimpa. File dan foto tidak ikut.</div><div style="margin-top:12px;display:flex;gap:8px;flex-wrap:wrap"><button class="btn sm" id="exportAll">Ekspor semua</button><button class="btn sm" id="importBtn">Impor…</button></div></div>
    <div class="card up d3"><h3>BERSIHKAN KONTAK</h3><div class="kv">Hapus semua kontak yang sedang offline beserta chatnya, misalnya kontak lama yang ganti nama atau ID. Hanya di komputer ini; tidak ada yang diberi tahu.</div><div style="margin-top:12px"><button class="btn sm danger" id="forgetOff">Hapus yang offline</button></div></div>
    ${standalone() ? '' : `<div class="card up d3"><h3>PASANG DI LAYAR UTAMA</h3><div class="kv">Di Safari, ketuk <b>Bagikan</b> lalu <b>Tambah ke Layar Utama</b>. Sapaku akan terbuka layar penuh seperti aplikasi.</div></div>`}
    <div class="card up d4"><h3>TENTANG</h3><div class="kv">Sapaku Web jalan lewat aplikasi Sapaku di komputer <b>${esc(S.host)}</b>. Kalau komputer itu mati atau Sapaku ditutup, kamu ikut offline.</div><div style="margin-top:12px"><button class="btn sm danger" id="logoutBtn">Keluar dari perangkat ini</button></div></div>`;
  $('#nameF').onsubmit = async (e) => {
    e.preventDefault();
    try { S.me = await call('profile', { name: $('#meName').value }); toast('Tersimpan', 'Nama diperbarui'); renderMe(); } catch (er) { fail(er); }
  };
  $('#meView').querySelectorAll('[data-theme]').forEach((b) => (b.onclick = () => setTheme(b.dataset.theme)));
  renderLink();
  $('#exportAll').onclick = () => exportChats('all', false);
  $('#importBtn').onclick = importChats;
  $('#forgetOff').onclick = forgetOffline;
  $('#logoutBtn').onclick = async () => {
    if (!confirm('Keluar dari Sapaku di perangkat ini? Riwayat chat di perangkat ini akan dihapus. Untuk masuk lagi, pindai kode QR di komputer.')) return;
    try { await fetch('/api/logout', { method: 'POST' }); } catch {}
    localStorage.removeItem('lastRead');
    location.replace('/');
  };
}

async function renderLink() {
  const box = $('#linkBody');
  if (!box) return;
  let own = [];
  try { own = await call('ownDevices'); } catch {}
  const nearby = [...S.peers.values()].filter((p) => p.online && !isOwn(p.id));
  box.innerHTML = `${own.length ? `<div>Tertaut: ${own.map((i) => `<b>${esc(S.peers.get(i)?.name || 'Perangkat lain')}</b>`).join(', ')}.</div>` : '<div>Belum ada perangkat lain yang tertaut.</div>'}
    <div style="margin-top:10px;display:flex;gap:8px;align-items:center;flex-wrap:wrap"><button class="btn sm" id="lkShow">Tampilkan kode</button><b id="lkCode" style="font-size:20px;letter-spacing:3px"></b></div>
    <div style="margin-top:10px;display:flex;gap:8px;flex-wrap:wrap"><select id="lkHost">${nearby.length ? nearby.map((p) => `<option value="${esc(p.id)}">${esc(p.name)}</option>`).join('') : '<option value="">Tidak ada perangkat terlihat</option>'}</select><input id="lkIn" inputmode="numeric" maxlength="6" placeholder="Kode 6 angka" style="width:130px"><button class="btn sm" id="lkJoin"${nearby.length ? '' : ' disabled'}>Gabung</button></div>
    <div style="margin-top:8px">Di perangkat A ketuk "Tampilkan kode". Di perangkat B pilih A, ketik kodenya, lalu Gabung. Kode berlaku 5 menit.</div>
    ${own.length ? '<div style="margin-top:10px"><button class="btn sm danger" id="lkLeave">Lepas dari akun</button></div>' : ''}`;
  $('#lkShow').onclick = async () => { try { const c = await call('linkStart'); $('#lkCode').textContent = c.slice(0, 3) + ' ' + c.slice(3); } catch (e) { fail(e); } };
  $('#lkJoin').onclick = async () => {
    const b = $('#lkJoin'); b.disabled = true;
    try { S.me = await call('link', { peer: $('#lkHost').value, text: $('#lkIn').value }, 20000); toast('Tertaut', 'Chat sedang disinkronkan'); reloadAll(0); } catch (e) { fail(e); b.disabled = false; }
  };
  if ($('#lkLeave')) $('#lkLeave').onclick = async () => {
    if (!confirm('Lepas perangkat ini dari akun? Chat yang sudah tersinkron tetap ada.')) return;
    try { S.me = await call('unlink'); toast('Terlepas', 'Kembali menjadi akun sendiri'); reloadAll(0); } catch (e) { fail(e); }
  };
}

function renderAll() {
  renderList();
  if (S.tab === 'Files') renderFiles();
  if (S.tab === 'Me') renderMe();
  if (S.active) { renderHead(); renderTimeline(); }
}

// ---------- join ----------
const code = new URLSearchParams(location.search).get('k');
const oneAccount = new URLSearchParams(location.search).get('a') === '1';
const rejoinCode = new URLSearchParams(location.search).get('r');
async function boot() {
  applyTheme();
  let me = null;
  // "Masuk lagi" QR from the computer: same phone, same name and chats.
  if (rejoinCode) {
    try {
      const r = await fetch('/api/rejoin', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ code: rejoinCode }) });
      const j = await r.json().catch(() => ({}));
      if (r.ok) { history.replaceState(null, '', '/'); return start(true); }
      history.replaceState(null, '', '/');
      show('join');
      $('#joinForm').hidden = true; $('#joinBtn').hidden = true; $('#joinNoCode').hidden = false;
      $('#joinErr').textContent = j.error || 'Kode masuk lagi tidak berlaku';
      return;
    } catch {}
  }
  try { const r = await fetch('/api/me', { cache: 'no-store' }); if (r.ok) me = await r.json(); } catch {}
  if (me) return start();
  show('join');
  $('#installHint').hidden = standalone();
  $('#joinForm').hidden = !code;
  $('#joinNoCode').hidden = !!code;
  $('#joinBtn').hidden = !code;
  if (code) setTimeout(() => $('#joinName').focus(), 400);
}
$('#joinF').onsubmit = async (e) => {
  e.preventDefault();
  const name = $('#joinName').value.trim();
  if (!name) return;
  $('#joinBtn').disabled = true; $('#joinErr').textContent = '';
  try {
    const r = await fetch('/api/join', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ code, name, account: oneAccount }) });
    const j = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(j.error || 'Gagal masuk');
    history.replaceState(null, '', '/');
    start(true);
  } catch (er) { $('#joinErr').textContent = er.message; $('#joinBtn').disabled = false; }
};
function start(animate) {
  if (code) history.replaceState(null, '', '/');
  show('main');
  if (animate) anim($('#main'), 'enter', 400);
  connBanner('Menyambung ke komputer…');
  connect();
  setTimeout(moveToName, 1500);
}

// The computer's IP address can change (another Wi-Fi, a new lease). Its name address
// (sapaku-xxxx.local) stays, so open Sapaku there once, still signed in.
async function moveToName() {
  if (location.protocol !== 'http:' || location.hostname.endsWith('.local') || location.hash.length > 1) return;
  if (sessionStorage.getItem('moveTried')) return;
  sessionStorage.setItem('moveTried', '1');
  try {
    const here = await (await fetch('/api/ping', { cache: 'no-store' })).json();
    if (!here || !here.name) return;
    const base = `http://${here.name}.local${location.port ? ':' + location.port : ''}`;
    const ctl = new AbortController();
    const t = setTimeout(() => ctl.abort(), 2500);
    const there = await (await fetch(base + '/api/ping', { cache: 'no-store', signal: ctl.signal })).json();
    clearTimeout(t);
    if (!there || there.name !== here.name) return;
    if (standalone()) {
      // A Home Screen app keeps its own address; it can't move by itself.
      if (!localStorage.getItem('moveHint')) {
        localStorage.setItem('moveHint', '1');
        toast('Pasang ulang di Layar Utama', `Buka ${base} di Safari lalu tambah ke Layar Utama, supaya tetap jalan walau alamat komputer berubah.`, { ms: 9000 });
      }
      return;
    }
    const r = await fetch('/api/pindah', { method: 'POST', cache: 'no-store' });
    const j = await r.json().catch(() => ({}));
    if (r.ok && j.url && j.url.startsWith(base + '/')) location.replace(j.url);
  } catch {}
}
boot();
