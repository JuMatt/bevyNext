exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
reset()
n=256
f=fbm(n,10,10,4,1); g=fbm(n,40,40,3,2); h=fbm(n,5,5,3,3)
img=cmix(hexc('9d917e'),hexc('d2c8b4'),f*0.6+g*0.5)
img=lerp3(img,hexc('6f6558'),sstep(0.52,0.78,fbm(n,22,22,4,5))*0.55)      # darker mottling
img=lerp3(img,hexc('8d8272'),sstep(0.6,0.8,h)*0.45)
img=lerp3(img,hexc('ece6d8'),sstep(0.62,0.9,g)*0.35)                    # pale down tips
down=mat('chick_down',image=img,rough=1.0)
black=mat('chick_bill',hexc('141416'),0.4)
eye=mat('chick_eye',hexc('060608'),0.15)
foot=mat('chick_foot',hexc('3d4652'),0.6)
mb=MB()
def fluff(seed,amp):
    off=V((seed,seed*2,seed*3))
    return lambda u: 1+amp*noise.noise(u*5+off)+amp*0.6*noise.noise(u*11+off)
# body: plump, upright
mb.ellipsoid((0,-0.004,0.040),(0.029,0.034,0.031),nu=16,nv=9,mat=0,fn=fluff(1,0.10),urange=(0,2),vrange=(0,1))
# head: large, sunk into the shoulders
mb.ellipsoid((0,0.012,0.071),(0.0195,0.021,0.019),nu=14,nv=8,mat=0,fn=fluff(2,0.08),urange=(0,1.4),vrange=(0,0.7))
# stubby wings
for sx in (-1,1):
    mb.ellipsoid((sx*0.0265,-0.008,0.040),(0.006,0.021,0.013),nu=8,nv=4,mat=0,fn=fluff(3+sx,0.12),urange=(0,0.6),vrange=(0,0.4))
    mb.ellipsoid((sx*0.0150,0.0235,0.0735),(0.0026,0.0040,0.0040),nu=8,nv=4,mat=2)
# bill: short, black, straight
mb.tube([V((0,0.029,0.0695)),V((0,0.036,0.0688)),V((0,0.0425,0.0683))],[(0.0042,0.0040),(0.0028,0.0024),(0.0004,0.0004)],n=6,mat=1,cap0=False,cap1=True)
# big feet with long toes gripping the perch
for sx in (-1,1):
    a=V((sx*0.013,0.004,0.014))
    mb.tube([a+V((0,-0.004,0.012)),a,a+V((0,0.004,-0.008))],[0.0042,0.0036,0.0034],n=5,mat=3,cap0=False,cap1=False)
    base=a+V((0,0.004,-0.009))
    for ang,L in ((-0.5,0.021),(0.0,0.024),(0.5,0.021),(pi,0.012)):
        d=V((math.sin(ang)*sx*1.0,math.cos(ang),0))
        pts=[base,base+d*L*0.45+V((0,0,-0.001)),base+d*L*0.85+V((0,0,-0.0035)),base+d*L+V((0,0,-0.0065))]
        mb.tube(pts,[0.0026,0.0023,0.0019,0.0006],n=4,mat=3 if True else 1,cap0=False,cap1=True)
lo=min(p[2] for p in mb.v)
mb.v=[(p[0],p[1],p[2]-lo) for p in mb.v]
mb.obj('chick',[down,black,eye,foot],sharp=80)
export('chick')
preview('chick',views=((35,15),(90,3)))
