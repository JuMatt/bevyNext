exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
exec(open(JOB+'/texlib.py').read())
reset()
rnd=random.Random(21)
bark=mat('tree_bark',image=tex_bark(512),rough=0.9)
leafm=mat('tree_leaf',image=tex_leaf(64,128,seed=4,c0='1f4a17',c1='44772a'),rough=0.45)
mass=mat('tree_leaf_mass',hexc('1c3a16'),0.8)
MATS=[bark,leafm,mass]
mb=MB(); lb=MB(); bl=MB(); TW=[0]
UP=V((0,0,1))
def clear(p):       # keep foliage away from the bare nest branch
    return p.y>0.9 and abs(p.x)<1.9 and 3.7<p.z<6.4
def leaf(q,d,size):
    d=d.normalized(); side=d.cross(UP)
    if side.length<1e-3: side=V((1,0,0))
    side.normalize(); nrm=side.cross(d)
    roll=rnd.uniform(-0.6,0.6); side=(side*math.cos(roll)+nrm*math.sin(roll)).normalized(); nrm=side.cross(d)
    L=size*rnd.uniform(0.8,1.2); W=L*0.5; f=0.12*L
    q=q+d*0.03
    pts=[(0,0,0),(0.5,0.42,f),(0,1.0,-0.1*L),(-0.5,0.42,f)]
    idx=[lb.vert(q+side*(x*W)+d*(y*L)+nrm*z) for x,y,z in pts]
    uv=[(0.5+x*0.95,0.04+y*0.92) for x,y,z in pts]
    for a,b in ((1,2),(2,3)):
        lb.face((idx[0],idx[a],idx[b]),[uv[0],uv[a],uv[b]],1)
def perp(d,az):
    a=d.orthogonal().normalized(); b=d.cross(a)
    return a*math.cos(az)+b*math.sin(az)
NL=[0]
def foliage(path):
    n=len(path)
    for i in range(1,n):
        a=path[i-1]; b=path[i]; t=(b-a).normalized()
        for k in range(4):
            q=a+(b-a)*((k+rnd.random())/4)
            if clear(q): continue
            az0=rnd.uniform(0,6.28)
            for m in range(5):
                r=perp(t,az0+m*pi*0.4+rnd.uniform(-0.3,0.3))
                dd=(t*rnd.uniform(0.3,0.8)+r+UP*rnd.uniform(-0.25,0.3))
                leaf(q+r*rnd.uniform(0,0.25),dd,0.34); NL[0]+=1
    q=path[-1]; t=(path[-1]-path[-2]).normalized()
    if not clear(q):
        for m in range(14):
            r=perp(t,m*2*pi/12*2+rnd.uniform(-0.3,0.3))
            leaf(q,(t*rnd.uniform(0.4,1.3)+r*rnd.uniform(0.5,1.0)+UP*rnd.uniform(-0.1,0.2)),0.36); NL[0]+=1
MAXD=3
def grow(p,d,L,r,depth,sides):
    nseg=max(3,5-depth)
    pts=[p.copy()]; dd=d.normalized()
    for i in range(nseg):
        j=noise.noise_vector(p*0.9+V((depth*5.1,i*1.7,rnd.random()*9)))
        trop=0.10 if depth<2 else 0.02
        dd=(dd+j*0.28+UP*trop).normalized()
        if depth>=2 and dd.z<-0.05: dd.z=0.05; dd.normalize()
        p=p+dd*(L/nseg); pts.append(p.copy())
    taper=0.66
    radii=[r*(1-(1-taper)*i/nseg) for i in range(nseg+1)]
    if depth==MAXD: radii[-1]=r*0.35
    mb.tube(pts,radii,n=sides,mat=0,cap0=False,cap1=(depth==MAXD),vtile=1.4,utile=max(1,round(2*pi*r/0.7)))
    if depth==MAXD:
        if not clear(pts[-1]):
            foliage(pts)
            TW[0]+=1
            if False:
                c=pts[-1]*0.65+pts[-2]*0.35; t=(pts[-1]-pts[-2]).normalized()
                q=t.rotation_difference(V((0,0,1))).inverted() if False else V((0,0,1)).rotation_difference(t)
                M=Matrix.Translation(c)@q.to_matrix().to_4x4()
                off=V((rnd.uniform(0,9),rnd.uniform(0,9),rnd.uniform(0,9)))
                bl.ellipsoid((0,0,0),(0.42,0.42,0.6),nu=6,nv=3,mat=2,M=M,fn=lambda u:1+0.3*noise.noise(u*1.5+off),uvconst=(0.2,0.5))
        return
    nch=3 if depth<2 else rnd.choice((2,3))
    az0=rnd.uniform(0,6.28)
    for k in range(nch):
        spread=rnd.uniform(0.45,0.8)
        cd=(dd*math.cos(spread)+perp(dd,az0+k*2*pi/nch+rnd.uniform(-0.4,0.4))*math.sin(spread)).normalized()
        if depth>=1 and cd.z<0.0: cd.z=abs(cd.z)*0.3; cd.normalize()
        grow(pts[-1]-dd*r*0.3,cd,L*rnd.uniform(0.64,0.8),r*taper*(0.8 if nch==3 else 0.86),depth+1,max(4,sides-2))
    if depth<=1:     # a side branch part-way along
        i=nseg//2; t=(pts[i+1]-pts[i]).normalized()
        cd=(t*0.5+perp(t,rnd.uniform(0,6.28))*0.8+UP*0.25).normalized()
        grow(pts[i],cd,L*0.55,radii[i]*0.5,min(depth+2,MAXD),4 if depth>0 else 5)
# trunk: thick, grey, a little buttressed
tp=[V((0,0,-0.3)),V((0,0,0.0)),V((0.02,0.01,0.25)),V((0.04,0.0,0.7)),V((0.05,-0.03,1.4)),V((0.02,-0.05,2.1)),V((0.0,-0.04,2.7))]
tr=[0.98,0.86,0.70,0.60,0.55,0.53,0.52]
idx=mb.tube(tp,tr,n=14,mat=0,cap0=False,cap1=True,vtile=1.4,utile=3)
for i,ring in enumerate(idx[:4]):
    for j,vi in enumerate(ring):
        p=V(mb.v[vi]); c=tp[i]; a=2*pi*j/14
        k=1+(0.16,0.14,0.08,0.03)[i]*math.cos(5*a+1.0)
        mb.v[vi]=(c.x+(p.x-c.x)*k,c.y+(p.y-c.y)*k,p.z)
top=tp[-1]
for az,el,L,r in ((150,48,2.55,0.27),(232,55,2.7,0.28),(305,46,2.5,0.26),(18,56,2.6,0.27),(95,82,2.55,0.25)):
    a=math.radians(az); e=math.radians(el)
    d=V((math.cos(a)*math.cos(e),math.sin(a)*math.cos(e),math.sin(e)))
    grow(top-V((0,0,0.45))+V((d.x,d.y,0))*0.22,d,L,r,0,8)
# the long, nearly horizontal, bare nest branch reaching out to the front (+Y)
bp=[V((0.0,0.05,4.25)),V((0.02,0.6,4.72)),V((0.06,1.5,4.95)),V((-0.04,2.5,5.03)),V((0.05,3.4,5.0)),V((0.0,4.3,5.04)),V((0.04,4.9,5.12))]
# it springs from the limb that rises almost straight up (az 95): make a short connecting crotch from the trunk top
bpath=smooth_path([V((0.02,-0.04,2.5)),V((0.0,-0.02,3.3)),V((0.0,0.02,3.9))]+bp,9)
d=[0.0]
for a,b in zip(bpath,bpath[1:]): d.append(d[-1]+(b-a).length)
keys=[(d[i],*bpath[i]) for i in range(len(bpath))]
Ltot=d[-1]
bare_len=Ltot-d[2]                     # horizontal part measured from where it leaves the trunk line
s_nest=d[2]+bare_len*0.68
ss=sorted(set([round(x,4) for x in list(np.arange(0,Ltot,0.16))+[Ltot]+list(np.arange(s_nest-0.12,s_nest+0.121,0.024))]))
pts=[V(p) for p in spline(keys,ss)]
def brad(s):
    return float(np.interp(s,[0,d[2],d[2]+0.8,d[2]+bare_len*0.5,d[2]+bare_len*0.68,Ltot-0.5,Ltot],[0.3,0.2,0.115,0.07,0.052,0.040,0.03]))
NS=10
idx=mb.tube(pts,[brad(s) for s in ss],n=NS,mat=0,cap0=False,cap1=True,vtile=1.4,utile=1,round1=True,hint=(0,0,1))
nest=None
for i,s in enumerate(ss):
    ds=s-s_nest
    if abs(ds)<0.2:
        c=pts[i]
        for vi in idx[i]:
            p=V(mb.v[vi]); r=p-c
            sw=1+0.22*math.exp(-(ds/0.07)**2)                    # knot swelling
            r=r*sw
            topness=max(r.normalized().z,0)**2
            r.z-=0.014*math.exp(-(ds/0.035)**2)*topness*sw      # shallow hollow on the top
            mb.v[vi]=tuple(c+r)
        if abs(ds)<1e-3 or (nest is None and ds>=0):
            nest=V((c.x,c.y,max(V(mb.v[vi]).z for vi in idx[i])))
# two short dead twig stubs on the bare branch
for s_,az,l in ((d[2]+bare_len*0.35,0.5,0.22),(d[2]+bare_len*0.86,2.4,0.16)):
    c=V(spline(keys,[s_])[0]); dd=V((math.cos(az),0.4,abs(math.sin(az))*0.8)).normalized()
    mb.tube([c,c+dd*l*0.6,c+dd*l+V((0,0.02,0.02))],[0.022,0.014,0.007],n=5,mat=0,cap0=False,cap1=True)
print('leaves',NL[0],'wood tris',mb.ntris(),'leaf tris',lb.ntris(),'nest',nest, 'branch tip',pts[-1], 'r at nest',brad(s_nest))
mb.merge(lb); mb.merge(bl)
root=mb.obj('nest_tree',MATS,sharp=70)
empty('nest_spot',nest,parent=root,size=0.05)
export('nest_tree')
preview('nest_tree',views=((60,10),(90,2)))
preview('nest_tree_c',views=((75,25),),pts=[nest+V((-0.5,-0.9,-0.3)),nest+V((0.5,0.9,0.4))])
