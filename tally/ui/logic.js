// Sorts the bank's payments into the three columns. No page here: tests/logic.mjs runs it alone.
const MONTHS = ['JAN', 'FEV', 'MAR', 'AVR', 'MAI', 'JUIN', 'JUIL', 'AOU', 'SEP', 'OCT', 'NOV', 'DEC'];
const REPEAT_MONTHS = 3, REPEAT_SPREAD = 0.1;
// A monthly payment last seen longer ago than this has stopped: it is no longer expected.
const STOPPED_DAYS = 40;
const CENT = 0.005;
const DAY_MS = 86_400_000;

const cents = n => Math.round(n * 100) / 100;
const sum = list => cents(list.reduce((total, p) => total + p.amount, 0));
const has = (text, words) => (words ?? []).some(word => text.includes(word.toLowerCase()));

function parseCsv(text) {
  return text.split('\n').slice(1).filter(Boolean).map(line => {
    const cells = [''];
    let quoted = false;
    for (const c of line) {
      if (c === '"') quoted = !quoted;
      else if (c === ',' && !quoted) cells.push('');
      else cells[cells.length - 1] += c;
    }
    const [date, amount, category, merchant, words] = cells;
    const wording = words.replaceAll(' / ', ' ');
    return { date, amount: Number(amount), category, wording, name: nameOf(merchant, wording) };
  });
}

// The bank sometimes gives the start of its own wording as the merchant: the shop or the reason is further in it.
function nameOf(merchant, wording) {
  const shop = wording.match(/^FACTURE CARTE DU \d{6} (.+?) CARTE /);
  if (shop && /^FACTURE/.test(merchant)) return titled(shop[1]);
  const reason = wording.match(/^VIR.*?\/MOTIF (.+?) \/(?:BEN|REF)/);
  if (reason && /^(VIR|\/MOTIF)/.test(merchant)) return titled(reason[1]);
  return /^[^a-z]+$/.test(merchant) ? titled(merchant) : merchant;
}
const titled = text => text.toLowerCase().replace(/(^|[\s*.(-])\p{L}/gu, c => c.toUpperCase());

// Pay often lands in the next month: its wording names the month it is for.
function payMonth(p) {
  const named = p.wording.toUpperCase().match(new RegExp(`\\b(${MONTHS.join('|')})[A-Z]* ?(?:20)?(\\d{2})\\b`));
  return named ? `20${named[2]}-${String(MONTHS.indexOf(named[1]) + 1).padStart(2, '0')}` : p.date.slice(0, 7);
}

// Once a month, for about the same amount, three months at least.
function repeating(payments) {
  return new Set([...Map.groupBy(payments, p => p.name)].filter(([, list]) => {
    const amounts = list.map(p => -p.amount);
    return list.length >= REPEAT_MONTHS && new Set(list.map(p => p.date.slice(0, 7))).size === list.length
      && Math.max(...amounts) - Math.min(...amounts) <= REPEAT_SPREAD * Math.max(...amounts);
  }).map(([name]) => name));
}

const textOf = p => `${p.name} ${p.wording}`.toLowerCase();

function kindOf(p, settings) {
  const text = textOf(p);
  if (p.category === 'Salary') return 'salary';
  if (p.category === 'Own savings' || has(text, settings.savings)) return 'savings';
  if (has(text, settings.invested)) return 'invested';
  return p.amount > 0 || has(text, settings.returned) ? 'received' : 'spent';
}

const monthlyRule = (p, settings) => (settings.monthly ?? []).find(r =>
  textOf(p).includes(r.match.toLowerCase()) && (r.amount == null || Math.abs(r.amount + p.amount) < CENT));

function salaryOf(list, month, pay = {}) {
  const total = sum(list);
  if (!total) return { total, parts: [] };
  const known = pay.months?.[month], usual = pay.usual ?? {};
  const bonus = known?.bonus ?? Math.min(usual.bonus ?? 0, total);
  const expenses = known?.expenses ?? Math.min(usual.expenses ?? 0, total - bonus);
  const parts = [
    { name: 'Salary', amount: cents(total - bonus - expenses) },
    { name: 'Bonus', amount: bonus },
    { name: 'Expenses paid back', amount: expenses },
  ];
  return { total, estimated: !known && !!pay.usual, parts: parts.filter(part => part.amount) };
}

function sortedPayments(payments, settings) {
  const named = p => (settings.names ?? []).find(r => textOf(p).includes(r.match.toLowerCase()))?.name ?? p.name;
  const sorted = payments.map(p => ({ ...p, name: named(p), kind: kindOf(p, settings) }));
  const spent = sorted.filter(p => p.kind === 'spent'), repeats = repeating(spent);
  for (const p of spent) {
    const rule = monthlyRule(p, settings);
    p.monthly = !!rule || (repeats.has(p.name) && !(settings.once ?? []).includes(p.name));
    p.title = rule?.name ?? p.name;
    p.back = rule?.back;
  }
  return sorted;
}

// Every month with a payment, and the current one.
function months(payments, settings, today) {
  const sorted = sortedPayments(payments, settings), now = today.slice(0, 7);
  const monthOf = p => (p.kind === 'salary' ? payMonth(p) : p.date.slice(0, 7));
  const names = [...new Set([...sorted.map(monthOf), now])].sort();
  const regulars = sorted.filter(p => p.monthly);
  return names.map(month => monthView(sorted.filter(p => monthOf(p) === month), month, settings, month === now ? { regulars, today } : null));
}

function monthView(here, month, settings, current) {
  const of = kind => here.filter(p => p.kind === kind);
  const bySize = (a, b) => a.amount - b.amount;
  const grouped = (list, key) => [...Map.groupBy(list, p => p[key])].map(([name, list]) => ({ name, list, amount: sum(list) })).sort(bySize);
  const salary = salaryOf(of('salary'), month, settings.pay), received = of('received').sort((a, b) => bySize(b, a));
  const regular = grouped(of('spent').filter(p => p.monthly), 'title').map(r => ({ ...r, date: r.list.at(-1).date, back: r.list[0].back }));
  const groups = grouped(of('spent').filter(p => !p.monthly), 'category');
  const expected = current ? stillToCome(current.regulars, regular, current.today).sort(bySize) : [];
  const total = { in: cents(salary.total + sum(received)), received: sum(received), monthly: sum(regular), expected: sum(expected),
    once: sum(groups), invested: cents(-sum(of('invested'))) };
  total.left = cents(total.in + total.monthly + total.once);
  return { month, salary, received, regular, expected, groups, total, payments: here.length };
}

function stillToCome(regulars, seen, today) {
  const paid = new Set(seen.map(r => r.name));
  return [...Map.groupBy(regulars, p => p.title)].filter(([name]) => !paid.has(name))
    .map(([, list]) => list.toSorted((a, b) => a.date.localeCompare(b.date)).at(-1))
    .filter(last => (new Date(today) - new Date(last.date)) / DAY_MS <= STOPPED_DAYS)
    .map(last => ({ name: last.title, amount: last.amount, back: last.back, day: Number(last.date.slice(8)) }));
}

// The same settings with one payment's shop moved to the other column.
function moved(settings, p) {
  const once = (settings.once ?? []).filter(name => name !== p.name), rule = monthlyRule(p, settings);
  if (!p.monthly) return { ...settings, once, monthly: [...settings.monthly ?? [], { match: p.name, name: p.name }] };
  return { ...settings, once: [...once, p.name], monthly: (settings.monthly ?? []).filter(r => r !== rule) };
}
