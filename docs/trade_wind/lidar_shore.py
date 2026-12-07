"""lidar.py: mosaics the Litto3D 5 m grids of a folder into lidar5.npy (north up), prints its frame."""
import glob, numpy as np, sys
root=sys.argv[1]; out=sys.argv[2]
tiles=[]
for f in glob.glob(root+'/*/MNT5m/*.asc'):
    h={}
    with open(f) as fh:
        for _ in range(6):
            k,v=fh.readline().split(); h[k.lower()]=float(v)
        a=np.loadtxt(fh,dtype=np.float32)
    tiles.append((h,a))
cs=tiles[0][0]['cellsize']
x0=min(h['xllcorner'] for h,_ in tiles); y0=min(h['yllcorner'] for h,_ in tiles)
x1=max(h['xllcorner']+h['ncols']*cs for h,_ in tiles); y1=max(h['yllcorner']+h['nrows']*cs for h,_ in tiles)
W=int(round((x1-x0)/cs)); H=int(round((y1-y0)/cs))
m=np.full((H,W),np.nan,np.float32)
for h,a in tiles:
    a=np.where(a==h['nodata_value'],np.nan,a)
    c=int(round((h['xllcorner']-x0)/cs)); r=int(round((y1-(h['yllcorner']+h['nrows']*cs))/cs))
    m[r:r+a.shape[0],c:c+a.shape[1]]=a
np.save(out,m)
print('cell',cs,'frame',x0,y0,x1,y1,'shape',m.shape,'min',np.nanmin(m),'max',np.nanmax(m),'nan share',np.isnan(m).mean())
