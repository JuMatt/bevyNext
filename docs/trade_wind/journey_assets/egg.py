exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
reset()
n=512
base=cmix(hexc('cbbd98'),hexc('dcd0b0'),fbm(n,4,4,3,1))
f1,e,idv=cells(n,26,3,1.0)
sp=(1-sstep(0.04,0.10+0.22*idv,f1+0.10*fbm(n,32,32,3,4)))*(idv>0.25)
f1b,e2,id2=cells(n,9,7,1.0)
bl=(1-sstep(0.18,0.33,f1b+0.2*fbm(n,12,12,3,9)))*(id2>0.5)
scr=sstep(0.47,0.5,fbm(n,10,10,4,11))*(1-sstep(0.5,0.53,fbm(n,10,10,4,11)))
img=lerp3(base,hexc('8f8a84'),bl*0.55)        # grey underlying blotches
img=lerp3(img,hexc('5a4334'),sp*0.85)       # brown speckles
img=lerp3(img,hexc('4a3a30'),scr*0.6*(fbm(n,3,3,2,12)>0.45))  # scrawls
m=mat('egg',image=img,rough=0.6)
mb=MB()
L=0.043; W=0.0165
rings=[]
N=18;R=16
for i in range(N+1):
    t=i/N; th=pi*t
    x=-math.cos(th)*L/2
    r=W*math.sin(th)*(1+0.18*math.cos(th))   # blunt end at -x... pointed end +x
    if i in (0,N): r=0.0012
    rings.append([V((x, r*math.cos(2*pi*j/R), W+r*math.sin(2*pi*j/R))) for j in range(R)])
mb.loft(rings,cap0=True,cap1=True)
lo=min(p[2] for p in mb.v)
mb.v=[(p[0],p[1],p[2]-lo) for p in mb.v]
o=mb.obj('egg',[m])
export('egg')
preview('egg',views=((40,25),(0,5)))
