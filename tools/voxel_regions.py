"""Part-aware projection in the registered coordinate frame of the six views."""
import numpy as np
from scipy import ndimage as nd


def sections(rows, y):
    table=np.asarray(rows,float)
    return [np.interp(y,table[:,0],col) for col in table.T[1:]]


def shoulder_panel(body,cape,rows):
    """Fit the back of the cloak across the shoulders and under the flowing cape."""
    n=len(body)
    scale=n/512
    Y,X=np.indices((n,n))
    y,x=(Y+.5)/scale,(X+.5)/scale
    lo,hi,inner,outer=sections(rows,y)
    f=np.clip((x-lo)/(hi-lo),0,1)
    c=inner+f*(outer-inner)+6*np.sin(.084*x-.049*y)
    rear=np.where(body.any(2),n-body[:,:,::-1].argmax(2),0)
    envelope=nd.gaussian_filter(nd.maximum_filter(rear,5).astype(float),2)/scale
    c=np.maximum(c,envelope+12)
    # Blend into existing cloth where both occupy the same projected area.
    shared=cape.any(2)
    mid=(cape.argmax(2)+n-cape[:,:,::-1].argmax(2))/(2*scale)
    near=nd.distance_transform_edt(~shared,return_distances=False,return_indices=True)
    mix=np.clip((f-.44)*2,0,1)*np.clip(1-nd.distance_transform_edt(~shared)/(scale*28),0,1)
    c=c*(1-mix)+mid[tuple(near)]*mix
    inside=(y>=rows[0][0])&(y<=rows[-1][0])&(x>=lo)&(x<=hi)
    i,j=np.nonzero(inside)
    depths=(np.arange(n)+.5)/scale
    panel=np.zeros_like(cape)
    panel[i,j]=np.abs(depths-c[i,j,None])<7
    panel &= ~nd.binary_dilation(body,iterations=max(1,int(4*scale)))
    cape |= panel


def project(color,imgs,labels,owner,cfg,h,x,d,w,views,weights):
    """Reproject each limb from its own reference strip, never from the far arm."""
    n=len(labels)
    scale=n/512
    y=(h+.5)/scale
    col=(x+.5)/scale
    depth=(d+.5)/scale
    regions=cfg['surface_regions']
    ids=owner[h,x,d]
    kinds=labels[h,x,d]
    # All coordinates are canonical after flips. Test which material a ray meets first.
    front_id=owner[h,x,(labels!=0).argmax(2)[h,x]]

    front=imgs[0,h,x].astype(float)

    facing=np.clip(.5+w*6,0,1)
    def mix(a,b,t):
        return a*t[:,None]+b*(1-t[:,None])
    def refstrip(view,rows,y,u):
        left,right=sections(rows,y)[:2]
        index=np.clip((scale*(left+u*(right-left))).astype(int),0,n-1)
        return imgs[view,np.clip((scale*y).astype(int),0,n-1),index].astype(float)
    # Keep high-confidence front detail. Reassign only the occluded
    # angular samples before blending across the reference cameras.
    torso=(kinds==1)&(ids==1)
    left,right=sections(regions['front_arm'],y)
    hidden=((y>127)&(y<280)&(col>left-4)&(col<right+4))|(front_id==3)
    use=torso&hidden
    views[0,use]=imgs[0,h[use],np.clip((2*(left[use]-5)*scale-x[use]).astype(int),0,n-1)]
    for index,key in [(2,'bare_side'),(3,'gold_side')]:
        start,end=sections(regions[key],y)
        sel=torso&(depth>start-12)&(depth<end+10)&(y>109)&(y<285)
        # Reflect cloth beside the projected limb into its shadow.
        safe=(end[sel]+12+end[sel]-depth[sel])*scale
        views[index,sel]=imgs[index,h[sel],np.clip(safe.astype(int),0,n-1)]
    color[torso]=(views[:,torso]*weights[:,torso,None]).sum(0)/weights[:,torso].sum(0)[:,None]
    for key,part in [(2,'gauntlet'),(3,'hand'),(4,'blade')]:
        sel=(kinds==1)&(ids==key)
        if not np.any(sel):continue
        rows=next(a['rows'] for a in cfg['parts'] if a['name']==part)
        Y=y[sel]
        lo,hi,center,radius=sections(rows,Y)
        u=np.clip((col[sel]-lo)/(hi-lo),.06,.94)
        v=np.clip((depth[sel]-center)/radius,-1,1)
        if key==2:
            a=refstrip(0,rows,Y,u)
            b=refstrip(1,regions['back_arm'],Y,u)
            side=refstrip(3,regions['gold_side'],Y,.5+.46*v)*.81
            color[sel]=mix(mix(a,b,np.clip(.5-.9*v,0,1)),side,np.clip((abs(v)-.35)*1.6,0,1))*[.94,.89,.80]
        elif key==3:
            a=refstrip(0,regions['front_arm'],Y,u)
            side=refstrip(2,regions['bare_side'],Y,.5+.4*v)
            color[sel]=mix(a,side,np.clip(-v,0,1))*(.97-.15*v[:,None])
        else:
            color[sel]=front[sel]*(.9-.13*v[:,None])*[1,.91,.73]
    sel=(kinds==2)&(col<350)
    X=np.clip(col[sel]+np.maximum(0,250-col[sel])*.68+np.clip((282-depth[sel])*.50,0,34),226,430)
    fabric=imgs[1,h[sel],(X*scale).astype(int)].astype(float)
    washed=(fabric[:,1]>.55*fabric[:,0])&(fabric[:,2]>.36*fabric[:,0])&(y[sel]>155)
    fabric[washed]*=[.62,.18,.2]
    color[sel]=fabric*(1-.23*facing[sel,None])


def split_parts(labels,owner):
    """Preserve the two arm assemblies as separate, aligned solids for inspection."""
    parts=labels.copy()
    parts[(owner==2)|(owner==4)]=4
    parts[owner==3]=5
    # Keep small islands touching a joint with their neighboring solid.
    for k in (1,4,5):
        cc,num=nd.label(parts==k)
        if num<2:
            continue
        keep=np.bincount(cc.ravel())[1:].argmax()+1
        small=(cc!=0)&(cc!=keep)
        for target in (1,4,5):
            if k==target:
                continue
            assign=small&nd.binary_dilation(parts==target)
            parts[assign]=target
            small[assign]=False
    return parts



