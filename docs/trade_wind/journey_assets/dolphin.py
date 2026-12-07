exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
reset()
P=Profile([(0.95,-0.022,0.007,0.006,0.006),(0.93,-0.022,0.014,0.010,0.011),(0.88,-0.02,0.019,0.014,0.016),(0.815,-0.016,0.026,0.018,0.022),
 (0.79,-0.006,0.040,0.036,0.032),(0.74,0.002,0.062,0.066,0.055),(0.62,0.0,0.095,0.10,0.092),(0.42,0.0,0.122,0.135,0.13),
 (0.2,0.0,0.13,0.148,0.146),(0.0,0.0,0.122,0.142,0.142),(-0.2,0.0,0.098,0.128,0.124),(-0.4,0.0,0.066,0.105,0.10),
 (-0.6,0.0,0.034,0.075,0.07),(-0.78,0.0,0.018,0.04,0.038),(-0.88,0.0,0.012,0.016,0.016),(-0.92,0.0,0.006,0.008,0.008)],power=2.1)
n=256
vv,uu=np.mgrid[0:n,0:n]/n          # u round (0 belly, .5 back), v tail->beak
d=np.abs(uu-0.5)                    # 0 at back .. 0.5 at belly
nz=(fbm(n,6,8,3,1)-0.5)*0.03
cape_w=0.085+0.06*np.exp(-((vv-0.60)/0.16)**2)-0.05*sstep(0.86,1.0,vv)   # cape dips under the dorsal fin
cape=1-sstep(-0.012,0.012,d-cape_w+nz)
belly_w=0.30-0.05*sstep(0.2,0.0,vv)+0.04*sstep(0.8,0.95,vv)
belly=sstep(-0.015,0.015,d-belly_w+nz)
img=np.zeros((n,n,3),np.float32)+np.array(hexc('8c949c'),np.float32)
img=lerp3(img,hexc('e9e5e2'),belly)
img=lerp3(img,hexc('3d444d'),cape)
# eye-to-flipper stripe and dark lips / beak tip
stripe=np.exp(-((d-(0.27+0.25*(0.86-vv)))/0.012)**2)*sstep(0.70,0.74,vv)*(1-sstep(0.84,0.87,vv))
img=lerp3(img,hexc('3d444d'),stripe*0.8)
img=lerp3(img,hexc('2c3138'),sstep(0.975,0.99,vv))
img=lerp3(img,hexc('2c3138'),np.exp(-((d-0.27)/0.008)**2)*sstep(0.9,0.93,vv)*0.8)
img=lerp3(img,hexc('3d444d'),(1-sstep(0.03,0.07,vv))*0.9)   # tail end dark
bm_=mat('dolphin_skin',image=img,rough=0.35)
dark=mat('dolphin_dark',hexc('3d444d'),0.35)
grey=mat('dolphin_grey',hexc('7b838b'),0.35)
eye=mat('dolphin_eye',hexc('08080a'),0.2)
J=0.95-0.65*1.9      # tail joint, rear 35%
NR=20
mb=MB()
ysf=list(np.linspace(J,0.74,13))+[0.77,0.795,0.815,0.84,0.88,0.915,0.94,0.95]
mb.loft(P.rings(ysf,NR),mat=0,cap0=True,cap1=True,vs=[P.v(y) for y in ysf])
for sx in (-1,1):
    mb.ellipsoid((sx*0.064,0.725,0.012),(0.005,0.011,0.009),nu=6,nv=3,mat=3)
    # flippers
    fin(mb,(sx*0.105,0.5,-0.085),(sx*0.55,-0.52,-0.65),(0,1,0),
        [(0,0.055,-0.05),(0.35,0.045,-0.055),(0.7,0.0,-0.065),(1,-0.07,-0.09)],0.27,0.012,nst=7,sec=6,mat=2,ease=1.3)
# dorsal fin: tall, erect, triangular
fin(mb,(0,0.03,0.125),(0,-0.12,1),(0,1,0),[(0,0.13,-0.12),(0.3,0.085,-0.085),(0.7,0.02,-0.06),(1,-0.045,-0.062)],0.215,0.014,nst=8,sec=6,mat=1,ease=1.3)
root=mb.obj('dolphin',[bm_,dark,grey,eye])
tb=MB()
yst=[J+0.07,J+0.03]+list(np.linspace(J,-0.92,11))
sc=[0.9,0.96]+[1.0]*11
tb.loft(P.rings(yst,NR,sc),mat=0,cap0=True,cap1=True,vs=[P.v(y) for y in yst])
for sx in (-1,1):
    fin(tb,(0,-0.84,0),(sx,0,0),(0,1,0),[(0,0.085,-0.04),(0.3,0.06,-0.055),(0.6,0.02,-0.075),(0.85,-0.035,-0.095),(1,-0.085,-0.105)],
        0.225,0.012,nst=8,sec=6,mat=1,ease=1.3)
tb.obj('dolphin_tail',[bm_,dark,grey,eye],origin=(0,J,0),parent=root)
export('dolphin')
preview('dolphin',views=((35,22),(90,3)))
