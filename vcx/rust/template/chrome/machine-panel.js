// The machine block under Models: how full the RAM and the disk are, each a gauge drawn as a model's row; under the
// pointer the block opens on what holds the memory and which folders grew.

import { $, make } from '../dom.js';
import { usageHue } from './facts.js';
import { fillOf, instantly } from './models-panel.js';
import { post } from './parts.js';
import { state } from './state.js';

const REFRESH_MS = 5000;
// Each read of the details samples the CPU for half a second.
const OPEN_REFRESH_MS = 2000;
// The used shares where a gauge starts to leave green and where it is all coral.
const CALM_PERCENT = 50;
const FULL_PERCENT = 90;
// RAM is sold in powers of two, a disk in powers of ten, as macOS writes each.
const GIB = 1024 ** 3;
const GB = 1e9;
let timer = 0;

const panel = () => $('machine');
const isOpen = () => 'open' in panel().dataset;

function ask() {
  clearTimeout(timer);
  timer = setTimeout(ask, isOpen() ? OPEN_REFRESH_MS : REFRESH_MS);
  if (!document.hidden) post({ type: 'machine', open: isOpen() });
}

export function machinePanel() {
  const node = make('aside');
  node.id = 'machine';
  node.setAttribute('aria-label', 'Memory and disk');
  node.tabIndex = 0;
  const details = make('div', 'details');
  details.append(make('div', 'inner'));
  node.append(gauge('ram', 'RAM'), gauge('disk', 'Disk'), details);
  const open = on => {
    if (on === 'open' in node.dataset) return;
    node.toggleAttribute('data-open', on);
    if (on) ask();
  };
  // By a real move of the pointer, as Models opens (models-panel.js).
  node.addEventListener('pointermove', event => (event.movementX || event.movementY) && open(true));
  node.addEventListener('pointerleave', () => open(false));
  node.addEventListener('focus', () => node.matches(':focus-visible') && open(true));
  node.addEventListener('blur', () => open(false));
  window.addEventListener('blur', () => open(false));
  document.addEventListener('visibilitychange', () => {
    instantly(details, () => open(false));
    ask();
  });
  setTimeout(ask);
  return node;
}

function gauge(kind, name) {
  const row = make('div', 'model');
  row.dataset.kind = kind;
  const line = make('div', 'line');
  line.append(make('span', 'name', name), make('b', 'share'), make('span', 'said'));
  row.append(line);
  return row;
}

function drawGauge(kind, percent, said) {
  const row = panel().querySelector(`[data-kind=${kind}]`);
  const strain = Math.max(0, (percent - CALM_PERCENT) / (FULL_PERCENT - CALM_PERCENT) * 100);
  row.style.setProperty('--tint', usageHue(strain));
  row.style.setProperty('--fill', fillOf(strain));
  row.style.setProperty('--share', `${percent}%`);
  row.querySelector('.share').textContent = `${percent}%`;
  row.querySelector('.said').textContent = said;
}

const sized = bytes => bytes >= GIB ? `${(bytes / GIB).toFixed(1)} GB` : `${Math.round(bytes / 1024 ** 2)} MB`;

function section(title, rows) {
  const node = make('section');
  node.append(make('h3', '', title), ...rows.map(([name, value]) => {
    const line = make('div', 'line');
    const label = make('span', 'name', name);
    label.title = name;
    line.append(label, make('span', 'said', value));
    return line;
  }));
  return node;
}

function grown({ since, rows }) {
  if (!since) return section('Disk growth', [['Known after the next hourly reading', '']]);
  const day = new Date(since * 1000).toLocaleString([], { weekday: 'short', hour: '2-digit', minute: '2-digit' });
  return section(`Grown since ${day}`, rows.length ? rows.map(row => [row.path, `+${(row.bytes / GB).toFixed(1)} GB`]) : [['Nothing over 0.5 GB', '']]);
}

export function drawMachine() {
  const { ram, disk, details } = state.machine || {};
  panel().toggleAttribute('data-read', Boolean(ram?.total && disk?.total));
  if (!ram?.total || !disk?.total) return;
  drawGauge('ram', Math.round(ram.used / ram.total * 100), `${Math.round(ram.total / GIB)} GB`);
  drawGauge('disk', Math.round((1 - disk.free / disk.total) * 100), `${Math.round(disk.free / GB)} GB free`);
  // The last details stay under a closing block, so it does not empty as it folds.
  if (!details) return;
  panel().querySelector('.inner').replaceChildren(
    section('Top RAM', [...details.ram.map(row => [row.name, sized(row.bytes)]), ['Wired', sized(details.wired)]]),
    section('Top CPU', details.cpu.map(row => [row.name, `${row.percent}%`])),
    grown(details.growth),
  );
}
