"""Summarise a victory run's log: frame rate, frame times, 1% low, where the
frame goes, and (since the Dec 6 memory line) VRAM, RAM and processor time.

    python scripts/analyze-run.py <log> [min_draws]

`min_draws` (default 100) splits gameplay from menu/loading: a frame line
with fewer draws is not a gameplay sample. The memory and card-busy lines
are logged every few seconds; each is attached to the frame samples after
it, so the gameplay summary reports the memory the gameplay actually ran in.
"""

import collections
import datetime
import re
import statistics
import sys

path = sys.argv[1]
min_draws = int(sys.argv[2]) if len(sys.argv) > 2 else 100
ansi = re.compile(r'\x1b\[[0-9;]*m')
pat = re.compile(
    r'(?P<t>\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+Z).*?'
    r'(?P<fps>\d+(?:\.\d+)?) fps, (?P<ms>\d+(?:\.\d+)?) ms/frame '
    r'\((?P<prep>\d+(?:\.\d+)?) preparing: copies (?P<cm>\d+(?:\.\d+)?) ms (?P<cMB>\d+(?:\.\d+)?) MB, '
    r'textures (?P<tm>\d+(?:\.\d+)?) ms (?P<tMB>\d+(?:\.\d+)?) MB; '
    r'(?P<gpu>\d+(?:\.\d+)?) on the GPU; (?P<back>\d+(?:\.\d+)?) copying back (?P<bMB>\d+(?:\.\d+)?) MB\), '
    r'(?P<draws>\d+) draws/frame, dropped (?P<drop>\d+)')
wait = re.compile(r'(\d+) waiting')
room = re.compile(r"the texture queue's room: (\d+) MB in use.*?against a line of (\d+) MB")
# The Dec 6 release memory line (crates/victory-gpu/src/memstat.rs).
mem = re.compile(
    r'memory: the card (?P<used>\d+) MB in use of a budget of (?P<budget>\d+) MB '
    r'\((?P<shared_used>\d+) MB of the PC\'s shared memory in use of (?P<shared_budget>\d+) MB\); '
    r'the process (?P<private>\d+) MB private, (?P<working>\d+) MB in memory, '
    r'(?P<cpu>\d+) % of one core; the PC has (?P<free>\d+) MB free and '
    r'(?P<commit>\d+) MB left to commit')
# The card's clock line (host.rs), once a second while playing.
busy = re.compile(r'the card about (\d+)% busy by this count')
# The Dec 9 write-combined line (host.rs): MB a frame read by movntdqa.
stream = re.compile(r'title memory read per frame by 16-byte non-temporal loads: (\d+(?:\.\d+)?) MB')

rows = []
last_room = None
last_memory = None
last_busy = None
last_stream = None
for line in open(path, 'r', encoding='utf-8', errors='replace'):
    line = ansi.sub('', line)
    b = busy.search(line)
    if b:
        last_busy = int(b.group(1))
    m = pat.search(line)
    if not m:
        r = room.search(line)
        if r:
            last_room = (int(r.group(1)), int(r.group(2)))
        mm = mem.search(line)
        if mm:
            last_memory = {k: int(v) for k, v in mm.groupdict().items()}
        ss = stream.search(line)
        if ss:
            last_stream = float(ss.group(1))
        continue
    w = wait.search(line)
    rows.append(dict(
        t=datetime.datetime.strptime(m.group('t'), '%Y-%m-%dT%H:%M:%S.%fZ'),
        fps=float(m.group('fps')), ms=float(m.group('ms')), prep=float(m.group('prep')),
        cm=float(m.group('cm')), cmb=float(m.group('cMB')), tm=float(m.group('tm')), tmb=float(m.group('tMB')),
        gpu=float(m.group('gpu')), back=float(m.group('back')), bmb=float(m.group('bMB')),
        draws=int(m.group('draws')), drop=int(m.group('drop')), wait=int(w.group(1)) if w else -1,
        memory=last_memory, busy=last_busy, stream=last_stream))


def stats(name, a):
    if not a:
        print(f'{name}: no samples')
        return
    f = sorted(x['fps'] for x in a)
    ms = sorted(x['ms'] for x in a)
    n = len(f)
    low = sum(f[:max(1, (n + 99) // 100)]) / max(1, (n + 99) // 100)
    pct = lambda s, p: s[min(len(s) - 1, int(len(s) * p))]
    print(f"{name}: n={n} avg={statistics.fmean(f):.2f} median={statistics.median(f):.2f} "
          f"p5={pct(f,0.05):.2f} low1={low:.2f} best={f[-1]:.2f} | "
          f"ms avg={statistics.fmean(ms):.1f} p95={pct(ms,0.95):.1f} p99={pct(ms,0.99):.1f} max={ms[-1]:.1f} | "
          f"prep={statistics.fmean(x['prep'] for x in a):.1f} copy={statistics.fmean(x['cm'] for x in a):.1f}ms/"
          f"{statistics.fmean(x['cmb'] for x in a):.1f}MB tex={statistics.fmean(x['tm'] for x in a):.1f}ms/"
          f"{statistics.fmean(x['tmb'] for x in a):.1f}MB gpu={statistics.fmean(x['gpu'] for x in a):.1f}ms "
          f"back={statistics.fmean(x['back'] for x in a):.1f}ms draws={statistics.fmean(x['draws'] for x in a):.0f} "
          f"wait={a[-1]['wait']}")
    st = [x['stream'] for x in a if x['stream'] is not None]
    if st:
        print(f"{name} MOVNTDQA: {statistics.fmean(st):.1f} MB/frame avg read by the streaming copy "
              f"({min(st):.1f}-{max(st):.1f})")


def resources(name, a):
    m = [x['memory'] for x in a if x['memory']]
    if m:
        used = [x['used'] for x in m]
        budget = [x['budget'] for x in m]
        shared = [x['shared_used'] for x in m]
        private = [x['private'] for x in m]
        working = [x['working'] for x in m]
        cpu = [x['cpu'] for x in m]
        free = [x['free'] for x in m]
        commit = [x['commit'] for x in m]
        print(f"{name} MEMORY ({len(m)} lines): VRAM {statistics.fmean(used):.0f} MB avg "
              f"({min(used)}-{max(used)}), budget {min(budget)}-{max(budget)} MB; "
              f"shared with the card {max(shared)} MB peak; process {statistics.fmean(private):.0f} MB "
              f"private ({max(private)} peak), {statistics.fmean(working):.0f} MB in memory; "
              f"CPU {statistics.fmean(cpu):.0f}% of one core ({max(cpu)} peak); "
              f"PC {min(free)} MB free, {min(commit)} MB left to commit at the lowest")
    b = [x['busy'] for x in a if x['busy'] is not None]
    if b:
        print(f"{name} CARD: {statistics.fmean(b):.0f}% busy on average by its clock "
              f"({min(b)}-{max(b)}%)")


print('Log:', path)
stats('ALL', rows)
play = [x for x in rows if x['draws'] >= min_draws]
stats(f'GAMEPLAY (draws>={min_draws})', play)
resources(f'GAMEPLAY (draws>={min_draws})', play)
bands = collections.Counter()
for x in rows:
    d = x['draws']
    bands['<50' if d < 50 else '50-499' if d < 500 else '500-1999' if d < 2000 else '2000+'] += 1
print('draw bands:', dict(bands))
mins = collections.OrderedDict()
for x in rows:
    mins.setdefault(x['t'].strftime('%H:%M'), []).append(x)
print('per-minute median(first 20):')
for k, g in list(mins.items())[:20]:
    f = [x['fps'] for x in g]
    print(f"  {k} n={len(g):3d} median={statistics.median(f):5.1f} avg={statistics.fmean(f):5.1f} "
          f"draws~{statistics.fmean(x['draws'] for x in g):6.0f} wait={g[-1]['wait']}")
if last_room:
    print(f'final texture room: {last_room[0]} MB in use vs {last_room[1]} MB line')
if rows:
    print('first/last sample:', rows[0]['t'], rows[-1]['t'], '| last fps/draws:', rows[-1]['fps'], rows[-1]['draws'])
