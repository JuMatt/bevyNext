"""against.py <film> <reference> [--quick]: the same flight drawn with the detail in use and with all of it. What is
the same in both is the flight; what is left is the simplification. Light of the one over the other by height in the
picture and time; and how it changes from one frame to the next, followed along the reference's own optical flow:
light averaged over 24 px, every fourth pixel."""
import sys, numpy as np, cv2
W,H,B,D=1280,720,25,4
a,r=[np.memmap(f'out/{n}.rgb',np.uint8,'r').reshape(-1,H,W,3) for n in sys.argv[1:3]]; n=min(len(a),len(r))
lut=np.arange(256)/255.; lut=np.where(lut<=.04045,lut/12.92,((lut+.055)/1.055)**2.4).astype(np.float32); L=np.array([.2126,.7152,.0722],np.float32)
soft=lambda f:cv2.blur(cv2.blur(lut[np.asarray(f)]@L,(B,B)),(9,9))
flow=cv2.DISOpticalFlow_create(cv2.DISOPTICAL_FLOW_PRESET_MEDIUM); g=lambda f:cv2.cvtColor(np.asarray(f),cv2.COLOR_RGB2GRAY)
grid=np.stack(np.meshgrid(np.arange(W),np.arange(H)),-1).astype(np.float32)
rows=np.array_split(np.arange(H),9); times=np.array_split(np.arange(n),8)
la=np.zeros((n,9)); lr=np.zeros((n,9)); q0=None; one=[]; tot=None; three=[]; hist=[]; whole=[]
for k in range(n):
    x,y=soft(a[k]),soft(r[k]); la[k]=[x[b].mean() for b in rows]; lr[k]=[y[b].mean() for b in rows]
    q=np.log((x+.004)/(y+.004)); now=g(r[k])
    if q0 is not None:
        f=flow.calc(now,before,None); at=grid+f
        inside=(at[...,0]>16)&(at[...,0]<W-17)&(at[...,1]>16)&(at[...,1]<H-17)
        # (where the flow does not come back to where it left, something has passed before something else)
        fb=flow.calc(before,now,None); back=f+cv2.remap(fb,at[...,0],at[...,1],cv2.INTER_LINEAR); good=inside&((back**2).sum(-1)<1.0)
        s=np.where(good,q-cv2.remap(q0,at[...,0],at[...,1],cv2.INTER_LINEAR),np.nan)[H//9::D,::D]; one.append(s); whole.append(np.nanmean(s))
    q0=q; before=now
print('light over the reference (rows: below the sky to the picture\'s foot; columns: time)')
for i in range(1,9): print('  ',' '.join('%.3f'%(la[t,i].mean()/lr[t,i].mean()) for t in times))
v=np.abs(np.concatenate([s[np.isfinite(s)] for s in one])); print(f'step against the reference in one frame: mean {100*v.mean():.2f} %, 99 of 100 under {100*np.percentile(v,99):.1f} %; of the picture over 3 %: {100*(v>.03).mean():.2f} %, over 6 %: {100*(v>.06).mean():.2f} %, over 12 %: {100*(v>.12).mean():.3f} %')
by=[np.abs(np.array([s[i] for s in one])) for i in np.array_split(np.arange(one[0].shape[0]),6)]
print('   by height, over 6 %:',' '.join('%.2f'%(100*np.nanmean(np.where(np.isfinite(b),b>.06,np.nan))) for b in by),'| by time:',' '.join('%.2f'%(100*np.nanmean([np.nanmean(np.where(np.isfinite(one[i]),np.abs(one[i])>.06,np.nan)) for i in t[:-1]])) for t in np.array_split(np.arange(len(one)),8)))
print('   whole picture, largest step in a frame: %.2f %%'%(100*np.max(np.abs(whole))))
np.save(f'out/{sys.argv[1]}.steps.npy',np.array(one,np.float16))
