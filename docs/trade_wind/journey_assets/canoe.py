exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
exec(open(JOB+'/texlib.py').read())
exec(open(JOB+'/human.py').read())
reset()
random.seed(7)
# ------------------------------------------------------------------ materials
wood=mat('canoe_wood',image=tex_wood(512),rough=0.85)
pale=mat('canoe_wood_pale',image=tex_wood(256,seed=5,c0='4d3b2a',c1='7c6648',grey='9a917e'),rough=0.85)
sailm=mat('canoe_sail',image=tex_weave(512,strips=24),rough=0.95)
sennit=mat('canoe_sennit',image=tex_sennit(128),rough=0.9)
thatch=mat('canoe_thatch',image=tex_thatch(512),rough=0.95)
bimg=tex_weave(256,strips=14,seed=9)*np.array([0.60,0.55,0.38],np.float32)
basketm=mat('canoe_basket',image=bimg,rough=0.9)
cgreen=mat('canoe_coconut_green',hexc('7a8440'),0.6)
cbrown=mat('canoe_coconut_brown',hexc('6b4c2e'),0.9)
gourdm=mat('canoe_gourd',hexc('b08a4c'),0.55)
leafm=mat('canoe_leaf',image=tex_leaf(64,128,c0='2c5a1e',c1='5b9034'),rough=0.5)
stalkm=mat('canoe_stalk',hexc('6f8a45'),0.6)
basalt=mat('canoe_stone',image=tex_basalt(256),rough=0.9)
dark=mat('canoe_dark',hexc('2a241c'),0.95)
fruit=mat('canoe_breadfruit',hexc('7f9a3c'),0.7)
MATS=[wood,pale,sailm,sennit,thatch,basketm,cgreen,cbrown,gourdm,leafm,stalkm,basalt,dark,fruit]
WOOD,PALE,SAIL,SEN,THATCH,BASKET,CGREEN,CBROWN,GOURD,LEAF,STALK,STONE,DARK,FRUIT=range(14)
mb=MB()
XC=1.6
# ------------------------------------------------------------------ hulls
HK=[(-8.75,0.03,0.75,1.75),(-8.4,0.09,0.30,1.50),(-7.8,0.17,-0.10,1.18),(-7.0,0.26,-0.34,0.90),(-6.0,0.335,-0.45,0.72),(-4.5,0.41,-0.5,0.62),
    (-2.0,0.45,-0.5,0.6),(2.0,0.45,-0.5,0.6),(4.5,0.40,-0.5,0.62),(6.0,0.31,-0.45,0.67),(7.2,0.185,-0.30,0.76),(8.0,0.105,-0.06,0.86),(8.6,0.05,0.30,0.96),(8.9,0.022,0.60,1.02)]
FW=0.77; STEP=0.022
def hk(y):
    B,zk,zs=spline(HK,[y])[0]
    return min(B,0.45),zk,zs
def xo(B,f): return B*(1-(1-f)**1.5)
def hull_section(xc,y):
    B,zk,zs=hk(y); D=zs-zk
    hol=sstep(-8.6,-7.6,y)*(1-sstep(8.0,8.8,y))
    th=min(0.04,B*0.5)
    fw2=FW-0.035/D
    R=[(xo(B,1)+STEP,zs),(xo(B,FW)+STEP,zk+D*FW-0.035),(xo(B,fw2),zk+D*fw2-0.001),(xo(B,0.55),zk+D*0.55),(xo(B,0.32),zk+D*0.32),(xo(B,0.14),zk+D*0.14),(xo(B,0.04),zk+D*0.04)]
    zik=zs-(D-0.07)*max(hol,0.04)
    def xi(f): return max(xo(B,f)-th,0.004)*(0.3+0.7*hol)
    I=[(xi(0.35),zik+(zs-zik)*0.3),(xi(0.65),zik+(zs-zik)*0.62),(max(xo(B,1)-th,0.006),zs)]
    pts=[V((xc+x,y,z)) for x,z in R]+[V((xc,y,zk))]+[V((xc-x,y,z)) for x,z in R[::-1]]
    pts+=[V((xc-x,y,z)) for x,z in I[::-1]]+[V((xc,y,zik))]+[V((xc+x,y,z)) for x,z in I]
    return pts
YS=list(np.linspace(-8.75,-6,12))+list(np.linspace(-6,6,25))[1:-1]+list(np.linspace(6,8.9,12))
for xc in (-XC,XC):
    rings=[hull_section(xc,y) for y in YS]
    us=[0.0]
    for a,b in zip(rings[20],rings[20][1:]+rings[20][:1]): us.append(us[-1]+(b-a).length/1.2)
    mb.loft(rings,mat=lambda i,j: PALE if j in (0,13) else WOOD,cap0=True,cap1=True,us=us,vs=[y/1.6 for y in YS])
    # high upswept stern
    sp=smooth_path([V((xc,-8.3,1.1)),V((xc,-8.72,1.62)),V((xc,-9.05,2.3)),V((xc,-9.22,3.0)),V((xc,-9.2,3.55)),V((xc,-9.1,3.85))],12)
    sr=spline([(0,0.2,0.075),(0.3,0.16,0.062),(0.7,0.12,0.05),(1,0.07,0.035)],np.linspace(0,1,12))
    mb.tube(sp,[(a,b) for a,b in sr],n=8,mat=WOOD,hint=(0,1,0),cap0=True,round1=True,vtile=1.6,utile=1)
    # slightly raised, projecting bow
    bp=smooth_path([V((xc,8.45,0.86)),V((xc,8.9,0.98)),V((xc,9.25,1.08)),V((xc,9.55,1.2))],7)
    br=spline([(0,0.085,0.07),(0.5,0.065,0.055),(1,0.04,0.03)],np.linspace(0,1,7))
    mb.tube(bp,[(a,b) for a,b in br],n=8,mat=WOOD,hint=(0,0,1),cap0=True,round1=True,vtile=1.6,utile=1)
    # sewn washstrake: sennit stitches along the seam, both sides
    y=-7.7
    while y<7.9:
        B,zk,zs=hk(y); D=zs-zk
        for sg in (-1,1):
            mb.box((xc+sg*(xo(B,FW)+STEP-0.004),y,zk+D*FW-0.035),(0.03,0.028,0.11),mat=SEN,tile=0.2,skip=('-x',) if sg>0 else ('+x',))
        y+=0.34
    # thwarts inside the open parts of the hull
    for y in (-7.3,-4.3,-3.7,3.7,4.3,6.6,7.3):
        B,zk,zs=hk(y)
        mb.box((xc,y,zs-0.1),(2*xo(B,1)-0.02,0.13,0.04),mat=PALE,tile=0.9)
# ------------------------------------------------------------------ crossbeams and lashings
BEAMS=[-6.0,-3.1,-1.05,1.05,3.1,5.6]
def zbeam(y): return hk(y)[2]+0.07
def lash(x,y,z,r=0.082,w=0.05):
    pts=[V((x,y+r*math.cos(a),z+r*math.sin(a))) for a in np.linspace(0,2*pi,9)]
    mb.tube(pts,[(w,0.013)]*9,n=6,mat=SEN,hint=(1,0,0),cap0=False,cap1=False,vtile=0.12,utile=3)
def crossbeam(y,x0=-2.32,x1=2.32,r=0.075,z=None):
    z=zbeam(y) if z is None else z
    n=9
    pts=[V((x0+(x1-x0)*i/(n-1),y+0.012*math.sin(i*1.7+y),z)) for i in range(n)]
    mb.tube(pts,[r*(1+0.06*math.sin(i*2.1+y)) for i in range(n)],n=8,mat=WOOD,hint=(0,0,1),vtile=1.2,utile=1)
    for xc in (-XC,XC):
        if xc<x0-0.5 or xc>x1+0.5: continue
        B=hk(y)[0]
        for sg in (-1,1):
            xg=xc+sg*(xo(B,1)-0.005)
            if x0<xg<x1:
                lash(xg,y,z,r+0.008)
                for dy in (-0.07,0.07):
                    mb.tube([V((xg+sg*0.03,y+dy,z+0.02)),V((xg+sg*0.035,y+dy*0.8,hk(y)[2]-0.2))],0.012,n=4,mat=SEN,cap0=False,cap1=False,vtile=0.1)
for y in BEAMS: crossbeam(y)
ZD=max(zbeam(y) for y in BEAMS[1:5])+0.075+0.036      # deck top
# ------------------------------------------------------------------ deck (middle third)
npl=14
for i in range(npl):
    w=4.2/npl; x=-2.1+w*(i+0.5)
    y0=-3.36+random.uniform(-0.06,0.06); y1=3.36+random.uniform(-0.06,0.06)
    mb.box((x,(y0+y1)/2,ZD-0.018+random.uniform(-0.003,0.003)),(w-0.012,y1-y0,0.036),mat=PALE,tile=0.9,uvoff=(random.random(),random.random()))
# steering platform over the right hull at the stern
ZP=zbeam(-6.0)+0.075+0.036
crossbeam(-4.95,0.98,2.32,0.06,z=ZP-0.036-0.06)
for xg in (XC-hk(-4.95)[0],XC+hk(-4.95)[0]):
    mb.box((xg,-4.95,(hk(-4.95)[2]+ZP-0.036-0.12)/2),(0.14,0.16,ZP-0.036-0.12-hk(-4.95)[2]+0.02),mat=WOOD,tile=0.5)
for i in range(4):
    w=1.2/4; x=1.12+w*(i+0.5)
    mb.box((x,-5.88+random.uniform(-0.03,0.03),ZP-0.018),(w-0.012,1.9,0.036),mat=PALE,tile=0.9,uvoff=(random.random(),random.random()))
# light steering beam right aft, the paddle bears on it
ZSB=hk(-6.85)[2]+0.05
crossbeam(-6.85,-2.1,2.1,0.05,z=ZSB)
# bow platform over the left hull
ZB=zbeam(5.6)+0.075+0.036
crossbeam(4.7,-2.3,-0.98,0.06,z=ZB-0.036-0.06)
for xg in (-XC-hk(4.7)[0],-XC+hk(4.7)[0]):
    mb.box((xg,4.7,(hk(4.7)[2]+ZB-0.036-0.12)/2),(0.14,0.16,ZB-0.036-0.12-hk(4.7)[2]+0.02),mat=WOOD,tile=0.5)
for i in range(4):
    w=1.12/4; x=-2.16+w*(i+0.5)
    mb.box((x,5.42+random.uniform(-0.03,0.03),ZB-0.018),(w-0.012,1.7,0.036),mat=PALE,tile=0.9,uvoff=(random.random(),random.random()))
# ------------------------------------------------------------------ shelter: low arched thatch on bent hoops
SY0,SY1,SW,SH=-2.25,-0.05,1.05,1.22
def arch(th,off=0.0):
    return V(((SW+off)*math.cos(th),0,ZD+(SH+off)*math.sin(th)**0.9))
ysh=[SY0-0.12,(SY0+SY1)/2,SY1+0.12]
for side in (1,-1):
    K=4; prof=[]; vs=[]
    for i in range(K):
        t0=0.10+(pi/2-0.10)*i/K; t1=0.10+(pi/2-0.10)*(i+1)/K+0.02
        for th,off,v in ((max(t0-0.07,0.06),0.075,i*0.25+0.01),(t1,0.0,(i+1)*0.25)):
            p=arch(th,off); prof.append(V((side*p.x,0,p.z))); vs.append(v)
    rings=[[V((p.x,y,p.z-(0.03 if j==1 else 0)+0.02*noise.noise(V((p.x*2,y,p.z*2))))) for j,y in enumerate(ysh)] for p in prof]
    mb.loft(rings,mat=THATCH,closed=False,us=[y/1.6 for y in ysh],vs=vs)
    lin=[arch(th,-0.035) for th in np.linspace(0.06,pi/2,7)]
    mb.loft([[V((side*p.x,y,p.z)) for y in (SY0-0.1,SY1+0.1)] for p in lin],mat=DARK,closed=False,uvconst=(0.5,0.5))
mb.tube([V((0,SY0-0.2,ZD+SH+0.03)),V((0,SY1+0.2,ZD+SH+0.03))],[(0.08,0.12)]*2,n=8,mat=THATCH,vtile=1.6,round0=True,round1=True)
for y in (SY0+0.03,(SY0+SY1)/2,SY1-0.03):
    mb.tube([V((p.x,y,p.z)) for p in [arch(th,-0.06) for th in np.linspace(0.0,pi,11)]],0.028,n=5,mat=PALE,hint=(0,1,0),vtile=0.8)
for sx in (-1,1):
    mb.tube([V((sx*(SW-0.04),SY0-0.15,ZD+0.32)),V((sx*(SW-0.04),SY1+0.15,ZD+0.32))],0.022,n=5,mat=PALE,vtile=0.8)
mb.box((0,(SY0+SY1)/2,ZD+0.012),(1.8,2.0,0.02),mat=SAIL,tile=0.8)      # sleeping mat inside
# ------------------------------------------------------------------ masts and standing rigging
MF=V((0,2.6,ZD)); MA=V((0,-2.75,ZD)); HF=9.0; HA=8.0
def mast(base,h):
    n=10
    pts=[base+V((0.012*math.sin(i*1.3),0.01*math.cos(i*1.1),-0.03+(h+0.03)*i/(n-1))) for i in range(n)]
    pts[-1]=base+V((0,0,h))
    mb.tube(pts,[0.115-0.06*i/(n-1) for i in range(n)],n=10,mat=PALE,hint=(0,1,0),vtile=1.4,utile=1)
    mb.box(base+V((0,0,0.05)),(0.42,0.42,0.1),mat=WOOD,tile=0.6)                      # mast step
    for z,r in ((0.16,0.125),(0.24,0.122),(h-0.3,0.066),(h-0.22,0.064)):
        mb.tube([base+V((0,0,z-0.03)),base+V((0,0,z+0.03))],r,n=10,mat=SEN,cap0=False,cap1=False,vtile=0.12,utile=4)
mast(MF,HF); mast(MA,HA)
def rope(mbx,a,b,r=0.011,sag=0.0,n=1,mat=SEN):
    a=V(a); b=V(b)
    pts=[a+(b-a)*(i/n)+V((0,0,-sag*4*(i/n)*(1-i/n))) for i in range(n+1)]
    mbx.tube(pts,r,n=4,mat=mat,cap0=False,cap1=False,vtile=0.1)
TF=MF+V((0,0,HF-0.26)); TA=MA+V((0,0,HA-0.26))
for sx in (-1,1):
    for y in (3.1,1.05): rope(mb,TF,(sx*2.28,y,zbeam(y)+0.07))
    for y in (-3.1,-1.05): rope(mb,TA,(sx*2.28,y,zbeam(y)+0.07))
    rope(mb,TA,(sx*1.2,-6.0,zbeam(-6.0)+0.07))
rope(mb,TF,TA,sag=0.12,n=6)
# ------------------------------------------------------------------ cargo
def basket(c,r=0.24,h=0.26,fill=None,seed=0):
    rnd=random.Random(seed); c=V(c)
    prof=[(0.72,0.0),(0.9,0.3),(1.0,0.75),(1.03,1.0),(0.93,1.0),(0.88,0.6)]
    rings=[[c+V((r*k*math.cos(2*pi*j/12),r*k*math.sin(2*pi*j/12),h*z)) for j in range(12)] for k,z in prof]
    mb.loft(rings,mat=BASKET,cap0=True,cap1=True,us=[j/12*3 for j in range(13)],vs=[0,0.35,0.8,1.0,1.05,1.4])
    if fill:
        for i in range(6):
            a=i*2*pi/5+rnd.random(); rr=(0.0 if i==5 else r*0.5)
            p=c+V((rr*math.cos(a),rr*math.sin(a),h*(0.72 if i<5 else 0.95)))
            if fill=='coconut': mb.ellipsoid(p,(0.085,0.105,0.085),nu=6,nv=3,mat=CBROWN if rnd.random()<0.6 else CGREEN,M=None)
            elif fill=='breadfruit': mb.ellipsoid(p,(0.095,0.095,0.1),nu=6,nv=3,mat=FRUIT)
            else: mb.ellipsoid(p,(0.07,0.1,0.07),nu=6,nv=3,mat=CBROWN,fn=lambda u:1+0.2*noise.noise(u*3))
def coconuts(c,n=6,seed=0):
    rnd=random.Random(seed); c=V(c)
    for i in range(n):
        a=i*2*pi/(n-1)+rnd.uniform(-0.2,0.2); rr=0.0 if i==n-1 else 0.19
        p=c+V((rr*math.cos(a),rr*math.sin(a),0.1 if i<n-1 else 0.26))
        M=Matrix.Translation(p)@Euler((rnd.uniform(-0.6,0.6),rnd.uniform(-0.6,0.6),rnd.uniform(0,6)),'XYZ').to_matrix().to_4x4()
        mb.ellipsoid((0,0,0),(0.095,0.095,0.125),nu=7,nv=4,mat=CGREEN if rnd.random()<0.55 else CBROWN,M=M)
    pts=[c+V((0.2*math.cos(a),0.2*math.sin(a),0.17+0.02*math.sin(3*a))) for a in np.linspace(0,2*pi,9)]
    mb.tube(pts,0.012,n=4,mat=SEN,cap0=False,cap1=False,vtile=0.1,hint=(0,0,1))
def gourd(c,s=1.0,tilt=(0,0,0)):
    M=Matrix.Translation(V(c))@Euler(tilt,'XYZ').to_matrix().to_4x4()
    prof=[(0.03,0.0),(0.105,0.03),(0.15,0.12),(0.14,0.22),(0.085,0.30),(0.045,0.36),(0.04,0.43),(0.05,0.46)]
    rings=[[V((s*r*math.cos(2*pi*j/10),s*r*math.sin(2*pi*j/10),s*z)) for j in range(10)] for r,z in prof]
    mb.loft(rings,mat=GOURD,cap0=True,cap1=False,M=M,uvconst=(0.5,0.5))
    mb.ellipsoid((0,0,s*0.47),(s*0.035,s*0.035,s*0.03),nu=6,nv=3,mat=WOOD,M=M,uvconst=(0.5,0.5))
    mb.tube([V((0,s*0.045*math.cos(a),s*(0.40+0.0)+0*a)) + V((s*0.045*math.sin(a),0,0)) for a in np.linspace(0,2*pi,7)],0.008,n=3,mat=SEN,M=M,cap0=False,cap1=False,vtile=0.1)
def rolled_mat(c,L=1.5,r=0.12,ang=0.0):
    M=Matrix.Translation(V(c))@Matrix.Rotation(ang,4,'Z')
    pts=[V((0,-L/2+L*i/3,0)) for i in range(4)]
    mb.tube(pts,r,n=10,mat=SAIL,M=M,vtile=0.8,utile=1,hint=(0,0,1))
    for y in (-L*0.3,L*0.3):
        mb.tube([V((0,y-0.012,0)),V((0,y+0.012,0))],r+0.006,n=10,mat=SEN,M=M,cap0=False,cap1=False,vtile=0.1,utile=4)
def breadfruit(c,seed=0,h=0.85):
    rnd=random.Random(seed); c=V(c)
    mb.ellipsoid(c+V((0,0,0.13)),(0.17,0.17,0.15),nu=10,nv=4,mat=BASKET,urange=(0,3),vrange=(0,1))
    top=c+V((rnd.uniform(-0.05,0.05),rnd.uniform(-0.05,0.05),h))
    stem=smooth_path([c+V((0,0,0.2)),c+V((0.02,0.01,h*0.6)),top],5)
    mb.tube(stem,[0.022,0.02,0.017,0.014,0.01],n=5,mat=STALK,uvconst=(0.5,0.5))
    for i in range(7):
        a=i*2.4+rnd.random()*0.5; f=0.45+0.55*i/6
        base=stem[0]+(top-stem[0])*f
        d=V((math.cos(a),math.sin(a),0)); L=rnd.uniform(0.3,0.42)*(0.7+0.3*f)
        droop=rnd.uniform(0.1,0.5)
        side=V((-d.y,d.x,0))
        prev=None
        nst=8
        for j in range(nst+1):
            t=j/nst
            w=L*0.36*math.sin(pi*min(t*1.05,1))**0.7*(0.55+0.45*abs(math.cos(t*pi*3.5)))
            if j==nst: w=0.004
            p=base+d*(0.06+L*t)+V((0,0,0.1*math.sin(t*2)-droop*L*t*t))
            row=[mb.vert(p-side*w+V((0,0,0.02))),mb.vert(p),mb.vert(p+side*w+V((0,0,0.02)))]
            if prev:
                for q in (0,1):
                    mb.face((prev[q],prev[q+1],row[q+1],row[q]),[(q*0.5,(t-1/nst)),((q+1)*0.5,(t-1/nst)),((q+1)*0.5,t),(q*0.5,t)],LEAF)
            prev=row
def taro_pot(c,seed=0):
    c=V(c)
    mb.ellipsoid(c+V((0,0,0.11)),(0.16,0.16,0.13),nu=10,nv=4,mat=BASKET,urange=(0,3),vrange=(0,1))
    taro(mb,c+V((0,0,0.2)),scale=1.0,seed=seed,leaf_mat=LEAF,stalk_mat=STALK,nleaf=5)
def paddle(mbx,top,tip,mat=PALE,blade=0.55,bw=0.085,r=0.018,face=(1,0,0),uvconst=None):
    top=V(top); tip=V(tip); d=tip-top; L=d.length
    pts=[top+d*t for t in (0,1-blade,1-blade*0.8,1-blade*0.45,1-blade*0.15,1.0)]
    rr=[(r,r),(r,r),(0.012,bw*0.7),(0.01,bw),(0.009,bw*0.8),(0.004,bw*0.25)]
    mbx.tube(pts,rr,n=8,mat=mat,hint=face,vtile=0.8,uvconst=uvconst)
    mbx.ellipsoid(top,(r*1.6,r*1.6,r*1.6),nu=6,nv=3,mat=mat,uvconst=uvconst or (0.5,0.5))
basket((1.52,-0.35,ZD),fill='coconut',seed=1); basket((1.6,-1.0,ZD),0.27,0.3,fill='breadfruit',seed=2)
basket((-0.25,1.25,ZD),0.26,0.28,fill='taro',seed=3); basket((0.22,0.75,ZD),0.22,0.24,fill='breadfruit',seed=4)
basket((-1.55,2.9,ZD),0.27,0.3,fill='coconut',seed=5); basket((1.5,3.0,ZD),0.24,0.26,fill='taro',seed=6)
coconuts((0.95,2.95,ZD),6,1); coconuts((-0.95,3.05,ZD),6,2); coconuts((1.62,-1.75,ZD),5,3)
for c,s,tl in (((0.38,2.3,ZD),1.0,(0,0,0)),((0.55,2.62,ZD),0.85,(0,0,1)),((0.3,2.92,ZD),1.1,(0,0,2)),((-1.62,-0.25,ZD),1.0,(0,0,0)),
               ((-1.8,0.12,ZD),0.9,(0,0,1)),((-1.45,0.05,ZD+0.09),0.9,(1.45,0,0.6)),((0.9,-0.3,ZD+0.02),0.8,(0,0,0.3))):
    gourd(c,s,tl)
rolled_mat((-1.3,-1.2,ZD+0.12),1.6,0.12); rolled_mat((-1.56,-1.15,ZD+0.12),1.5,0.115,0.03); rolled_mat((-1.43,-1.25,ZD+0.33),1.45,0.11,-0.04)
rolled_mat((1.25,-1.5,ZD+0.11),1.3,0.11,0.05)
breadfruit((-1.62,1.85,ZD),1); breadfruit((1.68,0.45,ZD),2,0.95); breadfruit((-1.7,-2.35,ZD),3,0.8)
taro_pot((1.2,2.3,ZD),1); taro_pot((-1.25,2.2,ZD),2); taro_pot((1.75,-2.45,ZD),3)
# stone anchor with its coil of rope
stone(mb,(-0.35,3.12,ZD+0.13),(0.4,0.32,0.26),seed=3,nu=8,nv=4,mat=STONE)
for i in range(4):
    r=0.3-i*0.035
    mb.tube([V((0.45+r*math.cos(a),-3.05+r*math.sin(a),ZD+0.02+i*0.022)) for a in np.linspace(0,2*pi,13)],0.016,n=4,mat=SEN,cap0=False,cap1=False,vtile=0.1,hint=(0,0,1))
# spare paddles lying on deck
paddle(mb,(-1.86,0.35,ZD+0.025),(-1.9,1.95,ZD+0.02),face=(0,0,1))
paddle(mb,(-1.72,0.5,ZD+0.045),(-1.8,2.05,ZD+0.03),face=(0,0,1))
root=mb.obj('canoe',MATS,sharp=55)
print('canoe base tris',mb.ntris())
# ------------------------------------------------------------------ sails (crab claw, tip of the claw upward)
def spar_pt(F0,W,Hs,s,side):
    return F0+V((side*W*math.sin(0.62*pi*s)/0.93,0.45*s+0.15*math.sin(pi*s),Hs*s))
def claw_sail(name,mastbase,masth,W,Hs,sheet_to):
    F0=mastbase+V((0,0.25,0.45))
    sm=MB()
    for side in (-1,1):
        n=16
        pts=[spar_pt(F0,W,Hs,i/(n-1),side)+V((0,0.03,0)) for i in range(n)]
        sm.tube(pts,[0.055-0.027*i/(n-1) for i in range(n)],n=6,mat=PALE,hint=(0,1,0),vtile=1.4,utile=1,round1=True)
        for i in range(1,15):      # lacing of the sail to the spar
            s=i/15; p=spar_pt(F0,W,Hs,s,side)+V((0,0.03,0)); p2=spar_pt(F0,W,Hs,s+0.004,side)+V((0,0.03,0))
            r=0.055-0.027*s+0.007
            sm.tube([p,p2],r,n=6,mat=SEN,cap0=False,cap1=False,vtile=0.1,utile=3)
        sm.tube([mastbase+V((0,0,masth-0.26)),spar_pt(F0,W,Hs,0.72,side)],0.011,n=4,mat=SEN,cap0=False,cap1=False,vtile=0.1)   # halyard
        a=spar_pt(F0,W,Hs,0.5,side); b=V(sheet_to[side])
        pts=[a+(b-a)*(i/5)+V((0,0,-0.25*4*(i/5)*(1-i/5))) for i in range(6)]
        sm.tube(pts,0.011,n=4,mat=SEN,cap0=False,cap1=False,vtile=0.1)                                                      # sheet
    nt,ns=10,24
    rows=[]
    for i in range(ns+1):
        row=[]
        for j in range(nt+1):
            t=j/nt
            s=max(i/ns*(1-0.30*math.sin(pi*t)**1.2),0.012+0.0*t)
            L=spar_pt(F0,W,Hs,s,-1); R=spar_pt(F0,W,Hs,s,1)
            p=L+(R-L)*t
            belly=0.16*(R-L).length*math.sin(pi*t)*math.sin(pi*min(s*1.15,1.0))**0.6
            p.y+=belly+0.03
            row.append(p)
        rows.append(row)
    us=None
    idx=[[sm.vert(p) for p in row] for row in rows]
    for i in range(ns):
        for j in range(nt):
            q=[rows[i][j],rows[i][j+1],rows[i+1][j+1],rows[i+1][j]]
            sm.face((idx[i][j],idx[i][j+1],idx[i+1][j+1],idx[i+1][j]),[(p.x/1.25,p.z/1.25) for p in q],SAIL)
    sm.tube([F0+V((0,-0.05,-0.08)),F0+V((0,0.05,0.1))],0.085,n=8,mat=SEN,cap0=False,cap1=False,vtile=0.12,utile=4)        # tack lashing
    sm.tube([F0+V((0,-0.02,0)),mastbase+V((0,0,0.5))],0.02,n=4,mat=SEN,cap0=False,cap1=False,vtile=0.1)
    o=sm.obj(name,MATS,origin=F0,parent=root,sharp=60,recalc=False)
    return F0,sm
HAND3=V((0.93,1.72,ZD+0.50))
F0f,_=claw_sail('sail_fore',MF,HF,2.2,9.0,{1:HAND3,-1:(-2.05,0.5,ZD+0.02)})
F0a,_=claw_sail('sail_aft',MA,HA,2.0,8.1,{1:(1.95,-4.7,hk(-4.7)[2]+0.02),-1:(-1.95,-4.7,hk(-4.7)[2]+0.02)})
empty('perch_mast',MF+V((0,0,HF)),parent=root)
empty('perch_spar_l',spar_pt(F0f,2.2,9.0,1.0,-1)+V((0,0.03,0.03)),parent=root)
empty('perch_spar_r',spar_pt(F0f,2.2,9.0,1.0,1)+V((0,0.03,0.03)),parent=root)
empty('perch_prow',V((-XC,9.55,1.26)),parent=root)
# storm sail: one small triangular scrap, low on the fore mast
st=MB()
T0=MF+V((0,0.2,0.5)); CL_=MF+V((-1.0,0.36,2.42)); CR_=MF+V((1.0,0.36,2.42))
n=6
idx={}
for i in range(n+1):
    for j in range(i+1):
        a=i/n; t=(j/i) if i else 0.5
        p=T0+(CL_-T0)*a+(CR_-CL_)*(a*t)
        p.y+=0.22*math.sin(pi*t)*math.sin(pi*min(a*1.2,1))*a
        idx[(i,j)]=st.vert(p)
uvp=lambda q:(st.v[q][0]/1.25,st.v[q][2]/1.25)
for i in range(n):
    for j in range(i+1):
        f=(idx[(i,j)],idx[(i+1,j)],idx[(i+1,j+1)]); st.face(f,[uvp(q) for q in f],SAIL)
        if j<i:
            f=(idx[(i,j)],idx[(i+1,j+1)],idx[(i,j+1)]); st.face(f,[uvp(q) for q in f],SAIL)
st.tube([CL_+V((-0.12,0,0.01)),MF+V((0,0.34,2.47)),CR_+V((0.12,0,0.01))],0.03,n=6,mat=PALE,hint=(0,1,0),vtile=1.0)
st.tube([MF+V((0,0.34,2.47)),MF+V((0,0,2.75))],0.012,n=4,mat=SEN,cap0=False,cap1=False,vtile=0.1)
st.tube([T0,MF+V((0,0.02,0.55))],0.014,n=4,mat=SEN,cap0=False,cap1=False,vtile=0.1)
for sx,c in ((-1,CL_),(1,CR_)):
    st.tube([c,V((sx*2.0,1.2,ZD+0.02))],0.01,n=4,mat=SEN,cap0=False,cap1=False,vtile=0.1)
storm=st.obj('sail_storm',MATS,origin=MF+V((0,0,1.5)),parent=root,sharp=60,recalc=False)
# ------------------------------------------------------------------ steering paddle
HT_=V((1.15,-5.9,ZP+1.15)); slope=(HT_.z-(ZSB+0.05+0.04))/( -5.9+6.85)
BT=V((0.93,-8.65,HT_.z-slope*(8.65-5.9)))
PIV=HT_+(BT-HT_)*((6.85-5.9)/(8.65-5.9))
sp=MB()
d=BT-HT_
pts=[HT_+d*t for t in (0,0.3,0.6,0.66,0.74,0.86,0.95,1.0)]
rr=[(0.034,0.034),(0.038,0.038),(0.036,0.036),(0.026,0.09),(0.02,0.2),(0.018,0.21),(0.014,0.15),(0.006,0.05)]
sp.tube(pts,rr,n=10,mat=PALE,hint=(1,0,0),vtile=1.2,utile=1)
sp.tube([HT_+V((-0.16,0,0.01)),HT_+V((0.16,0,0.01))],0.024,n=6,mat=PALE,vtile=0.8)
steer=sp.obj('steer',MATS,origin=PIV,parent=root,sharp=55)
mb2=MB()
print('steer pivot',PIV,'dir',d.normalized(),'handle',HT_,'ZD',ZD,'ZP',ZP,'ZB',ZB)
# lashing holding the paddle on the steering beam belongs to the hull
lz=MB()
lz.tube([V((PIV.x-0.07,-6.85+0.07*math.cos(a),ZSB+0.07*math.sin(a))) for a in np.linspace(0,2*pi,9)],[(0.035,0.012)]*9,n=6,mat=SEN,hint=(1,0,0),cap0=False,cap1=False,vtile=0.12,utile=3)
lz.tube([V((PIV.x+0.07,-6.85+0.07*math.cos(a),ZSB+0.07*math.sin(a))) for a in np.linspace(0,2*pi,9)],[(0.035,0.012)]*9,n=6,mat=SEN,hint=(1,0,0),cap0=False,cap1=False,vtile=0.12,utile=3)
# halyard tail that the man at the fore mast holds
CLEAT=V((-0.3,2.15,ZD)); 
lz.tube([TF,CLEAT],0.011,n=4,mat=SEN,cap0=False,cap1=False,vtile=0.1)
bm_=bmesh.new(); 
# merge the extras into the canoe mesh
extra=lz.obj('tmp_extra',MATS,sharp=55)
bpy.ops.object.select_all(action='DESELECT'); extra.select_set(True); root.select_set(True); bpy.context.view_layer.objects.active=root
bpy.ops.object.join()
base_tris=tri_count([o for o in bpy.data.objects])
print('TRIS without crew',base_tris)
# ------------------------------------------------------------------ crew
def crew_mats(skin_hex, cloth_hex, seed, hair_hex='0d0c0c', aged=False, cloth2='7b3f2c'):
    return [mat('skin_'+skin_hex+('a' if aged else ''),image=face_tex(skin_hex,seed,aged=aged),rough=0.6), mat('hair_'+hair_hex,hexc(hair_hex),0.6),
            mat('tapa_'+cloth_hex,hexc(cloth_hex),0.95), mat('hei_leaf',hexc('2f5a22'),0.6), mat('hei_flower',hexc('f1eee2'),0.7),
            mat('paddle_wood',hexc('4a3526'),0.8), mat('tapa_'+cloth2,hexc(cloth2),0.95)]
WHITE,TAN,RED='cdc1a4','b3956a','7b3f2c'
S1,S2,S3='8a5a3c','7d5034','94643f'
def loc_(world,loc,yaw):
    return Matrix.Rotation(-yaw,4,'Z')@(V(world)-V(loc))
def cross_legs(H,extra=None):
    k=H/1.72
    d=dict(pelvis=(0,0,0.095*k),lf=(0.10*k,0.34*k,0.06*k),rf=(-0.08*k,0.40*k,0.05*k),lk=(-1,0.5,0.3),rk=(1,0.5,0.3),lfd=(0.9,0.3,0),rfd=(-0.9,0.3,0),
           lfn=(0,-0.5,0.85),rfn=(0,-0.5,0.85),lh=(-0.23*k,0.30*k,0.21*k),rh=(0.23*k,0.30*k,0.21*k),le=(-1,-0.3,0),re=(1,-0.3,0),flap=False)
    if extra: d.update(extra)
    return d
def sit_edge(H,extra=None):
    k=H/1.72
    d=dict(pelvis=(0,-0.14*k,0.095*k),lf=(-0.11*k,0.33*k,-0.40*k),rf=(0.11*k,0.31*k,-0.42*k),lk=(-0.1,1,0.6),rk=(0.1,1,0.6),lfd=(0,0.45,-0.9),rfd=(0,0.45,-0.9),
           lfn=(0,0.9,0.45),rfn=(0,0.9,0.45),flap=False)
    if extra: d.update(extra)
    return d
crew=[]
# 0 navigator: standing at the stern beside the steering paddle; left hand on its handle, right arm (separate node) hanging
L0=(1.72,-5.72,ZP); Y0=0.0
P=dict(H=1.74,hair='knot',wrap='maro',wreath='leaves',lh=loc_(HT_+V((0.02,0,0.01)),L0,Y0),lgrip=True,le=(-0.6,-1,-0.4),lhd=(0,-0.3,-1),sep_arm='r',look=(0.05,0.12),
       lf=(-0.13,0.06,0.042*1.74),rf=(0.12,-0.04,0.042*1.74),flap2=True)
crew.append(person('crew_0',P,crew_mats(S2,TAN,1),parent=root,loc=L0,yaw=Y0))
# 1 paddler resting on the starboard deck edge, paddle across the thighs, looking forward
L1=(1.98,1.55,ZD); Y1=-pi/2
def pr1(b,info):
    paddle(b,(-0.72,0.20,0.235),(0.78,0.26,0.215),mat=M_WOOD,face=(0,0,1),uvconst=(0.5,0.5))
P=sit_edge(1.73,dict(hair='short',wrap='maro',lh=(-0.24,0.21,0.245),rh=(0.26,0.245,0.235),lgrip=True,rgrip=True,le=(-1,-0.6,-0.2),re=(1,-0.6,-0.2),look=(1.1,0.1),props=pr1,
                     spine=(0,0.1,1)))
crew.append(person('crew_1',P,crew_mats(S1,WHITE,2),parent=root,loc=L1,yaw=Y1))
# 2 paddler on the port deck edge, paddle in the water
L2=(-1.98,-0.95,ZD); Y2=pi/2
def pr2(b,info):
    paddle(b,(0.17,0.30,0.72),(-0.10,0.80,-0.86),mat=M_WOOD,face=(1,0.5,0),uvconst=(0.5,0.5))
P=sit_edge(1.70,dict(hair='knot',wrap='maro',rh=(0.14,0.345,0.58),lh=(-0.005,0.60,-0.10),lgrip=True,rgrip=True,le=(-1,-0.2,0.2),re=(1,-0.4,0.3),look=(-0.5,-0.25),props=pr2,
                     spine=(0,0.3,1),twist=-0.2))
crew.append(person('crew_2',P,crew_mats(S3,RED,3),parent=root,loc=L2,yaw=Y2))
# 3 sail handler sitting cross-legged, holding the sheet of the fore sail, watching the sail
L3=(0.75,1.42,ZD); Y3=0.0
P=cross_legs(1.71,dict(hair='short',wrap='maro_long',rh=loc_(HAND3,L3,Y3),lh=loc_(HAND3+V((-0.1,-0.07,-0.12)),L3,Y3),rgrip=True,lgrip=True,le=(-1,-0.5,-0.3),re=(1,-0.6,-0.3),
                       look=(-0.25,0.65),spine=(0,-0.08,1),ear_flower=True))
crew.append(person('crew_3',P,crew_mats(S1,TAN,4),parent=root,loc=L3,yaw=Y3))
# 4 standing at the fore mast holding a line
L4=(-0.62,2.2,ZD); Y4=-0.75
ha=CLEAT+(TF-CLEAT)*(1.52/(TF.z-CLEAT.z)); hb=CLEAT+(TF-CLEAT)*(1.2/(TF.z-CLEAT.z))
P=dict(H=1.76,hair='knot',wrap='pareu',rh=loc_(ha,L4,Y4),lh=loc_(hb,L4,Y4),rgrip=True,lgrip=True,rhd=(0,0.1,1),lhd=(0,0.1,1),re=(1,-0.5,-0.6),le=(-1,-0.4,-0.6),look=(0.2,0.5),
       lf=(-0.12,0.05,0.042*1.76),rf=(0.13,-0.06,0.042*1.76))
crew.append(person('crew_4',P,crew_mats(S2,WHITE,5,cloth2=WHITE),parent=root,loc=L4,yaw=Y4))
# 5 woman sitting by the shelter with a small child against her
L5=(-0.8,0.62,ZD); Y5=0.35
ch=cross_legs(0.98,dict(child=True,head_scale=1.3,hair='short',wrap='maro',lod=0,look=(-0.3,0.55),girth=1.0,lh=(-0.12,0.2,0.14),rh=(0.12,0.2,0.14)))
cb,chd,_n=person('child',ch,None,make_objects=False)
Mc=Matrix.Translation(V((-0.36,0.16,0.0)))@Matrix.Rotation(-0.35,4,'Z')
P=cross_legs(1.63,dict(female=True,hair='long',wrap='maro_long',chest=True,wreath='flowers',girth=0.95,lh=(-0.50,0.10,0.33),le=(-1,-0.6,0.2),look=(0.55,-0.3),lod=0,
                       extra_person=(cb,chd,Mc)))
crew.append(person('crew_5',P,crew_mats(S1,TAN,6,cloth2=WHITE),parent=root,loc=L5,yaw=Y5))
# 6 older man, sitting, grey hair, looking up
L6=(1.02,0.62,ZD); Y6=-0.2
P=cross_legs(1.67,dict(hair='bun',beard=True,wrap='maro_long',girth=0.93,spine=(0,0.14,1),look=(0.1,0.35)))
crew.append(person('crew_6',P,crew_mats(S2,WHITE,7,hair_hex='9c9a94',aged=True),parent=root,loc=L6,yaw=Y6))
# 7 youth standing at the bow of the left hull, hand shading the eyes, looking ahead
L7=(-1.6,5.5,ZB); Y7=0.0
P=dict(H=1.6,girth=0.92,hair='short',wrap='maro',rh=(0.085,0.175,1.6*0.925),re=(1,0.1,0.25),rhd=(-1,0.2,0.1),rhn=(0,0,1),look=(0.0,0.03),spine=(0,0.07,1),
       lf=(-0.1,0.1,0.042*1.6),rf=(0.11,-0.08,0.042*1.6),wreath='leaves')
crew.append(person('crew_7',P,crew_mats(S3,RED,8),parent=root,loc=L7,yaw=Y7))
# 8 sitting on deck aft, knees drawn up, arms round the knees
L8=(-1.2,-2.85,ZD); Y8=pi-0.5
k8=1.7/1.72
P=dict(H=1.7,hair='short',wrap='maro',pelvis=(0,0,0.095),spine=(0,0.32,1),lf=(-0.11,0.44,0.075),rf=(0.11,0.42,0.075),lk=(-0.1,0.2,1),rk=(0.1,0.2,1),
       lh=(0.04,0.50,0.33),rh=(-0.04,0.52,0.30),le=(-1,0.2,-0.4),re=(1,0.2,-0.4),look=(0.2,0.15),flap=False)
crew.append(person('crew_8',P,crew_mats(S1,WHITE,9),parent=root,loc=L8,yaw=Y8))
# 9 girl sitting cross-legged
L9=(1.3,-2.75,ZD); Y9=0.5
P=cross_legs(1.38,dict(female=True,child=True,head_scale=1.08,hair='long',wrap='maro_long',chest=True,wreath='leaves',girth=0.9,look=(-0.4,0.4),ear_flower=True))
crew.append(person('crew_9',P,crew_mats(S3,RED,10),parent=root,loc=L9,yaw=Y9))
for c in crew:
    print(c.name,'tris',tri_count([c]+list(c.children)),[ch.name for ch in c.children])
export('canoe')
hide=[storm]
preview('canoe',views=((35,18),(90,4)),hide=hide)
preview('canoe_top',views=((20,60),),hide=hide,pts=[V((-2.4,-7,0)),V((2.4,-7,0)),V((-2.4,6.5,0)),V((2.4,6.5,0)),V((0,0,2.2))])
preview('canoe_deck',views=((60,25),(-60,22)),hide=hide,pts=[V((-2.2,-3.4,0.5)),V((2.2,-3.4,0.5)),V((-2.2,3.4,0.5)),V((2.2,3.4,0.5)),V((0,0,2.6))])
preview('canoe_crew',views=((10,12),(-150,14)),hide=hide,pts=[V((-1.5,0.3,ZD)),V((1.6,0.3,ZD)),V((-1.5,1.9,ZD+1.3)),V((1.6,1.9,ZD+1.3))])
preview('canoe_aft',views=((120,14),(-100,10)),hide=hide,pts=[V((-2.1,-3.4,ZD-0.8)),V((2.0,-3.4,ZD)),V((-2.1,-0.2,ZD+1.3)),V((2.0,-0.2,ZD+1.3))])
preview('canoe_stern',views=((140,15),),hide=hide,pts=[V((0.2,-9,-0.3)),V((2.6,-9,3.8)),V((0.2,-4.6,0)),V((2.6,-4.6,2.8))])
preview('canoe_bow',views=((-30,12),),hide=hide,pts=[V((-2.6,4.2,0)),V((-0.6,4.2,2.6)),V((-2.6,9.6,0)),V((-0.6,9.6,2.6))])

for o in (bpy.data.objects['sail_fore'],bpy.data.objects['sail_aft']): o.hide_render=True
preview('canoe_storm',views=((30,10),),pts=[V((-2.3,1,0.5)),V((2.3,1,0.5)),V((-2.3,4,3.6)),V((2.3,4,3.6))])
for o in (bpy.data.objects['sail_fore'],bpy.data.objects['sail_aft']): o.hide_render=False
