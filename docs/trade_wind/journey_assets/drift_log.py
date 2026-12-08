exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
exec(open(JOB+'/texlib.py').read())
reset()
random.seed(5)
# A tree the storm tore out and the sea has had for a few days: dark, soaked, most of its bark
# still on, pale where it has been stripped, green at the waterline.
def tex_wet_trunk(n=512, seed=21):
    f = fbm(n, 3, 36, 5, seed); g = fbm(n, 2, 120, 3, seed + 1); b = fbm(n, 6, 9, 4, seed + 2)
    img = cmix(hexc('1d1611'), hexc('3b2d20'), f)                           # wet bark
    img = lerp3(img, hexc('0f0c09'), sstep(0.6, 0.8, g) * 0.8)              # furrows
    strip = sstep(0.56, 0.7, b)                                             # where the bark is gone
    wood = cmix(hexc('6a5540'), hexc('8e7657'), fbm(n, 2, 60, 3, seed + 3))
    img = lerp3(img, wood, strip * 0.9)
    img = lerp3(img, hexc('2e3a1c'), sstep(0.55, 0.8, fbm(n, 5, 5, 3, seed + 4)) * 0.35)   # weed
    return np.ascontiguousarray(np.transpose(img, (1, 0, 2)))               # grain runs along v
wood=mat('drift_trunk',image=tex_wet_trunk(512),rough=0.42)
endm=mat('drift_trunk_end',hexc('7a6248'),0.6)
mb=MB()
L=5.4; NR=22
# trunk along Y; root plate at -Y. It was never straight
def axis(y):
    return V((0.16*math.sin(y*0.55+0.4)+0.05*math.sin(y*1.7),y,0.07*math.sin(y*0.8+1.0)))
def rad(y):
    t=(y+L/2)/L      # 0 root end .. 1 top end
    r=0.30-0.13*t
    r+=0.20*math.exp(-(t/0.08)**2)   # root flare
    return r
ys=[-2.7,-2.67,-2.62,-2.55,-2.46,-2.36,-2.24,-2.1,-1.92,-1.7]+list(np.linspace(-1.45,2.2,17))+[2.38,2.5,2.6,2.7]
rings=[]
for i,y in enumerate(ys):
    c=axis(y); r=rad(y); t=(y+L/2)/L
    ring=[]
    for j in range(NR):
        a=2*pi*j/NR
        flare=math.exp(-(t/0.1)**2)
        lobes=1+flare*(0.22*math.cos(4*a+0.6)+0.16*math.cos(7*a+2.0)+0.35*noise.noise(V((math.cos(a)*2,math.sin(a)*2,5))))
        k=r*lobes*(1+0.13*noise.noise(V((math.cos(a)*1.2,y*0.8,math.sin(a)*1.2)))+0.05*noise.noise(V((math.cos(a)*4,y*3.0,math.sin(a)*4))))
        if i==0: k*=0.5
        if i==len(ys)-1: k*=0.35
        if i==len(ys)-2: k*=0.7
        # splintered where it broke
        yy=y+(0.3*noise.noise(V((math.cos(a)*3,7,math.sin(a)*3))) if i>=len(ys)-3 else 0)
        ring.append(V((c.x+k*math.cos(a),yy,c.z+k*0.92*math.sin(a))))
    rings.append(ring)
mb.loft(rings,mat=0,cap0=True,cap1=True,us=[j/NR*2 for j in range(NR+1)],vs=[(y+2.7)/2.0 for y in ys])
def limb(p0,d,length,r,seed,bend=0.25,n=7,segs=5):
    d=V(d).normalized()
    side=d.cross(V((0.3,0.2,1))).normalized()
    path=[];rr=[]
    for s in range(segs+1):
        f=s/segs
        path.append(V(p0)+d*length*f+side*(bend*length*math.sin(f*2.2+seed)*f)+V((0,0,0.08*length*f*f)))
        rr.append(r*(1.25-0.75*f))
    idx=mb.tube(path,rr,n=n,mat=0,cap0=False,cap1=True,vtile=1.0,utile=1)
    for j,vi in enumerate(idx[-1]):
        p=V(mb.v[vi]); mb.v[vi]=tuple(p+d*(0.09*math.sin(j*2.3+seed)))
# what is left of its limbs: none alike, one long enough to stand out of the water
for y,a,up,l,r in ((0.5,1.35,0.9,1.5,0.085),(1.4,2.7,0.2,0.34,0.05),(-0.5,-0.7,0.1,0.55,0.075),(2.0,0.9,0.5,0.7,0.045)):
    c=axis(y)
    out=V((math.cos(a),0.25,math.sin(a)))
    limb(c+V((math.cos(a),0,math.sin(a)))*(rad(y)*0.6),out+V((0,0,up)),l,r,y*7+1)
# the root plate: torn roots, long and short, every way
for k in range(8):
    a=0.4+k*2*pi/8+random.uniform(-0.3,0.3)
    c=axis(-2.5)
    d=V((math.cos(a),random.uniform(-1.1,-0.2),math.sin(a)))
    limb(c+V((math.cos(a),0,math.sin(a)))*0.3,d,random.uniform(0.3,0.95),random.uniform(0.05,0.1),k*3.1,bend=0.4,n=6,segs=4)
# it floats low: a quarter of the trunk out of the water (z = 0 the waterline)
top=max(p[2] for p in mb.v if abs(p[1])<1.2 and abs(p[0])<0.45); bot=min(p[2] for p in mb.v if abs(p[1])<1.2 and abs(p[0])<0.45)
dz=-(top-(top-bot)*0.3)
mb.v=[(p[0],p[1],p[2]+dz) for p in mb.v]
mb.obj('drift_log',[wood,endm],sharp=60)
export('drift_log')
preview('drift_log',views=((40,22),(90,4)))
