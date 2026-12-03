#!/usr/bin/env python3
"""Compares SNCF Connect and Trenitalia on one leg and names the cheapest train that fits.

    trains-search.py <from> <to> <YYYY-MM-DD> [--after HH:MM] [--before HH:MM] [--arrive-by HH:MM]
    trains-search.py --selftest

Read only, a few requests a run. SNCF prices come with the Carte Avantage Jeune, read through the
anti-bot cookie of the Firefox profile (no account token is sent); Trenitalia's search is public.
Exit 3 when SNCF refused: the table then holds Trenitalia alone.
"""
import argparse
import datetime
import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from zoneinfo import ZoneInfo

PARIS = ZoneInfo('Europe/Paris')
PROFILE = os.path.expanduser('~/Library/Application Support/Firefox/Profiles/77xcox0v.default-release')
UA = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:156.0) Gecko/20100101 Firefox/156.0'
# ponytail: two stations, the only leg asked for so far. A new one needs its Trenitalia id
# (GET .../website/locations/search?name=) and its SNCF place (id and codes, from the site's
# autocomplete: read that call in the site's scripts before making it).
STATIONS = {
    'aix': {'label': 'Aix-en-Provence TGV', 'match': 'aix', 'trenitalia': 870031901, 'sncf': {
        'label': 'Aix-en-Provence TGV', 'id': 'RESARAIL_STA_8731901', 'geolocation': False, 'codes': [
            {'type': 'RESARAIL', 'value': 'FRAIE'}, {'type': 'UIC7', 'value': '8731901'}, {'type': 'UIC8', 'value': '87319012'}]}},
    'paris': {'label': 'Paris Gare de Lyon', 'match': 'gare de lyon', 'trenitalia': 870068600, 'sncf': {
        'label': 'Paris Gare de Lyon', 'id': 'RESARAIL_STA_8768600', 'geolocation': False, 'codes': [
            {'type': 'RESARAIL', 'value': 'FRPLY'}, {'type': 'UIC7', 'value': '8768600'}, {'type': 'UIC8', 'value': '87686006'}]}},
}
# ponytail: 4 SNCF calls a run, about 8 hours of trains. A whole day is two runs with two
# windows; raising the cap means more scripted calls behind his browser's cookie.
MAX_SNCF = 4
MAX_TRENITALIA = 3
# ponytail: the site's build id, sent as is. If SNCF starts answering errors, read the current
# one in a request of the site (header x-app-version).
SNCF_HEADERS = {
    'User-Agent': UA, 'Accept': 'application/json, text/plain, */*',
    'Accept-Language': 'fr-FR,fr;q=0.8,en-US;q=0.5,en;q=0.3', 'Content-Type': 'application/json',
    'Origin': 'https://www.sncf-connect.com', 'Referer': 'https://www.sncf-connect.com/home/search',
    'x-bff-key': 'ah1MPO-izehIHD-QZZ9y88n-kku876', 'x-client-channel': 'web', 'x-client-app-id': 'front-web',
    'virtual-env-name': 'master', 'x-api-env': 'production', 'x-market-locale': 'fr_FR', 'x-app-version': 'a8d0c87f22',
    'x-device-class': 'desktop', 'x-device-os-version': 'Mac OS 10.15', 'x-nav-current-path': '/home/search',
    'Sec-Fetch-Dest': 'empty', 'Sec-Fetch-Mode': 'cors', 'Sec-Fetch-Site': 'same-origin',
}
DAYS = ['lundi', 'mardi', 'mercredi', 'jeudi', 'vendredi', 'samedi', 'dimanche']
MONTHS = ['janvier', 'février', 'mars', 'avril', 'mai', 'juin', 'juillet', 'août', 'septembre', 'octobre', 'novembre', 'décembre']


def fr_date(day):
    return f'{DAYS[day.weekday()]} {day.day} {MONTHS[day.month - 1]}'


def euro(label):
    digits = re.sub(r'[^\d,.]', '', label or '').replace(',', '.')
    return float(digits) if digits else None


def at_station(label, station):
    return station['match'] in re.sub(r'[\s-]+', ' ', label.lower())


def stamp(day, node):
    """A proposal's time is a bare HH:MM; its date label ("Jeu. 15 oct.") says which day."""
    hh, mm = map(int, node['timeLabel'].split(':'))
    dom = re.search(r'\d+', node.get('dateLabel') or '')
    date = next((d for d in (day + datetime.timedelta(days=n) for n in (0, 1, -1, 2)) if dom and d.day == int(dom.group())), day)
    return datetime.datetime.combine(date, datetime.time(hh, mm))


def sncf_rows(answer, day, orig, dest):
    rows = []
    for p in answer['longDistance']['proposals']['proposals']:
        extra = p.get('journeyExtraInfos') or {}
        offers = sorted(
            (euro(o.get('priceLabel')), '/'.join(sorted({sf['fareName'] for tf in o.get('travelersFares', []) for sf in tf.get('segmentFares', []) if sf.get('fareName')})))
            for o in (p.get('secondComfortClassOffers') or {}).get('offers', []) if euro(o.get('priceLabel')) is not None)
        changes = (extra.get('connection') or {}).get('label') or '?'
        kind = (extra.get('segmentIcon') or {}).get('label')
        dep_label = p['departure'].get('originStationLabel', '')
        arr_label = p['arrival'].get('destinationStationLabel', '')
        rows.append({
            'src': 'SNCF', 'dep': stamp(day, p['departure']), 'arr': stamp(day, p['arrival']),
            'train': f'SNCF {kind}' if kind else 'SNCF', 'changes': changes,
            'price': offers[0][0] if offers else None, 'fare': offers[0][1] if offers else '',
            'bookable': (p.get('status') or {}).get('isBookable', True),
            # Empty when the train links the two stations asked for.
            'elsewhere': ' ; '.join(n for n in (
                '' if at_station(dep_label, orig) else f'leaves from {dep_label}',
                '' if at_station(arr_label, dest) else f'arrives at {arr_label}') if n),
        })
    return rows


def sncf_jar(tmp):
    # Firefox locks its database: read a copy, with the -wal that holds its latest writes.
    for f in ('cookies.sqlite', 'cookies.sqlite-wal'):
        if os.path.exists(os.path.join(PROFILE, f)):
            shutil.copy(os.path.join(PROFILE, f), tmp)
    db = sqlite3.connect(os.path.join(tmp, 'cookies.sqlite'))
    rows = [r for r in db.execute(
        "select host, name, value, path, isSecure from moz_cookies "
        "where host in ('www.sncf-connect.com', '.sncf-connect.com') and path = '/'")
        # The account tokens stay out: prices do not need them, and a scripted call must not touch his login.
        if not any(k in r[1] for k in ('account-token', 'x-has-auth-session', 'cms-account'))]
    db.close()
    jar = os.path.join(tmp, 'jar.txt')
    with open(jar, 'w') as out:
        out.write('# Netscape HTTP Cookie File\n')
        for h, n, v, p, s in rows:
            out.write('\t'.join([h, 'TRUE' if h.startswith('.') else 'FALSE', p, 'TRUE' if s else 'FALSE', '0', n, v]) + '\n')
    return jar, {r[1]: r[2] for r in rows}


def sncf_call(jar, cookies, tmp, orig, dest, when):
    traveller = {
        'id': str(uuid.uuid4()), 'customerId': None, 'age': 25, 'dateOfBirth': None, 'typology': 'YOUNG',
        'displayName': 'Voyageur 1', 'firstName': None, 'lastName': None, 'initials': None,
        'withoutSeatAssignment': False, 'hasDisability': False, 'hasWheelchair': False,
        'discountCards': [{'code': 'YOUNG_PASS', 'number': None, 'label': 'Carte Avantage Jeune', 'selected': True, 'storedInAccount': False}]}
    utc = when.replace(tzinfo=PARIS).astimezone(datetime.timezone.utc)
    body = {
        'schedule': {'outward': {'date': utc.strftime('%Y-%m-%dT%H:%M:00.000Z'), 'arrivalAt': False}},
        'mainJourney': {'origin': orig['sncf'], 'destination': dest['sncf']}, 'passengers': [traveller], 'pets': [],
        'itineraryId': str(uuid.uuid4()), 'branch': 'SHOP', 'forceDisplayResults': True, 'trainExpected': True,
        'wishBike': False, 'strictMode': False, 'directJourney': False, 'userNavigation': []}
    body_file, out_file = os.path.join(tmp, 'body.json'), os.path.join(tmp, 'answer.json')
    with open(body_file, 'w') as f:
        json.dump(body, f)
    # curl, not urllib: it is what passed the anti-bot check with this cookie.
    cmd = ['curl', '-s', '--compressed', '-m', '40', '-X', 'POST', '--data-binary', '@' + body_file, '-b', jar, '-c', jar,
           '-o', out_file, '-w', '%{http_code}', 'https://www.sncf-connect.com/bff/api/v1/itineraries']
    for k, v in {**SNCF_HEADERS, 'x-nav-session-id': cookies.get('x-nav-session-id', '')}.items():
        cmd[1:1] = ['-H', f'{k}: {v}']
    code = subprocess.run(cmd, capture_output=True, text=True).stdout
    raw = open(out_file, encoding='utf-8', errors='replace').read() if os.path.exists(out_file) else ''
    if code != '200' or 'captcha-delivery' in raw:
        return f'SNCF refused (HTTP {code}{", captcha" if "captcha-delivery" in raw else ""})'
    try:
        answer = json.loads(raw)
    except ValueError:
        return 'SNCF answered something that is not JSON'
    return answer if 'longDistance' in answer else 'SNCF gave no results: ' + str(answer.get('title') or answer.get('message') or '')[:120]


def sncf(orig, dest, day, after, before):
    tmp = tempfile.mkdtemp()
    try:
        jar, cookies = sncf_jar(tmp)
        if 'datadome' not in cookies:
            return [], 'SNCF refused (no datadome cookie in Firefox)'
        rows, at = [], after
        for n in range(MAX_SNCF):
            if n:
                time.sleep(6)
            answer = sncf_call(jar, cookies, tmp, orig, dest, datetime.datetime.combine(day, at))
            if isinstance(answer, str):
                return rows, answer
            page = sncf_rows(answer, day, orig, dest)
            today = [r for r in page if r['dep'].date() == day]
            rows += today
            if not today or len(today) < len(page):
                return rows, ''
            last = max(r['dep'] for r in today)
            if last.time() >= before or last.time() < at:
                return rows, ''
            at = (last + datetime.timedelta(minutes=1)).time()
        return rows, f'SNCF read up to {at:%H:%M} only ({MAX_SNCF} calls a run): narrow the window'
    finally:
        shutil.rmtree(tmp)


def trenitalia(orig, dest, day, after, before):
    rows, at = [], datetime.datetime.combine(day, after)
    for n in range(MAX_TRENITALIA):
        if n:
            time.sleep(2)
        body = {
            'departureLocationId': orig['trenitalia'], 'arrivalLocationId': dest['trenitalia'],
            'departureTime': at.replace(tzinfo=PARIS).isoformat(timespec='milliseconds'), 'adults': 1, 'children': 0,
            'criteria': {'frecceOnly': False, 'regionalOnly': False, 'intercityOnly': False, 'tourismOnly': False,
                         'noChanges': False, 'order': 'DEPARTURE_DATE', 'offset': 0, 'limit': 10},
            'advancedSearchRequest': {'bestFare': False, 'bikeFilter': False, 'forwardDiscountCodes': []}}
        req = urllib.request.Request(
            'https://www.lefrecce.it/Channels.Website.BFF.WEB/website/ticket/solutions', data=json.dumps(body).encode(),
            headers={'Content-Type': 'application/json', 'Accept': 'application/json', 'Accept-Language': 'fr-FR', 'User-Agent': UA})
        try:
            with urllib.request.urlopen(req, timeout=40) as r:
                solutions = json.load(r).get('solutions', [])
        except (urllib.error.URLError, ValueError) as e:
            return rows, f'Trenitalia failed: {e}'
        local = lambda s: datetime.datetime.fromisoformat(s).astimezone(PARIS).replace(tzinfo=None)
        deps = []
        for s in solutions:
            so = s['solution']
            dep = local(so['departureTime'])
            deps.append(dep)
            trains = so.get('trains') or []
            # The list also holds SNCF trains with connections, unpriced: keep the direct Frecciarossa.
            if len(trains) != 1 or trains[0].get('acronym') != 'FR':
                continue
            offers = sorted(
                (o['price']['amount'], f"{o.get('name') or ''} {o.get('serviceName') or ''}".strip())
                for g in s.get('grids', []) for sv in g.get('services', []) for o in sv.get('offers', [])
                if o.get('price') and o.get('status') == 'SALEABLE')
            rows.append({
                'src': 'Trenitalia', 'dep': dep, 'arr': local(so['arrivalTime']),
                'train': f"Trenitalia Frecciarossa {trains[0].get('name') or ''}".strip(), 'changes': 'Direct',
                'price': (so.get('price') or {}).get('amount'), 'fare': offers[0][1] if offers else '',
                'bookable': so.get('status') == 'SALEABLE', 'elsewhere': ''})
        if not deps or max(deps).date() > day or max(deps).time() >= before or max(deps) < at:
            return rows, ''
        at = max(deps) + datetime.timedelta(minutes=1)
    return rows, ''


def pick(rows, day, after, before, arrive_by=None):
    """The trains of the window in departure order, and the cheapest of them (several on a tie)."""
    seen, kept = set(), []
    for r in sorted(rows, key=lambda r: (r['dep'], r['src'])):
        key = (r['src'], r['dep'], r['arr'], r['train'])
        if key in seen or r['dep'].date() != day or not after <= r['dep'].time() <= before:
            continue
        if arrive_by and r['arr'] > datetime.datetime.combine(day, arrive_by):
            continue
        seen.add(key)
        kept.append(r)
    # A train that uses another station, or has no price to buy, is listed but never "cheapest".
    priced = [r for r in kept if r['price'] is not None and r['bookable'] and not r['elsewhere']]
    low = min((r['price'] for r in priced), default=None)
    return kept, [r for r in priced if r['price'] == low]


def line(r):
    notes = [r['fare'], r['elsewhere']]
    if not r['bookable']:
        notes.append('not bookable')
    elif r['price'] is None:
        notes.append('no 2nd-class price')
    arr = f"{r['arr']:%H:%M}" + ('' if r['arr'].date() == r['dep'].date() else ' +1')
    price = '-' if r['price'] is None else f"{r['price']:g} €"
    return f"{r['dep']:%H:%M}  {arr:<8}  {r['train']:<32}  {r['changes']:<16}  {price:>6}  {' ; '.join(n for n in notes if n)}"


def selftest():
    day = datetime.date(2026, 10, 14)
    t = lambda h, m, plus=0: datetime.datetime.combine(day + datetime.timedelta(days=plus), datetime.time(h, m))
    row = lambda src, dep, arr, price, elsewhere='', bookable=True: {
        'src': src, 'dep': dep, 'arr': arr, 'train': src, 'changes': 'Direct', 'price': price, 'fare': '',
        'bookable': bookable, 'elsewhere': elsewhere}
    rows = [
        row('SNCF', t(17, 52), t(20, 52), 89.0),              # before the window
        row('SNCF', t(18, 30), t(21, 40), 29.0, 'arrives at X'),  # cheaper, but another station
        row('SNCF', t(19, 26), t(22, 32), 43.0),
        row('SNCF', t(19, 26), t(22, 32), 43.0),              # the same train listed twice
        row('Trenitalia', t(19, 40), t(22, 50), 43.0),        # a tie
        row('SNCF', t(20, 3), t(6, 55, 1), 20.0),             # arrives the next morning
        row('SNCF', t(21, 0), t(23, 59), None),               # no price
        row('SNCF', t(21, 30), t(0, 30, 1), 10.0, bookable=False),
        row('SNCF', t(5, 29, 1), t(8, 38, 1), 5.0),           # next day's train
    ]
    late = datetime.time(23, 59)
    kept, best = pick(rows, day, datetime.time(18, 0), late)
    assert [f"{r['dep']:%H:%M}" for r in kept] == ['18:30', '19:26', '19:40', '20:03', '21:00', '21:30'], kept
    assert [(r['src'], r['price']) for r in best] == [('SNCF', 20.0)], best
    kept, best = pick(rows, day, datetime.time(18, 0), late, arrive_by=late)
    assert [(r['src'], r['price']) for r in best] == [('SNCF', 43.0), ('Trenitalia', 43.0)], best
    assert pick([], day, datetime.time(0, 0), late) == ([], [])
    assert fr_date(day) == 'mercredi 14 octobre'
    assert (euro('56 €'), euro('56,50 €'), euro('')) == (56.0, 56.5, None)
    assert stamp(day, {'timeLabel': '00:19', 'dateLabel': 'Jeu. 15 oct.'}) == t(0, 19, 1)
    assert stamp(day, {'timeLabel': '15:18', 'dateLabel': 'Aller : Mer. 14 oct.'}) == t(15, 18)
    assert at_station('Paris - Gare De Lyon - Hall 1 & 2', STATIONS['paris']) and not at_station('Marne-La-Vallee - Chessy', STATIONS['paris'])
    answer = {'longDistance': {'proposals': {'proposals': [{
        'departure': {'originStationLabel': 'Aix-En-Provence TGV', 'timeLabel': '19:26', 'dateLabel': 'Aller : Mer. 14 oct.'},
        'arrival': {'destinationStationLabel': 'Paris - Gare De Lyon - Hall 1 & 2', 'timeLabel': '22:32', 'dateLabel': 'Mer. 14 oct.'},
        'journeyExtraInfos': {'connection': {'label': 'Direct'}, 'segmentIcon': {'label': 'TGV INOUI'}},
        'secondComfortClassOffers': {'offers': [
            {'priceLabel': '61 €', 'travelersFares': []},
            {'priceLabel': '43 €', 'travelersFares': [{'segmentFares': [{'fareName': 'Tarif AVANTAGE JEUNE'}]}]}]}}]}}}
    r = sncf_rows(answer, day, STATIONS['aix'], STATIONS['paris'])[0]
    assert (r['dep'], r['arr'], r['train'], r['price'], r['fare'], r['elsewhere']) == (
        t(19, 26), t(22, 32), 'SNCF TGV INOUI', 43.0, 'Tarif AVANTAGE JEUNE', ''), r
    # The same train read as the opposite leg is at the wrong station on both sides.
    back = sncf_rows(answer, day, STATIONS['paris'], STATIONS['aix'])[0]
    assert back['elsewhere'] == 'leaves from Aix-En-Provence TGV ; arrives at Paris - Gare De Lyon - Hall 1 & 2', back
    print('selftest ok')


def main():
    if sys.argv[1:] == ['--selftest']:
        return selftest()
    hhmm = lambda s: datetime.datetime.strptime(s, '%H:%M').time()
    ap = argparse.ArgumentParser(description=(__doc__ or '').split('\n')[0])
    ap.add_argument('orig', choices=STATIONS)
    ap.add_argument('dest', choices=STATIONS)
    ap.add_argument('date', type=datetime.date.fromisoformat)
    ap.add_argument('--after', type=hhmm, default=datetime.time(5, 0), help='earliest departure (default 05:00)')
    ap.add_argument('--before', type=hhmm, default=datetime.time(23, 59), help='latest departure')
    ap.add_argument('--arrive-by', type=hhmm, help='latest arrival, the same day')
    a = ap.parse_args()
    orig, dest = STATIONS[a.orig], STATIONS[a.dest]

    s_rows, s_note = sncf(orig, dest, a.date, a.after, a.before)
    t_rows, t_note = trenitalia(orig, dest, a.date, a.after, a.before)
    kept, best = pick(s_rows + t_rows, a.date, a.after, a.before, a.arrive_by)

    window = f'departures {a.after:%H:%M}-{a.before:%H:%M}' + (f', arrival by {a.arrive_by:%H:%M}' if a.arrive_by else '')
    print(f"{orig['label']} -> {dest['label']}, {fr_date(a.date)} {a.date.year}, {window}")
    print(f"{'dep':<5}  {'arr':<8}  {'train':<32}  {'changes':<16}  {'price':>6}  notes")
    for r in kept:
        print(line(r))
    if not kept:
        print('(no train in this window)')
    for r in best:
        print(f"cheapest: {r['dep']:%H:%M} -> {r['arr']:%H:%M}  {r['train']}  {r['price']:g} €")
    for note in (s_note, t_note):
        if note:
            print('note:', note)
    query = urllib.parse.quote(f"{orig['label']} {dest['label']} {fr_date(a.date)}")
    print('book SNCF: https://www.sncf-connect.com/app/home/search?userInput=' + query)
    print('book Trenitalia: https://www.trenitalia.com/fr.html')
    return 3 if s_note.startswith('SNCF refused') else 0


if __name__ == '__main__':
    sys.exit(main())
