exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
reset()
P=Profile([(7.0,-0.30,0.22,0.12,0.22),(6.85,-0.30,0.55,0.26,0.42),(6.4,-0.27,0.92,0.46,0.78),(5.6,-0.22,1.22,0.68,1.15),
 (4.6,-0.15,1.42,0.92,1.45),(3.6,-0.08,1.54,1.22,1.62),(2.4,-0.02,1.6,1.45,1.66),(1.0,0.0,1.55,1.52,1.56),(-0.5,0.02,1.38,1.46,1.38),
 (-2.0,0.05,1.10,1.28,1.14),(-3.4,0.08,0.74,1.0,0.86),(-4.6,0.08,0.44,0.74,0.64),(-5.6,0.07,0.27,0.50,0.44),(-6.3,0.05,0.2,0.30,0.27),
 (-6.75,0.04,0.15,0.13,0.13),(-6.9,0.04,0.06,0.05,0.05)],power=2.15)
W,H=512,1024
vv,uu=np.mgrid[0:H,0:W]; vv=vv/H; uu=uu/W     # u round (0 belly, .5 back), v tail->snout
d=np.abs(uu-0.5)                               # 0 back .. 0.5 belly
nz=fbm(W,5,10,4,1,m=H)-0.5
nz2=fbm(W,24,48,3,2,m=H)-0.5
# white belly: throat and chest, fading out behind the navel; underside of the tail stock dark with pale patches
bw=0.31-0.06*sstep(0.55,0.95,vv)+0.26*(1-sstep(0.26,0.52,vv))
belly=sstep(-0.02,0.02,d-bw+nz*0.09+nz2*0.02)
img=cmix(hexc('24272b'),hexc('34383d'),fbm(W,8,16,4,3,m=H))
img=lerp3(img,hexc('e8e5dd'),belly)
# throat grooves: about 20 pleats from the chin to the navel
gro=0.5+0.5*np.cos((d-0.5)*2*pi*56)
gmask=sstep(0.26,0.31,d)*sstep(0.50,0.56,vv)*(1-sstep(0.985,1.0,vv))
img=lerp3(img,hexc('6f706c'),sstep(0.72,0.97,gro)*gmask*0.75)
# mouth line: arched, dropping to the corner below the eye
ml=0.245+0.035*np.sin((vv-0.78)/0.22*pi)*(vv>0.78)
mouth=np.exp(-((d-ml)/0.006)**2)*sstep(0.775,0.79,vv)
img=lerp3(img,hexc('101214'),mouth*0.85)
# blowholes
for sgn in (-1,1):
    img=lerp3(img,hexc('0c0d0f'),np.exp(-(((uu-0.5-sgn*0.006)/0.004)**2+((vv-0.80)/0.012)**2)))
# pale scars / barnacle marks on the dark skin
f1,e,idv=cells(W,40,5); f1=np.repeat(f1,2,axis=0); idv=np.repeat(idv,2,axis=0)
img=lerp3(img,hexc('9a9c98'),(1-sstep(0.04,0.09,f1))*(idv>0.9)*(1-belly)*0.6)
img=lerp3(img,hexc('24272b'),sstep(0.988,0.994,vv))
skin=mat('whale_skin',image=img,rough=0.4)
dark=mat('whale_dark',hexc('282b30'),0.4)
white=mat('whale_white',hexc('e8e5dd'),0.45)
eye=mat('whale_eye',hexc('060607'),0.2)
J=7-0.8*14
NR=36
mb=MB()
ysf=list(np.linspace(J,5.6,34))+[5.95,6.25,6.5,6.7,6.85,6.95,7.0]
mb.loft(P.rings(ysf,NR),mat=0,cap0=True,cap1=True,vs=[P.v(y) for y in ysf])
# tubercles on the rostrum and lower jaw
random.seed(4)
def tub(y,a,r):
    a=math.radians(a)
    mb_c=P.pt(y,a); nn=P.nrm(y,a)
    dome(mb,mb_c,nn,r,r*0.5,mat=1 if math.degrees(a)>-20 else 2)
for y in (6.75,6.45,6.1,5.75,5.4,5.05,4.7):
    tub(y,90,0.085)
for y in (6.6,6.3,5.95,5.6,5.25,4.9,4.55,4.25):
    for sg in (62,118):
        tub(y+random.uniform(-0.05,0.05),sg+random.uniform(-4,4),0.075)
for y in (6.8,6.55,6.25,5.9,5.5,5.1):
    for sg in (-8,188):
        tub(y,sg,0.08)
for a_ in (-60,-90,-120):
    tub(6.9,a_,0.09)
for sx in (-1,1):
    mb.ellipsoid((sx*1.47,3.95,-0.52),(0.03,0.065,0.05),nu=8,nv=4,mat=3)
# small dorsal fin on a low hump, two thirds back
fin(mb,(0,-2.25,1.2),(0,-0.25,1),(0,1,0),[(0,0.85,-0.75),(0.35,0.35,-0.5),(0.7,-0.05,-0.42),(1,-0.42,-0.5)],0.42,0.07,nst=7,sec=6,mat=1)
root=mb.obj('whale',[skin,dark,white,eye])
# pectoral fins: about a third of the body length, knobbly leading edge
def knob(s):
    return (0.045*abs(math.sin(s*pi*5.5))*(1-s*0.5)-0.02, 0.02*math.sin(s*pi*4))
for sx,nm in ((1,'r'),(-1,'l')):
    fb=MB()
    sh=V((sx*1.38,2.55,-0.95))
    fin(fb,sh-V((sx*0.25,0,0)),(sx*0.80,-0.42,-0.43),(0.3*sx,1,0.1),
        [(0,0.48,-0.42),(0.12,0.58,-0.52),(0.4,0.56,-0.50),(0.7,0.36,-0.46),(0.9,0.06,-0.40),(1,-0.22,-0.34)],
        4.75,0.085,nst=22,sec=8,mat=1,mat2=2,mod=knob,ease=1.1,bend=lambda s:-0.25*s*s*sx*0)
    o=fb.obj('whale_fin_'+nm,[skin,dark,white,eye],origin=sh,parent=root)
# fluke: tail stock from 80% of the length
tb=MB()
yst=[J+0.45,J+0.2]+list(np.linspace(J,-6.9,13))
sc=[0.88,0.95]+[1.0]*13
tb.loft(P.rings(yst,NR,sc),mat=0,cap0=True,cap1=True,vs=[P.v(y) for y in yst])
def serr(s):
    t=(s*8)%1.0
    return (0.0,0.07*(t-0.5)*sstep(0.05,0.2,s)*(1-sstep(0.9,1,s)))
for sx in (-1,1):
    fin(tb,(0,-6.45,0.04),(sx,0,0),(0,1,0),[(0,0.85,-0.36),(0.25,0.66,-0.52),(0.5,0.36,-0.66),(0.75,-0.05,-0.76),(0.92,-0.48,-0.86),(1,-0.84,-0.9)],
        2.35,0.075,nst=25,sec=8,mat=1,mat2=2,mod=serr,ease=1.0)
tb.obj('whale_fluke',[skin,dark,white,eye],origin=(0,J,0.08),parent=root)
export('whale')
preview('whale',views=((35,20),(90,3)))
preview('whale_b',views=((30,-35),(0,85)))
