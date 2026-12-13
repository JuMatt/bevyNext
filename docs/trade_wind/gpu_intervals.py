import sys, collections
import xml.etree.ElementTree as ET
path = sys.argv[1]
ids = {}
rows = []
def val(e):
    if 'ref' in e.attrib:
        return ids.get(e.attrib['ref'])
    v = (e.attrib.get('fmt'), e.text)
    if 'id' in e.attrib:
        ids[e.attrib['id']] = v
    return v
for ev, el in ET.iterparse(path, events=('end',)):
    # register every element with an id (nested ones too)
    if el.tag != 'row':
        if 'id' in el.attrib and el.attrib['id'] not in ids:
            ids[el.attrib['id']] = (el.attrib.get('fmt'), el.text)
        continue
    kids = list(el)
    get = lambda i: val(kids[i]) if i < len(kids) else None
    start = get(0); dur = get(1); chan = get(2); frame = get(3); label = get(6)
    proc = get(10)
    try:
        rows.append((int(start[1]), int(dur[1]), chan[0] if chan else '', label[0] if label else '', proc[0] if proc else ''))
    except Exception:
        pass
    el.clear()
rows = [r for r in rows if (r[4] or '').startswith('env (')]
# (the last seconds of the recording: `gpu_intervals.py <export> [seconds]`; a frame has one first pass of the meshlets)
end = max(r[0] for r in rows)
seconds = float(sys.argv[2]) if len(sys.argv) > 2 else 10.0
window = [r for r in rows if r[0] > end - seconds * 1e9]
frames = max(1, sum(1 for r in window if (r[3] or '').startswith('meshlet_first_pass')))
agg = collections.Counter(); count = collections.Counter()
for s, d, c, l, p in window:
    key = (c or '', (l or '').split(':')[0].strip()[:70])
    agg[key] += d; count[key] += 1
busy = 0; last = 0
for s, d, *_ in sorted(window):
    busy += max(0, s + d - max(s, last)); last = max(last, s + d)
print('%d frames in %.0f s, %.1f ms each; GPU busy %.1f ms a frame, all channels %.1f ms' % (frames, seconds, seconds * 1e3 / frames, busy / 1e6 / frames, sum(agg.values()) / 1e6 / frames))
for (c, l), d in agg.most_common(36):
    print('%7.2f ms  x%-5.1f %-9s %s' % (d / 1e6 / frames, count[(c, l)] / frames, c, l))
