const { invoke } = window.__TAURI__.core;
const SLIDE = { duration: 220, shift: 12 };
const $ = selector => document.querySelector(selector);
const pane = $('#pane');
const euros = new Intl.NumberFormat('en-GB', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const money = n => `${euros.format(Math.abs(n) < CENT ? 0 : n).replace('-', '−')} €`;
const spelled = (date, options) => new Date(`${date}T12:00`).toLocaleDateString('en-GB', options);
const day = date => spelled(date, { day: 'numeric', month: 'short' });
const ordinal = n => n + (n > 10 && n < 14 ? 'th' : { 1: 'st', 2: 'nd', 3: 'rd' }[n % 10] ?? 'th');

let data, all = [], at = -1;
const opened = new Set();

function el(tag, className, ...children) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.append(...children.filter(child => child != null && child !== ''));
  return node;
}

const what = (name, sub) => el('div', 'what', el('b', '', name), sub ? el('span', '', sub) : null);
const line = (name, sub, amount, className = '', action = null) => el('div', `line ${className}`, what(name, sub), action, el('span', 'fig', money(amount)));
const column = (title, total, ...rows) => el('section', 'column', el('header', '', el('h2', '', title), el('b', 'fig', money(total))), el('div', 'rows', ...rows));
const none = text => el('p', 'none', text);

function moveButton(p) {
  const button = el('button', 'move', p.monthly ? 'One-time' : 'Monthly');
  button.type = 'button';
  button.title = p.monthly ? `File ${p.title} under One-time` : `File every ${p.name} payment under Monthly`;
  button.onclick = async () => {
    const settings = moved(data.settings, p);
    try { await invoke('save_settings', { settings }); } catch (error) { return fail(error); }
    data.settings = settings;
    sort(all[at].month);
  };
  return button;
}

function salaryColumn(m) {
  const { parts, estimated, total } = m.salary;
  return column('Salary', total,
    ...parts.map(p => line(p.name, estimated ? 'estimated until the payslip' : '', p.amount)),
    parts.length ? null : none('Not paid yet'),
    m.received.length ? el('h3', '', `Also received, ${money(m.total.received)}`) : null,
    ...m.received.map(p => line(p.name, day(p.date) + (p.amount < 0 ? ', sent back' : ''), p.amount)));
}

function monthlyColumn(m) {
  const sub = (when, back) => when + (back ? `, paid back by ${back}` : '');
  return column('Monthly', -m.total.monthly,
    ...m.regular.map(r => line(r.name, sub(r.list.length > 1 ? `${r.list.length} times` : day(r.date), r.back), -r.amount, '', moveButton(r.list[0]))),
    m.regular.length || m.expected.length ? null : none('Nothing monthly'),
    m.expected.length ? el('h3', '', `Still to come, ${money(-m.total.expected)}`) : null,
    ...m.expected.map(r => line(r.name, sub(`around the ${ordinal(r.day)}`, r.back), -r.amount, 'soon')));
}

function group(g) {
  const count = `${g.list.length} ${g.list.length > 1 ? 'payments' : 'payment'}`;
  const head = el('button', 'line head', what(g.name, count), el('span', 'fig', money(-g.amount)));
  const list = el('div', 'inside', el('div', '', ...g.list.toReversed().map(p => line(p.name, day(p.date), -p.amount, 'small', moveButton(p)))));
  const box = el('div', 'group', head, list);
  const set = open => { box.classList.toggle('open', open); head.setAttribute('aria-expanded', open); list.inert = !open; };
  head.type = 'button';
  head.onclick = () => {
    const open = !opened.has(g.name);
    opened[open ? 'add' : 'delete'](g.name);
    set(open);
  };
  set(opened.has(g.name));
  return box;
}

function draw(m) {
  const tile = (name, value, className = '') => el('div', `tile ${className}`, el('span', '', name), el('b', 'fig', money(value)));
  return el('div', 'month',
    el('div', 'tiles', tile('Came in', m.total.in), tile('Spent', -m.total.monthly - m.total.once),
      tile('Left', m.total.left, m.total.left < 0 ? 'red' : 'green'), tile('Invested', m.total.invested)),
    el('div', 'columns', salaryColumn(m), monthlyColumn(m),
      column('One-time', -m.total.once, ...m.groups.map(group), m.groups.length ? null : none('Nothing yet'))));
}

// way: -1 or 1 slides to that side, 0 redraws in place.
function show(to, way = 0) {
  const old = pane.lastElementChild, next = draw(all[to]);
  at = to;
  $('#month').textContent = spelled(`${all[at].month}-01`, { month: 'long', year: 'numeric' });
  $('.prev').disabled = at < 1;
  $('.next').disabled = at > all.length - 2;
  if (!way) {
    const scrolled = [...pane.querySelectorAll('.rows')].map(rows => rows.scrollTop);
    pane.replaceChildren(next);
    next.querySelectorAll('.rows').forEach((rows, i) => { rows.scrollTop = scrolled[i] ?? 0; });
    return;
  }
  pane.replaceChildren(old, next);
  const x = matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : SLIDE.shift * way;
  old.animate({ opacity: [1, 0], transform: ['none', `translateX(${-x}px)`] }, { duration: SLIDE.duration * .7, easing: 'ease-out', fill: 'forwards' }).onfinish = () => old.remove();
  next.animate({ opacity: [0, 1], transform: [`translateX(${x}px)`, 'none'] }, { duration: SLIDE.duration, easing: 'ease-out' });
}

function fail(error) {
  $('#error').textContent = `Tally could not read or save its files: ${error}`;
  $('#error').hidden = false;
}

function sort(month) {
  all = months(parseCsv(data.payments), data.settings, new Date().toLocaleDateString('sv-SE'));
  const kept = all.findIndex(m => m.month === month);
  show(kept >= 0 ? kept : Math.max(0, all.findLastIndex(m => m.payments)));
}

async function read() {
  try {
    const fresh = await invoke('read_tally');
    $('#error').hidden = true;
    if (JSON.stringify(fresh) === JSON.stringify(data)) return;
    data = fresh;
    $('#read').textContent = `Bank read ${new Date(data.read).toLocaleString('en-GB', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })}`;
    sort(all[at]?.month);
  } catch (error) { fail(error); }
}

const step = way => all[at + way] && show(at + way, way);
$('.prev').onclick = () => step(-1);
$('.next').onclick = () => step(1);
addEventListener('keydown', event => {
  const way = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
  if (!way || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  event.preventDefault();
  step(way);
});
addEventListener('focus', read);
read();
