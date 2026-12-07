exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
reset()
# husk texture: fibrous streaks along length (v), brown
n=256
f=fbm(n,96,3,4,1); g=fbm(n,6,6,4,2); h=fbm(n,128,2,2,3)
img=cmix(hexc('4a3320'),hexc('8a6a44'),f*0.7+g*0.4)
img=lerp3(img,hexc('b39a72'),sstep(0.62,0.9,h)*0.5)
img=lerp3(img,hexc('2e2014'),sstep(0.6,0.85,fbm(n,5,5,3,5))*0.55)
m=mat('husk',image=img,rough=0.95)
mb=MB()
L=0.30
keys=[(-0.15,0,0.004,0.004,0.004),(-0.135,0,0.05,0.05,0.05),(-0.09,0,0.092,0.092,0.092),(-0.02,0,0.108,0.108,0.108),
      (0.05,0,0.098,0.098,0.098),(0.105,0,0.066,0.066,0.066),(0.138,0,0.03,0.03,0.03),(0.15,0,0.004,0.004,0.004)]
def tri(y,a,p):
    # three-sided: flatten into rounded triangle
    r=math.hypot(p.x,p.z); 
    k=1+0.12*math.cos(3*(a+pi/2))+0.02*math.cos(6*a)
    nz=noise.noise(V((p.x*14,y*14,p.z*14)))*0.006
    return V((p.x*k*(1+nz/ max(r,1e-3)),y,p.z*k*(1+nz/max(r,1e-3))))
rings,ys=body_rings(keys,22,20,fn=tri)
mb.loft(rings,cap0=True,cap1=True,us=[j/20*2 for j in range(21)])
# stem scar nub
o=mb.obj('coconut',[m])
o.rotation_euler=(0,math.radians(8),0)
bpy.context.view_layer.update()
bpy.ops.object.select_all(action='DESELECT'); o.select_set(True); bpy.context.view_layer.objects.active=o
bpy.ops.object.transform_apply(rotation=True)
export('coconut')
preview('coconut',views=((40,25),(90,5)))
