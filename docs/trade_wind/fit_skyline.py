"""Fits a camera to a reference photograph and edits the elevation model to match it.

Used for the Teahupo'o view of the `tahiti` layout: the photograph's skyline and shoreline are
traced, a camera pose is searched so the model's match them (fit.py, fit2.py below, 10 px RMS),
then the cells forming the silhouette are raised or lowered until it matches (2 px RMS).
The original model is kept as `height_orig.r32`; the game treats edited cells as authored.
"""
# ---- fit.py ----
import numpy as np, json, math, sys, time
root='/Users/julienmattei/Games/bevyNext/bevy-0.20/assets/trade_wind/tahiti/'
m=json.load(open(root+'height.json'))
w,h=m['width'],m['height']; D=np.fromfile(root+'height.r32',dtype='<f4').reshape(h,w)
E,S=m['metres_east'],m['metres_south']; HX,HZ=w*E/2,h*S/2
def elev(x,z):
    i=(x+HX)/E-0.5; j=(z+HZ)/S-0.5
    i0=np.clip(np.floor(i).astype(int),0,w-2); j0=np.clip(np.floor(j).astype(int),0,h-2)
    fi=np.clip(i-i0,0,1); fj=np.clip(j-j0,0,1)
    a=D[j0,i0];b=D[j0,i0+1];c=D[j0+1,i0];d=D[j0+1,i0+1]
    return (a*(1-fi)+b*fi)*(1-fj)+(c*(1-fi)+d*fi)*fj
sky=np.load('photo_sky.npy').astype(float); PW,PH=720,900
cols=np.arange(0,PW,8)
target=sky[cols]
AZ=np.radians(np.arange(-20,90,0.25))   # yaw 0 = north (-z), clockwise
DIST=np.geomspace(60,25000,260)
def profile(cx,cz,ch):
    dx=np.sin(AZ)[:,None]*DIST[None,:]; dz=-np.cos(AZ)[:,None]*DIST[None,:]
    e=elev(cx+dx,cz+dz) - DIST[None,:]**2/(2*6.371e6)*0.87
    ang=np.arctan2(e-ch,DIST[None,:])
    return ang.max(1)
def project(prof,yaw,pitch,vfov):
    f=(PH/2)/math.tan(math.radians(vfov)/2)
    phi=AZ-math.radians(yaw); e=prof; p=math.radians(pitch)
    x=np.sin(phi)*np.cos(e); y=np.sin(e)*math.cos(p)-np.cos(phi)*np.cos(e)*math.sin(p)
    zc=np.cos(phi)*np.cos(e)*math.cos(p)+np.sin(e)*math.sin(p)
    ok=zc>0.1
    u=PW/2+f*x/zc; v=PH/2-f*y/zc
    u,v=u[ok],v[ok]; o=np.argsort(u)
    if len(o)<10: return None
    return np.interp(cols,u[o],v[o],left=np.nan,right=np.nan)
best=[]
t=time.time()
xs=np.arange(7000,13001,250); zs=np.arange(14500,20501,250)
for cx in xs:
  for cz in zs:
    if elev(np.array([cx]),np.array([cz]))[0]>1: continue
    for ch in (150,250,350,450,600):
      prof=profile(cx,cz,ch)
      for yaw in range(0,70,3):
        for vfov in (50,58,66,74):
          for pitch in range(-24,1,3):
            s=project(prof,yaw,pitch,vfov)
            if s is None or np.isnan(s).any(): continue
            err=np.sqrt(np.mean((s-target)**2))
            best.append((err,cx,cz,ch,yaw,pitch,vfov))
best.sort(); print('time',time.time()-t)
for b in best[:15]: print(['%.1f'%b[0]]+list(b[1:]))
np.save('best.npy',np.array(best[:200]))

# ---- fit2.py ----
exec(open('fit.py').read().split('best=[]')[0])
shore=np.load('photo_shore.npy').astype(float)[cols]
def shore_profile(cx,cz,ch):
    dx=np.sin(AZ)[:,None]*DIST[None,:]; dz=-np.cos(AZ)[:,None]*DIST[None,:]
    e=elev(cx+dx,cz+dz)
    land=e>0.5
    first=np.where(land.any(1), land.argmax(1), len(DIST)-1)
    d=DIST[first]
    return np.arctan2(-ch, d)
def score(cx,cz,ch,step_yaw=1.5,fovs=(46,50,54,58,62,66,70),pitches=None):
    prof=profile(cx,cz,ch); sp=shore_profile(cx,cz,ch); out=[]
    for yaw in np.arange(0,70,step_yaw):
        for vfov in fovs:
            for pitch in (pitches if pitches is not None else np.arange(-30,1,1.5)):
                s=project(prof,yaw,pitch,vfov); t=project(sp,yaw,pitch,vfov)
                if s is None or t is None or np.isnan(s).any() or np.isnan(t).any(): continue
                err=math.sqrt(np.mean((s-target)**2)*0.5+np.mean((t-shore)**2)*0.5)
                out.append((err,cx,cz,ch,yaw,pitch,vfov))
    return out
best=[]
t0=time.time()
for cx in np.arange(7500,13501,300):
  for cz in np.arange(15000,21001,300):
    if elev(np.array([cx]),np.array([cz]))[0]>0.5: continue
    for ch in (200,300,400,500,650,800):
      best+=score(cx,cz,ch,step_yaw=3,fovs=(48,56,64,72),pitches=np.arange(-30,1,3))
best.sort(); print('coarse',time.time()-t0)
for b in best[:8]: print(['%.1f'%b[0]]+[round(float(v),1) for v in b[1:]])
# refine around top 5
ref=[]
for b in best[:5]:
    _,cx,cz,ch,yaw,pitch,vfov=b
    for dx in (-150,-75,0,75,150):
      for dz in (-150,-75,0,75,150):
        for dh in (-60,-30,0,30,60):
          ref+=score(cx+dx,cz+dz,ch+dh,step_yaw=0.75,fovs=np.arange(vfov-6,vfov+7,2),pitches=np.arange(pitch-3,pitch+3.1,0.75))
ref.sort(); print('refined')
for b in ref[:8]: print(['%.2f'%b[0]]+[round(float(v),2) for v in b[1:]])
np.save('ref.npy',np.array(ref[:50]))

# ---- warp.py ----
import numpy as np, json, math, shutil, os
root='/Users/julienmattei/Games/bevyNext/bevy-0.20/assets/trade_wind/tahiti/'
if not os.path.exists(root+'height_orig.r32'): shutil.copy(root+'height.r32', root+'height_orig.r32')
m=json.load(open(root+'height.json'))
w,h=m['width'],m['height']; D=np.fromfile(root+'height_orig.r32',dtype='<f4').reshape(h,w).copy()
E,S=m['metres_east'],m['metres_south']; HX,HZ=w*E/2,h*S/2
PW,PH=720,900; sky=np.load('photo_sky.npy').astype(float)
cx,cz,ch,yaw,pitch,vfov=11700.0,18450.0,440.0,21.0,-10.5,44.0
f=(PH/2)/math.tan(math.radians(vfov)/2); p=math.radians(pitch)
DIST=np.arange(800,16000,10.0)
def elev(x,z):
    i=(x+HX)/E-0.5; j=(z+HZ)/S-0.5
    i0=np.clip(np.floor(i).astype(int),0,w-2); j0=np.clip(np.floor(j).astype(int),0,h-2)
    fi=i-i0; fj=j-j0
    return (D[j0,i0]*(1-fi)+D[j0,i0+1]*fi)*(1-fj)+(D[j0+1,i0]*(1-fi)+D[j0+1,i0+1]*fi)*fj
def col_ray(u):
    # camera ray for column u at the skyline: azimuth of that column (pitch tilt approximately ignored for azimuth)
    x=(u-PW/2)/f
    # direction in camera, at the target row, gives azimuth; use horizontal approx
    return math.radians(yaw)+math.atan2(x, math.cos(p))
cols=np.arange(4,PW-4,3)
for it in range(6):
    errs=[]; edits=[]
    for u in cols:
        az=col_ray(u); dx,dz=math.sin(az),-math.cos(az)
        xs,zs=cx+dx*DIST,cz+dz*DIST
        e=elev(xs,zs)-DIST**2/(2*6.371e6)*0.87
        ang=np.arctan2(e-ch,DIST); k=int(np.argmax(ang))
        # model row of the silhouette
        ee=ang[k]; y=math.sin(ee)*math.cos(p)-math.cos(ee)*math.sin(p); zc=math.cos(ee)*math.cos(p)+math.sin(ee)*math.sin(p)
        v=PH/2-f*y/zc
        target=sky[int(u)]
        # wanted elevation angle for the target row
        ta=math.atan2((PH/2-target)/f,1.0)+p
        dh=(math.tan(ta)-math.tan(ee))*DIST[k]
        errs.append(v-target)
        edits.append((xs[k],zs[k],dh,DIST[k]))
    print('iter',it,'rms px',round(float(np.sqrt(np.mean(np.square(errs)))),1))
    # apply as smooth bumps (spread across the ridge, 2 cells)
    acc=np.zeros_like(D); wsum=np.zeros_like(D)
    for x,z,dh,dist in edits:
        i=(x+HX)/E-0.5; j=(z+HZ)/S-0.5
        r=4
        i0,j0=int(i),int(j)
        for jj in range(j0-r,j0+r+1):
            for ii in range(i0-r,i0+r+1):
                d2=((ii-i)*E)**2+((jj-j)*S)**2
                wgt=math.exp(-d2/(2*45.0**2))
                acc[jj,ii]+=dh*0.7*wgt; wsum[jj,ii]+=wgt
    mask=wsum>1e-3
    D[mask]+=acc[mask]/np.maximum(wsum[mask],1.0)
D.astype('<f4').tofile(root+'height.r32')
print('written')
