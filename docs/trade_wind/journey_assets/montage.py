import sys
from PIL import Image
out=sys.argv[1]; files=sys.argv[2:]
n=len(files); cols=2 if n>1 else 1; rows=(n+cols-1)//cols
W,H=800,450
im=Image.new('RGB',(cols*W,rows*H))
for i,f in enumerate(files):
    im.paste(Image.open(f).convert('RGB').resize((W,H),Image.LANCZOS),((i%cols)*W,(i//cols)*H))
im.save(out,quality=88)
