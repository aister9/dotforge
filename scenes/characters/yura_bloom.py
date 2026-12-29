"""Generate Yura's herb burst recipe. Run at repository root. All rasterization is done by dotforge MCP."""
import json
from math import sin,cos,pi,radians,exp
from pathlib import Path
r=json.loads(Path('scenes/characters/yura.json').read_text())
r['padding']=[9,9,161,17]
parts=r['parts']
arm=parts[6]
arm.update(name='arm',pivot=[87,68])
parts.append(dict(name='potion',pivot=[99,56],rects=[[91,42,19,20],[95,62,8,1]]))
for name in ['trail','splash','leaves','light']:
    parts.append(dict(name=name,effect=True,pivot=[0,0]))
order=['trail','tail','boots','coat','arm','head','ear_l','ear_r','face','potion','splash','leaves','light']
def keys(*rows):
    return [dict(frame=f,angle=a,offset=[dx,dy]) for f,a,dx,dy in rows]
def turn(*rows):
    return [dict(frame=f,angle=a) for f,a in rows]
blink=r['clips']['idle']['tracks']['face'][1]['edits']
tracks=dict(
 coat=keys((0,0,0,0),(3,-2,0,1),(7,-7,-1,3),(9,-7,-1,3),(11,2,0,1),(13,9,1,0),(15,9,1,0),(18,6,1,1),(24,2,0,1),(29,0,0,0),(34,-2,0,1),(41,0,0,0),(50,0,0,1),(59,0,0,0)),
 head=turn((0,0),(3,2),(7,7),(9,7),(11,-2),(13,-9),(15,-9),(18,-6),(24,-2),(29,0),(34,2),(41,0)),
 face=[dict(frame=7,edits=blink),dict(frame=10),dict(frame=29,edits=blink),dict(frame=31)],
 arm=keys((0,0,0,0),(3,24,0,0),(7,75,0,0),(9,77,0,0),(11,30,0,0),(13,-22,0,0),(15,-22,0,0),(18,-9,0,0),(25,17,0,0),(32,31,0,0),(44,19,0,0),(50,0,0,0),(59,0,0,0)),
 tail=turn((0,0),(7,12),(10,17),(15,-8),(19,-9),(27,7),(34,12),(41,3),(48,-5),(55,-3),(59,0)),
 ear_l=turn((0,0),(8,-21),(10,-24),(14,8),(19,-6),(24,0),(30,-12),(34,4),(44,-5),(59,0)),
 ear_r=turn((0,0),(9,13),(14,-6),(18,6),(24,0),(31,9),(36,0),(50,4),(59,0)),
 potion=[],trail=[],splash=[],leaves=[],light=[])
def interp(track,f):
    ks=tracks[track]
    for a,b in zip(ks,ks[1:]):
        if a['frame']<=f<=b['frame']:
            t=(f-a['frame'])/(b['frame']-a['frame'])
            return [x*(1-t)+y*t for x,y in zip([a['angle']]+a['offset'],[b['angle']]+b['offset'])]
    return [0,0,0]
def rot(x,y,a):
    a=radians(a)
    return (x*cos(a)-y*sin(a),y*cos(a)+x*sin(a))
def held(f):
    a,x,y=interp('coat',f)
    b,u,v=interp('arm',f)
    i,j=rot(20+u,-32+v,a)
    m,n=rot(12,-12,a+b)
    return round(67+x)+round(i)+m,round(100+y)+round(j)+n,a+b
X,Y=210,117
def flight(t):
    x,y,a=held(13)
    return x+(X-x)*t, y+(Y-7-y)*t-202*t*(1-t),a+360*t
for f in range(60):
    if f<=13 or f>=50:
        x,y,a=held(f)
    elif f<=28:
        x,y,a=flight((f-13)/15)
    else:
        if f==29: tracks['potion'].append(dict(frame=29,hold=True,shapes=[[0,[[90,41],[111,41],[111,64],[90,64]]]]))
        continue
    tracks['potion'].append(dict(frame=f,offset=[round(x)-99,round(y)-56],angle=round(a),hold=True))
r['clips']=dict(bloom=dict(frames=60,delay_cs=6,columns=6,scale=3,order={'0':order},tracks=tracks))
# Covered pixels at the knee and neckline exposed during the cast.
parts[1]['fill']=[[x,y,1 if x in (52,59,74,80) else 16] for x in [*range(52,60),*range(74,81)] for y in range(100,104)]
parts[2]['fill']=[[x,y,24 if x<69 or x>74 else 16] for x in range(55,79) for y in range(50,55) if y!=54 or x<78]
for key in tracks['arm'][1:-1]:key['edits']=[[x,y,15] for x in (86,87) for y in range(66,70)]
# Polygon keys use the same 1x integer grid as the character.
def shape(c,pts):
    xy=[[min(279,max(0,round(x))),min(135,max(0,round(y)))] for x,y in pts]
    if len(set(map(tuple,xy)))>=3: buf.append([c,xy])
def oval(x,y,w,h,c):
    shape(c,[(x+w*cos(i*pi/8),y+h*sin(i*pi/8)) for i in range(16)])
def spark(x,y,s,c=12):
    shape(c,[(x+u*s,y+v*(min(s,12) if v>0 else s)) for u,v in [(0,-1.5),(.24,-.24),(1,0),(.24,.22),(0,1.5),(-.24,.22),(-1,0),(-.24,-.24)]])
def store(name):
    tracks[name].append(dict(frame=f,shapes=buf.copy()))
    buf.clear()
def leaf(x,y,a,size,flip,kind):
    dark,mid,shine=[(24,38,28),(29,35,36),(25,27,19),(24,26,38)][kind%4]
    def blade(c,points):
        pts=[]
        for u,v in points:
            i,j=rot(size*u,size*flip*v,a)
            pts.append((x+i,y+j))
        shape(c,pts)
    blade(dark,[(-1.24,.25),(-.83,0),(-.7,-.45),(-.16,-.65),(.49,-.51),(1.2,-.38),(.78,.19),(.27,.5),(-.38,.52),(-.84,.19)])
    blade(mid,[(-.83,0),(-.42,-.4),(.12,-.52),(1.04,-.31),(.5,.14),(-.08,.34),(-.54,.29)])
    blade(shine,[(-.72,.1),(-.35,-.25),(.03,-.38),(.83,-.29),(.14,-.16)])
    if size>5: blade(dark,[(-.92,.16),(.61,-.24),(-.25,.09)])
buf=[]
for f in range(60):
    if 14<=f<=29:
        t=(min(f,28)-13)/15
        for c,width,span in [(29,4.5,.32),(34,3.4,.25),(36,1.8,.2),(12,.85,.12)]:
            pts=[flight(max(0,t-span*i/10))[:2] for i in range(11)]
            edges=[]
            for side in (-1,1):
                row=[]
                for i,(x,y) in enumerate(pts):
                    dy=62+404*(t-span*i/10-.5)
                    mag=(dy*dy+110**2)**.5
                    w=width*(1-i/10)*side
                    row.append((x-dy*w/mag,y+110*w/mag))
                edges.append(row)
            shape(c,edges[0]+edges[1][::-1])
        if f<29:
            for j in range(3):
                u=t-.15-j*.084
                if u>0:
                    x,y,_=flight(u)
                    oval(x,y+5*sin(f+j)+4,1.7-j*.36,1.7-j*.36,[36,28,35][j])
    if 17<=f<=28:
        oval(X,118,5+(f-17)*.56,1.4,29)
    store('trail')
    d=f-29
    if 0<=d<=11:
        # Elliptic shock front with broken trailing edge.
        radius=10+52*(1-exp(-.29*d))
        for k in range(9):
            if d>=7+k%5: continue
            a=k*2*pi/9
            arc=[a+.69*i/9*(1-max(0,d-4)*.1) for i in range(10)]
            for color,w in [(34,6),(36,3),(11,1.4)]:
                if d>6 and color==11: continue
                shape(color,[(X+cos(t)*rad,Y+sin(t)*rad*.205) for rad,seq in [(radius,arc),(radius-w*(1-d/13),arc[::-1])] for t in seq])
    if d in (0,1):
        oval(X,Y-6,16+d*8,15+d*7,35)
        spark(X,Y-7,19+d*8,12)
        oval(X,Y-7,12+d*6,11+d*4,12)
    if 1<=d<=9:
        # Tapered liquid jets fold outwards. Stagger their peaks and retract from the base.
        for i,(dx,h) in enumerate([(-52,19),(-40,41),(-17,58),(4,70),(27,47),(41,35),(54,13)]):
            t=(d-1)/(7+i%3)
            if t>=1: continue
            l=.29+.77*(1-(1-t)**3)
            b=max(0,(t-.28)*1.5)
            def point(u,w):
                return (X+dx*u*(.64+.36*u)+w,Y-h*u*l+18*t*t*u+abs(w)*.48)
            for c,th in [(29,12),(34,10),(35,7),(36,4),(12,2)]:
                w=th*(1-t)**.65
                shape(c,[point(b,-w),point(b+.26,-w*.75),point(.76,-w*.39),point(1,0),point(.61,w*.59),point(b,w)])
        if d<6:
            oval(X,Y-4,29-d*3,12-d,36)
            spark(X,Y-8,21-3*d,12)
    if 2<=d<15:
        for i in range(17):
            t=(d-2)/(9+i%5)
            if t>1:continue
            x=X+sin(4*i+1)*(19+i%4*12)*t
            y=Y-4-(30+(i*13)%40)*4*t*(1-t)
            s=1.1+(i%4)*.49
            oval(x,y,s,s*1.35,34)
            oval(x,y-1,s*.67,s*.72,36)
    store('splash')
    # Two depth planes. Fast launch, then a long, tumbling glide.
    for i in range(21):
        age=d-1-i%4
        life=15+(i*7)%12
        if not 0<=age<life:continue
        t=age/life
        u=1-(1-t)**3
        dx=[-78,46,-19,36,-51,12,-65,54,-32,13,-9,41,-41,24,-49,4,-69,48,-29,30,-5][i]
        h=36+(i*17)%61
        x=X+dx*u+(6+i%5)*sin(9*t+i)*t-10*t*t
        y=Y-6-h*(1-(1-t)**5)*(1-t**2.35)+6*t*sin(t*12+i)
        angle=-90+dx*1.1+sin(i*5+6*t)*64+t*(210 if i%2 else -220)
        size=(4.6+i%5)*min(1,.48+t*6,(1-t)*4)
        leaf(x,y,angle,size,.2+.8*abs(cos(t*8+i)),i)
    store('leaves')
    if 11<=f<=14:
        x,y,_=held(f)
        spark(x+5,y-4,[2,4,5,3][f-11],11)
    if 0<=d<=3:
        spark(X,Y-8,[12,21,16,7][d],12)
    if 3<=d<24:
        for i in range(15):
            t=(d-3-i%5)/15
            if 0<t<1:
                spark(X+sin(i*4)*57*(.45+t*.55),Y-8-((i*19)%75+12)*t, (2+i%3)*sin(t*pi),[19,11,36][i%3])
    if 44<=f<=54:
        x,y,_=held(f)
        for j in range(5):
            a=f*.39+2*pi*j/5
            s=abs(50-f)*3
            spark(x+cos(a)*s,y+sin(a)*s,2.2,[36,19,11][j%3])
        if 48<=f<=52:
            spark(x,y,12-4*abs(f-50),36)
            spark(x,y,9-3*abs(f-50),12)
    store('light')

Path('scenes/characters/yura_bloom.json').write_text(json.dumps(r,separators=(',',':'))+'\n')
