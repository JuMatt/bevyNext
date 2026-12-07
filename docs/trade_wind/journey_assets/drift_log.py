exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
exec(open(JOB+'/texlib.py').read())
reset()
random.seed(3)
wood=mat('driftwood',image=tex_driftwood(512),rough=0.9)
endm=mat('driftwood_end',hexc('8d8676'),0.95)
mb=MB()
L=5.0; NR=20
# trunk along Y; root flare at -Y end. slight sweep and sea-worn lumps
def axis(y):
    return V((0.06*math.sin(y*0.9+0.5),y,0.04*math.sin(y*1.3)))
def rad(y):
    t=(y+L/2)/L      # 0 root end .. 1 top end
    r=0.27-0.09*t
    r+=0.16*math.exp(-(t/0.07)**2)   # root flare
    return r
ys=[-2.5,-2.47,-2.42,-2.35,-2.27,-2.18,-2.08,-1.95,-1.8,-1.6]+list(np.linspace(-1.35,2.1,15))+[2.25,2.36,2.44,2.5]
rings=[]
for i,y in enumerate(ys):
    c=axis(y); r=rad(y); t=(y+L/2)/L
    ring=[]
    for j in range(NR):
        a=2*pi*j/NR
        lobes=1+math.exp(-(t/0.09)**2)*(0.16*math.cos(5*a+0.6)+0.14*math.cos(3*a+2.0)+0.3*noise.noise(V((math.cos(a)*2,math.sin(a)*2,5))))        # buttressed roots at the flare
        k=r*lobes*(1+0.10*noise.noise(V((math.cos(a)*1.2,y*0.9,math.sin(a)*1.2))))
        if i==0: k*=0.55
        if i==len(ys)-1: k*=0.5
        if i==len(ys)-2: k*=0.85
        # splintered top end
        yy=y+(0.16*noise.noise(V((math.cos(a)*3,7,math.sin(a)*3))) if i>=len(ys)-3 else 0)
        ring.append(V((c.x+k*math.cos(a),yy,c.z+k*math.sin(a))))
    rings.append(ring)
mb.loft(rings,mat=0,cap0=True,cap1=True,us=[j/NR*2 for j in range(NR+1)],vs=[(y+2.5)/2.0 for y in ys])
# broken branch stubs
def stub(y,a,length,r,seed):
    c=axis(y); d=V((math.cos(a),0.35,math.sin(a))).normalized()
    p0=c+V((math.cos(a),0,math.sin(a)))*(rad(y)*0.7)
    path=[p0,p0+d*length*0.5,p0+d*length+V((0,0.05,0))]
    rr=[r*1.25,r*0.95,r*0.7]
    idx=mb.tube(path,rr,n=8,mat=0,cap0=False,cap1=True,vtile=1.0,utile=1)
    # jagged break: move the last ring verts along the axis irregularly
    for j,vi in enumerate(idx[-1]):
        p=V(mb.v[vi]); mb.v[vi]=tuple(p+d*(0.06*math.sin(j*2.3+seed)))
for y,a,l,r in ((0.3,1.2,0.42,0.07),(1.1,2.9,0.3,0.055),(-0.6,-0.5,0.5,0.08),(1.8,0.3,0.22,0.045),(-1.3,2.2,0.2,0.07)):
    stub(y,a,l,r,y*7)
# short broken root stubs at the flare
for k in range(5):
    a=0.6+k*2*pi/5
    c=axis(-2.3); d=V((math.cos(a),-0.75,math.sin(a))).normalized()
    p0=c+V((math.cos(a),0,math.sin(a)))*0.3
    path=[p0,p0+d*0.22,p0+d*random.uniform(0.34,0.5)+V((0,-0.05,0))]
    mb.tube(path,[0.1,0.07,0.035],n=7,mat=0,cap0=False,cap1=True)
# float a third out of the water: lift so that the waterline (z=0) is 1/3 below the top
top=max(p[2] for p in mb.v if abs(p[1])<1.5); bot=min(p[2] for p in mb.v if abs(p[1])<1.5)
dz=-(top-(top-bot)/3)
mb.v=[(p[0],p[1],p[2]+dz) for p in mb.v]
mb.obj('drift_log',[wood,endm],sharp=60)
export('drift_log')
preview('drift_log',views=((40,22),(90,4)))
