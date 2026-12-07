exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
exec(open(JOB+'/texlib.py').read())
reset()
random.seed(8)
basalt=mat('terrace_basalt',image=tex_basalt(512),rough=0.9)
dry=mat('terrace_drystone',image=tex_paving(512,8,seed=21,gap='0c0b0a',gapw=0.24),rough=0.95)
soil=mat('terrace_soil',image=tex_soil(256),rough=0.4)
leaf=mat('terrace_taro_leaf',image=tex_leaf(64,128,c0='2c5a1e',c1='5b9034'),rough=0.5)
stalk=mat('terrace_taro_stalk',hexc('7d9a4e'),0.6)
MATS=[basalt,dry,soil,leaf,stalk]
R=14.0; PH=0.5; YC=1.8-R; HW=0.6
def wall(phi,off=0.0):
    return V(((R+off)*math.sin(phi),YC+(R+off)*math.cos(phi),0))
def rear(phi):
    e=wall(phi,-0.5); t=math.cos(phi/PH*pi/2)
    return V((e.x*0.985, e.y-3.6*t**0.8-0.15, 0))
mb=MB()
# bed of wet soil
NC=28; NRW=6
rings=[]
for j in range(NRW+1):
    row=[]
    for i in range(NC+1):
        phi=-PH+2*PH*i/NC
        a=wall(phi,-0.38); b=rear(phi); p=a+(b-a)*(j/NRW)
        p.z=HW-0.07+0.025*noise.noise(V((p.x*0.8,p.y*0.8,3)))
        row.append(p)
    rings.append(row)
mb.loft(rings,mat=2,closed=False,us=[i/NC*10 for i in range(NC+1)],vs=[j/NRW*3 for j in range(NRW+1)])
# rear bank and wall backing (closing the volume)
back=[[V((p.x,p.y,p.z)) for p in rings[NRW]],[V((p.x,p.y-0.5,-0.3)) for p in rings[NRW]]]
mb.loft(back,mat=2,closed=False,us=[i/NC*10 for i in range(NC+1)],vs=[0,0.5])
front=[[wall(-PH+2*PH*i/NC,0.02)+V((0,0,-0.25)) for i in range(NC+1)],[wall(-PH+2*PH*i/NC,-0.06)+V((0,0,HW-0.05)) for i in range(NC+1)],
       [V((rings[0][i].x,rings[0][i].y,rings[0][i].z)) for i in range(NC+1)]]
mb.loft(front,mat=1,closed=False,us=[i/NC*9 for i in range(NC+1)],vs=[0,0.55,0.8])
# dry-stone facing: two courses plus capstones
arc=2*PH*R
k=0
for row,(z,hh,dep) in enumerate(((0.13,0.34,0.42),(0.40,0.28,0.38),(0.60,0.2,0.46))):
    t=random.uniform(0,0.2)
    while t<arc:
        w=random.uniform(0.34,0.56) if row<2 else random.uniform(0.3,0.48)
        phi=-PH+(t+w/2)/R
        if phi>PH: break
        p=wall(phi,0.12-row*0.05+random.uniform(-0.03,0.03) - (0.2 if row==2 else 0)); 
        stone(mb,p+V((0,0,z+random.uniform(-0.02,0.02))),(w*1.08,dep,hh*random.uniform(0.95,1.2)),seed=k,nu=6,nv=3,mat=0,
              rot=(random.uniform(-0.12,0.12),random.uniform(-0.12,0.12),-phi+random.uniform(-0.25,0.25)),uvs=0.5); k+=1
        t+=w
# rows of young taro
k=0
for j,fr in enumerate((0.13,0.36,0.6,0.84)):
    n=34
    last=None
    for i in range(1,n):
        phi=-PH+2*PH*i/n
        a=wall(phi,-0.38); b=rear(phi)
        if (b-a).length<1.2+j*0.75: continue
        p=a+(b-a).normalized()*(0.45+j*0.78)
        if last is not None and (p-last).length<0.6: continue
        last=p.copy()
        p.z=HW-0.07+0.025*noise.noise(V((p.x*0.8,p.y*0.8,3)))
        taro(mb,p+V((random.uniform(-0.06,0.06),random.uniform(-0.06,0.06),0)),scale=random.uniform(0.9,1.15),seed=k,leaf_mat=3,stalk_mat=4,nleaf=random.choice((3,4,4))); k+=1
print('plants',k)
mb.obj('terrace',MATS,sharp=80)
export('terrace')
preview('terrace',views=((25,28),(0,6)))
preview('terrace_c',views=((15,14),),pts=[V((-1.5,2,0)),V((1.5,2,0)),V((-1.5,0,1.2)),V((1.5,0,1.2))])
