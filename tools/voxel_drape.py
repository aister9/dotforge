"""Static position-based dynamics in reference coordinates (right, down, back)."""
import cv2
import numpy as np
from scipy import ndimage as nd
from scipy.interpolate import PchipInterpolator


def relief(maps,n):
    fields=[]
    for a in maps:
        z=a[:,:,0]
        texture=z-nd.gaussian_filter(z,12)
        tilt=a[:,:,1:3]-nd.gaussian_filter(a[:,:,1:3],(7,7,0))
        detail=(np.gradient(tilt[:,:,0],axis=1)-np.gradient(tilt[:,:,1],axis=0))
        delta=np.clip(96*texture+6*detail,-12,12)
        fields.append(cv2.resize(delta,(n,n),interpolation=cv2.INTER_AREA))
    return np.array(fields)


def solve(rest, pinned, cfg, axes):
    pos=rest.copy()
    old=pos.copy()
    accel=np.array([cfg['wind'][0],cfg['gravity'],cfg['wind'][1]])
    links=[]
    for axis in axes:
        for parity in (0,1):
            a=[slice(None)]*rest.ndim
            a[axis]=slice(parity,-1,2)
            b=a.copy()
            b[axis]=slice(parity+1,None,2)
            a,b=tuple(a),tuple(b)
            length=np.linalg.norm(rest[b]-rest[a],axis=-1,keepdims=True)
            links.append((a,b,length))
    for _ in range(cfg['steps']):
        velocity=(pos-old)*.82
        old=pos.copy()
        pos+=velocity+accel+.048*(rest-pos)
        for _ in range(4):
            pos[pinned]=rest[pinned]
            for a,b,length in links:
                diff=pos[b]-pos[a]
                correction=.5*diff*(1-length/np.maximum(np.linalg.norm(diff,axis=-1,keepdims=True),1e-6))
                pos[a]+=correction
                pos[b]-=correction
    pos[pinned]=rest[pinned]
    return pos


def largest(volume):
    labels,count=nd.label(volume)
    if not count:
        raise ValueError('empty part after constraints')
    sizes=np.bincount(labels.ravel())
    return labels==1+np.argmax(sizes[1:])


def sweep(volume,points,scale):
    for x,y,z,r in points*scale:
        rad=max(1.2,r)
        lo=np.maximum(0,np.floor([y-rad,x-rad,z-rad]).astype(int))
        hi=np.minimum(len(volume),np.ceil([y+rad,x+rad,z+rad]).astype(int))
        if np.any(hi<=lo):
            continue
        region=tuple(slice(a,b) for a,b in zip(lo,hi))
        Y,X,Z=np.ogrid[region]
        volume[region]|=(Y+.5-y)**2+(X+.5-x)**2+(Z+.5-z)**2<=rad**2


def assemble(body,cloth,rel,cfg,regions=None):
    n=len(body)
    s=n/512
    px,py,pz=cfg['pin']
    # A pinned cloth lattice supplies the displacement field for the dense cape.
    v,u=np.mgrid[0:1:23j,0:1:19j]
    lattice=np.stack([px+u*(48+165*np.sqrt(v)),py+v*292,pz+u*143+v*52],-1)
    moved=solve(lattice,v==0,cfg,[0,1])
    delta=moved-lattice
    y,x=np.nonzero(cloth.any(2))
    f=np.clip((y/s-py)/292,0,1)
    g=np.clip((x/s-px)/(48+165*np.sqrt(f)),0,1)
    coords=[f*22,g*18]
    dx,dy,dz=[nd.map_coordinates(delta[:,:,j],coords,order=1) for j in range(3)]
    Y=np.clip(y+np.rint(dy*s).astype(int),0,n-1)
    X=np.clip(x+np.rint(dx*s).astype(int),0,n-1)
    D=(np.arange(n)+.5)/s
    gap=cfg['clearance']*s
    body=largest(body)
    # Behind the shoulders the garment must clear the outer surface of the skirt.
    rear=np.where(body.any(2),n-1-body[:,:,::-1].argmax(2),-1)
    rear=nd.maximum_filter(rear,size=3)
    rear=nd.gaussian_filter(rear.astype(float),2)
    center=(pz+.73*(x/s-px)+.18*(y/s-py)+dz
            +10*np.sin(x/s*.063-y/s*.031)-.6*rel[0,y,x]+.6*rel[1,y,x])
    rad=7+4*np.sin(y/s*.046+x/s*.035)
        # Smoothly envelope projected garment folds before collision rejection.
    center=np.maximum(center,(rear[Y,X]+gap)/s+rad)
    surface=np.zeros((n,n))
    surface[Y,X]=center
    surface=surface[tuple(nd.distance_transform_edt(surface==0,return_distances=False,return_indices=True))]
    center=nd.gaussian_filter(surface,1.45)[Y,X]
    cape=np.zeros_like(body)
    cape[Y,X]=np.abs(D-center[:,None])<rad[:,None]
    cape=nd.binary_closing(cape,iterations=max(1,round(4*s)))
    cape &= ~nd.binary_dilation(body,iterations=max(1,int(gap)))
    if regions:
        from voxel_regions import shoulder_panel
        shoulder_panel(body,cape,regions['yoke'])
    cape=largest(cape)
    # Fasten the cape only to the shoulder clasp.
    pin=np.array([px,py,pz])
    def closest(layer):
        p=np.argwhere(layer)[:,[1,0,2]]/s
        return p[np.argmin(np.sum((p-pin)**2,axis=1))]
    a,b=closest(body),closest(cape)
    if np.linalg.norm(a-b)>65:
        raise ValueError('clasp too far from shoulder')
    sweep(cape,np.column_stack([np.linspace(a,b,60),np.full(60,7)]),s)
    cape&=~body
    hair=np.zeros_like(body)
    # Guide roots remain fixed at the back of the helmet under wind and gravity.
    for guide in cfg['guides']:
        strand=np.array(guide,float)
        spline=PchipInterpolator(np.arange(len(strand)),strand)
        rest=spline(np.linspace(0,len(strand)-1,36))
        pos=solve(rest[:,:3],np.arange(36)<2,cfg,[0])
        curve=PchipInterpolator(np.arange(36),np.column_stack([pos,rest[:,3]]))
        sweep(hair,curve(np.linspace(0,35,380)),s)
    # Do not permit intersections or floating fragments after voxelization.
    hair &= ~nd.binary_dilation(cape,iterations=max(1,round(gap)))
    hair &= ~body
    hair=largest(hair)
    if not np.any(nd.binary_dilation(hair)&body):
        raise ValueError('hair detached from helmet')
    if not np.any(nd.binary_dilation(cape)&body):
        raise ValueError('clasp detached')
    labels=body.astype('uint8')
    labels[cape]=2
    labels[hair]=3
    return labels


