"""Six-view colored voxel reconstruction. Internal axes: row down, right, depth away."""
import argparse,json,struct
from pathlib import Path
import cv2
import numpy as np
from scipy import ndimage as nd
from scipy.spatial import cKDTree
import trimesh

FACES=('front','back','right','left','top','bottom')

def references(cfg,folder,out):
    n=cfg['size']
    imgs=[]; masks=[]; tiles=[]
    sheet=cv2.imread(str(folder/cfg['sheet']))
    for name in FACES:
        spec=cfg['views'][name]
        a=cv2.imread(str(folder/spec['source'])) if 'source' in spec else sheet
        if a is None: raise ValueError('missing reference '+name)
        if 'crop' in spec:
            x,y,w,h=spec['crop'];a=a[y:y+h,x:x+w]
        a=cv2.resize(a,(512,512),interpolation=cv2.INTER_AREA)[:,:,::-1]
        r,g,b=a.astype(np.int16).transpose(2,0,1)
        m=(np.minimum(r,b)-g<52)|(b<102)
        if not m.any() or m.all():raise ValueError('expected magenta background in '+name)
        if cfg.get('warm_despill'):
            a[:,:,2]=np.minimum(b,g+13).astype('uint8')
        a[~m]=0
        tile=np.where(m[:,:,None],a,[24,27,34]).astype('uint8')
        tiles.append(tile)
        cv2.imwrite(str(out/(name+'.png')),np.dstack([a[:,:,::-1],m.astype('uint8')*255]))
        if spec.get('flip_x'):a=a[:,::-1];m=m[:,::-1]
        if spec.get('flip_y'):a=a[::-1];m=m[::-1]
        dx,dy=spec.get('offset',[0,0])
        mat=np.float32([[1,0,dx],[0,1,dy]])
        packed=cv2.warpAffine(np.dstack([a,m.astype('uint8')*255]),mat,(512,512))
        packed=cv2.resize(packed,(n,n),interpolation=cv2.INTER_AREA).astype(float)
        mask=packed[:,:,3]>52
        if not mask.any():raise ValueError('empty mask '+name)
        color=np.clip(packed[:,:,:3]*255/np.maximum(1,packed[:,:,3:]),0,255)
        nearest=nd.distance_transform_edt(~mask,return_distances=False,return_indices=True)
        imgs.append(color[tuple(nearest)].astype('uint8'));masks.append(mask)
    cv2.imwrite(str(out/'reference.png'),np.vstack([np.hstack(tiles[:3]),np.hstack(tiles[3:])])[:,:,::-1])
    return np.array(imgs),np.array(masks)

def carve(cfg,imgs,m,maps=None,owner=None):
    if maps is not None:
        from voxel_drape import relief, assemble
        rel=relief(maps,cfg['size'])
        cloth=np.zeros((cfg['size'],)*3,bool)
    n=cfg['size'];scale=n/512
    dist=np.array([nd.distance_transform_edt(~mask)/scale for mask in m])
    v=np.zeros((n,n,n),bool)
    h,x=np.nonzero(m[0]);H=(h+.5)/scale;X=(x+.5)/scale
    D=(np.arange(n)+.5)/scale
    tol=cfg.get('tolerance',0)
    # Opposite sides constrain the same plane after registration.
    side=np.minimum(dist[2],dist[3])
    plan=np.minimum(dist[4],dist[5])
    if not cfg.get('parts'):
        v[h,x]=(dist[1,h,x,None]<=tol)&(np.maximum(dist[2],dist[3])[h]<=tol)&(np.maximum(dist[4],dist[5])[:,x].T<=tol)
    for part in cfg.get('parts',[]):
        if maps is not None and part['name']=='hair':
            continue
        rows=np.array(part['rows'],float)
        if not np.all(np.diff(rows[:,0])>0):raise ValueError('unordered sections')
        lo,hi,center,radius=[np.interp(H,rows[:,0],col) for col in rows.T[1:]]
        sel=(H>=rows[0,0])&(H<=rows[-1,0])&(X>=lo)&(X<=hi)
        i,j=h[sel],x[sel]
        u=(X[sel]-lo[sel])/(hi[sel]-lo[sel])
        depth=center[sel]+part.get('flow',0)*(X[sel]-lo[sel])
        depth+=part.get('wave',0)*np.sin(.077*X[sel]-.033*H[sel])
        r=radius[sel]*np.sqrt(np.maximum(.06,1-(2*u-1)**2))
        if maps is not None:
            p=np.clip((depth*scale).astype(int),0,n-1)
            # Match detail on the near / far sheets, using side relief on thickness.
            strength=np.minimum(1,r/16)
            depth += strength*(rel[1,i,j]-rel[0,i,j])*.55
            r += strength*(.5*(rel[0,i,j]+rel[1,i,j])+
                           .15*(rel[2,i,p]+rel[3,i,p]+rel[4,p,j]+rel[5,p,j]))
            r=np.maximum(1/scale,r)
        # Preserve a narrow core when perspective inconsistencies would sever a limb.
        interval=np.abs(D-depth[:,None])
        hull=(side[i]<=tol)&(plan[:,j].T<=tol)&(dist[1,i,j,None]<=tol)
        target=cloth if maps is not None and part['name']=='mantle' else v
        occupied=(interval<=r[:,None])&(hull|(interval<=np.maximum(1/scale,r[:,None]*.68)))
        if owner is not None and target is v:
            tag={'dress':1,'gauntlet':2,'hand':3,'blade':4,'helm':5}.get(part['name'],6)
            owner[i,j]=np.where(occupied,tag,owner[i,j])
        target[i,j]|=occupied
    if maps is not None:
        return assemble(v,cloth,rel,cfg['drape'],cfg.get('surface_regions'))
    if not v.any():raise ValueError('no overlapping volume')
    labs,count=nd.label(v)
    sizes=np.bincount(labs.ravel());sizes[0]=0
    print('components',sorted(sizes.tolist(),reverse=True)[:12],flush=True)
    if cfg.get('parts'):
        # Bridge short gaps between independently reconstructed parts.
        main=labs==sizes.argmax()
        ds,nearest=nd.distance_transform_edt(~main,return_indices=True)
        for k in np.where(sizes>=6)[0]:
            if k==sizes.argmax():continue
            pts=np.array(np.where(labs==k))
            a=pts[:,np.argmin(ds[tuple(pts)])].copy();b=nearest[(slice(None),*a)]
            if ds[tuple(a)]<=n*.09:
                for p in np.linspace(a,b,64).round().astype(int):
                    for axis in range(3):
                        a[axis]=p[axis];main[tuple(a)]=True
                main[tuple(pts)]=True
        v=main
    return v

def paint(v,imgs,m,cfg,labels=None,owner=None):
    n=len(v);h,x,d=np.nonzero(v)
    views=np.array([imgs[0,h,x],imgs[1,h,x],imgs[2,h,d],imgs[3,h,d],imgs[4,d,x],imgs[5,d,x]])
    normals=np.array(np.gradient(nd.gaussian_filter(v.astype(np.float32),1.6)))
    # Negative density gradient points out of a filled voxel.
    t,u,w=normals[:,h,x,d]
    weights=np.array([w,-w,u,-u,t,-t]).clip(0)**3
    weights[2:]*=cfg.get('side_weight',1.)
    weights[2]*=m[2,h,d];weights[3]*=m[3,h,d]
    weights[4]*=m[4,d,x];weights[5]*=m[5,d,x]
    weights[1]*=np.where(m[1,h,x],1,.12)
    weights[0]+=np.where(w>=0,.00012,.000004)
    weights[1]+=np.where(w<0,.00009,0)
    color=(views*weights[:,:,None]).sum(0)/weights.sum(0)[:,None]
    if labels is not None:
        kinds=labels[h,x,d]
        # Sample hair from red fibers, not empty space or projected armor.
        yy,xx=np.indices((n,n))
        rgb=imgs[0].astype(float)
        red=(rgb[:,:,0]>rgb[:,:,1]*1.9)&(yy<n*.285)&(xx>n*.528)&m[0]
        near=nd.distance_transform_edt(~red,return_distances=False,return_indices=True)
        sel=kinds==3
        src=rgb[tuple(near[:,h[sel],x[sel]])]
        color[sel]=src*.82+color[sel]*.18
        sel=kinds==2
        # Back-project only fabric colors where the arm occludes the cloak.
        front=views[0,sel].astype(float)
        rear=views[1,sel].astype(float)
        arm=(x[sel]<n*.65)&(h[sel]<n*.56)
        front[arm]=rear[arm]
        front_weight=np.where(w[sel]>=0,.88,.07)[:,None]
        fabric=front*front_weight+rear*(1-front_weight)
        stray=(fabric[:,1]>.57*fabric[:,0])&(fabric[:,2]>.44*fabric[:,0])
        fabric[stray]*=[.7,.21,.24]
        color[sel]=fabric
    if owner is not None:
        from voxel_regions import project
        project(color,imgs,labels,owner,cfg,h,x,d,w,views,weights)
    samples=np.vstack([imgs[k][mask] for k,mask in enumerate(m)]).astype(np.float32)
    cv2.setRNGSeed(8)
    _,_,p=cv2.kmeans(samples[::3].copy(),cfg['colors'],None,(3,32,.1),1,cv2.KMEANS_PP_CENTERS)
    p=np.uint8(np.round(p));idx=cKDTree(p).query(color)[1]+1
    vol=np.zeros_like(v,dtype='uint8');vol[h,x,d]=idx
    return np.ascontiguousarray(vol[::-1].transpose(1,2,0)),np.vstack([np.zeros((1,3),np.uint8),p])

def chunk(name,data,children=b''):
    return name+struct.pack('<II',len(data),len(children))+data+children

def save_vox(path,grid,pal):
    coords=np.array(np.nonzero(grid)).T
    entries=np.column_stack([coords,grid[tuple(coords.T)]]).astype('uint8')
    rgba=np.zeros((256,4),np.uint8);rgba[:len(pal)-1,:3]=pal[1:];rgba[:len(pal)-1,3]=255
    body=chunk(b'SIZE',struct.pack('<III',*grid.shape))+chunk(b'XYZI',struct.pack('<I',len(entries))+entries.tobytes())+chunk(b'RGBA',rgba.tobytes())
    path.write_bytes(b'VOX '+struct.pack('<I',150)+chunk(b'MAIN',b'',body))

def read_vox(path):
    data=path.read_bytes()
    assert data[:4]==b'VOX ' and data[8:12]==b'MAIN'
    pos=20;chunks={}
    while pos<len(data):
        key,length,children=struct.unpack_from('<4sII',data,pos)
        pos+=12;chunks[key]=data[pos:pos+length];pos+=length
    grid=np.zeros(struct.unpack('<III',chunks[b'SIZE']),np.uint8)
    entries=np.frombuffer(chunks[b'XYZI'],np.uint8,offset=4).reshape(-1,4)
    grid[tuple(entries[:,:3].T)]=entries[:,3]
    pal=np.frombuffer(chunks[b'RGBA'],np.uint8).reshape(256,4)
    return grid,np.roll(pal[:,:3],1,axis=0)

def exposed(grid):
    for axis in range(3):
        for sign in [-1,1]:
            near=np.roll(grid,-sign,axis)
            sl=[slice(None)]*3;sl[axis]=-1 if sign==1 else 0
            near[tuple(sl)]=0
            p=np.argwhere((grid>0)&(near==0))
            a,b,c=np.roll(np.eye(3,dtype=int),-axis,axis=0)
            if sign<0:b,c=c,b
            start=p+a*int(sign>0)
            yield p,np.stack([start,start+b,start+b+c,start+c],axis=1),a*sign

def voxel_geometry(grid,pal,floor):
    vertices=[];colors=[];normals=[]
    for p,q,normal in exposed(grid):
        vertices.append(q.reshape(-1,3))
        colors.append(np.repeat(pal[grid[tuple(p.T)]],4,axis=0))
        normals.append(np.tile(normal,(4*len(p),1)))
    def yup(a):
        return a[:,[0,2,1]]*[1,1,-1]
    v=np.vstack(vertices)
    faces=(np.arange(0,len(v),4)[:,None]+[0,1,2,0,2,3]).reshape(-1,3)
    rgb=np.vstack(colors)/255.
    linear=np.where(rgb<=.04045,rgb/12.92,((rgb+.055)/1.055)**2.4)
    pos=yup(v-[len(grid)/2,len(grid)/2,floor])/len(grid)
    model=trimesh.Trimesh(vertices=pos,faces=faces,vertex_colors=np.uint8(np.rint(linear*255)),vertex_normals=yup(np.vstack(normals)),process=False)
    return model


PART_NAMES=('Body','Mantle','Hair','GauntletSword','BareArm')
def mesh(grid,pal,path,labels=None):
    floor=np.flatnonzero(grid.any(axis=(0,1)))[0]
    scene=trimesh.Scene()
    if labels is None:
        scene.add_geometry(voxel_geometry(grid,pal,floor))
    else:
        part_ids=labels[::-1].transpose(1,2,0)
        for k,name in enumerate(PART_NAMES[:labels.max()],1):
            piece=voxel_geometry(np.where(part_ids==k,grid,0),pal,floor)
            scene.add_geometry(piece,node_name=name,geom_name=name)
    path.write_bytes(trimesh.exchange.gltf.export_glb(scene,include_normals=True))
    check=trimesh.load(path,force='mesh',process=False)
    count=sum(len(part.faces) for part in scene.geometry.values())
    assert len(check.faces)==count and np.allclose(check.bounds,scene.bounds)
    return count

def native_scene(path,grid,pal):
    # Only the exposed shell is needed by dotforge's orthographic renderer.
    shell=grid.copy()
    shell[nd.binary_erosion(grid>0)]=0
    n=len(grid)
    symbols=['.']+[chr(i+65) if i<26 else chr(0x100+i) for i in range(len(pal)-1)]
    lookup=np.array(symbols)
    slices=[]
    for d in range(n):
        plane=shell[:,d,::-1].T
        y,x=np.nonzero(plane)
        if not len(y):continue
        rows=[''.join(line).rstrip('.') for line in lookup[plane[y.min():y.max()+1,x.min():x.max()+1]]]
        slices.append(dict(origin=[float(x.min()-n/2),float(n/2-y.min()),float(n/2-d)],rows=rows))
    colors={symbols[i]:[i,i,i] for i in range(1,len(pal))}
    scene=dict(width=640,height=512,max_colors=len(pal),
        palette=dict(name=path.stem,colors=['#171d26']+['#%02x%02x%02x'%tuple(c) for c in pal[1:]]),
        ops=[dict(op='voxel3d',scale=440/n,distance=1000,origin=[320,256],yaw=.32,pitch=.12,colors=colors,slices=slices)])
    path.write_text(json.dumps(scene,ensure_ascii=False),encoding='utf8')

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument('input',type=Path);ap.add_argument('--out-dir',type=Path)
    args=ap.parse_args();cfg=json.loads(args.input.read_text(encoding='utf-8-sig'))
    if not (8<=cfg['size']<=256 and 2<=cfg['colors']<=255):raise ValueError('invalid size or palette')
    name=cfg['name']
    if not name or Path(name).name!=name or name=='..':raise ValueError('invalid name')
    out=args.out_dir or Path('output/voxels')/name
    out.mkdir(exist_ok=True,parents=True)
    imgs,m=references(cfg,args.input.parent,out)
    labels=owner=None
    if 'semantic' in cfg:
        from voxel_semantic import extract,reconstruct,semantic_paint
        from voxel_depth import bake
        if any(k in cfg for k in ('parts','drape','surface_regions')):
            raise ValueError('semantic mode cannot use manual regions')
        maps=bake(cfg,args.input.parent,out,FACES)
        original,ids=extract(cfg,args.input.parent,out,FACES,imgs,m,maps)
        labels=reconstruct(cfg,ids,maps)
        grid,pal=semantic_paint(cfg,labels,ids,imgs,original)
        np.savez_compressed(out/'parts.npz',labels=labels)
        v=labels>0
    elif 'drape' in cfg:
        from voxel_depth import bake
        maps=bake(cfg,args.input.parent,out,FACES)
        if 'surface_regions' in cfg:
            owner=np.zeros((cfg['size'],)*3,np.uint8)
        labels=carve(cfg,imgs,m,maps,owner)
        if owner is not None:
            owner[labels!=1]=0
            np.savez_compressed(out/'regions.npz',owner=owner)
        np.savez_compressed(out/'parts.npz',labels=labels)
        v=labels>0
    else:
        v=carve(cfg,imgs,m)
    if 'semantic' not in cfg:
        grid,pal=paint(v,imgs,m,cfg,labels,owner)
    if owner is not None:
        from voxel_regions import split_parts
        labels=split_parts(labels,owner)
        np.savez_compressed(out/'parts.npz',labels=labels)
    vox=out/(name+'.vox')
    save_vox(vox,grid,pal)
    if labels is not None:
        for k,part in enumerate(('body','mantle','hair','gauntlet_sword','bare_arm')[:labels.max()],1):
            subset=np.where(labels[::-1].transpose(1,2,0)==k,grid,0)
            save_vox(out/(part+'.vox'),subset,pal)
    check,colors=read_vox(vox)
    assert np.array_equal(check,grid) and np.array_equal(colors[:len(pal)],pal)
    triangles=mesh(check,colors,out/(name+'.glb'),labels)
    report=dict(size=list(grid.shape),filled=int(v.sum()),components=nd.label(v)[1],colors=len(np.unique(grid))-1,triangles=triangles,export_roundtrip=True)
    if labels is not None:
        report['parts']={name:int(np.sum(labels==i)) for i,name in enumerate(['body','mantle','hair','gauntlet_sword','bare_arm'][:labels.max()],1)}
        report['hair_mantle_contacts']=int(np.count_nonzero(nd.binary_dilation(labels==3)&(labels==2)))
        report['hair_body_contacts']=int(np.count_nonzero(nd.binary_dilation(labels==3)&(labels==1)))
        report['mantle_body_contacts']=int(np.count_nonzero(nd.binary_dilation(labels==2)&(labels==1)))
        report['part_components']=[int(nd.label(labels==i)[1]) for i in range(1,int(labels.max())+1)]
    report['silhouette_iou']={}
    for key,target,pred in zip(FACES,m,[v.any(2)]*2+[v.any(1)]*2+[v.any(0).T]*2):
        report['silhouette_iou'][key]=round(float((target&pred).sum()/(target|pred).sum()),4)
    native_scene(out/(name+'.scene.json'),grid,pal)
    from voxel_preview import preview
    preview(vox,labels if owner is not None or 'semantic' in cfg else None)
    print(report)
    (out/'report.json').write_text(json.dumps(report,indent=2))
if __name__=='__main__':main()








