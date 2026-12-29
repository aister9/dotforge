"""python build_demo.py <atlas_dir> <out_dir> [--title TEXT]   one self-contained index.html to walk the sprite around in.
The ruins floor and props are drawn here: deterministic, 1x, indexed, light from the upper-left."""
import argparse, base64, html, json, numpy as np; from pathlib import Path; from PIL import Image; from scipy.ndimage import gaussian_filter as blur
ap=argparse.ArgumentParser(); ap.add_argument('atlas'); ap.add_argument('out'); ap.add_argument('--title',default='8방향 걷기'); o=ap.parse_args(); AT=Path(o.atlas); O=Path(o.out); O.mkdir(parents=True,exist_ok=True); W,H=1280,800; R=np.random.default_rng(7); Y,X=np.mgrid[:H,:W]
hexs='14161f 1c2029 252a35 2f3541 3a414e 474e5b 565d69 686e78 7d8187 989a9a|12201d 1a2e26 254030 35553a 4b6d45 6b8a54|2c0a12 4d0f18 7a1720 ad2a2b d9543f f08c63'.replace('|',' ').split()
pal=np.array([[int(h[i:i+2],16) for i in (0,2,4)] for h in hexs],np.uint8); TI=len(pal); ST,GR,RD=0,10,16
def shade(a,k=1): b=a.astype(int); lo=np.where(b<10,0,np.where(b<16,10,16)); return np.where(b==TI,TI,np.maximum(b-k,lo)).astype(np.uint8)
def noise(s,seed): n=blur(np.random.default_rng(seed).standard_normal((H,W)),(s*.55,s),mode='wrap'); return n/n.std()
g=np.zeros((H,W),np.uint8); y=0; row=0
while y<H:                                         # foreshortened flagstones: one flat tone each, lit top-left edge, dark joint
    h=int(R.integers(15,21)); x=-int(R.integers(0,40))
    while x<W:
        w=int(R.integers(26,54)); t=int(R.choice([3,4,4,4,5])); x0,x1,y1=max(x,0),min(x+w,W),min(y+h,H)
        if x1>x0:
            g[y:y1,x0:x1]=t; g[y:y1,x1-1]=1; g[y1-1,x0:x1]=1; g[y,x0:x1-1]=t+1; g[y:y1-1,x0]=t+1; g[max(y1-2,y),x0+1:x1-1]=t-1
            for _ in range(int(R.integers(0,3))):   # chips
                cx=int(R.integers(x0,x1)); cy=int(R.integers(y,y1)); g[cy:min(cy+1,y1-1),cx:min(cx+int(R.integers(2,5)),x1-2)]=t-1
            if R.random()<.16 and w>32:             # crack
                cx=x+int(R.integers(8,w-8))
                for cy in range(y+1,y1-1):
                    if 0<=cx<W: g[cy,cx]=1
                    cx+=int(R.choice([-1,0,0,1,1]))
        x+=w
    y+=h
m=noise(46,1)+.35*noise(9,2); soil=m>.95; edge=(m>.80)&~soil; joint=(g==1)&(m>.25); g[joint]=GR+1; g[edge&(g<=3)]=GR+1
v=noise(5,3); g[soil]=np.where(v[soil]>.9,GR+3,np.where(v[soil]>-.4,GR+2,GR+1))
for _ in range(5200):                                # grass tufts
    x,y=int(R.integers(3,W-3)),int(R.integers(6,H-2))
    if m[y,x]>.85:
        for dx,hh,c in ((-1,2,2),(0,4,4),(1,3,3)): g[y-hh:y+1,x+dx]=GR+c
        g[y-4,x]=GR+5 if R.random()<.3 else GR+4
for _ in range(900):                                 # fallen petals
    x,y=int(R.integers(2,W-4)),int(R.integers(2,H-2)); c=RD+int(R.choice([2,3,3,4])); g[y,x:x+2]=c; g[y,x+2]=RD+1
def bake(cx,cy,rx,ry):                               # cast shadow, one palette step, solid edge
    global g; e=((X-cx)/rx)**2+((Y-cy)/ry)**2<1; g=np.where(e,shade(g,2),g)
S=[]; props=[]
def add(a,px,py): S.append((a,px,py)); return len(S)-1
def column(h,rx=15,seed=0,cap=False):
    r=np.random.default_rng(seed); w=2*rx+11; a=np.full((h+24,w),TI,np.uint8); c=w//2; base=h+12; prof=blur(r.standard_normal(w),2.2); prof=np.rint(prof/np.abs(prof).max()*7).astype(int)
    for x in range(w):
        u=(x-c)/(rx+4)
        if abs(u)<=1:                              # plinth
            d=int(round(6*(1-u*u)**.5)); t=int(np.clip(round(6.6-3.2*(u+.35)**2*1.4-(u>.2)*1.4),2,8)); a[base-6:base+d+1,x]=t-1; a[base-6-d:base-6+d+1,x]=min(t+1,8); a[base+d,x]=max(t-3,0)
    for x in range(w):
        u=(x-c)/rx
        if abs(u)<1:
            d=(1-u*u)**.5; L=7.4-4.6*abs(u+.42)-(u>.35)*1.; fl=[0,0,-1,-1,1][(x-c+50)%5]; t=int(np.clip(round(L+fl),1,9)); bot=base-6+int(round(5*d)); top=(12-int(round(5*d))) if cap else 12+prof[x]+4
            a[top:bot,x]=t; 
            if not cap: a[top:top+3,x]=min(t+2,9)
            for yy in range(top+18,bot,27):          # drum joints
                j=yy+int(round(5*d))-5
                if top<j<bot: a[j,x]=max(t-3,0)
    if cap:
        for x in range(w):
            u=(x-c)/(rx+3)
            if abs(u)<=1: d=int(round(5.5*(1-u*u)**.5)); t=int(np.clip(round(6-3*(u+.3)),2,7)); a[8:15+d,x]=t; a[8-d:8+d+1,x]=8 if u<.3 else 7; a[14+d,x]=max(t-3,0)
    ivy=np.random.default_rng(seed+9)
    for _ in range(3):
        x=int(ivy.integers(c-rx+2,c+rx-2)); yy=base
        for k in range(int(ivy.integers(14,max(15,h//2)))):
            for dx in (0,1):
                if 0<=x+dx<w and a[yy,x+dx]!=TI: a[yy,x+dx]=GR+int(ivy.choice([2,3,4]))
            yy-=1; x=int(np.clip(x+ivy.choice([-1,0,0,1]),c-rx+1,c+rx-2))
    return a,c,base
def bush(seed):
    r=np.random.default_rng(seed); a=np.full((34,46),TI,np.uint8); y,x=np.mgrid[:34,:46]
    for i in range(13): cx,cy,rr=r.uniform(9,37),r.uniform(15,26),r.uniform(4,7); d=((x-cx)/rr)**2+((y-cy)/(rr*.75))**2; a[d<1]=GR+1; a[(d<.75)&(y<cy+1)]=GR+2; a[(d<.35)&(x<cx)&(y<cy)]=GR+3
    for i in range(15):
        cx,cy=int(r.integers(8,38)),int(r.integers(9,26))
        if a[cy,cx]==TI: continue
        for dx,dy,c in ((0,-1,4),(-1,0,4),(1,0,3),(0,1,2),(-1,-1,5),(1,1,1),(0,0,5),(2,0,2),(-1,1,2)): a[cy+dy,cx+dx]=RD+c
    return a,23,30
def grave(seed,lean):
    a=np.full((58,24),TI,np.uint8); y,x=np.mgrid[:58,:24]; e=((x-12)/9)**2+((y-52)/4)**2; a[e<1]=GR+1; a[(e<.8)&(y<52)]=GR+2
    for yy in range(8,53):
        c=12+int(round((yy-52)*lean)); a[yy,c]=9 if yy>18 else 3; a[yy,c+1]=6 if yy>18 else 2
        if yy in (17,18): a[yy,c-5:c+7]=7 if yy==17 else 3
        if yy in (8,9): a[yy,c-1:c+3]=7 if yy==8 else 4
    return a,12,52
C=[add(*column(104,seed=1,cap=True)),add(*column(72,seed=2)),add(*column(38,seed=3)),add(*column(92,seed=4))]; B=[add(*bush(s)) for s in (5,6,7)]; G=[add(*grave(1,.10)),add(*grave(2,-.13)),add(*grave(3,.03))]
for i,x in enumerate(range(190,1130,180)):           # two broken colonnades frame the nave
    for y,k in ((250,(0,1,3,0,2,1)[i]),(560,(3,2,0,1,0,3)[i])): props.append((C[k],x+(i%2)*6,y+(i%3)*5,21,10)); bake(x+(i%2)*6+13,y+(i%3)*5+5,30,11)
free=lambda x,y,d: all(((x-p[1])/d)**2+((y-p[2])/(d*.55))**2>1 for p in props) and ((x-640)/70)**2+((y-420)/50)**2>1
n=0
while n<46:
    x,y=int(R.integers(40,W-40)),int(R.integers(60,H-20)); b=n<30
    if not free(x,y,46) or (b and m[y,x]<.5) : continue
    props.append((B[n%3] if b else G[n%3],x,y,0 if b else 6,0 if b else 4)); bake(x+3,y+1,20 if b else 9,6 if b else 4); n+=1
yy,xx=np.minimum(Y,H-1-Y),np.minimum(X,W-1-X); d=np.minimum(yy*1.6,xx)+5*noise(12,8); g=np.where(d<34,shade(g,1),g); g=np.where(d<20,shade(g,2),g); g=np.where(d<8,shade(g,3),g).astype(np.uint8)
def save(a,n,tr=False):
    im=Image.fromarray(a); im.putpalette(np.vstack([pal,[[0,0,0]]]).astype(np.uint8).ravel().tolist()); im.save(O/n,bits=8,**(dict(transparency=TI) if tr else {}))
save(g,'ground.png'); save(shade(g,2),'ground_shade.png')
aw=sum(a.shape[1] for a,_,_ in S); ah=max(a.shape[0] for a,_,_ in S); at=np.full((ah,aw),TI,np.uint8); rects=[]; x=0
for a,px,py in S: at[:a.shape[0],x:x+a.shape[1]]=a; rects.append([x,0,a.shape[1],a.shape[0],px,py]); x+=a.shape[1]
save(at,'props.png',True); json.dump(dict(size=[W,H],sprites=rects,props=[list(map(int,p)) for p in props]),open(O/'world.json','w'))
v=Image.open(O/'ground.png').convert('RGBA'); pr=Image.open(O/'props.png').convert('RGBA')
for s,px,py,*_ in sorted(props,key=lambda p:p[2]): r=rects[s]; v.alpha_composite(pr.crop((r[0],0,r[0]+r[2],r[3])),(max(px-r[4],0),max(py-r[5],0)))
J=json.loads((AT/'atlas.json').read_text()); cw,ch=J['cell']; hero=Image.open(AT/'atlas.png').convert('RGBA').crop((0,0,cw,ch)); v.alpha_composite(hero,(640-J['pivot'][0],420-J['pivot'][1])); v.convert('RGB').save(O/'world_check.png')
b=lambda p: base64.b64encode(Path(p).read_bytes()).decode(); d=dict(meta=J,world=json.loads((O/'world.json').read_text()),atlas=b(AT/'atlas.png'),ground=b(O/'ground.png'),shade=b(O/'ground_shade.png'),props=b(O/'props.png'))
t=(Path(__file__).resolve().parent/'demo_template.html').read_text(encoding='utf-8'); assert t.count('/*DATA*/')==1
(O/'index.html').write_text(t.replace('/*TITLE*/',html.escape(o.title)).replace('/*DATA*/',json.dumps(d)),encoding='utf-8'); print(O/'index.html',(O/'index.html').stat().st_size)
