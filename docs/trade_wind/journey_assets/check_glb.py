import json,struct,sys,glob,os
for f in sorted(glob.glob('/Users/julienmattei/Games/bevyNext/bevy-0.20/assets/trade_wind/journey/*.glb')):
    d=open(f,'rb').read()
    n=struct.unpack('<I',d[12:16])[0]; j=json.loads(d[20:20+n])
    tris=0
    for m in j.get('meshes',[]):
        for p in m['primitives']:
            tris+=j['accessors'][p['indices']]['count']//3
    roots=[j['nodes'][i]['name'] for i in j['scenes'][0]['nodes']]
    print(os.path.basename(f),'%dKB'%(len(d)//1024),'tris',tris,'nodes',len(j['nodes']),'roots',roots,'mats',len(j.get('materials',[])),'imgs',len(j.get('images',[])),
          'cams',len(j.get('cameras',[])),'anims',len(j.get('animations',[])),'ext',j.get('extensionsUsed'))
    if '-v' in sys.argv: print('   ',[x['name'] for x in j['nodes']])
