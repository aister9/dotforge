import cv2, numpy as np
from scipy import ndimage as nd

from pathlib import Path

def render(grid,pal,az,el,side=640):
    a,b=np.deg2rad([az,el]);s,c=np.sin(a),np.cos(a);t,r=np.sin(b),np.cos(b)
    camera=np.array([s*r,-c*r,t])
    mat=np.array([[c,s,0],[s*t,-c*t,-r]]).T
    polys=[];colors=[];depth=[]
    from voxel_cycle import exposed
    for p,q,n in exposed(grid):
        if n@camera<1e-5:continue
        projected=q@mat
        polys.append(projected)
        depth.append(q.mean(1)@camera)
        illumination=1+n@[-.16,-.04,.21]
        colors.append(pal[grid[tuple(p.T)]]*illumination)
    polys=np.vstack(polys)
    low=polys.min((0,1));high=polys.max((0,1))
    scale=side*1.84/max(high-low)
    pts=np.rint((polys-(low+high)/2)*scale+side).astype(np.int32)
    col=np.clip(np.vstack(colors),0,255).astype(np.uint8).tolist()
    bg=np.full((side*2,side*2,3),[23,29,38],np.uint8)
    for j in np.argsort(np.concatenate(depth)):
        cv2.fillConvexPoly(bg,pts[j],col[j])
    return cv2.resize(bg,(side,side),interpolation=cv2.INTER_AREA)
def preview(path,labels=None):
    from voxel_cycle import read_vox
    grid,pal=read_vox(path)
    import base64,html
    from voxel_cycle import exposed
    target=path.parent
    data=[]
    counts=[]
    parts=labels[::-1].transpose(1,2,0) if labels is not None else None
    for k in range(1,1+(int(parts.max()) if parts is not None else 1)):
        count=0
        for face,(p,_,_) in enumerate(exposed(grid if parts is None else np.where(parts==k,grid,0))):
            data.append(np.column_stack([p,np.full(len(p),face),pal[grid[tuple(p.T)]]]).astype(np.uint8))
            count+=len(p)
        counts.append(count)
    template=Path(__file__).with_name("voxel_view.html").read_text(encoding="utf8")
    info=f"{len(grid)}³ &nbsp; · &nbsp; {np.count_nonzero(grid):,} voxels &nbsp; · &nbsp; {len(np.unique(grid[grid>0]))} colors"
    content=template.replace('__COUNTS__',str(counts)).replace("__TITLE__",html.escape(path.stem)).replace("__SIZE__",str(len(grid))).replace("__INFO__",info)
    (target/"viewer.html").write_text(content.replace("__DATA__",base64.b64encode(np.vstack(data)).decode()),encoding="utf8")
    def save(n,a):cv2.imwrite(str(target/(n+'.png')),a[:,:,::-1])
    save('hero',render(grid,pal,23,8,1080))
    save("oblique",np.hstack([render(grid,pal,a,12,540) for a in [-32,65,151]]))
    tiles=[render(grid,pal,a,b,480) for a,b in [(0,0),(180,0),(-90,0),(90,0),(0,90),(0,-90)]]
    save('inspection',np.vstack([np.hstack(tiles[:3]),np.hstack(tiles[3:])]))
if __name__=='__main__':
    import sys
    preview(Path(sys.argv[1]))



