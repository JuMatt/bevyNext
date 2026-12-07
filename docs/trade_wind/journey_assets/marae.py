exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
exec(open(JOB+'/texlib.py').read())
reset()
random.seed(11)
paving=mat('marae_paving',image=tex_paving(1024,14),rough=0.9)
dry=mat('marae_drystone',image=tex_paving(512,8,seed=21,gap='0c0b0a',gapw=0.24),rough=0.95)
basalt=mat('marae_basalt',image=tex_basalt(512),rough=0.9)
coral=mat('marae_coral',image=tex_coral(256),rough=0.9)
MATS=[paving,dry,basalt,coral]
root=empty('marae',(0,0,0))
LX,LY=7.0,11.0
# ---------------- marae_0: paved court floor
mb=MB()
nx,ny=15,23
def fz(x,y):
    edge=min(LX+0.35-abs(x),LY+0.35-abs(y))
    return 0.05+0.03*noise.noise(V((x*0.35,y*0.35,0)))-0.09*(1-min(edge/0.5,1.0))
rings=[]
for j in range(ny+1):
    y=-LY-0.35+(2*LY+0.7)*j/ny
    rings.append([V((-LX-0.35+(2*LX+0.7)*i/nx, y, fz(-LX-0.35+(2*LX+0.7)*i/nx,y))) for i in range(nx+1)])
T=3.2
mb.loft(rings,mat=0,closed=False,us=[(-LX+(2*LX+0.7)*i/nx)/T for i in range(nx+1)],vs=[(-LY+(2*LY+0.7)*j/ny)/T for j in range(ny+1)])
# skirt so the slab is not a floating sheet
per=[rings[0][i] for i in range(nx+1)]+[rings[j][nx] for j in range(1,ny+1)]+[rings[ny][i] for i in range(nx-1,-1,-1)]+[rings[j][0] for j in range(ny-1,0,-1)]
mb.loft([[V((p.x*1.01,p.y*1.01,-0.35)) for p in per],per],mat=0,closed=True,us=[i/4 for i in range(len(per)+1)],vs=[0,0.1])
# raised cobbles for a real silhouette at close range
for i in range(170):
    x=random.uniform(-LX+0.5,LX-0.5); y=random.uniform(-LY+0.5,LY-0.5)
    if y<-6.4 and abs(x)<6.2: continue
    r=random.uniform(0.10,0.17)
    stone(mb,(x,y,fz(x,y)+0.0),(2*r,2*r*random.uniform(0.7,1),r*random.uniform(0.7,1.0)),seed=i,nu=6,nv=2,mat=2,uvs=0.6)
mb.obj('marae_0',MATS,parent=root,sharp=80)
# ---------------- marae_1: enclosing dry-stone wall
mb=MB()
def perim(t):          # rounded rectangle path, t metres along; returns point and outward normal
    R=0.6; sx=LX-R; sy=LY-R
    segs=[('l',V((sx,-sy+0,0)),V((0,1,0)),2*sy),('a',V((sx,sy,0)),0.0,R*pi/2),('l',V((sx,LY,0)),V((-1,0,0)),2*sx),('a',V((-sx,sy,0)),pi/2,R*pi/2),
          ('l',V((-LX,sy,0)),V((0,-1,0)),2*sy),('a',V((-sx,-sy,0)),pi,R*pi/2),('l',V((-sx,-LY,0)),V((1,0,0)),2*sx),('a',V((sx,-sy,0)),1.5*pi,R*pi/2)]
    segs[0]=('l',V((LX,-sy,0)),V((0,1,0)),2*sy)
    tot=sum(s[3] for s in segs); t=t%tot
    for kind,p,d,L in segs:
        if t<=L:
            if kind=='l':
                nrm=V((d.y,-d.x,0)); return p+d*t, nrm
            a=d+t/R; nrm=V((math.cos(a),math.sin(a),0)); return p+nrm*R, nrm
        t-=L
PER=2*(2*(LX-0.6)+2*(LY-0.6))+2*pi*0.6
ns=150
rings=[];
for i in range(ns):
    t=PER*i/ns; p,nr=perim(t)
    def q(off,z):
        pp=p+nr*off+V((0,0,z))
        d=noise.noise_vector(pp*1.7)*0.07
        return pp+V((d.x,d.y,d.z*0.6 if z>0.1 else 0))
    rings.append([q(0.42,-0.2),q(0.44,0.3),q(0.36,0.72),q(0.1,0.80),q(-0.2,0.72),q(-0.3,0.3),q(-0.3,-0.05)])
rings.append(rings[0])
mb.loft(rings,mat=1,closed=False,us=[0,0.3,0.55,0.68,0.82,1.05,1.3],vs=[PER*i/ns/1.6 for i in range(ns+1)])
i=0; t=0.0
while t<PER-0.3:
    w=random.uniform(0.38,0.6); p,nr=perim(t+w/2)
    ang=math.atan2(nr.y,nr.x)+pi/2
    for off in (0.06,):
        stone(mb,p+nr*(off+random.uniform(-0.04,0.04))+V((0,0,0.70+random.uniform(-0.02,0.05))),(w*1.08,random.uniform(0.55,0.68),random.uniform(0.26,0.36)),
              seed=1000+i,nu=6,nv=2,mat=2,rot=(random.uniform(-0.15,0.15),random.uniform(-0.15,0.15),ang+random.uniform(-0.3,0.3)),uvs=0.5); i+=1
    t+=w*0.98
mb.obj('marae_1',MATS,parent=root,sharp=80)
# ---------------- ahu courses
def block(mb,M,w,h,dpt,bulge,mat=2):
    b=min(w,h)*0.12
    rnd=random.random
    def P(x,z,y): return M@V((x,y,z))
    g=[[None]*3 for _ in range(3)]
    for a,xx in enumerate((-w/2+b,0,w/2-b)):
        for c,zz in enumerate((-h/2+b,0,h/2-b)):
            out=bulge*(1.0 if (a==1 and c==1) else (0.6 if (a==1 or c==1) else 0.0))*random.uniform(0.7,1.2)
            g[a][c]=mb.vert(P(xx,zz,out))
    bk=[mb.vert(P(-w/2,-h/2,-dpt)),mb.vert(P(w/2,-h/2,-dpt)),mb.vert(P(w/2,h/2,-dpt)),mb.vert(P(-w/2,h/2,-dpt))]
    u0=rnd(); v0=rnd(); s=0.45
    def uv(x,z,dd=0): return (u0+(x+dd)*s, v0+(z+dd)*s)
    xs=(-w/2+b,0,w/2-b); zs=(-h/2+b,0,h/2-b)
    for a in range(2):
        for c in range(2):
            mb.face((g[a][c],g[a+1][c],g[a+1][c+1],g[a][c+1]),[uv(xs[a],zs[c]),uv(xs[a+1],zs[c]),uv(xs[a+1],zs[c+1]),uv(xs[a],zs[c+1])],mat)
    # sides: bottom, right, top, left
    edges=[([g[0][0],g[1][0],g[2][0]],bk[0],bk[1]),([g[2][0],g[2][1],g[2][2]],bk[1],bk[2]),([g[2][2],g[1][2],g[0][2]],bk[2],bk[3]),([g[0][2],g[0][1],g[0][0]],bk[3],bk[0])]
    for (e0,e1,e2),b0,b1 in edges:
        mb.face((e0,b0,b1,e1),[uv(0,0),uv(0,dpt),uv(w/2,dpt),uv(w/2,0)],mat)
        mb.face((e1,b1,e2),[uv(w/2,0),uv(w/2,dpt),uv(w,0)],mat)
def course(mb,x0,x1,y0,y1,z0,h,top_mat=0,rows=((0.5,0.72,0.07),(0.4,0.42,0.09))):
    # core
    ins=0.22
    mb.box(((x0+x1)/2,(y0+y1)/2,z0+h/2-0.02),(x1-x0-2*ins,y1-y0-2*ins,h-0.04),mat=1,tile=1.6,skip=('-z',))
    # rubble fill top between facing and core
    T=3.2
    rg=[[V((x0+0.2,y0+0.2,z0+h-0.03)),V((x1-0.2,y0+0.2,z0+h-0.03))],[V((x0+0.2,y1-0.2,z0+h-0.03)),V((x1-0.2,y1-0.2,z0+h-0.03))]]
    mb.loft(rg,mat=top_mat,closed=False,us=[x0/T,x1/T],vs=[y0/T,y1/T])
    zz=z0
    tot=sum(r[0] for r in rows)
    for rh,rw,bulge in rows:
        rh=rh*h/tot
        for (ax,ay,bx,by,nx_,ny_) in ((x0,y1,x1,y1,0,1),(x1,y1,x1,y0,1,0),(x1,y0,x0,y0,0,-1),(x0,y0,x0,y1,-1,0)):
            L=math.hypot(bx-ax,by-ay); n=max(1,round(L/rw)); 
            ws=[random.uniform(0.8,1.2) for _ in range(n)]; sm=sum(ws); ws=[w*L/sm for w in ws]
            t=0
            ang=math.atan2(ny_,nx_)-pi/2
            for w in ws:
                cx=ax+(bx-ax)*(t+w/2)/L; cy=ay+(by-ay)*(t+w/2)/L
                M=Matrix.Translation(V((cx-nx_*0.02,cy-ny_*0.02,zz+rh/2)))@Euler((random.uniform(-0.03,0.03),random.uniform(-0.03,0.03),ang+random.uniform(-0.03,0.03)),'XYZ').to_matrix().to_4x4()
                block(mb,M,w-0.025,rh-0.02,0.34,bulge)
                t+=w
        zz+=rh
CS=[(-6,6,-10.6,-6.6,0.0),(-5.5,5.5,-10.15,-7.05,0.9),(-5.0,5.0,-9.7,-7.5,1.8)]
mb=MB(); course(mb,*CS[0],0.9); mb.obj('marae_2',MATS,parent=root)
mb=MB(); course(mb,*CS[1],0.9)
# upright slabs in the court in front of the ahu
def slab(mb,x,y,h,w,th,seed,mat=2,z=None):
    rnd=random.Random(seed)
    M=Matrix.Translation(V((x,y,(fz(x,y) if z is None else z)-0.25)))@Euler((rnd.uniform(-0.1,0.06),rnd.uniform(-0.06,0.06),rnd.uniform(-0.25,0.25)),'XYZ').to_matrix().to_4x4()
    rings=[]; H=h+0.25
    lev=[0,0.3,0.6,0.85,0.97,1.0]
    for t in lev:
        ww=w*(1-0.25*t**2)*(1 if t<0.97 else 0.75); tt=th*(1-0.3*t)*(1 if t<0.97 else 0.6)
        if t==1.0: ww*=0.5; tt*=0.5
        ring=[]
        for k in range(8):
            a=2*pi*k/8+pi/8
            px=ww/2*math.copysign(abs(math.cos(a))**0.5,math.cos(a)); py=tt/2*math.copysign(abs(math.sin(a))**0.6,math.sin(a))
            p=V((px,py,H*t)); d=noise.noise_vector(p*2.5+V((seed*3.1,0,0)))*0.035
            ring.append(p+d)
        rings.append(ring)
    u0=rnd.random()
    mb.loft(rings,mat=mat,cap1=True,M=M,us=[u0+k/8*(w+th)*1.2 for k in range(9)],vs=[t*H*0.6 for t in lev])
sl=[(-4.2,-5.4,0.85,0.5,0.16),(-2.6,-5.6,1.15,0.55,0.18),(-1.1,-5.3,0.7,0.42,0.15),(0.3,-5.6,1.2,0.6,0.2),(1.9,-5.4,0.9,0.5,0.17),(3.4,-5.6,0.65,0.45,0.15),(4.7,-5.3,1.0,0.52,0.17),
    (-3.0,-2.6,0.8,0.5,0.16),(0.0,-1.8,1.05,0.55,0.18),(3.1,-2.7,0.6,0.42,0.14)]
for i,(x,y,h,w,th) in enumerate(sl):
    slab(mb,x,y,h,w,th,i+1)
mb.obj('marae_3',MATS,parent=root)
mb=MB(); course(mb,*CS[2],0.9,top_mat=1)
# coral slabs paving the top course
x0,x1,y0,y1,z0=CS[2]; zt=z0+0.9
ncol=14; nrow=3
for a in range(ncol):
    for b in range(nrow):
        w=(x1-x0)/ncol; d=(y1-y0)/nrow
        M=Matrix.Translation(V((x0+w*(a+0.5),y0+d*(b+0.5),zt+0.03+random.uniform(-0.01,0.02))))@Euler((random.uniform(-0.03,0.03),random.uniform(-0.03,0.03),random.uniform(-0.06,0.06)),'XYZ').to_matrix().to_4x4()
        mb.box((0,0,0),(w*random.uniform(0.86,0.96),d*random.uniform(0.86,0.96),0.09),mat=3,M=M,tile=0.9,uvoff=(random.random(),random.random()),skip=('-z',))
# a few upright coral slabs along the back of the top
for a in range(5):
    xx=x0+1.2+a*(x1-x0-2.4)/4
    slab(mb,xx,y0+0.4,random.uniform(0.5,0.8),random.uniform(0.5,0.7),0.11,50+a,mat=3,z=zt+0.05)
mb.obj('marae_4',MATS,parent=root)
export('marae')
preview('marae',views=((205,28),(175,8)))
pts=[V((-7,-11,0)),V((7,-11,0)),V((7,-5,0)),V((-7,-5,0)),V((0,-8,2.9))]
preview('marae_c',views=((215,12),),pts=pts)
