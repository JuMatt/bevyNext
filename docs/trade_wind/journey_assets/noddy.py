exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/birdlib.py').read())
reset()
n=128
ys,xs=np.mgrid[0:n,0:n]/n      # x: round body (0.5 = back/top), y: tail->head
top=1-sstep(0.10,0.30,np.abs(xs-0.5))
cap=sstep(0.78,0.93,ys)*top
img=cmix(hexc('3b291f'),hexc('46332a'),fbm(n,8,8,3,1))
img=lerp3(img,hexc('8f8d8a'),sstep(0.70,0.86,ys)*top*0.8)
img=lerp3(img,hexc('d2d1cc'),cap)
bm_=mat('noddy_body',image=img,rough=0.75)
brown=mat('noddy_brown',hexc('3b291f'),0.75)
dark=mat('noddy_dark',hexc('2a1d17'),0.7)
black=mat('noddy_bill',hexc('121214'),0.45)
eye=mat('noddy_eye',hexc('050506'),0.25)
k=1.22
tb=[(-0.095,0.004,0.004,0.004,0.004),(-0.07,0.002,0.014,0.011,0.011),(-0.03,0.0,0.025,0.022,0.021),
       (0.015,-0.001,0.031,0.028,0.028),(0.05,0.0,0.029,0.027,0.027),(0.075,0.005,0.0215,0.021,0.022),
       (0.095,0.011,0.0205,0.021,0.02),(0.110,0.012,0.0165,0.017,0.016),(0.121,0.010,0.010,0.011,0.009),(0.126,0.009,0.004,0.005,0.004)]
P=dict(
 body=[tuple(x*k for x in r) for r in tb],
 bill_path=[(0,0.142,0.010),(0,0.165,0.009),(0,0.185,0.007),(0,0.198,0.004)],
 bill_r=[(0,0.0075,0.0062),(0.4,0.0058,0.0042),(0.8,0.0034,0.0024),(1,0.0006,0.0005)],
 eye=(0.0185,0.126,0.016), eye_r=0.0062,
 tail_base=-0.085, tail_w=0.03, tail_root_w=0.011, tail=[(0,-0.222),(0.3,-0.226),(0.7,-0.205),(1,-0.168)], tail_z=0.003, tail_th=0.003,
 shoulder=(0.015,0.045,0.014), semispan=0.385,
 wing=[(0,0.040,-0.072,0,0.007),(0.2,0.055,-0.07,0.002,0.007),(0.42,0.064,-0.062,0.003,0.006),
       (0.62,0.045,-0.062,0.003,0.005),(0.8,0.002,-0.076,0.002,0.003),(0.93,-0.05,-0.10,0.001,0.002),(1,-0.105,-0.115,0,0.0008)],
 body_mat=0,bill_mat=3,eye_mat=4,tail_mat=2,wing_mat=1)
bird('noddy',P,[bm_,brown,dark,black,eye])
export('noddy')
preview('noddy',views=((35,30),(90,4)))
