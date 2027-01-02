const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const api = (method, path, body) => invoke('api', { method, path, body });
const $ = s => document.querySelector(s);
const enc = encodeURIComponent;
const EASE = 'cubic-bezier(.32, .72, 0, 1)';
const RM = matchMedia('(prefers-reduced-motion: reduce)');

// Logos: simple-icons 16.37 (CC0) paths; Teams is its macOS app icon; LinkedIn is not in simple-icons, so its "in".
const svg = (d, fill = '#fff') => `<svg viewBox="0 0 24 24"><path fill="${fill}" d="${d}"/></svg>`;
const NETS = {
  whatsapp: { label: 'WhatsApp', color: '#25D366', cmd: 'ws', logo: svg('M17.472 14.382c-.297-.149-1.758-.867-2.03-.967-.273-.099-.471-.148-.67.15-.197.297-.767.966-.94 1.164-.173.199-.347.223-.644.075-.297-.15-1.255-.463-2.39-1.475-.883-.788-1.48-1.761-1.653-2.059-.173-.297-.018-.458.13-.606.134-.133.298-.347.446-.52.149-.174.198-.298.298-.497.099-.198.05-.371-.025-.52-.075-.149-.669-1.612-.916-2.207-.242-.579-.487-.5-.669-.51-.173-.008-.371-.01-.57-.01-.198 0-.52.074-.792.372-.272.297-1.04 1.016-1.04 2.479 0 1.462 1.065 2.875 1.213 3.074.149.198 2.096 3.2 5.077 4.487.709.306 1.262.489 1.694.625.712.227 1.36.195 1.871.118.571-.085 1.758-.719 2.006-1.413.248-.694.248-1.289.173-1.413-.074-.124-.272-.198-.57-.347m-5.421 7.403h-.004a9.87 9.87 0 01-5.031-1.378l-.361-.214-3.741.982.998-3.648-.235-.374a9.86 9.86 0 01-1.51-5.26c.001-5.45 4.436-9.884 9.888-9.884 2.64 0 5.122 1.03 6.988 2.898a9.825 9.825 0 012.893 6.994c-.003 5.450-4.437 9.884-9.885 9.884m8.413-18.297A11.815 11.815 0 0012.05 0C5.495 0 .16 5.335.157 11.892c0 2.096.547 4.142 1.588 5.945L.057 24l6.305-1.654a11.882 11.882 0 005.683 1.448h.005c6.554 0 11.89-5.335 11.893-11.893a11.821 11.821 0 00-3.48-8.413Z') },
  instagram: { label: 'Instagram', color: 'radial-gradient(circle at 30% 107%, #fdf497 0%, #fdf497 5%, #fd5949 45%, #d6249f 60%, #285aeb 90%)', cmd: 'ig', logo: svg('M7.0301.084c-1.2768.0602-2.1487.264-2.911.5634-.7888.3075-1.4575.72-2.1228 1.3877-.6652.6677-1.075 1.3368-1.3802 2.127-.2954.7638-.4956 1.6365-.552 2.914-.0564 1.2775-.0689 1.6882-.0626 4.947.0062 3.2586.0206 3.6671.0825 4.9473.061 1.2765.264 2.1482.5635 2.9107.308.7889.72 1.4573 1.388 2.1228.6679.6655 1.3365 1.0743 2.1285 1.38.7632.295 1.6361.4961 2.9134.552 1.2773.056 1.6884.069 4.9462.0627 3.2578-.0062 3.668-.0207 4.9478-.0814 1.28-.0607 2.147-.2652 2.9098-.5633.7889-.3086 1.4578-.72 2.1228-1.3881.665-.6682 1.0745-1.3378 1.3795-2.1284.2957-.7632.4966-1.636.552-2.9124.056-1.2809.0692-1.6898.063-4.948-.0063-3.2583-.021-3.6668-.0817-4.9465-.0607-1.2797-.264-2.1487-.5633-2.9117-.3084-.7889-.72-1.4568-1.3876-2.1228C21.2982 1.33 20.628.9208 19.8378.6165 19.074.321 18.2017.1197 16.9244.0645 15.6471.0093 15.236-.005 11.977.0014 8.718.0076 8.31.0215 7.0301.0839m.1402 21.6932c-1.17-.0509-1.8053-.2453-2.2287-.408-.5606-.216-.96-.4771-1.3819-.895-.422-.4178-.6811-.8186-.9-1.378-.1644-.4234-.3624-1.058-.4171-2.228-.0595-1.2645-.072-1.6442-.079-4.848-.007-3.2037.0053-3.583.0607-4.848.05-1.169.2456-1.805.408-2.2282.216-.5613.4762-.96.895-1.3816.4188-.4217.8184-.6814 1.3783-.9003.423-.1651 1.0575-.3614 2.227-.4171 1.2655-.06 1.6447-.072 4.848-.079 3.2033-.007 3.5835.005 4.8495.0608 1.169.0508 1.8053.2445 2.228.408.5608.216.96.4754 1.3816.895.4217.4194.6816.8176.9005 1.3787.1653.4217.3617 1.056.4169 2.2263.0602 1.2655.0739 1.645.0796 4.848.0058 3.203-.0055 3.5834-.061 4.848-.051 1.17-.245 1.8055-.408 2.2294-.216.5604-.4763.96-.8954 1.3814-.419.4215-.8181.6811-1.3783.9-.4224.1649-1.0577.3617-2.2262.4174-1.2656.0595-1.6448.072-4.8493.079-3.2045.007-3.5825-.006-4.848-.0608M16.953 5.5864A1.44 1.44 0 1 0 18.39 4.144a1.44 1.44 0 0 0-1.437 1.4424M5.8385 12.012c.0067 3.4032 2.7706 6.1557 6.173 6.1493 3.4026-.0065 6.157-2.7701 6.1506-6.1733-.0065-3.4032-2.771-6.1565-6.174-6.1498-3.403.0067-6.156 2.771-6.1496 6.1738M8 12.0077a4 4 0 1 1 4.008 3.9921A3.9996 3.9996 0 0 1 8 12.0077') },
  discord: { label: 'Discord', color: '#5865F2', cmd: 'dc', logo: svg('M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z') },
  teams: { label: 'Teams', color: 'transparent', cmd: 'te', logo: '<img src="nets/teams.png" alt="">' },
  linkedin: { label: 'LinkedIn', color: '#0A66C2', cmd: 'li', logo: '<b>in</b>' },
  sms: { label: 'SMS', color: '#fff', cmd: 'sm', logo: svg('M12 0A12 12 0 0 0 0 12a12 12 0 0 0 12 12 12 12 0 0 0 12-12A12 12 0 0 0 12 0zM4.911 7.089h11.456a2.197 2.197 0 0 1 2.165 2.19v5.863a2.213 2.213 0 0 1-2.177 2.178H8.04c-1.174 0-2.04-.99-2.04-2.178v-4.639L4.503 7.905c-.31-.42-.05-.816.408-.816zm3.415 2.19c-.347 0-.68.21-.68.544 0 .334.333.544.68.544h7.905c.346 0 .68-.21.68-.544 0-.334-.334-.545-.68-.545zm0 2.177c-.347 0-.68.21-.68.544 0 .334.333.544.68.544h7.905c.346 0 .68-.21.68-.544 0-.334-.334-.544-.68-.544zm-.013 2.19c-.346 0-.68.21-.68.544 0 .334.334.544.68.544h5.728c.347 0 .68-.21.68-.544 0-.334-.333-.545-.68-.545z', '#1A73E8') },
  snapchat: { label: 'Snapchat', color: '#FFFC00', cmd: 'sc', logo: `<svg viewBox="-1 -1 26 26"><path fill="#fff" stroke="#000" stroke-width="1.4" d="M12.206.793c.99 0 4.347.276 5.93 3.821.529 1.193.403 3.219.299 4.847l-.003.06c-.012.18-.022.345-.03.51.075.045.203.09.401.09.3-.016.659-.12 1.033-.301.165-.088.344-.104.464-.104.182 0 .359.029.509.09.45.149.734.479.734.838.015.449-.39.839-1.213 1.168-.089.029-.209.075-.344.119-.45.135-1.139.36-1.333.81-.09.224-.061.524.12.868l.015.015c.06.136 1.526 3.475 4.791 4.014.255.044.435.27.42.509 0 .075-.015.149-.045.225-.24.569-1.273.988-3.146 1.271-.059.091-.12.375-.164.57-.029.179-.074.36-.134.553-.076.271-.27.405-.555.405h-.03c-.135 0-.313-.031-.538-.074-.36-.075-.765-.135-1.273-.135-.3 0-.599.015-.913.074-.6.104-1.123.464-1.723.884-.853.599-1.826 1.288-3.294 1.288-.06 0-.119-.015-.18-.015h-.149c-1.468 0-2.427-.675-3.279-1.288-.599-.42-1.107-.779-1.707-.884-.314-.045-.629-.074-.928-.074-.54 0-.958.089-1.272.149-.211.043-.391.074-.54.074-.374 0-.523-.224-.583-.42-.061-.192-.09-.389-.135-.567-.046-.181-.105-.494-.166-.57-1.918-.222-2.95-.642-3.189-1.226-.031-.063-.052-.15-.055-.225-.015-.243.165-.465.42-.509 3.264-.54 4.73-3.879 4.791-4.02l.016-.029c.18-.345.224-.645.119-.869-.195-.434-.884-.658-1.332-.809-.121-.029-.24-.074-.346-.119-1.107-.435-1.257-.93-1.197-1.273.09-.479.674-.793 1.168-.793.146 0 .27.029.383.074.42.194.789.3 1.104.3.234 0 .384-.06.465-.105l-.046-.569c-.098-1.626-.225-3.651.307-4.837C7.392 1.077 10.739.807 11.727.807l.419-.015h.06z"/></svg>` },
  telegram: { label: 'Telegram', color: '#fff', cmd: 'tg', logo: svg('M11.944 0A12 12 0 0 0 0 12a12 12 0 0 0 12 12 12 12 0 0 0 12-12A12 12 0 0 0 12 0a12 12 0 0 0-.056 0zm4.962 7.224c.1-.002.321.023.465.14a.506.506 0 0 1 .171.325c.016.093.036.306.02.472-.18 1.898-.962 6.502-1.36 8.627-.168.9-.499 1.201-.82 1.23-.696.065-1.225-.46-1.9-.902-1.056-.693-1.653-1.124-2.678-1.8-1.185-.78-.417-1.21.258-1.91.177-.184 3.247-2.977 3.307-3.23.007-.032.014-.15-.056-.212s-.174-.041-.249-.024c-.106.024-1.793 1.14-5.061 3.345-.48.33-.913.49-1.302.48-.428-.008-1.252-.241-1.865-.44-.752-.245-1.349-.374-1.297-.789.027-.216.325-.437.893-.663 3.498-1.524 5.83-2.529 6.998-3.014 3.332-1.386 4.025-1.627 4.476-1.635z', '#26A5E4') },
  matrix: { label: 'Matrix', color: 'transparent', cmd: 'mx', logo: '<img src="nets/element.png" alt="">' },
  other: { label: 'Other', color: '#8a8a92', cmd: null, logo: '<b>?</b>' },
};
function netOf(chat) {
  const s = `${chat.network} ${chat.accountID}`.toLowerCase();
  if (s.includes('whatsapp')) return 'whatsapp';
  if (s.includes('instagram')) return 'instagram';
  if (s.includes('discord')) return 'discord';
  if (s.includes('teams')) return 'teams';
  if (s.includes('linkedin')) return 'linkedin';
  if (s.includes('google messages') || s.includes('gmessages') || s.includes('sms')) return 'sms';
  if (s.includes('snapchat')) return 'snapchat';
  if (s.includes('telegram')) return 'telegram';
  if (s.includes('matrix') || s.includes('hungryserv')) return 'matrix';
  return 'other';
}

// Reduce Motion keeps every change visible as a short fade, never a jump.
function anim(el, frames, ms, easing = EASE) {
  if (RM.matches) {
    frames = frames.opacity ? { opacity: frames.opacity } : { opacity: [0.4, 1] };
    ms = Math.min(ms, 120);
  }
  return el.animate(frames, { duration: ms, easing });
}

// Height and opacity together, the content clipped by its own box, so what follows moves with it.
function collapse(el, hide, ms = 240) {
  if (el.hidden === hide && !el._anim) return Promise.resolve();
  el._anim?.cancel();
  el.hidden = false;
  const h = el.scrollHeight, cs = getComputedStyle(el);
  const open = { height: h + 'px', opacity: 1, paddingTop: cs.paddingTop, paddingBottom: cs.paddingBottom, marginTop: cs.marginTop, marginBottom: cs.marginBottom };
  const shut = { height: '0px', opacity: 0, paddingTop: '0px', paddingBottom: '0px', marginTop: '0px', marginBottom: '0px' };
  el.style.overflow = 'hidden';
  const a = (el._anim = anim(el, Object.fromEntries(Object.keys(open).map(k => [k, hide ? [open[k], shut[k]] : [shut[k], open[k]]])), ms));
  return a.finished
    .then(() => { el._anim = null; el.style.overflow = ''; el.hidden = hide; })
    .catch(() => {});
}

// Lowercase, accents off, Greek and Cyrillic lookalikes as Latin: "faustine" finds "ƒαustine".
const LOOK = { ƒ: 'f', α: 'a', β: 'b', ε: 'e', η: 'n', ι: 'i', κ: 'k', ν: 'v', ο: 'o', ρ: 'p', τ: 't', υ: 'u', χ: 'x', ω: 'w', а: 'a', е: 'e', о: 'o', р: 'p', с: 'c', х: 'x', ı: 'i', ł: 'l' };
const fold = s => String(s || '').normalize('NFKD').replace(/\p{M}/gu, '').toLowerCase().replace(/./g, c => LOOK[c] || c);
const esc = s => String(s ?? '').replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const linkify = s => esc(s).replace(/https?:\/\/[^\s<]+/g, u => `<a href="${u}" target="_blank" rel="noreferrer">${u}</a>`);
const asset = url => /^(data|blob):/.test(url) ? url : `beeper://localhost/asset?url=${enc(url)}`;
// A picture's box is sized from its known dimensions (280 × 320 at most) before it loads, so nothing below it moves.
const fit = s => { if (!s?.width || !s?.height) return ''; const k = Math.min(1, 280 / s.width, 320 / s.height); return ` width="${Math.round(s.width * k)}" height="${Math.round(s.height * k)}"`; };
const netMark = key => { const n = NETS[key]; return `<span class="net" style="background:${n.color}" title="${n.label}">${n.logo}</span>`; };
function hue(s) { let h = 0; for (const c of s) h = (h * 31 + c.charCodeAt(0)) % 360; return h; }
// Each picture in turn (Instagram's default comes back 404), the initials only once none loads.
function avatar(item) {
  const initials = (item.name || '?').split(/\s+/).filter(Boolean).slice(0, 2).map(w => [...w][0]).join('').toUpperCase();
  const color = `hsl(${hue(item.name || '')} 55% 62%)`;
  // A group chat: the logo of the app it comes from, then up to 4 of its members' pictures in one round tile, like a
  // folded group (its own picture when no member has one).
  if (item.kind === 'group' && !item._plain) {
    const faces = item.faces || [];
    const logo = netMark(netOf(item.chats[0]));
    if (!faces.length) return `<div class="av faces members">${logo}${avatar({ ...item, _plain: true })}</div>`;
    const img = f => `<img src="${esc(asset(f))}" onerror="this.onerror=null;this.src='data:image/svg+xml,%3Csvg xmlns=%22http://www.w3.org/2000/svg%22/%3E'">`;
    return `<div class="av faces members">${logo}<div class="av tile">${faces.slice(0, 4).map(img).join('')}</div></div>`;
  }
  const [first, ...rest] = item.imgs || [];
  if (!first) return `<div class="av" style="background:${color}">${esc(initials)}</div>`;
  return `<div class="av" data-initials="${esc(initials)}" data-color="${color}"><img src="${esc(asset(first))}" data-next="${esc(JSON.stringify(rest))}" onerror="nextPicture(this)"></div>`;
}
function nextPicture(img) {
  const [url, ...rest] = JSON.parse(img.dataset.next);
  if (url) { img.dataset.next = JSON.stringify(rest); img.src = asset(url); return; }
  const av = img.parentNode;
  if (!av) return;
  av.style.background = av.dataset.color;
  av.textContent = av.dataset.initials;
}
function when(iso, long) {
  if (!iso) return '';
  const d = new Date(iso), now = new Date();
  if (d.toDateString() === now.toDateString()) return d.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' });
  if (now - d < 6 * 864e5) return d.toLocaleDateString('fr-FR', { weekday: long ? 'long' : 'short' });
  return d.toLocaleDateString('fr-FR', long ? { day: 'numeric', month: 'long', year: 'numeric' } : { day: '2-digit', month: '2-digit' });
}
const netsOf = item => [...new Set(item.chats.map(netOf))];

const state = { byId: new Map(), cur: null, seq: 0, msgs: [], older: {}, pool: [], target: null, favs: new Set(JSON.parse(localStorage.favs || '[]')) };

/* ---------- Sidebar ---------- */

const MUTED = '<svg class="muted" viewBox="0 0 16 16" aria-label="Muted"><path d="M4 6.5a4 4 0 0 1 6.9-2.7M12 7v2.5l1.5 2H5M6.5 13.5a1.5 1.5 0 0 0 3 0M2.5 2.5l11 11"/></svg>';
function fill(n, item) {
  // A person: the logo of the app with their latest message only.
  const nets = item.kind === 'person' ? [netOf(item.chats.reduce((a, c) => (c.last > a.last ? c : a)))] : [];
  const muted = item.chats.length && item.chats.every(c => c.muted);
  const sig = JSON.stringify([item.name, item.original, item.imgs, item.faces, item.unread, item.last, nets, muted]);
  if (n._sig === sig) return;
  const wasUnread = n._unread || 0;
  n._sig = sig;
  n._unread = item.unread;
  n.classList.toggle('unread', item.unread > 0);
  const pic = nets.length ? `<div class="av faces members">${nets.map(netMark).join('')}${avatar(item)}</div>` : avatar(item);
  n.innerHTML = `${pic}<div class="body"><div class="top"><span class="name">${esc(item.name || 'Unnamed')}${muted ? MUTED : ''}${item.original ? `<span class="orig">${esc(item.original)}</span>` : ''}</span><span class="time">${when(item.last)}</span></div>
    <div class="bottom">${item.unread ? `<span class="badge">${item.unread}</span>` : ''}</div></div>`;
  if (item.unread && !wasUnread && n.isConnected) anim(n.querySelector('.badge'), { scale: [0.4, 1], opacity: [0, 1] }, 200);
}

// FLIP: rows keep their place on screen, then glide to where the new order puts them.
function renderList(box, items) {
  const before = new Map([...box.children].map(n => [n.dataset.id, n.getBoundingClientRect().top]));
  const keep = new Set(items.map(i => i.id));
  // A row that drops only because its place is past the end (the open one let go) slides down there instead of fading.
  const further = box.id === 'people' && !RM.matches ? new Set((state.all || []).filter(listed).map(i => i.id)) : new Set();
  const sinking = [];
  for (const n of [...box.children]) {
    if (!keep.has(n.dataset.id) && !n.dataset.leaving) {
      n.dataset.leaving = '1';
      if (further.has(n.dataset.id)) sinking.push(n);
      else collapse(n, true, 220).then(() => n.remove());
    }
  }
  let prev = null;
  for (const item of items) {
    // A row still sliding out is not reused: it would be removed once its slide ends.
    let n = box.querySelector(`:scope > [data-id="${CSS.escape(item.id)}"]:not([data-leaving])`);
    const fresh = !n;
    if (fresh) {
      n = document.createElement('div');
      n.className = 'row';
      n.dataset.id = item.id;
      n.onclick = () => {
        if (n._dragged) return;
        select(n.dataset.id);
      };
      if (box.id === 'people' || box.id === 'favs') dragFrom(n);
      n.oncontextmenu = e => { e.preventDefault(); select(n.dataset.id); openMore(n); };
    }
    fill(n, item);
    let at = prev ? prev.nextSibling : box.firstChild;
    while (at && at.dataset.leaving) at = at.nextSibling;
    if (n !== at) box.insertBefore(n, at);
    if (fresh && before.size) anim(n, { opacity: [0, 1] }, 220);
    prev = n;
  }
  for (const n of sinking) {
    box.appendChild(n);
    n.style.cssText = 'z-index: 1; background: #000';
  }
  for (const n of box.children) {
    const top = before.get(n.dataset.id);
    if (top == null || (n.dataset.leaving && !sinking.includes(n))) continue;
    const dy = top - n.getBoundingClientRect().top;
    const a = Math.abs(dy) > 1 && anim(n, { transform: [`translateY(${dy}px)`, 'none'] }, sinking.includes(n) ? 380 : 300);
    if (sinking.includes(n)) (a ? a.finished.catch(() => {}) : Promise.resolve()).then(() => n.remove());
  }
}

// The selection pill (tab-pill template, vertical): its front edge leads, so for a moment it covers both rows.
function movePill(ms) {
  const pill = $('.sel'), inner = $('.inner');
  const n = state.cur && document.querySelector(`#list .row[data-id="${CSS.escape(state.cur.id)}"]`);
  document.querySelectorAll('#list .row.on').forEach(r => r !== n && r.classList.remove('on'));
  const visible = n && !n.hidden && !n.dataset.leaving;
  if (!visible) { pill.style.opacity = 0; return; }
  n.classList.add('on');
  const top = n.offsetTop, bottom = inner.offsetHeight - top - n.offsetHeight;
  const was = pill.style.opacity === '1';
  const down = top > parseFloat(pill.style.top || 0);
  const [front, back] = RM.matches ? [0, 0] : ms ? [ms, ms] : [170, 250];
  pill.style.transition = was ? `top ${down ? back : front}ms ${EASE}, bottom ${down ? front : back}ms ${EASE}, opacity 150ms` : 'opacity 150ms';
  Object.assign(pill.style, { top: top + 'px', bottom: bottom + 'px', opacity: 1 });
}

// Drawing every person (hundreds of rows and pictures) made the app slow: the list holds the newest that fit
// on screen (the last one cut off), those with unread messages and the open one; scrolling past the end doubles it.
// A search looks through everyone but draws the 30 newest matches.
function fits() {
  const list = $('#list'), row = $('#people .row:not([data-leaving])')?.offsetHeight || 56;
  const room = list.clientHeight - parseFloat(getComputedStyle(list).paddingBottom) - $('#favs').offsetHeight;
  return Math.max(3, Math.ceil(room / row));
}
// A favorite shows in the rows above instead; someone in a group stays in the list like anyone else.
const listed = i => !isFav(i) && (!i.hidden || i.id === state.cur?.id);
// Waiting on me: a person or a group with an unread badge (an answer or ⌘K clears it).
const awaits = i => i?.unread > 0;
// The chats waiting on me come first, right under the favorites, newest first.
function shown(items) {
  items = items.filter(listed);
  items = [...items.filter(awaits), ...items.filter(i => !awaits(i))];
  const max = state.more || fits();
  const at = items.findIndex(i => i.id === state.cur?.id);
  const out = items.filter((i, n) => n < max || (i.unread > 0 && n !== at));
  // An open conversation from further down (the group bar, a search) shows on top instead of past the screen.
  if (at >= max) out.unshift(items[at]);
  return out;
}
// Within a screen of the list's end (a wheel turn there too, even one too short to scroll), twice as many people show,
// so the rows are in before the scroll reaches them.
function moreRows() {
  const list = $('#list');
  if (list.scrollHeight - list.scrollTop - list.clientHeight > list.clientHeight) return;
  const have = $('#people').querySelectorAll('.row:not([data-leaving])').length;
  if (have >= (state.all || []).filter(i => listed(i) && !i.hidden).length) return;
  state.more = have * 2;
  showLists();
}
$('#list').addEventListener('wheel', e => { if (e.deltaY > 0) moreRows(); }, { passive: true });
$('#list').addEventListener('scroll', moreRows, { passive: true });
// A favorite is kept by its chats' ids, so it stays one after a merge or a split changes the person's id.
const isFav = item => item.chats.some(c => state.favs.has(c.id));
function toggleFav(item) {
  const on = !isFav(item);
  for (const c of item.chats) on ? state.favs.add(c.id) : state.favs.delete(c.id);
  localStorage.favs = JSON.stringify([...state.favs]);
  showLists();
}
// Favorites keep the order he gives them (⌘ + arrows), new ones last.
const favRank = item => Math.min(...item.chats.map(c => [...state.favs].indexOf(c.id)).filter(n => n >= 0));
// A group keeps its people in the order of its ids, so the same moves reorder a group's strip.
function moveFav(item, key, tab) {
  const strip = tab ? members(tab) : (state.all || []).filter(isFav).sort((a, b) => favRank(a) - favRank(b));
  const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: tab ? -5 : -1, ArrowDown: tab ? 5 : 1 }[key];
  const from = strip.indexOf(item), to = Math.max(0, Math.min(strip.length - 1, from + step));
  if (from < 0 || to === from) return;
  strip.splice(to, 0, ...strip.splice(from, 1));
  const ids = tab ? new Set(tab.ids) : state.favs;
  const order = new Set([...strip.flatMap(i => i.chats.map(c => c.id)).filter(id => ids.has(id)), ...ids]);
  if (tab) { tab.ids = [...order]; saveTabs(); }
  else { state.favs = order; localStorage.favs = JSON.stringify([...order]); }
  showLists();
}
// Each group, then the favorites; being in a group does not make someone a favorite.
function showLists() {
  const all = state.all || [];
  drawTop(all.filter(isFav).sort((a, b) => favRank(a) - favRank(b)));
  drawGroups();
  renderList($('#people'), shown(all));
  movePill();
}
// Favorites: rows like any chat, kept at the top of the list in his order, a white rule under them.
function drawTop(items) {
  const box = $('#favs');
  if (!items.length) {
    if (!box.hidden && !box._closing) { box._closing = true; collapse(box, true).then(() => { box._closing = false; box.replaceChildren(); }); }
    return;
  }
  const opening = box._drawn && (box.hidden || box._closing);
  box._closing = false;
  box._drawn = true;
  box.hidden = false;
  renderList(box, items);
  if (opening) collapse(box, false);
}
// A group's people: their pictures in a strip, in its order; a dot when unread.
function drawFavs(box, items, tab) {
  const was = new Map([...box.children].map(b => [b.dataset.id, b.getBoundingClientRect()]));
  const had = new Set(was.keys());
  // A strip that comes back unfolds (not on the first draw).
  const opening = box._drawn && (box.hidden || box._closing);
  box._closing = false;
  box._drawn = true;
  box.hidden = false;
  const h0 = box.offsetHeight;
  box.innerHTML = tab && !items.length ? `<div class="favs-empty">Drag someone here</div>` : items.map(i => `<button class="fav${i.id === state.cur?.id ? ' on' : ''}${i.unread ? ' unread' : ''}" data-id="${esc(i.id)}" title="${esc(i.name || 'Unnamed')}">${avatar(i)}</button>`).join('');
  if (!opening && h0 && box.offsetHeight !== h0) {
    box.style.overflow = 'hidden';
    anim(box, { height: [h0 + 'px', box.offsetHeight + 'px'] }, 260).finished.then(() => (box.style.overflow = ''), () => {});
  }
  const bs = [...box.querySelectorAll('.fav')];
  // Every new rect is read before the first animation starts: an animate() in the loop would force a style pass per row.
  const nows = bs.map(b => was.has(b.dataset.id) ? b.getBoundingClientRect() : null);
  bs.forEach((b, k) => {
    b.onclick = () => b._dragged || select(b.dataset.id);
    dragFrom(b);
    b.oncontextmenu = e => { e.preventDefault(); select(b.dataset.id); openMore(b); };
    if (had.size && !had.has(b.dataset.id)) anim(b, { scale: [0.5, 1], opacity: [0, 1] }, 260);
    const old = was.get(b.dataset.id), now = nows[k];
    if (old && (old.left !== now.left || old.top !== now.top)) anim(b, { translate: [`${old.left - now.left}px ${old.top - now.top}px`, '0 0'] }, 260);
  });
  if (opening) collapse(box, false);
}

// Groups: named sets of people above the favorites, each folded into one bubble of its
// first 4 pictures until clicked; dragging a bubble or a name moves the group in the order.
state.open = new Set();
state.tabs = JSON.parse(localStorage.tabs || '[]');
// Groups made before "one group at most" could share people: each stays in the first one.
{ const seen = new Set(); for (const t of state.tabs) { t.ids = t.ids.filter(id => !seen.has(id)); t.ids.forEach(id => seen.add(id)); } }
const saveTabs = () => { localStorage.tabs = JSON.stringify(state.tabs); };
const tabOf = name => state.tabs.find(t => t.name === name);
const inTab = (item, tab) => item.chats.some(c => tab.ids.includes(c.id));
const tabRank = (item, tab) => Math.min(...item.chats.map(c => tab.ids.indexOf(c.id)).filter(n => n >= 0));
const members = tab => (state.all || []).filter(i => inTab(i, tab)).sort((a, b) => tabRank(a, tab) - tabRank(b, tab));
function drawGroups() {
  const box = $('#tabbox');
  if (box.querySelector('input')) return;
  box.hidden = !state.tabs.length && !(state.all || []).some(isFav);
  const keep = new Set(state.tabs.map(t => t.name));
  for (const sec of [...box.querySelectorAll('.group')]) if (!keep.has(sec.dataset.name)) collapse(sec, true).then(() => sec.remove());
  let row = box.querySelector('.tabrow');
  if (!row) { row = Object.assign(document.createElement('div'), { className: 'tabrow' }); box.prepend(row); }
  let add = row.querySelector('.newgroup');
  if (!add) { add = Object.assign(document.createElement('button'), { className: 'newgroup', textContent: '+', title: 'New group', ariaLabel: 'New group' }); add.onclick = () => newTab(add); }
  // A folded group goes in the row before the +, an open one under the row, each in the groups' order.
  const prev = new Map([[row, null], [box, row]]);
  for (const tab of state.tabs) {
    let sec = [...box.querySelectorAll('.group')].find(g => g.dataset.name === tab.name);
    if (!sec) {
      sec = Object.assign(document.createElement('section'), { className: 'group' });
      sec.dataset.name = tab.name;
      sec.innerHTML = '<button class="grouptile folder"></button><button class="label"></button><div class="strip" hidden></div>';
      for (const b of sec.querySelectorAll('.grouptile, .label')) {
        b.onclick = () => { if (b._dragged) return; const n = sec.dataset.name; state.open[state.open.has(n) ? 'delete' : 'add'](n); showLists(); };
        dragFrom(b, sec);
      }
      if (box.querySelector('.group')) requestAnimationFrame(() => collapse(sec, false));
    }
    const label = sec.querySelector('.label'), bubble = sec.querySelector('.grouptile'), strip = sec.querySelector('.strip');
    const people = members(tab), open = state.open.has(tab.name);
    label.textContent = tab.name;
    sec.classList.toggle('open', open);
    bubble.title = people.length ? `${tab.name}: ${people.map(i => i.name).join(', ')}` : tab.name;
    bubble.innerHTML = people.slice(0, 4).map(i => avatar(i)).join('');
    bubble.classList.toggle('on', people.some(i => i.id === state.cur?.id));
    label.oncontextmenu = e => {
      e.preventDefault();
      menu(label, m => m.append(
        item('Rename…', { action: () => { closeMenu(); nameTab(label, tab.name, name => { sec.dataset.name = name; tab.name = name; }); } }),
        item(`Delete ${tab.name}`, { hint: 'favorites stay', action: () => { closeMenu(); state.tabs = state.tabs.filter(t => t !== tab); saveTabs(); showLists(); } })));
    };
    bubble.oncontextmenu = label.oncontextmenu;
    const parent = open ? box : row, p = prev.get(parent), at = p ? p.nextSibling : parent.firstChild;
    if (sec !== at) parent.insertBefore(sec, at);
    prev.set(parent, sec);
    if (open) {
      drawFavs(strip, people, tab);
      const fold = Object.assign(document.createElement('button'), { className: 'folder less', title: `Fold ${tab.name}`, textContent: '–' });
      fold.onclick = () => { state.open.delete(sec.dataset.name); showLists(); };
      strip.append(fold);
    }
    else strip.hidden = true;
  }
  if (row.lastChild !== add) row.append(add);
}
// A name typed in place of the label; Enter keeps it, esc drops it.
function nameTab(button, value, done) {
  const field = Object.assign(document.createElement('input'), { value, placeholder: 'Group name', spellcheck: false });
  button.replaceWith(field);
  field.focus();
  field.select();
  let over = false;
  const end = keep => {
    if (over) return;
    over = true;
    const name = field.value.trim();
    field.replaceWith(button);
    if (keep && name && (name === value || !tabOf(name))) { done(name); saveTabs(); }
    showLists();
  };
  field.onkeydown = e => { e.stopPropagation(); if (e.key === 'Enter') end(true); if (e.key === 'Escape') end(false); };
  field.onblur = () => end(true);
}
function newTab(button, person) {
  nameTab(button, '', name => {
    state.tabs.push({ name, ids: [] });
    state.open.add(name);
    if (person) addToTab(person, name);
  });
}
// One group at most: joining one leaves the other.
function addToTab(item, name, on = true) {
  for (const t of state.tabs) t.ids = t.ids.filter(id => !item.chats.some(c => c.id === id));
  if (on) tabOf(name).ids.push(...item.chats.map(c => c.id));
  saveTabs();
  showLists();
}
function moveTab(name, to) {
  const tab = tabOf(name), at = state.tabs.findIndex(t => t.name === to);
  if (tab && at >= 0 && tab.name !== to) { state.tabs.splice(state.tabs.indexOf(tab), 1); state.tabs.splice(at, 0, tab); saveTabs(); }
  showLists();
}
// Drag a favorite or a person of the list onto a group to move them there, or onto the top strip to take them out of their group;
// a group's bubble or name (sec given) onto another group to take its place in the order.
function dragFrom(el, sec) {
  el.addEventListener('pointerdown', e => {
    if (e.button !== 0) return;
    const item = sec ? null : state.byId.get(el.dataset.id);
    if (!sec && !item) return;
    const x0 = e.clientX, y0 = e.clientY;
    let ghost = null, over = null;
    const move = ev => {
      if (!ghost) {
        if (Math.hypot(ev.clientX - x0, ev.clientY - y0) < 6) return;
        ghost = (sec ? sec.querySelector('.grouptile') : el.querySelector('.av')).cloneNode(true);
        ghost.classList.add('ghost');
        document.body.append(ghost);
        el.classList.add('dragging');
        const top = $('#favs');
        if (!sec && top.hidden) { top.hidden = false; top.innerHTML = '<div class="favs-empty">Drop here to take them out of their group</div>'; collapse(top, false); }
        anim(ghost, { scale: [0.8, 1] }, 160);
      }
      ghost.style.left = ev.clientX - 24 + 'px';
      ghost.style.top = ev.clientY - 24 + 'px';
      const t = document.elementFromPoint(ev.clientX, ev.clientY)?.closest(sec ? '.group' : '.group, #favs, #tabbox .newgroup') || null;
      if (t !== over) { over?.classList.remove('drop'); over = t; over?.classList.add('drop'); }
    };
    const up = () => {
      removeEventListener('pointermove', move);
      removeEventListener('pointerup', up);
      if (!ghost) return;
      ghost.remove();
      el.classList.remove('dragging');
      over?.classList.remove('drop');
      el._dragged = true;
      setTimeout(() => (el._dragged = false));
      if (sec) return moveTab(sec.dataset.name, over?.dataset.name);
      if (!over) return showLists();
      if (over.id === 'favs') { if (!isFav(item)) toggleFav(item); addToTab(item, '', false); }
      else if (over.classList.contains('newgroup')) newTab(over, item);
      else addToTab(item, over.dataset.name);
    };
    addEventListener('pointermove', move);
    addEventListener('pointerup', up);
  });
}

// ⌘D: a search palette in the middle of the window, over everyone; ↑ ↓ pick, ↵ opens, esc closes.
const palette = $('#palette'), search = $('#search');
function openPalette() {
  if (!palette.hidden && !palette.closing) return search.select();
  // ⌘D right after esc: the closing fade is cut short instead of hiding the reopened palette.
  palette.closing = false;
  palette.hidden = false;
  search.value = '';
  drawResults();
  search.focus();
  anim(palette.firstElementChild, { opacity: [0, 1], scale: [0.96, 1] }, 220);
  anim(palette, { opacity: [0, 1] }, 220);
}
function closePalette() {
  if (palette.hidden || palette.closing) return;
  palette.closing = true;
  const done = () => { if (palette.closing) { palette.hidden = true; palette.closing = false; } };
  anim(palette.firstElementChild, { opacity: [1, 0], scale: [1, 0.96] }, 160);
  anim(palette, { opacity: [1, 0] }, 160).finished.then(done, done);
}
// Someone with no chat yet (a Discord tag, a name on an app never written on): Beeper's contact search on each account,
// after a pause in typing. `show` gets each account's matches as they come; one already in a chat is that person.
let accounts, contactSeq = 0;
function findContacts(q, show) {
  const seq = ++contactSeq;
  if (fold(q).length < 3) return;
  setTimeout(async () => {
    if (seq !== contactSeq) return;
    // Beeper's own account searches its whole directory for 7 s: not people one writes to from here.
    accounts ||= api('GET', '/v1/accounts').then(a => a.filter(x => x.network !== 'Beeper')).catch(() => { accounts = null; return []; });
    for (const a of await accounts) {
      api('GET', `/v1/accounts/${enc(a.accountID)}/contacts?query=${enc(q)}`).then(r => {
        if (seq === contactSeq) show((r.items || []).map(p => contactItem(a, p)));
      }).catch(() => {});
    }
  }, 250);
}
function contactItem(a, p) {
  // A chat's participant id holds the contact's: "@discordgo_<id>:beeper.local".
  const name = p.fullName || p.username || 'Unnamed';
  // Another login's directory gives the same person another id (two Teams logins): the same name on the same app is him.
  const known = state.all.find(i => i.kind === 'person' && i.chats.some(c => c.accountID === a.accountID && c.pid?.includes(`_${p.id}:`)))
    || state.all.find(i => i.kind === 'person' && fold(i.name) === fold(name) && i.chats.some(c => netOf(c) === netOf(a)));
  return known || { id: `contact:${a.accountID}:${p.id}`, kind: 'person', name, original: p.username && p.username !== name ? p.username : null,
    imgs: p.imgURL ? [p.imgURL] : [], unread: 0, last: '', chats: [{ network: a.network, accountID: a.accountID, last: '' }], contact: { accountID: a.accountID, id: p.id } };
}
// Starts the chat on that app (no message is sent), then gives back the person it belongs to.
async function startChat(c) {
  const chat = await api('POST', '/v1/chats', { accountID: c.contact.accountID, type: 'single', participantIDs: [c.contact.id] }).catch(e => toast(`${c.name}: ${e}`));
  if (!chat) return;
  for (let i = 0; i < 20 && loading; i++) await new Promise(r => setTimeout(r, 100));
  await refreshList();
  return [...state.byId.values()].find(i => i.chats.some(x => x.id === chat.id)) || toast(`${c.name}: the chat was started but is not in the list yet`);
}
let contacts = [];
async function openResult(id) {
  closePalette();
  const c = contacts.find(c => c.id === id);
  const person = c?.contact ? await startChat(c) : c;
  select(person?.id || id);
}

// "/whatsapp lea", "/wh lea" or "/ws lea": only those on that app.
function drawResults(e) {
  let q = search.value.trim().toLowerCase(), net = null;
  const m = q.match(/^\/([a-z]+)\s*/);
  if (m) {
    net = Object.keys(NETS).find(k => NETS[k].cmd && (NETS[k].cmd === m[1] || k.startsWith(m[1])));
    if (net) q = q.slice(m[0].length);
  }
  const all = net ? (state.all || []).filter(i => netsOf(i).includes(net)) : state.all || [];
  if (e) {
    contacts = [];
    findContacts(q, more => { contacts.push(...more.filter(c => !net || netsOf(c).includes(net))); drawResults(); });
  }
  const typed = q;
  q = fold(q);
  // Someone is found by their own conversation; the groups they are in show only when there is none.
  const match = i => fold(i.name).includes(q) || fold(i.original).includes(q);
  let items = q ? all.filter(i => i.kind !== 'group' && match(i)) : all;
  // A group whose own name has a word starting with it shows anyway, after them: "gl" is GL even with a Castiglione.
  if (q && items.length) items.push(...all.filter(i => i.kind === 'group' && fold(i.name).split(/[^\p{L}\p{N}]+/u).some(w => w.startsWith(q))));
  if (q && !items.length) items = all.filter(i => i.kind === 'group' && (match(i) || fold(i.who).includes(q)));
  items = items.slice(0, q || net ? 30 : 8);
  const named = new Set(all.filter(i => i.kind !== 'group').map(i => fold(i.name)));
  if (typed) for (const c of contacts) if (!items.some(i => i.id === c.id) && !(c.contact && named.has(fold(c.name)))) items.push(c);
  const hot = !e && $('#results .row.hot')?.dataset.id;
  renderList($('#results'), items);
  $('#results').querySelectorAll('.row:not([data-leaving])').forEach((r, i) => { r.classList.toggle('hot', hot ? r.dataset.id === hot : i === 0); r.classList.toggle('faved', isFav(items.find(i => i.id === r.dataset.id))); r.onclick = () => openResult(r.dataset.id); });
}
search.addEventListener('input', drawResults);
search.addEventListener('keydown', e => {
  const rows = [...$('#results').querySelectorAll('.row:not([data-leaving])')];
  const at = rows.findIndex(r => r.classList.contains('hot'));
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    e.preventDefault();
    const to = rows[Math.max(0, Math.min(rows.length - 1, at + (e.key === 'ArrowDown' ? 1 : -1)))];
    rows.forEach(r => r.classList.toggle('hot', r === to));
    to?.scrollIntoView({ block: 'nearest' });
  } else if (e.key === 'Enter' && rows[at]) { e.preventDefault(); openResult(rows[at].dataset.id); }
  else if (e.key === 'Escape') closePalette();
  else if (e.metaKey && e.key.toLowerCase() === 'm' && state.byId.has(rows[at]?.dataset.id)) {
    e.preventDefault(); e.stopPropagation();
    const id = rows[at].dataset.id;
    closePalette();
    select(id).then(rename);
  }
  else if (e.metaKey && e.key.toLowerCase() === 'f' && state.byId.has(rows[at]?.dataset.id)) {
    e.preventDefault(); e.stopPropagation();
    toggleFav(state.byId.get(rows[at].dataset.id));
    rows[at].classList.toggle('faved', isFav(state.byId.get(rows[at].dataset.id)));
  }
});
palette.addEventListener('pointerdown', e => { if (e.target === palette) closePalette(); });

// `live` is false for the last run's list, drawn at launch until Beeper answers.
function drawList({ people, groups }, live) {
  people.forEach(p => (p.kind = 'person'));
  groups.forEach(g => (g.kind = 'group'));
  [...people, ...groups].forEach(i => applySeen(i, live));
  state.byId = new Map([...people, ...groups].map(i => [i.id, i]));
  // Groups sit among the people, by their latest message.
  state.all = [...people, ...groups].sort((a, b) => (b.last || '').localeCompare(a.last || ''));
  showLists();
  // At launch, on the first list that loads: the conversation open last (by a chat id), else Eliot Gourdoux.
  if (!state.launched) {
    state.launched = true;
    const all = [...state.byId.values()];
    const launch = all.find(i => i.chats.some(c => c.id === localStorage.lastChat)) || all.find(i => fold(i.name) === 'eliot gourdoux');
    if (launch && !state.cur) select(launch.id);
  }
  if (state.cur) {
    // A merge or a split gives the person a new id: follow the chat we had open.
    const first = state.cur.chats[0].id;
    const now = state.byId.get(state.cur.id) || [...state.byId.values()].find(i => i.chats.some(c => c.id === first));
    if (now) {
      const changed = now.id !== state.cur.id || now.chats.length !== state.cur.chats.length;
      state.cur = now;
      if (changed) {
        // A split takes its chat's messages out of the thread, and the reply target if it was that chat.
        const ids = new Set(now.chats.map(c => c.id));
        if (state.msgs.some(m => !ids.has(m.chatID))) {
          state.msgs = state.msgs.filter(m => ids.has(m.chatID));
          state.pool = state.pool.filter(m => ids.has(m.chatID));
          drawThread(false, true);
        }
        if (state.target && !ids.has(state.target.chat.id)) pickTarget();
        drawHeader();
      }
    }
  }
  // The open profile follows a merge or a split the same way, showing the apps it now has.
  const shown = !profile.box.hidden && profile.view?.chats && profile.view;
  if (shown) {
    const now = [...state.byId.values()].find(i => i.chats.some(c => c.id === shown.chats[0].id));
    if (now && (now.id !== shown.id || now.chats.length !== shown.chats.length)) showProfile(now);
  }
  requestAnimationFrame(() => movePill(300));
}

let loading = false;
async function refreshList() {
  if (loading) return;
  loading = true;
  try {
    drawList(await invoke('people'), true);
    state.fresh = true;
    $('#banner').hidden = true;
    if (!myIDs.size) loadMyIDs();
    seedReactions();
  } catch (e) {
    $('#banner').textContent = String(e).startsWith('Beeper Server') ? e : `Beeper Server isn't answering (${e}). Retrying…`;
    $('#banner').hidden = false;
  } finally {
    loading = false;
  }
}

addEventListener('click', e => {
  const a = e.target.closest('a[href^="http"]');
  if (a && !e.defaultPrevented) { e.preventDefault(); invoke('open_url', { url: a.href }); }
});
addEventListener('keydown', e => {
  if (e.metaKey && e.key.toLowerCase() === 'd') { e.preventDefault(); openPalette(); }
  // ⌘F over a person or a favorite adds or removes the favorite.
  const over = e.metaKey && e.key.toLowerCase() === 'f' && document.querySelector('#list .row:hover, .fav:hover');
  if (over) { e.preventDefault(); toggleFav(state.byId.get(over.dataset.id)); }
  // ⌘F anywhere else finds a word in the open conversation.
  else if (e.metaKey && e.key.toLowerCase() === 'f' && state.cur && palette.hidden) { e.preventDefault(); openFind(); }
  // ⌘K: seen, nothing to say. Clears the badge of the person or group under the pointer, or of the open one.
  if (e.metaKey && e.key.toLowerCase() === 'k') {
    e.preventDefault();
    const item = state.byId.get(document.querySelector('#list .row:hover, .fav:hover')?.dataset.id) || state.cur;
    if (item?.unread) markRead(item);
  }
  // Escape in the field (or nowhere) with the thread scrolled to its end is ⌘K on the open chat; one that closes something is not.
  if (e.key === 'Escape' && !e.defaultPrevented && !openMenu && (e.target === input || e.target === document.body) && atEnd && state.cur?.unread) markRead(state.cur);
  // ⌘R replies to the message under the pointer, or to the last one they sent.
  if (e.metaKey && e.key.toLowerCase() === 'r' && state.cur) {
    e.preventDefault();
    const id = document.querySelector('#thread .msg:hover')?.dataset.id;
    setReply(state.msgs.find(m => m.id === id) || state.msgs.findLast(m => !m.isSender));
  }
  // ⌘G edits my message under the pointer, or my last one.
  if (e.metaKey && e.key.toLowerCase() === 'g' && state.cur) {
    e.preventDefault();
    const id = document.querySelector('#thread .msg:hover:not(.pending)')?.dataset.id;
    const mine = m => m.isSender && plain(m.text)?.trim();
    const m = state.msgs.find(m => m.id === id && mine(m)) || state.msgs.findLast(mine);
    if (m) { setReply(m, true); input.focus(); }
  }
  // ⌘M gives an alias to the person or group under the pointer, or the open one.
  if (e.metaKey && e.key.toLowerCase() === 'm') {
    e.preventDefault();
    const id = document.querySelector('#list .row:hover, .fav:hover')?.dataset.id;
    if (id && id !== state.cur?.id) select(id).then(rename); else rename();
  }
  // ⌘ + arrows move the favorite under the pointer, or the open one when no text is being edited.
  if (e.metaKey && e.key.startsWith('Arrow')) {
    const hover = document.querySelector('.fav:hover, #favs .row:hover');
    const typing = /^(INPUT|TEXTAREA)$/.test(document.activeElement?.tagName) && document.activeElement.value;
    const item = hover ? state.byId.get(hover.dataset.id) : !typing && state.cur && isFav(state.cur) ? state.cur : null;
    if (item) { e.preventDefault(); moveFav(item, e.key, hover && tabOf(hover.closest('.group')?.dataset.name)); }
  }
});
/* ---------- Voice messages ---------- */

// Fetched whole into a blob: WebKit streams media from a custom scheme only with range requests, which beeper:// lacks.
// Each is loaded as it scrolls into view, so its length shows before it is played. Beeper does not say which ones I
// have heard: a voice message played to 90 % is kept here as heard, and until then it carries a blue dot.
const clock = t => (isFinite(t) ? `${Math.floor(t / 60)}:${String(Math.floor(t % 60)).padStart(2, '0')}` : '');
const heard = new Set(JSON.parse(localStorage.heard || '[]'));
function voiceLoad(v) {
  return (v._load ||= (async () => {
    v.classList.add('loading');
    const blob = await fetch(v.dataset.src).then(r => (r.ok ? r.blob() : null)).catch(() => null);
    v.classList.remove('loading');
    if (!blob) { v.classList.add('failed'); v.title = 'Could not load this voice message'; return null; }
    const au = (v._audio = new Audio(URL.createObjectURL(new Blob([blob], { type: v.dataset.type || blob.type }))));
    au.preload = 'metadata';
    const show = () => {
      v.querySelector('.track i').style.width = `${(au.currentTime / au.duration) * 100 || 0}%`;
      v.querySelector('.time').textContent = clock(au.currentTime && !au.ended ? au.currentTime : au.duration);
      if (au.currentTime >= au.duration * 0.9 && !heard.has(v.dataset.id)) {
        heard.add(v.dataset.id);
        localStorage.heard = JSON.stringify([...heard].slice(-3000));
        v.classList.add('heard');
      }
    };
    au.ontimeupdate = au.onloadedmetadata = au.ondurationchange = show;
    au.onplay = () => { v.classList.add('playing'); v.querySelector('.toggle').innerHTML = PAUSE; };
    au.onpause = au.onended = () => { v.classList.remove('playing'); v.querySelector('.toggle').innerHTML = PLAY; show(); };
    return au;
  })());
}
// Same blob route as voice messages, for the same reason; GIFs (WhatsApp sends them as videos) play on a loop.
const videoIO = new IntersectionObserver(es => es.forEach(({ isIntersecting, target: v }) => {
  if (!isIntersecting) return;
  videoIO.unobserve(v);
  fetch(v.dataset.src).then(r => (r.ok ? r.blob() : Promise.reject()))
    .then(b => {
      v.src = URL.createObjectURL(new Blob([b], { type: v.dataset.type || 'video/mp4' }));
      // WebKit draws no frame of a paused video until it seeks: the clip shows its first picture, not a black box.
      if (!v.loop) v.onloadedmetadata = () => (v.currentTime = 0.01);
    })
    .catch(() => v.parentElement.replaceWith(Object.assign(document.createElement('div'), { className: 'bubble note', textContent: 'Video could not load' })));
}), { rootMargin: '400px' });
// Each video and voice row holds its whole file as a blob URL: freed once the row leaves the thread. A voice message's
// Audio is in no document, so it would play on with no control left: it stops too.
new MutationObserver(ms => ms.forEach(m => m.removedNodes.forEach(n => {
  if (n.nodeType !== 1 || n.isConnected) return;
  for (const el of [n, ...n.querySelectorAll('video, .bubble.voice')]) {
    el._audio?.pause();
    const src = el.tagName === 'VIDEO' ? el.src : el._audio?.src;
    if (src?.startsWith('blob:')) URL.revokeObjectURL(src);
  }
}))).observe($('#thread'), { childList: true, subtree: true });
const voiceIO = new IntersectionObserver(es => es.forEach(e => e.isIntersecting && (voiceIO.unobserve(e.target), voiceLoad(e.target))), { rootMargin: '400px' });
$('#thread').addEventListener('click', async e => {
  const v = e.target.closest('.bubble.voice');
  if (!v) return;
  const au = await voiceLoad(v);
  if (!au) return;
  if (e.target.closest('.track')) {
    const r = v.querySelector('.track').getBoundingClientRect();
    au.currentTime = ((e.clientX - r.left) / r.width) * au.duration;
    return;
  }
  document.querySelectorAll('.bubble.voice.playing').forEach(o => o !== v && o._audio.pause());
  if (au.paused) au.play().catch(() => v.classList.add('failed')); else au.pause();
});

/* ---------- Find in the conversation (⌘F) ---------- */

// Matches are painted with the CSS Custom Highlight API, so the bubbles' DOM is left alone. Lowercase and accents off,
// one character for one, so a match's offsets are the text node's.
const find = { box: $('#find'), input: $('#find input'), hits: [], at: -1 };
const norm = s => [...s].map(c => (c.length > 1 ? c : c.normalize('NFD')[0].toLowerCase()[0])).join('');
function findRun() {
  const q = norm(find.input.value.trim());
  find.hits = [];
  if (q) {
    const walk = document.createTreeWalker($('#thread'), NodeFilter.SHOW_TEXT, { acceptNode: n => (n.parentElement.closest('.bubble') ? 1 : 2) });
    for (let n; (n = walk.nextNode()); ) {
      const t = norm(n.data);
      for (let i = t.indexOf(q); i >= 0; i = t.indexOf(q, i + q.length)) {
        const r = new Range();
        r.setStart(n, i);
        r.setEnd(n, i + q.length);
        find.hits.push(r);
      }
    }
  }
  find.at = find.hits.length - 1;
  findShow();
}
function findShow() {
  CSS.highlights.set('find', new Highlight(...find.hits));
  CSS.highlights.set('find-cur', new Highlight(...(find.hits[find.at] ? [find.hits[find.at]] : [])));
  const n = find.hits.length;
  find.box.querySelector('.count').textContent = !find.input.value.trim() ? '' : n ? `${n - find.at} of ${n}` : 'No match';
  if (find.hits[find.at]) atEnd = false;
  find.hits[find.at]?.startContainer.parentElement.closest('.msg').scrollIntoView({ block: 'center', behavior: RM.matches ? 'auto' : 'smooth' });
}
// Enter goes back in time; past the oldest loaded match, older messages are loaded to look further.
async function findStep(dir) {
  const n = find.hits.length;
  if (!n) return;
  if (dir < 0 && find.at === 0) {
    let more;
    do { more = await loadOlder(); findRun(); } while (more && find.hits.length === n);
    find.at = find.hits.length > n ? find.hits.length - n - 1 : n - 1;
    return findShow();
  }
  find.at = (find.at + dir + n) % n;
  findShow();
}
function openFind() {
  collapse(find.box, false, 200);
  find.input.focus();
  find.input.select();
  findRun();
}
function closeFind() {
  collapse(find.box, true, 200);
  find.input.value = '';
  findRun();
  input.focus();
}
find.input.addEventListener('input', findRun);
find.input.addEventListener('keydown', e => {
  if (e.key === 'Enter') { e.preventDefault(); findStep(e.shiftKey ? 1 : -1); }
  if (e.key === 'Escape') { e.preventDefault(); closeFind(); }
});

/* ---------- Conversation ---------- */

const RECENT_CHAT_LIMIT = 20, RECENT_MESSAGE_LIMIT = 10;
const recentChats = new Map();
let displayedChatKey = null;
const chatCacheKey = item => JSON.stringify(item.chats.map(c => c.id).sort());
function rememberChat() {
  if (!state.cur || displayedChatKey !== chatCacheKey(state.cur)) return;
  const key = chatCacheKey(state.cur);
  recentChats.delete(key);
  recentChats.set(key, state.msgs.slice(-RECENT_MESSAGE_LIMIT));
  if (recentChats.size > RECENT_CHAT_LIMIT) recentChats.delete(recentChats.keys().next().value);
}
async function select(id) {
  const item = state.byId.get(id);
  if (!item || item === state.cur) return;
  rememberChat();
  const cached = recentChats.get(chatCacheKey(item));
  state.cur = item;
  localStorage.lastChat = item.chats[0].id;
  state.target = null;
  setReply(null);
  input.value = draftOf(item) || '';
  autosize();
  if (!find.box.hidden) closeFind();
  openProfile(item);
  // The list keeps the open one even when hidden or old: redraw it so the one left goes back to its rule.
  showLists();
  document.querySelectorAll('.fav').forEach(f => f.classList.toggle('on', f.dataset.id === id));
  drawHeader();
  $('#empty').style.opacity = 0;
  $('footer').hidden = false;
  const seq = ++state.seq;
  const thread = $('#thread');
  // exit-fade template: the old conversation fades where it stands while the new one loads.
  const fade = !cached && thread.childElementCount ? anim(thread, { opacity: [1, 0] }, 100, 'ease-out') : null;
  if (fade) fade.effect.updateTiming({ fill: 'forwards' });
  const [msgs] = cached ? [keepMine(cached)] : await Promise.all([loadMessages(item), fade?.finished]);
  if (seq !== state.seq) return;
  state.msgs = msgs;
  displayedChatKey = chatCacheKey(item);
  state.older = {};
  state.pool = [];
  drawThread(!cached);
  fillUp();
  fade?.cancel();
  pickTarget();
  $('#input').focus();
  if (cached) pollThread();
}

// Bridges post "X was invited", "X joined the chat" as messages with no type: the app they come from shows none.
// My IDs on every account, and on any message of mine Beeper loaded (hidden reactions too): a chat where I wrote nothing
// that shows still knows my reaction (LinkedIn signs it with my Beeper ID, not my LinkedIn one).
const myIDs = new Set();
const learnMine = items => { for (const m of items) if (m.isSender) myIDs.add(m.senderID); };
const loadMyIDs = () => api('GET', '/v1/accounts').then(a => { for (const x of a) if (x.user?.id) myIDs.add(x.user.id); }).catch(() => {});
const shownMsg = m => !m.isHidden && !!m.type;
// A read Beeper's server is slow to answer can wait up to its 30 s deadline: the others are drawn after 2.5 s and the held one comes in with a later poll, instead of a blank thread until it answers.
async function loadMessages(item) {
  const pages = await Promise.all(item.chats.map(c => Promise.race([
    api('GET', `/v1/chats/${enc(c.id)}/messages`).then(r => { learnMine(r.items || []); return (r.items || []).map(m => ({ ...m, net: netOf(c) })); }).catch(() => []),
    new Promise(r => setTimeout(r, 2500, []))])));
  return keepMine(pages.flat().filter(shownMsg).sort((a, b) => a.timestamp.localeCompare(b.timestamp) || a.sortKey.localeCompare(b.sortKey)).slice(-RECENT_MESSAGE_LIMIT));
}
// Beeper lists a reaction sent from here only seconds later: until it does (30 s at most), the poll's copy keeps mine.
const myReacts = [];
function keepMine(msgs) {
  for (const p of [...myReacts]) {
    const m = msgs.find(x => x.id === p.id);
    if (!m) continue;
    const self = new Set([...myIDs, ...msgs.filter(x => x.isSender && x.chatID === m.chatID).map(x => x.senderID)]);
    const mine = r => r.reactionKey === p.key && (self.has(r.participantID) || r.participantID === 'me');
    if ((m.reactions || []).some(mine) === p.on || Date.now() - p.at > 30000) myReacts.splice(myReacts.indexOf(p), 1);
    else m.reactions = p.on ? [...(m.reactions || []), p.r] : m.reactions.filter(r => !mine(r));
  }
  return msgs;
}

function drawHeader() {
  const item = state.cur;
  // A group on one app: that app's logo before its name (and its own picture, if it has one), its members' faces already on the right.
  const one = item.kind === 'group' && netsOf(item).length === 1;
  const own = one && !item.faces?.length && item.imgs?.length ? avatar({ ...item, _plain: true }) : '';
  // A person: their apps' logos in a row, the picture centered under them, then the name in a pill that opens the menu.
  const person = item.kind === 'person';
  const ring = person ? `<div class="apps">${netsOf(item).map(k => `<span class="net ring" data-net="${k}" title="Reply on ${NETS[k].label}" style="background:${NETS[k].color}">${NETS[k].logo}</span>`).join('')}</div>` : '';
  $('header').classList.toggle('person', person);
  $('.who').innerHTML = `${ring}${one ? netMark(netOf(item.chats[0])) + own : avatar(item)}<b>${esc(item.name || 'Unnamed')}</b>`;
  $('.who > .av')?.setAttribute('title', 'Change picture');
}

// The app replies go to is lit among the open chat's app lines; a click on another picks it.
function highlightTarget() {
  const k = state.target && netOf(state.target.chat);
  for (const b of document.querySelectorAll('header [data-net]')) b.classList.toggle('on', b.dataset.net === k);
}

// Beeper hands Instagram shares over as HTML (<p><a href=…>…</a></p>): keep the text only.
// Discord images come with the sender's name as their caption (<strong>name: </strong>): no text at all.
const plain = s => (s && /^\s*<strong>[^<]*:\s*<\/strong>\s*$/.test(s) ? '' : s && /<\/?[a-z][^>]*>|&(#\d+|#x[\da-f]+|[a-z]+);/i.test(s) ? new DOMParser().parseFromString(s, 'text/html').body.textContent : s);
// Discord and Matrix formatting reaches Beeper as HTML: these tags are kept, the others give way to their text.
const RICH = new Set(['P', 'BR', 'UL', 'OL', 'LI', 'STRONG', 'B', 'EM', 'I', 'U', 'S', 'DEL', 'CODE', 'PRE', 'BLOCKQUOTE', 'A', 'H1', 'H2', 'H3', 'TABLE', 'THEAD', 'TBODY', 'TR', 'TH', 'TD']);
// A table drawn in box characters (┌─┬─┐ │ ├─┼─┤), as Teams passes on a pasted terminal table, becomes a real one:
// the lines between two rules are one row, each cell's lines joined. Text around it stays text; null when there is none.
const BOX_TOP = /^\s*┌/, BOX_BOTTOM = /^\s*└/, BOX_RULE = /^\s*[├╞╟┝]/, BOX_ROW = /^\s*[│┃]/;
function boxTables(text) {
  const lines = text.split('\n');
  if (!lines.some(l => BOX_TOP.test(l))) return null;
  const out = [], loose = [];
  const flush = () => { const t = loose.splice(0).map(l => l.trim()).filter(Boolean); if (t.length) out.push(`<p>${t.map(linkify).join('<br>')}</p>`); };
  for (let i = 0; i < lines.length; i++) {
    if (!BOX_TOP.test(lines[i])) { loose.push(lines[i]); continue; }
    flush();
    const rows = [[]];
    for (i++; i < lines.length && !BOX_BOTTOM.test(lines[i]); i++) {
      if (BOX_RULE.test(lines[i])) rows.push([]);
      else if (BOX_ROW.test(lines[i])) rows.at(-1).push(lines[i].trim().slice(1).replace(/[│┃]\s*$/, '').split(/[│┃]/));
    }
    const cells = rows.filter(r => r.length).map(r => r[0].map((_, c) => r.map(l => (l[c] || '').trim()).filter(Boolean).join(' ').replace(/\s+/g, ' ')));
    const tr = (r, tag) => `<tr>${r.map(c => `<${tag}>${linkify(c)}</${tag}>`).join('')}</tr>`;
    const head = cells.length > 1 ? `<thead>${tr(cells.shift(), 'th')}</thead>` : '';
    out.push(`<table>${head}<tbody>${cells.map(r => tr(r, 'td')).join('')}</tbody></table>`);
  }
  flush();
  return out.join('');
}
function rich(s) {
  const body = new DOMParser().parseFromString(s, 'text/html').body;
  const clean = n => {
    for (const c of [...n.childNodes]) {
      if (c.nodeType === 3) continue;
      if (c.nodeType !== 1 || /^(SCRIPT|STYLE)$/.test(c.tagName)) { c.remove(); continue; }
      clean(c);
      if (!RICH.has(c.tagName)) { c.replaceWith(...c.childNodes); continue; }
      const href = c.tagName === 'A' && /^https?:/i.test(c.getAttribute('href')) && c.getAttribute('href');
      for (const a of [...c.attributes]) c.removeAttribute(a.name);
      if (href) Object.assign(c, { href, target: '_blank', rel: 'noreferrer' });
    }
  };
  clean(body);
  for (const block of body.querySelectorAll('p, pre')) {
    const copy = block.cloneNode(true);
    for (const br of copy.querySelectorAll('br')) br.replaceWith('\n');
    const table = boxTables(copy.textContent);
    if (table) block.outerHTML = table;
  }
  return body.innerHTML.trim();
}
const SHARE = /https:\/\/www\.instagram\.com\/(?:reels?|p|stories)\/[\w-]+\/?\S*/;
const PLAY = '<svg class="play" viewBox="0 0 24 24"><path d="M8 5.5v13l10.5-6.5z"/></svg>';
const PAUSE = '<svg class="play" viewBox="0 0 24 24"><path d="M7 5h3.5v14H7zM13.5 5H17v14h-3.5z"/></svg>';
// Instagram view-once media reach Beeper as this sentence only: shown as Instagram's own grey "Photo" pill instead.
const once = s => { const k = s?.match(/^This (\w+) can only be (?:re)?played once/)?.[1]; return k && (/video/i.test(k) ? 'Video' : 'Photo'); };
const ONCE = '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" stroke-dasharray="3.2 2.4"/><path d="M10.5 9.5 12 8v8"/></svg>';

const deletedShown = new Set();
const DELETED_REVEAL_MS = 240;
function bubbleHTML(m, revealed = false) {
  if (m.isDeleted && !revealed) return m.text?.trim() || m.attachments?.length
    ? '<button class="bubble note reveal-deleted" type="button">Message deleted · Click to show</button>'
    : '<div class="bubble note">Message deleted</div>';
  const parts = [];
  const text = plain(m.text)?.trim();
  if (once(text)) return `<div class="bubble once">${ONCE}${once(text)}</div>`;
  const share =m.net === 'instagram' && text?.match(SHARE)?.[0];
  const thumb = share && (m.attachments || []).find(a => a.type === 'img' && a.srcURL);
  // A shared reel or post: its cover as a card that opens it, like Instagram's own, instead of the raw link;
  // the author and caption Beeper adds after the link stay out, as in Instagram.
  if (thumb) {
    const url = share.replace(/[?#].*$/, '');
    return `<a class="bubble reel" href="${esc(url)}" target="_blank" rel="noreferrer" title="${esc(url)}"><img src="${esc(asset(thumb.srcURL))}" loading="lazy">${/\/p\//.test(url) ? '' : PLAY}</a>`;
  }
  for (const a of m.attachments || []) {
    if (a.srcURL && (a.isVoiceNote || a.type === 'audio')) {
      const id = `${m.id}/${a.id || a.srcURL}`;
      parts.push(`<div class="bubble voice${m.isSender || heard.has(id) ? ' heard' : ''}" data-id="${esc(id)}" data-src="${esc(asset(a.srcURL))}" data-type="${esc(a.mimeType || '')}"><button class="toggle" title="Play">${PLAY}</button><div class="track"><i></i></div><span class="time"></span><b class="dot" title="Not played yet"></b></div>`);
      if (a.transcription) parts.push(`<div class="bubble note">${esc(a.transcription)}</div>`);
    } else if (a.isSticker && a.srcURL) parts.push(`<div class="bubble media sticker"><img src="${esc(asset(a.srcURL))}" loading="lazy" alt="Sticker"></div>`);
    else if (a.type === 'video' && a.srcURL) parts.push(`<div class="bubble media video${a.isGif ? '' : ' clip'}"><video data-src="${esc(asset(a.srcURL))}" data-type="${esc(a.mimeType || '')}"${fit(a.size)} playsinline muted preload="metadata"${a.isGif ? ' autoplay loop' : ''}></video></div>`);
    else if (a.type === 'img' && a.srcURL && !a.isSticker) parts.push(`<div class="bubble media"><img src="${esc(asset(a.srcURL))}"${fit(a.size)} loading="lazy" decoding="async"></div>`);
    else parts.push(`<div class="bubble note">${a.isVoiceNote ? 'Voice message' + (a.transcription ? `: ${esc(a.transcription)}` : '') : a.type === 'video' ? 'Video' : a.isSticker ? 'Sticker' : esc(a.fileName || 'Attachment')}</div>`);
  }
  const boxed = text && !/<\/?[a-z][^>]*>/i.test(m.text) && boxTables(text);
  if (text) parts.push(boxed ? `<div class="bubble rich">${boxed}</div>` : /<\/?[a-z][^>]*>/i.test(m.text) ? `<div class="bubble rich">${rich(m.text)}</div>` : `<div class="bubble">${linkify(text)}</div>`);
  if (!parts.length) parts.push(`<div class="bubble note">${esc((m.type || 'event').toLowerCase())}</div>`);
  return parts.join('');
}

// A reply shows the message it answers above its bubble, behind a white line; in a group, with who wrote it.
function quoteHTML(m) {
  if (!m.linkedMessageID || m.type === 'REACTION') return '';
  const q = state.msgs.find(x => x.id === m.linkedMessageID) || state.pool.find(x => x.id === m.linkedMessageID);
  const who = q && state.cur.kind === 'group' ? `<b>${esc(q.isSender ? 'You' : q.senderName)}</b>` : '';
  return `<div class="quote" data-to="${esc(m.linkedMessageID)}">${who}<span>${q?.isDeleted && !deletedShown.has(`${q.chatID}/${q.id}`) ? 'Message deleted' : q ? esc(once(plain(q.text)?.trim()) || plain(q.text)?.trim() || 'Attachment') : 'An earlier message'}</span></div>`;
}

function msgNodes(m, prev) {
  const nodes = [];
  const day = new Date(m.timestamp).toDateString();
  if (!prev || new Date(prev.timestamp).toDateString() !== day) {
    const d = document.createElement('div');
    d.className = 'day';
    const ago = Math.round((new Date(new Date().toDateString()) - new Date(day)) / 864e5);
    d.textContent = `${ago === 0 ? 'Today' : ago === 1 ? 'Yesterday' : when(m.timestamp, true)} ${new Date(m.timestamp).toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' })}`;
    nodes.push(d);
  }
  const row = document.createElement('div');
  row.className = `msg${m.isSender ? ' me' : ''}${m.isDeleted ? ' deleted' : ''}`;
  row.dataset.id = m.id;
  row.dataset.net = m.net;
  const showFrom = state.cur.kind === 'group' && !m.isSender && (!prev || prev.senderID !== m.senderID || prev.isSender);
  const revealed = deletedShown.has(`${m.chatID}/${m.id}`), concealed = m.isDeleted && !revealed;
  row.innerHTML = `<div class="col">${showFrom ? `<div class="from">${senderAvatar(m)}<span>${esc(m.senderName)}</span></div>` : ''}${concealed ? '' : quoteHTML(m)}${bubbleHTML(m, revealed)}${m.isDeleted && !concealed ? '<div class="gone">Deleted</div>' : ''}</div>`;
  if (showFrom && !personOf(m.senderID) && !chatMembers[m.chatID]?.done)
    membersOf(m.chatID).then(full => { const av = full && row.querySelector('.from .av'); if (av) av.outerHTML = senderAvatar(m); });
  row.querySelector('.reveal-deleted')?.addEventListener('click', () => {
    const height = row.offsetHeight, box = $('#msgs');
    const atEnd = box.scrollHeight - box.scrollTop - box.clientHeight < 2;
    deletedShown.add(`${m.chatID}/${m.id}`);
    const next = msgNodes(m, prev).at(-1);
    row.replaceWith(next);
    next.style.overflow = 'hidden';
    const a = (next._anim = anim(next, { height: [`${height}px`, `${next.offsetHeight}px`], opacity: [.4, 1] }, DELETED_REVEAL_MS));
    a.finished.then(() => { next._anim = null; next.style.overflow = ''; });
    if (atEnd) followEnd(next);
  });
  row.querySelectorAll('.bubble.voice').forEach(v => voiceIO.observe(v));
  row.querySelectorAll('.bubble.video video').forEach(v => videoIO.observe(v));
  if (!String(m.id).startsWith('pending') && m.type !== 'REACTION') {
    const parts = partsOf(m);
    if (parts.at(-1) === m) {
      for (const p of parts.slice(0, -1)) document.querySelector(`#thread .msg[data-id="${CSS.escape(p.id)}"] .reacts`)?.remove();
      row.querySelector('.col').insertAdjacentHTML('beforeend', reactsHTML(parts.find(x => x.reactions?.length) || m));
    }
    row.insertAdjacentHTML('beforeend', `<div class="quick">${topEmoji().map(e => `<button data-e="${esc(e)}">${esc(e)}</button>`).join('')}<button class="all" title="All emoji">${PLUS}</button></div>`);
  }
  row.insertAdjacentHTML('beforeend', `<span class="at">${new Date(m.timestamp).toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' })}</span>`);
  nodes.push(row);
  return nodes;
}

// A sideways swipe pulls my bubbles left and each message's time in, as on the phone; they spring back once the swipe stops.
let pull = 0, pullEnd = 0;
$('#msgs').addEventListener('wheel', e => {
  if (Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return;
  e.preventDefault();
  const t = $('#thread');
  pull = Math.max(0, Math.min(60, pull + e.deltaX));
  t.classList.add('swiping');
  t.style.setProperty('--pull', pull);
  clearTimeout(pullEnd);
  pullEnd = setTimeout(() => { pull = 0; t.classList.remove('swiping'); t.style.removeProperty('--pull'); }, 200);
}, { passive: false });

// One scrollTo when a row starts opening at the end aims at the end before the row has grown: follow it every frame,
// easing in from wherever the thread was, until it is open and the end reached.
function followEnd(el) {
  const box = $('#msgs'), stop = performance.now() + 1500;
  const step = () => {
    const gap = box.scrollHeight - box.clientHeight - box.scrollTop;
    if (gap > 0) box.scrollTop += RM.matches || gap < 4 ? gap : Math.ceil(gap * 0.3);
    if ((el._anim || gap > 1) && performance.now() < stop) requestAnimationFrame(step);
  };
  step();
}

// The text leaves the field as a bubble: from the field's box to the bubble's place, which it tracks every frame while
// the row opens, the thread scrolls and the field shrinks. Its text keeps the bubble's width, so it never rewraps.
function fly(bubble, from) {
  if (!bubble || !from || RM.matches) return;
  const w = bubble.getBoundingClientRect().width, ghost = bubble.cloneNode(true);
  ghost.className = 'bubble flying';
  ghost.innerHTML = `<div style="width:${w - 24}px">${bubble.innerHTML}</div>`;
  document.body.append(ghost);
  bubble.style.visibility = 'hidden';
  const t0 = performance.now(), ms = 380;
  const step = now => {
    const p = Math.min(1, (now - t0) / ms), e = 1 - (1 - p) ** 4, to = bubble.getBoundingClientRect();
    const mix = (a, b) => a + (b - a) * e;
    Object.assign(ghost.style, {
      left: `${mix(from.left, to.left)}px`, top: `${mix(from.top, to.top)}px`, width: `${mix(from.width, to.width)}px`, height: `${mix(from.height, to.height)}px`,
      background: `rgb(${mix(38, 55)} ${mix(38, 151)} ${mix(38, 240)})`, opacity: mix(1, 0.55),
    });
    if (p < 1) return requestAnimationFrame(step);
    bubble.style.visibility = '';
    ghost.remove();
  };
  step(t0);
}

// At the end, the thread stays at its end as it grows or its box shrinks: pictures loading after it is drawn, the window
// laid out after launch, the field growing.
// Only his own scrolling (wheel and trackpad, the scroll bar, keys) or a jump to a quote or a match leaves the end: any
// other move off it (WebKit's, or the keeper's read a frame late while the field grows) is put back at the end.
const USER_SCROLL_MS = 300;
let atEnd = true, userScrollUntil = 0, pointerHeld = false;
const scrolledByUser = () => { userScrollUntil = performance.now() + USER_SCROLL_MS; };
$('#msgs').addEventListener('wheel', scrolledByUser, { passive: true });
$('#msgs').addEventListener('pointerdown', () => { pointerHeld = true; });
addEventListener('pointerup', () => { pointerHeld = false; scrolledByUser(); });
addEventListener('pointercancel', () => { pointerHeld = false; });
addEventListener('keydown', e => { if (!e.target.closest('input, textarea')) scrolledByUser(); });
$('#msgs').addEventListener('scroll', () => {
  const b = $('#msgs');
  if (b.scrollHeight - b.clientHeight - b.scrollTop < 2) atEnd = true;
  else if (pointerHeld || performance.now() < userScrollUntil) atEnd = false;
  else if (atEnd) b.scrollTop = b.scrollHeight;
}, { passive: true });
const endKeeper = new ResizeObserver(() => { if (atEnd) $('#msgs').scrollTop = $('#msgs').scrollHeight; });
endKeeper.observe($('#msgs'));
endKeeper.observe($('#thread'));

function drawThread(enter, keep) {
  const box = $('#msgs');
  const fromEnd = box.scrollHeight - box.scrollTop;
  const thread = $('#thread');
  thread.classList.remove('in');
  thread.replaceChildren(...state.msgs.flatMap((m, i) => msgNodes(m, state.msgs[i - 1])));
  if (enter) {
    // staggered-entrance template, on the last screenful only, newest last.
    const rows = [...thread.children].slice(-16);
    rows.forEach((r, i) => r.style.setProperty('--i', i));
    void thread.offsetWidth;
    thread.classList.add('in');
  }
  drawSeen();
  box.scrollTop = keep ? box.scrollHeight - fromEnd : box.scrollHeight;
  if (!keep) atEnd = true;
}

/* ---------- Read markers and reactions ---------- */

const selfIn = chatID => new Set([...myIDs, ...state.msgs.filter(m => m.isSender && m.chatID === chatID).map(m => m.senderID)]);
// Under my last message, when nobody wrote after it: Seen (at what time; in a group, by how many) once the other side's
// read marker (Beeper's `seen`, on that message or a later one) reaches it, else Sent.
// A blue "New" line above the first unread message, until I answer (a message of mine after it) or press ⌘K.
function drawNewLine() {
  const item = state.cur, thread = $('#thread');
  const first = (item?.chats || []).flatMap(c => c.unread ? state.msgs.filter(m => m.chatID === c.id && !m.isSender && m.type !== 'REACTION').slice(-c.unread) : [])
    .sort((a, b) => a.timestamp.localeCompare(b.timestamp))[0];
  const answered = first && state.msgs.some(m => m.isSender && m.timestamp > first.timestamp);
  const row = first && !answered && thread.querySelector(`.msg[data-id="${CSS.escape(first.id)}"]`);
  // A line still fading out stays in the DOM for 220 ms: every line but the one kept goes, or redraws in that window stack them.
  const lines = [...thread.querySelectorAll('.newline:not(.leaving)')];
  const kept = row && lines.find(l => l.nextElementSibling === row);
  for (const l of lines) if (l !== kept) { l.classList.add('leaving'); collapse(l, true, 220).then(() => l.remove()); }
  if (row && !kept) row.insertAdjacentHTML('beforebegin', '<div class="newline"><span>New</span></div>');
}
function drawSeen() {
  drawNewLine();
  // While a message is on its way, its row holds the receipt's place; moving it now would shift the thread.
  if (document.querySelector('#thread .msg.pending')) return;
  document.querySelectorAll('#thread .receipt').forEach(r => r.remove());
  const last = state.msgs.at(-1);
  if (!last?.isSender) return;
  const self = selfIn(last.chatID), by = new Map();
  for (const m of state.msgs.filter(m => m.chatID === last.chatID && m.timestamp >= last.timestamp)) {
    const v = m.seen;
    if (v === true || typeof v === 'string') by.set('', typeof v === 'string' ? v : m.timestamp);
    else if (v && typeof v === 'object') for (const [k, t] of Object.entries(v)) if (t && !self.has(k)) by.set(k, typeof t === 'string' ? t : m.timestamp);
  }
  const at = [...by.values()].sort().at(-1);
  const day = at && new Date(at).toDateString() === new Date().toDateString();
  const text = !by.size ? 'Sent' : state.cur.kind === 'group' ? `Seen by ${esc(seenNames(last.chatID, [...by.keys()]))}` : `Seen ${day ? new Date(at).toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' }) : when(at)}`;
  document.querySelector(`#thread .msg[data-id="${CSS.escape(last.id)}"] .col`)?.insertAdjacentHTML('beforeend', `<div class="receipt">${text}</div>`);
}
const SEEN_NAMES_SHOWN = 3;
// A reader never seen writing in this chat is named from its member list, fetched once, then the receipt is redrawn.
function seenNames(chatID, ids) {
  const people = chatMembers[chatID]?.done?.participants?.items || [];
  const name = id => personOf(id)?.name || state.msgs.find(m => m.chatID === chatID && m.senderID === id && m.senderName)?.senderName
    || (p => p?.fullName || p?.username)(people.find(p => p.id === id));
  const names = ids.filter(Boolean).map(name);
  if (names.some(n => !n) && !chatMembers[chatID]?.asked) {
    const ask = chatMembers[chatID] ||= api('GET', `/v1/chats/${enc(chatID)}`).catch(() => void delete chatMembers[chatID]);
    ask.asked = true;
    ask.then(full => { if (!full) return; ask.done = full; if (state.msgs.at(-1)?.chatID === chatID) drawSeen(); });
  }
  const known = names.filter(Boolean), rest = ids.length - Math.min(known.length, SEEN_NAMES_SHOWN);
  if (!known.length) return String(ids.length);
  return known.slice(0, SEEN_NAMES_SHOWN).join(', ') + (rest ? ` +${rest}` : '');
}
// Instagram splits a picture sent with a caption into two messages of one timestamp and keeps the reactions on the
// picture, though its app shows them under the caption: an item's reactions sit under its last part.
const partsOf = m => [...state.msgs.filter(x => x.id !== m.id && x.chatID === m.chatID && x.senderID === m.senderID && x.timestamp === m.timestamp), m].sort((a, b) => a.sortKey.localeCompare(b.sortKey));
function reactsHTML(m) {
  if (!m.reactions?.length) return '';
  const self = selfIn(m.chatID), keys = new Map();
  for (const r of m.reactions) {
    const k = keys.get(r.reactionKey) || { n: 0, me: false, img: r.imgURL };
    k.n++;
    k.me ||= self.has(r.participantID) || r.participantID === 'me';
    keys.set(r.reactionKey, k);
  }
  return `<div class="reacts" data-of="${esc(m.id)}">${[...keys].map(([key, k]) => `<button class="r${k.me ? ' me' : ''}" data-e="${esc(key)}" title="${k.me ? 'Remove your reaction' : 'React the same'}">${k.img && !/\p{Extended_Pictographic}/u.test(key) ? `<img src="${esc(asset(k.img))}" alt="">` : esc(key)}${k.n > 1 ? `<i>${k.n}</i>` : ''}</button>`).join('')}</div>`;
}
function redrawMsg(m) {
  for (const p of partsOf(m)) {
    const old = document.querySelector(`#thread .msg[data-id="${CSS.escape(p.id)}"]`);
    if (!old) continue;
    const i = state.msgs.findIndex(x => x.id === p.id);
    old.replaceWith(msgNodes(p, state.msgs[i - 1]).at(-1));
  }
}
// The five reactions I use most: counted once over my recent chats, then each one I send from here.
const reactCount = JSON.parse(localStorage.reactCount || '{}');
const topEmoji = () => [...new Set([...Object.entries(reactCount).sort((a, b) => b[1] - a[1]).map(([k]) => k), '❤️', '😂', '👍', '😮', '😢'])].slice(0, 5);
async function seedReactions() {
  if (localStorage.reactCount) return;
  const chats = state.all.flatMap(i => i.chats).sort((a, b) => (b.last || '').localeCompare(a.last || '')).slice(0, 40);
  for (const c of chats) {
    const r = await api('GET', `/v1/chats/${enc(c.id)}/messages`).catch(() => null);
    const self = new Set((r?.items || []).filter(m => m.isSender).map(m => m.senderID));
    for (const m of r?.items || []) for (const x of m.reactions || []) if (self.has(x.participantID)) reactCount[x.reactionKey] = (reactCount[x.reactionKey] || 0) + 1;
  }
  localStorage.reactCount = JSON.stringify(reactCount);
}
// A reaction answers the conversation like a reply does; my own reaction clicked again is taken back.
function react(m, key) {
  const self = selfIn(m.chatID);
  const path = `/v1/chats/${enc(m.chatID)}/messages/${enc(m.id)}/reactions`;
  const had = (m.reactions || []).find(r => r.reactionKey === key && (self.has(r.participantID) || r.participantID === 'me'));
  const p = { id: m.id, key, on: !had, at: Date.now(), r: { participantID: [...self][0] || 'me', reactionKey: key } };
  for (const o of myReacts.filter(o => o.id === m.id && o.key === key)) myReacts.splice(myReacts.indexOf(o), 1);
  myReacts.push(p);
  const drop = () => myReacts.includes(p) && myReacts.splice(myReacts.indexOf(p), 1);
  if (had) {
    m.reactions = m.reactions.filter(r => r !== had);
    api('DELETE', `${path}/${enc(key)}`).catch(e => { drop(); toast(`Not removed: ${e}`); });
  } else {
    m.reactions = [...(m.reactions || []), p.r];
    reactCount[key] = (reactCount[key] || 0) + 1;
    localStorage.reactCount = JSON.stringify(reactCount);
    api('POST', path, { reactionKey: key }).catch(e => { drop(); toast(`Reaction not sent: ${e}`); });
    markRead(state.cur);
  }
  redrawMsg(m);
}
// The hover bar shows once the pointer reaches the last 5% of the bubble on the bar's side or just past it
// (the empty rest of the row is not the message), stays while it is between there and the bar's far end,
// and sits level with the middle of the bubbles (name and reactions left out).
let hotRow = null;
const unhot = () => { hotRow?.classList.remove('hot'); hotRow = null; };
$('#thread').addEventListener('pointermove', e => {
  const row = e.target.closest('.msg');
  const q = row?.querySelector('.quick');
  if (!q) return unhot();
  const bs = [...row.querySelectorAll('.bubble')].map(b => b.getBoundingClientRect());
  const left = Math.min(...bs.map(b => b.left)), right = Math.max(...bs.map(b => b.right)), edge = (right - left) * .05;
  const me = row.classList.contains('me'), reach = row === hotRow ? q.offsetWidth + 18 : 36;
  if (me ? e.clientX > left + edge || e.clientX < left - reach : e.clientX < right - edge || e.clientX > right + reach) return unhot();
  if (row === hotRow) return;
  unhot();
  const top = bs[0].top, bottom = bs.at(-1).bottom;
  const rowTop = row.getBoundingClientRect().top + parseFloat(getComputedStyle(row).paddingTop);
  q.style.marginTop = `${Math.max(0, (top + bottom) / 2 - rowTop - q.offsetHeight / 2)}px`;
  // Next to the bubbles, not the column: a wider quote or name would push it away.
  const col = row.querySelector('.col').getBoundingClientRect();
  q.style[me ? 'marginRight' : 'marginLeft'] = `${me ? col.left - left : right - col.right}px`;
  row.classList.add('hot');
  hotRow = row;
});
$('#thread').addEventListener('pointerleave', unhot);
$('#msgs').addEventListener('scroll', unhot, { passive: true });
// A reply's quote leads to the message it answers, loading older pages until it is there, and flashes it.
$('#thread').addEventListener('click', async e => {
  const id = e.target.closest('.quote')?.dataset.to;
  if (!id) return;
  const seq = state.seq, row = () => $(`#thread .msg[data-id="${CSS.escape(id)}"]`);
  for (let n = 0; !row() && n < 30 && (await loadOlder()); n++);
  if (seq !== state.seq || !row()) return;
  atEnd = false;
  row().scrollIntoView({ block: 'center', behavior: RM.matches ? 'auto' : 'smooth' });
  anim(row().querySelector('.bubble') || row(), { filter: ['brightness(1.8)', 'none'] }, 900);
});
$('#thread').addEventListener('click', e => {
  if (e.target.closest('.quick .all')) return openPicker(e.target.closest('.msg'));
  const b = e.target.closest('.quick button, .reacts button');
  const m = b && state.msgs.find(x => x.id === (b.closest('.reacts')?.dataset.of || b.closest('.msg').dataset.id));
  if (m) react(m, b.dataset.e);
});
// A reaction's tooltip names who sent it: the senders of the loaded messages first, then the chat's members, asked
// once per chat for those who wrote nothing loaded.
const chatMembers = {};
// A group message's sender's picture: their own conversation's, else the chat's member list, asked once per chat.
function senderAvatar(m) {
  const known = personOf(m.senderID);
  if (known) return avatar(known);
  const p = chatMembers[m.chatID]?.done?.participants?.items?.find(p => p.id === m.senderID);
  return avatar({ name: p?.fullName || m.senderName, imgs: p?.imgURL ? [p.imgURL] : [] });
}
function membersOf(chatID) {
  const ask = chatMembers[chatID] ||= api('GET', `/v1/chats/${enc(chatID)}`).catch(() => void delete chatMembers[chatID]);
  return ask.then(full => { if (full) ask.done = full; return full; });
}
$('#thread').addEventListener('mouseover', async e => {
  const b = e.target.closest('.reacts button');
  const m = b && state.msgs.find(x => x.id === b.closest('.reacts').dataset.of);
  if (!m || b.dataset.named === m.id) return;
  b.dataset.named = m.id;
  const self = selfIn(m.chatID), mine = b.classList.contains('me');
  const ids = (m.reactions || []).filter(r => r.reactionKey === b.dataset.e && !self.has(r.participantID) && r.participantID !== 'me').map(r => r.participantID);
  const sender = id => state.msgs.find(x => x.chatID === m.chatID && x.senderID === id && x.senderName)?.senderName;
  if (ids.some(id => !sender(id))) chatMembers[m.chatID] ||= api('GET', `/v1/chats/${enc(m.chatID)}`).catch(() => void delete chatMembers[m.chatID]);
  const people = (await chatMembers[m.chatID])?.participants?.items || [];
  const name = id => sender(id) || (p => p?.fullName || p?.username)(people.find(p => p.id === id)) || 'Someone';
  b.title = [...(mine ? ['You'] : []), ...ids.map(name)].join(', ') + `\n${mine ? 'Remove your reaction' : 'React the same'}`;
});

// A picture or a video in the conversation grows from its bubble to fill the window (a video plays there, never in
// picture in picture); a click beside it or esc shrinks it back.
const viewer = Object.assign(document.createElement('div'), { id: 'viewer', hidden: true });
document.body.append(viewer);
const fromThumb = (thumb, img) => {
  const t = thumb.getBoundingClientRect(), r = img.getBoundingClientRect();
  return `translate(${t.left - r.left}px, ${t.top - r.top}px) scale(${t.width / r.width})`;
};
$('#thread').addEventListener('click', e => {
  const thumb = e.target.closest('.bubble.media:not(.sticker) img, .bubble.video.clip video');
  if (thumb?.currentSrc && viewer.hidden) showViewer(thumb);
});
function showViewer(thumb) {
  const w = thumb.naturalWidth || thumb.videoWidth || thumb.width, h = thumb.naturalHeight || thumb.videoHeight || thumb.height;
  const s = Math.min((innerWidth * 0.92) / w, (innerHeight * 0.92) / h, 2);
  const img = thumb.tagName === 'VIDEO'
    ? Object.assign(document.createElement('video'), { src: thumb.currentSrc, controls: true, autoplay: true, playsInline: true, disablePictureInPicture: true })
    : Object.assign(new Image(), { src: thumb.currentSrc || thumb.src });
  Object.assign(img.style, { width: `${w * s}px`, height: `${h * s}px` });
  viewer.replaceChildren(img);
  viewer.hidden = false;
  viewer._thumb = thumb;
  thumb.style.visibility = 'hidden';
  anim(viewer, { opacity: [0, 1] }, 300);
  anim(img, { transform: [fromThumb(thumb, img), 'none'] }, 320);
}
function closeViewer() {
  if (viewer.hidden || viewer._closing) return;
  viewer._closing = true;
  const thumb = viewer._thumb, img = viewer.firstChild;
  const back = thumb.isConnected ? anim(img, { transform: ['none', fromThumb(thumb, img)] }, 260) : anim(img, { opacity: [1, 0] }, 200);
  back.effect.updateTiming({ fill: 'forwards' });
  anim(viewer, { opacity: [1, 0] }, 260).effect.updateTiming({ fill: 'forwards' });
  back.finished.finally(() => { thumb.style.visibility = ''; viewer.hidden = true; viewer._closing = false; viewer.getAnimations().forEach(a => a.cancel()); });
}
viewer.onclick = e => e.target.tagName !== 'VIDEO' && closeViewer();
addEventListener('keydown', e => { if (e.key === 'Escape' && !viewer.hidden) { e.preventDefault(); e.stopPropagation(); closeViewer(); } }, true);

// The + at the end of the hover bar opens every emoji: the most used first, a field to search them by name.
const PLUS = '<svg viewBox="0 0 16 16" width="14" height="14"><path d="M8 3v10M3 8h10" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>';
const picker = $('#picker');
async function openPicker(row) {
  const m = state.msgs.find(x => x.id === row.dataset.id);
  if (!m) return;
  picker._msg = m;
  const field = picker.querySelector('input'), grid = picker.querySelector('.grid');
  const draw = async () => {
    const q = field.value.trim();
    const list = q ? (await emojiFind(q)).map(([e]) => e) : [...new Set([...topEmoji(), ...Object.keys(reactCount), ...(EMOJI ||= await fetch('emoji.json').then(r => r.json())).map(([e]) => e)])];
    grid.innerHTML = list.map(e => `<button data-e="${esc(e)}">${esc(e)}</button>`).join('') || '<div class="none">No emoji by that name</div>';
    grid.scrollTop = 0;
  };
  field.value = '';
  await draw();
  field.oninput = draw;
  const r = (row.querySelector('.quick') || row.querySelector('.bubble')).getBoundingClientRect();
  picker.hidden = false;
  const h = picker.offsetHeight, w = picker.offsetWidth;
  picker.style.left = `${Math.max(8, Math.min(innerWidth - w - 8, r.left))}px`;
  picker.style.top = `${r.top - h - 6 > 8 ? r.top - h - 6 : r.bottom + 6}px`;
  anim(picker, { opacity: [0, 1], transform: ['scale(.96)', 'none'] }, 160);
  field.focus();
}
function closePicker() {
  if (picker.hidden) return;
  anim(picker, { opacity: [1, 0] }, 120).finished.then(() => (picker.hidden = true)).catch(() => {});
  input.focus();
}
picker.addEventListener('click', e => {
  const b = e.target.closest('.grid button');
  if (b) { react(picker._msg, b.dataset.e); closePicker(); }
});
picker.querySelector('input').addEventListener('keydown', e => {
  if (e.key === 'Enter') { e.preventDefault(); picker.querySelector('.grid button')?.click(); }
  if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closePicker(); }
});
addEventListener('pointerdown', e => { if (!picker.hidden && !picker.contains(e.target)) closePicker(); });

// Scrolling up loads older messages, a page per app. One app's page reaches further back than another's, so only what is
// newer than every app's oldest loaded message is shown; the rest waits in state.pool.
async function loadOlder() {
  const item = state.cur, seq = state.seq;
  if (state.olderBusy || !item) return false;
  const left = item.chats.filter(c => state.older[c.id]?.more !== false);
  if (!left.length && !state.pool.length) return false;
  state.olderBusy = true;
  try {
    await Promise.all(left.map(async c => {
      const o = state.older[c.id];
      const cursor = o?.cursor || state.msgs.find(m => m.chatID === c.id)?.sortKey;
      const r = await api('GET', `/v1/chats/${enc(c.id)}/messages` + (cursor ? `?cursor=${enc(cursor)}&direction=before` : ''));
      // A page that lands after another conversation opened belongs to neither.
      if (seq !== state.seq) return;
      const items = (r.items || []).map(m => ({ ...m, net: netOf(c) }));
      state.older[c.id] = { cursor: r.oldestCursor || items.at(-1)?.sortKey, more: !!r.hasMore && items.length > 0, oldest: items.reduce((t, m) => (m.timestamp < t ? m.timestamp : t), o?.oldest || '9') };
      state.pool.push(...items);
    }));
  } catch {
    return false;
  } finally {
    state.olderBusy = false;
  }
  if (seq !== state.seq) return false;
  const cut = item.chats.map(c => state.older[c.id]).filter(o => o?.more).map(o => o.oldest).sort().at(-1) || '';
  const known = new Set(state.msgs.map(m => m.id));
  const add = [...new Map(state.pool.filter(m => !known.has(m.id) && shownMsg(m) && m.timestamp >= cut).map(m => [m.id, m])).values()];
  state.pool = state.pool.filter(m => !known.has(m.id) && m.timestamp < cut);
  if (add.length) {
    const old = state.msgs;
    state.msgs = [...add, ...old].sort((a, b) => a.timestamp.localeCompare(b.timestamp) || a.sortKey.localeCompare(b.sortKey));
    // All older than what is shown (the usual page): only the new rows go in on top, and what was on screen stays
    // where it was. Rebuilding the whole thread made the scroll stall and jump.
    if (old.length && state.msgs.slice(add.length).every((m, i) => m === old[i])) prependOlder(add.length);
    else drawThread(false, true);
  }
  return true;
}
// The first `n` messages are new: they go in above the rows on screen, the first of those redrawn after them (its day
// line and its sender's name depend on what comes before it), and the scroll moves by what was added.
function prependOlder(n) {
  const box = $('#msgs'), thread = $('#thread'), first = thread.querySelector('.msg');
  if (!first) return drawThread(false, true);
  const h = box.scrollHeight, top = box.scrollTop;
  while (thread.firstChild !== first) thread.firstChild.remove();
  first.remove();
  const add = state.msgs.slice(0, n + 1);
  thread.prepend(...add.flatMap((m, i) => msgNodes(m, add[i - 1])));
  // A reply drawn before what it answers had loaded now shows it.
  for (const q of thread.querySelectorAll('.quote[data-to]')) {
    const id = q.dataset.to;
    if (q.textContent === 'An earlier message' && (state.msgs.some(x => x.id === id) || state.pool.some(x => x.id === id))) q.outerHTML = quoteHTML(state.msgs.find(x => x.id === q.closest('.msg').dataset.id));
  }
  drawNewLine();
  box.scrollTop = top + box.scrollHeight - h;
}
// Older messages load two screens ahead of the top, so they are in before the scroll gets there; until the thread fills
// the window, nothing can be scrolled: load until it does.
const nearTop = () => $('#msgs').scrollTop < $('#msgs').clientHeight * 2;
async function fillUp() {
  while (nearTop() && (await loadOlder()));
}
$('#msgs').addEventListener('scroll', () => { if (nearTop()) fillUp(); }, { passive: true });

// A reaction, a read marker, an edit or a delete changes a message already shown: that one is redrawn in place.
const look = m => JSON.stringify([m.reactions || [], m.seen || null, !!m.isDeleted, m.text || '']);
function redrawChanged(msgs) {
  for (const m of msgs) {
    const i = state.msgs.findIndex(x => x.id === m.id);
    if (i >= 0 && look(state.msgs[i]) !== look(m)) { state.msgs[i] = m; redrawMsg(m); }
  }
}
// The poll reads the newest messages only: a reaction taken back on one higher up (Beeper's copy changed later) stayed
// drawn. Every RESYNC_MS, the pages down to the oldest message on screen are read again.
const RESYNC_MS = 30000, RESYNC_PAGES = 5;
let resyncAt = 0;
async function resyncShown(item, seq) {
  if (Date.now() < resyncAt) return;
  resyncAt = Date.now() + RESYNC_MS;
  const top = $('#msgs').getBoundingClientRect().top;
  const row = [...document.querySelectorAll('#thread .msg')].find(r => r.getBoundingClientRect().bottom > top);
  const oldest = row && state.msgs.find(m => m.id === row.dataset.id)?.timestamp;
  if (!oldest) return;
  for (const c of item.chats) {
    let cursor = null;
    for (let n = 0; n < RESYNC_PAGES; n++) {
      const r = await api('GET', `/v1/chats/${enc(c.id)}/messages` + (cursor ? `?cursor=${enc(cursor)}&direction=before` : '')).catch(() => null);
      if (!r || seq !== state.seq) return;
      const items = (r.items || []).map(m => ({ ...m, net: netOf(c) }));
      redrawChanged(keepMine(items));
      cursor = r.oldestCursor || items.at(-1)?.sortKey;
      if (!r.hasMore || !cursor || items.some(m => m.timestamp <= oldest)) break;
    }
  }
}
async function pollThread() {
  const item = state.cur;
  if (!item || document.hidden) return;
  const seq = state.seq;
  const msgs = await loadMessages(item);
  if (seq !== state.seq || !msgs.length) return;
  // A message still flying or opening is left alone: the next poll swaps it once it stands still.
  if (document.querySelector('.bubble.flying') || [...document.querySelectorAll('#thread .msg.pending')].some(p => p._anim)) return;
  const known = new Set(state.msgs.map(m => m.id));
  redrawChanged(msgs);
  resyncShown(item, seq);
  drawSeen();
  const fresh = msgs.filter(m => !known.has(m.id));
  if (!fresh.length) return;
  const box = $('#msgs');
  const atBottom = box.scrollHeight - box.scrollTop - box.clientHeight < 80;
  const lastKnown = state.msgs[state.msgs.length - 1]?.timestamp || '';
  if (fresh.some(m => m.timestamp < lastKnown)) {
    const fresh = new Set(msgs.map(m => m.id));
    state.msgs = [...state.msgs.filter(m => !fresh.has(m.id)), ...msgs].sort((a, b) => a.timestamp.localeCompare(b.timestamp) || a.sortKey.localeCompare(b.sortKey));
    drawThread(false, true);
    return;
  }
  let last;
  for (const m of fresh) {
    // The app can rewrite what was sent (Instagram drops a leading "- "): the oldest pending row on that chat is this one.
    const pending = !m.isSender ? null : [...document.querySelectorAll('#thread .msg.pending')].find(p => p._chat === m.chatID);
    const nodes = msgNodes(m, state.msgs[state.msgs.length - 1]);
    state.msgs.push(m);
    // A picture sent from here moves over as it stands, already decoded, instead of loading Beeper's.
    const local = [...(pending?.querySelectorAll('.bubble.media img') || [])];
    nodes.at(-1).querySelectorAll('.bubble.media img').forEach((i, k) => local[k] && i.replaceWith(local[k]));
    // The sent row takes the pending one's place as it stands, only its fade lifted: nothing moves.
    if (pending && !pending._anim) {
      const row = nodes.pop();
      row.querySelector('.col').insertAdjacentHTML('beforeend', '<div class="receipt">&nbsp;</div>');
      pending.replaceWith(...nodes.splice(0), row);
      row.querySelectorAll('.bubble').forEach(b => anim(b, { opacity: [0.55, 1] }, 250));
    } else pending?.remove();
    for (const n of nodes) {
      $('#thread').append(n);
      if (!n.hidden) { n.hidden = true; collapse(n, false, 280); last = n; }
    }
  }
  drawSeen();
  if (atBottom) followEnd(last || box);
  if (fresh.some(m => !m.isSender)) { pickTarget(true); }
  // A message of mine, sent from here or from another device, answers what came before it.
  if (fresh.some(m => m.isSender)) markRead(item);
}

// A badge stays until I answer (a message of mine, here or elsewhere; a reaction elsewhere clears Beeper's count) or
// press ⌘K for "seen, nothing to say"; those two send the read receipt; opening a chat clears nothing.
const seen = JSON.parse(localStorage.seen || '{}');
// What I marked seen tells Beeper too, so the sender gets the read receipt; a chat still unread there is sent again.
const sendRead = c => api('POST', `/v1/chats/${enc(c.id)}/read`, {}).catch(() => {});
function applySeen(item, live) {
  // An answer on another network of the same person (Teams question, reply on Matrix) answers this chat too.
  const answered = Math.max(0, ...item.chats.filter(c => c.preview?.isSender).map(c => Date.parse(c.last) || 0));
  for (const c of item.chats) if (c.unread && (Date.parse(seen[c.id]) >= Date.parse(c.last) || answered > Date.parse(c.last))) { c.unread = 0; if (live) sendRead(c); }
  item.unread = item.chats.reduce((s, c) => s + c.unread, 0);
}
function markRead(item) {
  for (const c of item.chats) {
    const newest = state.msgs.filter(m => m.chatID === c.id && !m.isSender).at(-1)?.timestamp;
    seen[c.id] = [seen[c.id], c.last, newest].filter(Boolean).sort((a, b) => Date.parse(b) - Date.parse(a))[0];
    if (c.unread) sendRead(c);
    c.unread = 0;
  }
  localStorage.seen = JSON.stringify(seen);
  item.unread = item.chats.reduce((s, c) => s + c.unread, 0);
  showLists();
  if (item === state.cur) drawNewLine();
  const n = document.querySelector(`#list .row[data-id="${CSS.escape(item.id)}"]`);
  if (item.unread) { if (n) fill(n, item); return; }
  document.querySelector(`.fav[data-id="${CSS.escape(item.id)}"]`)?.classList.remove('unread');
  const badge = n?.querySelector('.badge');
  if (badge) anim(badge, { scale: [1, 0.4], opacity: [1, 0] }, 180).finished.then(() => fill(n, item)).catch(() => {});
}

/* ---------- Composer ---------- */

// Default target: the network of their last message; a choice made by hand holds until another person is opened.
function pickTarget(onlyIfAuto) {
  const item = state.cur;
  if (onlyIfAuto && state.target?.manual) return;
  const last = [...state.msgs].reverse().find(m => !m.isSender);
  const chat = (last && item.chats.find(c => c.id === last.chatID)) || item.chats[0];
  setTarget(chat, false);
}

function setTarget(chat, manual) {
  if (state.target?.chat.id === chat.id) { state.target.manual ||= manual; return; }
  state.target = { chat, manual };
  input.placeholder = `Message on ${NETS[netOf(chat)].label}`;
  highlightTarget();
}

function chatFor(netKey) {
  return state.cur.chats.filter(c => netOf(c) === netKey).sort((a, b) => (b.last || '').localeCompare(a.last || ''))[0];
}

const input = $('#input');
// Each conversation's unsent text, kept across launches under one of its chat ids: the newest chat, which changes as
// they write on another app, so it is looked up under every one.
const drafts = JSON.parse(localStorage.drafts || '{}');
const draftOf = item => item.chats.map(c => drafts[c.id]).find(Boolean);
function keepDraft() {
  if (!state.cur || state.edit) return;
  state.cur.chats.forEach(c => delete drafts[c.id]);
  if (input.value.trim()) drafts[state.cur.chats[0].id] = input.value;
  localStorage.drafts = JSON.stringify(drafts);
}
function autosize() {
  // Measuring at height auto gives the thread its one-line height back for a layout, and WebKit clamps its scroll to it:
  // at every keystroke of a taller field, the thread would drop back by the field's growth.
  const box = $('#msgs'), top = box.scrollTop;
  const h0 = input.offsetHeight;
  input.style.height = 'auto';
  const h1 = Math.min(input.scrollHeight, 160);
  input.style.height = h0 + 'px';
  void input.offsetHeight;
  box.scrollTop = top;
  input.style.height = h1 + 'px';
  $('#send').disabled = !input.value.trim();
  keepDraft();
}
// "/ws " (or "/ws" then Enter) switches the reply's network; the command itself is never sent.
function command(atEnd) {
  const m = input.value.match(atEnd ? /^\/([a-z]{2})\s*$/i : /^\/([a-z]{2})\s/i);
  const key = m && state.cur && Object.keys(NETS).find(k => NETS[k].cmd === m[1].toLowerCase());
  if (!key) return false;
  const chat = chatFor(key);
  if (chat) setTarget(chat, true);
  else toast(`No ${NETS[key].label} chat with ${state.cur.name}`);
  input.value = input.value.slice(m[0].length);
  autosize();
  return true;
}
input.addEventListener('input', () => { command(false) || autosize(); emojiSearch(); });
input.addEventListener('keydown', e => {
  if (emojiKey(e)) return;
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); command(true) || send(); }
  if (e.key === 'Escape') { input.value = ''; autosize(); setReply(null); }
});

// ":" then a few letters lists matching emoji by their Unicode name (unicode-emoji-json), name left, emoji right.
let EMOJI = null;
const emo = { list: [], at: 0, from: 0 };
async function emojiSearch() {
  const pos = input.selectionStart;
  const q = input.value.slice(0, pos).match(/(?:^|\s):([\p{L}_]{2,})$/u)?.[1]?.toLowerCase();
  if (!q) return showEmoji([]);
  emo.from = pos - q.length - 1;
  showEmoji((await emojiFind(q)).slice(0, 8));
}
// The exact name first (":eyes" → 👀 before 😃), then a whole word (":joy" → 😂 before 🕹️), then a name starting with it, a word starting with it, anywhere.
async function emojiFind(q) {
  EMOJI ||= await fetch('emoji.json').then(r => r.json());
  q = q.toLowerCase().replace(/[^\p{L}_ ]/gu, '').replace(/ /g, '_');
  const key = q.replace(/_/g, '');
  // Keywords (emojilib, as Slack or Discord): ":muscle" or ":bice" → 💪, ranked just after the same match on the name.
  const word = (slug, k) => (slug.split('_').includes(k) ? 0 : slug.startsWith(k) ? 1 : new RegExp(`(^|_)${k}`).test(slug) ? 2 : 9);
  const rank = ([, slug, kw = []]) => slug === q ? -1 : Math.min(word(slug, q), slug.replace(/_/g, '').includes(key) ? 3 : 9, ...kw.map(k => word(k, q) + 0.5));
  return EMOJI.map(e => [e, rank(e)]).filter(([, r]) => r < 9).sort((a, b) => a[1] - b[1]).map(([e]) => e);
}
function showEmoji(list) {
  const box = $('#emoji');
  emo.list = list;
  emo.at = 0;
  if (!list.length) {
    if (!box.hidden && !box._out) box._out = anim(box, { opacity: [1, 0], transform: ['none', 'translateY(4px)'] }, 140).finished.then(() => { box.hidden = !emo.list.length; box._out = null; }).catch(() => {});
    return;
  }
  box.innerHTML = list.map(([e, slug], i) => `<div class="item${i ? '' : ' hot'}" data-i="${i}"><span>${esc(slug.replace(/_/g, ' '))}</span><b>${e}</b></div>`).join('');
  box.style.bottom = $('footer').offsetHeight + 'px';
  if (box.hidden || box._out) { box._out = null; box.hidden = false; anim(box, { opacity: [0, 1], transform: ['translateY(4px)', 'none'] }, 160); }
}
function pickEmoji(i) {
  const [e] = emo.list[i];
  const end = input.selectionStart;
  input.value = input.value.slice(0, emo.from) + e + input.value.slice(end);
  input.selectionStart = input.selectionEnd = emo.from + e.length;
  showEmoji([]);
  autosize();
  input.focus();
}
function emojiKey(e) {
  if (!emo.list.length) return false;
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    emo.at = (emo.at + (e.key === 'ArrowDown' ? 1 : emo.list.length - 1)) % emo.list.length;
    $('#emoji').querySelectorAll('.item').forEach((n, i) => n.classList.toggle('hot', i === emo.at));
  } else if ((e.key === 'Enter' || e.key === 'Tab') && !e.isComposing) pickEmoji(emo.at);
  else if (e.key === 'Escape') showEmoji([]);
  else return false;
  e.preventDefault();
  return true;
}
$('#emoji').addEventListener('pointerdown', e => {
  const n = e.target.closest('.item');
  if (n) { e.preventDefault(); pickEmoji(+n.dataset.i); }
});
input.addEventListener('blur', () => showEmoji([]));

// The bar above the field: the message a reply answers, or the one being edited (its text then fills the field).
function setReply(m, edit = false) {
  if (state.edit && !(edit && m)) { input.value = ''; autosize(); }
  state.reply = m && !edit ? m : null;
  state.edit = m && edit ? m : null;
  const bar = $('#reply');
  if (m) {
    const chat = state.cur.chats.find(c => c.id === m.chatID);
    if (chat) setTarget(chat, true);
    bar.innerHTML = `<b>${edit ? 'Editing' : esc(m.isSender ? 'You' : m.senderName || state.cur.name)}</b><span>${esc(plain(m.text) || 'Attachment')}</span>`;
    if (edit) { input.value = plain(m.text) || ''; autosize(); }
    input.focus();
  }
  collapse(bar, !m, 220);
}


$('#send').onclick = send;
$('#send').disabled = true;

async function send() {
  const text = input.value.trim();
  if (state.edit && text) {
    const m = state.edit;
    setReply(null);
    if (text !== plain(m.text)) editMsg(m, text);
    return;
  }
  if (!text || !state.target) return;
  const from = input.getBoundingClientRect();
  input.value = '';
  autosize();
  post({ text }, undefined, from);
}

// Shows the message at once, faded, then sends it to the chosen app; `upload` (a voice message) goes to Beeper first.
// A recording or a pasted picture passes the chat and conversation it was made in: if another is open by then, it is
// sent without a row there.
async function post(m, upload, from, chat = state.target.chat, to = state.cur) {
  const here = to.id === state.cur?.id;
  const reply = here && state.reply?.chatID === chat.id ? state.reply.id : undefined;
  if (here) setReply(null);
  Object.assign(m, { id: 'pending-' + Date.now(), linkedMessageID: reply, isSender: true, net: netOf(chat), chatID: chat.id, timestamp: new Date().toISOString(), sortKey: '' });
  const [row] = msgNodes(m, state.msgs[state.msgs.length - 1]).slice(-1);
  row.classList.add('pending');
  row._chat = chat.id;
  if (here) {
    // "Sent" will stand under this one: its place is kept now, the old one folds away.
    document.querySelectorAll('#thread .receipt').forEach(r => collapse(r, true, 260));
    row.querySelector('.col').insertAdjacentHTML('beforeend', '<div class="receipt">&nbsp;</div>');
    $('#thread').append(row);
    row.hidden = true;
    collapse(row, false, 300);
    fly(row.querySelector('.bubble'), from);
    followEnd(row);
  }
  try {
    const attachment = upload && (await upload());
    await api('POST', `/v1/chats/${enc(chat.id)}/messages`, { text: m.text, attachment, replyToMessageID: reply });
    markRead(state.byId.get(to.id) || to);
    setTimeout(pollThread, 600);
  } catch (e) {
    row.classList.remove('pending');
    row.classList.add('failed');
    row.title = `Not sent: ${e}`;
    if (to.id !== state.cur?.id) toast(`Not sent to ${to.name}: ${e}`, null, true);
    // The field and the draft were cleared on send: the text goes back to whichever is still empty.
    if (!m.text) return;
    if (to.id === state.cur?.id && !input.value.trim()) { input.value = m.text; autosize(); }
    else if (!draftOf(to)) { drafts[to.chats[0].id] = m.text; localStorage.drafts = JSON.stringify(drafts); }
  }
}

/* ---------- Voice messages out: click the mic, click again to send, esc to drop ---------- */

const rec = { mr: null, chunks: [], t0: 0, timer: 0 };
async function toggleRecord() {
  if (rec.mr) return stopRecord(true);
  if (!state.target) return;
  // It goes where it was started, whatever is open when the mic is clicked again.
  const chat = state.target.chat, to = state.cur;
  let stream;
  try {
    stream = await navigator.mediaDevices.getUserMedia({ audio: true });
  } catch (e) {
    return toast(`No microphone: ${e.message || e}`);
  }
  const type = ['audio/mp4', 'audio/webm;codecs=opus'].find(t => MediaRecorder.isTypeSupported(t));
  rec.mr = new MediaRecorder(stream, type ? { mimeType: type } : {});
  Object.assign(rec, { chunks: [], chat, to });
  rec.mr.ondataavailable = e => e.data.size && rec.chunks.push(e.data);
  rec.mr.start();
  rec.t0 = Date.now();
  $('#mic').classList.add('recording');
  const tick = () => (input.placeholder = `Recording ${clock((Date.now() - rec.t0) / 1000)}: click the mic to send, esc to drop`);
  tick();
  rec.timer = setInterval(tick, 500);
}
function stopRecord(keep) {
  const { mr, chat, to } = rec;
  if (!mr) return;
  rec.mr = null;
  clearInterval(rec.timer);
  $('#mic').classList.remove('recording');
  input.placeholder = state.target ? `Message on ${NETS[netOf(state.target.chat)].label}` : '';
  const secs = (Date.now() - rec.t0) / 1000;
  mr.onstop = () => {
    mr.stream.getTracks().forEach(t => t.stop());
    if (keep && rec.chunks.length) sendVoice(new Blob(rec.chunks, { type: mr.mimeType.split(';')[0] || 'audio/mp4' }), secs, chat, to);
  };
  mr.stop();
}
async function uploadBlob(blob, fileName) {
  const content = await new Promise(r => { const f = new FileReader(); f.onload = () => r(f.result.split(',')[1]); f.readAsDataURL(blob); });
  const up = await api('POST', '/v1/assets/upload/base64', { content, mimeType: blob.type, fileName });
  if (!up.uploadID) throw up.error || 'upload failed';
  return up;
}
function sendVoice(blob, secs, chat, to) {
  post({ attachments: [{ type: 'audio', isVoiceNote: true, srcURL: URL.createObjectURL(blob), mimeType: blob.type }] }, async () => {
    const up = await uploadBlob(blob, `voice.${blob.type.includes('webm') ? 'webm' : 'm4a'}`);
    return { uploadID: up.uploadID, type: 'voice-note', duration: up.duration || secs };
  }, undefined, chat, to);
}
$('#mic').onclick = toggleRecord;
// A pasted image (a screenshot, a copied picture) is sent at once; the text in the field stays.
input.addEventListener('paste', e => {
  const file = [...(e.clipboardData?.files || [])].find(f => f.type.startsWith('image/'));
  if (!file || !state.target) return;
  e.preventDefault();
  // Decoded off the main thread first: its row then opens at the picture's own height.
  const from = input.getBoundingClientRect(), img = new Image(), chat = state.target.chat, to = state.cur;
  img.src = URL.createObjectURL(file);
  img.decode().catch(() => {}).then(() => post({ attachments: [{ type: 'img', srcURL: img.src, mimeType: file.type, size: { width: img.naturalWidth, height: img.naturalHeight } }] },
    async () => ({ uploadID: (await uploadBlob(file, file.name || `image.${file.type.split('/')[1]}`)).uploadID }), from, chat, to));
});
addEventListener('keydown', e => { if (e.key === 'Escape' && rec.mr) { e.preventDefault(); stopRecord(false); } }, true);

/* ---------- Right-click on a message: reply, react, copy, edit, delete ---------- */

$('#thread').addEventListener('contextmenu', e => {
  const row = e.target.closest('.msg');
  const m = row && state.msgs.find(x => x.id === row.dataset.id);
  if (!m || row.classList.contains('pending')) return;
  e.preventDefault();
  const anchor = row.querySelector('.bubble') || row;
  const text = plain(m.text)?.trim();
  menu(anchor, mm => {
    mm.append(item('Reply', { hint: '⌘R', action: () => { closeMenu(); setReply(m); } }));
    mm.append(item('React…', { action: () => { closeMenu(); openPicker(row); } }));
    if (text) mm.append(item('Copy', { action: () => { closeMenu(); copyText(text); } }));
    if (m.isSender && text) mm.append(item('Edit', { hint: '⌘G', action: () => { closeMenu(); setReply(m, true); } }));
    if (m.isSender) {
      const del = item('Delete', { action: () => {
        // A second click, so a stray one deletes nothing: the message goes for everyone in the chat.
        if (!del.classList.contains('sure')) { del.classList.add('sure'); del.querySelector('span').textContent = 'Delete for everyone'; return; }
        closeMenu();
        deleteMsg(m);
      } });
      mm.append(Object.assign(document.createElement('div'), { className: 'sep' }), del);
    }
  }, { up: anchor.getBoundingClientRect().top > innerHeight / 2 });
});
function copyText(text) {
  navigator.clipboard.writeText(text).then(() => toast('Copied'), () => {
    const t = Object.assign(document.createElement('textarea'), { value: text });
    document.body.append(t);
    t.select();
    document.execCommand('copy');
    t.remove();
    toast('Copied');
  });
}
function editMsg(m, text) {
  const was = m.text;
  m.text = text;
  redrawMsg(m);
  api('PUT', `/v1/chats/${enc(m.chatID)}/messages/${enc(m.id)}`, { text }).catch(e => { m.text = was; redrawMsg(m); toast(`Not edited: ${e}`); });
}
function deleteMsg(m) {
  const row = document.querySelector(`#thread .msg[data-id="${CSS.escape(m.id)}"]`);
  state.msgs = state.msgs.filter(x => x !== m);
  if (row) collapse(row, true, 240).then(() => row.remove());
  drawSeen();
  api('DELETE', `/v1/chats/${enc(m.chatID)}/messages/${enc(m.id)}`).catch(e => { toast(`Not deleted: ${e}`); pollThread(); });
}

/* ---------- Menus ---------- */

let openMenu = null;
function closeMenu() {
  const m = openMenu;
  if (!m) return;
  openMenu = null;
  m._anchor?.classList.remove('open');
  anim(m, { opacity: [1, 0], transform: ['none', `translateY(${m._up ? 6 : -6}px) scale(.98)`] }, 160).finished.then(() => m.remove()).catch(() => m.remove());
}
// menu-drop template: the panel fades in and settles 6 px from where it hangs.
function menu(anchor, build, { up = false, right = false, center = false, side = false } = {}) {
  closeMenu();
  const m = document.createElement('div');
  m.className = 'menu';
  m._anchor = anchor;
  build(m);
  document.body.append(m);
  const r = anchor.getBoundingClientRect(), below = innerHeight - r.bottom - 14, above = r.top - 14;
  // Beside the anchor (the roomier side), centred on it.
  if (side) {
    const left = r.left - m.offsetWidth - 8 >= 8;
    m.style.left = (left ? r.left - m.offsetWidth - 8 : r.right + 8) + 'px';
    m.style.top = Math.max(8, Math.min(r.top + r.height / 2 - m.offsetHeight / 2, innerHeight - m.offsetHeight - 8)) + 'px';
    m.style.transformOrigin = left ? 'right' : 'left';
    anchor.classList.add('open');
    anim(m, { opacity: [0, 1], transform: [`translateX(${left ? 6 : -6}px) scale(.98)`, 'none'] }, 200);
    return (openMenu = m);
  }
  // It opens on the side it fits, else on the roomier one, scrolling past what the window cannot hold.
  if (m.offsetHeight > (up ? above : below)) up = (up ? above : below) < (up ? below : above) ? !up : up;
  m._up = up;
  m.style.maxHeight = (up ? above : below) + 'px';
  m.style.overflowY = 'auto';
  if (up) m.style.bottom = innerHeight - r.top + 6 + 'px'; else m.style.top = r.bottom + 6 + 'px';
  if (right) m.style.right = Math.max(8, innerWidth - r.right) + 'px';
  else if (center) {
    // Kept centred while it grows (handles fill in after it opens, a morph changes its width).
    const place = () => { m.style.left = Math.max(8, Math.min(r.left + r.width / 2 - m.offsetWidth / 2, innerWidth - m.offsetWidth - 8)) + 'px'; };
    place();
    new ResizeObserver(place).observe(m);
  }
  else m.style.left = Math.min(r.left, innerWidth - m.offsetWidth - 8) + 'px';
  m.style.transformOrigin = up ? 'bottom' : 'top';
  anchor.classList.add('open');
  anim(m, { opacity: [0, 1], transform: [`translateY(${up ? 6 : -6}px) scale(.98)`, 'none'] }, 200);
  openMenu = m;
  return m;
}
// popup-morph: the menu's box eases from its old size to the new one when its content changes.
function morph(m, build) {
  const h0 = m.offsetHeight, w0 = m.offsetWidth;
  m.replaceChildren();
  build(m);
  const h1 = m.offsetHeight, w1 = m.offsetWidth;
  anim(m, { height: [h0 + 'px', h1 + 'px'], width: [w0 + 'px', w1 + 'px'] }, 240);
}
addEventListener('pointerdown', e => { if (openMenu && !openMenu.contains(e.target) && !openMenu._anchor.contains(e.target)) closeMenu(); });
addEventListener('keydown', e => { if (e.key === 'Escape') closeMenu(); });

function item(label, { hint = '', icon = '', action }) {
  const b = document.createElement('button');
  b.className = 'item';
  b.innerHTML = `${icon}<span>${esc(label)}</span>${hint ? `<span class="hint">${esc(hint)}</span>` : ''}`;
  b.onclick = action;
  return b;
}

// Settings: every shortcut the app answers to.
const KEYS = [['Search people and groups', '⌘D'], ['Find in the conversation', '⌘F'], ['Favorite the one under the pointer', '⌘F'],
  ['Mark as seen', '⌘K'], ['Mark as seen at the end', 'esc'], ['Reply', '⌘R'], ['Edit my message', '⌘G'], ['Alias', '⌘M'], ['Move a favorite', '⌘ ←↑↓→'], ['New line', '⇧↩'],
  ['Reply on another app', '/ig /ws /dc …'], ['Close', 'esc'], ['Settings', '⌘,']];
function openSettings() {
  const gear = $('#gear');
  if (openMenu?._anchor === gear) return closeMenu();
  menu(gear, m => {
    m.insertAdjacentHTML('beforeend', '<p class="keys-title">Keyboard</p>' + KEYS.map(([what, k]) => `<div class="key"><span>${esc(what)}</span><kbd>${esc(k)}</kbd></div>`).join(''));
  }, { right: true });
}
$('#gear').onclick = openSettings;
addEventListener('keydown', e => { if (e.metaKey && e.key === ',') { e.preventDefault(); openSettings(); } });

function openMore(anchor) {
  if (openMenu?._anchor === anchor) return closeMenu();
  const person = state.cur;
  if (!person) return;
  const sep = () => Object.assign(document.createElement('div'), { className: 'sep' });
  // One section per kind of setting, a thin white line between them.
  const m = menu(anchor, m => {
    const tab = state.tabs.find(t => inTab(person, t));
    m.append(item(isFav(person) ? 'Remove from favorites' : 'Add to favorites', { hint: '⌘F', action: () => { closeMenu(); toggleFav(person); } }));
    if (tab) m.append(item(`Remove from ${tab.name}`, { action: () => { closeMenu(); addToTab(person, tab.name, false); } }));
    m.append(item(tab ? 'Move to another group…' : 'Add to a group…', { action: () => morph(m, mm => {
      for (const t of state.tabs.filter(t => t !== tab)) mm.append(item(t.name, { action: () => { closeMenu(); addToTab(person, t.name); } }));
      mm.append(item('New group…', { action: () => { closeMenu(); newTab($('#tabbox .newgroup'), person); } }));
    }) }));
    m.append(sep(), item('Alias…', { hint: '⌘M', action: () => { closeMenu(); rename(); } }));
    m.append(item('Change picture…', { action: () => { closeMenu(); pickPicture(person); } }));
    if (person.chats.some(c => state.pictures?.[c.id])) m.append(item('Remove the picture set', { action: () => { closeMenu(); setPicture(person, null); } }));
    const muted = person.chats.every(c => c.muted);
    m.append(sep(), item(muted ? 'Unmute' : 'Mute', { hint: muted ? '' : 'no badge, no count', action: () => { closeMenu(); mute(person, !muted); } }));
    m.append(item('Archive', { hint: 'as in Beeper', action: () => { closeMenu(); archive(person, true); } }));
    if (person.kind !== 'person') m.append(item(person.hidden ? 'Show in the list' : 'Hide from the list', { hint: person.hidden ? '' : '⌘D still finds it', action: () => { closeMenu(); hide(person, !person.hidden); } }));
    m.append(sep(), item('Merge with…', { action: () => morph(m, mm => mergePicker(mm, person)) }));
    // Each app's chat: its logo, then the handle or number it goes by there (a group's room: its title).
    for (const c of person.chats.length > 1 ? person.chats : []) {
      const k = netOf(c);
      const b = item(`Split ${NETS[k].label} off`, { icon: netMark(k), hint: '\u00a0', action: () => { closeMenu(); (person.kind === 'person' ? split : splitGroup)(person, c); } });
      b.classList.add('split');
      m.append(b);
      const hint = b.querySelector('.hint');
      if (person.kind !== 'person') hint.textContent = c.title;
      // LinkedIn's handle is an opaque id: worth showing only to tell two LinkedIn accounts apart.
      else if (k === 'linkedin' && person.chats.filter(o => netOf(o) === k).length < 2) hint.textContent = '';
      else (profile.cache[c.id] ||= api('GET', `/v1/chats/${enc(c.id)}`).catch(() => null)).then(full => {
        const p = full?.participants?.items?.find(p => !p.isSelf);
        hint.textContent = p?.username ? '@' + p.username.replace(/^@/, '') : p?.phoneNumber || '';
      });
    }
  }, { center: true });
  return m;
}

function mergePicker(m, person) {
  const field = document.createElement('input');
  field.placeholder = `Merge ${person.name} with…`;
  const kind = person.kind === 'person' ? 'person' : 'group';
  const found = document.createElement('div');
  found.className = 'found';
  const draw = () => {
    const q = field.value.trim().toLowerCase();
    const others = [...state.byId.values()].filter(i => (i.kind === 'person' ? 'person' : 'group') === kind && i.id !== person.id && (!q || fold(i.name).includes(fold(q)) || fold(i.original).includes(fold(q)))).slice(0, 30);
    const row = o => item(o.name || 'Unnamed', { icon: avatar(o), hint: [...netsOf(o).map(k => NETS[k].label), o.contact && o.original].filter(Boolean).join(', '), action: async () => {
      closeMenu();
      const b = o.contact ? await startChat(o) : o;
      if (b) (kind === 'person' ? merge : mergeGroups)(person, b);
    } });
    found.replaceChildren(...others.map(row));
    if (!others.length) found.innerHTML = `<div class="none">${kind === 'person' ? 'Nobody' : 'No group'} by that name</div>`;
    // Someone with no chat yet, found by their name or handle on an app (a Discord tag): picking them starts that chat.
    const listed = new Set([person.id, ...others.map(o => o.id)]);
    if (kind === 'person') findContacts(field.value.trim(), more => {
      more = more.filter(o => !listed.has(o.id) && listed.add(o.id));
      if (!more.length) return;
      found.querySelector('.none')?.remove();
      found.append(...more.map(row));
    });
  };
  field.oninput = draw;
  field.onkeydown = e => { if (e.key === 'Enter') found.querySelector('.item')?.click(); };
  m.append(field, found);
  draw();
  setTimeout(() => field.focus(), 0);
}

// A picture of one's own for a person or a group: any image file, cut to a 256 px square, kept in overrides.json.
function pickPicture(item) {
  const field = Object.assign(document.createElement('input'), { type: 'file', accept: 'image/*' });
  field.onchange = async () => {
    const file = field.files[0];
    if (!file) return;
    const img = await createImageBitmap(file);
    const side = Math.min(img.width, img.height), canvas = Object.assign(document.createElement('canvas'), { width: 256, height: 256 });
    canvas.getContext('2d').drawImage(img, (img.width - side) / 2, (img.height - side) / 2, side, side, 0, 0, 256, 256);
    setPicture(item, canvas.toDataURL('image/jpeg', 0.85));
  };
  field.click();
}
function setPicture(item, url) {
  editOverrides(ov => {
    ov.pictures ||= {};
    for (const c of item.chats) delete ov.pictures[c.id];
    if (url) ov.pictures[item.chats[0].id] = url;
  }, url ? `New picture for ${item.name}` : `Picture of ${item.name} removed`);
}
// An alias for the open person or group: their name becomes a field in the header; Enter keeps it (empty: back
// to the apps' name), esc drops it. The apps' name stays searchable.
function rename() {
  const cur = state.cur, b = $('.who > b');
  if (!cur || !b) return;
  const original = cur.original || cur.name;
  const field = Object.assign(document.createElement('input'), { value: cur.name || '', placeholder: original || 'Alias', spellcheck: false });
  b.replaceWith(field);
  field.focus();
  field.select();
  let over = false;
  const end = keep => {
    if (over) return;
    over = true;
    const name = field.value.trim();
    field.replaceWith(b);
    if (!keep || name === cur.name) return;
    const alias = name && name !== original;
    editOverrides(ov => {
      ov.names ||= {};
      for (const c of cur.chats) delete ov.names[c.id];
      if (alias) ov.names[cur.chats[0].id] = name;
    }, alias ? `${original} is now ${name}` : `${cur.name} back to ${original}`).then(() => $('.who input') || drawHeader());
  };
  // ⌘M on another row while typing keeps this alias and goes on to that one.
  field.onkeydown = e => {
    if (e.metaKey && e.key.toLowerCase() === 'm') return end(true);
    e.stopPropagation();
    if (e.key === 'Enter') end(true);
    if (e.key === 'Escape') end(false);
  };
  field.onblur = () => end(true);
}
function hide(group, on) {
  editOverrides(ov => {
    ov.hidden = ov.hidden.filter(id => id !== group.id);
    if (on) ov.hidden.push(group.id);
  }, on ? `${group.name} hidden from the list` : `${group.name} back in the list`);
}
async function editOverrides(change, message) {
  const old = await invoke('overrides');
  const next = structuredClone(old);
  next.merges ||= [];
  next.splits ||= [];
  next.hidden ||= [];
  change(next);
  await invoke('set_overrides', { value: next });
  state.pictures = next.pictures;
  await refreshList();
  toast(message, async () => { await invoke('set_overrides', { value: old }); await refreshList(); });
}
function merge(a, b) {
  const ids = [...a.chats, ...b.chats].map(c => c.id);
  editOverrides(ov => {
    ov.splits = ov.splits.filter(id => !ids.includes(id));
    ov.merges.push([a.chats[0].id, b.chats[0].id]);
  }, `Merged ${a.name} and ${b.name}`);
}
// The same group on two apps, one conversation: kept in overrides.groupMerges, the first keeps its name and picture.
function mergeGroups(a, b) {
  editOverrides(ov => { (ov.groupMerges ||= []).push([a.chats[0].id, b.chats[0].id]); }, `Merged ${a.name} and ${b.name}`);
}
function splitGroup(g, chat) {
  editOverrides(ov => { ov.groupMerges = (ov.groupMerges || []).filter(pair => !pair.includes(chat.id)); }, `Split ${NETS[netOf(chat)].label} off ${g.name}`);
}
// Muting goes to the apps through Beeper, so it holds on the phone too.
async function mute(item, on) {
  await Promise.all(item.chats.map(c => api('PATCH', `/v1/chats/${enc(c.id)}`, { isMuted: on }).then(() => (c.muted = on)).catch(e => toast(`${NETS[netOf(c)].label}: ${e}`))));
  toast(`${item.name} ${on ? 'muted' : 'unmuted'}`);
  refreshList();
}
async function archive(item, on) {
  await Promise.all(item.chats.map(c => api('POST', `/v1/chats/${enc(c.id)}/archive`, { archived: on }).catch(e => toast(`${NETS[netOf(c)].label}: ${e}`))));
  toast(`${item.name} ${on ? 'archived' : 'back in the list'}`, on ? () => archive(item, false) : null);
  refreshList();
}
function split(person, chat) {
  editOverrides(ov => {
    ov.merges = ov.merges.filter(pair => !pair.includes(chat.id));
    if (!ov.splits.includes(chat.id)) ov.splits.push(chat.id);
  }, `Split ${NETS[netOf(chat)].label} off ${person.name}`);
}

// toast template: a dark pill rises 24 px with Undo; the next one takes its place.
function toast(text, undo, warn) {
  const old = document.querySelector('.toast');
  old?.animate({ opacity: [1, 0] }, { duration: 100, fill: 'forwards' }).finished.then(() => old.remove());
  const el = document.createElement('div');
  el.className = undo ? 'toast' : `toast plain${warn ? ' warn' : ''}`;
  el.role = 'status';
  el.innerHTML = `<span></span>${undo ? '<button>Undo</button>' : ''}`;
  el.firstChild.textContent = text;
  const gone = async () => {
    if (!el.isConnected) return;
    await anim(el, { translate: ['0 0', '0 24px'], opacity: [1, 0] }, 200, 'ease-out').finished.catch(() => {});
    el.remove();
  };
  if (undo) el.lastChild.onclick = async () => { await undo(); gone(); };
  document.body.append(el);
  anim(el, { translate: ['0 24px', '0 0'], opacity: [0, 1] }, 200, 'ease-out');
  if (warn) el.onclick = gone;
  setTimeout(gone, undo ? 8000 : warn ? 12000 : 2500);
}

/* ---------- Profiles: a click on the header's picture or group bubble ---------- */

// The top bar always holds it, beside the picture and name. A person shows what each app knows of them, one line per app; a group,
// its description and members, each opening their own profile.
const profile = { box: $('#profile'), body: $('#profile .body'), stack: [], seq: 0, cache: {}, members: [] };
const DETAILS = p => [['Name', p.fullName], ['Username', p.username && '@' + p.username.replace(/^@/, '')], ['Phone', p.phoneNumber], ['Email', p.email]].filter(([, v]) => v);
const personOf = pid => pid && [...state.byId.values()].find(i => i.kind === 'person' && i.chats.some(c => c.pid === pid));
const reply = c => ` data-net="${netOf(c)}" title="Reply on ${NETS[netOf(c)].label}"`;
const appHead = (c, extra = '', own) => `<h3${own ? reply(c) : ''}>${netMark(netOf(c))}<span>${NETS[netOf(c)].label}</span>${extra}</h3>`;
// One app's line: its logo and name, then each value it knows as a pill. The open chat's lines pick the app replies go to.
const conn = (c, p, own) => `<section class="conn"${own ? reply(c) : ''}>${netMark(netOf(c))}<span class="app">${NETS[netOf(c)].label}</span>`
  + DETAILS(p).map(([label, v]) => `<span class="pill" title="${label}: ${esc(v)}">${esc(v)}</span>`).join('') + '</section>';

function openProfile(item) {
  profile.stack = [];
  profile.cache = {};
  showProfile(item);
}

// Drawn once what the apps know is in (one call per chat), the bar changing height from the old view to the new one.
// The open chat's picture and name are already in the bar: only another person's view repeats them.
async function showProfile(view) {
  const seq = ++profile.seq;
  const html = await detailsHTML(view);
  if (seq !== profile.seq) return false;
  profile.view = view;
  const member = view.kind === 'member', own = view.id && view.id === state.cur?.id;
  const who = member ? { name: view.p.fullName || view.p.username || 'Unknown', imgs: view.p.imgURL ? [view.p.imgURL] : [] } : view;
  const bar = $('header'), from = profile.box.hidden ? 0 : bar.offsetHeight;
  profile.box.hidden = false;
  profile.body.classList.toggle('own', !!own);
  // Someone opened from a group takes the whole bar; ‹ Back or esc returns to the group.
  bar.classList.toggle('drilled', !!profile.stack.length);
  profile.body.innerHTML = (profile.stack.length ? '<button class="back">‹ Back</button>' : '')
    + (own ? '' : `<div class="head">${avatar(who)}<div><h2>${esc(who.name || 'Unnamed')}</h2>${member ? `<p>On ${NETS[netOf(view.chat)].label}</p>` : view.original ? `<p>${esc(view.original)}</p>` : ''}</div></div>`)
    + `<div class="details">${html}</div>`
    + (member || own ? '' : '<div class="actions"><button class="open">Open conversation</button><button class="merge">Merge with…</button></div>');
  profile.body.scrollTop = 0;
  // The logos tell, on hover, what each app knows of the open person.
  if (own && view.kind === 'person') for (const c of view.chats) {
    const p = (await profile.cache[c.id])?.participants?.items?.find(p => !p.isSelf);
    const ring = $(`.who .ring[data-net="${netOf(c)}"]`);
    if (p && ring && seq === profile.seq) ring.title = [NETS[netOf(c)].label, ...DETAILS(p).map(([, v]) => v)].join(' · ');
  }
  highlightTarget();
  if (from && from !== bar.offsetHeight) anim(bar, { height: [from + 'px', bar.offsetHeight + 'px'] }, 220, 'cubic-bezier(.2, .8, .2, 1)');
  anim(profile.body, { opacity: [0, 1] }, 200);
  return true;
}

async function detailsHTML(view) {
  if (view.kind === 'member') return conn(view.chat, view.p);
  const full = await Promise.all(view.chats.map(c => (profile.cache[c.id] ||= api('GET', `/v1/chats/${enc(c.id)}`).catch(() => null))));
  if (view.kind === 'person') {
    // Two chats with the same person on one app (two logins, or an old DM thread) say the same thing once.
    return [...new Set(view.chats.map((c, i) => {
      const p = full[i]?.participants?.items?.find(p => !p.isSelf) || { fullName: c.title };
      return conn(c, p, view.id === state.cur?.id);
    }))].join('');
  }
  profile.members = [];
  const member = (p, c) => {
    const known = personOf(p.id);
    profile.members.push({ kind: 'member', p, chat: c });
    return `<button class="member" data-i="${profile.members.length - 1}">${avatar(known || { name: p.fullName, imgs: p.imgURL ? [p.imgURL] : [] })}`;
  };
  const people = full => full?.participants?.items?.filter(p => !p.isSelf && !p.isNetworkBot).sort((a, b) => b.isAdmin - a.isAdmin || fold(a.fullName).localeCompare(fold(b.fullName))) || [];
  // On one app the logo is already beside the name: only who is in it, a face and a name each.
  if (netsOf(view).length === 1) {
    const seen = new Set();
    return '<div class="people">' + view.chats.flatMap((c, i) => people(full[i]).filter(p => !seen.has(p.id) && seen.add(p.id)).map(p =>
      `${member(p, c)}<b>${esc(personOf(p.id)?.name || p.fullName || p.username || 'Unknown')}</b></button>`)).join('') + '</div>';
  }
  return view.chats.map((c, i) => {
    const all = full[i]?.participants?.items || [];
    const total = full[i]?.participants?.total ?? all.length;
    const rows = people(full[i]).map(p => {
      const known = personOf(p.id);
      return `${member(p, c)}<span><b>${esc(known?.name || p.fullName || p.username || 'Unknown')}</b><small>${esc(p.username ? '@' + p.username.replace(/^@/, '') : p.phoneNumber || '')}</small></span>${p.isAdmin ? '<i>Admin</i>' : ''}</button>`;
    });
    // Two rooms on one app read apart by their own titles.
    const room = view.chats.filter(o => netOf(o) === netOf(c)).length > 1 ? `<span class="room">${esc(c.title)}</span>` : '';
    return `<section>${appHead(c, `${room}<small>${total} members</small>`, view.id === state.cur?.id)}${full[i]?.description ? `<p class="desc">${linkify(full[i].description)}</p>` : ''}<div class="members">${rows.join('')}</div>`
      + (total > all.length ? `<p class="more-members">and ${total - all.length} more</p>` : '') + '</section>';
  }).join('');
}

addEventListener('keydown', e => {
  if (e.key !== 'Escape' || !profile.stack.length || openMenu) return;
  e.preventDefault();
  e.stopPropagation();
  showProfile(profile.stack.pop());
}, true);
$('header').addEventListener('click', e => {
  if (e.target.closest('.who > .av')) return pickPicture(state.cur);
  if (e.target.closest('.who > b')) return openMore(e.target.closest('.who > b'));
  const m = e.target.closest('.member');
  if (m) {
    const v = profile.members[+m.dataset.i];
    profile.stack.push(profile.view);
    return showProfile(personOf(v.p.id) || v);
  }
  if (e.target.closest('.back')) return showProfile(profile.stack.pop());
  const line = e.target.closest('header [data-net]');
  if (line && !getSelection().toString()) return setTarget(chatFor(line.dataset.net), true);
  const merging = e.target.closest('.merge');
  if (merging) return openMenu?._anchor === merging ? closeMenu() : menu(merging, m => mergePicker(m, profile.view));
  if (e.target.closest('.open')) select(profile.view.id);
});

/* ---------- Start ---------- */

// Holding the sidebar's right edge and dragging resizes it; the width is kept.
{
  const aside = $('aside'), grip = $('.resize');
  if (localStorage.asideWidth) aside.style.width = localStorage.asideWidth + 'px';
  grip.addEventListener('pointerdown', e => {
    e.preventDefault();
    grip.setPointerCapture(e.pointerId);
    grip.classList.add('held');
    const x0 = e.clientX, w0 = aside.offsetWidth;
    const move = ev => { aside.style.width = Math.round(Math.max(260, Math.min(innerWidth * 0.6, w0 + ev.clientX - x0))) + 'px'; movePill(0); };
    grip.addEventListener('pointermove', move);
    grip.addEventListener('pointerup', () => {
      grip.removeEventListener('pointermove', move);
      grip.classList.remove('held');
      localStorage.asideWidth = aside.offsetWidth;
      if (!state.more) showLists();
    }, { once: true });
  });
}
addEventListener('resize', () => { if (!state.more) showLists(); movePill(0); });
// ponytail: polling every 3 s / 10 s; switch to the /v1/ws event stream if it ever feels late or heavy.
setInterval(pollThread, 3000);
setInterval(refreshList, 10000);
// A bridge can refuse a message after Beeper took it: warn once, and keep its row ringed red across redraws.
const failed = new Map(), failSince = Date.now() - 6e5;
async function checkFailures() {
  for (const f of await invoke('send_failures', { since: failSince }).catch(() => [])) {
    if (failed.has(f.id)) continue;
    failed.set(f.id, f.reason);
    toast(`Not delivered to ${f.title || 'this chat'}: ${String(f.reason || 'refused by the bridge').split(':')[0]}`, null, true);
  }
  for (const [id, reason] of failed) {
    const row = document.querySelector(`#thread .msg[data-id="${id}"]:not(.failed)`);
    if (row) Object.assign(row, { title: `Not delivered: ${reason}` }).classList.add('failed');
  }
}
setInterval(checkFailures, 3000);
document.addEventListener('visibilitychange', () => { if (!document.hidden) { refreshList(); pollThread(); } });
invoke('overrides').then(o => {
  state.pictures = o.pictures;
  refreshList();
});
invoke('last_people').then(list => { if (list && !state.fresh) drawList(list, false); });
// The update auto-update.sh is building, under the list: its words and a line that fills at the pace of the last install.
const updateBox = $('#update');
let building = null;
function drawUpdate() {
  if (!building) return;
  const t = Math.max(0, Date.now() / 1000 - building.started) / building.expected;
  updateBox.querySelector('i').style.width = `${(t < .9 ? t : 1 - .1 * Math.exp(-(t - .9) * 2)) * 100}%`;
}
async function pollUpdate() {
  building = await invoke('update_build').catch(() => null);
  if (building) {
    const words = updateBox.querySelector('.words');
    words.textContent = `Building update · ${building.words}`;
    words.title = building.words;
  }
  updateBox.classList.toggle('on', !!building);
  drawUpdate();
}
pollUpdate();
setInterval(pollUpdate, 2000);
setInterval(drawUpdate, 1000);
