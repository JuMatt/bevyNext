exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
reset()
n=128
ys,xs=np.mgrid[0:n,0:n]/n
top=1-sstep(0.10,0.24,np.abs(xs-0.5))
img=cmix(hexc('c9d3dc'),hexc('eef1f2'),1-sstep(0.0,0.3,np.abs(xs-0.5)))   # silver sides to white belly
img=lerp3(img,hexc('2a4a78'),top)
img=lerp3(img,hexc('16284a'),(1-sstep(0.0,0.08,np.abs(xs-0.5)))*0.7)
img=lerp3(img,hexc('a8b4c0'),(fbm(n,32,48,2,1)-0.5)*0.5*(1-top))
body=mat('ff_body',image=img,rough=0.3,metallic=0.0)
wing=mat('ff_wing',hexc('aebccb'),0.45)
wingd=mat('ff_wing_dark',hexc('6f8196'),0.45)
eye=mat('ff_eye',hexc('0b0b0d'),0.2)
P=Profile([(0.142,0.0,0.003,0.004,0.004),(0.13,0.0,0.010,0.011,0.011),(0.10,0.0,0.016,0.018,0.018),(0.05,0.0,0.019,0.022,0.022),
           (0.0,0.0,0.0185,0.021,0.022),(-0.05,0.0,0.014,0.017,0.018),(-0.09,0.0,0.008,0.011,0.011),(-0.115,0.0,0.004,0.008,0.008)],power=2.3)
mb=MB()
ys_=[P.y0+(P.y1-P.y0)*t for t in np.linspace(0,1,10)]
mb.loft(P.rings(ys_,10),mat=0,cap0=True,cap1=True,vs=[P.v(y) for y in ys_])
for sx in (-1,1):
    mb.ellipsoid((sx*0.0125,0.112,0.004),(0.003,0.0065,0.0065),nu=6,nv=3,mat=3)
    # pectoral wings: long, spread, slightly raised and swept
    fin(mb,(sx*0.014,0.078,0.008),(sx*0.93,-0.33,0.14),(0,1,0),
        [(0,0.012,-0.012),(0.25,0.018,-0.03),(0.6,0.012,-0.048),(0.85,-0.006,-0.05),(1,-0.03,-0.04)],0.155,0.0012,nst=7,sec=4,mat=1,mat2=1)
    # pelvic fins
    fin(mb,(sx*0.012,-0.025,-0.012),(sx*0.9,-0.4,-0.05),(0,1,0),
        [(0,0.008,-0.008),(0.5,0.008,-0.024),(1,-0.012,-0.022)],0.06,0.001,nst=4,sec=4,mat=2)
# tail: forked, lower lobe longer
O=(0,-0.108,0)
fin(mb,O,(0,-0.62,0.78),(0,0.78,0.62),[(0,0.012,-0.012),(0.5,0.010,-0.006),(1,0.004,0.0)],0.062,0.0012,nst=4,sec=4,mat=2)
fin(mb,O,(0,-0.66,-0.75),(0,0.75,-0.66),[(0,0.012,-0.012),(0.5,0.011,-0.007),(1,0.004,0.0)],0.088,0.0012,nst=5,sec=4,mat=2)
# dorsal and anal fins, far back
fin(mb,(0,-0.055,0.016),(0,-0.45,0.9),(0,1,0),[(0,0.018,-0.018),(1,-0.004,-0.014)],0.02,0.0008,nst=3,sec=4,mat=2)
fin(mb,(0,-0.06,-0.016),(0,-0.45,-0.9),(0,1,0),[(0,0.016,-0.016),(1,-0.004,-0.012)],0.016,0.0008,nst=3,sec=4,mat=2)
mb.obj('flying_fish',[body,wing,wingd,eye])
export('flying_fish')
preview('flying_fish',views=((35,30),(90,4)))
