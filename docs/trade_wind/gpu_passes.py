# GPU passes of a Metal System Trace export: cost per frame by pass, and the timeline of a median frame
import sys, collections, statistics
import xml.etree.ElementTree as ET
ids={}; rows=[]
def val(e):
    if 'ref' in e.attrib: return ids.get(e.attrib['ref'])
    return (e.attrib.get('fmt'), e.text)
for ev,el in ET.iterparse(sys.argv[1],events=('end',)):
    if el.tag!='row':
        if 'id' in el.attrib: ids[el.attrib['id']]=(el.attrib.get('fmt'),el.text)
        continue
    k=list(el); g=lambda i: val(k[i]) if i<len(k) else None
    s,d,c,l,p=g(0),g(1),g(2),g(6),g(10)
    try: rows.append((int(s[1]),int(d[1]),c[0] if c else '',((l[0] if l else '') or '').split(':')[0].strip()[:58],(p[0] if p else '') or ''))
    except Exception: pass
    el.clear()
rows=sorted(r for r in rows if r[4].startswith('meshlet_forest') or r[4].startswith('env ('))
if not rows: print('no rows'); sys.exit()
# a frame starts at each hardware raster's vertex stage with the main view's label after a long gap: use the upscale pass
marks=[r[0] for r in rows if r[3]=='taa' and r[2]=='Fragment']
gaps=[b-a for a,b in zip(marks,marks[1:])]
frames=max(1,len(gaps)); span=marks[-1]-marks[0]
inside=[r for r in rows if marks[0]<=r[0]<marks[-1]]
busy=0; end=0
for s,d,*_ in inside:
    a=max(s,end); b=s+d
    if b>a: busy+=b-a; end=b
print('frames %d  mean %.1f ms  median %.1f ms  GPU busy %.1f ms a frame'%(frames,span/frames/1e6,statistics.median(gaps)/1e6,busy/frames/1e6))
agg=collections.Counter(); n=collections.Counter()
for s,d,c,l,p in inside: agg[(c,l)]+=d; n[(c,l)]+=1
for (c,l),d in agg.most_common(34): print('%7.2f ms  x%-5.1f %-9s %s'%(d/1e6/frames,n[(c,l)]/frames,c,l))
# timeline of a median frame
med=statistics.median(gaps); i=min(range(len(gaps)),key=lambda j:abs(gaps[j]-med))
a,b=marks[i],marks[i+1]
print('\ntimeline of one median frame (ms from start, length), passes over 0.25 ms')
for s,d,c,l,p in rows:
    if a<=s<b and d>0.25e6: print('%7.2f  +%6.2f  %-9s %s'%((s-a)/1e6,d/1e6,c,l))
