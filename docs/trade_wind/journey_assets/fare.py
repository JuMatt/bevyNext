exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
exec(open(JOB+'/texlib.py').read())
reset()
random.seed(5)
thatch=mat('fare_thatch',image=tex_thatch(512),rough=0.95)
under=mat('fare_thatch_under',hexc('3b3528'),0.95)
pole=mat('fare_pole',image=tex_pole(256),rough=0.8)
wood=mat('fare_wood',image=tex_wood(512),rough=0.85)
basalt=mat('fare_basalt',image=tex_basalt(512),rough=0.9)
earth=mat('fare_earth',image=tex_paving(512,22,seed=31,gap='3a3026',gapw=0.2)*0.55+np.array(hexc('6a5a48'),np.float32)*0.45,rough=0.95)
sennit=mat('fare_sennit',image=tex_sennit(128),rough=0.9)
MATS=[thatch,under,pole,wood,basalt,earth,sennit]
A=2.25
def stadium_t(t,r):
    """t in metres from the door centre (0,+r), going towards +x, clockwise seen from above. returns p(x,y), n(x,y)"""
    L=4*A+2*pi*r; t=t%L
    if t<A: return V((t,r,0)),V((0,1,0))
    t-=A
    if t<pi*r:
        a=pi/2-t/r; n=V((math.cos(a),math.sin(a),0)); return V((A,0,0))+n*r,n
    t-=pi*r
    if t<2*A: return V((A-t,-r,0)),V((0,-1,0))
    t-=2*A
    if t<pi*r:
        a=-pi/2-t/r; n=V((math.cos(a),math.sin(a),0)); return V((-A,0,0))+n*r,n
    t-=pi*r
    return V((-A+t,r,0)),V((0,1,0))
def stadium(r,nstr=7,narc=20,z=0.0,jit=0.0):
    """ring of points; same count/order for every r so rings can be lofted"""
    pts=[]
    def add(p): pts.append(V((p.x,p.y,z)))
    for i in range(nstr): add(V((A*i/nstr,r,0)))
    for i in range(narc):
        a=pi/2-pi*i/narc; add(V((A+r*math.cos(a),r*math.sin(a),0)))
    for i in range(2*nstr): add(V((A-2*A*i/(2*nstr),-r,0)))
    for i in range(narc):
        a=-pi/2-pi*i/narc; add(V((-A+r*math.cos(a),r*math.sin(a),0)))
    for i in range(nstr): add(V((-A+A*i/nstr,r,0)))
    return pts
NP=len(stadium(1))
H0=0.3                      # platform height
root=None
mb=MB()
# ---- platform: earth top, stone edging
RP=3.25
mb.loft([stadium(0.02,z=H0+0.02),stadium(1.6,z=H0+0.02),stadium(RP-0.2,z=H0),stadium(RP-0.05,z=H0-0.1),stadium(RP,z=-0.1)],mat=5,
        us=[i/NP*10 for i in range(NP+1)],vs=[0,0.6,1.1,1.2,1.4],cap0=True)
Lp=4*A+2*pi*RP; t=0; i=0
while t<Lp-0.2:
    w=random.uniform(0.36,0.56); p,n=stadium_t(t+w/2,RP)
    ang=math.atan2(n.y,n.x)+pi/2
    stone(mb,p+V((0,0,0.14))+n*random.uniform(-0.03,0.03),(w*1.06,random.uniform(0.36,0.46),random.uniform(0.34,0.42)),seed=i,nu=6,nv=3,mat=4,
          rot=(random.uniform(-0.12,0.12),random.uniform(-0.12,0.12),ang+random.uniform(-0.2,0.2)),uvs=0.5)
    t+=w; i+=1
# ---- walls of upright poles
RW=2.25; WH=1.62
Lw=4*A+2*pi*RW; DOOR=0.62
t=DOOR+0.04; k=0
while t<Lw-DOOR-0.04:
    p,n=stadium_t(t,RW)
    r=random.uniform(0.027,0.034)
    lean=V((random.uniform(-0.012,0.012),random.uniform(-0.012,0.012),0))
    mb.tube([p+V((0,0,H0-0.02)),p+lean+V((0,0,H0+WH+random.uniform(-0.03,0.03)))],r,n=4,mat=2,cap0=False,cap1=False,vtile=1.1,v0=random.random(),phase=random.random())
    t+=r*2+random.uniform(0.004,0.012); k+=1
# lashed rails inside and out
for z,off in ((H0+0.45,0.045),(H0+1.05,0.045),(H0+1.05,-0.045),(H0+0.45,-0.045)):
    pts=[stadium_t(tt,RW+off)[0]+V((0,0,z)) for tt in np.linspace(DOOR,Lw-DOOR,34)]
    mb.tube(pts,0.022,n=3,mat=3,vtile=0.8)
# door posts and lintel
for sx in (-1,1):
    mb.tube([V((sx*(DOOR+0.02),RW,H0-0.02)),V((sx*(DOOR+0.02),RW,H0+WH+0.05))],0.075,n=8,mat=3,vtile=0.8)
mb.tube([V((-DOOR-0.2,RW+0.01,H0+1.52)),V((DOOR+0.2,RW+0.01,H0+1.52))],0.06,n=8,mat=3,vtile=0.8)
# central posts carrying the ridge
for x in (-A,0,A):
    mb.tube([V((x,0,H0)),V((x,0,4.85))],0.1,n=8,mat=3,vtile=0.8,cap0=False)
mb.tube([V((-A-0.1,0,4.8)),V((A+0.1,0,4.8))],0.08,n=6,mat=3,vtile=0.8)
# ---- roof: steep, thick, in overlapping courses of pandanus thatch
ZE=H0+1.42; ZR=5.05; RE=2.95; K=12
def roof_ring(t,lift,seed):
    r=RE*(1-t)**0.92+0.10*t; z=ZE+(ZR-ZE)*(t**0.9)
    base=stadium(r,z=z); out=[]
    cen=stadium(0.001)
    for i,p in enumerate(base):
        q=stadium(r+0.01,z=z)[i]-p; q.z=0
        nrm=(q.normalized()*0.76+V((0,0,0.65))) if q.length>1e-9 else V((0,0,1))
        nz=noise.noise(V((p.x*1.3,p.y*1.3,seed*0.7)))
        out.append(p+nrm*(lift*(1+0.5*nz))+V((0,0,-abs(nz)*0.05 if lift>0 else 0)))
    return out
rings=[];vs=[]
rings.append(roof_ring(0.0,-0.14,0)); vs.append(-0.06)       # underside of the eave
for i in range(K):
    t0=i/K; t1=(i+1)/K
    rings.append(roof_ring(max(t0-0.035,0),0.10,i+1)); vs.append(i*0.25+0.01)
    rings.append(roof_ring(t1,0.0,i+1)); vs.append((i+1)*0.25)
us=[j/NP*8 for j in range(NP+1)]
mb.loft(rings,mat=0,us=us,vs=vs)
# inner lining (dark underside), eave to ridge
inner=[[p+V((0,0,-0.14)) for p in stadium(RE*0.99,z=ZE)],[p for p in stadium(RW+0.1,z=ZE+0.42)],[p for p in stadium(0.12,z=ZR-0.3)]]
mb.loft(inner,mat=1,us=us,vs=[0,0.3,1])
# ridge roll of thatch bound with sennit
mb.tube([V((-A-0.25,0,ZR+0.02)),V((-A,0,ZR+0.06)),V((A,0,ZR+0.06)),V((A+0.25,0,ZR+0.02))],[(0.17,0.2)]*4,n=8,mat=0,vtile=1.5,utile=1,round0=True,round1=True,hint=(0,0,1))
for x in np.linspace(-A,A,9):
    mb.tube([V((x,0.2*math.cos(a),ZR+0.06+0.17*math.sin(a))) for a in np.linspace(-0.6,pi+0.6,9)],0.016,n=4,mat=6,vtile=0.1,hint=(1,0,0),cap0=False,cap1=False)
root=mb.obj('fare',MATS,sharp=100)
export('fare')
preview('fare',views=((30,18),(0,3)))
preview('fare_c',views=((20,6),),pts=[V((-2.5,2.3,0.2)),V((2.5,2.3,0.2)),V((-2.5,3,2.6)),V((2.5,3,2.6))])
