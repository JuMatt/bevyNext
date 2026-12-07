exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/birdlib.py').read())
reset()
# wing texture: x = round the section (0..0.5 upper LE->TE, 0.5..1 lower TE->LE), y = span
n=256
ys,xs=np.mgrid[0:n,0:n]/n
c=np.where(xs<0.5,xs*2,(1-xs)*2); s=ys
nz=fbm(n,24,6,3,2)-0.5
edge=0.55-0.42*sstep(0.38,0.62,s)      # secondaries black behind mid chord; primaries nearly whole chord
blk=sstep(-0.03,0.03,c-edge+nz*0.06)
feather=0.5+0.5*np.sin(s*n/256*2*pi*46)
img=cmix(hexc('f2f0ea'),hexc('1b1a1c'),blk)
img=lerp3(img,hexc('2c2a2c'),blk*sstep(0.6,1,feather)*0.5)
wm=mat('booby_wing',image=img,rough=0.7)
white=mat('booby_white',hexc('f2f0ea'),0.7)
bill=mat('booby_bill',hexc('9fc0d8'),0.45)
eye=mat('booby_eye',hexc('0a0a0c'),0.25)
red=mat('booby_foot',hexc('c43a2a'),0.6)
pink=mat('booby_face',hexc('d99aa0'),0.6)
def extra(mb):
    for sx in (-1,1):
        mb.ellipsoid((sx*0.022,-0.185,-0.036),(0.014,0.05,0.009),nu=8,nv=4,mat=4)
P=dict(
 body=[(-0.265,0,0.005,0.005,0.005),(-0.2,0,0.03,0.025,0.025),(-0.1,-0.005,0.056,0.048,0.047),(0.0,-0.004,0.068,0.06,0.06),
       (0.08,-0.002,0.062,0.056,0.058),(0.15,0.003,0.046,0.044,0.047),(0.2,0.011,0.037,0.037,0.035),(0.235,0.013,0.031,0.032,0.029),
       (0.256,0.011,0.022,0.023,0.02),(0.264,0.009,0.012,0.013,0.011)],
 bill_path=[(0,0.25,0.008),(0,0.29,0.007),(0,0.32,0.005),(0,0.348,0.001)],
 bill_r=[(0,0.019,0.017),(0.4,0.014,0.011),(0.8,0.007,0.005),(1,0.001,0.001)],
 bill2=[dict(path=[(0,0.243,0.009),(0,0.262,0.008)],r=[(0,0.0215,0.0195),(1,0.0185,0.0165)],mat=5,st=2)],
 eye=(0.026,0.238,0.021), eye_r=0.0075,
 tail_base=-0.2, tail_w=0.05, tail_root_w=0.02, tail=[(0,-0.42),(0.5,-0.37),(1,-0.275)], tail_z=0.003, tail_th=0.005,
 shoulder=(0.03,0.05,0.02), semispan=0.72,
 wing=[(0,0.07,-0.10,0,0.013),(0.2,0.092,-0.092,0.004,0.013),(0.42,0.10,-0.072,0.006,0.011),
       (0.65,0.06,-0.078,0.006,0.008),(0.85,-0.03,-0.115,0.003,0.005),(1,-0.17,-0.185,0,0.001)],
 body_mat=0,bill_mat=1,eye_mat=2,tail_mat=0,wing_mat=3,extra=extra)
bird('booby',P,[white,bill,eye,wm,red,pink])
export('booby')
preview('booby',views=((35,30),(90,4)))
