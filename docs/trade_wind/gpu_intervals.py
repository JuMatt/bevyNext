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
end = max(r[0] for r in rows)
window = [r for r in rows if r[0] > end - 10e9]
frames = 10.0
agg = collections.Counter()
for s, d, c, l, p in window:
    key = (c or '', (l or '').split(':')[0].strip()[:70])
    agg[key] += d
total = sum(agg.values())
print('rows', len(rows), 'window', len(window), 'GPU ms per second (all channels):', total / 1e6 / frames)
for (c, l), d in agg.most_common(30):
    print('%8.2f ms/s  %-9s %s' % (d / 1e6 / frames, c, l))
